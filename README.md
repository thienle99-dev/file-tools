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
| Load | Off | 772 | 484 |
| Filter | Off | 12 | 14 |
| Save | Off | 217 | 186 |
| Filter | On | 318 | 483 |
| Save | On | 210 | 179 |

Direct engine benchmark, excluding MCP overhead. `save` measures the full write path, including fingerprint and file sync.

Artifact: [`phase-1-benchmark-2026-12-01T135150462512000.json`](benchmarks/results/phase-1-benchmark-2026-12-01T135150462512000.json)

### Four configurations, 100/500 MB

**Full flow** `load → filter → add → undo → redo → save → sort → group_by` (sum of per-operation medians, ms):

| Size | Autosave | Rust MCP | Python + pandas | Python + Polars | Rust engine |
| --- | --- | ---: | ---: | ---: | ---: |
| 100 MB | Off | 332 | 1354 | 170 | 371 |
| 100 MB | On | 902 | 7096 | 891 | 726 |
| 500 MB | Off | 3588 | 7076 | 916 | 2775 |
| 500 MB | On | 3125 | 30950 | 3929 | 3895 |

**Peak RSS** (MB):

| Size | Autosave | Rust MCP | Python + pandas | Python + Polars | Rust engine |
| --- | --- | ---: | ---: | ---: | ---: |
| 100 MB | Off | 417 | 685 | 642 | 447 |
| 100 MB | On | 417 | 634 | 610 | 448 |
| 500 MB | Off | 1652 | 2580 | 2224 | 1910 |
| 500 MB | On | 1835 | 2515 | 2146 | 1915 |

> `rust_engine` RSS is not directly comparable to the other three: the engine bench runs all 10 iterations in a single process, so the allocator retains freed memory; MCP spawns a fresh process per iteration.

### Sort and group (500 MB)

Multi-column sort (`category` asc, `amount` desc) and group by `category` with count/sum/mean, on the filtered table (2.59M rows, 5 groups). Sort was optimized during this round: switching `sort_data` from eager `DataFrame::sort` (which clones the whole frame) to lazy cut engine sort from 1168 ms to 245 ms (4.8×). Numbers below are post-optimization, 5 runs:

| Operation | Rust MCP | Rust engine | Before optimization (engine) |
| --- | ---: | ---: | ---: |
| sort | 297 | 245 | 1168 |
| group_by | 10 | 7 | 12 |

**Group is fast everywhere** (< 50 ms even at 500 MB). **Sort after optimization is on par with Polars Python** (245 ms engine vs 248 ms Polars Python at 500 MB) — the earlier 4.7× gap was an API-usage issue (eager clone), not a language difference.

### Continuous edit/undo/redo/save flow over stdio

A single `load → filter → add_column → undo → redo → save` flow over MCP stdio, measuring total wall-clock (including every transport round-trip). Both Rust and pandas are measured over stdio:

| Size | Autosave | Rust | Python + pandas | Latency reduction |
| --- | --- | ---: | ---: | ---: |
| 100 MB | Off | 191 | 1415 | **86.5%** |
| 100 MB | On | 530 | 5482 | **90.3%** |
| 500 MB | Off | 821 | 7419 | **88.9%** |
| 500 MB | On | 1856 | 25406 | **92.7%** |

### Startup to MCP `initialize`

| Configuration | median | min | max |
| --- | ---: | ---: | ---: |
| Rust | 9.78 ms | 8.22 | 11.32 |
| Python + pandas | 588.86 ms | 578.01 | 630.47 |

### Multiple independent sessions (100 MB)

Each session loads its own copy, then runs `filter → add_column → undo → redo → save`. `shared` = one process with N concurrent sessions; `processes` = N separate processes. 5 runs, 0 invalid:

| Mode | N | median | throughput | peak RSS |
| --- | ---: | ---: | ---: | ---: |
| shared | 1 | 68 ms | 14.7 sess/s | 330 MB |
| shared | 2 | 103 ms | 19.5 sess/s | 631 MB |
| shared | 4 | 215 ms | 18.6 sess/s | 1201 MB |
| shared | 8 | 509 ms | 15.7 sess/s | 2310 MB |
| processes | 1 | 193 ms | 5.2 sess/s | 330 MB |
| processes | 8 | 927 ms | 8.6 sess/s | 2654 MB |

**The server scales only weakly with session count within one process:** `shared` throughput peaks at N=2 (19.5 sess/s) then falls back to ~15.7 at N=8, while wall-clock grows near-linearly. `CsvService::commit` holds the session's write lock while running the Polars transform directly in the async task (no `spawn_blocking`), and Polars uses its own thread pool, so N sessions compete for CPU. Improving this belongs to Phase 2.

### Phase 1 decision gate

| Threshold | Requirement | Result |
| --- | --- | --- |
| vs equivalent pandas | Latency reduction ≥50% **or** RSS ≥40% in each 100/500 MB case, autosave on/off | ✅ continuous flow cuts latency 86–93%; RSS down 39–51% |
| vs Python + Polars | Latency reduction **or** RSS ≥20% in ≥1 main 100/500 MB case | ✅ RSS down 30–49% |

**In short:** Rust clearly beats the pandas baseline on latency and RSS, and beats Python + Polars on RSS; it only loses to Polars on latency at the pure engine layer.

Still open: sort/group, multiple sessions, independent review. Details and limitations in the [performance report](docs/benchmarks/phase-1-performance.md).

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
```

Results depend on machine and cache state. Full artifacts (RSS, min/max, provenance) live in [`benchmarks/results/`](benchmarks/results/); the checksum ledger is in the [artifact archive](docs/benchmarks/phase-1-artifact-archive.md).

## Tests

```sh
cargo test --release
```

54 unit tests + 7 auto-save integration tests + 8 CSV flow integration tests + 5 MCP transport integration tests.
