# Đối chiếu parity — 39 tool CSV (Rust vs compatibility matrix)

Trạng thái: đối chiếu ngày 2026-12-08, dựa trên DTO trong `src/features/csv/tools/dto/` và handler trong `src/features/csv/tools/`.
Tham chiếu: [Compatibility matrix](compatibility-matrix.md) · [Behavior contract](behavior-contract.md) · [Phase 3](../phases/phase-3-mcp-parity.md).

## 1. Quy ước

- **Input** là schema MCP client thấy (`schemars` từ DTO), không phải tham số nội bộ.
- **Output** là khoá JSON thực tế handler trả về.
- **Khác biệt** chỉ ghi khi Rust lệch matrix. Mọi tool mutation đều trả thêm `revision_id` và `save` (trạng thái auto-save) — coi là phần mở rộng chung, không lặp lại từng dòng.
- Envelope: Rust dùng JSON phẳng `{success, session_id, ...}` thay cho `OperationResult.data` của Python. Đây là khác biệt có chủ đích #4 trong matrix.

## 2. Nhóm info (2 tool)

| Tool | Input (Rust) | Output (Rust) | Khác biệt so với matrix |
| --- | --- | --- | --- |
| `health_check` | — | `{success, status, version, active_sessions, max_sessions, session_ttl_minutes}` | Khớp. `active_sessions` chỉ đếm session đang mở, không gồm session hết TTL |
| `get_server_info` | — | `{name, version, description, max_file_size_mb, session_timeout_minutes, max_sessions, capabilities, supported_formats}` | Thêm `max_sessions`; `supported_formats` có thêm `xml`, `pbix` |

## 3. Nhóm io (7 tool)

| Tool | Input (Rust) | Output (Rust) | Khác biệt so với matrix |
| --- | --- | --- | --- |
| `load_csv` | `file_path`*, `encoding?`, `delimiter?`, `session_id?` | `{success, session_id, revision_id, rows, columns, column_names, preview}` | Không có `dtypes`, `memory_usage_mb`; `preview` 5 dòng (matrix ghi Python trả toàn bộ); `encoding` nhận nhưng chỉ utf-8 |
| `load_csv_from_url` | `url`*, `delimiter?`, `session_id?` | `{success, session_id, revision_id, rows, columns, column_names, source_url, preview}` | Không có `shape` lồng; `preview` 5 dòng |
| `load_csv_from_content` | `content`*, `delimiter?`, `session_id?`, `has_header=true` | `{success, session_id, revision_id, rows, columns, column_names, preview}` | Không có `shape` lồng; `preview` 5 dòng |
| `export_csv` | `session_id`*, `file_path`*, `format="csv"`, `encoding="utf-8"` | `{success, session_id, file_path, format, encoding, bytes}` | `file_path` bắt buộc (matrix cho phép None → tempdir); `bytes` thay `file_size_bytes`; không có `rows_exported`; thêm `encoding` |
| `get_session_info` | `session_id`* | `{success, session_id, rows, columns, column_names, file_path?, revisions, can_undo, can_redo}` | Khớp nội dung `SessionInfo` |
| `list_sessions` | — | `{success, sessions:[session_id], count}` | `sessions` là danh sách ID, không phải `SessionInfo`; không có `message`; thêm `count` |
| `close_session` | `session_id`* | `{success, session_id, message}` | Khớp |

Rust có thêm 4 tool không nằm trong 39 tool Python: `save_csv`, `preview_data`, `get_schema`, `describe_data`, `get_unique_values` (nhóm inspection). Chúng thuộc public contract Rust, không phải parity target.

## 4. Nhóm transform (10 tool)

