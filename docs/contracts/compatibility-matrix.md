# Compatibility matrix — 39 tools, resources, prompts

Trạng thái: bản nháp contract, dựa trên source commit `14cac519e00998ba5d8ec316539f32571355fc51`.  
Tham chiếu: [Kiểm kê source](source-inventory.md) · [Known bugs](known-bugs.md) · [Behavior contract](behavior-contract.md) · [Plan](../csv-rust-migration-plan.md).

## 1. Quy ước

- **Input**: tham số MCP client thấy, kèm mặc định. Tham số chỉ có trong implementation nhưng không expose qua MCP được ghi riêng.
- **Output**: khoá JSON thực tế trả về.
- **Session**: tác động lên `session.df` / `session.metadata` / `session.file_path`.
- **History**: tác động lên `HistoryManager` hiện tại. `entry` = tạo một `OperationHistory`, **luôn** `redo_stack.clear()` và có thể tạo snapshot khi `len(history) % 5 == 0`.
- **File**: tác động lên filesystem.
- **Class đích** (theo plan §3): `D` = mutation dữ liệu, tạo revision undo được, cắt nhánh redo, kích hoạt auto-save; `A` = audit chỉ đọc, không tạo revision, không cắt redo, không auto-save; `U` = điều khiển undo/redo; `F` = ghi/xoá file.

Hai envelope output đang tồn tại:

- `OperationResult` (pydantic): `success`, `message`, `session_id`, `rows_affected`, `columns_affected`, `data`, `error`, `warnings`. 16 tool dùng envelope này.
- Dict thường: 23 tool còn lại, mỗi tool tự đặt khoá.

## 2. Nhóm info (2 tool)

| Tool | Input (mặc định) | Output | Session | History | File | Class đích |
| --- | --- | --- | --- | --- | --- | --- |
| `health_check` | — | `{success, status, version, active_sessions, max_sessions, session_ttl_minutes}` hoặc `{success:false, status:"error", error}` | đọc `sessions` (gồm cả session hết TTL) | none | none | A |
| `get_server_info` | — | `{name, version, description, capabilities, supported_formats, max_file_size_mb, session_timeout_minutes}` | none | none | none | A |

`max_file_size_mb` và `session_timeout_minutes` chỉ **báo cáo** từ env, không thực thi giới hạn.

## 3. Nhóm io (7 tool)

| Tool | Input (mặc định) | Output | Session | History | File | Class đích |
| --- | --- | --- | --- | --- | --- | --- |
| `load_csv` | `file_path`*, `encoding="utf-8"`, `delimiter=","`, `session_id=None` | OperationResult; `data={shape, dtypes, memory_usage_mb, preview}` (preview = **toàn bộ** dòng) | thay `df`, `original_df`, `file_path`; `auto_save_manager.original_file_path` | `entry` LOAD (snapshot index 0) | đọc file; validate extension `[.csv,.tsv,.txt,.dat]`, chặn `..`/`~`, tối đa 1 GB | D |
| `load_csv_from_url` | `url`*, `encoding="utf-8"`, `delimiter=","`, `session_id=None` | OperationResult; `data={shape, source_url, preview}` (5 dòng) | như `load_csv`, `file_path=url` | `entry` LOAD | tải URL trực tiếp bằng pandas, không giới hạn bytes/timeout | D |
| `load_csv_from_content` | `content`*, `delimiter=","`, `session_id=None`, `has_header=True` | OperationResult; `data={shape, preview}` (5 dòng) | như `load_csv`, `file_path=None` | `entry` LOAD | none | D |
| `export_csv` | `session_id`*, `file_path=None`, `format="csv"`, `encoding="utf-8"`, `index=False` | OperationResult; `data={file_path, format, rows_exported, file_size_bytes}` | none | `entry` EXPORT | ghi file trực tiếp (không atomic); tự sinh path trong tempdir nếu thiếu; **không** tạo thư mục cha | F |
| `get_session_info` | `session_id`* | OperationResult; `data=SessionInfo` | none | none | none | A |
| `list_sessions` | — | `{success, message, sessions:[SessionInfo]}` | none | none | none | A |
| `close_session` | `session_id`* | OperationResult | xoá session; `clear()` đặt `df=None` | **xoá toàn bộ history + snapshot files** | xoá file history/snapshot | F |

