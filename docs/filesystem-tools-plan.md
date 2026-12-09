# Kế hoạch bổ sung MCP tools quản lý file

Trạng thái: đã triển khai (2026-12-09). Module `src/features/filesystem/` cung cấp 9 tool với allowlist `FILE_ALLOWED_ROOTS`; 7 tool file cũ trong feature `text` đã được chuyển sang đây.

## Mục tiêu

Bổ sung bộ MCP tools thao tác filesystem dùng chung, bên cạnh các CSV tools. Người dùng có thể khám phá, đọc, tạo và tổ chức file văn bản trong các thư mục được cho phép. Thiết kế giữ module filesystem độc lập với CSV service và dùng chung server MCP hiện tại.

## Phạm vi

### Bao gồm

- Duyệt và tìm file/thư mục.
- Đọc và ghi file UTF-8 dạng text.
- Xem metadata cơ bản.
- Tạo thư mục, copy, move/rename và xóa file.
- Allowlist thư mục gốc, bảo vệ path traversal và symlink.
- Đăng ký tools, cập nhật README và kiểm thử.

### Không bao gồm

- Đọc/ghi file nhị phân, upload/download Base64.
- Xóa thư mục đệ quy, nén/giải nén, quyền sở hữu/quyền truy cập hệ điều hành.
- Truy cập mạng hoặc đường dẫn nằm ngoài allowlist.
- Thay đổi hành vi hiện có của các CSV tools.

## Tools dự kiến

Tất cả đường dẫn là tuyệt đối hoặc được phân giải tương đối từ thư mục làm việc hiện tại. Response thành công trả về `success: true`; lỗi trả về `success: false`, thông điệp dễ hiểu và mã lỗi ổn định.

| Tool | Tham số | Hành vi và kết quả |
| --- | --- | --- |
| `list_files` | `path`, tùy chọn `recursive`, `include_hidden`, `limit` | Liệt kê mục trực tiếp (mặc định) hoặc đệ quy trong thư mục; trả về tên, đường dẫn, loại mục và metadata cơ bản. Có giới hạn kết quả mặc định để tránh response quá lớn. |
| `search_files` | `path`, `query`, tùy chọn `recursive`, `include_hidden`, `limit` | Tìm file/thư mục theo chuỗi con trong tên, không đọc nội dung file; trả về các kết quả khớp và tổng số kết quả trả về. |
| `get_file_info` | `path` | Trả về đường dẫn chuẩn hóa, loại mục, kích thước byte, thời gian sửa đổi và trạng thái file/thư mục. Không trả về nội dung. |
| `read_file` | `path`, tùy chọn `max_bytes` | Đọc UTF-8 text; từ chối file vượt giới hạn đọc hoặc nội dung không hợp lệ UTF-8. Kết quả gồm nội dung, số byte và đường dẫn chuẩn hóa. |
| `write_file` | `path`, `content`, tùy chọn `create_parents`, `overwrite` | Ghi UTF-8 text. Mặc định không ghi đè file có sẵn; chỉ cho phép ghi đè khi `overwrite: true`. Dùng atomic write cùng thư mục khi khả thi. Trả về số byte đã ghi. |
| `create_directory` | `path`, tùy chọn `create_parents` | Tạo thư mục; mặc định tạo cây cha còn thiếu. Trả về đường dẫn đã tạo hoặc trạng thái thư mục đã tồn tại. |
| `copy_file` | `source_path`, `destination_path`, tùy chọn `overwrite` | Copy một file, không copy thư mục. Mặc định từ chối nếu đích tồn tại; chỉ ghi đè khi `overwrite: true`. Trả về nguồn, đích và kích thước. |
| `move_file` | `source_path`, `destination_path`, tùy chọn `overwrite` | Di chuyển hoặc đổi tên một file; không di chuyển thư mục. Mặc định từ chối nếu đích tồn tại; chỉ ghi đè khi `overwrite: true`. Trả về đường dẫn mới. |
| `delete_file` | `path`, `confirm` | Chỉ xóa file thường; yêu cầu `confirm: true`. Từ chối thư mục và không xóa đệ quy. Trả về đường dẫn đã xóa. |

`rename_file` không cần là tool riêng: dùng `move_file` với đích nằm cùng thư mục để đổi tên. Nếu người dùng cần tên riêng trong API, có thể bổ sung alias sau mà không đổi semantics.

## Quy tắc bảo vệ filesystem

