# File Tools

CSV tools written in **Rust + Polars**, exposed over **MCP** (stdio/HTTP). Ported from the Python `csv-editor`.

> Full docs: [`docs/README.md`](docs/README.md) · Performance report: [`docs/benchmarks/phase-1-performance.md`](docs/benchmarks/phase-1-performance.md)

## Table of contents

- [Features](#features)
- [Build and run](#build-and-run)
- [Runtime configuration](#runtime-configuration)
- [CSV benchmark](#csv-benchmark)
- [Reproducing the benchmark](#reproducing-the-benchmark)
- [Tests](#tests)

## Features

- **20 CSV tools**: `health_check`, `get_server_info`, `load_csv`, `load_csv_from_content`, `get_session_info`, `list_sessions`, `close_session`, `filter_rows`, `sort_data`, `select_columns`, `rename_columns`, `remove_columns`, `add_column`, `group_by_aggregate`, `undo`, `redo`, `get_history`, `save_csv`, `configure_auto_save`, `get_auto_save_status`.
- **History**: snapshot after every operation, undo/redo moves exactly one step.
- **Auto-save**: off by default; supports after-operation / periodic / hybrid × overwrite / backup / versioned / custom.
- **Atomic writes**: shared write coordinator — per-target owner, BLAKE3 fingerprint, temp + fsync + replace, external-modification detection.

## Build and run

```sh
cargo build --release
./target/release/file-tools --transport stdio --log-level info
```

**CLI**

| Flag | Values | Default |
| --- | --- | --- |
| `--command` | `serve` / `bench` | `serve` |
| `--transport` | `stdio` / `http` | `stdio` |
| `--host` | loopback only | `127.0.0.1` |
| `--port` | port number | `8000` |
| `--log-level` | log level | `info` |

## Runtime configuration

Read once at startup. An invalid value makes the process exit non-zero and prints the variable name to stderr **before** accepting MCP.

| Variable | Default | Meaning |
| --- | --- | --- |
| `CSV_MAX_FILE_SIZE` | `1024` (MiB) | Max CSV bytes fed to the parser |
| `CSV_SESSION_TIMEOUT` | `60` (minutes) | Idle session TTL |
| `CSV_MAX_SESSIONS` | `100` | Concurrent sessions |

## CSV benchmark

**Environment:** macOS arm64 (Apple M5, 24 GB) · Python 3.11.18 · Polars 2.2.0 · pandas 3.1.0.

**Method:** 3 warm-up runs + 10 measured runs per configuration; tables report the median (ms). All runs valid (0 invalid runs).

**Fixtures** (fixed seed, 9 columns):

| Size | Rows |
| --- | ---: |
| 10 MB | 126,330 |
| 100 MB | 1,249,240 |
| 500 MB | 6,193,486 |

### Reading the results correctly

There are **four** configurations, not two:

| Configuration | What it is | Measured via |
| --- | --- | --- |
| `rust_engine` | Rust engine called directly, no MCP | in-process |
| `rust` | Full Rust binary over MCP stdio | stdio |
| `python_polars` | Python + Polars prototype | in-process |
| `python_pandas` | Functionally equivalent pandas baseline (correctness-patched) | in-process or stdio |

**At the pure engine layer, Rust is slower than Python + Polars on `load` and `save`** — both use Polars, but the Python read/write path is faster, and Rust pays an extra BLAKE3 fingerprint cost (~240 ms at 500 MB). This is why the engine table below makes Rust look slower.

**But the overall picture is different:** against the pandas baseline (the valid control for the port decision), Rust is much faster; and Rust's peak RSS is lower than both pandas and Polars.

### Direct engine, 500 MB (Rust engine vs Python + Polars)

| Operation | Autosave | Rust engine | Python + Polars |
| --- | --- | ---: | ---: |
| Load | Off | 772 | 453 |
| Filter | Off | 16 | 14 |
| Save | Off | 207 | 178 |
| Filter | On | 304 | 518 |
| Save | On | 207 | 175 |

Direct engine benchmark, excluding MCP overhead. `save` measures the full write path, including fingerprint and file sync.

Artifact: [`phase-1-benchmark-2026-12-03T115325810463000.json`](benchmarks/results/phase-1-benchmark-2026-12-03T115325810463000.json)

### Four configurations, 100/500 MB

**Full flow** `load → filter → add → undo → redo → save → sort → group_by` (sum of per-operation medians, ms):

| Size | Autosave | Rust MCP | Python + pandas | Python + Polars | Rust engine |
| --- | --- | ---: | ---: | ---: | ---: |
| 100 MB | Off | 228 | 1396 | 168 | 254 |
| 100 MB | On | 581 | 6405 | 548 | 573 |
| 500 MB | Off | 1118 | 7128 | 916 | 1263 |
| 500 MB | On | 2480 | 31758 | 2843 | 2715 |

**Peak RSS** (MB):

| Size | Autosave | Rust MCP | Python + pandas | Python + Polars | Rust engine |
| --- | --- | ---: | ---: | ---: | ---: |
| 100 MB | Off | 417 | 687 | 635 | 447 |
| 100 MB | On | 417 | 686 | 661 | 448 |
| 500 MB | Off | 1834 | 2517 | 2190 | 1910 |
| 500 MB | On | 1835 | 2476 | 2190 | 1925 |

> `rust_engine` RSS is not directly comparable to the other three: the engine bench runs all 10 iterations in a single process, so the allocator retains freed memory; MCP spawns a fresh process per iteration. Python (polars/pandas) also runs all 13 iterations in one process, so its RSS is a peak accumulated across runs — this tends to push Python RSS higher than Rust MCP.

### Sort and group (500 MB)

Multi-column sort (`category` asc, `amount` desc) and group by `category` with count/sum/mean, on the filtered table (2.59M rows, 5 groups). Sort was optimized: switching `sort_data` from eager `DataFrame::sort` (which clones the whole frame) to lazy cut engine sort from 1168 ms to 256 ms (4.6×). Numbers below are from the current artifact, 10 runs:

| Operation | Rust MCP | Rust engine | Python + Polars | Before optimization (engine) |
| --- | ---: | ---: | ---: | ---: |
| sort | 272 | 256 | 261 | 1168 |
| group_by | 11 | 8 | 11 | 12 |

**Group is fast when autosave is off** (< 50 ms even at 500 MB; with autosave on it rises to 53–175 ms because each operation rewrites the whole file). **Sort after optimization is on par with Polars Python** (256 ms engine vs 261 ms Polars Python at 500 MB) — the earlier 4.7× gap was an API-usage issue (eager clone), not a language difference.

### Continuous edit/undo/redo/save flow over stdio

A single `load → filter → add_column → undo → redo → save` flow over MCP stdio, measuring total wall-clock (including every transport round-trip). Both Rust and pandas are measured over stdio:

| Size | Autosave | Rust | Python + pandas | Latency reduction |
| --- | --- | ---: | ---: | ---: |
| 100 MB | Off | 179 | 1307 | **86.3%** |
| 100 MB | On | 432 | 5023 | **91.4%** |
| 500 MB | Off | 805 | 6651 | **87.9%** |
| 500 MB | On | 1859 | 25540 | **92.7%** |

### Startup to MCP `initialize`

| Configuration | median | min | max |
| --- | ---: | ---: | ---: |
| Rust | 6.40 ms | 6.05 | 8.01 |
| Python + pandas (patched) | 785.55 ms | 765.60 | 904.05 |

### Multiple independent sessions (100 MB)

Each session loads its own copy, then runs `load → filter → add_column → undo → redo → save`. `shared` = one process with N concurrent sessions; `processes` = N separate processes. Both modes include load, and loads run concurrently. 5 runs, 0 invalid:

| Mode | N | median | throughput | peak RSS |
| --- | ---: | ---: | ---: | ---: |
| shared | 1 | 182 ms | 5.5 sess/s | 330 MB |
| shared | 2 | 349 ms | 5.7 sess/s | 632 MB |
| shared | 4 | 494 ms | 8.1 sess/s | 1229 MB |
| shared | 8 | 1060 ms | 7.6 sess/s | 2347 MB |
| processes | 1 | 188 ms | 5.3 sess/s | 330 MB |
| processes | 2 | 241 ms | 8.3 sess/s | 659 MB |
| processes | 4 | 456 ms | 8.8 sess/s | 1328 MB |
| processes | 8 | 844 ms | 9.5 sess/s | 2645 MB |

**At N=1 the two models are on par** (182 vs 188 ms), confirming the same workload. At larger N, `processes` scales better than `shared` (9.5 vs 7.6 sess/s at N=8): `shared` saturates around 8 sess/s because one process competes for CPU/allocator internally — `CsvService::commit` holds the session's write lock while running the Polars transform directly in the async task (no `spawn_blocking`), and Polars uses its own thread pool. `processes` gets OS-level parallelism. Improving this belongs to Phase 2.

### Phase 1 decision gate

| Threshold | Requirement | Result |
| --- | --- | --- |
| vs equivalent pandas | Latency reduction ≥50% **or** RSS ≥40% in each 100/500 MB case, autosave on/off | ✅ continuous flow cuts latency 86–93%; RSS down 26–39% |
| vs Python + Polars | Latency reduction **or** RSS ≥20% in ≥1 main 100/500 MB case | ✅ at 100 MB (RSS down 34–37%); ❌ at 500 MB (RSS down 16%) |

**In short:** Rust clearly beats the pandas baseline on latency and RSS. Against Python + Polars it beats on RSS at 100 MB (34–37%) but not at 500 MB (16%); it only loses to Polars on latency at the pure engine layer.

Details and limitations in the [performance report](docs/benchmarks/phase-1-performance.md).

## Reproducing the benchmark

```sh
cargo build --release

# Four configurations, 10/100/500 MB (needs the csv-editor checkout for the pandas baseline)
PYTHONPATH=benchmarks/.deps python3.11 benchmarks/run.py \
  --sizes 10 100 500 --runs 10 --warmup 3

# Rust engine vs Polars only
PYTHONPATH=benchmarks/.deps python3.11 benchmarks/run.py \
  --sizes 500 --runs 10 --warmup 3 --configs rust_engine python_polars

# Startup and continuous flow over stdio
PYTHONPATH=benchmarks/.deps python3.11 benchmarks/startup.py --runs 10
PYTHONPATH=benchmarks/.deps python3.11 benchmarks/flow.py --sizes 100 500 --runs 10 --warmup 3

# Multiple independent sessions
PYTHONPATH=benchmarks/.deps python3.11 benchmarks/multi_session.py \
  --size 100 --sessions 1 2 4 8 --runs 5 --warmup 2
```

Results depend on machine and cache state. Full artifacts (RSS, min/max, provenance) live in [`benchmarks/results/`](benchmarks/results/); the checksum ledger is in the [artifact archive](docs/benchmarks/phase-1-artifact-archive.md).

## Tests

```sh
cargo test --release
```

56 unit tests + 7 auto-save integration tests + 8 CSV flow integration tests + 5 MCP transport integration tests.
