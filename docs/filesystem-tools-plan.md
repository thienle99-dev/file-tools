# Kế hoạch bổ sung MCP tools quản lý file

## Tóm tắt

Thêm nhóm tools filesystem bên cạnh 24 CSV tools hiện có. Các tools hỗ trợ file text và metadata, giới hạn trong những thư mục được phép. Mặc định, thư mục được phép là thư mục khởi chạy server; có thể cấu hình thêm thư mục qua biến môi trường `FILE_ALLOWED_ROOTS`.

## Thay đổi chính

- Tạo module filesystem riêng, tách biệt với CSV service; đăng ký tools mới cùng MCP server hiện tại.
- Bổ sung tools để liệt kê file, tìm file theo tên, xem metadata, đọc/ghi text UTF-8, tạo thư mục, copy, move/rename và xóa file.
- Mỗi thao tác nhận đường dẫn cụ thể; thao tác ghi, di chuyển và xóa đều kiểm tra cả đường dẫn nguồn lẫn đích theo allowlist. Từ chối đường dẫn thoát khỏi thư mục cho phép, kể cả qua `..` hoặc symlink.
- Không ghi đè file đích nếu chưa được yêu cầu rõ; thao tác xóa cần tham số xác nhận rõ ràng. Không bổ sung thao tác xóa thư mục đệ quy trong đợt này.
- Cập nhật README: danh sách tools, mô tả và tham số; hướng dẫn cấu hình thư mục gốc cho phép trong Codex và Claude.

## Kiểm tra

- Unit tests cho allowlist, path traversal, symlink thoát khỏi thư mục gốc, từ chối ghi đè và yêu cầu xác nhận khi xóa.
- Integration tests cho các luồng liệt kê, tìm, đọc/ghi, tạo thư mục, copy, move/rename và xóa trong thư mục tạm.
- Chạy `cargo fmt --all -- --check`, `cargo test --release` và `cargo clippy --locked --all-targets -- -D warnings`.

## Giả định

- `FILE_ALLOWED_ROOTS` là danh sách đường dẫn phân cách bằng dấu `:` trên Unix và `;` trên Windows; khi không khai báo, chỉ thư mục khởi chạy server được phép.
- Tool đọc/ghi nội dung chỉ hỗ trợ UTF-8 text; file nhị phân không nằm trong phạm vi này.