| Tool | Input (Rust) | Output (Rust) | Khác biệt so với matrix |
| --- | --- | --- | --- |
| `filter_rows` | `session_id`*, `conditions`*, `mode="and"` | `{success, session_id, revision_id, rows_before, rows_after, rows_filtered, save}` | Khớp |
| `sort_data` | `session_id`*, `columns`* (`{column, ascending}`) | `{success, session_id, revision_id, rows, columns, save}` | Không có `sorted_by`, `ascending` |
| `select_columns` | `session_id`*, `columns`* | `{success, session_id, revision_id, rows, columns, save}` | Không có `selected_columns`, `columns_removed` |
| `rename_columns` | `session_id`*, `mapping`* | `{success, session_id, revision_id, rows, columns, save}` | Không có `renamed` |
| `add_column` | `session_id`*, `name`*, `value?`, `formula?` | `{success, session_id, revision_id, rows, columns, save}` | Không có `column_added` |
| `remove_columns` | `session_id`*, `columns`* | `{success, session_id, revision_id, rows, columns, save}` | Không có `removed_columns`, `remaining_columns` |
| `change_column_type` | `session_id`*, `column`*, `dtype`*, `errors="coerce"` | `{success, session_id, revision_id, column, original_type, new_type, null_count_before, null_count_after, conversion_errors, save}` | Khớp |
| `fill_missing_values` | `session_id`*, `strategy="drop"`, `value?`, `columns?` | `{success, session_id, revision_id, strategy, rows_before, rows_after, null_counts_before, null_counts_after, save}` | Khớp |
| `remove_duplicates` | `session_id`*, `subset?`, `keep="first"` | `{success, session_id, revision_id, rows_before, rows_after, duplicates_removed, subset, keep, save}` | Khớp |
| `update_column` | `session_id`*, `column`*, `operation`*, `value?`, `pattern?`, `replacement?` | `{success, session_id, revision_id, column, operation, original_sample, updated_sample, rows_updated, save}` | Khớp |

## 5. Nhóm analytics (7 tool)

| Tool | Input (Rust) | Output (Rust) | Khác biệt so với matrix |
| --- | --- | --- | --- |
| `get_statistics` | `session_id`*, `columns?`, `include_percentiles=true` | `{success, session_id, statistics, columns_analyzed, total_rows}` | Khớp; ghi audit `ANALYZE` |
| `get_column_statistics` | `session_id`*, `column`* | `{success, session_id, statistics}` | Khớp; ghi audit `ANALYZE` |
| `get_correlation_matrix` | `session_id`*, `method="pearson"`, `columns?`, `min_correlation?` | `{success, session_id, method, correlation_matrix, high_correlations, columns_analyzed}` | Khớp; ghi audit `ANALYZE` |
| `group_by_aggregate` | `session_id`*, `group_by`*, `aggregations`* | `{success, session_id, revision_id, rows, columns, data, save}` | Không có `grouped_data` lồng; `columns` là tên cột; `data` là mẫu dòng |
| `get_value_counts` | `session_id`*, `column`*, `normalize=false`, `sort=true`, `ascending=false`, `top_n?` | `{success, session_id, column, value_counts, unique_values, null_count, total_count, normalized}` | Khớp; ghi audit `ANALYZE` |
| `detect_outliers` | `session_id`*, `columns?`, `method="iqr"`, `threshold=1.5` | `{success, session_id, method, threshold, outliers, total_outliers, columns_analyzed}` | Khớp; ghi audit `ANALYZE` |
| `profile_data` | `session_id`*, `include_correlations=true`, `include_outliers=true`, `max_rows=100000` | `{success, session_id, profile:{overview, columns, correlations?, outliers?, data_quality_score}}` | Khớp matrix; ghi **một** audit `PROFILE`, helper nội bộ không ghi lồng |

## 6. Nhóm validation (3 tool)

| Tool | Input (Rust) | Output (Rust) | Khác biệt so với matrix |
| --- | --- | --- | --- |
| `validate_schema` | `session_id`*, `schema`* | `{success, session_id, is_valid, summary, validation_errors}` | Khớp; ghi audit `VALIDATE` |
| `check_data_quality` | `session_id`*, `rules?` | `{success, session_id, quality_results:{overall_score, checks, issues, recommendations, quality_level}}` | Khớp; ghi audit `QUALITY_CHECK` |
| `find_anomalies` | `session_id`*, `columns?`, `sensitivity=0.95`, `methods?` | `{success, session_id, anomalies, columns_analyzed, methods_used, sensitivity}` | Khớp; ghi audit `ANOMALY_DETECTION` |

