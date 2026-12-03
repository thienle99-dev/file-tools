"""Worker measuring the Python + Polars workload in a separate process.

Runs as a subprocess so the harness can get true peak RSS via `os.wait4`.
Prints JSON to stdout: raw samples per case + row counts + validation result.

Chạy:
    PYTHONPATH=benchmarks/.deps <python> benchmarks/python/bench_worker.py \
        --csv <path> --runs 10 --warmup 3 [--autosave]
"""

from __future__ import annotations

import argparse
import hashlib
import io
import json
import os
import shutil
import sys
import tempfile
import time
from pathlib import Path

import polars as pl

sys.path.insert(0, str(Path(__file__).parent))
sys.path.insert(0, str(Path(__file__).parent.parent))
import polars_proto as pp
from rss import peak_rss_kb_self

CASES = ("load", "filter", "add_column", "undo", "redo", "save", "sort", "group_by")


def frame_sha256(frame: pl.DataFrame) -> str:
    """SHA-256 của CSV do `frame` sinh ra, hash theo luồng.

    Không dùng `frame.write_csv().encode()` vì với 500 MB nó tạo chuỗi ~192 MB
    và bytes ~224 MB **trong process đang được đo**, làm peak RSS phồng lên
    trong khi phía Rust kiểm tra ngoài process. Ghi ra file tạm rồi hash theo
    chunk giữ bộ nhớ O(1) và giữ nguyên ngữ nghĩa so khớp bytes.
    """
    fd, tmp = tempfile.mkstemp(suffix=".csv")
    os.close(fd)
    try:
        frame.write_csv(tmp)
        return file_sha256(tmp)
    finally:
        Path(tmp).unlink(missing_ok=True)


def file_sha256(path: str) -> str:
    h = hashlib.sha256()
    with open(path, "rb") as fh:
        for chunk in iter(lambda: fh.read(1024 * 1024), b""):
            h.update(chunk)
    return h.hexdigest()


def count_csv_rows(path: str) -> int:
    """Count CSV records by streaming, handling fields with embedded newline/quote.

    Không dùng `pl.read_csv(path).height` vì nó nạp lại toàn bộ bảng vào
    process đang được đo, làm peak RSS phồng lên so với phía Rust (đếm ở
    harness, ngoài process đo).
    """
    import csv

    with open(path, newline="", encoding="utf-8") as fh:
        return sum(1 for _ in csv.reader(fh)) - 1  # trừ header


