# Phase 3 — Analytics, validation và MCP parity

Trạng thái: hoàn tất implementation và nghiệm thu (2026-12-08). Analytics, validation, parity, Streamable HTTP và hủy yêu cầu đã xong.
Tham chiếu: [Plan tổng thể](../csv-rust-migration-plan.md) · [Cấu trúc project](../project-structure.md).

## Điều kiện bắt đầu

Phase 2 đã có engine, history và lưu file ổn định; compatibility matrix từ phase 0 là danh sách kiểm kê chuẩn.

## Công việc

- [x] Hoàn thiện group aggregate ngoài tập đã có ở giai đoạn 1; port statistics, correlation, value counts, outliers và profiling. Đối chiếu Pearson, Spearman và Kendall tau-b với pandas/SciPy theo [technical stack](../technical-stack.md#correlation).
- [x] Port schema validation, quality checks và anomalies. Kiểm tra rule tương thích kiểu cột, cột được chỉ định, danh sách method và khoảng sensitivity trước khi xử lý.
- [x] Đối chiếu toàn bộ public tools và JSON schema; đăng ký qua feature rồi tổng hợp ở server, giữ tên/schema CSV cũ. Resource/prompt Python chỉ là placeholder không dùng và được loại khỏi public contract. Test hai đăng ký trùng tên làm khởi động thất bại trước khi router thay thế route. Đối chiếu capability với `tools/list` cho từng cấu hình MCP hỗ trợ. Kiểm tra info/health báo đúng giá trị mặc định và giá trị tùy chỉnh đã dùng để thực thi quota, TTL và giới hạn input. → [Báo cáo parity](../contracts/rust-parity.md)
- [x] Hoàn thiện Streamable HTTP cho người dùng cục bộ tin cậy. Chỉ bind loopback, kiểm tra Origin nếu có, từ chối bind ngoài loopback. Hoàn thiện lifecycle, hủy yêu cầu và error mapping.

### Chi tiết đã hoàn tất

- [x] Port ba tool validation qua MCP: `validate_schema`, `check_data_quality`, `find_anomalies`. Schema kiểm tra tên cột, kiểu dữ liệu, nullability, numeric bounds, regex, allowed values, uniqueness và độ dài; rule regex/độ dài trên cột không phải string trả lỗi tương thích kiểu. Quality từ chối rule lạ và tạo score hữu hạn cho bảng rỗng. Anomaly kiểm tra method và sensitivity `[0,1]`, giữ row index gốc khi bỏ null, giới hạn mẫu output riêng với phép tính anomaly score.
- [x] Registry khởi động và `get_server_info.capabilities` lấy tên từ cùng tool router. Integration test đối chiếu registry duplicate-check, metadata capability và `tools/list`; kiểm tra input schema MCP của tool anomaly. Resource/prompt placeholders trong source Python được xác nhận không đăng ký/không sử dụng và loại khỏi public contract; MCP integration xác nhận server chỉ quảng bá tools.
- [x] Port `get_statistics`, `get_column_statistics`, `get_correlation_matrix` (Pearson/Spearman/Kendall tau-b), `get_value_counts` (bucket null tách biệt, stable first-seen khi không sort) và `detect_outliers` (IQR/z-score). Có unit và MCP integration coverage.
- [x] Hoàn thiện `profile_data` theo matrix: input `include_correlations`/`include_outliers`/`max_rows`, output `profile:{overview, columns, correlations?, outliers?, data_quality_score}`. Correlation/outlier/quality dùng helper nội bộ nên không ghi audit lồng nhau.
- [x] Kênh audit riêng (giải O-06): mỗi lời gọi cấp cao tới analytics/validation/`export_csv` ghi đúng một entry vào ring-buffer của session (`ANALYZE`, `PROFILE`, `VALIDATE`, `QUALITY_CHECK`, `ANOMALY_DETECTION`, `EXPORT`), đọc qua `get_history.audit`, tối đa 100 entry, không tạo revision, không cắt redo, không auto-save, không ghi file; `clear_history` xoá audit hiển thị.
- [x] Đối chiếu schema/output cho toàn bộ 39 tool CSV: ghi tại [báo cáo parity](../contracts/rust-parity.md), kèm khác biệt có chủ đích.
- [x] Hủy yêu cầu (cancellation): `tools/call` chạy trong scope mang `CancellationToken` của request; mutation kiểm tra hủy trước khi lấy khóa và sau khi engine tính xong nhưng trước khối commit. Khối commit không có await point nên hoặc commit đủ, hoặc không commit gì. Hủy trước commit trả `cancelled` và giữ nguyên session; hủy sau commit không rollback, revision vẫn bền vững và auto-save vẫn chạy. Test: `service::tests::cancelled_before_commit_leaves_session_unchanged`, `cancelled_during_apply_leaves_session_unchanged`, `cancellation_after_commit_does_not_roll_back` và MCP `cancelled_load_keeps_previous_session_data`.

## Đầu ra

- Compatibility matrix hoàn chỉnh cho tools, resources và prompts.
- HTTP transport cùng quy tắc lifecycle, hủy yêu cầu, lỗi và logging.
- Tài liệu các khác biệt có chủ đích và fixture cho analytics/validation.

## Điều kiện nghiệm thu

- [x] Mọi mục trong compatibility matrix có kết quả test hoặc thay đổi phạm vi được ghi rõ. → [Báo cáo parity](../contracts/rust-parity.md) cho 39 tool CSV; khác biệt có chủ đích ghi ở matrix §11.
- [x] Test statistics và `profile_data` chỉ ghi đúng một audit entry cho mỗi lời gọi cấp cao, giữ nhánh redo và không sửa file, kể cả khi đã bật auto-save. Với profile bật correlation và outlier, helper nội bộ không ghi audit lồng nhau. → `tests/csv_flow.rs::profile_data_and_audit_over_mcp`.
- [x] Test thống kê dùng tolerance theo phép tính; null/NaN, ±Infinity, thứ tự và serialization; quality trên bảng 0 dòng; rule quality lạ, cột thiếu, regex trên cột số; value counts bucket null trùng tên chuỗi; anomaly giữ địa chỉ dòng sau khi bỏ null và tính điểm độc lập với giới hạn mẫu. → unit test trong `analysis/analytics.rs`, `analysis/validation.rs`, `analysis/inspection.rs` và MCP test `schema_quality_and_anomaly_validation_work_over_mcp`, `analytics_tools_work_over_mcp`.
- [x] Trần dòng/byte cho resource data — không áp dụng vì Rust không đăng ký resource (matrix §9). Hủy yêu cầu giữa mutation và kết quả khi hủy sau commit — đã làm, xem mục cancellation ở trên.
- [x] Stdio/HTTP vượt integration test. Stdout của stdio chỉ chứa dữ liệu protocol. HTTP chấp nhận client local hợp lệ và từ chối Origin không được phép hoặc cấu hình bind ngoài loopback. → `tests/mcp_transports.rs` (stdio + Streamable HTTP + Origin/Host rejection).
- [x] Hủy yêu cầu không để session/history ở trạng thái cập nhật dở; định nghĩa rõ kết quả nếu hủy xảy ra sau commit mutation. → [Behavior contract §6.3](../contracts/behavior-contract.md#63-lifecycle); test service + MCP `cancelled_load_keeps_previous_session_data`.

## Điều hướng

[Phase 2](phase-2-engine-persistence.md) · [Phase 4](phase-4-release.md)
