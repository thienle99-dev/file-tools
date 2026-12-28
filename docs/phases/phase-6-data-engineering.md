# Phase 6 — Kết nối và xử lý dữ liệu

[Roadmap và nghiệm thu chung](../roadmap.md) · Đề xuất · P0 · Phụ thuộc Phase 5

Luồng đích là gộp 12 workbook doanh thu, loại dòng trùng, tổng hợp theo địa điểm rồi điền kết quả vào template Excel.

## Các bước triển khai

- [x] **Excel và session.** `excel_range_to_session` nhận workbook, sheet, vùng A1 và tùy chọn header (`src/features/excel/bridge.rs`). Tạo session từ DataFrame trong bộ nhớ, lấy giá trị ô và cảnh báo `formula_without_value` khi công thức thiếu giá trị đã tính. `session_to_excel_range` nhận ô bắt đầu và ánh xạ cột, kiểm tra vùng đích (biên Excel, chồng merged range) trước khi ghi vào workbook. Giữ riêng bước lưu file.
- [x] **Gộp và tách.** `combine_excel_sheets`, `combine_excel_files` nối theo tên cột sau ánh xạ (`tf::concat_frames`: cột thiếu → null kèm cảnh báo, kiểu khác → cảnh báo hoặc lỗi khi `strict_types`). `split_excel_by_column` xem trước nhóm và đích (mặc định `dry_run`), phát hiện tên trùng trước khi tạo file.
- [x] **SQL.** Bật Polars SQLContext (feature `sql`, `polars-sql` 0.55) và `sqlparser` 0.62 để soi cú pháp. `query_sql` ánh xạ alias sang snapshot session, chỉ cho phép một SELECT trên bảng đã đăng ký. Kiểm tra cây cú pháp và danh sách hàm cho phép trước thực thi để loại truy cập file, mạng, nguồn ngoài và lệnh ghi. Hỗ trợ WHERE, JOIN, GROUP BY, ORDER BY, LIMIT trong phạm vi engine. Áp ngân sách Phase 5. Trả preview có giới hạn hoặc tạo session mới nếu `create_session` bật.
- [x] **Biến đổi bảng.** `concat_sessions`, `unpivot_table`, `split_session`, `transpose_data` tạo bảng dẫn xuất (session mới, revision `load`). `insert_rows`, `update_rows`, `delete_rows`, `upsert_rows` đi qua commit của session. Upsert từ chối khóa null hoặc trùng ở mỗi phía.
- [ ] **Chuẩn hóa và phân tích.** Thêm `normalize_text`, `parse_dates`, `replace_values`, `mask_sensitive_data`, `window_functions`, `rank_rows`, `running_total`. Chỉ rõ cột sắp xếp cho phép tính phụ thuộc thứ tự. `fuzzy_match` và `reconcile_sessions` trả ứng viên cùng điểm hoặc khác biệt để người dùng xem xét.
- [ ] **Pipeline.** `validate_pipeline` kiểm tra danh sách bước và schema sau từng bước. `preview_pipeline` và `execute_pipeline` dùng chung engine, trả thống kê từng bước. Chỉ cho phép biến đổi thuần trên một session, không gọi lồng MCP hoặc ghi file giữa các bước. Mặc định preview, áp dụng khi `dry_run` là false.
- [ ] **Khôi phục.** Dùng một lần `commit_with_log` cho toàn pipeline với danh sách tham số chuẩn hóa có version. Khi lỗi trả chỉ số bước. Hủy trước commit giữ nguyên dữ liệu. Sau commit chỉ kích hoạt autosave một lần, giữ revision nếu autosave lỗi.

## Ví dụ gọi query_sql

```json
{
  "tables": {"sales": "session_01"},
  "query": "SELECT region, SUM(revenue) FROM sales GROUP BY region",
  "create_session": true,
  "max_rows": 100000
}
```

## Nghiệm thu

- [ ] Đối chiếu tổng từng vùng và số dòng với dữ liệu chuẩn từ 12 workbook. Kiểm tra header trống, mã có số 0 đầu và null.
- [ ] Từ chối SQL ghi, đọc nguồn ngoài, truy vấn nhiều câu và kết quả quá lớn. Session nguồn giữ nguyên.
- [ ] Lỗi bước giữa, hủy, undo/redo một bước và restart đều cho đúng dữ liệu, revision và số lần autosave.
