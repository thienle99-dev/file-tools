# Kiểm kê source Python tham chiếu

Trạng thái: hoàn tất bước kiểm kê.  
Tham chiếu: [Plan tổng thể](../csv-rust-migration-plan.md) · [Compatibility matrix](compatibility-matrix.md) · [Known bugs](known-bugs.md).

## 1. Source commit

| Trường | Giá trị |
| --- | --- |
| Đường dẫn | `/Users/thienlvc/Documents/mcp/csv-editor` |
| Commit | `14cac519e00998ba5d8ec316539f32571355fc51` |
| Ngày commit | 2026-07-14 15:19:34 +0530 |
| Chủ đề | Merge pull request #6 from mseep-ai/add-mseep-badge |
| Branch | `main` |
| Tag gần nhất | `v2.0.0` |
| Trạng thái working tree | sạch; chỉ có `AGENTS.md` untracked (không thuộc source) |

Không sửa checkout Python gốc. Mọi probe chỉ đọc hoặc chạy trong thư mục tạm; artifact do probe tạo ra (`session_*_autosave.csv`) đã được xoá, `git status` trở về chỉ còn `AGENTS.md`.

## 2. Môi trường đo baseline

| Thành phần | Phiên bản |
| --- | --- |
| Python | 3.11.18 (Clang 21.0.3) |
| pandas | 3.1.0 |
| numpy | 2.4.6 |
| fastmcp | 3.4.11 |
| pydantic | 2.14.1 |
| pyarrow | 26.0.0 |
| openpyxl | 3.1.5 |
| tabulate | 0.10.0 |
| uv | 0.13.6 |
| OS | macOS 27.2 (build 26B123) |
| CPU | Apple M5, 10 core |
| RAM | 24 GB |

Dependency khai báo trong `pyproject.toml`: `fastmcp>=3.2,<4`, `pandas>=2.2.3`, `numpy>=2.1.3`, `pydantic>=2.13`, `aiofiles>=25`, `python-dateutil>=2.9.0`, `httpx>=0.28`, `openpyxl>=3.1.5`, `pyarrow>=23`, `tabulate>=0.10`, `pytz>=2024.2`, `pydantic-settings>=2.13`. Optional `performance`: `numexpr`, `bottleneck`, `fastparquet`.

Lưu ý: `pandas 3.1.0` mới hơn mức `>=2.2.3` trong manifest. Một số lỗi dưới đây (ví dụ `fillna(method=...)`) là hệ quả của API pandas 3.x đã bị loại bỏ. Baseline phải ghi rõ phiên bản thực tế đã dùng, không chỉ manifest.

## 3. Bản đồ module

| File | Dòng | Vai trò |
| --- | --- | --- |
| `src/csv_editor/server.py` | 640 | Đăng ký 39 tools, 1 resource, 2 resource template, 2 prompt; CLI entrypoint |
| `src/csv_editor/tools/io_operations.py` | 431 | load/export/session info/list/close |
| `src/csv_editor/tools/transformations.py` | 663 | filter/sort/select/rename/add/remove/cast/fill/dedupe/update |
| `src/csv_editor/tools/analytics.py` | 700 | statistics/correlation/group/value_counts/outliers/profile |
| `src/csv_editor/tools/validation.py` | 822 | schema/quality/anomalies |
| `src/csv_editor/tools/history_operations.py` | 315 | undo/redo/history/restore/clear/export history |
| `src/csv_editor/tools/auto_save_operations.py` | 235 | configure/disable/status/manual save |
| `src/csv_editor/tools/data_operations.py` | 3 | chỉ re-export, không có logic |
| `src/csv_editor/models/csv_session.py` | 468 | `CSVSession`, `SessionManager`, settings |
| `src/csv_editor/models/history_manager.py` | 456 | `HistoryManager`, snapshot, persistence |
| `src/csv_editor/models/auto_save.py` | 246 | `AutoSaveConfig`, `AutoSaveManager` |
| `src/csv_editor/models/data_models.py` | 244 | enum và pydantic model |
| `src/csv_editor/utils/validators.py` | 205 | validate path/url/column/expression |
| `src/csv_editor/resources/csv_resources.py` | 22 | placeholder, **không được server dùng** |
| `src/csv_editor/prompts/data_prompts.py` | 13 | placeholder, **không được server dùng** |