- Allowlist lấy từ `FILE_ALLOWED_ROOTS`; mặc định là thư mục làm việc hiện tại khi khởi chạy server. Danh sách phân cách bằng `:` trên Unix và `;` trên Windows.
- Chuẩn hóa các thư mục gốc lúc khởi động. Đường dẫn tương đối trong cấu hình được tính từ thư mục làm việc tại thời điểm khởi động.
- Trước mọi thao tác, phân giải đường dẫn và xác nhận mục tiêu nằm bên trong ít nhất một thư mục gốc cho phép. So sánh theo thành phần đường dẫn, không dùng kiểm tra tiền tố chuỗi.
- Với đường dẫn đích chưa tồn tại, xác minh thư mục cha đã chuẩn hóa nằm trong allowlist. Không đi theo symlink nếu việc đó dẫn ra ngoài thư mục được phép.
- Kiểm tra cả nguồn và đích cho copy/move; kiểm tra đích cho tạo/ghi; kiểm tra đường dẫn mục tiêu cho đọc/metadata/xóa.
- Không theo symlink khi duyệt đệ quy. Mục symlink có thể được báo như một mục riêng nhưng không đi vào đích của nó.
- `overwrite` và `confirm` mặc định là `false`. Không có thao tác nào tự xóa thư mục hoặc nội dung đệ quy.
- Giới hạn kích thước đọc text mặc định là 10 MiB; `max_bytes` chỉ được giảm hoặc tăng tới trần cứng 50 MiB. Giới hạn này áp dụng trước khi nạp toàn bộ nội dung vào bộ nhớ.
- `list_files` và `search_files` có `limit` mặc định 500, trần 5.000; khi kết quả bị cắt, response phải chỉ rõ `truncated: true`.

## Kiến trúc và cấu hình

- Thêm feature/module `filesystem` riêng, gồm DTO/schema MCP, service xử lý filesystem và kiểm tra allowlist; tránh đặt logic file chung trong CSV tools.
- Đưa cấu hình allowlist và giới hạn file vào cấu hình runtime hiện có. Nếu `FILE_ALLOWED_ROOTS` không được đặt hoặc rỗng, chỉ thư mục làm việc hiện tại được phép.
- Đăng ký filesystem tools cùng `CsvServer` hoặc qua một handler tổng hợp để client thấy chung một MCP server; không tạo tiến trình/server thứ hai.
- Dùng helper atomic write hiện có cho `write_file` và copy đến file mới nếu phù hợp. Copy/move cần đảm bảo không ghi dở file đích; move qua filesystem khác xử lý bằng copy an toàn rồi xóa nguồn sau khi copy thành công.
- Ghi log lỗi vận hành qua stderr/tracing; stdout vẫn chỉ dành cho MCP stdio.

## Lỗi và trường hợp biên

- Trả mã lỗi phân biệt tối thiểu: `invalid_path`, `path_not_allowed`, `not_found`, `already_exists`, `not_a_file`, `not_a_directory`, `invalid_utf8`, `file_too_large`, `confirmation_required`, `io_error`.
- Từ chối đường dẫn rỗng, tên `.`/`..` làm thành phần cuối, đường dẫn chứa ký tự NUL, và loại mục không đúng với tool.
- Đọc file bị xóa hoặc thay đổi giữa lúc kiểm tra và thao tác phải trả lỗi I/O an toàn; không trả nội dung một phần như kết quả thành công.
- Khi ghi/copy thất bại, không để lại file đích từng phần. Khi move qua volume thất bại trong lúc copy, giữ nguyên nguồn.
- Nếu xóa file không tồn tại, trả `not_found`; không coi đó là thành công giả.
- Không trả nội dung file trong log hoặc thông điệp lỗi.

## Tài liệu và tương thích

- Cập nhật README để nêu nhóm filesystem tools, tham số, giới hạn, allowlist mặc định và ví dụ cấu hình Codex/Claude.
- Cập nhật tổng số tools trong README; giữ nguyên mô tả CSV tools.
- Tài liệu hóa `FILE_ALLOWED_ROOTS`, giới hạn đọc/duyệt và ý nghĩa của `overwrite`/`confirm`.
- Không cần migration dữ liệu. MCP clients sẽ thấy thêm tool definitions sau khi khởi động lại server.

## Kiểm thử và chấp nhận

- Unit tests cho parse/canonicalize allowlist, đường dẫn tương đối, `..`, prefix path giả, symlink nội bộ và symlink thoát khỏi root.
- Unit tests cho giới hạn byte, UTF-8 lỗi, tên file không hợp lệ và mã lỗi ổn định.
- Integration tests trong thư mục tạm cho list/search/info/read/write/create/copy/move/rename/delete.
- Xác nhận mặc định từ chối overwrite; `overwrite: true` cho phép ghi/copy/move theo hợp đồng; delete thiếu `confirm: true` bị từ chối.
- Xác nhận delete không nhận thư mục, recursive listing không theo symlink, và copy/move không truy cập nguồn hoặc đích ngoài allowlist.
- Chạy `cargo fmt --all -- --check`, `cargo test --release`, `cargo clippy --locked --all-targets -- -D warnings` và `git diff --check`.

## Giả định đã chốt

- Thư mục mặc định được phép là current working directory của tiến trình MCP.
- `FILE_ALLOWED_ROOTS` mở rộng allowlist; cú pháp separator theo hệ điều hành.
- Nội dung chỉ là UTF-8 text; chưa hỗ trợ binary.
- Ghi đè phải bật rõ bằng `overwrite: true`; xóa cần `confirm: true`.
- Không xóa thư mục đệ quy; rename được thực hiện qua `move_file`.
