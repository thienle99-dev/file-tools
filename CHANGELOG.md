# Changelog

Ghi lại thay đổi đã thực hiện trong project. Các công việc dự kiến nằm trong [plan](docs/csv-rust-migration-plan.md) và checklist phase. Project hiện chưa có bản Rust phát hành.

## Unreleased

### 2026-12-25 — Phase 6 (giai đoạn 4): biến đổi bảng và row CRUD

#### Added

- `concat_sessions`, `unpivot_table`, `transpose_data`, `split_session`: tạo session dẫn xuất mới; `split_session` có trần 50 nhóm và đóng session đã tạo nếu lỗi giữa chừng.
- `insert_rows`, `update_rows`, `delete_rows`, `upsert_rows`: sửa session qua `commit_with_log` (một revision mỗi lần, undo được). Upsert từ chối khóa null hoặc trùng ở phía đầu vào.
- Engine: `unpivot_frame`, `transpose_frame`, `align_rows`, `insert_rows`, `delete_rows`, `update_rows`, `upsert_rows` trong `transformations.rs` với 10 unit test.

### 2026-12-25 — Phase 6 (giai đoạn 3): SQL chỉ đọc trên session

#### Added

- `query_sql`: chạy một SELECT chỉ đọc trên các session đăng ký làm bảng; hỗ trợ WHERE, JOIN, GROUP BY, ORDER BY, LIMIT; trả preview có `truncated` hoặc tạo session mới khi `create_session=true`.
- `src/features/csv/engine/sql.rs`: `validate_query` soi AST bằng `sqlparser` (một statement, chỉ SELECT, chặn `SELECT ... INTO`, mọi bảng phải là alias đã đăng ký, allowlist hàm) và `run_query` chạy qua `polars-sql`.
- Mã lỗi mới: `invalid_sql`, `unknown_table`, `forbidden_sql`.
- Cargo: bật feature `sql` của polars, thêm `sqlparser = "=0.62.0"` (cùng version `polars-sql` dùng).

### 2026-12-25 — Phase 6 (giai đoạn 2): gộp và tách Excel

#### Added

- `combine_excel_sheets`, `combine_excel_files`: nối nhiều sheet/file thành một session CSV theo tên cột; cột thiếu → null kèm cảnh báo, kiểu khác → cảnh báo hoặc lỗi khi `strict_types=true`.
- `split_excel_by_column`: tách session thành một XLSX mỗi giá trị phân biệt của một cột; `dry_run` mặc định true, phát hiện tên đích trùng trước khi ghi.
- `tf::concat_frames` trong `src/features/csv/engine/transformations.rs` với 6 unit test; `CsvService::export_frame_to_excel` để ghi frame dẫn xuất qua `WriteCoordinator`.

### 2026-12-25 — Phase 6 (giai đoạn 1): cầu nối Excel ↔ CSV session

#### Added

- `excel_range_to_session`: đọc vùng A1 của worksheet thành session CSV, `header` mặc định true, cảnh báo `formula_without_value` khi công thức thiếu giá trị cache.
- `session_to_excel_range`: ghi session vào worksheet từ ô bắt đầu, `include_header` mặc định true (yêu cầu ô ở dòng 1), chọn cột qua `columns`, kiểm tra biên Excel và chồng merged range trước khi ghi; không tự lưu file.
- `src/features/excel/bridge.rs`: `range_to_dataframe`, `write_frame_to_sheet` với 8 unit test.

### 2026-12-25 — Phase 5 hoàn tất: Excel giữ định dạng (OOXML), tài nguyên, dự báo, đo lường, discovery, encoding

#### Added

- 4 tool Excel giữ định dạng: `inspect_workbook_features` (liệt kê part OOXML: chart, ảnh, pivot, table, VBA, comment), `preview_excel_changes` (ô sẽ đổi + thay đổi không hỗ trợ), `check_excel_fidelity` (part nào được giữ), `save_excel_preserving_format` (chỉ sửa `<c>` của ô đã đổi, chép nguyên mọi phần khác).
- `src/features/excel/ooxml.rs`: đọc/ghi zip part, ánh xạ sheet → worksheet part, patch `<c>` theo byte offset (`quick-xml`), fingerprint BLAKE3 để phát hiện nguồn bị sửa ngoài.
- Mã lỗi mới: `not_preservable`, `unsupported_change`, `source_conflict`, `invalid_reference`.
- Cấu hình tài nguyên: `FILE_MAX_MEMORY_MB`, `CSV_MAX_SESSION_MEMORY_MB`, `FILE_MAX_CONCURRENT_OPERATIONS`. Chỉ nhận số nguyên dương; bỏ trống giữ hành vi cũ.
- Semaphore chung cho tác vụ nặng (load, save, export, join, pivot) qua `FileToolsServer::heavy_permit`; permit trả khi lỗi hoặc hủy.
- Ngân sách bộ nhớ session: load vượt `CSV_MAX_SESSION_MEMORY_MB` trả `memory_budget_exceeded` sau parse, trước commit, không để lại session.
- Dự báo kích thước trước khi chạy: `estimate_join_rows` (đếm khóa theo loại join, khóa null là không khớp), `estimate_pivot_shape` (chặn số cột trước pivot), `estimate_concat_rows`. Vượt trần trả `result_too_large` trước khi collect; tràn `u64` cũng bị chặn.
- 3 tool đo lường: `get_memory_usage` (RSS đo thật + ước lượng DataFrame), `get_session_resources` (dữ liệu, history, checkpoint trên đĩa), `get_server_metrics` (số lần gọi, lỗi, latency mỗi tool).
- Discovery: phân loại `read`/`mutation`/`write`/`destructive` cho mọi tool; alias Việt/Anh (`bảng tính`, `dữ liệu`, `tệp`, `thư mục`, `báo cáo`, `biểu đồ`, `văn bản`, `nén`); `search_tools` thêm `offset`, `total_matches`, `has_more`; thêm meta-tool `list_tool_groups` và `get_tool_examples`.
- Import encoding cho CSV/TSV: `utf-8`, `utf-8-sig`, `utf-16`, `utf-16-le`, `utf-16-be` cho `load_data_file` và `load_csv_from_url`. Decode strict trước khi parse; `utf-16` thiếu BOM → `encoding_bom_required`; byte hỏng → `invalid_encoding`/`decode_error`; JSONL/Parquet từ chối tham số encoding.

#### Changed

- `src/config.rs`, `src/server.rs`: `Config`/`ServerInfo` mang 3 ngân sách mới; `get_server_info`/`health_check` báo đúng giá trị hiệu lực.
- `src/shared/sys.rs`: tách đo RSS dùng chung giữa bench và `get_memory_usage`.
- `docs/tool-catalog.md` (266 tool), `README.md`, `docs/contracts/behavior-contract.md` (mã lỗi mới), `docs/phases/phase-5-core-improvements.md`, `docs/roadmap.md`.

#### Notes

- Excel giữ định dạng bản đầu chỉ thay giá trị ô có sẵn; thêm/xoá dòng-cột, sheet mới, đổi định dạng hay công thức vẫn dùng `save_excel` (ghi lại toàn bộ).
- Baseline để phát hiện thay đổi là bản chụp `Vec<WorkbookSheet>` lúc load, tốn thêm bộ nhớ xấp xỉ một bản dữ liệu.
- `concat_sessions` chưa có tool nên chỉ có hàm ước lượng.

### 2026-12-22 — Thêm tool YAML/TOML vào nhóm `structured`

#### Added

- Nhóm discovery mới `yaml_toml` với 4 tool: `read_yaml`, `patch_yaml`, `read_toml`, `patch_toml`.
- `read_yaml`/`read_toml` đọc cả file hoặc một nhánh theo cú pháp path chung dot + index (`server.ports[0].name`, `items.0`, escape `a\.b` cho key có dấu chấm). Trả `{success, file_path, path, type, value, size_bytes, had_bom}`; `type` là `mapping`/`sequence`/`scalar` (YAML thêm `alias`/`tagged`); `value` là JSON.
- `patch_yaml`/`patch_toml` áp các thao tác `set`/`remove`/`insert` theo thứ tự; `dry_run` mặc định `true` nên chỉ preview, ghi khi `dry_run: false`. Trả `{success, applied, changed, operations, before_bytes, after_bytes, content, truncated}` với `content` cắt ở 64 KiB.
- `src/features/structured/path.rs`: parser path dùng chung, cùng luật với `yaml_edit::path::try_parse_path`.
- `src/features/structured/yaml.rs` (dùng `yaml-edit` 0.3) và `src/features/structured/toml.rs` (dùng `toml_edit` 0.25): giữ comment, thứ tự key, whitespace và line ending ngoài vùng sửa; đọc và patch toàn bộ tài liệu trong bộ nhớ trước khi ghi, ghi qua `WriteCoordinator` + atomic write.
- Test: 32 unit test cho `path`/`yaml`/`toml` (đọc cả file và nhánh, `set`/`remove`/`insert` preview và apply, round-trip comment/thứ tự key, cú pháp lỗi, path sai, `value: null` cho TOML, file vượt giới hạn) và integration `structured_yaml_and_toml_tools_work_over_mcp` trong `tests/csv_flow.rs`.

#### Changed

