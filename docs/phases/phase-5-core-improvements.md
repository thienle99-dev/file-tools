# Phase 5 — Bảo toàn dữ liệu, tài nguyên và tìm kiếm tool

[Roadmap và nghiệm thu chung](../roadmap.md) · Đề xuất · P0 · Phụ thuộc Phase 4

Khi sửa một ô trong báo cáo XLSX, người dùng cần biết workbook có thể mất thành phần nào trước khi lưu. Server cũng cần từ chối tác vụ vượt ngân sách trước khi cấp phát lớn.

## Các bước triển khai

- [ ] **Kiểm kê workbook.** Khi load XLSX, lưu fingerprint và lập chỉ mục các phần OOXML cùng relationship. `inspect_workbook_features` liệt kê chart, ảnh, pivot, table và thành phần chưa hỗ trợ. Ghi lại các ô và thuộc tính thay đổi theo tọa độ gốc.
- [ ] **Lưu giữ định dạng.** `preview_excel_changes` liệt kê phần bị sửa. `check_excel_fidelity` báo khả năng bảo toàn từng phần. `save_excel_preserving_format` dùng chung kết quả đánh giá để chỉ sửa XML cần thiết, sao chép nguyên nội dung các phần khác. Bản đầu hỗ trợ thay giá trị ô có sẵn. Từ chối thao tác chưa hỗ trợ, xung đột nguồn hoặc tham chiếu không hợp lệ trước khi thay file. Giữ luồng tạo workbook mới của `save_excel`.
- [ ] **Quản lý tài nguyên.** Đọc `FILE_MAX_MEMORY_MB`, `CSV_MAX_SESSION_MEMORY_MB`, `FILE_MAX_CONCURRENT_OPERATIONS` lúc khởi động. Chỉ nhận số nguyên dương, khi bỏ trống cấu hình mới thì giữ hành vi cũ. Dùng semaphore chung cho tác vụ nặng và hoàn trả suất khi lỗi hoặc hủy.
- [ ] **Dự báo kích thước.** Với join, đếm số lần xuất hiện mỗi khóa và tính số dòng theo loại join trước khi collect. Tính cả khóa thiếu và quy tắc null. Với pivot dùng số nhóm và số cột, với concat dùng tổng số dòng. Kiểm tra tràn số, giới hạn kết quả và ngân sách đã đặt trước khi chạy. Kiểm tra lại kết quả trước commit.
- [ ] **Đo lường.** `get_memory_usage` tách RSS thực đo khỏi ước lượng DataFrame. `get_session_resources` báo dung lượng dữ liệu, history và checkpoint trên đĩa riêng. `get_server_metrics` tổng hợp số lần gọi, lỗi và thời gian theo tool. Giới hạn ước lượng không bảo đảm trần RSS tuyệt đối.
- [ ] **Discovery.** Đưa group và alias Việt/Anh vào registry, phân loại read, mutation, write và destructive. Thêm `offset`, `total_matches`, `has_more` cho `search_tools`, giữ `results` và giới hạn trang hiện tại. Bổ sung `list_tool_groups`, `get_tool_examples`.
- [ ] **Encoding.** Áp dụng [kế hoạch CSV/TSV](../csv-import-encoding-plan.md) cho cả hai loader file và URL. Giải mã byte trước khi parse, bỏ BOM phù hợp, báo lỗi khi BOM mâu thuẫn. Content đã là chuỗi Unicode.

## Nghiệm thu

- [ ] Sửa một ô, mở lại file và so sánh nội dung từng entry ngoài phạm vi sửa. Thử lỗi ghi và file nguồn bị thay đổi.
- [ ] Join nhiều khóa lặp vượt trần phải dừng trước collect. Đo latency và peak RSS với 10, 100, 500 MB theo [benchmark Phase 4](../benchmarks/phase-4-benchmark.md).
- [ ] Phân trang đủ catalog không trùng hoặc thiếu tool. Kiểm tra alias tiếng Việt và client cũ.
- [ ] Đọc lại CSV/TSV UTF-8 BOM, UTF-16 LE/BE chứa tiếng Việt và emoji. Lỗi decode giữ nguyên session.
