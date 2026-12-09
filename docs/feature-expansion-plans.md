# Kế hoạch mở rộng tính năng

Trạng thái: đã triển khai (2026-12-09). `compare_csv_sessions`, `load_data_file`, `join_sessions` và `pivot_table` đã có trong nhóm CSV.

Ba kế hoạch dưới đây mở rộng các khả năng CSV hiện có. Thứ tự đề xuất: đối chiếu dữ liệu, import định dạng bổ sung, rồi join/pivot.

Quy ước chung cho cả ba:

- Tên tool snake_case, đăng ký trong nhóm CSV (`tool_group` trả `csv`), schema sinh từ DTO `schemars`.
- Mọi tool trả `{success, ...}`; lỗi trả `{success: false, error, code}` với mã ổn định khai báo trong `src/error.rs::codes`.
- Thao tác chỉ đọc ghi đúng một audit entry qua `CsvService::record_audit`; không tạo revision, không cắt redo, không auto-save, không ghi file.
- Thao tác tạo bảng mới dùng đường `load` hiện có: parse trước, chỉ tạo session sau khi thành công (`session_after_parse`), đóng session mới nếu load lỗi.
- Trần kết quả trả lỗi rõ ràng thay vì cắt âm thầm, trừ khi response ghi rõ `truncated: true`.

## 1. Đối chiếu và đồng bộ bảng theo khóa

**Tool:** `compare_csv_sessions` — class **A** (audit `COMPARE`).

| Tham số | Mặc định | Ý nghĩa |
| --- | --- | --- |
| `left_session_id`, `right_session_id` | bắt buộc | Hai session nguồn, chỉ đọc |
| `keys` | bắt buộc | Cột khóa, phải có ở cả hai phía |
| `columns` | cột cùng tên | Cột so sánh giá trị |
| `max_examples` | 100 | Số ví dụ mỗi loại; trần 1000 |
| `create_diff_session` | false | Tạo session mới chứa bảng khác biệt |

- Trả `{only_left, only_right, changed, unchanged, duplicate_keys, missing_keys, examples:{only_left, only_right, changed}, truncated}`.
- Khóa null → `invalid_key`; khóa trùng ở một phía → `duplicate_key` kèm số dòng trùng, không tự gộp.
- Cột so sánh khác dtype giữa hai phía → so sánh theo chuỗi biểu diễn và ghi cảnh báo `dtype_mismatch` trong `warnings`.
- `create_diff_session: true` tạo session mới qua đường `load` (revision `load`, operation `compare_diff`), không sửa session nguồn; session mới tính vào `CSV_MAX_SESSIONS`.
- Tái sử dụng cách giới hạn kết quả của `compare_workbooks` (`max_cells` + `truncated`).
- Mã lỗi: `invalid_key`, `duplicate_key`, `key_not_found`, `empty_dataframe`.
- Test: khóa duy nhất/trùng, dòng thêm/xóa, null, cột chỉ một phía, dữ liệu giống nhau, vượt `max_examples`.

## 2. Import JSONL, TSV và Parquet thành CSV session

**Tool:** `load_data_file` — class **D** (revision `load`).

| Tham số | Mặc định | Ý nghĩa |
| --- | --- | --- |
| `file_path` | bắt buộc | Tệp nguồn |
| `format` | suy từ phần mở rộng | `csv`, `tsv`, `jsonl`, `parquet` |
| `delimiter` | `,` (csv) / `\t` (tsv) | Chỉ csv/tsv |
| `session_id` | tạo mới | Session đích |
| `encoding` | `utf-8` | Chỉ csv/tsv; hiện chỉ utf-8 được thực thi |

- Không suy đoán định dạng từ nội dung; phần mở rộng lạ và không có `format` → `unsupported_format`.
- TSV dùng chính reader CSV với separator `\t`; không cần reader mới.
- JSONL: mỗi dòng phải là JSON object phẳng. Giá trị object/array lồng → `unsupported_jsonl_value` (không stringify, giữ bảng tương thích). Dòng lỗi parse → `invalid_jsonl` kèm số dòng. Key không đồng nhất giữa các dòng: hợp các key, dòng thiếu nhận null.
- Parquet: dùng `ParquetReader` của Polars. Cột list/map/struct lồng → `unsupported_parquet_dtype`; timestamp/decimal giữ nguyên dtype.
- Áp dụng `CSV_MAX_FILE_SIZE` trước khi parse; vượt → `file_too_large`.
- Trả cùng shape `LoadResult` như `load_csv` (rows, columns, column_names, preview 5 dòng).
- Không gộp import Excel vào luồng này; Excel đã có feature riêng.
- Mã lỗi: `unsupported_format`, `invalid_jsonl`, `unsupported_jsonl_value`, `invalid_parquet`, `unsupported_parquet_dtype`, `file_too_large`, `io_error`.
- Test: file rỗng, JSONL lỗi, JSONL lồng, schema không đồng nhất, TSV delimiter/quote, Parquet hỏng, vượt giới hạn, preview/chỉnh sửa/lưu sau import.