- `src/features/structured/mod.rs`: thêm module `path`/`yaml`/`toml`; `deserialize_present_value` chuyển từ `json.rs` ra dùng chung để phân biệt "không có value" với `value: null`.
- `src/features/discovery.rs`: `tool_group()` trả `yaml_toml` cho tool có `yaml`/`toml` trong tên; thêm `yaml_toml` vào danh sách group của `search_tools`.
- `README.md`, `docs/tool-catalog.md` (regenerate, 263 tool / 13 nhóm), `docs/README.md`, `docs/yaml-toml-tools-plan.md` (đề xuất → đã triển khai).

### 2026-12-22 — Benchmark lại trên binary đủ tính năng và sửa harness

#### Fixed

- Harness benchmark không thấy tool CSV: server mặc định `--tool-mode discovery` (chỉ meta-tool), nên `tools/list` không có `load_csv`/`filter_rows`/… và preflight báo thiếu tool. `run.py`, `flow.py`, `multi_session.py`, `startup.py` giờ truyền `--tool-mode full`; `startup.py` đo cả hai chế độ catalog.
- Harness ghi rác vào repo: server ghi và **phục hồi** `.csv_checkpoints/` theo thư mục làm việc, mà cả bốn script chạy với cwd = repo root. Mỗi lần đo đổ checkpoint vào repo (đã có lúc phình 94 GB) và lần đo sau còn phục hồi session cũ lúc khởi động, làm sai cả startup lẫn RSS. Cả bốn script giờ chạy server/engine trong thư mục tạm riêng và tự dọn.
- `bench_rust_engine` đổi cwd nhưng `--csv` vẫn là đường dẫn tương đối → `No such file or directory`. Fixture được resolve thành đường dẫn tuyệt đối trước khi đổi cwd.

#### Added

- `docs/benchmarks/phase-4-benchmark.md`: đo lại Rust engine và Rust MCP trên binary đủ tính năng (10/100/500 MB, auto-save tắt/bật, startup, luồng liên tục qua stdio, nhiều session), 0 invalid run trên 96 ca. Ghi rõ hai điểm mở: baseline pandas/Python + Polars không còn trong harness nên chưa đối chiếu lại được cổng quyết định, và peak RSS của `rust_engine` không tái lập giữa hai lần đo cùng binary (1.767 MB so với 5.472 MB ở 100 MB).

#### Changed

- `docs/README.md`: mô tả `visuals/performance-and-tools.html` là snapshot Phase 1 (artifact 2026-12-03, 182 tool lúc đó) thay vì ghi đè con số vào biểu đồ cũ; trỏ tới `docs/tool-catalog.md` cho catalog hiện hành (259 tool / 12 nhóm, đã xác minh khớp `--command catalog`); thêm link báo cáo benchmark Phase 4.
- `docs/phases/phase-4-release.md`: ghi tiến độ benchmark lại (Rust đã xong, đối chiếu baseline còn mở).

### 2026-12-17 — Phase 4: test bổ sung, CI và hướng dẫn phát hành

#### Added

- Test `redo_branch_is_cleared_by_new_mutation`: undo rồi mutation mới thì `redo` trả `no_operations_to_redo`.
- Test `concurrent_mutations_on_one_session_serialize`: hai mutation chạy song song trên cùng session được khóa tuần tự, cả hai vào history, undo hai bước về frame gốc.
- Test `stdout_carries_only_protocol_data_at_debug_log_level`: chạy server với `--log-level debug`, mọi dòng stdout vẫn là JSON-RPC.
- `.github/workflows/ci.yml`: format + clippy trên Ubuntu, test + release build + smoke test binary trên Ubuntu/macOS/Windows.
- `docs/guides/install-and-migration.md`: cài đặt, cấu hình client, runtime config, phạm vi HTTP loopback, chuyển từ Python `csv-editor` (auto-save mặc định tắt, audit tách revision, envelope, hủy yêu cầu) và rollback.

#### Changed

- `docs/phases/phase-4-release.md` và bảng trạng thái `docs/README.md`: ghi tiến độ và ngoại lệ (differential test Python/Rust, benchmark, chạy CI thật còn mở).

### 2026-12-17 — Chia `report/visuals.rs` và `report/references.rs` theo năng lực

#### Changed

- `src/features/report/visuals.rs` (1.136 dòng) tách thành `visuals.rs` (19 item: đọc/tạo/xoá/sao chép/đổi loại visual, fields, sort), `visual_position.rs` (13: vị trí, kích thước, visibility, z-order, grouping, locking) và `visual_format.rs` (12: đọc/ghi/reset/copy/batch format, title và properties).
- `src/features/report/references.rs` (970 dòng) tách thành `references.rs` (12: phân tích dependency/reference, duplicate, broken, orphan) và `reference_ops.rs` (14: thay thế field/measure reference, rename batch, batch operations cùng các struct args).
- `report/mod.rs` vẫn là facade, re-export mọi module nên caller không phải đổi đường dẫn import. Tập hàm và struct trùng khít bản gốc (44 hàm visuals, 22 hàm references, 4 struct), catalog tool không đổi.

### 2026-12-14 — Chia `csv_transform.rs` theo nhóm tool

#### Changed

- `src/features/csv/tools/csv_transform.rs` (607 dòng, 13 tool) tách thành thư mục `csv_transform/`: `csv_columns.rs` (6 tool: `select_columns`, `rename_columns`, `remove_columns`, `add_column`, `change_column_type`, `update_column`), `csv_rows.rs` (4: `filter_rows`, `sort_data`, `fill_missing_values`, `remove_duplicates`) và `csv_aggregate.rs` (3: `group_by_aggregate`, `join_sessions`, `pivot_table`).
- Mỗi nhóm có router riêng (`tool_router_csv_columns`/`_rows`/`_aggregate`); `csv_transform/mod.rs` gộp thành `router()` và `csv/tools/mod.rs` gọi `csv_transform::router()`. Tên tool, schema và catalog không đổi (catalog regenerate trùng khít, tập 13 tool trùng khít).

### 2026-12-14 — Insert/delete row/column cập nhật công thức

#### Fixed

- `insert_excel_rows`/`delete_excel_rows`/`insert_excel_columns`/`delete_excel_columns` giờ viết lại tham chiếu ô trong công thức đã lưu, thay vì chỉ dịch vị trí ô. Trước đây công thức giữ nguyên chuỗi nên sau `save_excel` Excel tính sai (ví dụ chèn dòng 1 làm `=A1+B1` vẫn trỏ `A1` dù dữ liệu đã dời xuống).
- `shift_formula_references` (`src/features/excel/formulas.rs`): tham chiếu tương đối trên trục bị dịch đi theo dữ liệu; tham chiếu tuyệt đối (`$A$1`, `$A1`, `A$1`) giữ phần được neo; tham chiếu tới ô bị xoá thành `#REF!`; trục còn lại không đổi. Áp dụng trong `remap_sheet_metadata` (`src/features/excel/cells.rs`); công thức không parse được thì giữ nguyên thay vì làm hỏng thao tác.
- Vùng tham chiếu (`A1:B2`) được xử lý như một đơn vị: co lại khi một đầu bị xoá (`A1:A5` xoá dòng 2-3 → `A1:A3`), thành `#REF!` khi nằm trọn trong vùng xoá, dịch nguyên khối khi chèn.
- Tham chiếu chéo sheet (`Sheet2!A1`, `'My Sheet'!A1`) chỉ dịch khi trỏ về chính sheet đang sửa; tham chiếu sang sheet khác giữ nguyên. So khớp tên không phân biệt hoa thường.
- Tham chiếu 3D (`Sheet1:Sheet3!A1`) giữ nguyên: phạm vi trải nhiều sheet nên không đoán thứ tự sheet để dịch. Tham chiếu spill (`A5#`) dịch theo ô neo của nó.
- Sửa nhận diện tham chiếu: tên hàm như `LOG10(` không còn bị coi là ô `LOG10` (thêm kiểm tra ký tự `(` sau tham chiếu, áp dụng cho cả `translate_formula` của `fill_formula`).
- Sửa `grid_frame` (`src/features/excel/cells.rs`): chèn cột làm hàng tiêu đề dịch theo, sinh tên cột trùng (`column_2` xuất hiện hai lần) và Polars từ chối DataFrame. Tên cột trùng giờ được thêm hậu tố `_2`, `_3`, … thay vì làm hỏng thao tác.
- Test: 8 unit test cho `shift_formula_references` (insert/delete × row/column, tuyệt đối, tên hàm, vùng tham chiếu, chéo sheet, 3D, spill) và integration `row_and_column_edits_shift_stored_formulas` trong `src/features/excel/tests.rs` (phủ insert/delete row, insert column và vùng `SUM(A1:A3)` qua manager).

### 2026-12-11 — Thêm tool `validate_excel`

#### Added

- `validate_excel` (nhóm `excel`): mở file XLSX/XLSM/XLS/ODS ở chế độ chỉ đọc, **không tạo session**, trả `{success, report:{openable, file_path, file_bytes, sheet_count, sheets:[{name, rows, columns, used_range, visibility, merged_ranges}]}}`. Dùng để kiểm tra file nghi hỏng trước khi `load_excel`.
- Mã lỗi giữ nguyên như `load_excel`: `io_error`, `not_a_file`, `file_too_large`, `excel_read_error`, `empty_workbook`, `too_many_sheets`. Panic của calamine trên XML hỏng được bắt và trả `excel_read_error: parser panicked on this file` thay vì làm sập server.
- `src/features/excel/validate.rs` (mới) với 2 unit test (báo cáo sheet/kích thước/merged range; từ chối file thiếu, thư mục, file rác, file quá lớn) và integration test `validate_excel_reports_openable_workbooks_and_rejects_broken_files` trong `tests/csv_flow.rs`.

