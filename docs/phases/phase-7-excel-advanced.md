# Phase 7 — Excel nâng cao

[Roadmap và nghiệm thu chung](../roadmap.md) · Đề xuất · P1 · Phụ thuộc Phase 5

Cho phép tạo báo cáo từ template, chỉnh sửa cấu trúc và khôi phục cả nội dung lẫn định dạng.

## Các bước triển khai

- [ ] **Lịch sử workbook.** Dùng một revision cho mỗi thay đổi thành công, lưu phần dữ liệu và metadata liên quan trước và sau thao tác. `excel_undo`, `excel_redo`, `get_excel_history` làm việc theo workbook. Sửa sau undo xóa nhánh redo. Áp ngân sách Phase 5 cho lịch sử.
- [ ] **Bảng và lọc.** Thêm `create_excel_table`, `list_excel_tables`, `resize_excel_table`, `delete_excel_table`, `set_auto_filter`, `filter_excel_range`, `sort_excel_range`. Kiểm tra tên, vùng chồng lấn và header. Khi sort di chuyển cả hàng cùng metadata liên quan.
- [ ] **Nhập liệu.** Thêm `set_data_validation`, `create_dropdown`, `clear_data_validation`, `create_named_range`, `list_named_ranges`, `delete_named_range`. Phân biệt tên cấp sheet và workbook, kiểm tra tham chiếu trước khi xóa.
- [ ] **Nội dung.** `insert_image`, `add_comment`, `set_hyperlink` cập nhật relationship liên quan. Dùng lớp OOXML Phase 5 để bảo toàn phần còn lại.
- [ ] **Biểu đồ.** Thêm `create_chart`, `list_charts`, `update_chart`, `delete_chart`. Gắn series với vùng nguồn và vị trí hiển thị. Kiểm tra tham chiếu khi sheet thay đổi.
- [ ] **PivotTable.** `list_pivot_tables` đọc định nghĩa và cache. `create_pivot_table` và `refresh_pivot_table` hỗ trợ nguồn vùng nội bộ sau khi xác nhận có thể ghi cache nhất quán. Báo rõ trường hợp chỉ đánh dấu refresh khi mở file.

## Tính toán công thức

| Đợt | Hàm cần hỗ trợ |
| --- | --- |
| 1 | IFERROR, IFS, SUMIFS, COUNTIFS, AVERAGEIFS |
| 2 | XLOOKUP, VLOOKUP, INDEX, MATCH |
| 3 | TEXTJOIN, LEFT, RIGHT, MID, TRIM, DATE, YEAR, MONTH, EOMONTH |
| 4 | FILTER, SORT, UNIQUE |

Phân biệt khả năng ghi công thức với khả năng tính trong server. Giữ công thức gốc và trả diagnostic khi chưa tính được. Kiểm tra vùng tràn mảng trước khi điền kết quả.

## Nghiệm thu

- [ ] Đối chiếu kết quả với workbook chuẩn, gồm lỗi tham chiếu, giá trị trống, lookup không khớp và vùng tràn bị chặn.
- [ ] Undo/redo khôi phục cả giá trị, style và cấu trúc. Kiểm tra thay đổi sau undo.
- [ ] Mở báo cáo bằng Excel, kiểm tra chart, dropdown và refresh pivot mà không cần sửa chữa file trước khi công bố hỗ trợ.