## 7. Nhóm autosave (4 tool)

| Tool | Input (Rust) | Output (Rust) | Khác biệt so với matrix |
| --- | --- | --- | --- |
| `configure_auto_save` | `session_id`*, `enabled`*, `mode?`, `strategy?`, `interval_seconds?`, `max_backups?`, `backup_dir?`, `custom_path?` | `AutoSaveStatusResult` | Không có `format`, `encoding`; trả trạng thái thay vì `data=config` |
| `disable_auto_save` | `session_id`* | `AutoSaveStatusResult` | Trả trạng thái thay vì `OperationResult` |
| `get_auto_save_status` | `session_id`* | `{success, session_id, enabled, mode, strategy, interval_seconds, max_backups, backup_dir, custom_path?, timer_running, dirty_revision?}` | Không có `last_save`, `save_count`; `timer_running` thay `periodic_active` |
| `trigger_manual_save` | `session_id`* | `{success, session_id, save_path, trigger, dirty, error, code}` | Không có `save_count`, `timestamp`; thêm `dirty`, `error`, `code` |

## 8. Nhóm history (6 tool)

| Tool | Input (Rust) | Output (Rust) | Khác biệt so với matrix |
| --- | --- | --- | --- |
| `undo` | `session_id`* | `{success, session_id, revision_id, rows, columns, save}` | Không có `message`, `operation`, `can_undo`, `can_redo` |
| `redo` | `session_id`* | `{success, session_id, revision_id, rows, columns, save}` | Như `undo` |
| `get_history` | `session_id`* | `{success, session_id, revisions:[{id, operation, index, is_current}], audit:[{seq, operation, details, timestamp_ms}]}` | Không có `statistics`; thêm `audit` (kênh audit riêng, tối đa 100 entry) |
| `restore_to_operation` | `session_id`*, `operation_id`* | `{success, session_id, revision_id, rows, columns, save}` | Không có `message`, `shape` lồng |
| `clear_history` | `session_id`* | `{success, session_id, revision_id, rows, columns}` | Khớp; xoá cả audit hiển thị |
| `export_history` | `session_id`*, `file_path`*, `format="json"` | `{success, session_id, file_path, format}` | Khớp |

## 9. Tổng hợp

- **Khớp hoàn toàn:** `health_check`, `get_session_info`, `close_session`, `filter_rows`, `change_column_type`, `fill_missing_values`, `remove_duplicates`, `update_column`, toàn bộ analytics/validation (7 + 3), `clear_history`, `export_history`.
- **Khác biệt hình dạng output (không mất chức năng):** các mutation trả `MutationResult` chung thay vì khoá riêng của Python (`sort_data`, `select_columns`, `rename_columns`, `add_column`, `remove_columns`, `group_by_aggregate`, `undo`, `redo`, `restore_to_operation`).
- **Khác biệt tham số:** `export_csv.file_path` bắt buộc; `configure_auto_save` không có `format`/`encoding`.
- **Thiếu trường thông tin:** `load_*` không trả `dtypes`/`memory_usage_mb`; `get_auto_save_status` không có `last_save`/`save_count`; `trigger_manual_save` không có `save_count`/`timestamp`.
- **Thêm so với Python:** `audit` trong `get_history`, `revision_id`/`save` trên mutation, `max_sessions` trong `get_server_info`, 5 tool inspection.

Các mục trên là khác biệt có chủ đích, ghi kèm hướng migrate ở [matrix §11](compatibility-matrix.md#11-khác-biệt-có-chủ-đích-cần-ghi-trong-hướng-dẫn-migrate).