### 2026-12-11 — Chia `csv_data.rs` theo nhóm tool

#### Changed

- `src/features/csv/tools/csv_data.rs` (702 dòng, 21 tool) tách thành thư mục `csv_data/` theo năng lực: `load.rs` (4 tool: `load_csv`, `load_csv_from_content`, `load_csv_from_url`, `load_data_file`), `session.rs` (3: `get_session_info`, `list_sessions`, `close_session`), `inspection.rs` (4: `preview_data`, `get_schema`, `describe_data`, `get_unique_values`), `analytics.rs` (6: `get_statistics`, `get_column_statistics`, `get_correlation_matrix`, `get_value_counts`, `detect_outliers`, `profile_data`), `validation.rs` (3: `validate_schema`, `check_data_quality`, `find_anomalies`) và `compare.rs` (1: `compare_csv_sessions`).
- Mỗi nhóm có router riêng (`tool_router_csv_load`/`_session`/`_inspection`/`_analytics`/`_validation`/`_compare`); `csv_data/mod.rs` gộp chúng thành `router()` và `csv/tools/mod.rs` gọi `csv_data::router()`. Tên tool, schema và catalog không đổi (catalog regenerate trùng khít).

### 2026-12-11 — Ghi nhận envelope thành công theo nhóm

#### Docs

- `docs/contracts/behavior-contract.md` §7: thay "đề xuất envelope chung" bằng envelope thực tế (JSON phẳng, lỗi có `code`), thêm §7.3 phân loại ba dạng thành công theo nhóm và quyết định: CSV phẳng là chủ ý tương thích API; các nhóm Rust-only giữ nguyên, chuẩn hoá (nếu muốn) làm đợt riêng vì là breaking change.

### 2026-12-10 — Tách server state trung lập khỏi feature CSV

#### Changed

- `CsvServer` đổi tên thành `FileToolsServer` (81 chỗ trong `src` và `tests`): state server trung lập, không còn mang tên CSV.
- `src/features/server_state.rs` (mới): `FileToolsServer`, `CsvState { service, sessions }`, `new`/`new_with_mode`, `tool_router()` gộp mọi router và `impl ServerHandler`.
- `src/features/discovery.rs` (chuyển từ `csv/tools/discovery.rs`): `ToolMode`, `ToolRegistry`, `tool_group`, meta-tools và dispatch discovery.
- `src/features/prelude.rs` (mới): prelude trung lập (MCP plumbing + adapter helper + `FileToolsServer`); 10 tool module chuyển từ `csv::tools::prelude` sang `features::prelude`.
- Tách state theo feature: `self.service`/`self.sessions` → `self.csv.service`/`self.csv.sessions`; `self.workbooks` → `self.excel`; `pbix` và `fs_guard` giữ nguyên.
- Bỏ re-export DTO chéo trong `csv/tools/dto/mod.rs` (excel/structured/text); mỗi feature tự `use dto::*` trong `tools/mod.rs`.
- Helper dùng chung chuyển ra khỏi CSV: `archive_result` → `adapter.rs`, `cell_tool_response` → `excel/tools/mod.rs`, `decode_hex` → `src/shared/hex.rs`, `any_to_json` → `src/shared/polars_json.rs` (Excel không còn import CSV engine).
- `main.rs` import `FileToolsServer`/`ToolMode` từ module trung lập. Kết quả: không còn import `features::csv` từ feature khác; lib 254/254, `csv_flow` 41/41, `mcp_transports` 9/9, `autosave_flow` 14/14; catalog tool không đổi.

### 2026-12-10 — Chuẩn hóa lỗi và response của adapter

#### Changed

- Thêm `src/features/adapter.rs`: tầng adapter dùng chung với `error_response(error, fallback)` (map `code: message` → `code`, giữ fallback riêng từng nhóm), `result_response(result, fallback)`, `ok_result(value)` và `coded_error(code, error)` cho lỗi có kiểu. Cấu trúc JSON public giữ nguyên `{"success", "error", "code"}`.
- Bỏ cách tự tách chuỗi tại dấu `:` ở từng nhóm: `text/tools/text_files.rs` (11 chỗ), `text/tools/file_ops.rs` (9), `excel/tools/workbook.rs` (16), `csv/tools/csv_data.rs` (4), `text/tools/archive_ops.rs` (1). Fallback mã lỗi từng chỗ (`io_error`, `excel_read_error`, `sheet_not_found`, `inspection_error`, …) được giữ nguyên.
- `csv/tools/mod.rs`: `archive_result`, `cell_tool_response`, `validation_error` thành wrapper mỏng trên `result_response`/`error_response`; prelude re-export helper dùng chung. `structured/tools/mod.rs`, `pdf/tools/pdf_ops.rs`, `filesystem/tools/file_ops.rs` dùng `error_response`/`coded_error`.
- Thêm 3 unit test cho adapter; lib 251/251, `csv_flow` 41/41, `mcp_transports` 9/9, `autosave_flow` 14/14.

### 2026-12-10 — Test mạng tự bỏ qua khi môi trường chặn bind loopback

#### Changed

- `tests/csv_flow.rs`: thêm helper `bind_loopback()` trả `None` khi `TcpListener::bind` bị `PermissionDenied` (sandbox hạn chế), để ba test `content_and_url_load_clear_previous_source_overwrite_target`, `load_csv_from_url_over_mcp` và `load_csv_from_chunked_url_enforces_actual_byte_limit_without_content_length` bỏ qua phần mạng thay vì fail vì giới hạn môi trường. Lỗi bind khác vẫn panic.
- `tests/mcp_transports.rs`: `HttpServer::start` trả `Option`, trả `None` khi bind bị chặn, nên test `streamable_http_serves_discovery_and_checks_origin` bỏ qua thay vì fail.
- Kết quả: `csv_flow` 41/41, `mcp_transports` 9/9, `autosave_flow` 14/14, lib 248/248 đều đạt trong sandbox.

### 2026-12-09 — Chia adapter report theo năng lực

#### Changed

- `src/features/report/tools/layout.rs` (1.212 dòng, 84 tool) tách theo năng lực: `format_tools.rs` (12 tool: format bucket, màu, nền, viền, nhãn, trục, legend, tooltip, batch format), `page_tools.rs` (16 tool: list/get/resize page, nền trang, snap/equalize/spacing/fit, template, validate, wireframe, rename/reorder/duplicate/delete), `visual_tools.rs` (20 tool: list/info/fields/position, create/delete/duplicate/copy/type, fields/sort/visibility/z-order, group/lock, position/resize/title/properties), `filter_tools.rs` (12 tool: filter report/page/visual, clear, interactions, slicer sync, drillthrough), `theme_tools.rs` (3 tool: theme, bookmarks), `analysis_tools.rs` (11 tool: dependencies, field/measure references, duplicate/broken/orphan, visual/page dependencies, batch) và `generation_tools.rs` (10 tool: generate, recommend, optimize, design system, mobile, audit, template).
- Helper dùng chung (`layout_bytes`, `layout_doc`, `mutate_report`, `available_themes`, các hằng số) chuyển vào `common.rs`; `assistant.rs` đổi import sang `super::common`. Mỗi nhóm có router riêng (`tool_router_report_format`/`_pages`/`_visuals`/`_filters`/`_theme`/`_analysis`/`_generation`) và được gộp trong `report/tools/mod.rs`. Tên tool, schema và catalog không đổi.

### 2026-12-09 — Chia adapter Excel và structured theo năng lực

#### Changed

- `src/features/excel/tools/cells.rs` (477 dòng, 34 tool) tách theo năng lực thành `cells_range.rs` (12 tool: đọc/ghi ô, range, copy/move, find/replace, merge, used range), `cells_format.rs` (8 tool: format, number format, auto-fit, conditional formatting, freeze panes, page layout, print area), `cells_formula.rs` (6 tool: set/get/validate formula, calculate, dependencies, fill) và `cells_structure.rs` (8 tool: insert/delete rows và columns, row height, column width, row/column visibility).
- `src/features/structured/tools/routes.rs` (223 dòng) tách thành `json.rs` (6 tool: read, query, patch, validate, format, diff) và `xml.rs` (2 tool: read, patch); helper `structured_error` chuyển vào `structured/tools/mod.rs` để cả hai nhóm dùng chung.
- Mỗi nhóm có router riêng (`tool_router_excel_cells_range`/`_format`/`_formula`/`_structure`, `tool_router_structured_json`/`_xml`) và được gộp trong `mod.rs` của feature. Tên tool, schema và thứ tự đăng ký không đổi; catalog và test liệt kê tool vẫn khớp.

### 2026-12-09 — Thu gọn `csv/tools/mod.rs`

#### Changed

- `src/features/csv/tools/mod.rs` (1.092 dòng) tách phần discovery/registry sang `discovery.rs` (`ToolMode`, `ToolRegistry`, `tool_group`, `meta_tools`, `SearchParams`/`SchemaParams`/`ExecuteParams` và dispatch `search_tools`/`get_tool_schema`/`execute_tool`) và phần loader sang `loaders.rs` (`read_csv_file`, `read_csv_content`, `DataFormat`, `resolve_data_format`, `read_data_file`, `read_jsonl_file`, `read_parquet_file`, `reject_nested_columns`, `fetch_url_text`).
- `mod.rs` còn 589 dòng: giữ `CsvServer`, `prelude`, core tools (`health_check`, `get_server_info`), helper response/error, router wiring và `ServerHandler` (ủy thác `list_tools`/`get_tool`/`call_tool` cho `discovery`). `ToolMode` vẫn được re-export nên `main.rs` không đổi.
- Adapter `csv_data.rs` import tường minh `super::loaders::*`; API MCP và schema tool không đổi.

