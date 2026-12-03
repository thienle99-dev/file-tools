"""Measure the continuous edit/undo/redo/save flow over stdio (Phase 1, plan §4 workload 2).

Unlike `run.py` (which measures each operation separately), this script measures
**one continuous flow** over MCP stdio:

    load → filter → add_column → undo → redo → save

and reports the total flow time (wall-clock, including every transport
round-trip), to apply the "edit/undo/redo/save flow over stdio" gate vs the
pandas baseline.

Measures the two configurations that have an MCP server:
- `rust`: the Rust binary `file-tools --transport stdio`.
- `python_pandas`: the correctness-patched pandas server via `benchmarks/python/pandas_server.py`.

Python + Polars has no MCP adapter in Phase 1, so it is not measured.

Chạy:
    PYTHONPATH=benchmarks/.deps <python> benchmarks/flow.py \
        --sizes 100 500 --runs 10 --warmup 3 [--pandas-source <checkout>] [--pandas-python <interp>]
"""

from __future__ import annotations

import argparse
import json
import os
import shutil
import statistics
import subprocess
import sys
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
BIN = ROOT / "target" / "release" / "file-tools"
FILTER = [{"column": "amount", "operator": ">", "value": 5000}]

sys.path.insert(0, str(Path(__file__).parent))
import provenance  # noqa: E402


class McpError(RuntimeError):
    pass


class Client:
    """Minimal MCP stdio client, waiting for each response by id."""

    def __init__(self, cmd: list[str], env: dict | None = None) -> None:
        self.proc = subprocess.Popen(
            cmd,
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL,
            text=True,
            bufsize=1,
            env=env,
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
                    "clientInfo": {"name": "flow", "version": "1"},
                },
            }
        )
        self._recv()
        self._send({"jsonrpc": "2.0", "method": "notifications/initialized", "params": {}})

    def _send(self, msg: dict) -> None:
        self.proc.stdin.write(json.dumps(msg) + "\n")
        self.proc.stdin.flush()

    def _recv(self) -> dict:
        # FastMCP interleaves notifications/message (logs) into stdout; skip any
        # message that is not a response to a request (no "id").
        while True:
            line = self.proc.stdout.readline()
            if not line:
                raise McpError("server đóng stdout")
            msg = json.loads(line)
            if "id" in msg:
                return msg

    def call(self, name: str, args: dict) -> dict:
        i = self.next_id
        self.next_id += 1
        self._send(
            {
                "jsonrpc": "2.0",
                "id": i,
                "method": "tools/call",
                "params": {"name": name, "arguments": args},
            }
        )
        r = self._recv()
        if "error" in r:
            raise McpError(f"{name}: JSON-RPC error {r['error']}")
        result = r.get("result", {})
        if result.get("isError"):
            raise McpError(f"{name}: isError {result.get('content')}")
        sc = result.get("structuredContent")
        if sc is None:
            raise McpError(f"{name}: thiếu structuredContent")
        if sc.get("success") is False:
            raise McpError(f"{name}: success=false {sc.get('code')} {sc.get('error')}")
        return sc

    def close(self) -> None:
        try:
            self.proc.stdin.close()
        except OSError:
            pass
        self.proc.terminate()
        try:
            self.proc.wait(timeout=5)
        except subprocess.TimeoutExpired:
            self.proc.kill()


def count_csv_rows(path: Path) -> int:
    import csv

    with open(path, newline="", encoding="utf-8") as fh:
        return sum(1 for _ in csv.reader(fh)) - 1


def one_flow(client: Client, work: Path, out: Path, autosave: bool, config: str) -> tuple[float, dict]:
    """Run one continuous flow, returning (total ms, validation data).

    The two configurations return different schemas: Rust has `save_csv`/`rows`/`columns`;
    pandas has `export_csv`/`data.rows_exported` and does not return the column count from
    `add_column`/`undo`/`redo`, so the column count is read via `get_session_info`.
    """
    t0 = time.perf_counter()

    load = client.call("load_csv", {"file_path": str(work)})
    sid = load["session_id"]
    rows = load["rows"] if config == "rust" else load["rows_affected"]

    if autosave:
        client.call(
            "configure_auto_save",
            {
                "session_id": sid,
                "enabled": True,
                "mode": "after_operation",
                "strategy": "overwrite",
            },
        )

    f = client.call("filter_rows", {"session_id": sid, "conditions": FILTER})
    rows_filtered = f["rows_after"]

    if config == "rust":
        a = client.call("add_column", {"session_id": sid, "name": "flag", "value": 1})
        cols_after_add = a["columns"]
        u = client.call("undo", {"session_id": sid})
        cols_after_undo = u["columns"]
        r = client.call("redo", {"session_id": sid})
        cols_after_redo = r["columns"]
        client.call("save_csv", {"session_id": sid, "file_path": str(out)})
    else:
        client.call("add_column", {"session_id": sid, "name": "flag", "value": 1})
        cols_after_add = client.call("get_session_info", {"session_id": sid})["data"]["column_count"]
        client.call("undo", {"session_id": sid})
        cols_after_undo = client.call("get_session_info", {"session_id": sid})["data"]["column_count"]
        client.call("redo", {"session_id": sid})
        cols_after_redo = client.call("get_session_info", {"session_id": sid})["data"]["column_count"]
        client.call("export_csv", {"session_id": sid, "file_path": str(out), "format": "csv"})

    total_ms = (time.perf_counter() - t0) * 1000

    saved_rows = count_csv_rows(out)
    checks = {
        "rows_positive": rows > 0,
        "filter_reduced": rows_filtered <= rows,
        "add_column_added": cols_after_add == cols_after_undo + 1,
        "redo_restored": cols_after_redo == cols_after_add,
        "save_rows_match": saved_rows == rows_filtered,
    }
    return total_ms, checks


