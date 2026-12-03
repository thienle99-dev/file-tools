"""Measure startup to a successful MCP `initialize` (Phase 1, plan §4 workload 1).

Separate from the workload benchmark because startup is measured with a **new
process** per run, no warm-up, and does not run load/filter/save. Measures the
two configurations that have an MCP server:

- `rust`: the Rust binary `file-tools --transport stdio`.
- `python_pandas`: the correctness-patched Python + pandas server (functionally
  equivalent baseline), run via `csv_editor.server:main`.

Python + Polars has no MCP adapter in Phase 1, so startup is not measured for it.

Chạy:
    PYTHONPATH=benchmarks/.deps <python> benchmarks/startup.py \
        --runs 10 [--pandas-source <checkout csv-editor>] [--pandas-python <interp>]
"""

from __future__ import annotations

import argparse
import json
import os
import statistics
import subprocess
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
BIN = ROOT / "target" / "release" / "file-tools"

sys.path.insert(0, str(Path(__file__).parent))
import provenance  # noqa: E402

INITIALIZE = {
    "jsonrpc": "2.0",
    "id": 0,
    "method": "initialize",
    "params": {
        "protocolVersion": "2026-07-28",
        "capabilities": {},
        "clientInfo": {"name": "startup", "version": "1"},
    },
}


def measure_once(cmd: list[str], env: dict | None = None) -> float:
    """Spawn the server, send initialize, wait for the response. Returns ms from spawn to response."""
    t0 = time.perf_counter()
    proc = subprocess.Popen(
        cmd,
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.DEVNULL,
        text=True,
        bufsize=1,
        env=env,
    )
    try:
        proc.stdin.write(json.dumps(INITIALIZE) + "\n")
        proc.stdin.flush()
        line = proc.stdout.readline()
        elapsed = (time.perf_counter() - t0) * 1000
        if not line:
            raise RuntimeError("server đóng stdout trước initialize")
        resp = json.loads(line)
        if "result" not in resp:
            raise RuntimeError(f"initialize không trả result: {resp}")
        return elapsed
    finally:
        try:
            proc.stdin.close()
        except OSError:
            pass
        proc.terminate()
        try:
            proc.wait(timeout=5)
        except subprocess.TimeoutExpired:
            proc.kill()


def summarize(name: str, times: list[float]) -> dict:
    s = sorted(times)
    n = len(s)
    return {
        "config": name,
        "runs": n,
        "median_ms": round(statistics.median(s), 2),
        "min_ms": round(s[0], 2),
        "max_ms": round(s[-1], 2),
        "samples_ms": [round(t, 2) for t in times],
    }


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--runs", type=int, default=10)
    ap.add_argument(
        "--pandas-source",
        type=Path,
        default=Path(os.environ.get("CSV_EDITOR_SOURCE", ROOT.parent / "csv-editor")),
    )
    ap.add_argument("--pandas-python", default="")
    ap.add_argument("--out", default="benchmarks/results")
    args = ap.parse_args()

    if args.runs < 5:
        ap.error("--runs phải >= 5 để báo median")

    pandas_source = args.pandas_source.resolve()
    pandas_python = args.pandas_python or str(pandas_source / ".venv" / "bin" / "python")

    configs: list[tuple[str, list[str], dict | None]] = []

    if BIN.exists():
        configs.append(
            ("rust", [str(BIN), "--transport", "stdio", "--log-level", "error"], None)
        )
    else:
        print(f"Bỏ qua rust: thiếu binary {BIN}")

    if pandas_source.is_dir() and Path(pandas_python).is_file():
        env = os.environ.copy()
        # Same PYTHONPATH as flow.py: patched pandas server needs the checkout,
        # the benchmark python dir (baseline_patch) and .deps (blake3).
        env["PYTHONPATH"] = os.pathsep.join(
            [str(pandas_source), str(ROOT / "benchmarks" / "python"),
             str(ROOT / "benchmarks" / ".deps"), env.get("PYTHONPATH", "")]
        )
        env["CSV_EDITOR_CSV_HISTORY_DIR"] = str(
            Path(os.environ.get("TMPDIR", "/tmp")) / "csv_startup_history"
        )
        # Measure the same functionally-equivalent (patched) baseline as flow.py,
        # not the unpatched csv_editor.server.
        configs.append(
            (
                "python_pandas",
                [pandas_python, str(ROOT / "benchmarks" / "python" / "pandas_server.py")],
                env,
            )
        )
    else:
        print(f"Bỏ qua python_pandas: thiếu source {pandas_source} hoặc python {pandas_python}")

    if not configs:
        print("Không có cấu hình nào để đo startup.")
        return 1

    results = []
    for name, cmd, env in configs:
        # One run to warm the interpreter/binary page cache, not counted in the samples.
        measure_once(cmd, env)
        times = [measure_once(cmd, env) for _ in range(args.runs)]
        r = summarize(name, times)
        results.append(r)
        print(
            f"  {name:14s} startup median={r['median_ms']:8.2f} ms"
            f"  min={r['min_ms']:8.2f}  max={r['max_ms']:8.2f}  runs={r['runs']}"
        )

    out_dir = Path(args.out)
    out_dir.mkdir(parents=True, exist_ok=True)
    stamp = time.strftime("%Y-%m-%dT%H%M%S")
    out_file = out_dir / f"phase-1-startup-{stamp}.json"
    payload = {
        "manifest": provenance.manifest(),
        "runs": args.runs,
        "results": results,
    }
    with out_file.open("x", encoding="utf-8") as fh:
        json.dump(payload, fh, ensure_ascii=False, indent=2)
    print(f"\nKết quả: {out_file}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