## 3. Join và pivot cho CSV session

**Tool:** `join_sessions` — class **D** (session mới, revision `load` operation `join`).

| Tham số | Mặc định | Ý nghĩa |
| --- | --- | --- |
| `left_session_id`, `right_session_id` | bắt buộc | Nguồn, chỉ đọc |
| `how` | `inner` | `inner`, `left`, `full`, `semi`, `anti` |
| `left_on`, `right_on` | bắt buộc | Cặp cột khóa; số lượng phải bằng nhau |
| `suffix` | `_right` | Hậu tố cho cột trùng tên |
| `max_rows` | 1_000_000 | Trần kết quả; trần cứng 10_000_000 |

**Tool:** `pivot_table` — class **D** (session mới, revision `load` operation `pivot`).

| Tham số | Mặc định | Ý nghĩa |
| --- | --- | --- |
| `session_id` | bắt buộc | Nguồn, chỉ đọc |
| `index` | bắt buộc | Cột chỉ mục |
| `columns` | bắt buộc | Cột pivot |
| `values` | bắt buộc | Cột giá trị |
| `aggregation` | bắt buộc | `sum`, `mean`, `min`, `max`, `count`, `first`, `last` |
| `max_columns` | 1_000 | Trần số cột kết quả; trần cứng 10_000 |

- Kết quả tạo **session mới** qua đường `load`; session nguồn không đổi. Session mới có một revision `load`, không undo được bước join/pivot (bảng dẫn xuất); muốn thử lại thì gọi lại. Session mới tính vào `CSV_MAX_SESSIONS`, `file_path` rỗng, auto-save mặc định tắt.
- Vì sao không mutate session trái như `group_by_aggregate`: join/pivot phá dữ liệu nguồn và không hoàn tác được nếu session mới bị đóng; tạo session mới an toàn hơn và đúng ý "giữ nguyên session nguồn".
- Join many-to-many làm tăng dòng: trả `warnings` khi số dòng kết quả lớn hơn tổng hai phía; vượt `max_rows` → `result_too_large` (không cắt, vì cắt join là dữ liệu sai).
- Pivot: tổ hợp index×pivot trùng mà thiếu `aggregation` → `invalid_pivot`; vượt `max_columns` → `result_too_large`.
- Khóa null: giữ hành vi Polars (null không khớp null), ghi cảnh báo `null_keys`.
- Tái sử dụng `group_by_aggregate` hiện có cho phần tổng hợp, không tạo lại group-by.
- Mã lỗi: `invalid_join_type`, `invalid_pivot`, `key_not_found`, `result_too_large`, `duplicate_column_names`.
- Test: 5 kiểu join, khóa trùng/null, cột tên xung đột + suffix, tổ hợp pivot thiếu/trùng, dữ liệu rỗng, vượt trần.

## Giả định chung

- Các tính năng phục vụ người dùng MCP; caller chủ động cung cấp khóa và cấu hình phép biến đổi.
- So sánh và kết hợp không tự sửa session nguồn hoặc ghi đè file.
- Import tạo CSV session để tái sử dụng các tool hiện có.
- Dùng giới hạn đầu vào/kết quả hiện tại; chỉ bổ sung giới hạn khi cần để tránh kết quả quá lớn.

## Tài liệu cần cập nhật

- `docs/contracts/compatibility-matrix.md` §10: thêm `compare_csv_sessions` (A), `load_data_file`/`join_sessions`/`pivot_table` (D).
- `docs/contracts/behavior-contract.md`: mã lỗi mới và quy tắc trần kết quả.
- `README.md` và `docs/tool-catalog.md`: regenerate catalog sau khi thêm tool.
- `CHANGELOG.md`: mục cho từng nhóm khi hoàn tất.