def bench_flow(
    csv: Path,
    runs: int,
    warmup: int,
    autosave: bool,
    make_client,
    config: str,
) -> dict:
    times: list[float] = []
    invalid = 0
    for i in range(runs + warmup):
        work = Path(tempfile.gettempdir()) / f"flow_work_{os.getpid()}_{i}.csv"
        out = Path(tempfile.gettempdir()) / f"flow_out_{os.getpid()}_{i}.csv"
        shutil.copyfile(csv, work)
        client = make_client()
        try:
            total_ms, checks = one_flow(client, work, out, autosave, config)
            valid = all(checks.values())
        except (McpError, KeyError, OSError):
            valid = False
            total_ms = 0.0
        finally:
            client.close()
            work.unlink(missing_ok=True)
            out.unlink(missing_ok=True)
        if not valid:
            invalid += 1
        if i >= warmup and valid:
            times.append(round(total_ms, 2))
    return {"samples_ms": times, "invalid_runs": invalid}


def summarize(name: str, size: float, autosave: bool, data: dict) -> dict:
    s = sorted(data["samples_ms"])
    n = len(s)
    return {
        "config": name,
        "size_mb": size,
        "autosave": autosave,
        "runs": n,
        "median_ms": round(statistics.median(s), 2) if n else None,
        "min_ms": round(s[0], 2) if n else None,
        "max_ms": round(s[-1], 2) if n else None,
        "invalid_runs": data["invalid_runs"],
        "samples_ms": data["samples_ms"],
    }


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--sizes", type=float, nargs="+", default=[100, 500])
    ap.add_argument("--runs", type=int, default=10)
    ap.add_argument("--warmup", type=int, default=3)
    ap.add_argument("--fixtures", default="benchmarks/data")
    ap.add_argument("--out", default="benchmarks/results")
    ap.add_argument(
        "--pandas-source",
        type=Path,
        default=Path(os.environ.get("CSV_EDITOR_SOURCE", ROOT.parent / "csv-editor")),
    )
    ap.add_argument("--pandas-python", default="")
    args = ap.parse_args()

    if args.runs < 5:
        ap.error("--runs phải >= 5 để báo median")

    pandas_source = args.pandas_source.resolve()
    pandas_python = args.pandas_python or str(pandas_source / ".venv" / "bin" / "python")

    def rust_client() -> Client:
        return Client([str(BIN), "--transport", "stdio", "--log-level", "error"])

    pandas_env = os.environ.copy()
    pandas_env["PYTHONPATH"] = os.pathsep.join(
        [str(pandas_source), str(ROOT / "benchmarks" / "python"),
         str(ROOT / "benchmarks" / ".deps"), pandas_env.get("PYTHONPATH", "")]
    )
    pandas_env["CSV_EDITOR_CSV_HISTORY_DIR"] = str(
        Path(tempfile.gettempdir()) / "csv_pandas_stdio_history"
    )

    def pandas_client() -> Client:
        return Client(
            [pandas_python, str(ROOT / "benchmarks" / "python" / "pandas_server.py")],
            env=pandas_env,
        )

    configs = []
    if BIN.exists():
        configs.append(("rust", rust_client))
    else:
        print(f"Bỏ qua rust: thiếu binary {BIN}")
    if pandas_source.is_dir() and Path(pandas_python).is_file():
        configs.append(("python_pandas", pandas_client))
    else:
        print(f"Bỏ qua python_pandas: thiếu source {pandas_source} hoặc python {pandas_python}")

    if not configs:
        print("Không có cấu hình nào để đo.")
        return 1

    fixtures = Path(args.fixtures)
    results = []
    for size in args.sizes:
        csv = fixtures / f"fixture_{int(size)}mb.csv"
        if not csv.exists():
            print(f"Thiếu fixture {csv}.")
            return 1
        for autosave in (False, True):
            label = "autosave_on" if autosave else "autosave_off"
            print(f"\n=== {size} MB, {label} (luồng liên tục qua stdio) ===")
            for name, make in configs:
                data = bench_flow(csv, args.runs, args.warmup, autosave, make, name)
                r = summarize(name, size, autosave, data)
                results.append(r)
                med = f"{r['median_ms']:.2f}" if r["median_ms"] is not None else "n/a"
                print(
                    f"  {name:14s} median={med:>10s} ms"
                    f"  min={r['min_ms']}  max={r['max_ms']}  invalid={r['invalid_runs']}"
                )

    out_dir = Path(args.out)
    out_dir.mkdir(parents=True, exist_ok=True)
    stamp = time.strftime("%Y-%m-%dT%H%M%S")
    out_file = out_dir / f"phase-1-flow-{stamp}.json"
    fixture_paths = [fixtures / f"fixture_{int(size)}mb.csv" for size in args.sizes]
    payload = {
        "manifest": provenance.manifest(fixture_paths),
        "runs": args.runs,
        "warmup": args.warmup,
        "sizes_mb": args.sizes,
        "results": results,
    }
    with out_file.open("x", encoding="utf-8") as fh:
        json.dump(payload, fh, ensure_ascii=False, indent=2)
    print(f"\nKết quả: {out_file}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
