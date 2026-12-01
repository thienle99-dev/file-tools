"""Đo nhiều session độc lập (Phase 1, plan §4 workload "một session và nhiều session").

Hai mô hình, cả hai qua MCP stdio:

- `shared`: **một** process server, N session độc lập chạy song song trong đó.
- `processes`: **N** process server riêng, mỗi process một session.

Mỗi session load một bản sao fixture riêng (tránh conflict owner ghi), rồi chạy
luồng `filter → add_column → undo → redo → save`. Đo wall-clock tổng cho N luồng
song song, throughput = N / wall-clock, và peak RSS.

Chạy:
    PYTHONPATH=benchmarks/.deps <python> benchmarks/multi_session.py \
        --size 100 --sessions 1 2 4 8 --runs 5
"""

from __future__ import annotations

import argparse
import asyncio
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


class McpError(RuntimeError):
    pass


class Client:
    """Client MCP stdio, chờ phản hồi theo id, bỏ qua notification."""

    def __init__(self) -> None:
        self.proc = subprocess.Popen(
            [str(BIN), "--transport", "stdio", "--log-level", "error"],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL,
            text=True,
            bufsize=1,
        )
        self.next_id = 1
        # Client sync dùng chung từ nhiều thread: khoá quanh mỗi call để
        # request/response không đan xen trên cùng stdin/stdout.
        import threading

        self._lock = threading.Lock()
        self._send(
            {
                "jsonrpc": "2.0",
                "id": 0,
                "method": "initialize",
                "params": {
                    "protocolVersion": "2026-07-28",
                    "capabilities": {},
                    "clientInfo": {"name": "multi", "version": "1"},
                },
            }
        )
        self._recv()
        self._send({"jsonrpc": "2.0", "method": "notifications/initialized", "params": {}})

    def _send(self, msg: dict) -> None:
        self.proc.stdin.write(json.dumps(msg) + "\n")
        self.proc.stdin.flush()

    def _recv(self) -> dict:
        while True:
            line = self.proc.stdout.readline()
            if not line:
                raise McpError("server đóng stdout")
            msg = json.loads(line)
            if "id" in msg:
                return msg

    def call(self, name: str, args: dict) -> dict:
        with self._lock:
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
            raise McpError(f"{name}: {r['error']}")
        result = r.get("result", {})
        if result.get("isError"):
            raise McpError(f"{name}: isError")
        sc = result.get("structuredContent")
        if sc is None or sc.get("success") is False:
            raise McpError(f"{name}: {sc}")
        return sc

    def close(self) -> int:
        """Đóng process, trả peak RSS KB qua wait4."""
        try:
            self.proc.stdin.close()
        except OSError:
            pass
        self.proc.terminate()
        try:
            _, _, usage = os.wait4(self.proc.pid, 0)
        except (ChildProcessError, OSError):
            return 0
        if sys.platform == "darwin":
            return int(usage.ru_maxrss) // 1024
        return int(usage.ru_maxrss)


def session_flow(client: Client, work: Path, out: Path) -> dict:
    """Một session: load → filter → add → undo → redo → save."""
    load = client.call("load_csv", {"file_path": str(work)})
    sid = load["session_id"]
    rows = load["rows"]
    f = client.call("filter_rows", {"session_id": sid, "conditions": FILTER})
    a = client.call("add_column", {"session_id": sid, "name": "flag", "value": 1})
    u = client.call("undo", {"session_id": sid})
    r = client.call("redo", {"session_id": sid})
    client.call("save_csv", {"session_id": sid, "file_path": str(out)})
    return {
        "rows": rows,
        "rows_filtered": f["rows_after"],
        "cols_add": a["columns"],
        "cols_undo": u["columns"],
        "cols_redo": r["columns"],
    }


def check(result: dict) -> bool:
    return (
        result["rows"] > 0
        and result["rows_filtered"] <= result["rows"]
        and result["cols_add"] == result["cols_undo"] + 1
        and result["cols_redo"] == result["cols_add"]
    )


def bench_shared(csv: Path, n: int, runs: int, warmup: int) -> dict:
    """Một process, N session song song."""
    times: list[float] = []
    rss_values: list[int] = []
    invalid = 0
    for i in range(runs + warmup):
        works = [Path(tempfile.gettempdir()) / f"ms_shared_{i}_{k}.csv" for k in range(n)]
        outs = [Path(tempfile.gettempdir()) / f"ms_shared_out_{i}_{k}.csv" for k in range(n)]
        for w in works:
            shutil.copyfile(csv, w)
        client = Client()
        valid = True
        try:
            # Load tuần tự để tách chi phí load khỏi phần song song.
            sids = []
            rows_by_session = []
            for w in works:
                load = client.call("load_csv", {"file_path": str(w)})
                sids.append(load["session_id"])
                rows_by_session.append(load["rows"])

            # Chạy phần mutation song song bằng nhiều thread (client là sync).
            import concurrent.futures as cf

            def one(k: int) -> dict:
                sid = sids[k]
                f = client.call("filter_rows", {"session_id": sid, "conditions": FILTER})
                a = client.call("add_column", {"session_id": sid, "name": "flag", "value": 1})
                u = client.call("undo", {"session_id": sid})
                r = client.call("redo", {"session_id": sid})
                client.call("save_csv", {"session_id": sid, "file_path": str(outs[k])})
                return {
                    "rows": rows_by_session[k],
                    "rows_filtered": f["rows_after"],
                    "cols_add": a["columns"],
                    "cols_undo": u["columns"],
                    "cols_redo": r["columns"],
                }

            t0 = time.perf_counter()
            with cf.ThreadPoolExecutor(max_workers=n) as ex:
                results = list(ex.map(one, range(n)))
            elapsed = (time.perf_counter() - t0) * 1000
            valid = all(check(r) for r in results)
        except (McpError, KeyError, OSError):
            valid = False
            elapsed = 0.0
        finally:
            rss = client.close()
            for p in works + outs:
                p.unlink(missing_ok=True)
        if not valid:
            invalid += 1
        if i >= warmup and valid:
            times.append(round(elapsed, 2))
            rss_values.append(rss)
    return {"samples_ms": times, "peak_rss_kb": max(rss_values, default=0), "invalid_runs": invalid}


