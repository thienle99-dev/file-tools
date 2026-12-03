"""Verify the baseline patch meets the contract (Phase 0, acceptance condition).

Run: `.venv/bin/python benchmarks/python/verify_patch.py` from the Python checkout,
or point PYTHONPATH at the checkout. This script does NOT modify the original
checkout; every file it writes goes to a temp directory.

Each case corresponds to fixture F-xx in docs/contracts/behavior-contract.md §8.1.
"""

from __future__ import annotations

import asyncio
import os
import sys
import tempfile
from pathlib import Path

import pandas as pd

RESULTS: list[tuple[str, bool, str]] = []


def check(fixture_id: str, ok: bool, detail: str = "") -> None:
    RESULTS.append((fixture_id, ok, detail))
    mark = "PASS" if ok else "FAIL"
    print(f"[{mark}] {fixture_id} {detail}")


async def main() -> int:
    from src.csv_editor.models.csv_session import CSVSession, SessionManager, get_session_manager
    from src.csv_editor.models.data_models import ExportFormat, OperationType
    from src.csv_editor.tools import analytics, io_operations, transformations, validation

    import baseline_patch

    report = baseline_patch.apply()
    print("Patch applied:", ", ".join(report["changed"]))
    print()

    mgr = get_session_manager()

    def new_session(df: pd.DataFrame, file_path: str | None = None) -> CSVSession:
        s = CSVSession(enable_history=True)
        s.load_data(df, file_path)
        mgr.sessions[s.session_id] = s
        return s

    # ---- F-01: load -> filter -> undo -----------------------------------
    s = new_session(pd.DataFrame({"a": [1, 2, 3, 4, 5]}))
    await transformations.filter_rows(s.session_id, [{"column": "a", "operator": ">", "value": 1}])
    after_filter = len(s.df)
    await s.undo()
    check("F-01", after_filter == 4 and len(s.df) == 5,
          f"filter={after_filter}, undo={len(s.df)} (expect 4 -> 5)")

    # ---- F-02: load -> filter -> sort -> undo -> undo -------------------
    s = new_session(pd.DataFrame({"a": [3, 1, 4, 2]}))
    await transformations.filter_rows(s.session_id, [{"column": "a", "operator": ">", "value": 1}])
    await transformations.sort_data(s.session_id, ["a"])
    await s.undo()
    ok1 = s.df["a"].tolist() == [3, 4, 2]
    await s.undo()
    ok2 = s.df["a"].tolist() == [3, 1, 4, 2]
    check("F-02", ok1 and ok2, f"after undo1={s.df['a'].tolist()}")

    # ---- F-03: load -> filter -> undo -> redo ---------------------------
    s = new_session(pd.DataFrame({"a": [1, 2, 3, 4]}))
    await transformations.filter_rows(s.session_id, [{"column": "a", "operator": ">", "value": 2}])
    await s.undo()
    await s.redo()
    check("F-03", s.df["a"].tolist() == [3, 4], f"redo={s.df['a'].tolist()} (expect [3,4])")

    # ---- F-04: load -> filter -> undo -> mutation mới -------------------
    s = new_session(pd.DataFrame({"a": [1, 2, 3, 4]}))
    await transformations.filter_rows(s.session_id, [{"column": "a", "operator": ">", "value": 2}])
    await s.undo()
    await transformations.filter_rows(s.session_id, [{"column": "a", "operator": ">", "value": 1}])
    check("F-04", not s.history_manager.can_redo(), "redo branch cleared")

    # ---- F-05: 6 mutation -> undo giữa checkpoint -----------------------
    s = new_session(pd.DataFrame({"a": list(range(10))}))
    for i in range(6):
        await transformations.filter_rows(
            s.session_id, [{"column": "a", "operator": ">=", "value": i}]
        )
    before = len(s.df)
    await s.undo()
    check("F-05", len(s.df) == before + 1,
          f"6 filters -> {before} rows, undo -> {len(s.df)} (expect {before + 1})")

    # ---- F-06: undo qua ranh giới checkpoint (snapshot_interval cũ = 5) --
    # 7 filters a>=i: i=0 does not change the data, so only 6 revisions actually change.
    # Undo does not go past the `load` revision (root revision).
    s = new_session(pd.DataFrame({"a": list(range(20))}))
    for i in range(7):
        await transformations.filter_rows(
            s.session_id, [{"column": "a", "operator": ">=", "value": i}]
        )
    seq = []
    for _ in range(7):
        await s.undo()
        seq.append(len(s.df))
    check("F-06", seq == [15, 16, 17, 18, 19, 20, 20],
          f"undo sequence={seq} (expect 15..20 then 20 at load floor)")

    # ---- F-07: group -> undo -------------------------------------------
    s = new_session(pd.DataFrame({"g": ["x", "x", "y"], "v": [1, 2, 3]}))
    await analytics.group_by_aggregate(s.session_id, ["g"], {"v": "sum"})
    grouped_cols = s.df.columns.tolist()
    await s.undo()
    check("F-07", grouped_cols == ["g", "v_sum"] and s.df.columns.tolist() == ["g", "v"]
          and len(s.df) == 3,
          f"grouped={grouped_cols}, undo cols={s.df.columns.tolist()}, rows={len(s.df)}")

    # ---- F-08: edit -> statistics -> undo ------------------------------
    s = new_session(pd.DataFrame({"a": [1, 2, 3, 4, 5, 6]}))
    await transformations.filter_rows(s.session_id, [{"column": "a", "operator": ">", "value": 2}])
    await analytics.get_statistics(s.session_id)
    n_after_stats = len(s.history_manager.operations)
    await s.undo()
    check("F-08", len(s.df) == 6 and n_after_stats == 2,
          f"history after stats={n_after_stats} (expect 2: load+filter), undo rows={len(s.df)}")

    # ---- F-09: edit -> statistics -> undo -> redo ----------------------
    s = new_session(pd.DataFrame({"a": [1, 2, 3, 4, 5, 6]}))
    await transformations.filter_rows(s.session_id, [{"column": "a", "operator": ">", "value": 2}])
    await analytics.get_statistics(s.session_id)
    await s.undo()
    await s.redo()
    check("F-09", len(s.df) == 4, f"redo rows={len(s.df)} (expect 4)")

    # ---- F-10: edit -> export -> undo ----------------------------------
    tmp = tempfile.mkdtemp()
    s = new_session(pd.DataFrame({"a": [1, 2, 3, 4]}))
    await transformations.filter_rows(s.session_id, [{"column": "a", "operator": ">", "value": 1}])
    await io_operations.export_csv(s.session_id, os.path.join(tmp, "e.csv"), ExportFormat.CSV)
    n_after_export = len(s.history_manager.operations)
    await s.undo()
    check("F-10", n_after_export == 2 and len(s.df) == 4,
          f"history after export={n_after_export} (expect 2), undo rows={len(s.df)}")

    # ---- F-11: first mutation with auto-save off -----------------------
    tmp = tempfile.mkdtemp()
    src = os.path.join(tmp, "input.csv")
    pd.DataFrame({"a": [1, 2, 3]}).to_csv(src, index=False)
    before = Path(src).read_bytes()
    s = new_session(pd.read_csv(src), src)
    check("F-11a", s.auto_save_config.enabled is False,
          f"default enabled={s.auto_save_config.enabled} (expect False)")
    await transformations.filter_rows(s.session_id, [{"column": "a", "operator": ">", "value": 1}])
    await asyncio.sleep(0.05)
    check("F-11", Path(src).read_bytes() == before, "source file unchanged with auto-save off")

    # ---- F-12: auto-save after_operation/overwrite ---------------------
    tmp = tempfile.mkdtemp()
    src = os.path.join(tmp, "input.csv")
    pd.DataFrame({"a": [1, 2, 3]}).to_csv(src, index=False)
    s = new_session(pd.read_csv(src), src)
    await s.enable_auto_save(
        {"enabled": True, "mode": "after_operation", "strategy": "overwrite"}
    )
    await transformations.filter_rows(s.session_id, [{"column": "a", "operator": ">", "value": 1}])
    saved = pd.read_csv(src)
    check("F-12", saved["a"].tolist() == [2, 3], f"saved={saved['a'].tolist()} (expect [2,3])")

    # ---- F-13: undo với auto-save bật ----------------------------------
    await s.undo()
    saved = pd.read_csv(src)
    check("F-13", saved["a"].tolist() == [1, 2, 3], f"after undo saved={saved['a'].tolist()}")

    # ---- F-14: two sessions writing the same target --------------------
    tmp = tempfile.mkdtemp()
    target = os.path.join(tmp, "shared.csv")
    pd.DataFrame({"a": [1]}).to_csv(target, index=False)
    s1 = new_session(pd.DataFrame({"a": [1]}), target)
    s2 = new_session(pd.DataFrame({"a": [2]}), target)
    await s1.enable_auto_save({"enabled": True, "mode": "after_operation", "strategy": "overwrite"})
    await s2.enable_auto_save({"enabled": True, "mode": "after_operation", "strategy": "overwrite"})
    r1 = await s1.trigger_auto_save_if_needed()
    r2 = await s2.trigger_auto_save_if_needed()
    check("F-14", r1 and r1.get("success") and r2 and not r2.get("success")
          and r2.get("code") == "file_conflict",
          f"s1={r1 and r1.get('success')}, s2={r2 and r2.get('code')}")

    # ---- F-15: file modified externally before save --------------------
    tmp = tempfile.mkdtemp()
    target = os.path.join(tmp, "ext.csv")
    pd.DataFrame({"a": [1]}).to_csv(target, index=False)
    s = new_session(pd.DataFrame({"a": [1]}), target)
    baseline_patch.COORDINATOR.remember(target)
    Path(target).write_text("a\n999\n")
    await s.enable_auto_save({"enabled": True, "mode": "after_operation", "strategy": "overwrite"})
    r = await s.trigger_auto_save_if_needed()
    check("F-15", r and not r.get("success") and r.get("code") == "file_conflict"
          and Path(target).read_text() == "a\n999\n",
          f"code={r and r.get('code')}, file preserved={Path(target).read_text() == 'a' + chr(10) + '999' + chr(10)}")

    # ---- F-16: one-off export releases ownership -----------------------
    tmp = tempfile.mkdtemp()
    s = new_session(pd.DataFrame({"a": [1, 2]}))
    out = os.path.join(tmp, "once.csv")
    await io_operations.export_csv(s.session_id, out, ExportFormat.CSV)
    key = baseline_patch._path_key(out)
    check("F-16", key not in baseline_patch.COORDINATOR._owners, "owner released after one-shot export")

    # ---- F-22: filter mode or ------------------------------------------
    s = new_session(pd.DataFrame({"a": [1, 2, 3, 4]}))
    r = await transformations.filter_rows(
        s.session_id,
        [{"column": "a", "operator": "==", "value": 1},
         {"column": "a", "operator": "==", "value": 2}],
        mode="or",
    )
    check("F-22", r["rows_after"] == 2, f"or-filter rows={r['rows_after']} (expect 2)")

    # ---- F-25: value_counts null vs "NaN" ------------------------------
    s = new_session(pd.DataFrame({"c": ["NaN", "x", None, "x"]}))
    r = await analytics.get_value_counts(s.session_id, "c")
    check("F-25", r["value_counts"].get("x") == 2 and len(r["value_counts"]) == 3,
          f"value_counts={r['value_counts']} (expect 3 distinct keys)")

    # ---- F-26: load_csv_from_content has_header=False ------------------
    r = await io_operations.load_csv_from_content("1,2\n3,4", has_header=False)
    check("F-26", r.get("success") is True, f"no-header load success={r.get('success')}")

    # =====================================================================
    # Mở rộng: F-31…F-58
    # =====================================================================

    # ---- F-56: filter after drop null does not lose rows ---------------
    s = new_session(pd.DataFrame({"x": [None, 2, 3]}))
    await transformations.fill_missing_values(s.session_id, "drop")
    r = await transformations.filter_rows(
        s.session_id, [{"column": "x", "operator": "==", "value": 3}]
    )
    check("F-56", r["rows_after"] == 1 and s.df["x"].tolist() == [3],
          f"rows_after={r['rows_after']}, values={s.df['x'].tolist()} (expect [3])")

    # ---- F-23: forward/backward fill ----------------------------------
    s = new_session(pd.DataFrame({"x": [1.0, None, None, 4.0]}))
    r = await transformations.fill_missing_values(s.session_id, "forward")
    ok_fwd = r.get("success") and s.df["x"].tolist() == [1.0, 1.0, 1.0, 4.0]
    s = new_session(pd.DataFrame({"x": [1.0, None, None, 4.0]}))
    r = await transformations.fill_missing_values(s.session_id, "backward")
    ok_bwd = r.get("success") and s.df["x"].tolist() == [1.0, 4.0, 4.0, 4.0]
    check("F-23", ok_fwd and ok_bwd, f"forward={ok_fwd}, backward={ok_bwd}")

    # ---- F-42: bool cast by token table --------------------------------
    s = new_session(pd.DataFrame({"b": ["false", "0", "true", ""]}))
    r = await transformations.change_column_type(s.session_id, "b", "bool")
    vals = s.df["b"].tolist() if r.get("success") else None
    check("F-42", r.get("success") and vals[0] is False and vals[1] is False
          and vals[2] is True and pd.isna(vals[3]),
          f"bool cast={vals} (expect [False, False, True, NA])")

    # ---- F-52: rename creates a duplicate name -------------------------
    s = new_session(pd.DataFrame({"a": [1], "b": [2]}))
    r = await transformations.rename_columns(s.session_id, {"a": "b"})
    check("F-52a", not r.get("success") and r.get("code") == "duplicate_column_names",
          f"rename a->b rejected={not r.get('success')}")
    s = new_session(pd.DataFrame({"a": [1], "b": [2]}))
    r = await transformations.rename_columns(s.session_id, {"a": "b", "b": "a"})
    check("F-52b", r.get("success") and s.df.columns.tolist() == ["b", "a"],
          f"swap allowed={r.get('success')}, cols={s.df.columns.tolist()}")

    # ---- F-39: quality on a 0-row frame -------------------------------
    s = new_session(pd.DataFrame({"x": [1, 2, 3]}))
    await transformations.filter_rows(s.session_id, [{"column": "x", "operator": ">", "value": 99}])
    r = await validation.check_data_quality(s.session_id)
    check("F-39", not r.get("success") and r.get("code") == "empty_dataframe",
          f"empty quality code={r.get('code')}")

    # ---- F-40: quality with an unknown rule ----------------------------
    s = new_session(pd.DataFrame({"x": [1, 2, 3]}))
    r = await validation.check_data_quality(s.session_id, [{"type": "typo"}])
    check("F-40", not r.get("success") and r.get("code") == "unsupported_rule",
          f"unknown rule code={r.get('code')}")

    # ---- F-80: quality tham chiếu cột thiếu ---------------------------
    s = new_session(pd.DataFrame({"x": [1, 2, 3]}))
    r = await validation.check_data_quality(
        s.session_id, [{"type": "uniqueness", "column": "khong_ton_tai"}]
    )
    check("F-80", not r.get("success") and r.get("code") == "column_not_found",
          f"missing column code={r.get('code')}")

    # ---- F-78: find_anomalies unknown method / sensitivity outside [0,1] ---
    s = new_session(pd.DataFrame({"x": [1, 2, 3]}))
    r = await validation.find_anomalies(s.session_id, methods=["typo"])
    ok_m = not r.get("success") and r.get("code") == "unsupported_method"
    r = await validation.find_anomalies(s.session_id, sensitivity=-1)
    ok_s = not r.get("success") and r.get("code") == "sensitivity_out_of_range"
    check("F-78", ok_m and ok_s, f"method={ok_m}, sensitivity={ok_s}")

    # ---- F-77: find_anomalies với null --------------------------------
    s = new_session(pd.DataFrame({"x": [1, None, 2, 100]}))
    try:
        r = await validation.find_anomalies(s.session_id)
        check("F-77", isinstance(r, dict), f"no crash, success={r.get('success')}")
    except Exception as exc:  # noqa: BLE001
        check("F-77", False, f"crash: {type(exc).__name__}: {exc}")

    # ---- F-62: load with a nonexistent session ID ----------------------
    tmp = tempfile.mkdtemp()
    src = os.path.join(tmp, "a.csv")
    pd.DataFrame({"a": [1]}).to_csv(src, index=False)
    r = await io_operations.load_csv(src, session_id="khong-ton-tai")
    check("F-62", not r.get("success") and "invalid_session" in str(r.get("error")),
          f"invalid session error={str(r.get('error'))[:50]}")

    # ---- F-63: parse failure does not consume quota --------------------
    tmp = tempfile.mkdtemp()
    empty = os.path.join(tmp, "empty.csv")
    Path(empty).write_text("")
    before = len(get_session_manager().sessions)
    r = await io_operations.load_csv(empty)
    after = len(get_session_manager().sessions)
    check("F-63", not r.get("success") and after == before,
          f"parse failed={not r.get('success')}, sessions {before}->{after}")

    # ---- F-55: preview limited to 5 rows -------------------------------
    tmp = tempfile.mkdtemp()
    big = os.path.join(tmp, "big.csv")
    pd.DataFrame({"a": range(100)}).to_csv(big, index=False)
    r = await io_operations.load_csv(big)
    preview_len = len(r.get("data", {}).get("preview", []))
    check("F-55", preview_len == 5 and r["data"]["shape"][0] == 100,
          f"preview={preview_len} dòng, shape={r['data']['shape']} (expect 5, 100)")

    # ---- F-57: load from content drops the old overwrite target --------
    tmp = tempfile.mkdtemp()
    src = os.path.join(tmp, "orig.csv")
    pd.DataFrame({"a": [1]}).to_csv(src, index=False)
    s = new_session(pd.read_csv(src), src)
    await io_operations.load_csv_from_content("a\n9\n", session_id=s.session_id)
    check("F-57", s.file_path is None and s.auto_save_manager.original_file_path is None,
          f"file_path={s.file_path}, original={s.auto_save_manager.original_file_path}")

    # ---- F-58: một timer auto-save mỗi session ------------------------
    s = new_session(pd.DataFrame({"a": [1]}))
    await s.enable_auto_save({"enabled": True, "mode": "periodic", "strategy": "backup",
                              "interval_seconds": 3600})
    first = s.auto_save_manager.periodic_task
    await s.enable_auto_save({"enabled": True, "mode": "periodic", "strategy": "backup",
                              "interval_seconds": 3600})
    second = s.auto_save_manager.periodic_task
    await s.disable_auto_save()
    check("F-58", first is not None and first is not second and first.cancelled(),
          f"old timer cancelled={first.cancelled() if first else None}")

    # ---- F-71: two auto-named exports in the same second --------------
    s = new_session(pd.DataFrame({"a": [1, 2]}))
    r1 = await io_operations.export_csv(s.session_id, None, ExportFormat.CSV)
    r2 = await io_operations.export_csv(s.session_id, None, ExportFormat.CSV)
    p1 = r1.get("data", {}).get("file_path")
    p2 = r2.get("data", {}).get("file_path")
    check("F-71", p1 and p2 and p1 != p2, f"distinct paths={p1 != p2}")

    # ---- F-72: overwrite with the wrong format -------------------------
    tmp = tempfile.mkdtemp()
    src = os.path.join(tmp, "src.csv")
    pd.DataFrame({"a": [1]}).to_csv(src, index=False)
    before_bytes = Path(src).read_bytes()
    s = new_session(pd.read_csv(src), src)
    await s.enable_auto_save({"enabled": True, "mode": "after_operation",
                              "strategy": "overwrite", "format": "json"})
    r = await s.trigger_auto_save_if_needed()
    check("F-72", r and not r.get("success") and Path(src).read_bytes() == before_bytes,
          f"rejected={r and not r.get('success')}, bytes preserved={Path(src).read_bytes() == before_bytes}")

    # ---- F-73: backup cleanup does not delete files outside the list ---
    tmp = tempfile.mkdtemp()
    s = new_session(pd.DataFrame({"a": [1]}))
    note = Path(tmp) / f"note_{s.session_id}.txt"
    note.write_text("ghi chú quan trọng")
    await s.enable_auto_save({"enabled": True, "mode": "after_operation",
                              "strategy": "backup", "backup_dir": tmp, "max_backups": 1})
    for _ in range(3):
        await s.trigger_auto_save_if_needed()
    check("F-73", note.exists(), f"note file preserved={note.exists()}")

    # ---- F-74: export_history with an unknown format -------------------
    from src.csv_editor.tools import history_operations

    s = new_session(pd.DataFrame({"a": [1]}))
    tmp = tempfile.mkdtemp()
    target = os.path.join(tmp, "hist.xml")
    try:
        r = await history_operations.export_history(s.session_id, target, "xml")
        ok = not r.get("success")
    except ValueError:
        ok = True
    check("F-74", ok and not Path(target).exists(),
          f"rejected={ok}, no file={not Path(target).exists()}")

    # ---- F-66: capabilities khớp registry -----------------------------
    from src.csv_editor import server as server_mod

    info = await server_mod.get_server_info(None)
    analysis = info["capabilities"]["data_analysis"]
    check("F-66", "get_correlation_matrix" in analysis and "get_value_counts" in analysis,
          f"data_analysis={analysis}")

    # ---- F-76: resource data does not emit Infinity --------------------
    s = new_session(pd.DataFrame({"x": [1.0, float("inf"), float("-inf")]}))
    payload = await server_mod.get_csv_data(s.session_id)
    import json as _json

    try:
        _json.dumps(payload, allow_nan=False)
        ok_json = True
    except ValueError:
        ok_json = False
    check("F-76", ok_json, f"strict JSON serializable={ok_json}")

    # ---- F-75: resource data exceeds the cap ---------------------------
    s = new_session(pd.DataFrame({"x": range(20_000)}))
    payload = await server_mod.get_csv_data(s.session_id)
    check("F-75", payload.get("error") == "resource_too_large",
          f"error={payload.get('error')}")

    # ---- F-24: str cast keeps null as null ------------------------------
    s = new_session(pd.DataFrame({"c": ["x", None, "z"]}))
    r = await transformations.change_column_type(s.session_id, "c", "str")
    vals = s.df["c"].tolist() if r.get("success") else None
    check("F-24", r.get("success") and vals[0] == "x" and pd.isna(vals[1]) and vals[2] == "z",
          f"cast str={vals} (expect ['x', NA, 'z'], không phải 'nan')")

    # ---- F-19/F-20/F-21: formula grammar -------------------------------
    s = new_session(pd.DataFrame({"a": [1, 2], "b": [3, 4]}))
    r = await transformations.add_column(s.session_id, "c", formula="a + b")
    ok_supported = r.get("success") and s.df["c"].tolist() == [4, 6]

    s = new_session(pd.DataFrame({"a": [1, 2]}))
    r = await transformations.add_column(s.session_id, "c", formula="a.sum()")
    # Contract: must return unknown_function. Currently df.eval runs it.
    rejected_aggregate = not r.get("success")

    s = new_session(pd.DataFrame({"a": [1, 2]}))
    r = await transformations.add_column(s.session_id, "c", formula="a if a > 1 else 0")
    rejected_ifexp = not r.get("success")

    check("F-19a", ok_supported, f"a+b supported={ok_supported}")
    check("F-20c", rejected_aggregate,
          f"a.sum() rejected={rejected_aggregate} (contract yêu cầu từ chối)")
    check("F-20a", rejected_ifexp, f"IfExp rejected={rejected_ifexp}")

    # =====================================================================
    # Regression fixtures for the independent review (R-01…R-10)
    # =====================================================================

    # ---- R-01: two concurrent writes by the same owner are serialized ---
    tmp = tempfile.mkdtemp()
    target = os.path.join(tmp, "concurrent.csv")
    s = new_session(pd.DataFrame({"a": [0]}), target)
    owner = f"csv:{s.session_id}"

    async def _w(val: int) -> None:
        def _writer(t: Path) -> None:
            import time as _t

            _t.sleep(0.01)
            t.write_text(f"a\n{val}\n")

        await baseline_patch.COORDINATOR.write(target, owner, _writer)

    await asyncio.gather(*[_w(i) for i in range(1, 6)])
    final = Path(target).read_text().strip().splitlines()[-1]
    fp = baseline_patch.COORDINATOR._fingerprints.get(
        baseline_patch._path_key(target)
    )
    actual_fp = baseline_patch._fingerprint_bytes(Path(target))
    check("R-01", fp == actual_fp,
          f"final={final}, fingerprint khớp nội dung={fp == actual_fp}")

    # ---- R-02: closing a session releases write ownership --------------
    tmp = tempfile.mkdtemp()
    target = os.path.join(tmp, "close.csv")
    pd.DataFrame({"a": [1]}).to_csv(target, index=False)
    s1 = new_session(pd.DataFrame({"a": [1]}), target)
    await s1.enable_auto_save({"enabled": True, "mode": "after_operation",
                               "strategy": "overwrite"})
    await s1.trigger_auto_save_if_needed()
    key = baseline_patch._path_key(target)
    held = key in baseline_patch.COORDINATOR._owners
    await get_session_manager().remove_session(s1.session_id)
    released = key not in baseline_patch.COORDINATOR._owners
    check("R-02", held and released, f"held={held}, released sau close={released}")

    # ---- R-03: export to the session's own target does not release ownership ---
    tmp = tempfile.mkdtemp()
    target = os.path.join(tmp, "own_target.csv")
    pd.DataFrame({"a": [1]}).to_csv(target, index=False)
    s = new_session(pd.DataFrame({"a": [1]}), target)
    await s.enable_auto_save({"enabled": True, "mode": "after_operation",
                              "strategy": "overwrite"})
    await s.trigger_auto_save_if_needed()
    key = baseline_patch._path_key(target)
    before_export = key in baseline_patch.COORDINATOR._owners
    await io_operations.export_csv(s.session_id, target, ExportFormat.CSV)
    after_export = key in baseline_patch.COORDINATOR._owners
    check("R-03", before_export and after_export,
          f"giữ quyền sau export cùng đích={after_export}")

    # ---- R-04: auto-save failure after commit is reported --------------
    tmp = tempfile.mkdtemp()
    target = os.path.join(tmp, "failsave.csv")
    pd.DataFrame({"a": [1]}).to_csv(target, index=False)
    s = new_session(pd.DataFrame({"a": [1, 2, 3]}), target)
    await s.enable_auto_save({"enabled": True, "mode": "after_operation",
                              "strategy": "overwrite"})
    # Cause a real conflict: another owner acquires the target first.
    key = baseline_patch._path_key(target)
    await baseline_patch.COORDINATOR.acquire(target, "csv:other")
    r = await transformations.filter_rows(
        s.session_id, [{"column": "a", "operator": ">", "value": 1}]
    )
    await baseline_patch.COORDINATOR.release(target, "csv:other")
    save = r.get("save") or {}
    check("R-04", r.get("success") and save.get("success") is False
          and save.get("dirty") is True and save.get("revision_id"),
          f"mutation success={r.get('success')}, save={save}")

    # ---- R-05: auto-save Excel produces a readable artifact ------------
    tmp = tempfile.mkdtemp()
    target = os.path.join(tmp, "book.xlsx")
    s = new_session(pd.DataFrame({"a": [1, 2]}), target)
    await s.enable_auto_save({"enabled": True, "mode": "after_operation",
                              "strategy": "overwrite", "format": "excel"})
    r = await s.trigger_auto_save_if_needed()
    ok_excel = False
    if r and r.get("success"):
        try:
            back = pd.read_excel(target)
            ok_excel = back["a"].tolist() == [1, 2]
        except Exception:  # noqa: BLE001
            ok_excel = False
    check("R-05", ok_excel, f"excel save={r and r.get('success')}, đọc lại={ok_excel}")

    # ---- R-06: analytics audit has its own entry, redo intact ----------
    s = new_session(pd.DataFrame({"a": [1, 2, 3, 4]}))
    await transformations.filter_rows(s.session_id, [{"column": "a", "operator": ">", "value": 1}])
    await s.undo()
    redo_before = s.history_manager.can_redo()
    await analytics.get_statistics(s.session_id)
    audit_len = len(s.history_manager.audit)
    redo_after = s.history_manager.can_redo()
    check("R-06", audit_len >= 1 and redo_before == redo_after,
          f"audit entries={audit_len}, redo giữ nguyên={redo_before == redo_after}")

    # ---- R-07: operation ID duy nhất qua retention --------------------
    s = new_session(pd.DataFrame({"a": list(range(10))}))
    s.history_manager.max_history = 5
    for i in range(12):
        await transformations.filter_rows(
            s.session_id, [{"column": "a", "operator": ">=", "value": i % 3}]
        )
    ids = [op["operation_id"] for op in s.history_manager.operations]
    check("R-07", len(ids) == len(set(ids)),
          f"{len(ids)} ID, duy nhất={len(ids) == len(set(ids))}")

    # ---- R-08: value_counts does not collide null with a literal -------
    s = new_session(pd.DataFrame({"c": [None, "<null>", "NaN", "NaN"]}))
    r = await analytics.get_value_counts(s.session_id, "c")
    typed = r.get("value_counts_typed") or []
    kinds = {(b["kind"], b["value"]) for b in typed}
    check("R-08", ("null", None) in kinds and ("string", "<null>") in kinds
          and ("string", "NaN") in kinds,
          f"buckets={sorted(kinds, key=str)}")

    # ---- R-09: export helper without a format uses CSV by default ------
    s = new_session(pd.DataFrame({"a": [1]}))
    tmp = tempfile.mkdtemp()
    out = os.path.join(tmp, "default.csv")
    try:
        r = await io_operations.export_csv(s.session_id, out)
        ok_default = r.get("success") and Path(out).exists()
    except Exception as exc:  # noqa: BLE001
        ok_default = False
    check("R-09", ok_default, f"default format CSV={ok_default}")

    # ---- R-10: hai hard link cùng inode nhận cùng owner ---------------
    tmp = tempfile.mkdtemp()
    a_path = os.path.join(tmp, "a.csv")
    b_path = os.path.join(tmp, "b.csv")
    pd.DataFrame({"a": [1]}).to_csv(a_path, index=False)
    try:
        os.link(a_path, b_path)
        key_a = baseline_patch.COORDINATOR._key(a_path)
        key_b = baseline_patch.COORDINATOR._key(b_path)
        ok_hardlink = key_a == key_b
    except OSError:
        ok_hardlink = True  # hệ không hỗ trợ hard link; bỏ qua
    check("R-10", ok_hardlink, f"hard link cùng key={ok_hardlink}")

    # =====================================================================
    # Fixture hồi quy cho self-review (S-01…S-06)
    # =====================================================================

    # ---- S-01: eviction releases write ownership -----------------------
    tmp = tempfile.mkdtemp()
    target = os.path.join(tmp, "evict.csv")
    pd.DataFrame({"a": [1]}).to_csv(target, index=False)
    m = SessionManager(max_sessions=1)
    s1 = CSVSession(enable_history=True)
    s1.load_data(pd.DataFrame({"a": [1]}), target)
    m.sessions[s1.session_id] = s1
    await s1.enable_auto_save({"enabled": True, "mode": "after_operation",
                               "strategy": "overwrite"})
    await s1.trigger_auto_save_if_needed()
    key = baseline_patch._path_key(target)
    held = key in baseline_patch.COORDINATOR._owners
    m.create_session()  # evict s1
    released = key not in baseline_patch.COORDINATOR._owners
    check("S-01", held and released, f"held={held}, released sau eviction={released}")

    # ---- S-02: clear_history keeps the anchor and hides the baseline ---
    s = new_session(pd.DataFrame({"a": [1, 2, 3]}))
    await transformations.filter_rows(s.session_id, [{"column": "a", "operator": ">", "value": 1}])
    rows_before_clear = len(s.df)
    s.history_manager.clear_history()
    hist = s.history_manager.get_history()
    hidden_ok = not any(h["operation_type"] == "clear_baseline" for h in hist)
    r = await s.undo()
    check("S-02", hidden_ok and r.get("success") and len(s.df) == rows_before_clear,
          f"ẩn baseline={hidden_ok}, undo sau clear={r.get('success')}, rows={len(s.df)}")

    # ---- S-03: undo reports save with revision_id ----------------------
    tmp = tempfile.mkdtemp()
    target = os.path.join(tmp, "undosave.csv")
    pd.DataFrame({"a": [1]}).to_csv(target, index=False)
    s = new_session(pd.DataFrame({"a": [1, 2, 3]}), target)
    await s.enable_auto_save({"enabled": True, "mode": "after_operation",
                              "strategy": "overwrite"})
    await transformations.filter_rows(s.session_id, [{"column": "a", "operator": ">", "value": 1}])
    r = await s.undo()
    save = r.get("save") or {}
    check("S-03", save.get("success") is True and save.get("revision_id"),
          f"undo save={save}")

    # ---- S-04: audit ID does not interleave with the operation ID range ---
    s = new_session(pd.DataFrame({"a": [1, 2, 3]}))
    await analytics.get_statistics(s.session_id)
    await transformations.filter_rows(s.session_id, [{"column": "a", "operator": ">", "value": 1}])
    audit_ids = [a["operation_id"] for a in s.history_manager.audit]
    op_ids = [o["operation_id"] for o in s.history_manager.operations]
    check("S-04", all("_audit_" in a for a in audit_ids)
          and all("_audit_" not in o for o in op_ids),
          f"audit={audit_ids}, ops={op_ids}")

    # ---- S-05: key stays stable after an external replace --------------
    tmp = tempfile.mkdtemp()
    t2 = os.path.join(tmp, "ino.csv")
    pd.DataFrame({"a": [1]}).to_csv(t2, index=False)
    k1 = baseline_patch.COORDINATOR._key(t2)
    os.remove(t2)
    pd.DataFrame({"a": [2]}).to_csv(t2, index=False)
    k2 = baseline_patch.COORDINATOR._key(t2)
    check("S-05", k1 == k2, f"key ổn định sau replace ngoài={k1 == k2}")

    # ---- S-06: write_locks does not grow unbounded ---------------------
    tmp = tempfile.mkdtemp()
    n0 = len(baseline_patch.COORDINATOR._write_locks)
    for i in range(30):
        p = os.path.join(tmp, f"f{i}.csv")
        await baseline_patch.COORDINATOR.write(
            p, "csv:tmp", lambda t: t.write_text("a\n1\n"), release_after=True
        )
    n1 = len(baseline_patch.COORDINATOR._write_locks)
    check("S-06", n1 - n0 <= 1, f"write_locks {n0} -> {n1} (không tăng theo số file)")

    # ---- R-11: eviction clears the write_lock too, not just the owner ---
    # Eviction used to only pop _owners, missing _write_locks → leaked lock.
    tmp = tempfile.mkdtemp()
    target = os.path.join(tmp, "evict_lock.csv")
    pd.DataFrame({"a": [1]}).to_csv(target, index=False)
    m = SessionManager(max_sessions=1)
    s1 = CSVSession(enable_history=True)
    s1.load_data(pd.DataFrame({"a": [1]}), target)
    m.sessions[s1.session_id] = s1
    await s1.enable_auto_save({"enabled": True, "mode": "after_operation",
                               "strategy": "overwrite"})
    await s1.trigger_auto_save_if_needed()
    key = baseline_patch._path_key(target)
    lock_before = key in baseline_patch.COORDINATOR._write_locks
    m.create_session()  # evict s1
    owner_gone = key not in baseline_patch.COORDINATOR._owners
    lock_gone = key not in baseline_patch.COORDINATOR._write_locks
    check("R-11", lock_before and owner_gone and lock_gone,
          f"lock trước={lock_before}, owner dọn={owner_gone}, lock dọn={lock_gone}")

    # ---- R-12: expired session is cleaned up when creating a new session (B-01) ---
    # Previously _cleanup_expired only marked, cleanup_marked_sessions was never
    # called → an expired session still held quota and write ownership.
    tmp = tempfile.mkdtemp()
    target = os.path.join(tmp, "ttl.csv")
    pd.DataFrame({"a": [1]}).to_csv(target, index=False)
    m = SessionManager(max_sessions=10)
    s1 = CSVSession(enable_history=True)
    s1.load_data(pd.DataFrame({"a": [1]}), target)
    m.sessions[s1.session_id] = s1
    await s1.enable_auto_save({"enabled": True, "mode": "after_operation",
                               "strategy": "overwrite"})
    await s1.trigger_auto_save_if_needed()
    key = baseline_patch._path_key(target)
    # Force the session to expire by moving last_accessed back past the TTL.
    from datetime import datetime, timedelta

    s1.last_accessed = datetime.utcnow() - timedelta(minutes=120)
    expired_sid = s1.session_id
    m.create_session()  # phải dọn session hết hạn
    ttl_gone = expired_sid not in m.sessions
    owner_gone = key not in baseline_patch.COORDINATOR._owners
    check("R-12", ttl_gone and owner_gone,
          f"session hết TTL dọn={ttl_gone}, owner dọn={owner_gone}")

    # ---- R-13: load_csv_from_content does not trigger auto-save twice (B-02) ---
    # Count how many times _save_callback is called when loading content with auto-save on.
    tmp = tempfile.mkdtemp()
    target = os.path.join(tmp, "content.csv")
    pd.DataFrame({"a": [1]}).to_csv(target, index=False)
    s = new_session(pd.DataFrame({"a": [1]}), target)
    await s.enable_auto_save({"enabled": True, "mode": "after_operation",
                              "strategy": "overwrite"})
    calls = {"n": 0}
    orig_cb = s._save_callback

    async def counting_cb(file_path, fmt, enc):  # type: ignore[no-untyped-def]
        calls["n"] += 1
        return await orig_cb(file_path, fmt, enc)

    s._save_callback = counting_cb  # type: ignore[method-assign]
    await io_operations.load_csv_from_content("a\n1\n2\n", session_id=s.session_id)
    check("R-13", calls["n"] <= 1,
          f"auto-save gọi {calls['n']} lần khi load content (phải <= 1)")

    # ---- R-14: closing a session while a save is running (F-18) --------
    # remove_session must wait for the target's write_lock before releasing the owner.
    tmp = tempfile.mkdtemp()
    target = os.path.join(tmp, "close_during_save.csv")
    pd.DataFrame({"a": [1]}).to_csv(target, index=False)
    m = SessionManager(max_sessions=10)
    s1 = CSVSession(enable_history=True)
    s1.load_data(pd.DataFrame({"a": [1]}), target)
    m.sessions[s1.session_id] = s1
    key = baseline_patch._path_key(target)
    await baseline_patch.COORDINATOR.acquire(target, f"csv:{s1.session_id}")

    import asyncio as _aio

    # Hold the write_lock manually to simulate a running write.
    lock = baseline_patch.COORDINATOR._write_lock(key)
    await lock.acquire()
    close_task = _aio.create_task(m.remove_session(s1.session_id))
    await _aio.sleep(0.05)
    owner_held_during_write = key in baseline_patch.COORDINATOR._owners
    close_done_early = close_task.done()
    lock.release()
    await close_task
    owner_released_after = key not in baseline_patch.COORDINATOR._owners
    check("R-14", owner_held_during_write and not close_done_early and owner_released_after,
          f"owner giữ trong lúc write={owner_held_during_write}, "
          f"close chờ lock={not close_done_early}, nhả sau={owner_released_after}")

    # ---- R-15: cancelling a request while a save is running (F-17) -----
    # A task cancelled at an await point after acquire must release the owner, not leak it.
    tmp = tempfile.mkdtemp()
    target = os.path.join(tmp, "cancel_save.csv")
    pd.DataFrame({"a": [1]}).to_csv(target, index=False)
    key = baseline_patch._path_key(target)
    await baseline_patch.COORDINATOR.acquire(target, "csv:cancel")
    # Hold the write_lock so write() stops at `async with lock`, simulating a running save.
    lock = baseline_patch.COORDINATOR._write_lock(key)
    await lock.acquire()

    async def do_write():  # type: ignore[no-untyped-def]
        await baseline_patch.COORDINATOR.write(
            target, "csv:cancel", lambda t: t.write_text("a\n1\n"), release_after=False
        )

    task = _aio.create_task(do_write())
    await _aio.sleep(0.05)
    owner_held_before_cancel = key in baseline_patch.COORDINATOR._owners
    task.cancel()
    try:
        await task
    except _aio.CancelledError:
        pass
    lock.release()
    owner_released_after_cancel = key not in baseline_patch.COORDINATOR._owners
    check("R-15", owner_held_before_cancel and owner_released_after_cancel,
          f"owner giữ trước huỷ={owner_held_before_cancel}, "
          f"nhả sau huỷ={owner_released_after_cancel}")

    print()
    failed = [r for r in RESULTS if not r[1]]
    print(f"Tổng: {len(RESULTS)} ca, {len(RESULTS) - len(failed)} pass, {len(failed)} fail")
    return 0 if not failed else 1


if __name__ == "__main__":
    sys.exit(asyncio.run(main()))
