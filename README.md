# File Tools

CSV, Excel, text and structured JSON/XML tools written in **Rust + Polars**, exposed over **MCP** (stdio/HTTP). Ported from the Python `csv-editor`.

> Full docs: [`docs/README.md`](docs/README.md) · Performance report: [`docs/benchmarks/phase-1-performance.md`](docs/benchmarks/phase-1-performance.md)

## Table of contents

- [Features](#features)
- [Build and run](#build-and-run)
- [Connect to Codex and Claude](#connect-to-codex-and-claude)
- [Runtime configuration](#runtime-configuration)
- [CSV benchmark](#csv-benchmark)
- [Reproducing the benchmark](#reproducing-the-benchmark)
- [Tests](#tests)

## Features

- **36 CSV and server tools** for loading, inspecting, transforming, tracking, and saving CSV sessions.
- **18 Excel workbook and worksheet tools** for multi-sheet loading, editing, saving, export, cloning, and comparison.
- **30 text/Markdown and file-agent tools** for text I/O, navigation, search, patching, file management, archives, tables, and document checks.
- **8 structured JSON/XML tools** for pointer/JSONPath reads, RFC 6902 patches, validation, formatting, structural diffs, and selector-based XML edits.
- **8 PBIX package tools** for loading, inspecting, validating, extracting, patching, saving, and closing a PBIX session.
- **32 Power BI Report Layout tools** for pages, visual creation/editing, fields, filters, themes, bookmarks, and dependencies in legacy `Report/Layout` packages.
- **History**: snapshot after every operation, undo/redo moves exactly one step.
- **Auto-save**: off by default; supports after-operation / periodic / hybrid × overwrite / backup / versioned / custom.
- **Atomic writes**: shared write coordinator — per-target owner, BLAKE3 fingerprint, temp + fsync + replace, external-modification detection.

## MCP tools

CSV operations use a `session_id`; Excel workbook operations use a `workbook_id`. `load_csv` and `load_csv_from_content` create a session when `session_id` is omitted. Parameters marked optional can be omitted.

| Tool | Mô tả | Tham số chính |
| --- | --- | --- |
| `health_check` | Kiểm tra server và số session đang hoạt động. | Không có |
| `get_server_info` | Xem phiên bản, giới hạn runtime và định dạng hỗ trợ. | Không có |
| `load_excel` | Mở workbook và nạp mọi sheet vào một workbook session. | `file_path` |
| `create_excel` | Tạo workbook session mới với các sheet rỗng. | tùy chọn `sheet_names`; mặc định `Sheet1` |
| `get_workbook_info` | Xem đường dẫn, dung lượng, số sheet và kích thước từng sheet. | `workbook_id` |
| `save_excel` | Lưu toàn bộ sheet trong session ra XLSX. | `workbook_id`; tùy chọn `file_path`, `overwrite` |
| `export_excel` | Xuất tất cả sheet hoặc một sheet sang XLSX khác. | `workbook_id`, `file_path`; tùy chọn `sheet_name`, `overwrite` |
| `close_excel` | Đóng workbook session và giải phóng dữ liệu trong bộ nhớ. | `workbook_id` |
| `clone_workbook` | Nhân bản workbook session cùng các sheet và dữ liệu. | `workbook_id` |
| `compare_workbooks` | So sánh tên sheet, kích thước và ô giữa hai workbook session. | `left_workbook_id`, `right_workbook_id`; tùy chọn `max_cells` |
| `list_sheets` | Liệt kê worksheet theo thứ tự, kích thước và trạng thái. | `workbook_id` |
| `get_sheet_info` | Xem used range, số hàng/cột, visibility và trạng thái bảo vệ. | `workbook_id`, `sheet_name` |
| `create_sheet` | Tạo worksheet rỗng. | `workbook_id`, `sheet_name` |
| `delete_sheet` | Xóa worksheet; workbook phải còn ít nhất một sheet và một sheet hiện. | `workbook_id`, `sheet_name` |
| `rename_sheet` | Đổi tên worksheet mà giữ dữ liệu và thiết lập. | `workbook_id`, `old_name`, `new_name` |
| `copy_sheet` | Nhân bản dữ liệu và thiết lập của worksheet. | `workbook_id`, `source_name`, `new_name` |
| `move_sheet` | Đổi vị trí worksheet (vị trí bắt đầu từ 1). | `workbook_id`, `sheet_name`, `position` |
| `set_sheet_visibility` | Đặt `visible`, `hidden` hoặc `very_hidden`; phải giữ ít nhất một sheet hiện. | `workbook_id`, `sheet_name`, `visibility` |
| `protect_sheet` | Bảo vệ worksheet bằng mật khẩu tùy chọn; không mã hóa dữ liệu. | `workbook_id`, `sheet_name`; tùy chọn `password` |
| `unprotect_sheet` | Bỏ bảo vệ khi mật khẩu khớp với thiết lập trong session. | `workbook_id`, `sheet_name`; tùy chọn `password` |
| `read_cell` | Đọc giá trị, công thức và kiểu dữ liệu của một ô. | `workbook_id`, `sheet_name`, `cell` |
| `write_cell` | Ghi giá trị hoặc công thức vào một ô. | `workbook_id`, `sheet_name`, `cell`; `value` hoặc `formula` |
| `read_range` | Đọc ma trận ô trong vùng A1. | `workbook_id`, `sheet_name`, `range` |
| `write_range` | Ghi ma trận giá trị vào vùng A1. | `workbook_id`, `sheet_name`, `range`, `values` |
| `clear_range` | Xóa giá trị, công thức hoặc định dạng trong vùng. | `workbook_id`, `sheet_name`, `range`; tùy chọn `clear_values`, `clear_formulas`, `clear_formatting` |
| `copy_range` | Sao chép vùng ô tới ô đích. | `workbook_id`, `sheet_name`, `range`, `destination_cell`; tùy chọn `shift_cells` |
| `move_range` | Di chuyển vùng ô tới ô đích. | `workbook_id`, `sheet_name`, `range`, `destination_cell`; tùy chọn `shift_cells` |
| `find_cells` | Tìm giá trị hoặc công thức, hỗ trợ regex và phân biệt hoa thường. | `workbook_id`, `sheet_name`, `search`; tùy chọn `range`, `regex`, `case_sensitive`, `include_formulas` |
| `replace_cells` | Thay thế giá trị hoặc công thức, hỗ trợ regex. | `workbook_id`, `sheet_name`, `search`, `replacement`; tùy chọn `range`, `regex`, `case_sensitive`, `include_formulas` |
| `merge_cells` | Gộp các ô trong vùng. | `workbook_id`, `sheet_name`, `range` |
| `unmerge_cells` | Bỏ gộp vùng ô. | `workbook_id`, `sheet_name`, `range` |
| `get_used_range` | Lấy vùng ô thực sự đang được sử dụng. | `workbook_id`, `sheet_name` |
| `insert_excel_rows` | Chèn hàng và dịch dữ liệu, công thức, định dạng, merge xuống. | `workbook_id`, `sheet_name`, `start`, `count` |
| `delete_excel_rows` | Xóa hàng và dịch dữ liệu, công thức, định dạng lên. | `workbook_id`, `sheet_name`, `start`, `count` |
| `insert_excel_columns` | Chèn cột và dịch dữ liệu, công thức, định dạng sang phải. | `workbook_id`, `sheet_name`, `start`, `count` |
| `delete_excel_columns` | Xóa cột và dịch dữ liệu, công thức, định dạng sang trái. | `workbook_id`, `sheet_name`, `start`, `count` |
| `set_row_height` | Đặt chiều cao hàng theo point (0–409). | `workbook_id`, `sheet_name`, `row`, `height` |
| `set_column_width` | Đặt độ rộng cột theo đơn vị Excel (0–255). | `workbook_id`, `sheet_name`, `column`, `width` |
| `set_row_visibility` | Ẩn hoặc hiện hàng. | `workbook_id`, `sheet_name`, `row`, `hidden` |
| `set_column_visibility` | Ẩn hoặc hiện cột. | `workbook_id`, `sheet_name`, `column`, `hidden` |
| `format_range` | Đặt font, màu nền/chữ, viền, căn lề và xuống dòng cho vùng. | `workbook_id`, `sheet_name`, `range`; tùy chọn style fields |
| `get_cell_format` | Đọc định dạng sidecar của ô. | `workbook_id`, `sheet_name`, `cell` |
| `set_number_format` | Đặt định dạng số tùy chỉnh như tiền tệ, phần trăm hoặc ngày. | `workbook_id`, `sheet_name`, `range`, `number_format` |
| `auto_fit_columns` | Ước lượng và đặt độ rộng cột theo nội dung. | `workbook_id`, `sheet_name`; tùy chọn `range` |
| `set_conditional_formatting` | Thêm quy tắc định dạng điều kiện số lên vùng. | `workbook_id`, `sheet_name`, `range`, `operator`, `value`; tùy chọn `second_value`, màu và bold |
| `set_freeze_panes` | Cố định số hàng/cột đầu trang. | `workbook_id`, `sheet_name`, `rows`, `columns` |
| `set_page_layout` | Đặt khổ giấy, hướng trang và lề (inch). | `workbook_id`, `sheet_name`, `paper_size`, `orientation`; tùy chọn margins |
| `set_print_area` | Đặt vùng in, hoặc xóa vùng in khi `range` là null. | `workbook_id`, `sheet_name`; tùy chọn `range` |
| `set_formula` | Ghi công thức vào ô hoặc vùng; tự dịch tham chiếu tương đối. | `workbook_id`, `sheet_name`, `range`, `formula` |
| `get_formulas` | Liệt kê công thức, có thể lọc theo sheet và vùng. | `workbook_id`; tùy chọn `sheet_name`, `range` |
| `validate_formulas` | Kiểm tra cú pháp và vòng phụ thuộc công thức. | `workbook_id`; tùy chọn `sheet_name` |
| `calculate_workbook` | Tính công thức số học và `SUM`, `AVERAGE`, `MIN`, `MAX`, `COUNT`, `ABS`, `ROUND`. | `workbook_id`; tùy chọn `sheet_name` |
| `get_formula_dependencies` | Liệt kê ô được tham chiếu và công thức phụ thuộc vào ô. | `workbook_id`, `sheet_name`, `cell` |
| `fill_formula` | Sao chép công thức tới vùng và điều chỉnh tham chiếu tương đối. | `workbook_id`, `sheet_name`, `source_cell`, `destination_range` |
| `preview_data` | Xem head, tail và trang dữ liệu; có thể chọn cột. | `session_id`; tùy chọn `columns`, `offset`, `limit`, `head_rows`, `tail_rows` |
| `get_schema` | Xem tên cột, dtype và null quan sát được. | `session_id` |
| `describe_data` | Thống kê count, null, unique, min/max/mean/median/std và giá trị phổ biến trên tối đa 100.000 dòng đầu. | `session_id`; tùy chọn `max_rows` |
| `get_unique_values` | Liệt kê giá trị distinct và tần suất của một cột. | `session_id`, `column`; tùy chọn `max_values`, `include_frequency` |
| `profile_data` | Thống kê null, dòng trùng, distinct và giá trị phổ biến trên mẫu tối đa 100.000 dòng đầu. | `session_id`; tùy chọn `max_rows` |
| `read_text_file` | Đọc file text UTF-8 (bao gồm Markdown). | `file_path` |
| `write_text_file` | Tạo hoặc ghi đè file text UTF-8. | `file_path`, `content` |
| `append_text_file` | Nối nguyên văn vào file text; tạo file nếu chưa có. | `file_path`, `content` |
| `get_markdown_outline` | Liệt kê heading Markdown, cấp và số dòng. | `file_path` |
| `read_markdown_section` | Đọc nội dung dưới heading đến heading cùng cấp/cấp cao hơn tiếp theo. | `file_path`, `heading`; tùy chọn `occurrence` nếu trùng tiêu đề |
| `check_markdown_links` | Kiểm tra link inline tương đối trong file hoặc thư mục Markdown. | `file_path` |
| `get_markdown_links` | Liệt kê link inline cùng file nguồn và số dòng. | `file_path` |
| `validate_markdown_headings` | Báo heading trùng, nhiều H1 và nhảy cấp kèm số dòng. | `file_path` |
| `generate_markdown_toc` | Tạo mục lục Markdown từ heading, không sửa file nguồn. | `file_path` |
| `validate_markdown_images` | Báo ảnh thiếu alt text hoặc đường dẫn ảnh tương đối bị thiếu. | `file_path` |
| `extract_markdown_tables` | Trích xuất bảng pipe thành headers và rows. | `file_path` |
| `get_markdown_references` | Liệt kê định nghĩa link tham chiếu và tham chiếu chưa khai báo. | `file_path` |
| `search_markdown` | Tìm chuỗi literal trong file/thư mục Markdown; mặc định không phân biệt hoa thường. | `file_path`, `query`; tùy chọn `case_sensitive`, `max_results` |
| `list_files` | Liệt kê file trong thư mục, có glob tên file và chế độ đệ quy. | `directory`; tùy chọn `recursive`, `pattern`, `max_results` |
| `read_file_lines` | Đọc khoảng dòng UTF-8 có giới hạn. | `file_path`; tùy chọn `start_line`, `line_count` |
| `apply_file_patch` | Preview hoặc áp dụng một thay thế văn bản duy nhất; mặc định chỉ preview. | `file_path`, `expected_text`, `replacement_text`; tùy chọn `dry_run` |
| `search_files` | Tìm regex trên file hoặc thư mục, đệ quy mặc định; bỏ qua binary và file vượt giới hạn. | `path`, `pattern`; tùy chọn `recursive`, `case_sensitive`, `max_results` |
| `diff_files` | So sánh hai file UTF-8 bằng unified diff; giới hạn kích thước và số dòng. | `left_path`, `right_path` |
| `get_file_info` | Xem metadata file thường; tùy chọn tính hash BLAKE3 trong giới hạn kích thước. | `file_path`; tùy chọn `include_hash` |
| `create_directory` | Tạo thư mục; mặc định tạo cả thư mục cha và an toàn khi thư mục đã tồn tại. | `directory`; tùy chọn `recursive` |
| `copy_file` | Copy file thường theo cách atomic; mặc định không ghi đè đích. | `source_path`, `destination_path`; tùy chọn `overwrite` |
| `move_file` | Di chuyển file thường và từ chối ghi đè file đích. | `source_path`, `destination_path` |
| `delete_file` | Preview hoặc xóa file thường; mặc định chỉ preview. | `file_path`; tùy chọn `dry_run` |
| `read_file_bytes` | Đọc đoạn byte tối đa 1 MiB từ file thường và trả dữ liệu hex. | `file_path`; tùy chọn `offset`, `byte_count` |
| `find_files_by_content` | Tìm file có dòng khớp regex; mỗi file xuất hiện một lần. | `path`, `pattern`; tùy chọn `recursive`, `case_sensitive`, `max_results` |
| `batch_read_files` | Đọc tối đa 50 file UTF-8 trong một lần gọi, theo trần dung lượng tổng. | `file_paths` |
| `batch_apply_patches` | Preview hoặc áp dụng tối đa 50 patch trên các file khác nhau; mặc định preview. | `patches`; tùy chọn `dry_run` |
| `get_directory_tree` | Liệt kê cây thư mục có giới hạn độ sâu và số mục; không theo symlink. | `directory`; tùy chọn `max_depth`, `max_entries` |
| `archive_files` | Preview hoặc tạo/giải nén ZIP có giới hạn dung lượng; từ chối path traversal và symlink. | `operation`, `archive_path`; tùy `source_paths` khi tạo, `destination_directory` khi giải nén; tùy chọn `dry_run`, `overwrite` |
| `inspect_archive` | Kiểm tra cấu trúc ZIP và nhận diện gói XLSX/DOCX/PPTX/PBIX phổ biến. | `archive_path` |
| `list_archive_entries` | Liệt kê entry cùng kích thước nén/giải nén và CRC. | `archive_path` |
| `extract_archive` | Preview hoặc giải nén toàn bộ với kiểm tra path traversal, symlink và giới hạn dung lượng. | `archive_path`, `destination_directory`; tùy chọn `dry_run` |
| `extract_archive_entry` | Giải nén một entry hợp lệ theo cách atomic. | `archive_path`, `entry_path`, `destination_path`; tùy chọn `overwrite` |
| `read_archive_entry` | Đọc entry dạng UTF-8 hoặc hex, tối đa 4 MiB. | `archive_path`, `entry_path`; tùy chọn `max_bytes` |
| `replace_archive_entry` | Preview hoặc thay nội dung một entry rồi đóng gói lại archive. | `archive_path`, `entry_path`, `content`; tùy chọn `encoding` (`utf-8`/`hex`), `dry_run` |
| `pack_archive` | Preview hoặc đóng gói thư mục, giữ đường dẫn tương đối trong archive. | `source_directory`, `archive_path`; tùy chọn `recursive`, `dry_run`, `overwrite` |
| `compare_archives` | So sánh entry thêm, xóa hoặc thay đổi dựa trên kích thước và CRC. | `left_path`, `right_path` |
| `replace_markdown_section` | Thay phần thân dưới heading, giữ nguyên heading và nội dung khác. | `file_path`, `heading`, `content`; tùy chọn `occurrence` nếu trùng tiêu đề |
| `read_json` | Đọc JSON, có thể chọn subtree bằng JSON Pointer. | `file_path`; tùy chọn `pointer` |
| `query_json` | Truy vấn JSON bằng JSON Pointer hoặc JSONPath. | `file_path`, `query`; tùy chọn `query_type`, `max_results` |
| `patch_json` | Áp dụng JSON Patch RFC 6902; mặc định chỉ preview. | `file_path`, `operations` (`op`, `path`, tùy chọn `from`, `value`); tùy chọn `dry_run` |
| `validate_json` | Kiểm tra cú pháp JSON và báo dòng/cột lỗi. | `file_path` |
| `format_json` | Pretty print hoặc compact JSON; mặc định chỉ preview. | `file_path`; tùy chọn `indent`, `sort_keys`, `dry_run` |
| `diff_json` | So sánh cấu trúc hai file JSON theo JSON Pointer. | `left_path`, `right_path`; tùy chọn `max_differences` |
| `read_xml` | Đọc XML thành cây element, có thể chọn bằng selector. | `file_path`; tùy chọn `path`, `max_depth` |
| `patch_xml` | Sửa XML theo selector; mặc định chỉ preview. | `file_path`, `operations` (`op`, `path`, tùy chọn `name`, `value`, `index`, `all`); tùy chọn `dry_run` |
| `load_csv` | Đọc CSV từ file vào session. | `file_path`; tùy chọn `delimiter`, `encoding`, `session_id` |
| `load_csv_from_content` | Đọc CSV từ chuỗi nội dung. | `content`; tùy chọn `delimiter`, `has_header`, `session_id` |
| `load_csv_from_url` | Tải CSV từ URL có giới hạn dung lượng. | `url`; tùy chọn `delimiter`, `session_id` |
| `get_session_info` | Xem kích thước, tên cột và trạng thái undo/redo. | `session_id` |
| `list_sessions` | Liệt kê session đang mở. | Không có |
| `close_session` | Đóng và dọn session. | `session_id` |
| `filter_rows` | Lọc hàng theo nhiều điều kiện kết hợp `and` hoặc `or`. | `session_id`, `conditions` (`column`, `operator`, `value`); tùy chọn `mode` |
| `sort_data` | Sắp xếp theo một hoặc nhiều cột. | `session_id`, `columns` (`column`, `ascending`) |
| `select_columns` | Chỉ giữ lại các cột được chọn. | `session_id`, `columns` |
| `rename_columns` | Đổi tên cột theo mapping tên cũ sang tên mới. | `session_id`, `mapping` |
| `remove_columns` | Xóa các cột được chỉ định. | `session_id`, `columns` |
| `add_column` | Thêm cột mới bằng giá trị cố định hoặc công thức. | `session_id`, `name`; một trong `value` hoặc `formula` |
| `group_by_aggregate` | Gom nhóm và tính tổng hợp (`count`, `sum`, `mean`, `min`, `max`). | `session_id`, `group_by`, `aggregations` |
| `change_column_type` | Chuyển kiểu dữ liệu cột. | `session_id`, `column`, `dtype`; tùy chọn `errors` (`coerce`, `raise`, `ignore`) |
| `fill_missing_values` | Xử lý giá trị thiếu: bỏ hàng, điền giá trị, forward/backward, mean, median hoặc mode. | `session_id`; tùy chọn `strategy`, `value`, `columns` |
| `remove_duplicates` | Xóa hàng trùng lặp; có thể giới hạn theo tập cột. | `session_id`; tùy chọn `subset`, `keep` (`first`, `last`, `none`) |
| `update_column` | Thay thế, trích xuất, tách, trim, đổi chữ hoa/thường hoặc điền giá trị cột. | `session_id`, `column`, `operation`; tùy chọn `value`, `pattern`, `replacement` |
| `undo` | Hoàn tác thao tác gần nhất. | `session_id` |
| `redo` | Làm lại thao tác vừa hoàn tác. | `session_id` |
| `get_history` | Xem lịch sử revision của session. | `session_id` |
| `restore_to_operation` | Khôi phục session về revision sau một operation cụ thể. | `session_id`, `operation_id` |
| `clear_history` | Xóa lịch sử undo/redo nhưng giữ dữ liệu hiện tại. | `session_id` |
| `export_history` | Xuất lịch sử thao tác ra JSON hoặc CSV. | `session_id`, `file_path`; tùy chọn `format` |
| `save_csv` | Ghi session ra CSV; mặc định ghi đè file nguồn. | `session_id`; tùy chọn `file_path` |
| `export_csv` | Xuất session sang CSV, TSV, JSON, Excel, Parquet hoặc HTML. | `session_id`, `file_path`; tùy chọn `format`, `delimiter` |
| `configure_auto_save` | Bật/tắt và cấu hình autosave (`after_operation`, `periodic`, `hybrid`; chiến lược `overwrite`, `backup`, `versioned`, `custom`). | `session_id`, `enabled`; tùy chọn `mode`, `strategy`, `interval_seconds`, `max_backups`, `backup_dir`, `custom_path` |
| `get_auto_save_status` | Xem cấu hình và trạng thái autosave. | `session_id` |
| `disable_auto_save` | Tắt autosave và dừng timer của session. | `session_id` |
| `trigger_manual_save` | Kích hoạt lưu thủ công theo cấu hình autosave. | `session_id` |

Với `filter_rows`, các toán tử gồm `==`, `!=`, `>`, `<`, `>=`, `<=`, `contains`, `starts_with`, `ends_with`, `in`, `not_in`, `is_null`, `not_null`. Với `add_column`, công thức phải theo grammar được hỗ trợ của server.

Nhóm structured giữ thứ tự key của JSON. `query_json` hỗ trợ subset JSONPath gồm `$`, `.key`, `['key']`, `[n]`, `[*]`, `..key` và `..*`. `patch_json` theo RFC 6902 với `add`, `remove`, `replace`, `move`, `copy`, `test`. Selector XML dạng `/root/item[2]` là tuyệt đối, `//item` tìm mọi descendant, chỉ số bắt đầu từ 1; một operation phải khớp đúng một element trừ khi đặt `all=true`. `set_text` thay toàn bộ nội dung con của element, còn `insert_child.index` là vị trí 0-based. `patch_json`, `format_json` và `patch_xml` mặc định `dry_run=true` nên không ghi file cho tới khi truyền `false`.

### Structured JSON/XML tools

Các tool này thao tác trực tiếp trên `file_path`, không cần session, phù hợp với Report/Layout JSON hoặc XML lồng sâu.

Đọc subtree bằng JSON Pointer:

```json
{"file_path": "Report/Layout.json", "pointer": "/Report/Layout"}
```

Truy vấn bằng JSONPath hoặc JSON Pointer:

```json
{"file_path": "Report/Layout.json", "query": "$..items[*].name", "max_results": 50}
```

Sửa JSON theo RFC 6902; nếu một operation lỗi thì không có thay đổi nào được ghi:

```json
{
  "file_path": "Report/Layout.json",
  "operations": [
    {"op": "replace", "path": "/Report/Layout/rows", "value": 3},
    {"op": "add", "path": "/Report/Layout/items/-", "value": {"id": 4}}
  ],
  "dry_run": false
}
```

Đọc và sửa XML bằng selector:

```json
{"file_path": "Report/Layout.xml", "path": "//Item", "max_depth": 16}
```

```json
{
  "file_path": "Report/Layout.xml",
  "operations": [
    {"op": "set_attribute", "path": "/Report/Layout", "name": "name", "value": "compact"},
    {"op": "set_text", "path": "/Report/Layout/Item[2]", "value": "Updated"}
  ],
  "dry_run": false
}
```

`format_json` nhận `indent` (0 = compact, mặc định 2) và `sort_keys`. `diff_json` trả `differences` dạng `{path, kind, left, right}` với `kind` là `added`, `removed` hoặc `changed`.

### PBIX package and Report Layout tools

PBIX tools work on an in-memory package session. `load_pbix` returns its `session_id`; `get_pbix_info`, `read_pbix_component`, `validate_pbix`, `extract_pbix`, `patch_pbix_component`, `save_pbix` and `close_pbix` use that session. The DataModel remains opaque. Report Layout tools target the legacy UTF-16LE `Report/Layout` component; PBIR packages stored under `Report/definition` are not supported by these layout operations.

The Report Layout tools include `list_report_pages`, `get_report_page`, `rename_report_page`, `reorder_report_pages`, `duplicate_report_page`, `delete_report_page`, `list_report_visuals`, `get_visual_info`, `get_visual_fields`, `get_visual_position`, `set_visual_position`, `resize_visual`, `create_visual`, `delete_visual`, `duplicate_visual`, `copy_visual_to_page`, `change_visual_type`, `set_visual_fields`, `set_visual_sort`, `set_visual_visibility`, `set_visual_z_order`, `group_visuals`, `ungroup_visuals`, `lock_visuals`, `update_visual_title`, `update_visual_properties`, `get_report_filters`, `update_report_filters`, `get_report_theme`, `set_report_theme`, `list_report_bookmarks`, and `get_report_dependencies`. Mutations default to `dry_run=true`; pass `dry_run=false` to update the in-memory package. Use `save_pbix` to write the edited package to a new PBIX path. Group and lock tools return an unsupported-schema error when the loaded layout has no recognized group or lock fields.

Worksheet protection chỉ chặn thao tác chỉnh sửa trong Excel, không mã hóa dữ liệu. Khi mở workbook hiện có, protection metadata được báo là `unknown`; `unprotect_sheet` chỉ xử lý protection đã đặt trong session này.

## Build and run

```sh
cargo build --release
./target/release/file-tools --transport stdio --log-level info
```

**CLI**

| Flag | Values | Default |
| --- | --- | --- |
| `--command` | `serve` / `bench` | `serve` |
| `--transport` | `stdio` / `http` | `stdio` |
| `--host` | loopback only | `127.0.0.1` |
| `--port` | port number | `8000` |
| `--log-level` | log level | `info` |

## Connect to Codex and Claude

Build the server first from the repository root:

```sh
cargo build --release
```

Use the absolute path to the built executable in each client configuration. Replace `/absolute/path/to/file-tools` below with this repository's path.

### Codex

Add the server to Codex:

```sh
codex mcp add file-tools -- /Users/thienlvc/Documents/mcp/file-tools/target/release/file-tools --transport stdio
```

Alternatively, add this entry to `~/.codex/config.toml`:

```toml
[mcp_servers.file-tools]
command = "/absolute/path/to/file-tools/target/release/file-tools"
args = ["--transport", "stdio"]
```

Restart Codex or start a new session after changing the configuration.

### Claude Code

From the repository root, register the server for this project:

```sh
claude mcp add --transport stdio file-tools -- /absolute/path/to/file-tools/target/release/file-tools --transport stdio
```

To register it in the project's `.mcp.json` manually, use:

```json
{
  "mcpServers": {
    "file-tools": {
      "command": "/absolute/path/to/file-tools/target/release/file-tools",
      "args": ["--transport", "stdio"]
    }
  }
}
```

Claude Code may ask you to approve the project MCP server the first time it starts. To use the server in Claude Desktop instead, add the same `mcpServers` entry to Claude Desktop's `claude_desktop_config.json` and restart Claude Desktop.

The server communicates over stdio; keep stdout reserved for MCP messages. Diagnostics are written to stderr. The default runtime limits can be changed with `CSV_MAX_FILE_SIZE`, `CSV_SESSION_TIMEOUT`, and `CSV_MAX_SESSIONS` in the client environment.

## Runtime configuration

Read once at startup. An invalid value makes the process exit non-zero and prints the variable name to stderr **before** accepting MCP.

| Variable | Default | Meaning |
| --- | --- | --- |
| `CSV_MAX_FILE_SIZE` | `1024` (MiB) | Max CSV bytes fed to the parser |
| `CSV_SESSION_TIMEOUT` | `60` (minutes) | Idle session TTL |
| `CSV_MAX_SESSIONS` | `100` | Concurrent sessions |

## CSV benchmark

**Environment:** macOS arm64 (Apple M5, 24 GB) · Python 3.11.18 · Polars 2.2.0 · pandas 3.1.0.

**Method:** 3 warm-up runs + 10 measured runs per configuration; tables report the median (ms). All runs valid (0 invalid runs).

**Fixtures** (fixed seed, 9 columns):

| Size | Rows |
| --- | ---: |
| 10 MB | 126,330 |
| 100 MB | 1,249,240 |
| 500 MB | 6,193,486 |

### Reading the results correctly

There are **four** configurations, not two:

| Configuration | What it is | Measured via |
| --- | --- | --- |
| `rust_engine` | Rust engine called directly, no MCP | in-process |
| `rust` | Full Rust binary over MCP stdio | stdio |
| `python_polars` | Python + Polars prototype | in-process |
| `python_pandas` | Functionally equivalent pandas baseline (correctness-patched) | in-process or stdio |

**At the pure engine layer, Rust is slower than Python + Polars on `load` and `save`** — both use Polars, but the Python read/write path is faster, and Rust pays an extra BLAKE3 fingerprint cost (~240 ms at 500 MB). This is why the engine table below makes Rust look slower.

**But the overall picture is different:** against the pandas baseline (the valid control for the port decision), Rust is much faster; and Rust's peak RSS is lower than both pandas and Polars.

### Direct engine, 500 MB (Rust engine vs Python + Polars)

| Operation | Autosave | Rust engine | Python + Polars |
| --- | --- | ---: | ---: |
| Load | Off | 772 | 453 |
| Filter | Off | 16 | 14 |
| Save | Off | 207 | 178 |
| Filter | On | 304 | 518 |
| Save | On | 207 | 175 |

Direct engine benchmark, excluding MCP overhead. `save` measures the full write path, including fingerprint and file sync.

Artifact: [`phase-1-benchmark-2026-12-03T115325810463000.json`](benchmarks/results/phase-1-benchmark-2026-12-03T115325810463000.json)

### Four configurations, 100/500 MB

**Full flow** `load → filter → add → undo → redo → save → sort → group_by` (sum of per-operation medians, ms):

| Size | Autosave | Rust MCP | Python + pandas | Python + Polars | Rust engine |
| --- | --- | ---: | ---: | ---: | ---: |
| 100 MB | Off | 228 | 1396 | 168 | 254 |
| 100 MB | On | 581 | 6405 | 548 | 573 |
| 500 MB | Off | 1118 | 7128 | 916 | 1263 |
| 500 MB | On | 2480 | 31758 | 2843 | 2715 |

**Peak RSS** (MB):

| Size | Autosave | Rust MCP | Python + pandas | Python + Polars | Rust engine |
| --- | --- | ---: | ---: | ---: | ---: |
| 100 MB | Off | 417 | 687 | 635 | 447 |
| 100 MB | On | 417 | 686 | 661 | 448 |
| 500 MB | Off | 1834 | 2517 | 2190 | 1910 |
| 500 MB | On | 1835 | 2476 | 2190 | 1925 |

> `rust_engine` RSS is not directly comparable to the other three: the engine bench runs all 10 iterations in a single process, so the allocator retains freed memory; MCP spawns a fresh process per iteration. Python (polars/pandas) also runs all 13 iterations in one process, so its RSS is a peak accumulated across runs — this tends to push Python RSS higher than Rust MCP.

### Sort and group (500 MB)

Multi-column sort (`category` asc, `amount` desc) and group by `category` with count/sum/mean, on the filtered table (2.59M rows, 5 groups). Sort was optimized: switching `sort_data` from eager `DataFrame::sort` (which clones the whole frame) to lazy cut engine sort from 1168 ms to 256 ms (4.6×). Numbers below are from the current artifact, 10 runs:

| Operation | Rust MCP | Rust engine | Python + Polars | Before optimization (engine) |
| --- | ---: | ---: | ---: | ---: |
| sort | 272 | 256 | 261 | 1168 |
| group_by | 11 | 8 | 11 | 12 |

**Group is fast when autosave is off** (< 50 ms even at 500 MB; with autosave on it rises to 53–175 ms because each operation rewrites the whole file). **Sort after optimization is on par with Polars Python** (256 ms engine vs 261 ms Polars Python at 500 MB) — the earlier 4.7× gap was an API-usage issue (eager clone), not a language difference.

### Continuous edit/undo/redo/save flow over stdio

A single `load → filter → add_column → undo → redo → save` flow over MCP stdio, measuring total wall-clock (including every transport round-trip). Both Rust and pandas are measured over stdio:

| Size | Autosave | Rust | Python + pandas | Latency reduction |
| --- | --- | ---: | ---: | ---: |
| 100 MB | Off | 179 | 1307 | **86.3%** |
| 100 MB | On | 432 | 5023 | **91.4%** |
| 500 MB | Off | 805 | 6651 | **87.9%** |
| 500 MB | On | 1859 | 25540 | **92.7%** |

### Startup to MCP `initialize`

| Configuration | median | min | max |
| --- | ---: | ---: | ---: |
| Rust | 6.40 ms | 6.05 | 8.01 |
| Python + pandas (patched) | 785.55 ms | 765.60 | 904.05 |

### Multiple independent sessions (100 MB)

Each session loads its own copy, then runs `load → filter → add_column → undo → redo → save`. `shared` = one process with N concurrent sessions; `processes` = N separate processes. Both modes include load, and loads run concurrently. 5 runs, 0 invalid:

| Mode | N | median | throughput | peak RSS |
| --- | ---: | ---: | ---: | ---: |
| shared | 1 | 182 ms | 5.5 sess/s | 330 MB |
| shared | 2 | 349 ms | 5.7 sess/s | 632 MB |
| shared | 4 | 494 ms | 8.1 sess/s | 1229 MB |
| shared | 8 | 1060 ms | 7.6 sess/s | 2347 MB |
| processes | 1 | 188 ms | 5.3 sess/s | 330 MB |
| processes | 2 | 241 ms | 8.3 sess/s | 659 MB |
| processes | 4 | 456 ms | 8.8 sess/s | 1328 MB |
| processes | 8 | 844 ms | 9.5 sess/s | 2645 MB |

**At N=1 the two models are on par** (182 vs 188 ms), confirming the same workload. At larger N, `processes` scales better than `shared` (9.5 vs 7.6 sess/s at N=8): `shared` saturates around 8 sess/s because one process competes for CPU/allocator internally — `CsvService::commit` holds the session's write lock while running the Polars transform directly in the async task (no `spawn_blocking`), and Polars uses its own thread pool. `processes` gets OS-level parallelism. Improving this belongs to Phase 2.

### Phase 1 decision gate

| Threshold | Requirement | Result |
| --- | --- | --- |
| vs equivalent pandas | Latency reduction ≥50% **or** RSS ≥40% in each 100/500 MB case, autosave on/off | ✅ continuous flow cuts latency 86–93%; RSS down 26–39% |
| vs Python + Polars | Latency reduction **or** RSS ≥20% in ≥1 main 100/500 MB case | ✅ at 100 MB (RSS down 34–37%); ❌ at 500 MB (RSS down 16%) |

**In short:** Rust clearly beats the pandas baseline on latency and RSS. Against Python + Polars it beats on RSS at 100 MB (34–37%) but not at 500 MB (16%); it only loses to Polars on latency at the pure engine layer.

Details and limitations in the [performance report](docs/benchmarks/phase-1-performance.md).

## Reproducing the benchmark

```sh
cargo build --release

# Four configurations, 10/100/500 MB (needs the csv-editor checkout for the pandas baseline)
PYTHONPATH=benchmarks/.deps python3.11 benchmarks/run.py \
  --sizes 10 100 500 --runs 10 --warmup 3

# Rust engine vs Polars only
PYTHONPATH=benchmarks/.deps python3.11 benchmarks/run.py \
  --sizes 500 --runs 10 --warmup 3 --configs rust_engine python_polars

# Startup and continuous flow over stdio
PYTHONPATH=benchmarks/.deps python3.11 benchmarks/startup.py --runs 10
PYTHONPATH=benchmarks/.deps python3.11 benchmarks/flow.py --sizes 100 500 --runs 10 --warmup 3

# Multiple independent sessions
PYTHONPATH=benchmarks/.deps python3.11 benchmarks/multi_session.py \
  --size 100 --sessions 1 2 4 8 --runs 5 --warmup 2
```

Results depend on machine and cache state. Full artifacts (RSS, min/max, provenance) live in [`benchmarks/results/`](benchmarks/results/); the checksum ledger is in the [artifact archive](docs/benchmarks/phase-1-artifact-archive.md).

## Tests

```sh
cargo test --release
```

Bao gồm unit tests, auto-save, CSV flow, MCP transport và structured JSON/XML integration tests.
