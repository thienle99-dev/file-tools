# File Tools

CSV, Excel, text and structured JSON/XML tools written in **Rust + Polars**, exposed over **MCP** (stdio/HTTP).

> Full docs: [`docs/README.md`](docs/README.md) · Performance report: [`docs/benchmarks/phase-1-performance.md`](docs/benchmarks/phase-1-performance.md)
>
> Generated full tool catalog: [`docs/tool-catalog.md`](docs/tool-catalog.md).

## Table of contents

- [Features](#features)
- [Tác dụng thực tế](#tác-dụng-thực-tế)
- [Build and run](#build-and-run)
- [Install and connect MCP clients](#install-and-connect-mcp-clients)
- [Runtime configuration](#runtime-configuration)
- [CSV benchmark](#csv-benchmark)
- [Reproducing the benchmark](#reproducing-the-benchmark)
- [Tests](#tests)

## Features

- **55 CSV tools** for loading, inspecting, transforming, tracking, and saving CSV sessions.
- **42 Excel workbook and worksheet tools** for multi-sheet loading, editing, saving, export, cloning, and comparison.
- **38 text, Markdown, filesystem, and archive tools** for text I/O, navigation, search, patching, file management, archives, tables, and document checks.
- **8 structured JSON/XML tools** for pointer/JSONPath reads, RFC 6902 patches, validation, formatting, structural diffs, and selector-based XML edits.
- **8 PBIX package tools** for loading, inspecting, validating, extracting, patching, saving, and closing a PBIX session.
- **81 Power BI Report Layout tools** for pages, visuals, fields, filters, themes, bookmarks, dependencies, layout templates, and report audits in legacy `Report/Layout` packages.
- **2 server tools** for health and capability checks.
- **History**: snapshot after every operation, undo/redo moves exactly one step.
- **Auto-save**: off by default; supports after-operation / periodic / hybrid × overwrite / backup / versioned / custom.
- **Atomic writes**: shared write coordinator — per-target owner, BLAKE3 fingerprint, temp + fsync + replace, external-modification detection.

## Tác dụng thực tế

Các tool gom những bước thường làm thủ công thành thao tác có thể lặp lại qua MCP. Lợi ích chính là giảm thời gian chuyển giữa ứng dụng và giảm lỗi do sửa nhầm vùng, bỏ sót tham chiếu hoặc áp dụng thiết lập không đồng nhất. Kết quả vẫn cần được đối chiếu với quy tắc nghiệp vụ của báo cáo hoặc dữ liệu; tool không tự xác nhận ý nghĩa nghiệp vụ.

| Nhóm tool | Giúp tiết kiệm thời gian | Giúp giảm sai sót |
| --- | --- | --- |
| CSV | Xem trước, profile, thống kê, lọc, nhóm và biến đổi dữ liệu trong cùng session thay vì xuất qua nhiều công cụ. | Kiểm tra schema/chất lượng, giữ kiểu dữ liệu, xem lịch sử và undo/redo để rà lại thay đổi. |
| Excel | Đọc/ghi vùng ô, cập nhật công thức, định dạng và cấu trúc hàng/cột theo batch; so sánh hai workbook. | Kiểm tra công thức và dependency, giới hạn vùng thao tác, phát hiện khác biệt giữa workbook trước khi lưu. |
| Power BI Report Layout | Tạo hoặc sắp xếp nhiều visual/page, áp dụng format/filter hàng loạt, tìm và thay field trên nhiều visual. | Preview các thao tác chỉnh sửa, kiểm tra tràn/chồng lấn, tham chiếu lỗi, accessibility heuristic và tính nhất quán thiết kế. |
| PBIX package | Đọc metadata và component cần thiết, kiểm tra package, trích xuất hoặc cập nhật component văn bản được hỗ trợ. | Validate cấu trúc package và giới hạn rõ các component được patch; `DataModel` vẫn opaque và không được chỉnh sửa bằng các tool này. |
| JSON/XML | Truy vấn subtree, tìm khác biệt cấu trúc và áp dụng JSON Patch/XML edits mà không phải viết script riêng. | Validate trước khi ghi; thao tác patch có preview và lỗi ở một operation sẽ không ghi một phần. |
| Text, Markdown, filesystem và archive | Tìm nội dung, đọc nhiều file, sửa hàng loạt, kiểm tra link và đóng gói ZIP theo một yêu cầu. | Exact-match patch có preview, ghi file atomic, và kiểm tra đường dẫn archive để tránh áp dụng nhầm hoặc trích xuất ra ngoài thư mục đích. |

### Quy trình mẫu

- **Rà CSV trước khi xuất:** nạp dữ liệu → `profile_data`/`check_data_quality` → biến đổi → `preview_data` → lưu hoặc export.
- **Cập nhật workbook:** `compare_workbooks` → sửa vùng hoặc công thức → `validate_formulas`/`get_formula_dependencies` → lưu XLSX.
- **Rà report Power BI:** nạp PBIX → liệt kê page/visual → tìm tham chiếu field → preview batch edit → `validate_report_layout` và `render_report_wireframe` → lưu PBIX.

Các thao tác ghi có hỗ trợ preview nên được xem lại trước khi áp dụng (`dry_run=false`); nhóm tool cụ thể có thể khác nhau. Xem [tool catalog đầy đủ](docs/tool-catalog.md) để biết schema, giới hạn và hành vi của từng tool.

## MCP tools

By default, `tools/list` exposes only `search_tools`, `get_tool_schema`, and `execute_tool` to reduce the initial schema payload. Search accepts the groups `csv`, `excel`, `pbix`, `report_layout`, `json_xml`, `markdown`, `filesystem`, `archive`, and `server`; its result limit defaults to 5 and is capped at 10. Use `--tool-mode full` to expose the complete legacy catalog for debugging and backward compatibility.

### Streamable HTTP

The server supports MCP Streamable HTTP at `/mcp`. It binds to loopback only and rejects requests that include an `Origin` header, preventing browser pages from invoking local file tools. Native MCP clients that omit `Origin` are accepted.

```sh
file-tools --transport http --host 127.0.0.1 --port 8000
```


```json
{"name":"search_tools","arguments":{"query":"read spreadsheet","group":"excel","include_schema":true}}
```

Use `get_tool_schema` for the full original input schema, and `execute_tool` with a registered tool name and its original arguments to call its existing handler. Dispatcher calls preserve the handler's defaults and validation. Meta-tools cannot dispatch themselves.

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

The Report Layout tools include `list_report_pages`, `get_report_page`, `resize_report_page`, `set_page_background`, `snap_visuals_to_grid`, `equalize_visual_sizes`, `set_visual_spacing`, `fit_visuals_to_page`, `create_layout_template`, `apply_layout_template`, `validate_report_layout`, `render_report_wireframe`, `rename_report_page`, `reorder_report_pages`, `duplicate_report_page`, `delete_report_page`, `list_report_visuals`, `get_visual_info`, `get_visual_fields`, `get_visual_position`, `set_visual_position`, `resize_visual`, `create_visual`, `delete_visual`, `duplicate_visual`, `copy_visual_to_page`, `change_visual_type`, `set_visual_fields`, `set_visual_sort`, `set_visual_visibility`, `set_visual_z_order`, `group_visuals`, `ungroup_visuals`, `lock_visuals`, `update_visual_title`, `update_visual_properties`, `get_visual_format`, `set_visual_format`, `copy_visual_format`, `reset_visual_format`, `set_visual_colors`, `set_visual_background`, `set_visual_border`, `set_visual_labels`, `set_visual_axes`, `set_visual_legend`, `set_visual_tooltip`, `batch_format_visuals`, `get_report_filters`, `update_report_filters`, `get_report_theme`, `set_report_theme`, `list_report_bookmarks`, and `get_report_dependencies`. `create_layout_template` returns portable JSON which `apply_layout_template` accepts; the caller can store the returned value. `validate_report_layout` reports invalid geometry, canvas overflow and overlaps. `render_report_wireframe` returns an SVG string. Formatting setters accept Power BI legacy `singleVisual` property values and deep-merge them into the corresponding `objects` or `vcObjects` bucket; supported property shapes vary by visual type. Mutations default to `dry_run=true`; pass `dry_run=false` to update the in-memory package. Use `save_pbix` to write the edited package to a new PBIX path. Group and lock tools return an unsupported-schema error when the loaded layout has no recognized group or lock fields.

Filters & Interactions add `add_report_filter`, `remove_report_filter`, `set_page_filters`, `set_visual_filters`, `clear_filters`, `get_visual_interactions`, `set_visual_interactions`, `get_slicer_sync`, `set_slicer_sync`, and `set_drillthrough_fields`. Filters use compatible legacy filter arrays. Visual interaction overrides use page `visualInteractions` entries with `Default`, `DataFilter`, `HighlightFilter`, or `NoFilter`; slicer groups use `singleVisual.syncGroup`. Drillthrough requires complete filter and pod payloads, with matching filter names, parameters, and `boundSection`.

Report Refactoring adds `find_field_references`, `replace_field_references`, `replace_measure_references`, `rename_visuals_batch`, `find_duplicate_visuals`, `find_broken_references`, `find_orphan_resources`, `get_visual_dependencies`, `get_page_dependencies`, and `batch_report_operations`. Cross-table replacements use qualified entity/property names; broken-reference checks accept a caller-supplied tables/columns/measures schema. Orphan resources are candidates based on `Report/Layout` references. Batch operations allow ordered field/measure replacements and visual renames, and roll back the full update if any operation fails.

Power BI Report Builder adds `generate_dashboard`, `generate_report_page`, `recommend_visual_types`, `optimize_report_layout`, `apply_design_system`, `generate_mobile_layout`, `audit_report_accessibility`, `audit_report_design`, `export_report_template`, and `generate_report_from_template`. Page generation uses an existing legacy page as a structural seed and accepts complete visual-container templates. Mobile layouts are returned as portable JSON proposals; accessibility and design audits use heuristics over fields present in `Report/Layout`.

Worksheet protection chỉ chặn thao tác chỉnh sửa trong Excel, không mã hóa dữ liệu. Khi mở workbook hiện có, protection metadata được báo là `unknown`; `unprotect_sheet` chỉ xử lý protection đã đặt trong session này.

## Build and run

```sh
cargo build --release
./target/release/file-tools --transport stdio --log-level info
```

**CLI**

Generate the complete catalog from the same route registry used at runtime with `./target/release/file-tools --command catalog`; redirect its output to refresh `docs/tool-catalog.md`.

| Flag | Values | Default |
| --- | --- | --- |
| `--command` | `serve` / `bench` | `serve` |
| `--transport` | `stdio` / `http` | `stdio` |
| `--host` | loopback only | `127.0.0.1` |
| `--port` | port number | `8000` |
| `--log-level` | log level | `info` |

## Install and connect MCP clients

The server uses the MCP `stdio` transport for local clients. Install a binary or build it from source, then configure the client to launch that executable. Use an absolute path; paths below are examples and must be replaced with the path on your machine.

### Option 1: Download a release

[Release v0.1.0](https://github.com/thienle99-dev/file-tools/releases/tag/v0.1.0) currently provides a Linux x86_64 archive and SHA-256 file. macOS and Windows release binaries are not available yet; use the source build below on those systems.

On Linux x86_64, download and install the release binary:

```sh
mkdir -p "$HOME/.local/bin"
cd /tmp
curl -L "https://github.com/thienle99-dev/file-tools/releases/download/v0.1.0/file-tools-v0.1.0-x86_64-unknown-linux-gnu.tar.gz" -o file-tools-v0.1.0-x86_64-unknown-linux-gnu.tar.gz
curl -L "https://github.com/thienle99-dev/file-tools/releases/download/v0.1.0/file-tools-v0.1.0-x86_64-unknown-linux-gnu.tar.gz.sha256" -o file-tools-v0.1.0-x86_64-unknown-linux-gnu.tar.gz.sha256
sha256sum -c file-tools-v0.1.0-x86_64-unknown-linux-gnu.tar.gz.sha256
tar -xzf file-tools-v0.1.0-x86_64-unknown-linux-gnu.tar.gz -C /tmp
install -m 755 /tmp/file-tools "$HOME/.local/bin/file-tools"
```

The executable path is `$HOME/.local/bin/file-tools` on Linux. If your shell does not include `~/.local/bin` in `PATH`, use the full path in the client setup.

### Option 2: Build from source

Install Git and [rustup](https://rustup.rs/) for your OS, then run these commands. The repository pins Rust 1.99.1 in `rust-toolchain.toml`; rustup installs that toolchain automatically on the first Cargo command.

```sh
git clone https://github.com/thienle99-dev/file-tools.git
cd file-tools
cargo build --locked --release
```

The executable is `target/release/file-tools` on macOS/Linux and `target\release\file-tools.exe` on Windows. `rustup` reads the pinned toolchain from `rust-toolchain.toml` and installs it when needed.

### Codex

See the [Codex MCP guide](https://developers.openai.com/codex/mcp/) for other configuration options.

Codex CLI, its IDE extension, and the ChatGPT desktop app share the same MCP configuration. Add the server from a terminal, replacing the path with the executable you installed or built:

```sh
codex mcp add file-tools -- "/absolute/path/to/file-tools" --transport stdio
codex mcp list
```

On Windows, use the quoted full `.exe` path, for example `"C:\Users\you\file-tools\target\release\file-tools.exe"`. Alternatively, add this to `~/.codex/config.toml` (on Windows, escape backslashes in TOML or use a single-quoted literal path):

```toml
[mcp_servers.file-tools]
command = "/absolute/path/to/file-tools"
args = ["--transport", "stdio"]
```

Restart Codex or start a new session, then check the MCP list in Codex.

### Claude Code

See the [Claude Code MCP guide](https://code.claude.com/docs/en/mcp) for scopes and troubleshooting.

Add the server for your user so it is available in all projects:

```sh
claude mcp add --scope user --transport stdio file-tools -- "/absolute/path/to/file-tools" --transport stdio
claude mcp list
```

For a project-only server, run the command from the project directory and replace `--scope user` with `--scope project`. Claude Code may ask you to approve a project-scoped server the first time. You can also add a project server in the repository's `.mcp.json`:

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

On Windows, set `command` to the full `.exe` path and escape backslashes as `\\` in JSON.

### Cursor

See Cursor's [MCP setup guide](https://cursor.com/guides/coding-agent-mcp) for client settings and project/global configuration.

For all projects, create or edit `~/.cursor/mcp.json` (on Windows, `%USERPROFILE%\.cursor\mcp.json`). For one project, use `.cursor/mcp.json` in that project's root. Add:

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

On Windows, use a full path such as `"C:\Users\you\file-tools\target\release\file-tools.exe"`. Open Cursor Settings → MCP and confirm `file-tools` is connected; restart Cursor if it does not appear.

### OpenCode

See the [OpenCode MCP guide](https://opencode.ai/docs/mcp-servers/) for global configuration and server management.

Add a local server in the project's `opencode.json` or `opencode.jsonc` (or in your global OpenCode configuration to share it across projects):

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

For Windows, put the full `.exe` path as the first item in `command`, using JSON-escaped backslashes. Start OpenCode and run `opencode mcp list` to confirm the server is available.

The server keeps stdout reserved for MCP messages and writes diagnostics to stderr. Set `CSV_MAX_FILE_SIZE`, `CSV_SESSION_TIMEOUT`, or `CSV_MAX_SESSIONS` in the server process environment to change the default runtime limits.

## Runtime configuration

Read once at startup. An invalid value makes the process exit non-zero and prints the variable name to stderr **before** accepting MCP.

| Variable | Default | Meaning |
| --- | --- | --- |
| `CSV_MAX_FILE_SIZE` | `1024` (MiB) | Max CSV bytes fed to the parser |
| `CSV_SESSION_TIMEOUT` | `60` (minutes) | Idle session TTL |
| `CSV_MAX_SESSIONS` | `100` | Concurrent sessions |

## CSV benchmark

**Environment:** macOS arm64 (Apple M5, 24 GB) · Polars 2.2.0.

**Method:** 3 warm-up runs + 10 measured runs per configuration; tables report the median. All benchmark runs were valid.

**Fixtures** (fixed seed, 9 columns):

| Size | Rows |
| --- | ---: |
| 10 MB | 126,330 |
| 100 MB | 1,249,240 |
| 500 MB | 6,193,486 |

### Rust engine and MCP results

Full flow `load → filter → add → undo → redo → save → sort → group_by`, measured as the sum of per-operation medians (ms):

| Size | Autosave | Rust MCP | Rust engine |
| --- | --- | ---: | ---: |
| 100 MB | Off | 228 | 254 |
| 100 MB | On | 581 | 573 |
| 500 MB | Off | 1118 | 1263 |
| 500 MB | On | 2480 | 2715 |

Peak RSS (MB):

| Size | Autosave | Rust MCP | Rust engine |
| --- | --- | ---: | ---: |
| 100 MB | Off | 417 | 447 |
| 100 MB | On | 417 | 448 |
| 500 MB | Off | 1834 | 1910 |
| 500 MB | On | 1835 | 1925 |

The engine benchmark runs all iterations in one process, while each MCP iteration starts a fresh process. Treat RSS figures as measurements for those run modes.

### Sort and group (500 MB)

Multi-column sort (`category` ascending, `amount` descending) and group by `category` with count/sum/mean, on the filtered table (2.59M rows, 5 groups). Switching `sort_data` from eager `DataFrame::sort` to lazy sorting reduced the engine median from 1168 ms to 256 ms.

| Operation | Rust MCP | Rust engine | Before optimization (engine) |
| --- | ---: | ---: | ---: |
| sort | 272 ms | 256 ms | 1168 ms |
| group_by | 11 ms | 8 ms | 12 ms |

Group-by takes under 50 ms with autosave off, including at 500 MB. With autosave on, it takes 53–175 ms because each operation rewrites the file.

### Continuous edit flow over stdio

One `load → filter → add_column → undo → redo → save` flow over MCP stdio, including transport round-trips (ms):

| Size | Autosave | Median |
| --- | --- | ---: |
| 100 MB | Off | 179 |
| 100 MB | On | 432 |
| 500 MB | Off | 805 |
| 500 MB | On | 1859 |

### Startup to MCP `initialize`

| Configuration | Median | Min | Max |
| --- | ---: | ---: | ---: |
| Rust | 6.40 ms | 6.05 ms | 8.01 ms |

### Multiple independent sessions (100 MB)

Each session loads its own copy, then runs `load → filter → add_column → undo → redo → save`. `shared` uses one process with concurrent sessions; `processes` uses one process per session. Both modes include concurrent loads. Five runs were measured.

| Mode | Sessions | Median | Throughput | Peak RSS |
| --- | ---: | ---: | ---: | ---: |
| shared | 1 | 182 ms | 5.5 sess/s | 330 MB |
| shared | 2 | 349 ms | 5.7 sess/s | 632 MB |
| shared | 4 | 494 ms | 8.1 sess/s | 1229 MB |
| shared | 8 | 1060 ms | 7.6 sess/s | 2347 MB |
| processes | 1 | 188 ms | 5.3 sess/s | 330 MB |
| processes | 2 | 241 ms | 8.3 sess/s | 659 MB |
| processes | 4 | 456 ms | 8.8 sess/s | 1328 MB |
| processes | 8 | 844 ms | 9.5 sess/s | 2645 MB |

At eight sessions, separate processes reached 9.5 sessions/s and shared mode reached 7.6 sessions/s. Shared mode currently saturates around 8 sessions/s because `CsvService::commit` holds the session write lock while running the Polars transform in the async task, and Polars uses its own thread pool. Improving this belongs to Phase 2.

Details and limitations are in the [performance report](docs/benchmarks/phase-1-performance.md).

## Reproducing the benchmark

```sh
cargo build --release

# Rust MCP and engine configurations, 10/100/500 MB
python3 benchmarks/run.py \
  --sizes 10 100 500 --runs 10 --warmup 3 --configs rust rust_engine

# Startup and continuous flow over stdio
python3 benchmarks/startup.py --runs 10
python3 benchmarks/flow.py --sizes 100 500 --runs 10 --warmup 3

# Multiple independent sessions
python3 benchmarks/multi_session.py \
  --size 100 --sessions 1 2 4 8 --runs 5 --warmup 2
```

Results depend on machine and cache state. Full artifacts (RSS, min/max, provenance) live in [`benchmarks/results/`](benchmarks/results/); the checksum ledger is in the [artifact archive](docs/benchmarks/phase-1-artifact-archive.md).

## Tests

```sh
cargo test --release
```

Bao gồm unit tests, auto-save, CSV flow, MCP transport và structured JSON/XML integration tests.