`load_csv` implementation nhận thêm `header`, `na_values`, `parse_dates` nhưng **không expose qua MCP**.

`format` nhận: `csv`, `tsv`, `json`, `excel`, `parquet`, `html`, `markdown`. `excel` dùng openpyxl, `parquet` dùng pyarrow.

Rust Excel export tạo một sheet `Sheet1` với header ở dòng đầu. Null và NaN/Infinity thành ô rỗng; boolean, số nguyên/float cơ bản và số nguyên 64-bit trong miền chính xác 53-bit ghi theo kiểu cell tương ứng. Số nguyên 64-bit vượt miền chính xác ghi dạng text để tránh mất chữ số; datetime, decimal, binary và kiểu lồng nhau được xuất thành text. Excel chỉ nhận UTF-8, tối đa 1.048.576 dòng (bao gồm header) và 16.384 cột.

Khi export trùng đường dẫn file nguồn của session, chỉ `csv` được phép với nguồn `.csv`, hoặc `tsv` với nguồn `.tsv`. Format khác bị từ chối trước khi ghi; export khác định dạng cần đường dẫn riêng.

## 4. Nhóm transform (10 tool)

| Tool | Input (mặc định) | Output | Session | History | File | Class đích |
| --- | --- | --- | --- | --- | --- | --- |
| `filter_rows` | `session_id`*, `conditions`*, `mode="and"` | `{success, rows_before, rows_after, rows_filtered}` | thay `df`, `reset_index(drop=True)` | `entry` FILTER | none | D |
| `sort_data` | `session_id`*, `columns`* (str hoặc `{column, ascending}`) | `{success, sorted_by, ascending}` | thay `df`, `reset_index(drop=True)`; null xếp cuối | `entry` SORT | none | D |
| `select_columns` | `session_id`*, `columns`* | `{success, selected_columns, columns_removed}` | thay `df` (copy) | `entry` SELECT | none | D |
| `rename_columns` | `session_id`*, `mapping`* | `{success, renamed, columns}` | thay `df` | `entry` RENAME | none | D |
| `add_column` | `session_id`*, `name`*, `value=None`, `formula=None` | `{success, column_added, columns}` | thêm cột; `formula` chạy `df.eval` | `entry` ADD_COLUMN | none | D |
| `remove_columns` | `session_id`*, `columns`* | `{success, removed_columns, remaining_columns}` | thay `df` | `entry` REMOVE_COLUMN | none | D |
| `change_column_type` | `session_id`*, `column`*, `dtype`*, `errors="coerce"` | `{success, column, original_type, new_type, null_count_before, null_count_after, conversion_errors}` | thay cột | `entry` CHANGE_TYPE | none | D |
| `fill_missing_values` | `session_id`*, `strategy="drop"`, `value=None`, `columns=None` | `{success, strategy, rows_before, rows_after, null_counts_before, null_counts_after}` | thay `df`/cột; `drop` **không** reset index | `entry` FILL_MISSING | none | D |
| `remove_duplicates` | `session_id`*, `subset=None`, `keep="first"` | `{success, rows_before, rows_after, duplicates_removed, subset, keep}` | thay `df`, `reset_index(drop=True)` | `entry` REMOVE_DUPLICATES | none | D |
| `update_column` | `session_id`*, `column`*, `operation`*, `value=None`, `pattern=None`, `replacement=None` | `{success, column, operation, original_sample, updated_sample, rows_updated}` | thay cột | `entry` UPDATE_COLUMN | none | D |

`dtype` nhận: `int`, `float`, `str`, `bool`, `datetime`, `category`.
`errors` nhận `coerce`, `raise`, `ignore`; `coerce` dùng non-strict numeric cast và biến token sai/tràn miền thành null. `conversion_errors` là số giá trị non-null bị chuyển thành null, không tính null đã có trước. `raise` giữ lỗi trước khi commit revision. `ignore` thử cast strict; nếu có giá trị không chuyển được thì giữ nguyên toàn bộ cột và dtype ban đầu, theo semantics `astype(errors="ignore")` của pandas.
`strategy` nhận: `drop`, `fill`, `forward`, `backward`, `mean`, `median`, `mode`.
`operation` nhận: `replace`, `extract`, `split`, `strip`, `upper`, `lower`, `fill`.
`keep` nhận: `first`, `last`, `none` (ánh xạ `False`).

## 5. Nhóm analytics (7 tool)