Tổng: 5.515 dòng Python.

## 4. Kiểm kê 39 tools

Đếm bằng introspection `mcp.list_tools()` trên môi trường baseline, không đếm thủ công. Cột "MCP params" là schema thực tế client thấy; cột "Ghi chú" ghi khác biệt với implementation.

| # | Tool | Required | MCP params | Nhóm |
| --- | --- | --- | --- | --- |
| 1 | `health_check` | — | — | info |
| 2 | `get_server_info` | — | — | info |
| 3 | `load_csv` | `file_path` | `file_path`, `encoding`, `delimiter`, `session_id` | io |
| 4 | `load_csv_from_url` | `url` | `url`, `encoding`, `delimiter`, `session_id` | io |
| 5 | `load_csv_from_content` | `content` | `content`, `delimiter`, `session_id`, `has_header` | io |
| 6 | `export_csv` | `session_id` | `session_id`, `file_path`, `format`, `encoding`, `index` | io |
| 7 | `get_session_info` | `session_id` | `session_id` | io |
| 8 | `list_sessions` | — | — | io |
| 9 | `close_session` | `session_id` | `session_id` | io |
| 10 | `filter_rows` | `session_id`, `conditions` | `session_id`, `conditions`, `mode` | transform |
| 11 | `sort_data` | `session_id`, `columns` | `session_id`, `columns` | transform |
| 12 | `select_columns` | `session_id`, `columns` | `session_id`, `columns` | transform |
| 13 | `rename_columns` | `session_id`, `mapping` | `session_id`, `mapping` | transform |
| 14 | `add_column` | `session_id`, `name` | `session_id`, `name`, `value`, `formula` | transform |
| 15 | `remove_columns` | `session_id`, `columns` | `session_id`, `columns` | transform |
| 16 | `change_column_type` | `session_id`, `column`, `dtype` | `session_id`, `column`, `dtype`, `errors` | transform |
| 17 | `fill_missing_values` | `session_id` | `session_id`, `strategy`, `value`, `columns` | transform |
| 18 | `remove_duplicates` | `session_id` | `session_id`, `subset`, `keep` | transform |
| 19 | `update_column` | `session_id`, `column`, `operation` | `session_id`, `column`, `operation`, `value`, `pattern`, `replacement` | transform |
| 20 | `get_statistics` | `session_id` | `session_id`, `columns`, `include_percentiles` | analytics |
| 21 | `get_column_statistics` | `session_id`, `column` | `session_id`, `column` | analytics |
| 22 | `get_correlation_matrix` | `session_id` | `session_id`, `method`, `columns`, `min_correlation` | analytics |
| 23 | `group_by_aggregate` | `session_id`, `group_by`, `aggregations` | `session_id`, `group_by`, `aggregations` | analytics |
| 24 | `get_value_counts` | `session_id`, `column` | `session_id`, `column`, `normalize`, `sort`, `ascending`, `top_n` | analytics |
| 25 | `detect_outliers` | `session_id` | `session_id`, `columns`, `method`, `threshold` | analytics |
| 26 | `profile_data` | `session_id` | `session_id`, `include_correlations`, `include_outliers` | analytics |
| 27 | `validate_schema` | `session_id`, `schema` | `session_id`, `schema` | validation |
| 28 | `check_data_quality` | `session_id` | `session_id`, `rules` | validation |
| 29 | `find_anomalies` | `session_id` | `session_id`, `columns`, `sensitivity`, `methods` | validation |
| 30 | `configure_auto_save` | `session_id` | `session_id`, `enabled`, `mode`, `strategy`, `interval_seconds`, `max_backups`, `backup_dir`, `custom_path`, `format`, `encoding` | autosave |
| 31 | `disable_auto_save` | `session_id` | `session_id` | autosave |
| 32 | `get_auto_save_status` | `session_id` | `session_id` | autosave |
| 33 | `trigger_manual_save` | `session_id` | `session_id` | autosave |
| 34 | `undo` | `session_id` | `session_id` | history |
| 35 | `redo` | `session_id` | `session_id` | history |
| 36 | `get_history` | `session_id` | `session_id`, `limit` | history |
| 37 | `restore_to_operation` | `session_id`, `operation_id` | `session_id`, `operation_id` | history |
| 38 | `clear_history` | `session_id` | `session_id` | history |
| 39 | `export_history` | `session_id`, `file_path` | `session_id`, `file_path`, `format` | history |

