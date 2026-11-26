# Changelog

Ghi lại thay đổi đã thực hiện trong project. Các công việc dự kiến nằm trong [plan](docs/csv-rust-migration-plan.md) và checklist phase. Project hiện chưa có bản Rust phát hành.

## Unreleased

### 2026-11-26 — Tài liệu kế hoạch

#### Added

- Tài liệu technical stack: crate runtime/dev, feature flags dự kiến, mapping chức năng CSV, giới hạn tương thích và checklist chốt dependency.

- Plan chuyển CSV Editor sang Rust + Polars, gồm tương thích MCP, benchmark và điều kiện hoàn thành.
- Mục lục tài liệu và tài liệu cấu trúc project, trách nhiệm module, hướng phụ thuộc.
- Năm tài liệu phase riêng, gồm điều kiện bắt đầu, checklist, đầu ra và nghiệm thu.

#### Changed

- Làm rõ trong kế hoạch mặc định auto-save, phạm vi HTTP local, commit/recovery, tiêu chí benchmark theo từng ca và phân biệt audit với revision dữ liệu.

- Làm rõ vòng đời quyền ghi khi đóng hoặc hủy request, phạm vi quyền ghi của export một lần và kiểm tra trùng tên trước khi chèn route MCP.

- Làm rõ adapter xuất UTF-16, cách triển khai và kiểm chứng ba phương pháp correlation, cùng chi phí I/O và fingerprint trong benchmark.

- Tách baseline Python nguyên trạng khỏi baseline tương đương chức năng; yêu cầu patch undo/redo và auto-save riêng cho benchmark.
- Bổ sung điều phối ghi theo file đích, phát hiện conflict và giới hạn khi có writer bên ngoài.
- Đưa sort/group, auto-save và correctness vào prototype trước cổng quyết định rewrite.
- Chuyển checklist phase ra khỏi plan tổng thể, thay bằng bảng liên kết và trạng thái.
- Cập nhật kiến trúc theo nhóm chức năng: CSV nằm trong `features/csv/`, điều phối ghi file dùng chung ở `shared/file_io/`, một instance cho toàn server.
- Bổ sung quy tắc thêm tool/feature, giữ contract CSV, kiểm tra trùng tên và ownership ghi file giữa các feature; cập nhật checklist phase tương ứng. Các feature JSON/filesystem chỉ là ví dụ mở rộng, chưa được triển khai.
