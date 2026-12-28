# File Tools — Roadmap Phase 5–10

Mục tiêu là xử lý dữ liệu và tự động hóa báo cáo trên máy local bằng Rust, Polars và MCP. Các tool trong kế hoạch là API dự kiến. Xem [catalog](tool-catalog.md) để tra cứu các tool đã đăng ký.

## Tiến độ

| Phase | Kế hoạch | Phụ thuộc | Ưu tiên | Trạng thái |
| --- | --- | --- | --- | --- |
| 5 | [Bảo toàn dữ liệu, tài nguyên và tìm kiếm tool](phases/phase-5-core-improvements.md) | 4 | P0 | Hoàn tất (2026-12-25) |
| 6 | [Kết nối và xử lý dữ liệu](phases/phase-6-data-engineering.md) | 5 | P0 | Đang thực hiện (4/7 mục) |
| 7 | [Excel nâng cao](phases/phase-7-excel-advanced.md) | 5 | P1 | Đề xuất |
| 8 | [Power BI nâng cao](phases/phase-8-powerbi-advanced.md) | 5 | P1 | Đề xuất |
| 9 | [Word, PowerPoint và PDF](phases/phase-9-document-tools.md) | 6 và 7 | P2 | Đề xuất |
| 10 | [SQLite, hình ảnh và định dạng mở rộng](phases/phase-10-extended-formats.md) | 5 | P2 | Đề xuất |

```mermaid
flowchart LR
    P5 --> P6
    P5 --> P7
    P5 --> P8
    P6 --> P9
    P7 --> P9
    P5 --> P10
```

Ưu tiên P0 cho nền tảng và xử lý dữ liệu. Phase 9 dùng session của Phase 6 và lớp OOXML của Phase 7. Phase 8 và 10 có thể triển khai độc lập sau Phase 5.

## Quy ước triển khai

- Chia PR theo nhóm tính năng trong checklist. Đăng ký DTO, adapter MCP và service theo [cấu trúc dự án](project-structure.md). Giữ tương thích với client cũ.
- Dùng PathGuard cho đường dẫn mới, WriteCoordinator và ghi nguyên tử cho file. SQLite dùng transaction của database. Tool chỉnh tài liệu mới mặc định `dry_run: true`.
- Chuyển dữ liệu giữa các module bằng snapshot trong bộ nhớ. Đặt giới hạn trước khi cấp phát lớn. Tách dependency native tùy chọn bằng Cargo feature khi khả thi.
- Cập nhật trạng thái ở bảng trên và file phase cùng lúc. Ghi lệnh, kết quả, commit và liên kết bằng chứng trước khi đánh dấu hoàn tất.

## Nghiệm thu chung cho từng phase

- [ ] Unit test và integration test qua MCP, gồm discovery, schema và client cũ.
- [ ] Kiểm tra hủy, rollback, xung đột ghi, giới hạn bộ nhớ và kích thước đầu vào theo từng thao tác.
- [ ] Chạy `cargo fmt --all -- --check`, `cargo clippy --locked --all-targets -- -D warnings` và `cargo test --locked --release`.
- [ ] Đối chiếu benchmark trước và sau khi thay đổi hiệu năng. Lưu cấu hình và artifact mới, giữ nguyên baseline frozen.
- [ ] Xác nhận CI Linux, macOS, Windows và các backend được công bố.
- [ ] Cập nhật README, catalog, contract và changelog cho phần đã triển khai.

[Mục lục tài liệu](README.md)
