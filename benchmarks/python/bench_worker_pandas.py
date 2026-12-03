"""Benchmark worker for the functionally equivalent pandas baseline (Phase 1).

Runs in the csv-editor checkout's Python environment, applies baseline_patch
only in this process, and measures one CSV session/workload end-to-end at the
engine layer.
"""

from __future__ import annotations

import argparse
import asyncio
import csv
import hashlib
import json
import os
import shutil
import sys
import tempfile
import time
from pathlib import Path


CASES = ("load", "filter", "add_column", "undo", "redo", "save", "sort", "group_by")
_IMPORTS = None


def file_sha256(path: str | Path) -> str:
    h = hashlib.sha256()
    with open(path, "rb") as fh:
        for chunk in iter(lambda: fh.read(1024 * 1024), b""):
            h.update(chunk)
    return h.hexdigest()


def count_csv_rows(path: str | Path) -> int:
    with open(path, newline="", encoding="utf-8") as fh:
        return sum(1 for _ in csv.reader(fh)) - 1


def imports(source: Path):
    global _IMPORTS
    if _IMPORTS is not None:
        return _IMPORTS
    sys.path.insert(0, str(source))
    import pandas as pd

    import baseline_patch as bp

    bp.apply()
    from src.csv_editor.models import ExportFormat, get_session_manager
    from src.csv_editor.tools import analytics, transformations

    _IMPORTS = (pd, bp, ExportFormat, get_session_manager, transformations, analytics)
    return _IMPORTS