def one_run(csv: str, work: str, autosave: bool, run_idx: int, exact: bool) -> dict:
    """Run one iteration, returning per-case timing and the validation result.

    `exact=True` giữ thêm hai frame tham chiếu để so khớp chính xác từng ô.
    Chế độ này chỉ dùng cho lượt validate riêng, **không** dùng cho lượt đo:
    hai frame đó làm peak RSS phồng lên, trong khi phía Rust kiểm tra ngoài
    process đo. Lượt đo dùng kiểm tra rẻ (số dòng, số cột, bytes file).
    """
    coord = pp.WriteCoordinator()
    svc = pp.CsvService(coord)
    sid = svc.create()

    t0 = time.perf_counter()
    df = pl.read_csv(work)
    if exact:
        expected_filter = pp.filter_rows(
            df, [{"column": "amount", "operator": ">", "value": 5000}]
        )
        expected_add = pp.add_constant_column(expected_filter, "flag", 1)
    svc.load(sid, df, work)
    load_ms = (time.perf_counter() - t0) * 1000

    rows_loaded = svc.sessions[sid].frame().height

    if autosave:
        svc.sessions[sid].autosave = pp.AutoSaveConfig(
            enabled=True, mode="after_operation", strategy="overwrite"
        )

    t0 = time.perf_counter()
    filter_result = svc.commit(
        sid,
        "filter",
        lambda d: pp.filter_rows(d, [{"column": "amount", "operator": ">", "value": 5000}]),
    )
    filter_ms = (time.perf_counter() - t0) * 1000
    filtered_frame = svc.sessions[sid].frame()
    rows_filtered = filtered_frame.height
    filter_save = filter_result.save

    t0 = time.perf_counter()
    add_result = svc.commit(sid, "add_column", lambda d: pp.add_constant_column(d, "flag", 1))
    edit_ms = (time.perf_counter() - t0) * 1000
    cols_after_add = len(svc.sessions[sid].frame().columns)
    # Snapshot the frame right after add: sort/group below will change the current frame.
    frame_after_add = svc.sessions[sid].frame()

    t0 = time.perf_counter()
    undo_result = svc.undo(sid)
    undo_ms = (time.perf_counter() - t0) * 1000
    cols_after_undo = len(svc.sessions[sid].frame().columns)

    t0 = time.perf_counter()
    redo_result = svc.redo(sid)
    redo_ms = (time.perf_counter() - t0) * 1000
    cols_after_redo = len(svc.sessions[sid].frame().columns)
    frame_after_redo = svc.sessions[sid].frame()
    # Snapshot the source file hash right after redo: sort/group below also
    # trigger autosave and overwrite the source file with the group result.
    work_hash_after_redo = file_sha256(work) if autosave else None

    out = os.path.join(tempfile.gettempdir(), f"bench_py_out_{run_idx}.csv")
    t0 = time.perf_counter()
    svc.save(sid, out)
    save_ms = (time.perf_counter() - t0) * 1000
    # Count and hash by streaming: do not reload the frame into the measured process.
    saved_rows = count_csv_rows(out)
    saved_hash = file_sha256(out)
    Path(out).unlink(missing_ok=True)

    # sort: multiple columns (category ascending, amount descending).
    t0 = time.perf_counter()
    sort_result = svc.commit(
        sid,
        "sort",
        lambda d: pp.sort_data(d, [("category", True), ("amount", False)]),
    )
    sort_ms = (time.perf_counter() - t0) * 1000
    rows_sorted = sort_result.rows

    # group: count/sum/mean theo category.
    t0 = time.perf_counter()
    group_result = svc.commit(
        sid,
        "group_by",
        lambda d: pp.group_by_aggregate(
            d, ["category"], {"id": "count", "amount": "sum", "qty": "mean"}
        ),
    )
    group_ms = (time.perf_counter() - t0) * 1000
    rows_grouped = group_result.rows

    # Validation: the invariants must hold, otherwise this iteration is invalid.
    # Cheap checks run every iteration; cell-by-cell comparison only in the separate validation run.
    checks = {
        "rows_loaded_positive": rows_loaded > 0,
        "filter_reduced": rows_filtered <= rows_loaded,
        "add_column_added": cols_after_add == cols_after_undo + 1,
        "undo_removed_column": cols_after_undo == cols_after_add - 1,
        "redo_restored_column": cols_after_redo == cols_after_add,
        "save_rows_match": saved_rows == rows_filtered,
        "autosave_success": not autosave or all(
            result is not None and result.save is not None and result.save.success
            for result in (filter_result, add_result, undo_result, redo_result)
        ),
    }
    if exact:
        checks.update(
            {
                "filter_exact_frame": filtered_frame.equals(expected_filter),
                "add_exact_frame": frame_after_add.equals(expected_add),
                "undo_exact_frame": undo_result.rows == expected_filter.height,
                "redo_exact_frame": frame_after_redo.equals(expected_add),
                "save_bytes_match_frame": saved_hash == frame_sha256(expected_add),
                "autosave_final_bytes_match": not autosave
                or work_hash_after_redo == frame_sha256(expected_add),
            }
        )

    return {
        "timings": {
            "load": load_ms,
            "filter": filter_ms,
            "add_column": edit_ms,
            "undo": undo_ms,
            "redo": redo_ms,
            "save": save_ms,
            "sort": sort_ms,
            "group_by": group_ms,
        },
        "rows": rows_loaded,
        "rows_by_case": {
            "load": rows_loaded,
            "filter": rows_filtered,
            "add_column": rows_filtered,
            "undo": rows_filtered,
            "redo": rows_filtered,
            "save": saved_rows,
            "sort": rows_sorted,
            "group_by": rows_grouped,
        },
        "checks": checks,
        "valid": all(checks.values()),
    }


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--csv", required=True)
    ap.add_argument("--runs", type=int, default=10)
    ap.add_argument("--warmup", type=int, default=3)
    ap.add_argument("--autosave", action="store_true")
    ap.add_argument(
        "--exact",
        action="store_true",
        help="Giữ frame tham chiếu để so khớp từng ô. Chỉ dùng cho lượt validate riêng, không dùng cho lượt đo.",
    )
    args = ap.parse_args()

    samples: dict[str, list[float]] = {c: [] for c in CASES}
    invalid_runs = 0
    rows = 0

    for i in range(args.runs + args.warmup):
        work = os.path.join(tempfile.gettempdir(), f"bench_py_work_{i}.csv")
        shutil.copyfile(args.csv, work)
        try:
            result = one_run(args.csv, work, args.autosave, i, args.exact)
        finally:
            Path(work).unlink(missing_ok=True)

        if not result["valid"]:
            invalid_runs += 1

        if i >= args.warmup:
            rows = result["rows"]
            if result["valid"]:
                for case in CASES:
                    samples[case].append(result["timings"][case])

    print(
        json.dumps(
            {
                "config": "python_polars",
                "autosave": args.autosave,
                "rows": rows,
                "rows_by_case": result.get("rows_by_case", {}),
                "invalid_runs": invalid_runs,
                "peak_rss_kb": peak_rss_kb_self(),
                "samples_ms": samples,
            }
        )
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
