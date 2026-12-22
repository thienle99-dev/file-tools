"""Measure time from process start to a successful MCP `initialize` response."""

from __future__ import annotations

import argparse
import json
import shutil
import statistics
import subprocess
import sys
import tempfile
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
    # Run in a throwaway directory: the server recovers sessions from
    # `.csv_checkpoints/` in its working directory at startup, so a polluted repo
    # root would measure recovery time instead of startup.
    workdir = tempfile.mkdtemp(prefix="filetools_startup_cwd_")
    t0 = time.perf_counter()
    proc = subprocess.Popen(
        cmd,
        cwd=workdir,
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
        shutil.rmtree(workdir, ignore_errors=True)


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
    ap.add_argument("--out", default="benchmarks/results")
    args = ap.parse_args()

    if args.runs < 5:
        ap.error("--runs phải >= 5 để báo median")

    if not BIN.exists():
        print(f"Thiếu binary {BIN}; chạy `cargo build --release` trước.")
        return 1

    # Đo cả hai chế độ catalog: `discovery` là mặc định của server, `full` là chế
    # độ mà run.py/flow.py/multi_session.py dùng để gọi tool trực tiếp.
    results = []
    for mode in ("discovery", "full"):
        cmd = [
            str(BIN),
            "--transport",
            "stdio",
            "--log-level",
            "error",
            "--tool-mode",
            mode,
        ]
        # One run warms the binary page cache and is not included in the samples.
        measure_once(cmd)
        times = [measure_once(cmd) for _ in range(args.runs)]
        r = summarize(f"rust_{mode}", times)
        results.append(r)
        print(
            f"  rust_{mode:10s} startup median={r['median_ms']:8.2f} ms"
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
