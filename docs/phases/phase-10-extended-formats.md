# Phase 10 — SQLite, hình ảnh và định dạng mở rộng

[Roadmap và nghiệm thu chung](../roadmap.md) · Đề xuất · P2 · Phụ thuộc Phase 5

Bổ sung từng định dạng dưới dạng module độc lập, dùng chung chính sách đường dẫn, giới hạn tài nguyên và bộ điều phối ghi.

## Các bước triển khai

- [ ] **SQLite.** `inspect_database`, `list_tables`, `get_table_schema`, `query_sqlite` mở kết nối chỉ đọc, giới hạn kết quả và thời gian. Chặn gắn database khác và tải extension. `sqlite_to_session` tạo DataFrame từ kết quả. `session_to_sqlite` xem trước schema và số dòng, ghi bằng transaction SQLite có khóa điều phối theo đích. Rollback cả lô khi lỗi, tránh thay file database đang mở.
- [ ] **PNG, JPEG, WebP.** `image_info`, `resize_image`, `crop_image`, `convert_image`, `compress_image`, `remove_image_metadata` kiểm tra kích thước pixel trước decode. Xử lý hướng ảnh trước khi bỏ EXIF, cảnh báo nếu định dạng đích mất alpha.
- [ ] **TAR, TAR.GZ, 7Z.** Mở rộng các tool archive hiện có để kiểm kê, đóng gói và giải nén. Kiểm tra đường dẫn, liên kết, tên trùng, số entry và tổng byte thực giải nén. Ghi vào vùng tạm, chỉ công bố kết quả sau khi đủ dữ liệu. Tách backend 7Z nếu cần dependency native.
- [ ] **EML.** `read_email`, `list_email_attachments`, `extract_email_attachment` đọc MIME lồng, giải mã charset và chọn attachment bằng ID. Không tải tài nguyên từ xa. Kiểm tra tên đích và giới hạn byte sau giải mã.
- [ ] **INI và ENV.** `read_ini`, `patch_ini`, `read_env`, `patch_env` giữ comment, thứ tự và line ending. Che giá trị ENV trong output và diff mặc định. Không chạy nội dung shell hoặc nội suy biến môi trường.
- [ ] **Arrow IPC và NDJSON.** Mở rộng `load_data_file` và `export_csv` cho Arrow IPC. Dùng chung reader JSONL cho alias NDJSON và thêm export từng dòng. Báo cột không biểu diễn được trước khi ghi.

## Nghiệm thu

- [ ] SQLite → session → bảng mới giữ đúng kiểu và null. Lỗi giữa lô không để lại bản ghi một phần.
- [ ] Kiểm tra kích thước, hướng, alpha và metadata của ảnh đầu ra. Từ chối ảnh vượt trần và archive có đường dẫn thoát thư mục.
- [ ] Đọc EML Unicode có attachment trùng tên. Preview ENV không lộ giá trị. Đối chiếu round-trip Arrow IPC và NDJSON theo kiểu hỗ trợ.
- [ ] Build từng backend tùy chọn và cấu hình mặc định trên Linux, macOS, Windows.
