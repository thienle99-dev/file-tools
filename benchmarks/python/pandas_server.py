"""Run the pandas MCP server (functionally equivalent baseline) over stdio.

Applies `baseline_patch.apply()` then **reloads** the server module so every
tool binding points at the final patched function (server.py binds
`from .tools.X import Y as _Y` at import time; apply() imports server at step
4.16, before 4.24 re-wraps a few tools, so a reload is required).

Used for the continuous-flow-over-stdio measurement. Does not modify the
original Python checkout.

Chạy:
    PYTHONPATH=<checkout>:<benchmarks/python>:<benchmarks/.deps> \
        <python> benchmarks/python/pandas_server.py
"""

from __future__ import annotations

import importlib
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))

import baseline_patch  # noqa: E402

baseline_patch.apply()

import src.csv_editor.server as server_mod  # noqa: E402

importlib.reload(server_mod)

if __name__ == "__main__":
    server_mod.mcp.run()
