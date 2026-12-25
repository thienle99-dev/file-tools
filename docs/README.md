# Tài liệu File Tools

File Tools chạy các thao tác CSV, workbook và định dạng dữ liệu qua MCP. Benchmark hiện hành báo cáo kết quả riêng cho Rust MCP và Rust engine; artifacts cũ được giữ làm hồ sơ lịch sử.

## Tài liệu chính

- [Plan tổng thể](csv-rust-migration-plan.md): mục tiêu, tương thích, benchmark, kiến trúc và điều kiện hoàn thành.
- [Technical stack và packages](technical-stack.md): crate Rust, feature flags, mapping công cụ CSV, toolchain và test/benchmark dependencies.
- [Cấu trúc project](project-structure.md): tổ chức theo `features/`, trách nhiệm module, hướng phụ thuộc và cách thêm tool/nhóm mới.
- [Bản đồ tool và performance](visuals/performance-and-tools.html): snapshot Phase 1 (artifact 2026-12-03, git `7ddcabc`) — sơ đồ 182 tool theo feature lúc đó, chart latency/RSS/startup/multi-session và đối chiếu ngưỡng quyết định (bản PNG: [performance-and-tools.png](visuals/performance-and-tools.png)). Catalog hiện hành có 259 tool / 12 nhóm, xem [tool catalog](tool-catalog.md).
- [Changelog](../CHANGELOG.md): các thay đổi đã thực hiện trong project.

## Artifact Phase 0

- [Kiểm kê source](contracts/source-inventory.md): source commit, môi trường baseline, bản đồ module, 39 tools, resources/prompts, cấu hình, CLI.
- [Compatibility matrix](contracts/compatibility-matrix.md): input/output/session/history/file cho từng tool, phân loại D/A/U/F, khác biệt có chủ đích, contract cấu hình runtime.
- [Đối chiếu parity Rust](contracts/rust-parity.md): so schema/output của 39 tool CSV với matrix và ghi khác biệt có chủ đích.
- [Known bugs](contracts/known-bugs.md): 81 bug đã xác minh, kèm cách xác minh và bug liên quan.
- [Behavior contract](contracts/behavior-contract.md): auto-save, undo/redo, file conflict, công thức, HTTP, JSON, preview, tên cột, retention, timer, và 58 fixture bắt buộc.
- [Grammar công thức](contracts/formula-grammar.md): kiểm kê cú pháp đang dùng, grammar đóng, hàm hỗ trợ, quy tắc null/dtype, mã lỗi và fixture F-19…F-21.
- [Báo cáo baseline](benchmarks/phase-0-baseline-report.md): baseline nguyên trạng, baseline tương đương chức năng, provenance, ngưỡng cổng quyết định.
- [Hồ sơ performance Phase 1](benchmarks/phase-1-performance.md): lưu kết quả và giới hạn của đợt đo cũ; benchmark hiện hành chỉ chạy cấu hình Rust.
- [Báo cáo benchmark Phase 4](benchmarks/phase-4-benchmark.md): đo lại Rust engine và Rust MCP trên binary đủ tính năng (2026-12-22), 0 invalid run; ghi rõ phần đối chiếu baseline pandas/Polars còn mở.
- [Quyết định Phase 0](decisions/phase-0-decisions.md): 10 quyết định kỹ thuật kèm tradeoff và việc còn mở.
- [Quyết định Phase 1](decisions/phase-1-decisions.md): hồ sơ quyết định và tradeoff trong giai đoạn prototype.
- [Review độc lập baseline patch](reviews/phase-0-baseline-patch-review.md): 8 finding Major + 2 Minor, kết luận chưa chấp nhận patch.
- [Audit đối kháng baseline patch lần hai](reviews/phase-0-patch-second-audit.md): 3 lỗi thêm (TTL không dọn, double-wrap load content, eviction lock); review độc lập lần hai đã xác nhận 2026-12-01, còn B-01/B-02 mở.
- [Audit đối kháng harness Phase 1](reviews/phase-1-harness-audit.md): 1 lỗi nghiêm trọng trong harness nhiều session (lock tuần tự hoá), đã sửa; không thay thế review độc lập.
- [Xử lý review](reviews/phase-0-patch-fixes.md): cách sửa từng finding và fixture hồi quy R-01…R-10.
- [Self-review](reviews/phase-0-self-review.md): 6 lỗi trong đợt sửa trước, fixture hồi quy S-01…S-06. Không thay thế review độc lập.
- [Review patch baseline](reviews/phase-0-baseline-patch-review.md): kết luận review tĩnh, findings và điều kiện nghiệm thu lại.
- Scripts benchmark và tạo fixture hiện hành nằm trong `benchmarks/`.

