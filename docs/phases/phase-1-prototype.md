# Phase 1 — Prototype một luồng hoàn chỉnh

Trạng thái: **luồng CSV prototype chạy end-to-end qua MCP; benchmark load/filter/add/undo/redo/save/sort/group đã đo cho Rust, Python + Polars và pandas tương đương ở 10/100/500 MB, kèm đo startup, luồng edit/undo/redo/save liên tục qua stdio và nhiều session độc lập. Lần đo 7 (2026-12-03) thay lần đo 6 sau review độc lập: provenance nhất quán, RSS-reduction tính từ đúng artifact, sort sau tối ưu có artifact thật (500 MB engine 255.62 ms), startup đo pandas đã patch, nhiều session cùng workload. Cổng vs pandas đạt qua luồng liên tục (giảm 86–93% latency); vs Python + Polars đạt qua RSS ở 100 MB (34–37%) nhưng không đạt ở 500 MB (16%). Chưa có công thức cột; server chưa scale theo session trong một process.**
Tham chiếu: [Plan tổng thể](../csv-rust-migration-plan.md) · [Cấu trúc project](../project-structure.md).

## Điều kiện bắt đầu

Phase 0 đã chốt contract, fixture correctness và baseline pandas tương đương chức năng. Dùng cùng quy tắc dữ liệu và lưu file để so sánh Rust MCP, Rust engine, Python + Polars và pandas.

## Công việc

