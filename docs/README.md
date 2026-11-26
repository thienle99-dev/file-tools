# Tài liệu File Tools

Kế hoạch port CSV Editor từ Python sang Rust + Polars. Hiện tại project mới có tài liệu; chưa triển khai Rust hoặc chạy benchmark.

## Tài liệu chính

- [Plan tổng thể](csv-rust-migration-plan.md): mục tiêu, tương thích, benchmark, kiến trúc và điều kiện hoàn thành.
- [Technical stack và packages](technical-stack.md): crate Rust, feature flags, mapping công cụ CSV, toolchain và test/benchmark dependencies.
- [Cấu trúc project](project-structure.md): tổ chức theo `features/`, trách nhiệm module, hướng phụ thuộc và cách thêm tool/nhóm mới.
- [Changelog](../CHANGELOG.md): các thay đổi đã thực hiện trong project.

## Các phase

| Phase | Tài liệu | Phụ thuộc |
| --- | --- | --- |
| 0 | [Contract và baseline](phases/phase-0-contract-baseline.md) | Source Python và commit tham chiếu |
| 1 | [Prototype một luồng hoàn chỉnh](phases/phase-1-prototype.md) | Phase 0 nghiệm thu |
| 2 | [Hoàn thiện engine và persistence](phases/phase-2-engine-persistence.md) | Phase 1 quyết định tiếp tục |
| 3 | [Analytics, validation và MCP parity](phases/phase-3-mcp-parity.md) | Phase 2 nghiệm thu |
| 4 | [Kiểm chứng và phát hành](phases/phase-4-release.md) | Phase 3 nghiệm thu |

## Cách cập nhật

- Mỗi phase giữ checklist công việc và nghiệm thu của chính nó. Khi hoàn tất, ghi bằng chứng như lệnh chạy, commit, đường dẫn báo cáo và kết quả trước khi đổi trạng thái.
- Plan tổng thể giữ quyết định và quy tắc chung; cập nhật bảng trạng thái ở plan khi trạng thái phase thay đổi.
- Changelog ghi thay đổi đã làm. Các việc dự kiến tiếp tục nằm trong checklist phase.
- Lưu artifact contract, benchmark và quyết định phát sinh vào `docs/contracts/`, `docs/benchmarks/`, `docs/decisions/` khi thực sự có nội dung; hiện chưa tạo các thư mục này.
