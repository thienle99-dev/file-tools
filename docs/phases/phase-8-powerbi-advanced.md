# Phase 8 — Power BI nâng cao

[Roadmap và nghiệm thu chung](../roadmap.md) · Đề xuất · P1 · Phụ thuộc Phase 5

Cho phép người dùng kiểm tra những trang và visual nào sẽ chịu ảnh hưởng trước khi đổi tên hoặc xóa một trường.

## Các bước triển khai

- [ ] Triển khai [PBIR](../pbir-report-tools-plan.md) theo từng phiên bản schema, bắt đầu từ danh sách page, visual và binding. Duy trì adapter Report/Layout cũ.
- [ ] Đánh giá [đọc model PBIX](../pbix-model-extraction-plan.md) riêng. Nếu chưa đạt tiêu chí, tiếp tục hỗ trợ phân tích trên TMDL, BIM và PBIP. Chỉ công bố các phiên bản có fixture đối chiếu.
- [ ] Tạo đồ thị chung từ parser model, DAX dependency và report references. Định danh node bằng loại, đối tượng cha và ID hoặc tên đầy đủ. Lưu vị trí nguồn, mức tin cậy và tham chiếu chưa giải được cho từng quan hệ.
- [ ] `powerbi_powerquery_analyzer` phân tích tĩnh nguồn và các bước M. `powerbi_lineage` truy vết từ nguồn đến visual. Không thực thi M hay trả thông tin đăng nhập trong chuỗi kết nối.
- [ ] `powerbi_impact_analysis` duyệt các đối tượng phụ thuộc, tách trực tiếp và gián tiếp, tránh lặp khi có chu trình. `powerbi_unused_objects` trả ứng viên theo phạm vi đã đọc. Khi thiếu report, đánh dấu mức sử dụng chưa xác định.
- [ ] `powerbi_report_diff` so sánh hai snapshot theo ID của trang và visual, báo thay đổi vị trí, bộ lọc và binding. Tách trường hợp ghép theo tên không chắc chắn.
- [ ] `powerbi_model_statistics` tổng hợp số đối tượng và độ sâu phụ thuộc. `powerbi_rls_analyzer` liệt kê vai trò, bộ lọc và tham chiếu lỗi, ghi rõ giới hạn của phân tích tĩnh.
- [ ] `powerbi_report_export` xuất Markdown gồm cấu trúc, sơ đồ phụ thuộc và diagnostics. Chỉ ghi ra đường dẫn đích khi được yêu cầu.

## Luồng tham chiếu

```mermaid
flowchart LR
    Source --> PowerQuery --> Table --> Column --> Measure --> Visual --> Page
    Column --> Visual
```

## Nghiệm thu

- [ ] Thay đổi một cột mẫu và đối chiếu danh sách measure, visual, page bị ảnh hưởng ở cả hai định dạng report.
- [ ] Kiểm tra chu trình, tên trùng, nguồn động và tham chiếu thiếu. Mỗi kết luận suy đoán có bằng chứng và giới hạn.
- [ ] Đối chiếu diff hai phiên bản đã biết và xác nhận file nguồn giữ nguyên sau phân tích.
