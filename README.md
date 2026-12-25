# File Tools

A Rust MCP server for working with CSV, Excel, text, archives, JSON/XML, and Power BI semantic models and reports.

- Full documentation: [`docs/README.md`](docs/README.md)
- Tool catalog: [`docs/tool-catalog.md`](docs/tool-catalog.md)
- Performance report: [`docs/benchmarks/phase-1-performance.md`](docs/benchmarks/phase-1-performance.md)

## Features

- CSV and Excel inspection, editing, validation, history, and export.
- Format-preserving Excel saves: edit cell values in an XLSX report and keep its charts, images, pivot tables, tables and VBA, with feature inspection, change preview and a fidelity check before writing.
- CSV comparison by key, import of CSV/TSV/JSON Lines/Parquet, and join/pivot into new sessions.
- Text, Markdown, and ZIP archive tools.
- Filesystem tools (list, search, read, write, create, copy, move, delete) guarded by an allowlist of root directories.
- Read-only PDF tools: document info, text extraction by page, and text search.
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
    F[CSV · Excel · Power BI Model/DAX<br/>PBIX · Report Layout · JSON/XML · Text/Archive · Filesystem]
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

The default discovery mode exposes `search_tools`, `get_tool_schema`, `execute_tool`, `list_tool_groups`, and `get_tool_examples`. Search by group (`csv`, `excel`, `pbix`, `powerbi_model`, `powerbi_report`, `report_layout`, `json_xml`, `yaml_toml`, `markdown`, `filesystem`, `pdf`, `archive`, or `server`) or by a Vietnamese/English group word such as `bảng tính` or `tệp`, page with `offset`/`limit`, then fetch a tool schema or example and call it through `execute_tool`. Use `--tool-mode full` to expose the complete catalog.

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
| `FILE_ALLOWED_ROOTS` | working directory | Root directories the filesystem tools may touch |
| `FILE_MAX_MEMORY_MB` | unset | Process-wide memory budget for heavy operations; unset means no budget |
| `CSV_MAX_SESSION_MEMORY_MB` | unset | Per-session memory budget; a load above it fails with `memory_budget_exceeded` |
| `FILE_MAX_CONCURRENT_OPERATIONS` | unset | Maximum concurrent heavy operations (load, save, export, join, pivot); unset means no limit |

The three budget variables accept positive integers only. When unset or empty they keep the previous behaviour of no budget and no concurrency limit.

`FILE_ALLOWED_ROOTS` is a list separated by `:` on Unix and `;` on Windows. Relative entries are resolved from the working directory at startup, and every entry must be an existing directory. When the variable is absent or empty, only the working directory at startup is allowed. Filesystem tools reject any path whose canonical form (after following symlinks) is outside every allowed root.

## Filesystem tools

The `filesystem` group works on UTF-8 text files and directories inside the allowlist. All paths are absolute or resolved from the working directory; every path is checked against `FILE_ALLOWED_ROOTS` before touching the disk.

| Tool | Parameters | Behaviour |
| --- | --- | --- |
| `list_files` | `path`, `recursive`, `include_hidden`, `limit` | List entries (direct by default). `limit` defaults to 500, capped at 5000; `truncated` marks a cut result. |
| `search_files` | `path`, `query`, `recursive`, `include_hidden`, `limit` | Match entry names by case-insensitive substring; never reads file content. |
| `get_file_info` | `path` | Return canonical path, kind, size, modified time and flags. No content. |
| `read_file` | `path`, `max_bytes` | Read UTF-8 text. `max_bytes` defaults to 10 MiB, capped at 50 MiB; rejects invalid UTF-8 and oversized files. |
| `write_file` | `path`, `content`, `create_parents`, `overwrite` | Write UTF-8 text atomically. Refuses to replace an existing file unless `overwrite: true`. |
| `create_directory` | `path`, `create_parents` | Create a directory; parents are created by default. |
| `copy_file` | `source_path`, `destination_path`, `overwrite` | Copy one regular file atomically. Refuses an existing destination unless `overwrite: true`. |
| `move_file` | `source_path`, `destination_path`, `overwrite` | Move or rename one regular file. Refuses an existing destination unless `overwrite: true`. |
| `delete_file` | `path`, `confirm` | Delete one regular file. Requires `confirm: true`; directories and symlinks are refused. |

`rename_file` is not a separate tool: call `move_file` with a destination in the same directory. Recursive listing never follows symlinks, and no tool deletes directories or content recursively. Errors use stable codes: `invalid_path`, `invalid_query`, `path_not_allowed`, `not_found`, `already_exists`, `not_a_file`, `not_a_directory`, `invalid_utf8`, `file_too_large`, `confirmation_required`, `io_error`.

To allow more directories, set `FILE_ALLOWED_ROOTS` in the MCP server process environment, for example an `env` block in the Codex/Claude configuration:

```toml
[mcp_servers.file-tools]
command = "/absolute/path/to/file-tools"
args = ["--transport", "stdio"]
env = { FILE_ALLOWED_ROOTS = "/home/me/projects:/home/me/notes" }
```

The `powerbi_dax_query_runner` also reads `POWERBI_ACCESS_TOKEN` when called. Set it in the MCP server process environment to a Power BI access token with dataset read/build access and the Execute Queries tenant setting enabled. The token is not accepted as a tool argument or persisted by the server. This runner targets Power BI Service; Azure Analysis Services and direct XMLA connections are not supported. See the [Power BI Execute Queries API](https://learn.microsoft.com/en-us/rest/api/power-bi/datasets/execute-queries) for API permissions and limits.

## PDF tools

The `pdf` group is read-only. Paths go through the same allowlist and size ceiling as the filesystem tools, and only PDFs with a text layer are supported: scanned images are not OCR'd.

| Tool | Parameters | Behaviour |
| --- | --- | --- |
| `pdf_info` | `path` | Return version, page count, encryption flag and metadata (title, author, subject, keywords, creator, producer, dates). |
| `extract_pdf_text` | `path`, `pages`, `max_chars` | Extract text from the whole document or the given 1-based pages. `max_chars` defaults to 100000, capped at 1000000; `truncated` marks a cut result. |
| `search_pdf_text` | `path`, `query`, `case_sensitive`, `max_results`, `context_chars` | Find a query in the text layer and return matching pages with snippets. `max_results` defaults to 50 (cap 500); `context_chars` defaults to 80 (cap 500). |

Encrypted PDFs are rejected with `pdf_encrypted`; unreadable files return `invalid_pdf`. Other stable codes: `invalid_page`, `invalid_query`, `file_too_large`, `path_not_allowed`, `io_error`.

## Development

```sh
cargo build --locked --release
cargo test --release
cargo fmt --all -- --check
```

Generate the tool catalog with `./target/release/file-tools --command catalog`. See [`docs/benchmarks/phase-1-performance.md`](docs/benchmarks/phase-1-performance.md) for benchmark results and reproduction steps.