| Tool | Input (mặc định) | Output | Session | History | File | Class đích |
| --- | --- | --- | --- | --- | --- | --- |
| `get_statistics` | `session_id`*, `columns=None`, `include_percentiles=True` | `{success, statistics, columns_analyzed, total_rows}` | none | `entry` ANALYZE | none | A |
| `get_column_statistics` | `session_id`*, `column`* | `{success, statistics}` | none | `entry` ANALYZE | none | A |
| `get_correlation_matrix` | `session_id`*, `method="pearson"`, `columns=None`, `min_correlation=None` | `{success, method, correlation_matrix, high_correlations, columns_analyzed}` | none | `entry` ANALYZE | none | A |
| `group_by_aggregate` | `session_id`*, `group_by`*, `aggregations`* | `{success, grouped_data:{data,shape,columns}, group_by, aggregations}` | **thay `df`** bằng bảng group; cột dạng `col_func` | `entry` GROUP_BY | none | D |
| `get_value_counts` | `session_id`*, `column`*, `normalize=False`, `sort=True`, `ascending=False`, `top_n=None` | `{success, column, value_counts, unique_values, null_count, total_count, normalized}` | none | `entry` ANALYZE | none | A |
| `detect_outliers` | `session_id`*, `columns=None`, `method="iqr"`, `threshold=1.5` | `{success, method, threshold, outliers, total_outliers, columns_analyzed}` | none | `entry` ANALYZE | none | A |
| `profile_data` | `session_id`*, `include_correlations=True`, `include_outliers=True`, `max_rows=100000` | `{success, profile:{overview, columns, correlations?, outliers?, data_quality_score}}` | none | `entry` PROFILE (audit, không revision) | none | A |

`method` correlation: `pearson`, `spearman`, `kendall`. `method` outlier: `iqr`, `zscore`.

`group_by_aggregate` là mutation theo plan §3: tạo revision undo được và theo auto-save.

**Audit entry (Rust):** mỗi lời gọi cấp cao tới `get_statistics`, `get_column_statistics`, `get_correlation_matrix`, `get_value_counts`, `detect_outliers`, `profile_data`, `validate_schema`, `check_data_quality`, `find_anomalies` và `export_csv` ghi **đúng một** entry vào audit ring-buffer của session (`ANALYZE`, `PROFILE`, `VALIDATE`, `QUALITY_CHECK`, `ANOMALY_DETECTION`, `EXPORT`). Audit không tạo revision, không cắt nhánh redo, không kích hoạt auto-save và không ghi file. Helper nội bộ (`profile_data` gọi correlation/outlier/quality) không ghi entry lồng nhau. Entry đọc qua `get_history.audit`, giữ tối đa 100 entry gần nhất, không persist qua restart và bị `clear_history` xoá cùng undo/redo hiển thị.

`profile_data` (Rust) trả `profile.overview` (`rows`, `columns`, `rows_profiled`, `sampled`, `null_cells`, `null_cell_percent`, `rows_with_nulls`, `duplicate_rows`, `duplicate_row_percent`), `profile.columns` (mỗi cột: `name`, `dtype`, `count`, `null_count`, `unique_count_lower_bound`, `unique_truncated`, `min`, `max`, `mean`, `median`, `std_dev`, `top_values`), `profile.correlations` (ma trận Pearson, chỉ khi `include_correlations`), `profile.outliers` (kết quả `detect_outliers` IQR threshold 1.5, chỉ khi `include_outliers`) và `profile.data_quality_score` (điểm `check_data_quality` mặc định).

## 6. Nhóm validation (3 tool)

| Tool | Input (mặc định) | Output | Session | History | File | Class đích |
| --- | --- | --- | --- | --- | --- | --- |
| `validate_schema` | `session_id`*, `schema`* | `{success, is_valid, summary, validation_errors}` | none | `entry` VALIDATE | none | A |
| `check_data_quality` | `session_id`*, `rules=None` | `{success, quality_results:{overall_score, checks, issues, recommendations, quality_level}}` | none | `entry` QUALITY_CHECK | none | A |
| `find_anomalies` | `session_id`*, `columns=None`, `sensitivity=0.95`, `methods=None` | `{success, anomalies:{summary, by_column, by_method}, columns_analyzed, methods_used, sensitivity}` | none | `entry` ANOMALY_DETECTION | none | A |

