# File Tools

A Rust MCP server for working with CSV, Excel, text, archives, JSON/XML, and Power BI semantic models and reports.

- Full documentation: [`docs/README.md`](docs/README.md)
- Tool catalog: [`docs/tool-catalog.md`](docs/tool-catalog.md)
- Performance report: [`docs/benchmarks/phase-1-performance.md`](docs/benchmarks/phase-1-performance.md)

## Features

- CSV and Excel inspection, editing, validation, history, and export.
- Text, Markdown, filesystem, and ZIP archive tools.
- JSON Pointer/JSONPath queries, JSON Patch, XML inspection, and edits.
- Power BI semantic model inspection, DAX analysis, and Report Layout tools.
- Preview-first file writes, atomic replacement, and external-change detection.

## Architecture

```mermaid
flowchart LR
    C[Codex · Claude Code · Grok Build · OpenCode]
    T[stdio or Streamable HTTP]
    M[Server startup and MCP tool registry]
    D[Tool discovery<br/>search · schema · execute]
    A[Feature tool adapters]
    F[CSV · Excel · Power BI Model/DAX<br/>PBIX · Report Layout · JSON/XML · Text/Archive]
    S[Services and managers<br/>sessions · workbooks · PBIX]
    X[Engines<br/>Polars · spreadsheet · file parsers]
    W[Shared file I/O<br/>write coordinator · atomic writes]
    FS[(Local files)]
    CFG[CLI and runtime configuration]

    C <--> T
    T --> M
    CFG --> M
    M --> D
    D --> A
    A --> F
    F --> S
    S --> X
    X --> W
    W --> FS
```

## MCP interface

The default discovery mode exposes `search_tools`, `get_tool_schema`, and `execute_tool`. Search by group (`csv`, `excel`, `pbix`, `powerbi_model`, `powerbi_report`, `report_layout`, `json_xml`, `markdown`, `filesystem`, `archive`, or `server`), then fetch a tool schema and call it through `execute_tool`. Use `--tool-mode full` to expose the complete catalog.

Local clients should use stdio. The server also supports Streamable HTTP at `/mcp`, bound to loopback:

```sh
file-tools --transport http --host 127.0.0.1 --port 8000
```

## Install

### Linux release binary

[Release v0.1.0](https://github.com/thienle99-dev/file-tools/releases/tag/v0.1.0) includes a Linux x86_64 archive and SHA-256 checksum. macOS and Windows users can build from source below.

```sh
mkdir -p "$HOME/.local/bin"
cd /tmp
curl -LO https://github.com/thienle99-dev/file-tools/releases/download/v0.1.0/file-tools-v0.1.0-linux-x64.tar.gz
curl -LO https://github.com/thienle99-dev/file-tools/releases/download/v0.1.0/file-tools-v0.1.0-linux-x64.tar.gz.sha256
sha256sum -c file-tools-v0.1.0-linux-x64.tar.gz.sha256
tar -xzf file-tools-v0.1.0-linux-x64.tar.gz
install -m 755 file-tools "$HOME/.local/bin/file-tools"
```

### Build from source

Install Git and [rustup](https://rustup.rs/). The repository pins Rust 1.99.1; rustup installs it automatically when Cargo runs.

```sh
git clone https://github.com/thienle99-dev/file-tools.git
cd file-tools
cargo build --locked --release
```

The binary is `target/release/file-tools` on macOS/Linux and `target\release\file-tools.exe` on Windows.

## Connect an MCP client

Replace the example executable path with its absolute path. On Windows, use the `.exe` path and escape backslashes in JSON/TOML configuration files.

### Codex

Codex CLI, its IDE extension, and the desktop app share MCP configuration. See the [Codex MCP guide](https://developers.openai.com/codex/mcp/).

```sh
codex mcp add file-tools -- "/absolute/path/to/file-tools" --transport stdio
codex mcp list
```

Or add this to `~/.codex/config.toml`:

```toml
[mcp_servers.file-tools]
command = "/absolute/path/to/file-tools"
args = ["--transport", "stdio"]
```

### Claude Code

See the [Claude Code MCP guide](https://code.claude.com/docs/en/mcp/).

```sh
claude mcp add --scope user --transport stdio file-tools -- \
  "/absolute/path/to/file-tools" --transport stdio
claude mcp list
```

Use `--scope project` instead of `--scope user` to limit the server to the current project. Project-scoped servers may require approval.

### Grok Build

Grok Build offers a CLI for its Terminal UI and configuration files for the Agents Window. See the [Terminal UI MCP guide](https://docs.grok.com/build/features/mcp-servers) and [Agents Window MCP guide](https://docs.grok.com/build/agents-window/mcp).

For the Terminal UI, register the binary with the CLI:

```sh
grok mcp add file-tools -- /absolute/path/to/file-tools --transport stdio
grok mcp list
```

For the Agents Window, add it in Customize → MCP, or edit `~/.cursor/mcp.json` for all projects or `.cursor/mcp.json` in a project:

```json
{
  "mcpServers": {
    "file-tools": {
      "command": "/absolute/path/to/file-tools",
      "args": ["--transport", "stdio"]
    }
  }
}
```

The Agents Window still uses the `.cursor/mcp.json` filenames for compatibility. Confirm the connection in Customize → MCP.

### OpenCode

See the [OpenCode MCP guide](https://opencode.ai/docs/mcp-servers/). Register the binary globally from the CLI:

```sh
opencode mcp add file-tools --global -- /absolute/path/to/file-tools --transport stdio
opencode mcp list
```

To configure it for one project instead, add a local server to `opencode.json` or `opencode.jsonc`:

```json
{
  "$schema": "https://opencode.ai/config.json",
  "mcp": {
    "servers": {
      "file-tools": {
        "type": "local",
        "command": ["/absolute/path/to/file-tools", "--transport", "stdio"]
      }
    }
  }
}
```

Use the project's OpenCode session to check the connection.

## Runtime configuration

Values are read at startup. Invalid values make the server exit before accepting MCP connections.

| Variable | Default | Description |
| --- | --- | --- |
| `CSV_MAX_FILE_SIZE` | `1024` MiB | Maximum CSV input size |
| `CSV_SESSION_TIMEOUT` | `60` minutes | Idle session timeout |
| `CSV_MAX_SESSIONS` | `100` | Maximum concurrent sessions |

The `powerbi_dax_query_runner` also reads `POWERBI_ACCESS_TOKEN` when called. Set it in the MCP server process environment to a Power BI access token with dataset read/build access and the Execute Queries tenant setting enabled. The token is not accepted as a tool argument or persisted by the server. This runner targets Power BI Service; Azure Analysis Services and direct XMLA connections are not supported. See the [Power BI Execute Queries API](https://learn.microsoft.com/en-us/rest/api/power-bi/datasets/execute-queries) for API permissions and limits.

## Development

```sh
cargo build --locked --release
cargo test --release
cargo fmt --all -- --check
```

Generate the tool catalog with `./target/release/file-tools --command catalog`. See [`docs/benchmarks/phase-1-performance.md`](docs/benchmarks/phase-1-performance.md) for benchmark results and reproduction steps.
