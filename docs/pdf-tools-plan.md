# Kế hoạch thêm PDF tools

Trạng thái: đã triển khai (2026-12-09). Nhóm `pdf` gồm `pdf_info`, `extract_pdf_text`, `search_pdf_text`, dùng `lopdf` 0.48.

## Tóm tắt

Thêm nhóm MCP chỉ đọc để xem thông tin PDF, trích xuất văn bản theo trang và tìm kiếm nội dung. Phiên bản đầu không hỗ trợ OCR, trích xuất bảng, chỉnh sửa hay tạo PDF. Tích hợp như feature riêng, theo cách đăng ký tool hiện có.

## Thay đổi

- Thêm `features/pdf/` gồm parser/service và MCP adapters/DTO; đăng ký nhóm `pdf` trong feature registry tổng.
- Dùng `lopdf` để đọc cấu trúc và trích xuất text theo trang. Xác nhận phiên bản dependency tương thích toolchain hiện tại trước khi chốt version; API có hỗ trợ trích text theo danh sách trang và giới hạn. [Tài liệu `lopdf`](https://docs.rs/lopdf/latest/lopdf/struct.Document.html)
- Cung cấp ba tools: `pdf_info` (metadata, số trang và dấu hiệu mã hóa), `extract_pdf_text` (toàn tài liệu hoặc trang được chọn), `search_pdf_text` (tìm chuỗi, trả trang và đoạn trích).
- Dùng đường dẫn file như các tool filesystem hiện có; chỉ đọc file thường, giới hạn kích thước trước khi parse, không ghi nội dung PDF hoặc text trích xuất vào log.
- Giới hạn phản hồi theo số trang/kết quả và số ký tự mỗi đoạn trích; nêu rõ khi kết quả bị cắt. Tệp hỏng, không phải PDF, bị mã hóa hoặc vượt giới hạn trả lỗi có mã ổn định.
- Tài liệu hóa khả năng trích text và giới hạn: PDF scan/image không có text layer sẽ không được OCR. `pdf-extract` cũng là thư viện trích nội dung, nhưng tài liệu build hiện nêu toolchain nightly mới hơn mức repo đang dùng, nên không chọn làm dependency mặc định. [Tài liệu `pdf-extract`](https://docs.rs/crate/pdf-extract/latest)

## Kiểm thử và nghiệm thu

- Unit tests: PDF có text nhiều trang, trang rỗng, ký tự Unicode, metadata thiếu, PDF hỏng, tệp không phải PDF, tệp mã hóa và file vượt giới hạn.
- MCP integration tests: khám phá tool, kiểm tra schema, gọi từng tool, giới hạn trang/kết quả và phản hồi `truncated`.
- Xác nhận catalog và README liệt kê nhóm `pdf`; các tool hiện tại giữ nguyên tên/schema.
- Chạy formatter, test suite và clippy theo lệnh phát triển trong repo.

## Giả định

- Phiên bản đầu chỉ đọc và trích xuất văn bản PDF có text layer; không OCR hoặc suy đoán nội dung từ ảnh.
- Quyền truy cập đường dẫn và giới hạn đọc theo chính sách filesystem/runtime hiện có.
- Tên tools cố định là `pdf_info`, `extract_pdf_text`, `search_pdf_text`.
