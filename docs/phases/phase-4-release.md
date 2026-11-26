# Phase 4 — Kiểm chứng và phát hành

Trạng thái: chưa bắt đầu.  
Tham chiếu: [Plan tổng thể](../csv-rust-migration-plan.md) · [Cấu trúc project](../project-structure.md).

## Điều kiện bắt đầu

Phase 3 đã hoàn thiện mapping public API. Có binary đủ tính năng để đo lại và xác định các nền tảng phát hành.

## Công việc

- [ ] Unit test cho quy tắc dữ liệu; differential test Python/Rust cho contract hợp lệ.
- [ ] Test undo/redo qua nhiều checkpoint, redo branch, concurrent mutation, save lỗi, hai session cùng đích ghi và file bị sửa bên ngoài.
- [ ] Integration test MCP trên stdio và HTTP, không ghi log vào stdout stdio; xác minh khởi động từ chối tool trùng tên trước khi router chèn route và mọi feature ghi file dùng cùng coordinator.
- [ ] Chạy lại benchmark với bản đủ tính năng và cùng đảm bảo history/auto-save.
- [ ] CI gồm format, lint, tests và release build; kiểm tra binary trên từng OS/architecture dự kiến hỗ trợ.
- [ ] Viết hướng dẫn cài đặt, cấu hình client, chuyển đổi và rollback. Ghi rõ mặc định auto-save mới cùng phạm vi HTTP loopback cho người dùng cục bộ.

## Đầu ra

- Báo cáo kiểm chứng và benchmark của bản đủ tính năng.
- Binary theo OS/architecture đã chọn, kèm hướng dẫn cài đặt và cấu hình client.
- Hướng dẫn chuyển đổi/rollback, release notes và changelog phản ánh đúng thay đổi đã kiểm chứng.

## Điều kiện nghiệm thu

- [ ] Các điều kiện hoàn thành tại mục 8 của plan đều có bằng chứng hoặc ngoại lệ có chủ đích được ghi rõ.
- [ ] Chạy lại benchmark cùng đảm bảo history/auto-save; báo riêng thay đổi so với prototype.
- [ ] CI format/lint/tests/release build đạt trên nền tảng dự kiến hỗ trợ.
- [ ] Kiểm tra cài đặt và chạy MCP bằng binary phát hành, đồng thời xác minh đường rollback sang Python.
- [ ] Changelog chỉ ghi tính năng đã hoàn thành và kiểm chứng, không đưa checklist dự kiến vào mục đã phát hành.

## Điều hướng

[Phase 3](phase-3-mcp-parity.md) · [Điều kiện hoàn thành](../csv-rust-migration-plan.md#8-điều-kiện-hoàn-thành)