def bench_processes(csv: Path, n: int, runs: int, warmup: int) -> dict:
    """N process riêng, mỗi process một session."""
    times: list[float] = []
    rss_values: list[int] = []
    invalid = 0
    for i in range(runs + warmup):
        works = [Path(tempfile.gettempdir()) / f"ms_proc_{i}_{k}.csv" for k in range(n)]
        outs = [Path(tempfile.gettempdir()) / f"ms_proc_out_{i}_{k}.csv" for k in range(n)]
        for w in works:
            shutil.copyfile(csv, w)
        clients = [Client() for _ in range(n)]
        valid = True
        try:
            import concurrent.futures as cf

            def one(k: int) -> dict:
                return session_flow(clients[k], works[k], outs[k])

            t0 = time.perf_counter()
            with cf.ThreadPoolExecutor(max_workers=n) as ex:
                results = list(ex.map(one, range(n)))
            elapsed = (time.perf_counter() - t0) * 1000
            valid = all(check(r) for r in results)
        except (McpError, KeyError, OSError):
            valid = False
            elapsed = 0.0
        finally:
            rss = sum(c.close() for c in clients)
            for p in works + outs:
                p.unlink(missing_ok=True)
        if not valid:
            invalid += 1
        if i >= warmup and valid:
            times.append(round(elapsed, 2))
            rss_values.append(rss)
    return {"samples_ms": times, "peak_rss_kb": max(rss_values, default=0), "invalid_runs": invalid}


def summarize(mode: str, n: int, size: float, data: dict) -> dict:
    s = sorted(data["samples_ms"])
    med = statistics.median(s) if s else None
    return {
        "mode": mode,
        "sessions": n,
        "size_mb": size,
        "runs": len(s),
        "median_ms": round(med, 2) if med else None,
        "min_ms": round(s[0], 2) if s else None,
        "max_ms": round(s[-1], 2) if s else None,
        "throughput_sessions_per_s": round(n / (med / 1000), 2) if med else 0.0,
        "peak_rss_mb": round(data["peak_rss_kb"] / 1024, 1),
        "invalid_runs": data["invalid_runs"],
    }


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--size", type=float, default=100)
    ap.add_argument("--sessions", type=int, nargs="+", default=[1, 2, 4, 8])
    ap.add_argument("--runs", type=int, default=5)
    ap.add_argument("--warmup", type=int, default=2)
    ap.add_argument("--fixtures", default="benchmarks/data")
    ap.add_argument("--out", default="benchmarks/results")
    args = ap.parse_args()

    csv = Path(args.fixtures) / f"fixture_{int(args.size)}mb.csv"
    if not csv.exists():
        print(f"Thiếu fixture {csv}")
        return 1
    if not BIN.exists():
        print(f"Thiếu binary {BIN}")
        return 1

    results = []
    for mode, fn in (("shared", bench_shared), ("processes", bench_processes)):
        for n in args.sessions:
            data = fn(csv, n, args.runs, args.warmup)
            r = summarize(mode, n, args.size, data)
            results.append(r)
            med = f"{r['median_ms']:.2f}" if r["median_ms"] else "n/a"
            print(
                f"  {mode:10s} n={n:<2d} median={med:>9s} ms"
                f"  throughput={r['throughput_sessions_per_s']:6.2f} sess/s"
                f"  rss={r['peak_rss_mb']:7.1f} MB  invalid={r['invalid_runs']}"
            )

    out_dir = Path(args.out)
    out_dir.mkdir(parents=True, exist_ok=True)
    stamp = time.strftime("%Y-%m-%dT%H%M%S")
    out_file = out_dir / f"phase-1-multisession-{stamp}.json"
    payload = {
        "command": " ".join([sys.executable, *sys.argv]),
        "size_mb": args.size,
        "runs": args.runs,
        "warmup": args.warmup,
        "results": results,
    }
    with out_file.open("x", encoding="utf-8") as fh:
        json.dump(payload, fh, ensure_ascii=False, indent=2)
    print(f"\nKết quả: {out_file}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