### 2026-12-09 — Tách `report.rs` thành module theo nhóm nghiệp vụ

#### Changed

- `src/features/report.rs` (~6.100 dòng) tách thành `src/features/report/` gồm `dto`, `layout`, `pages`, `visuals`, `fields`, `references`, `generate`, `filters`, `theme` và `tests`. `report/mod.rs` giữ vai trò facade: khai báo module, `registrations()`, các hằng số và re-export toàn bộ item nên import `crate::features::report::*` và API MCP không đổi.
- Thuần di chuyển code: số hàm (178), hàm `pub` (82) và struct (79) giữ nguyên; chỉ đổi visibility của helper dùng chéo module sang `pub(crate)`.

### 2026-12-09 — PDF tools

#### Added

- Nhóm `pdf` chỉ đọc: `pdf_info` (phiên bản, số trang, dấu hiệu mã hóa, metadata), `extract_pdf_text` (toàn tài liệu hoặc trang chọn, trần ký tự kèm `truncated`) và `search_pdf_text` (tìm trong text layer, trả trang và đoạn trích).
- Dùng `lopdf` 0.48 (MSRV 1.88, khớp repo); đường dẫn đi qua `PathGuard` và trần `CSV_MAX_FILE_SIZE` như tool filesystem. PDF mã hóa trả `pdf_encrypted`; tệp không đọc được trả `invalid_pdf`; không OCR ảnh scan.
- Sửa hai test `eviction_*` trong `session/manager.rs` sang runtime `multi_thread` để không panic khi `SessionManager::new` phục hồi checkpoint bằng Polars.

### 2026-12-09 — Mở rộng CSV: đối chiếu, import và join/pivot

#### Added

- `compare_csv_sessions`: so sánh hai session theo khóa, trả `only_left`, `only_right`, `changed`, `unchanged`, `duplicate_keys`, `missing_keys`, ví dụ có giới hạn và cảnh báo `dtype_mismatch`. Chỉ đọc, ghi một audit entry `COMPARE`; `create_diff_session` tạo session mới chứa bảng khác biệt.
- `load_data_file`: nạp CSV, TSV, JSON Lines và Parquet thành session, suy định dạng từ phần mở rộng trừ khi caller chỉ rõ. JSONL/Parquet từ chối cột lồng (`unsupported_jsonl_value`, `unsupported_parquet_dtype`); chỉ hỗ trợ utf-8.
- `join_sessions`: join hai session với `inner`, `left`, `full`, `semi`, `anti`, hậu tố cột trùng tên, trần `max_rows`; kết quả tạo session mới, session nguồn không đổi.
- `pivot_table`: pivot dài-sang-rộng với `sum`, `mean`, `min`, `max`, `count`, `first`, `last`, trần `max_columns`; kết quả tạo session mới.
- Bật feature Polars `pivot` và `semi_anti_join`; thêm mã lỗi ổn định cho các tool mới.

### 2026-12-08 — Phase 3: hủy yêu cầu (cancellation)

#### Added

- Hủy yêu cầu qua MCP `notifications/cancelled`: `tools/call` chạy trong scope mang `CancellationToken` của request (`service::REQUEST_CANCELLATION`), mutation kiểm tra hủy trước khi lấy khóa session và sau khi engine tính xong nhưng trước khối commit. Khối commit (persist checkpoint → history → state) không có await point nên hoặc commit đủ, hoặc không commit gì.
- Hủy trước commit trả lỗi `cancelled` và giữ nguyên bảng, history, revision_seq. Hủy sau commit không rollback: revision vẫn bền vững, đọc được qua `get_history`, auto-save vẫn chạy để file khớp revision đã commit.
- Thêm dependency trực tiếp `tokio-util` (feature `rt`) cho `CancellationToken`.

#### Trạng thái kiểm tra

- `cargo test --lib --offline -- --test-threads=1`: 209/209 đạt, gồm `cancelled_before_commit_leaves_session_unchanged`, `cancelled_during_apply_leaves_session_unchanged`, `cancellation_after_commit_does_not_roll_back`.
- `cargo test --test csv_flow --offline`: 35/38 đạt; 3 test `load_csv_from_url*` fail vì sandbox chặn bind TCP listener (`PermissionDenied`), không liên quan thay đổi. Test mới `cancelled_load_keeps_previous_session_data` xác nhận load bị hủy giữ nguyên dữ liệu session cũ.
- `cargo test --test autosave_flow --offline`: 14/14 đạt. `cargo test --test mcp_transports --offline`: 8/9 đạt; test Streamable HTTP fail vì sandbox chặn bind port.
- `cargo clippy --all-targets --offline -- -D warnings` và `cargo fmt --all -- --check`: sạch.

### 2026-12-08 — Phase 3: `profile_data` parity, kênh audit và đối chiếu 39 tool

#### Added

- `profile_data` theo compatibility matrix: input `include_correlations` (mặc định true), `include_outliers` (mặc định true), `max_rows` (mặc định 100000); output `profile:{overview, columns, correlations?, outliers?, data_quality_score}`. Correlation dùng Pearson, outlier dùng IQR threshold 1.5, quality score lấy từ `check_data_quality` mặc định; các helper nội bộ không ghi audit lồng nhau.
- Kênh audit riêng trong session (giải O-06): mỗi lời gọi cấp cao tới `get_statistics`, `get_column_statistics`, `get_correlation_matrix`, `get_value_counts`, `detect_outliers`, `profile_data`, `validate_schema`, `check_data_quality`, `find_anomalies`, `export_csv` ghi đúng một entry (`ANALYZE`, `PROFILE`, `VALIDATE`, `QUALITY_CHECK`, `ANOMALY_DETECTION`, `EXPORT`). Audit ring-buffer tối đa 100 entry, đọc qua `get_history.audit`, không tạo revision, không cắt redo, không auto-save, không ghi file; `clear_history` xoá audit hiển thị.
- Báo cáo đối chiếu parity cho 39 tool CSV: `docs/contracts/rust-parity.md`.

#### Trạng thái kiểm tra

- `cargo test --lib --offline -- --test-threads=1`: 206/206 đạt (thêm unit test `profile_omits_correlations_and_outliers_when_disabled` và `profile_handles_text_only_frames`). Chạy song song mặc định thỉnh thoảng fail `uncertain_manifest_is_reconciled_before_another_mutation` — race trên thư mục checkpoint dùng chung, có từ trước, không liên quan thay đổi này.
- `cargo test --test csv_flow --offline`: 34/37 đạt; 3 test `load_csv_from_url*` fail vì sandbox chặn bind TCP listener (`PermissionDenied`), không liên quan thay đổi.
- `cargo test --test autosave_flow --offline`: 14/14 đạt.
- `cargo test --test mcp_transports --offline`: 8/9 đạt; test Streamable HTTP fail vì sandbox chặn bind port.
- `cargo clippy --all-targets --offline -- -D warnings` và `cargo fmt --all -- --check`: sạch.
- Test mới `profile_data_and_audit_over_mcp` xác nhận: profile đủ/thiếu section theo cờ, đúng một audit entry mỗi lời gọi, không tạo revision, giữ nhánh redo, không ghi file khi auto-save bật, `clear_history` xoá audit.
- Ghi chú môi trường sandbox: build cần `PATH` trỏ `/Library/Developer/CommandLineTools/usr/bin` và `CFLAGS=-pipe` (sandbox chặn `xcrun` cache và file tạm của clang); cargo đặt test binary dưới `target/debug/build/file-tools/<hash>/out/` nên phải symlink `target/debug/file-tools` cạnh test binary để `bin_path()` tìm thấy server.

### 2026-12-07 — Structured JSON/XML tools

#### Added

- Thêm 8 MCP tools cho file có cấu trúc: `read_json`, `query_json` (JSON Pointer + subset JSONPath), `patch_json` (RFC 6902), `validate_json`, `format_json`, `diff_json`, `read_xml` và `patch_xml`.
- `patch_json`, `format_json`, `patch_xml` mặc định `dry_run=true`; ghi file qua write coordinator và chỉ ghi khi thao tác thành công.
- `read_xml` giữ đường dẫn selector cho từng element; `patch_xml` sửa trực tiếp theo byte offset nên giữ nguyên declaration, comment, namespace và định dạng ngoài vùng sửa.
- Bật `serde_json/preserve_order` để JSON giữ thứ tự key khi đọc, patch và format.

#### Trạng thái kiểm tra

- `cargo check --all-targets --offline`: đạt (trong bản sao tách biệt, do workspace đang có thay đổi PBIX song song).
- `cargo test --lib structured`: 20/20 đạt; `cargo test --test csv_flow structured_json_and_xml_tools_work_over_mcp` và `cargo test --test mcp_transports tools_list_contains_registered_tools` đạt. Toàn bộ lib suite chạy trong bản sao tách biệt: 172/172 (workspace chính đang có thay đổi PBIX và checkpoint song song).

### 2026-12-07 — Phase 3: schema, quality, anomaly validation và tool parity

