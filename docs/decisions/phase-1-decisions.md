# Quyết định Phase 1

Trạng thái: quyết định cổng Phase 1 sau lần đo 7 (2026-12-03), kèm tradeoff và việc còn mở.  
Tham chiếu: [Plan](../csv-rust-migration-plan.md) · [Báo cáo performance Phase 1](../benchmarks/phase-1-performance.md) · [Quyết định Phase 0](phase-0-decisions.md).

## D-14 — Chấp nhận cổng Phase 1 đạt một phần

**Quyết định:** chốt Phase 1 với kết quả lần đo 7: cổng vs pandas tương đương **đạt** qua latency (luồng liên tục qua stdio giảm 86–93%); cổng vs Python + Polars **đạt một phần** — đạt qua RSS ở 100 MB (34–37%) nhưng **không đạt ở 500 MB** (16.2% < 20%). Chấp nhận đạt một phần (100 MB) thay vì chặn Phase 1 để cải thiện RSS 500 MB.

**Lý do:**

- Cổng vs pandas — baseline hợp lệ cho quyết định port — đạt rõ ràng qua latency với biên lớn (86–93%), cả auto-save bật và tắt, ở cả 100 MB và 500 MB.
- Cổng vs Python + Polars chỉ là ngưỡng tham chiếu "cùng engine khác ngôn ngữ". Rust dùng cùng engine Polars nhưng chậm hơn ở tầng engine do đường đọc/ghi và chi phí fingerprint BLAKE3; lợi thế của Rust nằm ở RSS và startup, không phải latency engine.
- RSS 500 MB (16.2%) sát ngưỡng 20% và chịu ảnh hưởng của bất đối xứng vòng đời process (Python đo 13 lượt trong một process, Rust MCP spawn process mới mỗi lượt). Cải thiện RSS 500 MB là việc của Phase 2 (tối ưu bộ nhớ engine, giới hạn Polars thread pool), không nên chặn prototype.

**Tradeoff:** chấp nhận một kết luận cổng "đạt một phần" thay vì "đạt toàn bộ". Nếu sau này cần tuyên bố Rust thắng Polars Python ở mọi cỡ, phải cải thiện RSS 500 MB và đo lại.

**Hệ quả:**

- Phase 1 được coi là hoàn tất prototype; các hạng mục cải thiện hiệu năng (RSS 500 MB, concurrency nhiều session) chuyển sang Phase 2.
- Báo cáo performance ghi trung thực cổng 2 chỉ đạt ở 100 MB; không phóng đại thành "đạt toàn bộ".

## Việc còn mở

| # | Việc | Chặn gì / trạng thái |
| --- | --- | --- |
| O-09 | Review độc lập số liệu/harness lần đo 7 | Xác nhận độc lập trước khi dùng cho quyết định cuối |
| O-10 | Cải thiện RSS 500 MB vs Python + Polars (16.2% → ≥20%) | Chỉ chặn tuyên bố cổng 2 đạt toàn bộ; D-14 chấp nhận kết quả Phase 1 đạt một phần |
| O-11 | Cải thiện concurrency nhiều session (spawn_blocking, giới hạn Polars thread pool) | Mutation chuyển sang `spawn_blocking`; Polars có thể giới hạn bằng `POLARS_MAX_THREADS`. Benchmark throughput sau thay đổi vẫn cần chạy |
| O-12 | Tăng lên ≥30 lượt nếu báo p95 | Độ chính xác p95 |

## Điều hướng

[Mục lục](../README.md) · [Plan](../csv-rust-migration-plan.md) · [Báo cáo performance Phase 1](../benchmarks/phase-1-performance.md) · [Phase 1](../phases/phase-1-prototype.md)
