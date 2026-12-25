# Phase 5 — Bảo toàn dữ liệu, tài nguyên và tìm kiếm tool

[Roadmap và nghiệm thu chung](../roadmap.md) · Đang thực hiện · P0 · Phụ thuộc Phase 4

Trạng thái: **hoàn tất (2026-12-25)**. Cả 7 mục đã triển khai: quản lý tài nguyên, dự báo kích thước, đo lường, discovery, encoding, kiểm kê workbook và lưu giữ định dạng Excel. Bản Excel đầu chỉ thay giá trị ô có sẵn; thao tác cấu trúc vẫn dùng `save_excel`.

Khi sửa một ô trong báo cáo XLSX, người dùng cần biết workbook có thể mất thành phần nào trước khi lưu. Server cũng cần từ chối tác vụ vượt ngân sách trước khi cấp phát lớn.

## Các bước triển khai

- [x] **Kiểm kê workbook.** Khi load XLSX, lưu fingerprint BLAKE3 và lập chỉ mục các phần OOXML cùng relationship (`src/features/excel/ooxml.rs`). `inspect_workbook_features` liệt kê chart, ảnh, pivot, table và thành phần chưa hỗ trợ. Ô thay đổi được ghi theo tọa độ gốc.
- [x] **Lưu giữ định dạng.** `preview_excel_changes` liệt kê phần bị sửa. `check_excel_fidelity` báo khả năng bảo toàn từng phần. `save_excel_preserving_format` chỉ sửa `<c>` của ô đã đổi trong XML sheet, chép nguyên mọi phần khác; từ chối thao tác chưa hỗ trợ, xung đột nguồn (`source_conflict`) hoặc ô không tồn tại (`invalid_reference`) trước khi thay file. Luồng tạo workbook mới của `save_excel` giữ nguyên.
- [x] **Quản lý tài nguyên.** Đọc `FILE_MAX_MEMORY_MB`, `CSV_MAX_SESSION_MEMORY_MB`, `FILE_MAX_CONCURRENT_OPERATIONS` lúc khởi động (`src/config.rs`). Chỉ nhận số nguyên dương; bỏ trống giữ hành vi cũ. Semaphore chung (`FileToolsServer::heavy_permit`) cho load, save, export, join, pivot; permit trả khi lỗi hoặc hủy. Ngân sách session kiểm sau parse, trước commit → `memory_budget_exceeded`.
- [x] **Dự báo kích thước.** `estimate_join_rows`/`estimate_pivot_shape`/`estimate_concat_rows` trong `src/features/csv/engine/transformations.rs`. Join đếm khóa theo loại join (inner/left/full/semi/anti), khóa null tính là không khớp; tràn `u64` → `result_too_large`. Pivot chặn số cột trước khi chạy. Kiểm lại kết quả sau collect như cũ. `concat_sessions` chưa có tool nên chỉ có hàm ước lượng.
- [x] **Đo lường.** `get_memory_usage` (RSS đo qua `src/shared/sys.rs` + ước lượng DataFrame mỗi session), `get_session_resources` (dữ liệu, history, checkpoint trên đĩa), `get_server_metrics` (số lần gọi, lỗi, latency mỗi tool). Ước lượng không bảo đảm trần RSS tuyệt đối.
- [x] **Discovery.** `classify` gắn read/mutation/write/destructive cho mọi tool; alias Việt/Anh (`bảng tính`, `dữ liệu`, `tệp`, `thư mục`, `báo cáo`, `biểu đồ`, `văn bản`, `nén`); `search_tools` thêm `offset`, `total_matches`, `has_more`; thêm `list_tool_groups` và `get_tool_examples`.
- [x] **Encoding.** `load_data_file` và `load_csv_from_url` nhận `utf-8`, `utf-8-sig`, `utf-16`, `utf-16-le`, `utf-16-be` cho CSV/TSV. Giải mã byte trước khi parse (`decode_bytes` trong `loaders.rs`), bỏ BOM theo quy tắc, `utf-16` thiếu BOM → `encoding_bom_required`; byte hỏng → `invalid_encoding`/`decode_error`. JSONL/Parquet từ chối tham số encoding. Content đã là chuỗi Unicode.

## Nghiệm thu

- [x] Discovery: phân trang đủ catalog không trùng hoặc thiếu (`search_tools_paginates_without_gaps_or_duplicates`); alias tiếng Việt; `list_tool_groups` khớp tổng tool; `get_tool_examples` curated + suy từ schema.
- [x] Dự báo join/pivot: ước lượng khớp `height()` thật cho mọi loại join, kể cả khóa null và khóa đổi tên; vượt trần dừng trước collect (`join_forecast_rejects_oversized_join_before_running`).
- [x] Encoding: đọc lại CSV/TSV UTF-8 BOM, UTF-16 LE/BE có tiếng Việt và emoji; lỗi decode giữ nguyên session (`load_data_file_reads_utf16_and_utf8_bom_csv`).
- [x] Tài nguyên: ngân sách session từ chối load quá lớn và không để lại session (`session_memory_budget_rejects_oversized_load`); semaphore giới hạn và trả suất (unit test).
- [x] Excel: sửa một ô, mở lại file và so sánh nội dung từng entry ngoài phạm vi sửa (`preserving_save_keeps_the_chart_and_patches_one_cell`: chart part còn nguyên, `sharedStrings.xml` giống byte-for-byte). Thử lỗi ghi và file nguồn bị thay đổi (`preserving_save_detects_an_externally_modified_source`), thao tác cấu trúc bị từ chối (`preserving_save_refuses_structural_changes`), workbook không có nguồn XLSX (`preserving_save_needs_an_xlsx_source`).