`schema` mỗi cột nhận: `type`, `nullable`, `min`, `max`, `pattern`, `values`, `unique`, `min_length`, `max_length`.
`rules` mặc định khi `None`: `completeness`, `duplicates`, `data_types`, `outliers`, `consistency`.
`methods` mặc định khi `None`: `statistical`, `pattern`, `missing`.

Rust validation hiện trả lỗi có `code` cho rule không hỗ trợ, cột thiếu, schema/rule sai kiểu, regex không hợp lệ và sensitivity/method không hợp lệ. `pattern`, `min_length` và `max_length` chỉ áp dụng cho cột string; `min`/`max` chỉ áp dụng cho cột số. `find_anomalies` trả vị trí dòng 0-based theo bảng hiện tại, đếm đầy đủ trước khi cắt danh sách mẫu tối đa 1000 dòng; với `statistical`, ngưỡng z-score là `5 - 3 × sensitivity`. Bảng không có ô trả quality score hữu hạn 0 và `quality_level="No data"`.

**Parity status:** Rust `get_server_info.capabilities` là danh sách tên tool callable lấy từ tool router và được test khớp `tools/list`. Resource/prompt placeholders được loại khỏi public contract theo source inventory. Bảy analytics tools và ba validation tools trong matrix đã được port, gồm `profile_data` với `include_correlations`/`include_outliers` và audit entry riêng. Đối chiếu schema/output cho toàn bộ 39 tool CSV nằm trong [báo cáo parity](rust-parity.md).

## 7. Nhóm autosave (4 tool)

| Tool | Input (mặc định) | Output | Session | History | File | Class đích |
| --- | --- | --- | --- | --- | --- | --- |
| `configure_auto_save` | `session_id`*, `enabled=True`, `mode="after_operation"`, `strategy="backup"`, `interval_seconds=None`, `max_backups=None`, `backup_dir=None`, `custom_path=None`, `format="csv"`, `encoding="utf-8"` | OperationResult; `data=config` | thay `auto_save_config`, tạo `AutoSaveManager` mới; khởi động periodic task nếu mode periodic/hybrid | none | tạo `backup_dir` nếu strategy backup/versioned | F |
| `disable_auto_save` | `session_id`* | OperationResult | `auto_save_config.enabled=False`, dừng periodic task | none | none | F |
| `get_auto_save_status` | `session_id`* | OperationResult; `data={enabled, mode, strategy, last_save, save_count, periodic_active, config}` | none | none | none | A |
| `trigger_manual_save` | `session_id`* | OperationResult; `data={success, save_path, trigger, save_count, timestamp}` | cập nhật `last_save`, `save_count` | none | ghi file theo strategy | F |

`mode`: `disabled`, `after_operation`, `periodic`, `hybrid`.
`strategy`: `overwrite`, `backup`, `versioned`, `custom`.

## 8. Nhóm history (6 tool)

| Tool | Input (mặc định) | Output | Session | History | File | Class đích |
| --- | --- | --- | --- | --- | --- | --- |
| `undo` | `session_id`* | OperationResult; `data={message, operation, can_undo, can_redo}` | thay `df` bằng snapshot tìm được | `current_index -= 1`, đẩy op vào `redo_stack` | auto-save nếu `should_save_after_operation()` | U |
| `redo` | `session_id`* | OperationResult; `data` như undo | thay `df` nếu có snapshot | pop `redo_stack`, `current_index += 1` | auto-save nếu bật | U |
| `get_history` | `session_id`*, `limit=None` | OperationResult; `data={history, statistics}` | none | none | none | A |
| `restore_to_operation` | `session_id`*, `operation_id`* | OperationResult; `data={message, shape}` | thay `df` bằng snapshot gần nhất ≤ target | đặt `current_index=target`, **xoá `redo_stack`** | auto-save nếu bật | U |
| `clear_history` | `session_id`* | OperationResult | none | xoá toàn bộ history + redo | xoá file history/snapshot | F |
| `export_history` | `session_id`*, `file_path`*, `format="json"` | OperationResult; `data={file_path, format}` | none | none | ghi file JSON hoặc CSV | F |

## 9. Resources và prompts trong source Python (không thuộc public contract)

Source inventory xác nhận các resource/prompt implementation trong Python chỉ là placeholder, không được dùng hoặc đăng ký. Vì vậy Rust không công bố chúng; bảng dưới đây chỉ giữ dấu vết inventory, không phải API phải port.

