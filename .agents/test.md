---
run-agent: codex
permission: safe-edit
---

# Test

Writes and runs tests for this Rust CSV MCP server, covering the behavior described in the prompt.

## Task

- Write unit tests next to the code under test and/or integration tests in `tests/` (`csv_flow.rs`, `autosave_flow.rs`, `mcp_transports.rs`) as appropriate
- Test the behavior described in the prompt, including edge cases and error paths (invalid input, missing session, external file modification, timeout/validation failures)
- Follow testing conventions from `AGENTS.md`:
  - Integration tests spawn the real binary and talk JSON-RPC over stdin/stdout; do not test the library in place of the binary for flow tests
  - Use `tempfile` for CSV fixtures; never hardcode paths
  - The `initialize` response must report `serverInfo.name == "CSV Editor"` (not the `rmcp` default)
- Run `cargo fmt --all`, `cargo clippy --locked --all-targets -- -D warnings`, and `cargo test --release`
- Fix test failures caused by the implementation; if a failure indicates a bug in the code under test, report it with evidence instead of weakening the test

## Out of Scope

- Implementing new features or changing production behavior (report bugs found instead)
- Reviewing code style or architecture outside the tests written
- Adding new dependencies (unless the prompt explicitly requires one)

## Output Format

Report:

- Tests added or changed, with the behavior each one covers
- Full result of the test run (pass/fail counts and any failures with their output)
- Any bugs discovered in the code under test, with reproduction evidence

## Done When

- Tests covering the described behavior are written
- `cargo fmt`, `cargo clippy`, and `cargo test --release` pass, or failures are reported with evidence