- [x] Chốt phiên bản/toolchain, feature flags và lockfile theo [Technical stack](../technical-stack.md); khởi tạo một Rust package, rmcp, Polars và stdio; đặt adapter/service/engine/session/history/auto-save CSV dưới `features/csv/`. → `Cargo.toml`, `rust-toolchain.toml`, `Cargo.lock`; versions ở [Technical stack §9](../technical-stack.md#9-kết-quả-chốt-stack-thực-tế-phase-1).
- [x] Implement load, thông tin session, filter, sửa cột, undo/redo, CSV save và close. Kiểm tra preview tối đa 5 dòng và semantics filter OR theo fixture Phase 0. Test ID hết hạn/không tồn tại và load lỗi khi registry đã đầy. → 18 tool CSV; `tests/csv_flow.rs` 8 ca.
- [x] Implement sort nhiều cột và group count/sum/mean đủ chạy workload bắt buộc. Group đi qua mutation path và undo khôi phục bảng trước group. → `engine/transformations.rs`; test `sort_and_group_work`; benchmark sort/group trong `run.py`, `bench.rs`, `bench_worker.py`, `bench_worker_pandas.py`.
- [x] Giữ auto-save tắt cho session mới. Bật after-operation/overwrite tường minh trong ca benchmark tương ứng, kể cả undo/redo, và chờ lưu hoàn tất. Test mutation mặc định giữ nguyên file nguồn. → `features/csv/autosave/`; `configure_auto_save` + `get_auto_save_status`; `tests/autosave_flow.rs` 7 ca.
- [x] Giới hạn tài nguyên, khóa mutation theo session và dùng cùng luồng đóng cho close, TTL, eviction và shutdown; tạo coordinator ở `shared/file_io/` và inject một instance từ `main.rs`, owner phân biệt theo feature và session/request. Test conflict giữa hai session, các owner khác feature và thay đổi ngoài. Kiểm tra export một lần nhả quyền sau khi ghi. Chặn writer thứ hai khi request bị hủy hoặc session đang đóng mà tác vụ ghi còn chạy. → `SessionManager` có TTL, quota, eviction, `close_all`; coordinator có test conflict.
- [x] Tạo prototype Python + Polars và đo baseline pandas đã sửa với workload load/filter/add/undo/redo/save, cùng chính sách history, fingerprint, auto-save và durability. → `benchmarks/python/polars_proto.py`, `bench_worker_pandas.py`; pandas baseline qua exact correctness riêng cho auto-save bật/tắt ở 10/100/500 MB; mọi cấu hình có 0 invalid run trong phép đo. Artifact `phase-1-benchmark-2026-12-01T114809957605000.json`.
- [x] Đọc và kiểm tra cấu hình hiệu lực khi khởi động theo [contract cấu hình](../csv-rust-migration-plan.md#contract-cấu-hình-runtime). Test file đúng trần/vượt 1 byte, hết TTL bằng đồng hồ kiểm thử, và quota nhỏ. Kiểm tra biến sai làm process thoát khác 0, báo đúng tên biến trên stderr trước khi nhận MCP. → `src/config.rs` + test; trần file áp dụng thật trong `load_csv`.
- [x] Thiết lập kiểm tra trùng tên trước khi chèn route ở server. Dùng hai đăng ký giả lập trùng tên để kiểm tra lỗi khởi động. → `src/server.rs::check_unique` + test.
- [x] Chạy correctness trước, benchmark đủ bộ workload bắt buộc ở mục 4 rồi ghi quyết định tiếp tục hoặc dừng. **Đã đo load/filter/add/undo/redo/save/sort/group cho bốn cấu hình ở 10/100/500 MB, đo startup, luồng edit/undo/redo/save liên tục qua stdio, và nhiều session độc lập; còn review độc lập. Cổng vs pandas đạt qua luồng liên tục (giảm 86–93% latency); vs Python + Polars đạt qua RSS. Sort đã tối ưu eager→lazy (1168→245 ms ở 500 MB). Nhiều session: server scale hạn chế theo session trong một process (đỉnh 19.5 sess/s ở N=2).** Xem [báo cáo performance](../benchmarks/phase-1-performance.md) và [audit harness](../reviews/phase-1-harness-audit.md).

## Đầu ra

- Prototype Rust và Python + Polars chạy cùng bộ workload bắt buộc tại mục 4 của plan.
- Báo cáo correctness, latency, peak RSS và throughput. Báo riêng thời gian xử lý dữ liệu, kiểm tra conflict/fingerprint và ghi file.
- Quyết định tiếp tục/dừng kèm tradeoff; nếu tiếp tục vì deployment/startup, ghi lý do và số liệu.

## Điều kiện nghiệm thu

- [x] Cả ba cấu hình tương đương chức năng vượt correctness trước khi đo; test bao gồm giữa checkpoint và qua ranh giới checkpoint. (pandas exact validation đạt cả 6 block ở lần đo 7; `verify_polars.py` 18/18; `cross_check.py` 8/8.)
- [x] Auto-save bật/tắt được đo riêng; khi bật phải chờ hoàn tất mọi lần ghi trong workload. (Rust MCP kiểm file nguồn sau redo khớp số dòng/cột khi auto-save bật.)
- [x] Sort nhiều cột, group count/sum/mean và luồng edit/undo/redo/save được đo ở các cỡ dữ liệu đã chốt. Báo byte phản hồi MCP và xác nhận schema/giới hạn preview giống nhau ở cả ba cấu hình tương đương. (Sort/group đo ở 10/100/500 MB; preview 5 dòng đồng nhất.)
- [x] Hai session cùng đích ghi và file bị sửa ngoài trả conflict theo chính sách; dữ liệu chưa lưu vẫn còn trong session. Coordinator từ chối hai owner khác feature ghi cùng đích; dùng owner giả lập để test, chưa triển khai feature mới. (Fixture F-14/F-15 + test Rust.)
- [x] Áp dụng ngưỡng theo từng ca chính với cả baseline pandas và Python + Polars. Ghi riêng OOM, tỷ lệ không tính được và lý do của mỗi ngoại lệ theo plan. (Cổng vs pandas đạt qua latency; vs Python + Polars đạt một phần — xem [quyết định D-14](../decisions/phase-1-decisions.md).)

## Điều hướng

[Phase 0](phase-0-contract-baseline.md) · [Phase 2](phase-2-engine-persistence.md)
