# Phase 2 — Hoàn thiện engine và persistence

Trạng thái: chưa bắt đầu.  
Tham chiếu: [Plan tổng thể](../csv-rust-migration-plan.md) · [Cấu trúc project](../project-structure.md).

## Điều kiện bắt đầu

Phase 1 đã ghi quyết định tiếp tục port. Nếu cổng benchmark chưa đạt hoặc quyết định dừng, không triển khai phase này trước khi cập nhật quyết định.

## Công việc

- [ ] Port các transformations còn lại và tập biểu thức đã chốt trong `features/csv/engine/`; service CSV tiếp tục sở hữu mutation path.
- [ ] Hoàn thiện history, checkpoint, restore và retention. Chốt manifest revision làm điểm commit bền vững, ghi checkpoint/log trước manifest và xác định thứ tự đồng bộ cùng quy tắc dọn artifact chưa tham chiếu.
- [ ] Hoàn thiện cấu hình auto-save, periodic/hybrid, manual save, backup/versioned/custom và lỗi lưu trên bộ điều phối ghi đã có từ giai đoạn 1.
- [ ] Port input URL/content và các output formats trong `features/csv/io/` theo phạm vi tương thích; mọi ghi file đi qua `shared/file_io/`. Export JSON/Excel của CSV không tạo feature riêng. Kiểm tra bytes và BOM cho CSV/TSV dùng `utf-16`, `utf-16-le` và `utf-16-be` theo [technical stack](../technical-stack.md#encoding).

## Đầu ra

- Engine biến đổi, history/checkpoint và cơ chế lưu file được kiểm chứng.
- Đặc tả recovery sau restart: session nào được phục hồi, revision nào bền vững, và cách xử lý metadata/checkpoint thiếu hoặc hỏng.
- Mapping input/output formats và các khác biệt tương thích đã được ghi rõ.

## Điều kiện nghiệm thu

- [ ] Undo/redo, nhánh redo sau mutation mới và retention không làm mất trạng thái còn được tham chiếu.
- [ ] Test lỗi ghi history trước commit, restart trước/sau khi thay manifest, và auto-save thất bại sau commit. Xác nhận revision đã commit, trạng thái dirty và retry chỉ thực hiện save.
- [ ] Periodic/hybrid, manual save và export đều dùng bộ điều phối ghi theo file; lỗi/conflict giữ dữ liệu session.
- [ ] Các định dạng xuất trong phạm vi tương thích round-trip đúng theo contract.

## Điều hướng

[Phase 1](phase-1-prototype.md) · [Phase 3](phase-3-mcp-parity.md)
