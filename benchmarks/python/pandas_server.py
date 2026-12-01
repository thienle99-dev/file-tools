"""Chạy server MCP pandas (baseline tương đương chức năng) qua stdio.

Áp `baseline_patch.apply()` rồi **reload** module server để mọi tool binding trỏ
tới hàm đã vá cuối cùng (server.py bind `from .tools.X import Y as _Y` lúc
import; apply() import server ở bước 4.16, trước khi 4.24 bọc lại vài tool, nên
phải reload).

Dùng cho đo luồng liên tục qua stdio. Không sửa checkout Python gốc.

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
