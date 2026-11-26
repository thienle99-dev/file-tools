# Phase 1 — Prototype một luồng hoàn chỉnh

Trạng thái: chưa bắt đầu.  
Tham chiếu: [Plan tổng thể](../csv-rust-migration-plan.md) · [Cấu trúc project](../project-structure.md).

## Điều kiện bắt đầu

Phase 0 đã chốt contract, fixture correctness và baseline pandas tương đương chức năng. Dùng cùng quy tắc dữ liệu và lưu file để so sánh ba cấu hình.

## Công việc

- [ ] Chốt phiên bản/toolchain, feature flags và lockfile theo [Technical stack](../technical-stack.md); khởi tạo một Rust package, rmcp, Polars và stdio; đặt adapter/service/engine/session/history/auto-save CSV dưới `features/csv/`.
- [ ] Implement load, thông tin session, filter, sửa cột, undo/redo, CSV save và close.
- [ ] Implement sort nhiều cột và group count/sum/mean đủ chạy workload bắt buộc. Group đi qua mutation path và undo khôi phục bảng trước group.
- [ ] Giữ auto-save tắt cho session mới. Bật after-operation/overwrite tường minh trong ca benchmark tương ứng, kể cả undo/redo, và chờ lưu hoàn tất. Test mutation mặc định giữ nguyên file nguồn.
- [ ] Giới hạn tài nguyên, khóa mutation theo session và dùng cùng luồng đóng cho close, TTL, eviction và shutdown; tạo coordinator ở `shared/file_io/` và inject một instance từ `main.rs`, owner phân biệt theo feature và session/request. Test conflict giữa hai session, các owner khác feature và thay đổi ngoài. Kiểm tra export một lần nhả quyền sau khi ghi. Chặn writer thứ hai khi request bị hủy hoặc session đang đóng mà tác vụ ghi còn chạy.
- [ ] Tạo prototype Python + Polars cùng workload và cùng đảm bảo history, fingerprint, số lượt đọc/ghi logic và durability với baseline pandas đã sửa. Đối chiếu cùng chính sách khi đo Rust.
- [ ] Thiết lập kiểm tra trùng tên trước khi chèn route ở server. Dùng hai đăng ký giả lập trùng tên để kiểm tra lỗi khởi động.
- [ ] Chạy correctness trước, benchmark đủ bộ workload bắt buộc ở mục 4 rồi ghi quyết định tiếp tục hoặc dừng.

## Đầu ra

- Prototype Rust và Python + Polars chạy cùng bộ workload bắt buộc tại mục 4 của plan.
- Báo cáo correctness, latency, peak RSS và throughput. Báo riêng thời gian xử lý dữ liệu, kiểm tra conflict/fingerprint và ghi file.
- Quyết định tiếp tục/dừng kèm tradeoff; nếu tiếp tục vì deployment/startup, ghi lý do và số liệu.

## Điều kiện nghiệm thu

- [ ] Cả ba cấu hình tương đương chức năng vượt correctness trước khi đo; test bao gồm giữa checkpoint và qua ranh giới checkpoint.
- [ ] Auto-save bật/tắt được đo riêng; khi bật phải chờ hoàn tất mọi lần ghi trong workload.
- [ ] Sort nhiều cột, group count/sum/mean và luồng edit/undo/redo/save được đo ở các cỡ dữ liệu đã chốt.
- [ ] Hai session cùng đích ghi và file bị sửa ngoài trả conflict theo chính sách; dữ liệu chưa lưu vẫn còn trong session. Coordinator từ chối hai owner khác feature ghi cùng đích; dùng owner giả lập để test, chưa triển khai feature mới.
- [ ] Áp dụng ngưỡng theo từng ca chính với cả baseline pandas và Python + Polars. Ghi riêng OOM, tỷ lệ không tính được và lý do của mỗi ngoại lệ theo plan.

## Điều hướng

[Phase 0](phase-0-contract-baseline.md) · [Phase 2](phase-2-engine-persistence.md)
