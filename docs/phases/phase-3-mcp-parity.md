# Phase 3 — Analytics, validation và MCP parity

Trạng thái: chưa bắt đầu.  
Tham chiếu: [Plan tổng thể](../csv-rust-migration-plan.md) · [Cấu trúc project](../project-structure.md).

## Điều kiện bắt đầu

Phase 2 đã có engine, history và lưu file ổn định; compatibility matrix từ phase 0 là danh sách kiểm kê chuẩn.

## Công việc

- [ ] Hoàn thiện group aggregate ngoài tập đã có ở giai đoạn 1; port statistics, correlation, value counts, outliers và profiling. Đối chiếu Pearson, Spearman và Kendall tau-b với pandas/SciPy theo [technical stack](../technical-stack.md#correlation).
- [ ] Port schema validation, quality checks và anomalies. Kiểm tra rule tương thích kiểu cột, cột được chỉ định, danh sách method và khoảng sensitivity trước khi xử lý.
- [ ] Đối chiếu toàn bộ public tools/resources/prompts và JSON schema; đăng ký qua feature CSV rồi tổng hợp ở server, giữ tên/schema CSV cũ. Test hai đăng ký trùng tên làm khởi động thất bại trước khi router thay thế route. Đối chiếu các capability là tên tool với `tools/list` cho từng cấu hình MCP hỗ trợ, gồm hai tên analytics có tiền tố `get_`. Kiểm tra info/health báo đúng giá trị mặc định và giá trị tùy chỉnh đã dùng để thực thi quota, TTL và giới hạn input.
- [ ] Hoàn thiện Streamable HTTP cho người dùng cục bộ tin cậy. Chỉ bind loopback, kiểm tra Origin nếu có, từ chối bind ngoài loopback. Hoàn thiện lifecycle, hủy yêu cầu và error mapping.

## Đầu ra

- Compatibility matrix hoàn chỉnh cho tools, resources và prompts.
- HTTP transport cùng quy tắc lifecycle, hủy yêu cầu, lỗi và logging.
- Tài liệu các khác biệt có chủ đích và fixture cho analytics/validation.

## Điều kiện nghiệm thu

- [ ] Mọi mục trong compatibility matrix có kết quả test hoặc thay đổi phạm vi được ghi rõ.
- [ ] Test thống kê dùng tolerance theo phép tính. Kiểm tra null/NaN, ±Infinity, thứ tự và serialization theo fixture qua tool và raw resource text. Kiểm tra resource data vượt trần dòng hoặc byte trả lỗi có hướng dẫn export và giữ nguyên session. Lọc hết dòng rồi gọi quality check và kiểm tra phản hồi bằng JSON nghiêm ngặt. Kiểm tra rule quality lạ, cột thiếu, regex trên cột số và value counts có bucket null trùng tên với giá trị chuỗi. Anomaly detection phải giữ đúng địa chỉ dòng sau khi bỏ null, xử lý bảng rỗng và tính điểm độc lập với giới hạn mẫu. Test statistics và `profile_data` chỉ ghi đúng một audit entry cho mỗi lời gọi cấp cao, giữ nhánh redo và không sửa file, kể cả khi đã bật auto-save. Với profile bật correlation và outlier, helper nội bộ không ghi audit lồng nhau.
- [ ] Stdio/HTTP vượt integration test. Stdout của stdio chỉ chứa dữ liệu protocol. HTTP chấp nhận client local hợp lệ và từ chối Origin không được phép hoặc cấu hình bind ngoài loopback.
- [ ] Hủy yêu cầu không để session/history ở trạng thái cập nhật dở; định nghĩa rõ kết quả nếu hủy xảy ra sau commit mutation.

## Điều hướng

[Phase 2](phase-2-engine-persistence.md) · [Phase 4](phase-4-release.md)
