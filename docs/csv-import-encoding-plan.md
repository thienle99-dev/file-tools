# Kế hoạch hỗ trợ encoding khi import CSV/TSV

Trạng thái: đề xuất.

## Hiện trạng

`load_data_file` nhận tham số `encoding` nhưng chỉ chấp nhận UTF-8 cho CSV/TSV. CSV export đã hỗ trợ UTF-8 và UTF-16 (generic, LE, BE). Mục tiêu là làm import tương thích với các file được export và file dữ liệu Windows phổ biến, không suy đoán codec không an toàn.

## Phạm vi

- Hỗ trợ `utf-8`, `utf-8-sig`/UTF-8 BOM, `utf-16`, `utf-16-le`, `utf-16-be` cho CSV/TSV.
- `utf-16` yêu cầu BOM để xác định byte order; thiếu BOM trả `encoding_bom_required`. Với encoding LE/BE tường minh, BOM tương ứng được loại khỏi nội dung đầu vào nếu có.
- Giữ nguyên delimiter, quote, newline và `has_header` semantics sau decode.
- Tham số encoding áp dụng cho file load và CSV/TSV từ content nếu contract của tool expose encoding. URL load dùng cùng decoder nhưng không đổi giới hạn byte/network hiện có.
- JSONL và Parquet không nhận encoding text; tham số không áp dụng cho các định dạng này phải được mô tả rõ hoặc bị từ chối thay vì bỏ qua.

## Quy tắc decode và lỗi

- Không tự đoán Windows-1252, Shift-JIS hay locale hệ điều hành. Codec legacy chỉ thêm khi có yêu cầu và fixture riêng.
- UTF-8 mặc định giữ behavior hiện tại. UTF-8 BOM tự nhận diện được phép nếu không làm mơ hồ encoding được chỉ định; quy tắc ưu tiên giữa BOM và tham số tường minh phải được chốt trong contract trước implementation.
- Decode strict; byte sequence sai trả `invalid_encoding`/`decode_error` có byte offset nếu decoder cung cấp, không thay bằng ký tự mất dữ liệu.
- Áp giới hạn kích thước lên bytes trước decode; kiểm soát thêm kích thước sau decode để tránh phình bộ nhớ.
- Parse thành công mới commit vào session. Decode/parse thất bại giữ nguyên session cũ và không tạo session rỗng.

## Ngoài phạm vi

- Tự đoán codec legacy hoặc phụ thuộc locale của máy.
- Thêm Windows-1252, Shift-JIS hay codec khác khi chưa có yêu cầu và fixture riêng.

## Nghiệm thu

- Fixture CSV và TSV cho mỗi encoding: ASCII, tiếng Việt có dấu, ký tự ngoài BMP, BOM có/không theo quy tắc, delimiter/quote/newline.
- Round-trip với các encoding export tương ứng; xác nhận bytes BOM/endian và giá trị ô sau load.
- Byte sequence hỏng, BOM xung đột, codec không hỗ trợ, file rỗng và giới hạn kích thước trả mã lỗi ổn định.
- JSONL/Parquet không bị đổi behavior; schema tool mô tả encoding chỉ áp dụng cho CSV/TSV.
- Gọi load vào session đang có dữ liệu: lỗi decode không đổi data/history/revision.

## Source và tài liệu cần cập nhật khi triển khai

- CSV loader DTO/adapter; shared decoding helper nếu dùng chung; error codes.
- Compatibility/behavior contract, fixtures, `docs/tool-catalog.md` và README.

## Rủi ro

- Quy tắc ưu tiên giữa BOM và encoding caller chọn có thể gây kết quả bất ngờ nếu không được chốt trước.
- Decode theo một buffer lớn có thể làm tăng RAM đáng kể; ưu tiên decoder theo chunk nếu reader hiện tại hỗ trợ.
