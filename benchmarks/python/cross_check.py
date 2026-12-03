"""Cross-check the Python + Polars prototype against the Rust binary on the same input.

Purpose: confirm the two functionally equivalent configurations give the **same
result** on the same workload. This is a prerequisite before comparing speed.

Chạy:
    PYTHONPATH=benchmarks/.deps <python> benchmarks/python/cross_check.py
"""

from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

import polars as pl

sys.path.insert(0, str(Path(__file__).parent))
import polars_proto as pp

BIN = Path(__file__).resolve().parents[2] / "target" / "debug" / "file-tools"


class RustServer:
    """Minimal MCP client for the Rust binary."""

    def __init__(self) -> None:
        self.proc = subprocess.Popen(
            [str(BIN), "--transport", "stdio", "--log-level", "error"],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
            bufsize=1,
        )
        self.next_id = 1
        self._send(
            {
                "jsonrpc": "2.0",
                "id": 0,
                "method": "initialize",
                "params": {
                    "protocolVersion": "2026-07-28",
                    "capabilities": {},
                    "clientInfo": {"name": "cross", "version": "1"},
                },
            }
        )
        self._recv()
        self._send({"jsonrpc": "2.0", "method": "notifications/initialized", "params": {}})

    def _send(self, msg: dict) -> None:
        self.proc.stdin.write(json.dumps(msg) + "\n")
        self.proc.stdin.flush()

    def _recv(self) -> dict:
        return json.loads(self.proc.stdout.readline())

    def call(self, name: str, args: dict) -> dict:
        i = self.next_id
        self.next_id += 1
        self._send(
            {"jsonrpc": "2.0", "id": i, "method": "tools/call",
             "params": {"name": name, "arguments": args}}
        )
        r = self._recv()
        return r.get("result", {}).get("structuredContent", {})

    def close(self) -> None:
        self.proc.stdin.close()
        self.proc.terminate()
        try:
            self.proc.wait(timeout=5)
        except subprocess.TimeoutExpired:
            self.proc.kill()


def main() -> int:
    if not BIN.exists():
        print(f"Thiếu binary Rust: {BIN}. Chạy `cargo build` trước.")
        return 1

    tmp = tempfile.mkdtemp()
    csv = os.path.join(tmp, "data.csv")
    pl.DataFrame(
        {
            "name": ["An", "Binh", "Chi", "Dung", "Em"],
            "dept": ["Eng", "Eng", "Sales", "Sales", "Eng"],
            "salary": [100, 200, 150, 300, 250],
        }
    ).write_csv(csv)

    results: list[tuple[str, bool, str]] = []

    def check(name: str, ok: bool, detail: str = "") -> None:
        results.append((name, ok, detail))
        print(f"[{'PASS' if ok else 'FAIL'}] {name} {detail}")

    rust = RustServer()
    try:
        # --- load ---
        r_load = rust.call("load_csv", {"file_path": csv})
        sid = r_load["session_id"]

        coord = pp.WriteCoordinator()
        svc = pp.CsvService(coord)
        psid = svc.create()
        svc.load(psid, pl.read_csv(csv), csv)

        check(
            "load shape",
            r_load["rows"] == svc.sessions[psid].frame().height
            and r_load["columns"] == svc.sessions[psid].frame().width,
            f"rust={r_load['rows']}x{r_load['columns']}",
        )

        # --- filter ---
        cond = [{"column": "salary", "operator": ">", "value": 150}]
        r_f = rust.call("filter_rows", {"session_id": sid, "conditions": cond})
        p_f = svc.commit(psid, "filter", lambda d: pp.filter_rows(d, cond))
        check("filter rows", r_f["rows_after"] == p_f.rows, f"rust={r_f['rows_after']}, py={p_f.rows}")

        # --- undo ---
        r_u = rust.call("undo", {"session_id": sid})
        p_u = svc.undo(psid)
        check("undo rows", r_u["rows"] == p_u.rows, f"rust={r_u['rows']}, py={p_u.rows}")

        # --- redo ---
        r_r = rust.call("redo", {"session_id": sid})
        p_r = svc.redo(psid)
        check("redo rows", r_r["rows"] == p_r.rows, f"rust={r_r['rows']}, py={p_r.rows}")

        # --- sort ---
        specs = [{"column": "salary", "ascending": False}]
        r_s = rust.call("sort_data", {"session_id": sid, "columns": specs})
        p_s = svc.commit(psid, "sort", lambda d: pp.sort_data(d, [("salary", False)]))
        check("sort rows", r_s["rows"] == p_s.rows, f"rust={r_s['rows']}, py={p_s.rows}")

        # --- group ---
        r_g = rust.call(
            "group_by_aggregate",
            {"session_id": sid, "group_by": ["dept"], "aggregations": {"salary": "sum"}},
        )
        p_g = svc.commit(
            psid, "group_by", lambda d: pp.group_by_aggregate(d, ["dept"], {"salary": "sum"})
        )
        check("group rows", r_g["rows"] == p_g.rows, f"rust={r_g['rows']}, py={p_g.rows}")

        # --- group values must match ---
        rust_rows = sorted(
            (row["dept"], row["salary_sum"]) for row in r_g["data"]
        )
        py_rows = sorted(
            (row["dept"], row["salary_sum"])
            for row in svc.sessions[psid].frame().to_dicts()
        )
        check("group values", rust_rows == py_rows, f"rust={rust_rows}, py={py_rows}")

        # --- save: bytes must be identical ---
        # After both sides sort group_by by the group column, row order is
        # deterministic, so the raw bytes must match.
        r_out = os.path.join(tmp, "rust_out.csv")
        p_out = os.path.join(tmp, "py_out.csv")
        rust.call("save_csv", {"session_id": sid, "file_path": r_out})
        svc.save(psid, p_out)

        rb = Path(r_out).read_bytes()
        pb = Path(p_out).read_bytes()
        check("save bytes identical", rb == pb, f"rust={rb!r}, py={pb!r}")
    finally:
        rust.close()

    print()
    failed = [r for r in results if not r[1]]
    print(f"Tổng: {len(results)} ca, {len(results) - len(failed)} pass, {len(failed)} fail")
    return 0 if not failed else 1


if __name__ == "__main__":
    sys.exit(main())
