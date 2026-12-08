# Kế hoạch mở rộng tính năng

Ba kế hoạch dưới đây mở rộng các khả năng CSV hiện có. Thứ tự đề xuất: đối chiếu dữ liệu, import định dạng bổ sung, rồi join/pivot.

## 1. Đối chiếu và đồng bộ bảng theo khóa

- Thêm MCP tool so sánh hai CSV session theo một hoặc nhiều khóa caller chỉ định; trả về số dòng chỉ có ở mỗi bên, số dòng cùng khóa nhưng khác giá trị và các ví dụ có giới hạn.
- Cho phép chọn cột so sánh; mặc định so sánh các cột cùng tên. Báo rõ khóa thiếu, khóa trùng và trường hợp kết quả bị cắt.
- Có thể tạo bảng kết quả khác biệt trong session mới để preview và lưu sau; không tự ghi ngược vào session nguồn.
- Tái sử dụng cách giới hạn kết quả của `compare_workbooks`; đăng ký tool trong nhóm CSV.
- Kiểm tra khóa duy nhất/trùng, dòng thêm/xóa, giá trị null, cột chỉ có ở một phía, dữ liệu giống nhau và kết quả vượt giới hạn.

## 2. Import JSONL, TSV và Parquet thành CSV session

- Mở rộng nạp dữ liệu để tạo CSV session từ JSON Lines, TSV và Parquet, với metadata/schema nhất quán với `load_csv`.
- Caller có thể chỉ rõ định dạng; nếu bỏ trống, suy ra từ phần mở rộng tệp. Không suy đoán định dạng từ nội dung.
- JSONL yêu cầu mỗi dòng là JSON object có cấu trúc tương thích dạng bảng. Trả lỗi định dạng và parse rõ ràng; áp dụng giới hạn kích thước hiện có.
- Tận dụng hỗ trợ JSON/Parquet đã có trong Polars; bổ sung reader TSV nếu API CSV hiện tại chưa đáp ứng. Không gộp import Excel vào luồng này.
- Kiểm tra file rỗng, JSONL lỗi hoặc schema không đồng nhất, TSV có delimiter/quote, Parquet hỏng, tệp vượt giới hạn và khả năng preview/chỉnh sửa/lưu CSV sau import.

## 3. Join và pivot cho CSV session

- Thêm join giữa hai CSV session với các kiểu inner, left, full, semi và anti; nhận một hoặc nhiều cặp cột khóa, hỗ trợ hậu tố cho cột trùng tên.
- Thêm pivot dài-sang-rộng với cột chỉ mục, cột pivot, cột giá trị và phép tổng hợp tường minh khi một tổ hợp xuất hiện nhiều lần.
- Kết quả tạo session mới, giữ nguyên session nguồn; trả schema, số dòng và cảnh báo khi khóa trùng làm tăng số dòng.
- Tái sử dụng `group_by_aggregate` hiện có, không tạo lại group-by. Tích hợp thao tác mới với history/replay theo kiến trúc session hiện hành.
- Kiểm tra các kiểu join, khóa trùng/null, cột tên xung đột, tổ hợp pivot thiếu/trùng, dữ liệu rỗng và giới hạn kết quả.

## Giả định chung

- Các tính năng phục vụ người dùng MCP; caller chủ động cung cấp khóa và cấu hình phép biến đổi.
- So sánh và kết hợp không tự sửa session nguồn hoặc ghi đè file.
- Import tạo CSV session để tái sử dụng các tool hiện có.
- Dùng giới hạn đầu vào/kết quả hiện tại; chỉ bổ sung giới hạn khi cần để tránh kết quả quá lớn.