| Loại | Định danh | Input | Output | Class đích |
| --- | --- | --- | --- | --- |
| Inventory candidate | `sessions://active` | — | `list[SessionInfo]` | Không đăng ký |
| Inventory candidate | `csv://{session_id}/data` | `session_id` | `{session_id, data, shape}`; `data = df.to_dict("records")` | Không đăng ký |
| Inventory candidate | `csv://{session_id}/schema` | `session_id` | `{session_id, columns, dtypes, shape}` | Không đăng ký |
| Inventory candidate | `analyze_csv_prompt` | `session_id`*, `analysis_type="summary"` | chuỗi văn bản | Không đăng ký |
| Inventory candidate | `data_cleaning_prompt` | `session_id`* | chuỗi văn bản | Không đăng ký |

Không port các placeholder này. MCP capabilities của Rust chỉ bật tools; integration test xác nhận server không quảng bá resources/prompts.

## 10. Bảng phân loại đích

| Class | Tool |
| --- | --- |
| **D** — mutation, revision undo được, cắt redo, auto-save | `load_csv`, `load_csv_from_url`, `load_csv_from_content`, `load_data_file`, `join_sessions`, `pivot_table`, `filter_rows`, `sort_data`, `select_columns`, `rename_columns`, `add_column`, `remove_columns`, `change_column_type`, `fill_missing_values`, `remove_duplicates`, `update_column`, `group_by_aggregate` |
| **A** — audit chỉ đọc, không revision, không cắt redo, không auto-save | `health_check`, `get_server_info`, `get_session_info`, `list_sessions`, `compare_csv_sessions`, `get_statistics`, `get_column_statistics`, `get_correlation_matrix`, `get_value_counts`, `detect_outliers`, `profile_data`, `validate_schema`, `check_data_quality`, `find_anomalies`, `get_history`, `get_auto_save_status`, `sessions://active`, `csv://{session_id}/data`, `csv://{session_id}/schema`, `analyze_csv_prompt`, `data_cleaning_prompt` |
| **U** — điều khiển undo/redo | `undo`, `redo`, `restore_to_operation` |
| **F** — ghi/xoá file | `export_csv`, `export_history`, `trigger_manual_save`, `configure_auto_save`, `disable_auto_save`, `close_session`, `clear_history` |

Khác biệt lớn nhất so với hiện tại: 9 tool analytics/validation và `export_csv` đang tạo `entry` (cắt redo, dịch vị trí snapshot) nhưng đích là **A/F**, không tạo revision. Rust ghi các lời gọi này vào kênh audit riêng của session (đọc qua `get_history.audit`), không tạo revision và không cắt redo.

## 11. Khác biệt có chủ đích cần ghi trong hướng dẫn migrate