#### Added

- Thêm MCP tools `validate_schema`, `check_data_quality`, `find_anomalies` với kiểm tra schema/rule, kiểu cột, cột thiếu, regex, sensitivity/method; anomaly giữ row address 0-based và score tính trước khi giới hạn sample.
- Thêm analytics MCP tools `get_statistics`, `get_column_statistics`, `get_correlation_matrix` (Pearson/Spearman/Kendall tau-b), `get_value_counts` (null bucket tách biệt) và `detect_outliers` (IQR/z-score).
- Đăng ký startup lấy tên callable từ tool router; `get_server_info.capabilities` cùng nguồn và integration test so sánh với `tools/list`, duplicate-check và MCP input schema.
- Cập nhật compatibility matrix cho validation/analytics. Xác nhận resource/prompt trong Python chỉ là placeholder không đăng ký nên loại khỏi public contract. `profile_data` và nghiệm thu toàn bộ tool schema vẫn còn trong checklist Phase 3.

#### Trạng thái kiểm tra

- `cargo check --locked --all-targets` và `cargo fmt --all -- --check`: đạt.
- `cargo test --locked --lib analytics`: 4/4; MCP analytics integration: 1/1; registry/`tools/list` integration: 1/1 đạt. Toàn bộ suite chưa chạy lại sau analytics.

### 2026-12-07 — Workbook sessions và concurrency Phase 2

#### Added

- Thêm các MCP tools `load_excel`, `create_excel`, `get_workbook_info`, `save_excel`, `export_excel`, `close_excel`, `clone_workbook`, `compare_workbooks` cho workbook nhiều sheet; XLSX được đọc bằng Calamine và ghi qua write coordinator.
- Workbook source/save giữ file ownership theo session; close giải phóng ownership. Sheet name, workbook quota, file size, Excel dimensions và export một sheet được kiểm tra.
- Mutation Polars chạy qua `tokio::task::spawn_blocking`, vẫn giữ mutation lock theo session. Có thể giới hạn thread pool bằng `POLARS_MAX_THREADS`.
- Thêm MCP lifecycle/round-trip coverage cho workbook và kiểm tra lỗi filesystem thật khi checkpoint directory path là file.

#### Ghi chú hiệu năng

- Không có số đo throughput sau thay đổi concurrency vì release build không hoàn tất linking trong môi trường hiện tại. O-11 benchmark là follow-up.
- O-10 vẫn ở mức RSS 500 MB giảm 16.2% so với Python + Polars, dưới ngưỡng 20%; D-14 chấp nhận Phase 1 đạt một phần.

#### Trạng thái kiểm tra

- `cargo check --all-targets --locked`: đạt.
- `cargo fmt --all -- --check`: đạt.
- `cargo test --locked`: 140 unit + 14 autosave + 28 CSV/MCP + 5 transport = 187 đạt, gồm test xác nhận mutation chậm không chặn session khác trên async executor.
- `git diff --check`: đạt.

### 2026-12-07 — Phase 2: checkpoint theo chu kỳ và cast `ignore`

#### Added

- Checkpoint IPC đầy đủ theo chu kỳ 5 revision; các mutation giữa chu kỳ lưu operation log JSON có version, tham số chuẩn hóa và revision cha. Log được ghi và fsync trước khi manifest atomic replace commit revision.
- Recovery dựng lại revision từ checkpoint gần nhất và replay log, khôi phục cursor cùng nhánh redo. Retention giới hạn 100 revision hiển thị và giữ parent chain tới checkpoint làm anchor; checkpoint/log bị bỏ tham chiếu chỉ dọn sau khi manifest mới commit.
- Nếu manifest không hợp lệ hoặc session thiếu/hỏng artifact được tham chiếu, startup phát cảnh báo và giữ artifacts để chẩn đoán. Nếu manifest replace đã hiển thị nhưng fsync thư mục lỗi, session đánh dấu durability không xác định; mutation/save tiếp theo phải đọc lại, xác thực và đồng bộ manifest trước khi tiếp tục.
- `change_column_type(errors="ignore")` giờ giữ nguyên toàn bộ cột và dtype ban đầu nếu cast strict thất bại, theo `astype(errors="ignore")` của pandas. `coerce` và `raise` giữ semantics riêng.
- Đóng session abort và đợi periodic autosave task trước khi nhả quyền file; regression test xác nhận timer không ghi sau close.
- Hybrid autosave được kiểm tra qua MCP: lưu sau operation và ghi lại ở timer tick. Regression test cũng xác nhận lọc sau `drop` null vẫn trả dòng khớp, UTF-16 có BOM đúng byte order, và export sai format không làm thay đổi bytes file nguồn.
- Thêm test replay cho 12 operation variants, crash point của operation log trước/sau manifest replace, và MCP flow 104 mutation → retention 100 → restart → undo → restart → redo.

#### Trạng thái kiểm tra

- `cargo check --offline --locked --all-targets`: đạt.
- Unit suite: 140/140; `autosave_flow`: 14/14; `csv_flow`: 28/28; `mcp_transports`: 5/5. Tổng 187/187 đạt.
- `cargo fmt --all -- --check` và `git diff --check`: đạt.

### 2026-12-06 — Phase 2: ghi nhận hành vi recovery hiện tại

#### Documentation

- Ghi rõ quy tắc startup recovery hiện hành trong checklist Phase 2: chỉ khôi phục session khi manifest và tất cả checkpoint được tham chiếu hợp lệ; metadata/checkpoint lỗi làm bỏ qua session đó. Cursor hiện tại khôi phục từ `current_seq`; file path, autosave config và timer không được phục hồi.
- Giữ checkpoint IPC mới nếu ghi manifest trả lỗi sau bước replace có thể đã xảy ra; nếu manifest chưa replace, artifact chỉ còn là orphan để dọn sau.
- Liệt kê các việc còn mở: xử lý metadata hỏng có chẩn đoán và chốt chu kỳ checkpoint bền vững theo contract.

### 2026-12-06 — Phase 2: thêm ca restart undo/redo qua MCP

#### Added

- Thêm integration test chạy server trong working directory tạm riêng, thực hiện edit → undo → restart → redo và kiểm tra session, cursor cùng nhánh redo được khôi phục.
- Thêm coverage clear_history → restart → edit → undo, xác nhận revision baseline ẩn được phục hồi và undo mới trở về đúng frame đã clear.
- Thêm coverage restart với checkpoint bị thiếu: server khởi động được nhưng bỏ qua session không thể phục hồi đầy đủ.
- Thêm coverage restart với manifest JSON bị hỏng: session đó bị bỏ qua và server vẫn nhận load session mới.
- Thêm unit test lỗi ghi manifest trước khi replace: checkpoint đã commit cũ vẫn đọc được; revision mới không được xem là đã commit.
- Thêm unit test tiêm lỗi đồng bộ thư mục sau manifest replace: thao tác trả lỗi durability, nhưng manifest đã hiển thị cùng checkpoint mới vẫn phục hồi được frame và lịch sử.
- Thêm unit test retention qua 106 revision với giới hạn 100: manifest giữ 100 checkpoint mới nhất, nội dung từng file còn tham chiếu không bị ghi đè, current revision đọc được và sáu file đã bỏ tham chiếu được dọn.
- Sửa `write_checkpoint` để giữ IPC artifact nếu manifest write trả lỗi sau khi replacement có thể đã xảy ra; lỗi trước replacement có thể để lại artifact mồ côi để cleanup sau.
- Checkpoint unit tests: 7/7 đạt; bốn restart recovery MCP integration: 4/4 đạt. `rustfmt --check` cho các file Rust trong slice và `git diff --check` đạt.

### 2026-12-06 — Phase 2: dọn checkpoint mồ côi khi recovery

#### Added

- Startup recovery xóa checkpoint IPC có tên hợp lệ nhưng không được manifest của session phục hồi thành công tham chiếu. Manifest hỏng, checkpoint thiếu/hỏng và tên artifact không thuộc định dạng quản lý sẽ không bị cleanup.
- Thêm integration coverage xác nhận checkpoint đang tham chiếu được giữ, orphan được dọn, file tên lạ và file ghi chú được giữ, và checkpoint của session có manifest hỏng được bảo toàn.
- Kiểm tra: checkpoint unit 7/7, session manager unit 7/7, restart recovery MCP 5/5; scoped rustfmt và `git diff --check` đạt.

### 2026-12-06 — Phase 2: kiểm tra Parquet round-trip

#### Tests

- Mở lại Parquet vừa export qua Polars và xác nhận shape, tên cột, giá trị chuỗi và số đại diện.
- `cargo +1.99.1 test --offline --locked --test csv_flow export_parquet_over_mcp`: đạt.

### 2026-12-06 — Phase 2: cô lập retention backup theo session

#### Fixed

- Retention backup/versioned khớp chính xác session ID và sequence, không nhận file của session có ID bắt đầu bằng cùng prefix.
- Regression test cho cả hai strategy xác nhận file của session khác và file không đúng pattern vẫn còn.

#### Kiểm tra

- Autosave integration: 11/11 đạt; test retention theo prefix: 1/1 đạt.

### 2026-12-06 — Phase 2: xác minh periodic autosave

#### Tests

- Thêm MCP integration test cấu hình periodic/overwrite, xác nhận mutation chưa ghi file ngay, rồi xác nhận tick timer lưu đúng revision đã commit.
- Autosave integration suite: 12/12 đạt; full test suite sau bổ sung load-failure coverage: 148/148 đạt (109 unit, 12 autosave, 22 CSV flow, 5 MCP transport; binary có 0 test).

