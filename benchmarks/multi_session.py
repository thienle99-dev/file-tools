"""Measure multiple independent sessions (Phase 1, plan §4 workload "one session and many sessions").

Two models, both over MCP stdio:

- `shared`: **one** server process, N independent sessions running concurrently in it.
- `processes`: **N** separate server processes, one session each.

Each session loads its own copy of the fixture (avoiding write-owner conflicts),
then runs the `filter → add_column → undo → redo → save` flow. Measures total
wall-clock for N concurrent flows, throughput = N / wall-clock, and peak RSS.

**Real concurrency:** the client uses asyncio with one reader task reading stdout
and dispatching responses by `id`. Multiple coroutines send requests concurrently
on the same connection without serializing (unlike the threading + lock version,
which measured sequentially).

Chạy:
    python3 benchmarks/multi_session.py \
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

sys.path.insert(0, str(Path(__file__).parent))
import provenance  # noqa: E402


class McpError(RuntimeError):
    pass


class AsyncClient:
    """Async MCP stdio client, dispatching responses by id.

    Một reader task đọc stdout liên tục; mỗi request chờ một Future theo id.
    Nhờ vậy nhiều coroutine gửi request đồng thời trên cùng kết nối mà không
    chặn nhau — đây là điều kiện để đo concurrency thật.
    """

    def __init__(self) -> None:
        # The server writes `.csv_checkpoints/` relative to its working directory and
        # recovers sessions from it at startup; run it in a throwaway directory.
        self.workdir = Path(tempfile.mkdtemp(prefix="filetools_ms_cwd_"))
        self.proc = subprocess.Popen(
            [
                str(BIN),
                "--transport",
                "stdio",
                "--log-level",
                "error",
                "--tool-mode",
                "full",
            ],
            cwd=str(self.workdir),
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL,
            text=True,
            bufsize=1,
        )
        self.next_id = 1
        self._pending: dict[int, asyncio.Future] = {}
        self._reader = asyncio.create_task(self._read_loop())

    async def _read_loop(self) -> None:
        loop = asyncio.get_running_loop()
        while True:
            line = await loop.run_in_executor(None, self.proc.stdout.readline)
            if not line:
                for fut in self._pending.values():
                    if not fut.done():
                        fut.set_exception(McpError("server đóng stdout"))
                return
            msg = json.loads(line)
            if "id" in msg:
                fut = self._pending.pop(msg["id"], None)
                if fut is not None and not fut.done():
                    fut.set_result(msg)

    async def _send(self, msg: dict) -> None:
        self.proc.stdin.write(json.dumps(msg) + "\n")
        self.proc.stdin.flush()

    async def call(self, name: str, args: dict) -> dict:
        i = self.next_id
        self.next_id += 1
        fut: asyncio.Future = asyncio.get_running_loop().create_future()
        self._pending[i] = fut
        await self._send(
            {
                "jsonrpc": "2.0",
                "id": i,
                "method": "tools/call",
                "params": {"name": name, "arguments": args},
            }
        )
        r = await fut
        if "error" in r:
            raise McpError(f"{name}: {r['error']}")
        result = r.get("result", {})
        if result.get("isError"):
            raise McpError(f"{name}: isError")
        sc = result.get("structuredContent")
        if sc is None or sc.get("success") is False:
            raise McpError(f"{name}: {sc}")
        return sc

    async def startup(self) -> None:
        i = self.next_id
        self.next_id += 1
        fut: asyncio.Future = asyncio.get_running_loop().create_future()
        self._pending[i] = fut
        await self._send(
            {
                "jsonrpc": "2.0",
                "id": i,
                "method": "initialize",
                "params": {
                    "protocolVersion": "2026-07-28",
                    "capabilities": {},
                    "clientInfo": {"name": "multi", "version": "1"},
                },
            }
        )
        await fut
        await self._send({"jsonrpc": "2.0", "method": "notifications/initialized", "params": {}})

    def close(self) -> int:
        """Close the process, returning peak RSS KB via wait4."""
        self._reader.cancel()
        try:
            self.proc.stdin.close()
        except OSError:
            pass
        self.proc.terminate()
        try:
            _, _, usage = os.wait4(self.proc.pid, 0)
        except (ChildProcessError, OSError):
            usage = None
        shutil.rmtree(self.workdir, ignore_errors=True)
        if usage is None:
            return 0
        if sys.platform == "darwin":
            return int(usage.ru_maxrss) // 1024
        return int(usage.ru_maxrss)


async def session_flow(client: AsyncClient, work: Path, out: Path) -> dict:
    """Một session: load → filter → add → undo → redo → save."""
    load = await client.call("load_csv", {"file_path": str(work)})
    sid = load["session_id"]
    rows = load["rows"]
    f = await client.call("filter_rows", {"session_id": sid, "conditions": FILTER})
    a = await client.call("add_column", {"session_id": sid, "name": "flag", "value": 1})
    u = await client.call("undo", {"session_id": sid})
    r = await client.call("redo", {"session_id": sid})
    await client.call("save_csv", {"session_id": sid, "file_path": str(out)})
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


async def bench_shared(csv: Path, n: int, runs: int, warmup: int) -> dict:
    """Một process, N session song song (concurrency thật qua asyncio)."""
    times: list[float] = []
    rss_values: list[int] = []
    invalid = 0
    for i in range(runs + warmup):
        works = [Path(tempfile.gettempdir()) / f"ms_shared_{i}_{k}.csv" for k in range(n)]
        outs = [Path(tempfile.gettempdir()) / f"ms_shared_out_{i}_{k}.csv" for k in range(n)]
        for w in works:
            shutil.copyfile(csv, w)
        client = AsyncClient()
        valid = True
        try:
            await client.startup()
            # Both modes measure the same workload: load → filter → add_column →
            # undo → redo → save. Loads fire concurrently (asyncio.gather) so the
            # shared mode does not pay N sequential loads while the processes mode
            # pays N concurrent loads — otherwise load dominates and the comparison
            # is unfair (audit H-3).
            t0 = time.perf_counter()

            async def load_one(w: Path) -> dict:
                return await client.call("load_csv", {"file_path": str(w)})

            loads = await asyncio.gather(*(load_one(w) for w in works))
            sids = [ld["session_id"] for ld in loads]
            rows_by_session = [ld["rows"] for ld in loads]

            async def one(k: int) -> dict:
                sid = sids[k]
                f = await client.call("filter_rows", {"session_id": sid, "conditions": FILTER})
                a = await client.call("add_column", {"session_id": sid, "name": "flag", "value": 1})
                u = await client.call("undo", {"session_id": sid})
                r = await client.call("redo", {"session_id": sid})
                await client.call("save_csv", {"session_id": sid, "file_path": str(outs[k])})
                return {
                    "rows": rows_by_session[k],
                    "rows_filtered": f["rows_after"],
                    "cols_add": a["columns"],
                    "cols_undo": u["columns"],
                    "cols_redo": r["columns"],
                }

            results = await asyncio.gather(*(one(k) for k in range(n)))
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


async def bench_processes(csv: Path, n: int, runs: int, warmup: int) -> dict:
    """N separate processes, one session each."""
    times: list[float] = []
    rss_values: list[int] = []
    invalid = 0
    for i in range(runs + warmup):
        works = [Path(tempfile.gettempdir()) / f"ms_proc_{i}_{k}.csv" for k in range(n)]
        outs = [Path(tempfile.gettempdir()) / f"ms_proc_out_{i}_{k}.csv" for k in range(n)]
        for w in works:
            shutil.copyfile(csv, w)
        clients = [AsyncClient() for _ in range(n)]
        valid = True
        try:
            await asyncio.gather(*(c.startup() for c in clients))

            async def one(k: int) -> dict:
                return await session_flow(clients[k], works[k], outs[k])

            t0 = time.perf_counter()
            results = await asyncio.gather(*(one(k) for k in range(n)))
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
        "samples_ms": data["samples_ms"],
    }


async def main_async(args) -> int:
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
            data = await fn(csv, n, args.runs, args.warmup)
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
        "manifest": provenance.manifest([csv]),
        "size_mb": args.size,
        "runs": args.runs,
        "warmup": args.warmup,
        "results": results,
    }
    with out_file.open("x", encoding="utf-8") as fh:
        json.dump(payload, fh, ensure_ascii=False, indent=2)
    print(f"\nKết quả: {out_file}")
    return 0


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--size", type=float, default=100)
    ap.add_argument("--sessions", type=int, nargs="+", default=[1, 2, 4, 8])
    ap.add_argument("--runs", type=int, default=5)
    ap.add_argument("--warmup", type=int, default=2)
    ap.add_argument("--fixtures", default="benchmarks/data")
    ap.add_argument("--out", default="benchmarks/results")
    args = ap.parse_args()
    return asyncio.run(main_async(args))


if __name__ == "__main__":
    sys.exit(main())