1. **Auto-save mặc định tắt.** Hiện tại `AutoSaveConfig()` mặc định `enabled=True`, `mode=after_operation`, `strategy=overwrite`.
2. **Audit tách khỏi revision.** Analytics/validation/export không còn tạo revision, không cắt redo, không auto-save. Rust ghi audit vào kênh riêng trong session, đọc qua `get_history.audit` (tối đa 100 entry, không persist, `clear_history` xoá).
3. **HTTP chỉ loopback.** Hiện tại CLI mặc định `--host 0.0.0.0`; đích là chỉ bind loopback, kiểm tra `Origin`, từ chối bind ngoài loopback.
4. **Envelope output thống nhất.** Đích: một envelope chung cho mọi tool, giữ khoá cũ trong `data` khi cần tương thích.
5. **`load_csv` expose đủ tham số** `header`, `na_values`, `parse_dates` hoặc ghi rõ là bỏ khỏi contract.
6. **`filter_rows` operator** dùng một bộ tên duy nhất, thống nhất với enum.
7. **`close_session` không xoá history bền vững** nếu chính sách recovery cần; hoặc ghi rõ là xoá.
8. **`preview` tối đa 5 dòng** cho cả ba tool load. Hiện tại `load_csv` trả **toàn bộ** bảng trong `preview` (BUG-47); `load_csv_from_url` và `load_csv_from_content` đã trả 5 dòng. Metadata (shape, số dòng) vẫn mô tả toàn bảng.
9. **Tên cột phải duy nhất.** Rename/select tạo tên trùng phải báo lỗi trước khi đổi bảng hoặc revision. Cho phép rename hoán đổi nếu kết quả cuối vẫn duy nhất. Hiện tại `rename_columns` cho phép trùng (BUG-68).
10. **JSON nghiêm ngặt, thống nhất tool và resource.** NaN và ±Infinity chuẩn hoá thành `null` tại biên API, giữ nguyên trong engine. Hiện tại resource phát `Infinity` (BUG-76).
11. **Resource data có trần dòng/byte.** Vượt trần trả lỗi kèm hướng dẫn dùng export, giữ nguyên session. Hiện tại trả toàn bộ (BUG-75).
12. **Load với session ID không tồn tại trả lỗi.** Không tự tạo session mới. Hiện tại tự tạo (BUG-62).
13. **Load lỗi parse không chiếm quota.** Hiện tại vẫn để lại session (BUG-63).
14. **Cấu hình runtime thực thi thật.** `CSV_MAX_FILE_SIZE`, `CSV_SESSION_TIMEOUT`, `CSV_MAX_SESSIONS` đọc một lần khi khởi động, validate, áp dụng cho loader/session manager/info/health. Hiện tại chỉ báo cáo (BUG-64, BUG-65).
15. **Capabilities khớp registry.** Tên công bố phải là tên tool gọi được. Hiện tại lệch (BUG-66).
16. **Value counts tách bucket null.** Hiện tại gộp null với chuỗi `"NaN"` (BUG-35).
17. **Ép bool theo bảng token chốt.** Hiện tại `astype(bool)` theo truthiness (BUG-29).
18. **Quality trên bảng 0 dòng có kết quả hữu hạn hoặc lỗi có mã.** Hiện tại trả NaN (BUG-69).
19. **Rule quality lạ trả lỗi.** Hiện tại bỏ qua, trả 100/Excellent (BUG-70).
20. **Export tự đặt tên và backup/versioned tạo đích riêng.** Hiện tại trùng trong cùng giây (BUG-71).
21. **Overwrite giữ định dạng nguồn.** Format không phù hợp trả lỗi trước khi ghi. Hiện tại ghi JSON vào `.csv` (BUG-72).
22. **Retention chỉ xoá artifact thuộc session.** Hiện tại glob xoá file ngoài danh sách (BUG-73).
23. **`export_history` format lạ trả lỗi.** Hiện tại trả success (BUG-74).
24. **`clear_history` giữ bảng làm mốc undo kế tiếp.** Hiện tại undo sau clear báo lỗi (BUG-61).
25. **Redo sống sót qua restart.** Hiện tại mất (BUG-59).
26. **Một timer auto-save mỗi session.** Hiện tại bật hai lần để lại timer cũ (BUG-58).
27. **Nạp từ content/URL bỏ liên kết đích cũ.** Hiện tại giữ đích overwrite cũ (BUG-57).
28. **Retention không chụp snapshot mỗi thao tác sau ngưỡng.** Hiện tại chụp (BUG-56).

## 12. Contract cấu hình runtime

Theo [plan §5](../csv-rust-migration-plan.md#contract-cấu-hình-runtime):

| Biến | Mặc định | Phạm vi |
| --- | --- | --- |
| `CSV_MAX_FILE_SIZE` | 1024 MiB | Trần byte CSV đi vào parser qua file, URL, content. Chặn trước khi cập nhật session. URL đếm byte nhận được kể cả khi không có Content-Length |
| `CSV_SESSION_TIMEOUT` | 60 phút | TTL không hoạt động, tính theo đồng hồ monotonic, áp dụng luồng đóng session |
| `CSV_MAX_SESSIONS` | 100 | Số session đồng thời. Giá trị 10 trong tài liệu Python chỉ áp dụng khi đặt tường minh |

Nhận số nguyên dương. Chỉ dùng mặc định khi biến vắng mặt. Chuỗi rỗng, 0, số âm, số thập phân, giá trị tràn → process thoát khác 0 trước khi mở transport, báo tên biến và định dạng kỳ vọng trên stderr. Đọc một lần khi khởi động. `max_file_size_mb` là tên trường tương thích, tài liệu hoá theo MiB.

## 13. Điều hướng

[Mục lục](../README.md) · [Kiểm kê source](source-inventory.md) · [Known bugs](known-bugs.md) · [Behavior contract](behavior-contract.md)