async def one_run(csv_path: Path, autosave: bool, run_idx: int, exact: bool) -> dict:
    pd, bp, ExportFormat, get_session_manager, transformations, analytics = imports(SOURCE)
    manager = get_session_manager()
    sid = manager.create_session()
    session = manager.get_session(sid)
    temp_root = Path(tempfile.gettempdir())
    work = temp_root / f"bench_pandas_work_{os.getpid()}_{run_idx}.csv"
    out = temp_root / f"bench_pandas_out_{os.getpid()}_{run_idx}.csv"
    shutil.copyfile(csv_path, work)

    try:
        t0 = time.perf_counter()
        df = pd.read_csv(work)
        session.load_data(df, str(work))
        bp.COORDINATOR.remember(str(work))
        load_ms = (time.perf_counter() - t0) * 1000
        rows_loaded = len(session.df)

        if autosave:
            config = await session.enable_auto_save(
                {"enabled": True, "mode": "after_operation", "strategy": "overwrite",
                 "format": "csv", "encoding": "utf-8"}
            )
            if not config.get("success"):
                raise RuntimeError(f"configure auto-save failed: {config}")

        # Exact oracle materializes expected frames only in the separate
        # verify-only process; benchmark runs use inexpensive invariants.
        expected_filter = None
        expected_add = None
        if exact:
            expected_filter = session.df.loc[session.df["amount"] > 5000].reset_index(drop=True)
            expected_add = expected_filter.copy()
            expected_add["flag"] = 1

        t0 = time.perf_counter()
        filtered = await transformations.filter_rows(
            sid, [{"column": "amount", "operator": ">", "value": 5000}]
        )
        filter_ms = (time.perf_counter() - t0) * 1000
        rows_filtered = len(session.df)

        t0 = time.perf_counter()
        added = await transformations.add_column(sid, "flag", 1)
        add_ms = (time.perf_counter() - t0) * 1000
        cols_after_add = len(session.df.columns)

        t0 = time.perf_counter()
        undone = await session.undo()
        undo_ms = (time.perf_counter() - t0) * 1000
        cols_after_undo = len(session.df.columns)

        t0 = time.perf_counter()
        redone = await session.redo()
        redo_ms = (time.perf_counter() - t0) * 1000
        cols_after_redo = len(session.df.columns)
        # Snapshot the frame right after redo: sort/group below will change session.df.
        frame_after_redo = session.df.copy()
        # Snapshot the source file hash right after redo: sort/group below also
        # trigger autosave and overwrite the source file with the group result.
        work_hash_after_redo = file_sha256(work) if autosave else None

        t0 = time.perf_counter()
        saved = await session._save_callback(str(out), ExportFormat.CSV, "utf-8")
        save_ms = (time.perf_counter() - t0) * 1000

        rows_saved = count_csv_rows(out) if out.exists() else -1

        # sort: multiple columns (category ascending, amount descending).
        t0 = time.perf_counter()
        sorted_result = await transformations.sort_data(
            sid, [{"column": "category", "ascending": True}, {"column": "amount", "ascending": False}]
        )
        sort_ms = (time.perf_counter() - t0) * 1000
        rows_sorted = len(session.df)

        # group: count/sum/mean theo category.
        t0 = time.perf_counter()
        grouped_result = await analytics.group_by_aggregate(
            sid, ["category"], {"id": "count", "amount": "sum", "qty": "mean"}
        )
        group_ms = (time.perf_counter() - t0) * 1000
        rows_grouped = len(session.df)

        checks = {
            "rows_loaded_positive": rows_loaded > 0,
            "filter_succeeded": filtered.get("success") is True,
            "filter_reduced": 0 <= rows_filtered <= rows_loaded,
            "add_succeeded": added.get("success") is True,
            "undo_succeeded": undone.get("success") is True,
            "redo_succeeded": redone.get("success") is True,
            "add_column_added": cols_after_add == cols_after_undo + 1,
            "redo_restored_column": cols_after_redo == cols_after_add,
            "save_succeeded": saved.get("success") is True,
            "save_rows_match": rows_saved == rows_filtered,
            "autosave_success": not autosave or all(
                isinstance(r.get("save"), dict) and r["save"].get("success") is True
                for r in (filtered, added, undone, redone)
            ),
        }
        if exact:
            checks.update({
                "filter_exact_frame": session.history_manager.snapshots[1].equals(expected_filter),
                "redo_exact_frame": frame_after_redo.equals(expected_add),
            })
            expected_path = temp_root / f"bench_pandas_expected_{os.getpid()}_{run_idx}.csv"
            try:
                expected_add.to_csv(expected_path, index=False, encoding="utf-8")
                expected_hash = file_sha256(expected_path)
                checks["save_exact_bytes"] = file_sha256(out) == expected_hash
                checks["autosave_exact_bytes"] = not autosave or work_hash_after_redo == expected_hash
            finally:
                expected_path.unlink(missing_ok=True)

        return {
            "timings": dict(zip(CASES, (load_ms, filter_ms, add_ms, undo_ms, redo_ms, save_ms, sort_ms, group_ms))),
            "rows": rows_loaded,
            "rows_by_case": {
                "load": rows_loaded, "filter": rows_filtered, "add_column": rows_filtered,
                "undo": rows_filtered, "redo": rows_filtered, "save": rows_saved,
                "sort": rows_sorted, "group_by": rows_grouped,
            },
            "checks": checks,
            "dimensions": {
                "loaded_columns": len(df.columns),
                "after_add": cols_after_add,
                "after_undo": cols_after_undo,
                "after_redo": cols_after_redo,
                "history_index": session.history_manager.current_index,
                "history_length": len(session.history_manager.operations),
                "history_operations": [x.get("operation_type") for x in session.history_manager.operations],
            },
            "valid": all(checks.values()),
        }
    finally:
        manager.sessions.pop(sid, None)
        work.unlink(missing_ok=True)
        out.unlink(missing_ok=True)


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--csv", required=True)
    ap.add_argument("--source", required=True)
    ap.add_argument("--runs", type=int, default=10)
    ap.add_argument("--warmup", type=int, default=3)
    ap.add_argument("--autosave", action="store_true")
    ap.add_argument("--verify-only", action="store_true")
    args = ap.parse_args()

    global SOURCE
    SOURCE = Path(args.source).resolve()
    csv_path = Path(args.csv).resolve()
    samples = {case: [] for case in CASES}
    rows = 0
    rows_by_case = {}
    invalid = 0

    if args.verify_only:
        result = asyncio.run(one_run(csv_path, args.autosave, 0, exact=True))
        print(json.dumps({
            "valid": result["valid"], "checks": result["checks"],
            "dimensions": result["dimensions"],
        }))
        return 0 if result["valid"] else 1

    last_result = None
    for i in range(args.runs + args.warmup):
        result = asyncio.run(one_run(csv_path, args.autosave, i, exact=False))
        last_result = result
        if not result["valid"]:
            invalid += 1
        if i >= args.warmup:
            rows = result["rows"]
            rows_by_case = result["rows_by_case"]
            if result["valid"]:
                for case in CASES:
                    samples[case].append(result["timings"][case])

    import resource

    peak = int(resource.getrusage(resource.RUSAGE_SELF).ru_maxrss)
    if sys.platform == "darwin":
        peak //= 1024
    print(json.dumps({
        "config": "python_pandas_equivalent",
        "pandas_version": imports(SOURCE)[0].__version__,
        "autosave": args.autosave,
        "rows": rows,
        "rows_by_case": rows_by_case,
        "invalid_runs": invalid,
        "peak_rss_kb": peak,
        "samples_ms": samples,
        "last_checks": last_result["checks"] if last_result else {},
    }))
    return 0 if invalid == 0 else 2


if __name__ == "__main__":
    sys.exit(main())
