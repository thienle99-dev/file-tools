"""Verify the Python + Polars prototype passes the same correctness fixtures.

Cross-checks against `docs/contracts/behavior-contract.md` §8.1 and the fixtures
already used for the pandas baseline (`benchmarks/python/verify_patch.py`).

Chạy:
    PYTHONPATH=benchmarks/.deps <python> benchmarks/python/verify_polars.py
"""

from __future__ import annotations

import os
import sys
import tempfile
from pathlib import Path

import polars as pl

sys.path.insert(0, str(Path(__file__).parent))

import polars_proto as pp

RESULTS: list[tuple[str, bool, str]] = []


def check(fixture_id: str, ok: bool, detail: str = "") -> None:
    RESULTS.append((fixture_id, ok, detail))
    print(f"[{'PASS' if ok else 'FAIL'}] {fixture_id} {detail}")


def frame(vals: list[int], col: str = "a") -> pl.DataFrame:
    return pl.DataFrame({col: vals})


def main() -> int:
    coord = pp.WriteCoordinator()
    svc = pp.CsvService(coord)

    def new_session(df: pl.DataFrame, path: str | None = None) -> str:
        sid = svc.create()
        svc.load(sid, df, path)
        return sid

    # ---- F-01: load -> filter -> undo ----------------------------------
    sid = new_session(frame([1, 2, 3, 4, 5]))
    r = svc.commit(sid, "filter", lambda d: pp.filter_rows(d, [{"column": "a", "operator": ">", "value": 1}]))
    after_filter = r.rows
    r = svc.undo(sid)
    check("F-01", after_filter == 4 and r.rows == 5, f"filter={after_filter}, undo={r.rows}")

    # ---- F-02: load -> filter -> sort -> undo -> undo ------------------
    sid = new_session(frame([3, 1, 4, 2]))
    svc.commit(sid, "filter", lambda d: pp.filter_rows(d, [{"column": "a", "operator": ">", "value": 1}]))
    svc.commit(sid, "sort", lambda d: pp.sort_data(d, [("a", True)]))
    r = svc.undo(sid)
    ok1 = r.rows == 3
    r = svc.undo(sid)
    ok2 = r.rows == 4
    check("F-02", ok1 and ok2, f"undo1={ok1}, undo2={ok2}")

    # ---- F-03: load -> filter -> undo -> redo --------------------------
    sid = new_session(frame([1, 2, 3, 4]))
    svc.commit(sid, "filter", lambda d: pp.filter_rows(d, [{"column": "a", "operator": ">", "value": 2}]))
    svc.undo(sid)
    r = svc.redo(sid)
    check("F-03", r.rows == 2, f"redo={r.rows} (expect 2)")

    # ---- F-04: a new mutation cuts the redo branch ---------------------
    sid = new_session(frame([1, 2, 3, 4]))
    svc.commit(sid, "filter", lambda d: pp.filter_rows(d, [{"column": "a", "operator": ">", "value": 2}]))
    svc.undo(sid)
    svc.commit(sid, "filter", lambda d: pp.filter_rows(d, [{"column": "a", "operator": ">", "value": 1}]))
    check("F-04", not svc.sessions[sid].history.can_redo(), "redo branch cleared")

    # ---- F-05: 6 mutation -> undo giữa checkpoint ----------------------
    sid = new_session(frame(list(range(10))))
    for i in range(6):
        svc.commit(sid, "filter", lambda d, i=i: pp.filter_rows(d, [{"column": "a", "operator": ">=", "value": i}]))
    before = svc.sessions[sid].frame().height
    r = svc.undo(sid)
    check("F-05", r.rows == before + 1, f"{before} -> {r.rows} (expect {before + 1})")

    # ---- F-06: undo qua ranh giới checkpoint ---------------------------
    sid = new_session(frame(list(range(20))))
    for i in range(7):
        svc.commit(sid, "filter", lambda d, i=i: pp.filter_rows(d, [{"column": "a", "operator": ">=", "value": i}]))
    seq = []
    for _ in range(7):
        seq.append(svc.undo(sid).rows)
    check("F-06", seq == [15, 16, 17, 18, 19, 20, 20], f"seq={seq}")

    # ---- F-07: group -> undo -------------------------------------------
    sid = new_session(pl.DataFrame({"g": ["x", "x", "y"], "v": [1, 2, 3]}))
    svc.commit(sid, "group_by", lambda d: pp.group_by_aggregate(d, ["g"], {"v": "sum"}))
    grouped_cols = svc.sessions[sid].frame().columns
    r = svc.undo(sid)
    check(
        "F-07",
        grouped_cols == ["g", "v_sum"] and r.rows == 3,
        f"grouped={grouped_cols}, undo rows={r.rows}",
    )

    # ---- F-08: edit -> statistics (audit) -> undo ----------------------
    # The prototype has no audit log; only check that undo is unaffected.
    sid = new_session(frame([1, 2, 3, 4, 5, 6]))
    svc.commit(sid, "filter", lambda d: pp.filter_rows(d, [{"column": "a", "operator": ">", "value": 2}]))
    n_after = len(svc.sessions[sid].history.revisions)
    r = svc.undo(sid)
    check("F-08", r.rows == 6 and n_after == 2, f"revisions={n_after}, undo rows={r.rows}")

    # ---- F-11: auto-save off by default --------------------------------
    tmp = tempfile.mkdtemp()
    src = os.path.join(tmp, "input.csv")
    pl.DataFrame({"a": [1, 2, 3]}).write_csv(src)
    before = Path(src).read_bytes()
    sid = new_session(pl.read_csv(src), src)
    check("F-11a", svc.sessions[sid].autosave.enabled is False, "mặc định tắt")
    svc.commit(sid, "filter", lambda d: pp.filter_rows(d, [{"column": "a", "operator": ">", "value": 1}]))
    check("F-11", Path(src).read_bytes() == before, "file nguồn không đổi")

    # ---- F-12: auto-save after_operation/overwrite ---------------------
    tmp = tempfile.mkdtemp()
    src = os.path.join(tmp, "input.csv")
    pl.DataFrame({"a": [1, 2, 3]}).write_csv(src)
    sid = new_session(pl.read_csv(src), src)
    svc.sessions[sid].autosave = pp.AutoSaveConfig(
        enabled=True, mode="after_operation", strategy="overwrite"
    )
    svc.commit(sid, "filter", lambda d: pp.filter_rows(d, [{"column": "a", "operator": ">", "value": 1}]))
    saved = pl.read_csv(src)["a"].to_list()
    check("F-12", saved == [2, 3], f"saved={saved}")

    # ---- F-13: undo với auto-save bật ----------------------------------
    svc.undo(sid)
    saved = pl.read_csv(src)["a"].to_list()
    check("F-13", saved == [1, 2, 3], f"after undo={saved}")

    # ---- F-14: two sessions writing the same target --------------------
    tmp = tempfile.mkdtemp()
    target = os.path.join(tmp, "shared.csv")
    pl.DataFrame({"a": [1]}).write_csv(target)
    s1 = new_session(pl.DataFrame({"a": [1]}), target)
    s2 = new_session(pl.DataFrame({"a": [2]}), target)
    for s in (s1, s2):
        svc.sessions[s].autosave = pp.AutoSaveConfig(
            enabled=True, mode="after_operation", strategy="overwrite"
        )
    r1 = svc.commit(s1, "filter", lambda d: pp.filter_rows(d, [{"column": "a", "operator": ">=", "value": 1}]))
    r2 = svc.commit(s2, "filter", lambda d: pp.filter_rows(d, [{"column": "a", "operator": ">=", "value": 1}]))
    check(
        "F-14",
        r1.save is not None and r1.save.success and r2.save is not None and not r2.save.success,
        f"s1={r1.save and r1.save.success}, s2={r2.save and r2.save.code}",
    )

    # ---- F-15: file modified externally before save --------------------
    tmp = tempfile.mkdtemp()
    target = os.path.join(tmp, "ext.csv")
    pl.DataFrame({"a": [1]}).write_csv(target)
    sid = new_session(pl.DataFrame({"a": [1]}), target)
    coord.remember(target)
    Path(target).write_text("a\n999\n")
    svc.sessions[sid].autosave = pp.AutoSaveConfig(
        enabled=True, mode="after_operation", strategy="overwrite"
    )
    r = svc.commit(sid, "filter", lambda d: pp.filter_rows(d, [{"column": "a", "operator": ">=", "value": 1}]))
    check(
        "F-15",
        r.save is not None and not r.save.success and Path(target).read_text() == "a\n999\n",
        f"code={r.save and r.save.code}, file preserved",
    )

    # ---- F-22: filter mode or ------------------------------------------
    sid = new_session(frame([1, 2, 3, 4]))
    r = svc.commit(
        sid,
        "filter",
        lambda d: pp.filter_rows(
            d,
            [
                {"column": "a", "operator": "==", "value": 1},
                {"column": "a", "operator": "==", "value": 2},
            ],
            mode="or",
        ),
    )
    check("F-22", r.rows == 2, f"or-filter={r.rows}")

    # ---- F-52: rename creates a duplicate name -------------------------
    sid = new_session(pl.DataFrame({"a": [1], "b": [2]}))
    try:
        svc.commit(sid, "rename", lambda d: pp.rename_columns(d, {"a": "b"}))
        ok = False
    except ValueError as exc:
        ok = "duplicate_column_names" in str(exc)
    check("F-52", ok, "rename trùng bị từ chối")

    # ---- F-55: preview limited to 5 rows -------------------------------
    big = pl.DataFrame({"a": list(range(100))})
    check("F-55", len(pp.preview(big, 5)) == 5, "preview 5 dòng")

    # ---- F-76: non-finite becomes null ---------------------------------
    df = pl.DataFrame({"x": [1.0, float("inf"), float("-inf")]})
    p = pp.preview(df, 5)
    check("F-76", p[1]["x"] is None and p[2]["x"] is None, f"preview={p}")

    print()
    failed = [r for r in RESULTS if not r[1]]
    print(f"Tổng: {len(RESULTS)} ca, {len(RESULTS) - len(failed)} pass, {len(failed)} fail")
    return 0 if not failed else 1


if __name__ == "__main__":
    sys.exit(main())
