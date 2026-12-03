# Repository Guidelines

## Project Structure

This is a Rust MCP server for CSV operations, built on Polars. The binary entry point is `src/main.rs`; reusable server code is in `src/lib.rs`. CSV behavior lives under `src/features/csv/`, split into `engine/`, `session/`, `history/`, `autosave/`, and `service.rs`. Shared file coordination and atomic writes are under `src/shared/file_io/`. Integration tests are in `tests/`; unit tests sit beside the code they exercise. Benchmark scripts, fixtures, and recorded results are under `benchmarks/`; design notes and performance reports are under `docs/`.

## Build, Test, and Development

- `cargo build --release` builds the optimized server at `target/release/file-tools`.
- `./target/release/file-tools --transport stdio` runs the MCP server locally.
- `cargo test --release` runs unit and integration tests.
- `cargo fmt --all -- --check` checks Rust formatting; run `cargo fmt --all` to apply it.
- `cargo clippy --locked --all-targets -- -D warnings` checks all targets for lints.
- A focused load benchmark: `target/release/file-tools --command bench --csv benchmarks/data/fixture_100mb.csv --runs 2 --warmup 0 --load-only`.
- The comparative harness is `PYTHONPATH=benchmarks/.deps python3.11 benchmarks/run.py --sizes 10 --runs 10 --warmup 3`; build release first and retain raw artifacts with provenance.

## Style and Tests

Use `rustfmt` defaults (4-space indentation). Name modules, files, functions, and variables `snake_case`; use `UpperCamelCase` for types and `SCREAMING_SNAKE_CASE` for constants. Keep behavior close to its feature module and shared filesystem policy in `src/shared/file_io/`. Add focused unit tests beside implementation and integration coverage in `tests/`; name tests for the behavior they assert, such as `load_csv_preserves_inferred_types`. Run the relevant test target, then the full `cargo test --release` when changing shared behavior.

## Commits and Pull Requests

Recent commits use concise imperative subjects, sometimes with a Conventional Commit prefix (for example, `perf(bench): ...`). Keep each commit scoped to one change. PRs should explain behavior and compatibility impact, list validation commands and results, link related issues, and include benchmark configuration, raw artifact, and provenance for performance claims. Do not overwrite frozen benchmark artifacts; add a new uniquely named result instead.

## Configuration and Data Safety

Runtime limits are configured with `CSV_MAX_FILE_SIZE`, `CSV_SESSION_TIMEOUT`, and `CSV_MAX_SESSIONS`. Keep secrets out of fixtures and benchmark artifacts; use generated or sanitized CSV data.