Ghi chú khác biệt MCP surface so với implementation:

- `load_csv`: implementation nhận thêm `header`, `na_values`, `parse_dates` nhưng wrapper MCP **không expose**. Client không thể dùng ba tham số này.
- `filter_rows`: docstring liệt kê operator `'=='`; enum `ComparisonOperator` dùng `'='`. Implementation thực tế so sánh chuỗi `"=="`, nên enum không được dùng cho filter.
- `export_csv`: wrapper chuyển `format: str` sang `ExportFormat`; gọi thẳng implementation với string sẽ lỗi (xem known bugs).

## 5. Resources và prompts

| Loại | Định danh | Ghi chú |
| --- | --- | --- |
| Resource | `sessions://active` | Trả `list[SessionInfo]` |
| Resource template | `csv://{session_id}/data` | Trả `{session_id, data, shape}`; `data` là `df.to_dict("records")` |
| Resource template | `csv://{session_id}/schema` | Trả `{session_id, columns, dtypes, shape}` |
| Prompt | `analyze_csv_prompt` | args: `session_id` (bắt buộc), `analysis_type` (mặc định `summary`) |
| Prompt | `data_cleaning_prompt` | args: `session_id` (bắt buộc) |

`src/csv_editor/resources/csv_resources.py` và `src/csv_editor/prompts/data_prompts.py` là placeholder **không được `server.py` import**. Resource/prompt thật được định nghĩa inline trong `server.py`. Khi port, chỉ cần tương thích surface thật, không port placeholder.

## 6. Cấu hình qua biến môi trường

| Biến | Mặc định | Nơi đọc |
| --- | --- | --- |
| `CSV_MAX_FILE_SIZE` | `1024` (MB) | `get_server_info` |
| `CSV_SESSION_TIMEOUT` | `60` (phút) | `get_server_info` |
| `CSV_EDITOR_CSV_HISTORY_DIR` | `.csv_history` | `CSVSettings` (prefix `CSV_EDITOR_`, không phân biệt hoa thường) |

`SessionManager` hard-code `max_sessions=100`, `ttl_minutes=60`; hai biến `CSV_MAX_FILE_SIZE`/`CSV_SESSION_TIMEOUT` chỉ được **báo cáo** trong `get_server_info`, không thực sự điều khiển giới hạn.

## 7. CLI

```
--transport {stdio,http}   mặc định stdio
--host                     mặc định 0.0.0.0
--port                     mặc định 8000
--log-level {DEBUG,INFO,WARNING,ERROR}  mặc định INFO
```

`--transport sse` bị argparse từ chối (exit code 2). Host mặc định `0.0.0.0` trái với yêu cầu loopback-only của plan; đây là thay đổi có chủ đích cần ghi trong compatibility matrix.

## 8. Điều hướng

[Mục lục](../README.md) · [Compatibility matrix](compatibility-matrix.md) · [Known bugs](known-bugs.md) · [Behavior contract](behavior-contract.md)