### 2026-12-06 — Phase 2: JSON export Unicode round-trip

#### Tests

- MCP export test verifies JSON bytes have no UTF-8 BOM, parse with the strict JSON parser, and preserve Vietnamese text plus emoji. Focused export integration: 1/1 đạt.

### 2026-12-06 — Phase 2: không rò session khi load lỗi

#### Fixed

- File/content/URL loaders xác thực session ID truyền vào trước, nhưng chỉ cấp slot mới sau khi input được đọc/tải và parse thành công. Nếu `service.load` lỗi với session vừa cấp, slot được đóng lại.
- Test quota=1 xác nhận file rỗng, content rỗng và URL sai đều thất bại mà lượt load hợp lệ tiếp theo vẫn tạo được session.
- Kiểm tra mục tiêu: `failed_load_inputs_do_not_consume_session_quota` đạt; full suite 148/148 đạt.

### 2026-12-06 — Phase 2: cast số theo coerce/raise

#### Fixed

- Numeric `coerce` dùng Polars non-strict cast để token sai và overflow thành null; `raise` vẫn báo lỗi; policy không nhận diện bị từ chối.
- MCP `change_column_type` trả `conversion_errors`, đếm các giá trị non-null chuyển thành null và loại trừ null có sẵn.
- Unit tests 6/6 cho cast policy; MCP test kiểm tra Int64, null counts và conversion errors đạt 1/1.
- `errors=ignore` tạm giữ cùng hành vi dữ liệu với `coerce`; semantics riêng còn chờ chốt.

### 2026-12-06 — Phase 2: hoàn tất fixture transform nullable/duplicate

#### Fixed

- `select_columns` từ chối tên cột lặp trước khi mutation commit, đồng bộ quy tắc với `rename_columns`.

#### Tests

- Mean/median nullable integer với kết quả fractional nâng sang Float64; cột số toàn null không lỗi.
- Backward fill vượt qua nhiều gap; dedup `keep=last` giữ giá trị cuối; MCP kiểm tra select duplicate trả lỗi ổn định.
- Các test mục tiêu cho nullable fill, dedup last và select duplicate đều đạt.

### 2026-12-06 — Phase 2: kiểm tra retry save không lặp mutation

#### Tests

- Mở rộng autosave failure test: sau khi revision commit nhưng ghi backup lỗi, đổi sang custom target và gọi `trigger_manual_save`; file nhận frame đã lọc, dirty được xóa, history giữ nguyên 2 revision và cùng revision ID.
- `autosave_failure_reports_dirty_revision`: đạt.

### 2026-12-07 — Phase 2: giới hạn URL theo bytes nhận thực tế

#### Fixed

- URL quá trần giờ trả mã `file_too_large` ổn định thay vì mã tổng quát `engine_error`.
- MCP integration gửi HTTP chunked body không có `Content-Length`, vượt trần 1 MiB và xác nhận không cấp session.
- `load_csv_from_chunked_url_enforces_actual_byte_limit_without_content_length`: đạt.
- Full suite hiện đạt 161/161: 120 unit, 12 autosave, 24 CSV flow, 5 MCP transport.

### 2026-12-06 — Phase 2: Excel và UTF-16 CSV/TSV export

#### Added

- `export_csv` hỗ trợ `excel` qua `rust_xlsxwriter` ở chế độ constant-memory, ghi từng dòng trong cùng write coordinator và atomic replace. Workbook có header, phân loại cell cho boolean/số/text cơ bản; giá trị null và non-finite để trống. Integer 64-bit vượt miền chính xác của Excel được ghi dạng text; datetime, decimal, binary và kiểu lồng nhau ghi dạng text.
- `export_csv` nhận `encoding` mặc định `utf-8`; CSV/TSV hỗ trợ `utf-16` (BOM theo byte order native), `utf-16-le` và `utf-16-be` (không BOM). Encoding UTF-16 bị từ chối cho các format khác trước khi ghi.
- Bổ sung MCP coverage cho UTF-16 CSV/TSV và XLSX archive; cập nhật compatibility matrix và tiến độ Phase 2.
- Pin `rust_xlsxwriter` 0.105.0; tăng MSRV khai báo của package từ Rust 1.85 lên 1.88 theo yêu cầu của crate.

#### Trạng thái kiểm tra

- `cargo check --all-targets` đạt.
- UTF-16 unit tests: 2/2 đạt.
- MCP export integration: 1/1 đạt, kiểm tra UTF-16 CSV/TSV, XLSX worksheet text/numeric cells, ZIP archive và lỗi encoding cho Excel. Excel unit tests: 2/2 đạt, kiểm tra cell types/null/precision fallback và giới hạn worksheet.
- Phase 2 còn nghiệm thu round-trip và giới hạn định dạng, cùng các hạng mục persistence, autosave và engine trong checklist.

### 2026-12-03 — Phase 2: export HTML và Markdown

#### Added

- `export_csv` hỗ trợ thêm `html` và `markdown` (cùng `csv`/`tsv`/`json`). HTML escape `& < > "`; Markdown escape pipe và newline trong ô.
- `render_html`/`render_markdown` + helper `html_escape`/`md_escape`/`cell_text` trong service.
- 3 unit test render (HTML escape, Markdown header/separator/pipe) + 1 integration test `export_html_markdown_over_mcp`.

#### Ghi chú

- Còn lại của IO: export `excel`/`parquet`, encoding utf-16/BOM.

### 2026-12-03 — Phase 2: disable_auto_save và trigger_manual_save

#### Added

- `disable_auto_save`: tắt auto-save, đặt mode `disabled` và **dừng timer** để không phát sinh lượt ghi sau đó (behavior contract §7.9).
- `trigger_manual_save`: lưu theo strategy target hiện tại (overwrite/backup/versioned/custom) qua write coordinator; trả `save_path`, `dirty`, `error`/`code` khi lỗi.
- `CsvService::manual_save`: lưu bất kể mode, dùng mutation lock + target theo strategy.
- 1 integration test `disable_and_manual_save_over_mcp` (custom target được ghi, disable trả `enabled=false`/`mode=disabled`).
- Tổng 31 tool MCP.

### 2026-12-03 — Phase 2: load CSV từ URL

#### Added

- `load_csv_from_url`: tải CSV qua `reqwest` (rustls-tls), trần byte kiểm theo **chunk thực nhận** nên response không có `Content-Length` vẫn bị chặn (behavior contract §7.7). Nạp xong mới ghi session; bỏ đích overwrite cũ (contract §7.10). Session ID không tồn tại trả lỗi, không tự tạo.
- `fetch_url_text`: helper streaming với timeout 60s và trần `CSV_MAX_FILE_SIZE`.
- Thêm dependency `reqwest` (rustls-tls, stream) và `futures-util` theo [technical stack](../docs/technical-stack.md).
- 1 integration test `load_csv_from_url_over_mcp` (server TCP cục bộ, không phụ thuộc mạng ngoài).
- Tổng 29 tool MCP.

#### Ghi chú

- Còn lại của IO: export `excel`/`parquet`/`html`/`markdown`, encoding utf-16/BOM.

### 2026-12-03 — Phase 2: export CSV/TSV/JSON

#### Added

- `export_csv`: xuất session ra `csv`/`tsv`/`json` qua write coordinator (atomic + fingerprint). Format lạ trả `format_mismatch` **trước** khi ghi, không tạo file.
- `CsvService::export`: dispatch CSV/TSV/JSON, validate format trước khi acquire quyền ghi.
- Bật feature Polars `json` (kéo `polars-io/json`).
- 1 integration test `export_csv_formats_over_mcp` (CSV, JSON hợp lệ là mảng 4 dòng, TSV dùng tab, format lạ bị từ chối và không ghi file).
- Tổng 28 tool MCP.

#### Ghi chú

- Còn lại của IO: `load_csv_from_url`, export `excel`/`parquet`/`html`/`markdown`, encoding utf-16/BOM.

### 2026-12-03 — Phase 2: history restore/clear/export

#### Added

- `restore_to_operation`: đưa session về trạng thái sau revision đích; là thao tác `U`, không tạo revision và **giữ nhánh redo** (behavior contract §2.7). Revision không tồn tại trả `operation_not_found`.
- `clear_history`: xoá undo/redo nhưng **giữ bảng hiện tại** làm mốc ẩn cho lần undo kế tiếp (behavior contract §7.11); không tạo revision.
- `export_history`: ghi history ra JSON hoặc CSV qua write coordinator; format lạ trả `unsupported_history_format` và không ghi file.
- `History::restore` và `History::clear` (mốc ẩn `clear_baseline`).
- 4 unit test history (restore giữ redo, restore id lạ, clear giữ mốc) + 1 integration test `history_restore_clear_export_over_mcp`.
- Tổng 27 tool MCP.

### 2026-12-03 — Phase 2: parser công thức đầy đủ cho `add_column`

#### Added

