# Kế hoạch hỗ trợ PBIR cho Report Layout

Trạng thái: đề xuất.

## Hiện trạng

Report tools hiện thao tác component legacy `Report/Layout`. `layout_bytes` nhận diện `Report/definition/report.json` nhưng trả `unsupported_report_format` nếu không có legacy layout. Các thao tác report vì vậy không chạy trên PBIR.

## Mục tiêu

- Cho phép các thao tác đọc/phân tích report hoạt động trên PBIR.
- Mở rộng chỉnh sửa theo từng nhóm thao tác sau khi có fixture đại diện và contract PBIR rõ ràng.
- Giữ nguyên JSON fields, files và cấu trúc PBIR không thuộc thao tác được yêu cầu.
- Duy trì khả năng đọc và sửa legacy Report/Layout hiện tại.

## Phạm vi triển khai

1. Thêm lớp nhận diện format report trong PBIX: legacy layout, PBIR, PBIR-Legacy, không hỗ trợ hoặc thiếu report definition.
2. Đọc các file PBIR trong `Report/definition` theo giới hạn tổng bytes/số file hiện có của PBIX; parse JSON với diagnostic theo file.
3. Tạo abstraction nội bộ cho các khái niệm dùng chung như report, page, visual, field reference, filter và theme. Adapter từng format chuyển sang abstraction này; không ép toàn bộ PBIR thành một `Report/Layout` JSON giả.
4. Chọn một nhóm thao tác PBIR để đạt parity trước. Đề xuất đợt đầu: metadata/pages/visual inventory, tìm field và measure usage, kiểm tra tham chiếu resource, đọc theme và preview các sửa đổi tên/visibility/position nếu schema thực tế hỗ trợ.
5. Chỉ mở rộng mutation sau khi xác nhận vị trí file đích, schema/version và round-trip bảo toàn dữ liệu. Ghi đúng các component PBIR liên quan, giữ nguyên file khác trong package.
6. Các tool không có mapping an toàn trả `unsupported_report_operation` kèm format và lý do; không fallback sang sửa legacy layout.

## Ngoài phạm vi

- Chuyển PBIR sang legacy hoặc legacy sang PBIR.
- Hỗ trợ mọi phiên bản/schema PBIR không có fixture.
- Thay thế toàn bộ JSON document bằng object đã deserialize rồi serialize lại nếu điều đó làm mất field/comment/ordering không được hiểu.
- Thay đổi semantic model hoặc publish report lên Power BI Service.

## Nghiệm thu

- Fixture PBIX cho legacy, PBIR và PBIR-Legacy; fixture có nhiều trang/visual, field bindings, theme, resources và file JSON có field mở rộng.
- Mỗi read tool trả cùng khái niệm đầu ra cho format được hỗ trợ hoặc nêu rõ giới hạn.
- Preview không đổi package. Apply chỉ thay đúng component dự kiến; các component khác có cùng bytes trước/sau.
- Reload package sau save thành công và parse được; lỗi parse/validation không làm mất session hoặc file gốc.
- Tool chưa hỗ trợ format/operation trả lỗi ổn định, không ghi đè dữ liệu.
- Catalog và README phân biệt chính xác tool hỗ trợ legacy, PBIR hay cả hai.

## Source và tài liệu cần cập nhật khi triển khai

- `src/features/report/`, `src/features/pbix.rs`, report DTO/tool descriptions và tests.
- `docs/tool-catalog.md`, README và behavior contract.

## Rủi ro

- PBIR schema thay đổi theo version; phải nhận diện version/shape và giới hạn mutation theo fixture.
- Một số thao tác legacy không có mapping tương đương an toàn trong PBIR; phải giữ lỗi rõ ràng thay vì sửa cấu trúc gần giống.
