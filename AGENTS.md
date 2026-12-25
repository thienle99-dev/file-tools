# Repository Guidelines

## Project Structure

Rust MCP server for CSV operations (ported from Python `csv-editor`). Built on Polars.

- **Binary**: `src/main.rs` — CLI, config, transport bootstrap.
- **Library**: `src/lib.rs` — module roots (`config`, `error`, `features`, `server`, `shared`, `bench`).
- **CSV feature**: `src/features/csv/` — `engine/` (expression grammar, transformations), `session/` (state, manager), `history/`, `autosave/` (scheduler, config), `tools.rs` (MCP tool implementations), `service.rs` (in-memory session service).
- **Shared**: `src/shared/file_io/` — `atomic_write.rs` (BLAKE3 fingerprint, temp→fsync→replace), `write_coordinator.rs` (server-wide write lock).
- **Tests**: `tests/csv_flow.rs` (CSV operations over MCP stdio), `tests/autosave_flow.rs` (autosave strategies), `tests/mcp_transports.rs` (stdio transport, JSON-RPC).
- **Benchmarks**: `benchmarks/run.py` (multi-config harness), `benchmarks/results/` (artifacts), `benchmarks/results/frozen/` (frozen baseline).

## Build, Test, and Development

```sh
# Build (requires Rust 1.99.1 — pinned in rust-toolchain.toml)
cargo build --release

# Run MCP server (stdio transport)
./target/release/file-tools --transport stdio --log-level info

# Run benchmark subcommand (direct engine, no transport)
./target/release/file-tools --command bench --csv <path> --runs 10
```

**CLI flags**: `--command` (serve/bench), `--transport` (stdio/http), `--host`, `--port`, `--log-level`. HTTP transport is Phase 3 (stub only).

**Formatting & linting**:
```sh
cargo fmt --all
cargo clippy --locked --all-targets -- -D warnings
```

**Tests** (76 total: 56 unit + 7 autosave + 8 CSV flow + 5 MCP transport):
```sh
cargo test --release
```

Integration tests spawn the real binary over stdio JSON-RPC. They locate the binary via `target/debug/file-tools` relative to the test executable.

**Benchmarks** (needs Python 3.11):
```sh
# Full 4-config harness (needs benchmarks/.deps checkout)
PYTHONPATH=benchmarks/.deps python3.11 benchmarks/run.py --sizes 10 100 500 --runs 10 --warmup 3

# Engine-only (Rust vs Polars)
PYTHONPATH=benchmarks/.deps python3.11 benchmarks/run.py --sizes 500 --runs 10 --warmup 3 --configs rust_engine python_polars

# Startup latency
PYTHONPATH=benchmarks/.deps python3.11 benchmarks/startup.py --runs 10

# Continuous flow over stdio
PYTHONPATH=benchmarks/.deps python3.11 benchmarks/flow.py --sizes 100 500 --runs 10 --warmup 3

# Multi-session scaling
PYTHONPATH=benchmarks/.deps python3.11 benchmarks/multi_session.py --size 100 --sessions 1 2 4 8 --runs 5 --warmup 2
```

Fixture data is generated deterministically (fixed seed) in `benchmarks/data/` — gitignored. Benchmark results in `benchmarks/results/` are committed for provenance; don't overwrite frozen artifacts in `benchmarks/results/frozen/`.

## Architecture Notes

- All CSV operations use a `session_id`. `load_csv` / `load_csv_from_content` create a session when `session_id` is omitted.
- **History**: snapshot after every operation; undo/redo moves exactly one step. `restore_to_operation` jumps to a specific revision.
- **Autosave**: off by default. Modes: `after_operation`, `periodic`, `hybrid`. Strategies: `overwrite`, `backup`, `versioned`, `custom`.
- **Atomic writes**: per-target write lock, BLAKE3 fingerprint, temp→fsync→replace, external-modification detection.
- **Config**: read once at startup from env vars. Invalid values cause non-zero exit before accepting MCP connections.

## Runtime Configuration

| Variable | Default | Meaning |
|---|---|---|
| `CSV_MAX_FILE_SIZE` | `1024` (MiB) | Max CSV bytes for the parser |
| `CSV_SESSION_TIMEOUT` | `60` (minutes) | Idle session TTL |
| `CSV_MAX_SESSIONS` | `100` | Concurrent sessions |

## Testing Quirks

- Integration tests spawn the binary (not the library). They talk JSON-RPC over stdin/stdout.
- The binary path is resolved relative to the test executable (`target/debug/`), so `cargo test` works without a prior manual build (test compilation triggers the build).
- Tests use `tempfile` for CSV fixtures; never hardcode paths.
- The `mcp_transports` test verifies `initialize` returns the project's `serverInfo` (name: "CSV Editor"), not `rmcp`'s default.

## Commits

Concise imperative subjects, sometimes with Conventional Commit prefix (e.g. `perf(bench): …`). One concern per commit. PRs should list validation commands and results, and include benchmark config + raw artifacts for performance claims.

## Multi-Agent Orchestration

The lead agent owns requirement analysis, architecture decisions, task decomposition, dependency management, integration, final review, and acceptance verification.

### Delegation

- Use Luna subagents for codebase exploration, boilerplate implementation, independent feature work, unit tests, documentation, small bug fixes, and refactoring.
- Delegate independent tasks in parallel when that improves execution speed or efficiency.
- Keep trivial tasks with the lead agent when delegation would add overhead.

### Coordination

- Give each subagent explicit responsibilities, file ownership, and acceptance criteria.
- Respect dependencies between tasks and avoid overlapping file ownership.
- Wait for required subagents to finish, then review and integrate their changes.
- Delegate fixes when verification fails and escalate complex issues to the lead agent.
- Do not finish until all acceptance criteria have been verified.
