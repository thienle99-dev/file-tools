"""Benchmark harness for the CSV MCP server (Phase 1, post-review revision).

Fixes the 7 methodology bugs confirmed in `docs/reviews/phase-1-benchmark-review.md`:

1. True peak RSS via `os.wait4` (not a one-shot `ps`).
2. Provenance: write a manifest with binary/fixture/commit hashes; versioned artifacts.
3. Validation: check MCP errors, success, row counts after each step, file bytes after save.
4. Measure the Rust engine and MCP server as separate configurations.
5. Throughput: pass real row counts.
6. RSS for `rust_engine`: taken from `getrusage` in the bench process.
7. Raw samples: store each run, compute statistics from them.

Chạy:
    python3 benchmarks/run.py --sizes 10 --runs 10
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import platform
import shutil
import shlex
import statistics
import subprocess
import sys
import tempfile
import time
from dataclasses import asdict, dataclass
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
BIN = ROOT / "target" / "release" / "file-tools"
sys.path.insert(0, str(Path(__file__).parent))

CASES = ("load", "filter", "add_column", "undo", "redo", "save", "sort", "group_by")


# ---------------------------------------------------------------------------
# Tiện ích
# ---------------------------------------------------------------------------


def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with open(path, "rb") as fh:
        for chunk in iter(lambda: fh.read(1024 * 1024), b""):
            h.update(chunk)
    return h.hexdigest()


def count_csv_rows(path: Path) -> int:
    """Count CSV records, handling fields with embedded newline/quote."""
    import csv

    with open(path, newline="", encoding="utf-8") as fh:
        return sum(1 for _ in csv.reader(fh)) - 1  # trừ header


def csv_header(path: Path) -> list[str]:
    """Return the header row of a CSV file."""
    import csv

    with open(path, newline="", encoding="utf-8") as fh:
        return next(csv.reader(fh))


def git_commit() -> str:
    try:
        return subprocess.run(
            ["git", "rev-parse", "HEAD"], capture_output=True, text=True, timeout=5
        ).stdout.strip()
    except (subprocess.SubprocessError, OSError):
        return "unknown"


def source_manifest() -> dict:
    tracked = [
        ROOT / "benchmarks" / "run.py",
        ROOT / "src" / "bench.rs",
        ROOT / "src" / "main.rs",
        ROOT / "Cargo.toml",
        ROOT / "Cargo.lock",
    ]
    return {
        str(path.relative_to(ROOT)): sha256_file(path)
        for path in tracked
        if path.exists()
    }


@dataclass
class CaseResult:
    case: str
    config: str
    size_mb: float
    runs: int
    median_ms: float
    p95_ms: float | None
    min_ms: float
    max_ms: float
    peak_rss_mb: float
    throughput_rows_per_s: float
    invalid_runs: int


def summarize(
    case: str,
    config: str,
    size_mb: float,
    times: list[float],
    rss_kb: int,
    rows: int,
    invalid: int,
) -> CaseResult:
    """Compute statistics from raw samples. Does not accept pre-aggregated values."""
    s = sorted(times)
    n = len(s)
    median = statistics.median(s)
    # A p95 from fewer than 30 observations is not decision-grade. Keep it
    # absent in both the JSON artifact and report instead of implying precision.
    p95 = s[min(n - 1, int(round(0.95 * (n - 1))))] if n >= 30 else None
    return CaseResult(
        case=case,
        config=config,
        size_mb=size_mb,
        runs=n,
        median_ms=round(median, 2),
        p95_ms=round(p95, 2) if p95 is not None else None,
        min_ms=round(s[0], 2),
        max_ms=round(s[-1], 2),
        peak_rss_mb=round(rss_kb / 1024, 1),
        throughput_rows_per_s=round(rows / (median / 1000), 0) if rows and median > 0 else 0.0,
        invalid_runs=invalid,
    )


# ---------------------------------------------------------------------------
# Client MCP cho Rust, có validation
# ---------------------------------------------------------------------------


class McpError(RuntimeError):
    pass


class RustClient:
    def __init__(self, workdir: Path | None = None) -> None:
        # The server writes `.csv_checkpoints/` relative to its working directory and
        # recovers sessions from it at startup. Run it in a throwaway directory so a
        # benchmark never pollutes the repo and startup never scans stale artifacts.
        self.workdir = workdir or Path(tempfile.mkdtemp(prefix="filetools_bench_cwd_"))
        self._owns_workdir = workdir is None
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

    def startup(self) -> None:
        self._send(
            {
                "jsonrpc": "2.0",
                "id": 0,
                "method": "initialize",
                "params": {
                    "protocolVersion": "2026-07-28",
                    "capabilities": {},
                    "clientInfo": {"name": "bench", "version": "1"},
                },
            }
        )
        self._recv()
        self._send({"jsonrpc": "2.0", "method": "notifications/initialized", "params": {}})

    def _send(self, msg: dict) -> None:
        self.proc.stdin.write(json.dumps(msg) + "\n")
        self.proc.stdin.flush()

    def _recv(self) -> dict:
        line = self.proc.stdout.readline()
        if not line:
            raise McpError("server đóng stdout")
        return json.loads(line)

    def call(self, name: str, args: dict) -> dict:
        """Gọi tool, ném `McpError` nếu JSON-RPC lỗi hoặc `isError`."""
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

    def close(self) -> int:
        """Close the process, returning peak RSS KB via wait4."""
        try:
            self.proc.stdin.close()
        except OSError:
            pass
        self.proc.terminate()
        try:
            _, _, usage = os.wait4(self.proc.pid, 0)
        except (ChildProcessError, OSError):
            usage = None
        if self._owns_workdir:
            shutil.rmtree(self.workdir, ignore_errors=True)
        if usage is None:
            return 0
        if sys.platform == "darwin":
            return int(usage.ru_maxrss) // 1024
        return int(usage.ru_maxrss)


# ---------------------------------------------------------------------------
# Measure Rust over MCP
# ---------------------------------------------------------------------------


def bench_rust_mcp(csv: Path, size_mb: float, runs: int, warmup: int, autosave: bool) -> dict:
    samples: dict[str, list[float]] = {c: [] for c in CASES}
    rss_values: list[int] = []
    invalid = 0
    rows = 0

    for i in range(runs + warmup):
        work = Path(tempfile.gettempdir()) / f"bench_rust_work_{i}.csv"
        shutil.copyfile(csv, work)
        client = RustClient()
        valid = True
        timings: dict[str, float] = {}
        try:
            client.startup()
            t0 = time.perf_counter()
            load = client.call("load_csv", {"file_path": str(work)})
            timings["load"] = (time.perf_counter() - t0) * 1000
            rows = load["rows"]
            sid = load["session_id"]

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

            t0 = time.perf_counter()
            f = client.call(
                "filter_rows",
                {
                    "session_id": sid,
                    "conditions": [{"column": "amount", "operator": ">", "value": 5000}],
                },
            )
            timings["filter"] = (time.perf_counter() - t0) * 1000
            rows_filtered = f["rows_after"]

            t0 = time.perf_counter()
            a = client.call("add_column", {"session_id": sid, "name": "flag", "value": 1})
            timings["add_column"] = (time.perf_counter() - t0) * 1000
            cols_after_add = a["columns"]

            t0 = time.perf_counter()
            u = client.call("undo", {"session_id": sid})
            timings["undo"] = (time.perf_counter() - t0) * 1000
            cols_after_undo = u["columns"]

            t0 = time.perf_counter()
            r = client.call("redo", {"session_id": sid})
            timings["redo"] = (time.perf_counter() - t0) * 1000
            cols_after_redo = r["columns"]

            # With auto-save on, the source file must have been overwritten with the
            # current frame after each mutation. Snapshot it right after redo (before
            # sort/group mutate the session and trigger further auto-saves) so we can
            # verify auto-save actually wrote the expected content, not just succeeded.
            autosave_ok = True
            if autosave:
                autosave_rows = count_csv_rows(work)
                autosave_cols = len(csv_header(work))
                autosave_ok = (
                    autosave_rows == rows_filtered and autosave_cols == cols_after_redo
                )

            out = Path(tempfile.gettempdir()) / f"bench_rust_out_{i}.csv"
            t0 = time.perf_counter()
            client.call("save_csv", {"session_id": sid, "file_path": str(out)})
            timings["save"] = (time.perf_counter() - t0) * 1000
            saved_rows = count_csv_rows(out)
            out.unlink(missing_ok=True)

            # sort: multiple columns (category ascending, amount descending).
            t0 = time.perf_counter()
            s = client.call(
                "sort_data",
                {
                    "session_id": sid,
                    "columns": [
                        {"column": "category", "ascending": True},
                        {"column": "amount", "ascending": False},
                    ],
                },
            )
            timings["sort"] = (time.perf_counter() - t0) * 1000
            rows_sorted = s["rows"]

            # group: count/sum/mean theo category.
            t0 = time.perf_counter()
            g = client.call(
                "group_by_aggregate",
                {
                    "session_id": sid,
                    "group_by": ["category"],
                    "aggregations": {"id": "count", "amount": "sum", "qty": "mean"},
                },
            )
            timings["group_by"] = (time.perf_counter() - t0) * 1000
            rows_grouped = g["rows"]

            # Validation bất biến.
            valid = (
                rows > 0
                and rows_filtered <= rows
                and cols_after_add == cols_after_undo + 1
                and cols_after_redo == cols_after_add
                and saved_rows == rows_filtered
                and rows_sorted == rows_filtered
                and rows_grouped == 5
                and autosave_ok
            )
        except (McpError, KeyError, OSError):
            valid = False
        finally:
            rss = client.close()
            work.unlink(missing_ok=True)

        if not valid:
            invalid += 1
        if i >= warmup and valid:
            rss_values.append(rss)
            for case in CASES:
                if case in timings:
                    samples[case].append(round(timings[case], 2))

    return {
        "samples_ms": samples,
        "peak_rss_kb": max(rss_values, default=0),
        "rows": rows,
        "rows_by_case": {
            "load": rows,
            "filter": rows_filtered,
            "add_column": rows_filtered,
            "undo": rows_filtered,
            "redo": rows_filtered,
            "save": saved_rows,
            "sort": rows_sorted,
            "group_by": rows_grouped,
        },
        "invalid_runs": invalid,
    }


# ---------------------------------------------------------------------------
# Measure the Rust engine directly
# ---------------------------------------------------------------------------


def bench_rust_engine(csv: Path, size_mb: float, runs: int, warmup: int, autosave: bool) -> dict:
    # Resolve before changing cwd: the fixture path may be relative to the repo.
    csv = csv.resolve()
    cmd = [
        str(BIN),
        "--command",
        "bench",
        "--csv",
        str(csv),
        "--runs",
        str(runs),
        "--warmup",
        str(warmup),
    ]
    if autosave:
        cmd.append("--autosave")

    # Same reason as RustClient: the bench subcommand also writes
    # `.csv_checkpoints/` relative to its working directory.
    workdir = tempfile.mkdtemp(prefix="filetools_engine_cwd_")
    try:
        out = subprocess.run(
            cmd, capture_output=True, text=True, timeout=7200, cwd=workdir
        )
    finally:
        shutil.rmtree(workdir, ignore_errors=True)
    if out.returncode != 0:
        raise RuntimeError(f"bench engine lỗi: {out.stderr[:400]}")

    payload = json.loads(out.stdout.strip().splitlines()[-1])
    rows_by_case = payload.get("rows_by_case", {})
    return {
        "samples_ms": payload["samples_ms"],
        "peak_rss_kb": payload.get("peak_rss_kb", 0),
        "rows": max(rows_by_case.values(), default=0),
        "rows_by_case": rows_by_case,
        "write_timings": payload.get("write_timings", []),
        "load_timings": payload.get("load_timings", []),
        "invalid_runs": 0,
    }


# ---------------------------------------------------------------------------
# Main
# ---------------------------------------------------------------------------


def env_info() -> dict:
    return {
        "os": f"{platform.system()} {platform.release()}",
        "machine": platform.machine(),
        "cpu": subprocess.run(
            ["sysctl", "-n", "machdep.cpu.brand_string"], capture_output=True, text=True
        ).stdout.strip(),
        "ram_gb": round(
            int(
                subprocess.run(
                    ["sysctl", "-n", "hw.memsize"], capture_output=True, text=True
                ).stdout.strip()
                or 0
            )
            / 1024**3,
            1,
        ),
        "python": platform.python_version(),
        "git_commit": git_commit(),
        "rust_binary_sha256": sha256_file(BIN) if BIN.exists() else "",
        "rust_binary_mb": round(BIN.stat().st_size / 1024**2, 1) if BIN.exists() else 0,
    }


def preflight(args) -> str | None:
    """Return an error message if the measurement preconditions are not met."""
    rust_configs = {"rust_engine", "rust"}
    if rust_configs.intersection(args.configs) and not BIN.exists():
        return f"Thiếu release binary: {BIN}\nChạy `cargo build --release` trước."

    if rust_configs.intersection(args.configs):
        bin_mtime = BIN.stat().st_mtime
        stale = [f for f in (ROOT / "src").rglob("*.rs") if f.stat().st_mtime > bin_mtime]
        if stale:
            names = ", ".join(str(f.relative_to(ROOT)) for f in stale[:5])
            return f"Binary release cũ hơn source ({names}); chạy `cargo build --release`."

    required = {"load_csv", "filter_rows", "add_column", "undo", "redo", "save_csv"}
    if "rust" in args.configs:
        probe = RustClient()
        try:
            probe.startup()
            probe._send({"jsonrpc": "2.0", "id": 99, "method": "tools/list", "params": {}})
            listed = {t["name"] for t in probe._recv()["result"]["tools"]}
        finally:
            probe.close()
        missing = required - listed
        if missing:
            return f"Binary thiếu tool bắt buộc: {sorted(missing)}"
        if "configure_auto_save" not in listed:
            return "Binary thiếu configure_auto_save; ca autosave_on sẽ không hợp lệ."
    return None


def main() -> int:
    ap = argparse.ArgumentParser(description="Benchmark CSV MCP server")
    ap.add_argument("--sizes", type=float, nargs="+", default=[10])
    ap.add_argument("--runs", type=int, default=10)
    ap.add_argument("--warmup", type=int, default=3)
    ap.add_argument("--fixtures", default="benchmarks/data")
    ap.add_argument("--out", default="benchmarks/results")
    ap.add_argument(
        "--configs",
        nargs="+",
        default=["rust_engine", "rust"],
        choices=["rust_engine", "rust"],
    )
    args = ap.parse_args()

    if args.runs < 10:
        ap.error("--runs phải >= 10 để báo median")

    err = preflight(args)
    if err:
        print(err)
        return 1

    fixtures = Path(args.fixtures)
    out_dir = Path(args.out)
    out_dir.mkdir(parents=True, exist_ok=True)

    env = env_info()
    print(f"Môi trường: {env}")

    results: list[CaseResult] = []
    raw: list[dict] = []

    for size in args.sizes:
        csv = fixtures / f"fixture_{int(size)}mb.csv"
        if not csv.exists():
            print(f"Thiếu fixture {csv}. Chạy benchmarks/generate_fixtures.py trước.")
            return 1

        fixture_sha = sha256_file(csv)

        for autosave in (False, True):
            label = "autosave_on" if autosave else "autosave_off"
            print(f"\n=== {size} MB, {label} ===")

            runners = []
            if "rust_engine" in args.configs:
                runners.append(("rust_engine", bench_rust_engine))
            if "rust" in args.configs:
                runners.append(("rust", bench_rust_mcp))

            for config, fn in runners:
                data = fn(csv, size, args.runs, args.warmup, autosave)
                raw.append(
                    {
                        "config": config,
                        "size_mb": size,
                        "autosave": autosave,
                        "fixture_sha256": fixture_sha,
                        **data,
                    }
                )
                for case in CASES:
                    times = data["samples_ms"].get(case, [])
                    if not times:
                        continue
                    r = summarize(
                        f"{case}[{label}]",
                        config,
                        size,
                        times,
                        data["peak_rss_kb"],
                        data.get("rows_by_case", {}).get(case, data["rows"]),
                        data["invalid_runs"],
                    )
                    results.append(r)
                    p95_text = f"{r.p95_ms:.2f}" if r.p95_ms is not None else "n/a"
                    print(
                        f"  {config:14s} {case:12s} median={r.median_ms:9.2f} ms"
                        f"  p95={p95_text:>9s}  rss={r.peak_rss_mb:7.1f} MB"
                        f"  invalid={r.invalid_runs}"
                    )

    payload = {
        "manifest": {
            "command": shlex.join([sys.executable, *sys.argv]),
            "commit": git_commit(),
            "working_tree_dirty": bool(
                subprocess.run(
                    ["git", "status", "--porcelain"],
                    cwd=ROOT,
                    capture_output=True,
                    text=True,
                ).stdout.strip()
            ),
            "source_sha256": source_manifest(),
            "binary_sha256": sha256_file(BIN) if BIN.exists() else "",
            "fixture_sha256": {
                str(size): sha256_file(fixtures / f"fixture_{int(size)}mb.csv")
                for size in args.sizes
            },
            "python_executable": sys.executable,
            "python_version": platform.python_version(),
            "rustc": subprocess.run(
                ["rustc", "--version"], capture_output=True, text=True
            ).stdout.strip(),
            "cargo": subprocess.run(
                ["cargo", "--version"], capture_output=True, text=True
            ).stdout.strip(),
            "configs": args.configs,
        },
        "env": env,
        "runs": args.runs,
        "warmup": args.warmup,
        "sizes_mb": args.sizes,
        "results": [asdict(r) for r in results],
        "raw_samples": raw,
    }
    stamp = time.strftime("%Y-%m-%dT%H%M%S") + f"{time.time_ns() % 1_000_000_000:09d}"
    out_file = out_dir / f"phase-1-benchmark-{stamp}.json"
    with out_file.open("x", encoding="utf-8") as fh:
        json.dump(payload, fh, ensure_ascii=False, indent=2)
    print(f"\nKết quả: {out_file}")
    print(f"SHA-256: {sha256_file(out_file)}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