- Parser công thức trong `features/csv/engine/expressions.rs`: tokenizer + AST recursive-descent theo grammar đóng `formula-grammar.md`, compile sang Polars `Expr`. Hỗ trợ số học (`+ - * / %`), so sánh (`== != < <= > >=`), logic (`and`/`or`/`not`), điều kiện `if(cond, a, b)`, hàm số `abs`/`round`/`min`/`max`, hàm chuỗi `len`/`upper`/`lower`/`trim`, null `is_null`/`coalesce`, và tên cột có ký tự đặc biệt qua backtick.
- `add_column` nhận `formula`: parse + compile trước khi chạy mutation; lỗi trả mã `unsupported_expression`/`unknown_function`/`unknown_column` và không đổi bảng.
- `tf::add_formula_column`: thêm cột từ `Expr` qua lazy `with_columns`.
- 10 unit test parser (bao gồm F-19/F-20/F-21: `a.sum()` → `unknown_function`, `a @ b`/`Q{...}` → `unsupported_expression`, cột backtick) + 1 integration test `add_formula_column_over_mcp`.
- Bật feature Polars `abs` và `round_series`.

### 2026-12-03 — Phase 2: port 4 transformation còn lại

#### Added

- `change_column_type`: ép kiểu `int`/`float`/`str`/`bool`/`datetime`/`category` với chính sách `errors` (coerce/raise/ignore). Bool dùng bảng token đóng theo behavior contract §7.4 (`true/True/1` → true, `false/False/0` → false, null/rỗng → null, token lạ → lỗi khi `raise`).
- `fill_missing_values`: `drop`/`fill`/`forward`/`backward`/`mean`/`median`/`mode`, áp trên toàn bảng hoặc danh sách cột.
- `remove_duplicates`: `keep` = `first`/`last`/`none`, `subset` tuỳ chọn.
- `update_column`: `replace`/`extract`/`split`/`strip`/`upper`/`lower`/`fill`.
- 4 tool MCP tương ứng (tổng 24 tool), mỗi tool đi qua mutation path chung (`commit` → history → auto-save) nên undo/redo được.
- 12 unit test transformation + 1 integration test `remaining_transformations_over_mcp` (dedup → cast → update → fill → undo hết về trạng thái đầu).
- Bật feature `mode` của Polars cho `fill_missing_values` strategy `mode`.

#### Ghi chú

- Parser công thức đầy đủ cho `add_column` (grammar `formula-grammar.md`) vẫn thuộc Phase 2, chưa làm.

### 2026-12-03 — Phase 1: lần đo 7 sau review độc lập, chốt cổng đạt một phần

#### Fixed

- `benchmarks/run.py`: Rust MCP xác thực auto-save — kiểm file nguồn sau redo khớp số dòng/cột khi auto-save bật, thay vì chỉ tin `success` (review lần đo 6, M-3).
- `benchmarks/startup.py`: đo pandas **đã patch** qua `pandas_server.py` thay vì `csv_editor.server` chưa patch, cùng baseline với flow (M-2).
- `benchmarks/flow.py`, `benchmarks/startup.py`, `benchmarks/multi_session.py`: ghi manifest provenance + samples thô vào artifact (M-1); thêm `benchmarks/provenance.py` dùng chung.
- `benchmarks/multi_session.py`: cả hai mode đo cùng workload — `shared` và `processes` đều gồm load, load chạy song song (asyncio.gather); trước đây `shared` loại load khỏi vùng đo còn `processes` tính cả load (H-3).
- `src/bench.rs`: p95 trả `null` khi n<30, khớp chính sách harness (L-4).
- Báo cáo performance: tính lại RSS-reduction từ đúng artifact (trước đây lấy từ lần đo 5), sửa claim sort "sau tối ưu" (nay có artifact thật), sửa khoảng "82–89%" thành 85–93% và claim group "<50 ms" (chỉ đúng khi auto-save tắt).

#### Kết quả (lần đo 7)

- Artifact: `phase-1-benchmark-2026-12-03T115325810463000.json` (SHA-256 `993a4e6e…`), `phase-1-startup-2026-12-03T115335.json` (`a6ed69b3…`), `phase-1-flow-2026-12-03T120531.json` (`0816b631…`), `phase-1-multisession-2026-12-03T120811.json` (`67afbf16…`). Provenance nhất quán: manifest và env cùng commit `7ddcabc`, cùng binary hash `775e219f…`.
- vs pandas tương đương: luồng liên tục qua stdio giảm 86.3–92.7% latency ở 100/500 MB, auto-save bật/tắt; RSS Rust MCP thấp hơn 39% ở 100 MB và 26–27% ở 500 MB. Cổng đạt qua latency.
- vs Python + Polars: RSS thấp hơn 34–37% ở 100 MB nhưng chỉ 16% ở 500 MB — **đạt một phần** (100 MB), không đạt ở 500 MB. Xem [quyết định D-14](docs/decisions/phase-1-decisions.md).
- Sort sau tối ưu: Rust engine 500 MB 255.62 ms, gần ngang Polars Python 260.86 ms (lần đo 6: 1168.04 ms).
- Startup: Rust 6.40 ms vs pandas đã patch 785.55 ms.
- Nhiều session (100 MB): N=1 hai mode ngang nhau (182 vs 188 ms); `processes` scale tốt hơn `shared` ở N=8 (9.5 vs 7.6 sess/s).
- 56 unit test + 7 integration test auto-save + 8 integration test CSV flow + 5 integration test MCP transport.

### 2026-12-01 — Phase 1: baseline pandas, startup và benchmark đủ 4 cấu hình

#### Added

- `benchmarks/python/bench_worker_pandas.py`: worker baseline pandas tương đương chức năng, áp `baseline_patch.apply()` trong process riêng, chạy cùng workload `load → filter → add_column → undo → redo → save`; exact validation chạy ở process tách biệt để không làm phồng RSS đo.
- `benchmarks/startup.py`: đo startup spawn → MCP `initialize` cho Rust và pandas.
- `benchmarks/flow.py`: đo luồng edit/undo/redo/save liên tục qua stdio cho Rust và pandas; `benchmarks/python/pandas_server.py` chạy server pandas đã vá qua stdio (áp patch rồi reload server để tool binding trỏ hàm đã vá).
- Benchmark sort nhiều cột (`category` tăng, `amount` giảm) và group count/sum/mean theo `category` trong cả bốn cấu hình (`run.py`, `bench.rs`, `bench_worker.py`, `bench_worker_pandas.py`).
- `benchmarks/multi_session.py`: đo nhiều session độc lập (một process N session song song, và N process riêng) ở 100 MB.
- Harness `benchmarks/run.py` chạy 4 cấu hình (`rust_engine`, `python_pandas`, `python_polars`, `rust`) với preflight, provenance và exact-verify riêng cho pandas.
- [Báo cáo performance Phase 1 lần 6](docs/benchmarks/phase-1-performance.md): đo 10/100/500 MB, auto-save bật/tắt, 8 ca gồm sort/group, 0 invalid run. Artifact `phase-1-benchmark-2026-12-01T144921877644000.json` (SHA-256 `8bc72d21…`), `phase-1-startup-2026-12-01T114949.json` (SHA-256 `773b12a5…`) và `phase-1-flow-2026-12-01T135554.json` (SHA-256 `d05f44b5…`).

#### Fixed

- `baseline_patch.py`: eviction dùng `release_sync` dọn cả owner lẫn `_write_locks` (B-03, fixture R-11).
- `baseline_patch.py`: `_create_session` dọn session hết TTL ngay tại chỗ và nhả owner — trước đây `cleanup_marked_sessions` không có caller nên session hết hạn không bao giờ bị dọn (B-01, fixture R-12).
- `baseline_patch.py`: bỏ lần bọc `_wrap_load` trùng cho `load_csv_from_content` — trước đây auto-save chạy hai lần mỗi lần load content (B-02, fixture R-13).
- `baseline_patch.py`: `_remove_session` chờ write_lock của đích rồi mới nhả owner — trước đây đóng session khi save đang chạy có thể nhả quyền sớm (F-18, fixture R-14). Test Rust `close_waits_for_running_write_before_releasing`.
- `baseline_patch.py`: `write()` nhả owner trong `except CancelledError` — trước đây huỷ request khi save đang chạy rò quyền vĩnh viễn (F-17, fixture R-15).
- `sort_data` dùng lazy thay eager `DataFrame::sort` (eager clone toàn bộ DataFrame): sort engine 500 MB giảm 1168 → 245 ms (4.8×), gần ngang Polars Python.
- Test Rust `eviction_releases_write_owner` kiểm tra eviction nhả owner ghi (trước chỉ kiểm quota).
- `benchmarks/multi_session.py`: viết lại client bằng asyncio (reader task dispatch theo id) — bản đầu dùng threading+lock khiến N session tuần tự hoá, cho throughput phẳng giả tạo. Số liệu nhiều session đo lại.

#### Added

- [Audit đối kháng harness Phase 1](docs/reviews/phase-1-harness-audit.md): 1 lỗi nghiêm trọng (lock tuần tự hoá) đã sửa, 4 giới hạn phương pháp còn mở.
- [Audit đối kháng baseline patch lần hai](docs/reviews/phase-0-patch-second-audit.md): 3 lỗi thêm — TTL không dọn (B-01), double-wrap load content (B-02), eviction lock (B-03) — đã sửa hết với fixture R-11/R-12/R-13. Review độc lập lần hai đã xác nhận 2026-12-01.

#### Kết quả

