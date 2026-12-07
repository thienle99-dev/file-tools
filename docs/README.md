# Tài liệu File Tools

Prototype CSV Editor bằng Rust + Polars đã chạy end-to-end qua MCP; benchmark Phase 1 đã đo workload load/filter/edit/history/save cho Rust MCP, Rust engine, Python + Polars và baseline pandas tương đương. Lần đo 7 (2026-12-03) thay lần đo 6 sau review độc lập: cổng vs pandas đạt qua latency (86–93%); cổng vs Python + Polars đạt qua RSS ở 100 MB (34–37%) nhưng không đạt ở 500 MB (16%). Còn mở: review độc lập lần đo 7 và quyết định cổng 2 ở 500 MB.

## Tài liệu chính

- [Plan tổng thể](csv-rust-migration-plan.md): mục tiêu, tương thích, benchmark, kiến trúc và điều kiện hoàn thành.
- [Technical stack và packages](technical-stack.md): crate Rust, feature flags, mapping công cụ CSV, toolchain và test/benchmark dependencies.
- [Cấu trúc project](project-structure.md): tổ chức theo `features/`, trách nhiệm module, hướng phụ thuộc và cách thêm tool/nhóm mới.
- [Bản đồ tool và performance](visuals/performance-and-tools.html): sơ đồ 170 tool theo feature, chart latency/RSS/startup/multi-session và đối chiếu ngưỡng quyết định (bản PNG: [performance-and-tools.png](visuals/performance-and-tools.png)).
- [Changelog](../CHANGELOG.md): các thay đổi đã thực hiện trong project.

## Artifact Phase 0

- [Kiểm kê source](contracts/source-inventory.md): source commit, môi trường baseline, bản đồ module, 39 tools, resources/prompts, cấu hình, CLI.
- [Compatibility matrix](contracts/compatibility-matrix.md): input/output/session/history/file cho từng tool, phân loại D/A/U/F, khác biệt có chủ đích, contract cấu hình runtime.
- [Known bugs](contracts/known-bugs.md): 81 bug đã xác minh, kèm cách xác minh và bug liên quan.
- [Behavior contract](contracts/behavior-contract.md): auto-save, undo/redo, file conflict, công thức, HTTP, JSON, preview, tên cột, retention, timer, và 58 fixture bắt buộc.
- [Grammar công thức](contracts/formula-grammar.md): kiểm kê cú pháp đang dùng, grammar đóng, hàm hỗ trợ, quy tắc null/dtype, mã lỗi và fixture F-19…F-21.
- [Báo cáo baseline](benchmarks/phase-0-baseline-report.md): baseline nguyên trạng, baseline tương đương chức năng, provenance, ngưỡng cổng quyết định.
- [Báo cáo performance Phase 1](benchmarks/phase-1-performance.md): đo bốn cấu hình (Rust qua MCP, Rust engine trực tiếp, Python + Polars, baseline pandas) trên 10 MB, 100 MB và 500 MB, phân tích và giới hạn.
- [Quyết định Phase 0](decisions/phase-0-decisions.md): 10 quyết định kỹ thuật kèm tradeoff và việc còn mở.
- [Quyết định Phase 1](decisions/phase-1-decisions.md): D-14 chốt cổng Phase 1 đạt một phần (vs pandas đạt qua latency; vs Python + Polars đạt ở 100 MB, không đạt ở 500 MB), kèm tradeoff và việc còn mở.
- [Review độc lập baseline patch](reviews/phase-0-baseline-patch-review.md): 8 finding Major + 2 Minor, kết luận chưa chấp nhận patch.
- [Audit đối kháng baseline patch lần hai](reviews/phase-0-patch-second-audit.md): 3 lỗi thêm (TTL không dọn, double-wrap load content, eviction lock); review độc lập lần hai đã xác nhận 2026-12-01, còn B-01/B-02 mở.
- [Audit đối kháng harness Phase 1](reviews/phase-1-harness-audit.md): 1 lỗi nghiêm trọng trong harness nhiều session (lock tuần tự hoá), đã sửa; không thay thế review độc lập.
- [Xử lý review](reviews/phase-0-patch-fixes.md): cách sửa từng finding và fixture hồi quy R-01…R-10.
- [Self-review](reviews/phase-0-self-review.md): 6 lỗi trong đợt sửa trước, fixture hồi quy S-01…S-06. Không thay thế review độc lập.
- [Review patch baseline](reviews/phase-0-baseline-patch-review.md): kết luận review tĩnh, findings và điều kiện nghiệm thu lại.
- Patch, verify, baseline worker và generator: `benchmarks/python/baseline_patch.py`, `benchmarks/python/verify_patch.py`, `benchmarks/python/bench_worker_pandas.py`, `benchmarks/generate_fixtures.py`.

## Các phase

| Phase | Tài liệu | Phụ thuộc | Trạng thái |
| --- | --- | --- | --- |
| 0 | [Contract và baseline](phases/phase-0-contract-baseline.md) | Source Python và commit tham chiếu | Review độc lập lần hai đã xác nhận (2026-12-01); mọi finding đã sửa với fixture phủ; còn fixture MCP/restart (F-17, F-18, F-29) thuộc phase sau |
| 1 | [Prototype một luồng hoàn chỉnh](phases/phase-1-prototype.md) | Phase 0 nghiệm thu | Prototype và benchmark một phần đã có; cổng quyết định còn đóng |
| 2 | [Hoàn thiện engine và persistence](phases/phase-2-engine-persistence.md) | Phase 1 quyết định tiếp tục | Chưa bắt đầu |
| 3 | [Analytics, validation và MCP parity](phases/phase-3-mcp-parity.md) | Phase 2 nghiệm thu | Chưa bắt đầu |
| 4 | [Kiểm chứng và phát hành](phases/phase-4-release.md) | Phase 3 nghiệm thu | Chưa bắt đầu |

## Cách cập nhật

- Mỗi phase giữ checklist công việc và nghiệm thu của chính nó. Khi hoàn tất, ghi bằng chứng như lệnh chạy, commit, đường dẫn báo cáo và kết quả trước khi đổi trạng thái.
- Plan tổng thể giữ quyết định và quy tắc chung; cập nhật bảng trạng thái ở plan khi trạng thái phase thay đổi.
- Changelog ghi thay đổi đã làm. Các việc dự kiến tiếp tục nằm trong checklist phase.
- Lưu artifact contract, benchmark và quyết định phát sinh vào `docs/contracts/`, `docs/benchmarks/`, `docs/decisions/`. Cả ba đã có nội dung từ Phase 0.