## Các phase

| Phase | Tài liệu | Phụ thuộc | Trạng thái |
| --- | --- | --- | --- |
| 0 | [Contract và baseline](phases/phase-0-contract-baseline.md) | Source Python và commit tham chiếu | Review độc lập lần hai đã xác nhận (2026-12-01); mọi finding đã sửa với fixture phủ; còn fixture MCP/restart (F-17, F-18, F-29) thuộc phase sau |
| 1 | [Prototype một luồng hoàn chỉnh](phases/phase-1-prototype.md) | Phase 0 nghiệm thu | Prototype và benchmark một phần đã có; cổng quyết định còn đóng |
| 2 | [Hoàn thiện engine và persistence](phases/phase-2-engine-persistence.md) | Phase 1 quyết định tiếp tục | Hoàn tất implementation và nghiệm thu correctness (2026-12-07); O-10/O-11 còn là follow-up performance |
| 3 | [Analytics, validation và MCP parity](phases/phase-3-mcp-parity.md) | Phase 2 nghiệm thu | Hoàn tất implementation và nghiệm thu (2026-12-08): analytics/validation/parity/HTTP/cancellation |
| 4 | [Kiểm chứng và phát hành](phases/phase-4-release.md) | Phase 3 nghiệm thu | Đang thực hiện (2026-12-17): test bổ sung, CI workflow và hướng dẫn cài đặt/chuyển đổi/rollback đã có; còn differential test, benchmark và chạy CI thật |

## [Roadmap Phase 5–10](roadmap.md)

| Phase | Kế hoạch | Phụ thuộc | Ưu tiên | Trạng thái |
| --- | --- | --- | --- | --- |
| 5 | [Bảo toàn dữ liệu, tài nguyên và tìm kiếm tool](phases/phase-5-core-improvements.md) | 4 | P0 | Đề xuất |
| 6 | [Kết nối và xử lý dữ liệu](phases/phase-6-data-engineering.md) | 5 | P0 | Đề xuất |
| 7 | [Excel nâng cao](phases/phase-7-excel-advanced.md) | 5 | P1 | Đề xuất |
| 8 | [Power BI nâng cao](phases/phase-8-powerbi-advanced.md) | 5 | P1 | Đề xuất |
| 9 | [Word, PowerPoint và PDF](phases/phase-9-document-tools.md) | 6 và 7 | P2 | Đề xuất |
| 10 | [SQLite, hình ảnh và định dạng mở rộng](phases/phase-10-extended-formats.md) | 5 | P2 | Đề xuất |

## Kế hoạch mở rộng

- [Kế hoạch hỗ trợ PBIR cho Report Layout](pbir-report-tools-plan.md) (đề xuất).
- [Kế hoạch encoding khi import CSV/TSV](csv-import-encoding-plan.md) (đề xuất).
- [Kế hoạch đọc semantic model nhúng trong PBIX](pbix-model-extraction-plan.md) (đề xuất; cần feasibility spike).
- [Mở rộng tính năng CSV](feature-expansion-plans.md): đối chiếu bảng theo khóa, import JSONL/TSV/Parquet, join và pivot (đã triển khai).
- [MCP tools YAML/TOML](yaml-toml-tools-plan.md): nhóm `yaml_toml` với `read_yaml`, `patch_yaml`, `read_toml`, `patch_toml` (đã triển khai).
- [MCP tools quản lý file](filesystem-tools-plan.md): nhóm `filesystem` với allowlist `FILE_ALLOWED_ROOTS` (đã triển khai).
- [MCP tools PDF](pdf-tools-plan.md): đọc thông tin, trích xuất văn bản theo trang và tìm kiếm nội dung PDF (chỉ đọc, đã triển khai).

## Cách cập nhật

- Mỗi phase giữ checklist công việc và nghiệm thu của chính nó. Khi hoàn tất, ghi bằng chứng như lệnh chạy, commit, đường dẫn báo cáo và kết quả trước khi đổi trạng thái.
- Plan tổng thể giữ quyết định và quy tắc chung; cập nhật bảng trạng thái ở plan khi trạng thái phase thay đổi.
- Changelog ghi thay đổi đã làm. Các việc dự kiến tiếp tục nằm trong checklist phase.
- Lưu artifact contract, benchmark và quyết định phát sinh vào `docs/contracts/`, `docs/benchmarks/`, `docs/decisions/`. Cả ba đã có nội dung từ Phase 0.