- vs pandas tương đương: luồng edit/undo/redo/save liên tục qua stdio giảm 86–93% latency ở 100/500 MB, auto-save bật/tắt; RSS Rust MCP thấp hơn 48–51% ở 100 MB và 39–41% ở 500 MB. Cổng đạt qua latency.
- vs Python + Polars: RSS thấp hơn 49% ở 100 MB và 30% ở 500 MB — đạt ngưỡng qua RSS.
- Sort: Rust engine chậm hơn pandas và Polars Python ở 500 MB (1168 vs 698 vs 248 ms) do khác phiên bản Polars (Rust 0.55.2 vs Python 2.2.0); group nhanh ở mọi cấu hình (< 50 ms).
- Startup: Rust 9.78 ms vs pandas 588.86 ms.
- Nhiều session (100 MB): server scale hạn chế theo session trong một process — throughput `shared` đỉnh 19.5 sess/s ở N=2 rồi giảm về 15.7 ở N=8; N process riêng tăng nhẹ 5.2→8.6 sess/s.

### 2026-11-26 — Phase 1: khởi tạo Rust package

#### Added

- Cargo package `file-tools` với `Cargo.toml`, `rust-toolchain.toml` (channel 1.99.1) và `Cargo.lock`.
- Khung module theo `project-structure.md`: `config`, `error`, `server`, `features/csv/{engine,session}`, `shared/file_io`.
- `src/config.rs`: đọc và validate `CSV_MAX_FILE_SIZE`, `CSV_SESSION_TIMEOUT`, `CSV_MAX_SESSIONS` một lần khi khởi động; từ chối số 0, số âm, số thập phân và giá trị không phải số.
- `src/shared/file_io/atomic_write.rs`: ghi temp file cùng thư mục, fsync file và thư mục cha, replace.
- `src/shared/file_io/write_coordinator.rs`: owner theo đích, fingerprint BLAKE3, phát hiện file bị sửa ngoài, export một lần nhả quyền.
- `src/server.rs`: kiểm tra trùng tên tool trước khi chèn route, kèm tên hai feature.
- `src/features/csv/engine/expressions.rs`: khung validator grammar công thức theo `docs/contracts/formula-grammar.md`.
- CLI với `--transport`, `--host`, `--port`, `--log-level`; từ chối bind ngoài loopback; log ra stderr.
- MCP server stdio chạy end-to-end qua `rmcp::serve_server`: `initialize` trả `serverInfo` là `CSV Editor`, `tools/list` và `tools/call` hoạt động.
- 18 tool CSV: `health_check`, `get_server_info`, `load_csv`, `load_csv_from_content`, `get_session_info`, `list_sessions`, `close_session`, `filter_rows`, `sort_data`, `select_columns`, `rename_columns`, `remove_columns`, `add_column`, `group_by_aggregate`, `undo`, `redo`, `get_history`, `save_csv`.
- `features/csv/history`: revision với ID đơn điệu, undo/redo đúng một thao tác, cắt nhánh redo, retention.
- `features/csv/session/manager.rs`: registry, TTL, quota, eviction và luồng đóng chung (chờ mutation rồi nhả quyền ghi).
- `features/csv/service.rs`: mutation → history → revision qua một đường duy nhất; lỗi không đổi bảng.
- `features/csv/engine/transformations.rs`: filter (and/or), sort đa cột, select, rename (chống trùng), remove, add cột hằng, group by count/sum/mean/min/max, preview 5 dòng, NaN/±Infinity → null.
- `features/csv/autosave/`: cấu hình mặc định tắt, mode after-operation/periodic/hybrid, strategy overwrite/backup/versioned/custom, scheduler một timer mỗi session. Auto-save chạy sau commit, gắn với revision, lỗi lưu trả `save.dirty` + `dirty_revision` thay vì che mutation.
- Tool `configure_auto_save` và `get_auto_save_status`.
- Prototype Python + Polars `benchmarks/python/polars_proto.py` với cùng history, fingerprint BLAKE3, atomic write và auto-save; `verify_polars.py` 18/18 fixture pass; `cross_check.py` 8/8 ca khớp binary Rust kể cả bytes file lưu.
- Sắp kết quả `group_by` theo cột group ở cả hai bản, vì thứ tự dòng sau aggregate không xác định giữa các lần chạy.
- Harness benchmark `benchmarks/run.py`: đo ba cấu hình (Rust qua MCP, Rust engine trực tiếp, Python + Polars), warm-up 3 lượt, 10 lượt đo, kiểm tra binary khớp source và tool bắt buộc tồn tại trước khi đo.
- Subcommand `file-tools --command bench` đo engine Rust trực tiếp, không qua MCP transport.
- [Báo cáo performance Phase 1](docs/benchmarks/phase-1-performance.md): đo ba cấu hình trên 10 MB, 100 MB và 500 MB. Rust chậm hơn Python + Polars về latency nhưng peak RSS thấp hơn 47% ở 100 MB và 28–30% ở 500 MB. Chi phí fingerprint BLAKE3 ~240 ms trên 500 MB là phần lớn chênh lệch `load`.
- Sửa 3 lỗi đo "so lệch tầng" phía Python: hash frame và đếm dòng qua file tạm thay vì tạo chuỗi/nạp lại bảng trong process được đo; tách so khớp từng ô sang lượt `--exact` riêng. Trước khi sửa, peak RSS Python bị báo cao giả (889 MB @100 MB, 3339 MB @500 MB).
- 54 unit test + 7 integration test auto-save + 8 integration test CSV flow + 5 integration test MCP transport.

#### Changed

- Ghi versions thực tế đã resolve và số liệu build vào [Technical stack §9](docs/technical-stack.md#9-kết-quả-chốt-stack-thực-tế-phase-1).

### 2026-11-26 — Phase 0: contract và baseline

#### Added

- Kiểm kê source Python tại commit `14cac519e00998ba5d8ec316539f32571355fc51`: 39 tools, 1 resource, 2 resource template, 2 prompt, bản đồ module, môi trường baseline.
- Compatibility matrix cho 39 tools với input/output/session/history/file, phân loại D/A/U/F và 28 khác biệt có chủ đích.
- Danh sách 81 known bug đã xác minh, kèm cách xác minh (probe/đọc/test) và bug liên quan.
- Behavior contract cho auto-save, undo/redo, file conflict, công thức, HTTP local, JSON, preview, tên cột, retention, timer và 58 fixture bắt buộc.
- Grammar công thức cột: kiểm kê cú pháp đang dùng, grammar đóng, danh sách hàm hỗ trợ, quy tắc null/dtype và mã lỗi.
- Patch Python baseline `benchmarks/python/baseline_patch.py`: 44 thay đổi correctness — undo/redo đúng một thao tác, auto-save thực sự chạy từ mutation path, write coordinator với fingerprint BLAKE3 và atomic write, validator grammar công thức, cùng các sửa lỗi filter/cast/quality/resource/cấu hình.
- Verify script `benchmarks/python/verify_patch.py`: 62/62 fixture correctness pass, gồm 10 fixture hồi quy cho review độc lập (R-01…R-10) và 6 fixture cho self-review (S-01…S-06).
- Xử lý 10 finding của review độc lập baseline patch: tuần tự hoá ghi theo đích, nhả quyền khi đóng session, export cùng đích không nhả quyền, báo lỗi auto-save sau commit, Excel temp suffix, audit log riêng, operation ID đơn điệu, value counts có tag kiểu, default export CSV, hợp nhất hard link.
- Self-review phát hiện và sửa thêm 6 lỗi: eviction không nhả quyền, `clear_history` patch là dead code, undo thiếu `revision_id`, audit ID xen dải operation, chỉ mục inode cũ, `write_locks` tăng vô hạn.
- Fixture generator `benchmarks/generate_fixtures.py`: seed cố định, tái lập byte-for-byte, phủ Unicode tiếng Việt, ký tự ngoài BMP, CSV quote/newline, null và mixed types.
- Tài liệu quyết định `docs/decisions/phase-0-decisions.md`: 10 quyết định kỹ thuật kèm tradeoff và việc còn mở.
- Báo cáo baseline tách baseline nguyên trạng khỏi baseline tương đương chức năng, kèm provenance, danh sách workload không hợp lệ và ngưỡng cổng quyết định.

#### Changed

- Làm rõ trong kế hoạch mặc định auto-save, phạm vi HTTP local, commit/recovery, tiêu chí benchmark theo từng ca và phân biệt audit với revision dữ liệu.

- Làm rõ vòng đời quyền ghi khi đóng hoặc hủy request, phạm vi quyền ghi của export một lần và kiểm tra trùng tên trước khi chèn route MCP.

- Làm rõ adapter xuất UTF-16, cách triển khai và kiểm chứng ba phương pháp correlation, cùng chi phí I/O và fingerprint trong benchmark.

- Tách baseline Python nguyên trạng khỏi baseline tương đương chức năng; yêu cầu patch undo/redo và auto-save riêng cho benchmark.
- Bổ sung điều phối ghi theo file đích, phát hiện conflict và giới hạn khi có writer bên ngoài.
- Đưa sort/group, auto-save và correctness vào prototype trước cổng quyết định rewrite.
- Chuyển checklist phase ra khỏi plan tổng thể, thay bằng bảng liên kết và trạng thái.
- Cập nhật kiến trúc theo nhóm chức năng: CSV nằm trong `features/csv/`, điều phối ghi file dùng chung ở `shared/file_io/`, một instance cho toàn server.
- Bổ sung quy tắc thêm tool/feature, giữ contract CSV, kiểm tra trùng tên và ownership ghi file giữa các feature; cập nhật checklist phase tương ứng. Các feature JSON/filesystem chỉ là ví dụ mở rộng, chưa được triển khai.
