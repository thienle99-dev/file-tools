# Phase 4 — Kiểm chứng và phát hành

Trạng thái: đang thực hiện (2026-12-22). Đã có test bổ sung, CI workflow, hướng dẫn cài đặt/chuyển đổi/rollback và benchmark lại trên binary đủ tính năng (chỉ cấu hình Rust); còn differential test Python/Rust, đối chiếu baseline pandas/Polars và chạy CI thật.

## Điều kiện bắt đầu

Phase 3 đã hoàn thiện mapping public API. Có binary đủ tính năng để đo lại và xác định các nền tảng phát hành.

## Công việc

- [x] Unit test cho quy tắc dữ liệu. Differential test Python/Rust: **chưa làm** — checkout Python `csv-editor` không nằm trong repo này; cần chạy ở môi trường có cả hai nguồn.
- [x] Test undo/redo qua nhiều checkpoint (`undo_restores_exactly_one_step`, `restart_recovery_edit_undo_redo`), redo branch (`redo_branch_is_cleared_by_new_mutation`), concurrent mutation (`concurrent_mutations_on_one_session_serialize`), save lỗi (`autosave_failure_reports_dirty_revision`), hai session cùng đích ghi (`second_owner_gets_conflict`), file bị sửa bên ngoài (`detects_external_modification`).
- [x] Integration test MCP trên stdio và HTTP; stdout chỉ chứa protocol (`stdout_carries_only_protocol_data_at_debug_log_level`); khởi động từ chối tool trùng tên (`check_unique` + unit test); mọi feature ghi file dùng chung `WriteCoordinator`.
- [ ] Chạy lại benchmark với bản đủ tính năng và cùng đảm bảo history/auto-save — **đã đo lại Rust engine và Rust MCP (2026-12-22), 0 invalid run trên 96 ca**; xem [báo cáo Phase 4](../benchmarks/phase-4-benchmark.md). **Còn mở:** baseline pandas và Python + Polars không còn trong harness (`--configs` chỉ nhận `rust_engine`/`rust`) nên phần đối chiếu cổng chưa tính lại được; peak RSS engine không tái lập giữa hai lần đo cùng binary.
- [x] CI gồm format, lint, tests và release build trên Linux/macOS/Windows (`.github/workflows/ci.yml`). Chưa chạy thật trên GitHub Actions; smoke test binary nằm trong workflow.
- [x] Hướng dẫn cài đặt, cấu hình client, chuyển đổi và rollback: [docs/guides/install-and-migration.md](../guides/install-and-migration.md). Ghi rõ auto-save mặc định tắt và phạm vi HTTP loopback.

## Đầu ra

- Báo cáo kiểm chứng và benchmark của bản đủ tính năng.
- Binary theo OS/architecture đã chọn, kèm hướng dẫn cài đặt và cấu hình client.
- Hướng dẫn chuyển đổi/rollback, release notes và changelog phản ánh đúng thay đổi đã kiểm chứng.

## Điều kiện nghiệm thu

- [ ] Các điều kiện hoàn thành tại mục 8 của plan đều có bằng chứng hoặc ngoại lệ có chủ đích được ghi rõ.
- [ ] Chạy lại benchmark cùng đảm bảo history/auto-save; báo riêng thay đổi so với prototype. → Rust đã đo lại ([báo cáo](../benchmarks/phase-4-benchmark.md)); đối chiếu baseline pandas/Polars còn mở.
- [ ] CI format/lint/tests/release build đạt trên nền tảng dự kiến hỗ trợ.
- [ ] Kiểm tra cài đặt và chạy MCP bằng binary phát hành, đồng thời xác minh đường rollback sang Python.
- [ ] Changelog chỉ ghi tính năng đã hoàn thành và kiểm chứng, không đưa checklist dự kiến vào mục đã phát hành.

## Điều hướng

[Phase 3](phase-3-mcp-parity.md) · [Điều kiện hoàn thành](../csv-rust-migration-plan.md#8-điều-kiện-hoàn-thành)
