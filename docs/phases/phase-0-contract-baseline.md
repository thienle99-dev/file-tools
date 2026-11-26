# Phase 0 — Contract và baseline

Trạng thái: chưa bắt đầu.  
Tham chiếu: [Plan tổng thể](../csv-rust-migration-plan.md) · [Cấu trúc project](../project-structure.md).

## Điều kiện bắt đầu

Có source Python và ghi lại commit tham chiếu. Chưa cần tạo Rust package; không sửa checkout Python gốc khi tạo baseline.

## Công việc

- [ ] Ghi source commit, kiểm kê 39 tools và các resources/prompts.
- [ ] Lập compatibility matrix và danh sách known bugs.
- [ ] Chốt contract cho auto-save, undo/redo, file conflict, công thức và HTTP local. Ghi rõ auto-save mặc định tắt, overwrite cần bật tường minh, và phân loại từng tool theo dữ liệu, audit, undo/redo và file. Tạo fixture kiểm tra file nguồn sau mutation đầu tiên, group rồi undo, và edit rồi statistics rồi undo/redo.
- [ ] Tạo fixture correctness và patch Python benchmark riêng cho undo/redo, auto-save và phát hiện xung đột khi ghi. Review patch và lưu provenance.
- [ ] Chạy baseline nguyên trạng và baseline pandas tương đương chức năng. Phân loại workload hợp lệ và báo cáo riêng. Chốt cấu hình, workload và ngưỡng so với cả hai baseline trước khi đo prototype.

## Đầu ra

- Contract và compatibility matrix cho 39 tools, resources/prompts, cùng danh sách known bugs và thay đổi có chủ đích.
- Fixture có expected output, generator với seed cố định và hướng dẫn chạy lại.
- Báo cáo baseline nguyên trạng và baseline tương đương chức năng, kèm source commit, patch Python, cấu hình và lệnh chạy.

## Điều kiện nghiệm thu

- [ ] Fixture phân biệt được lỗi hiện tại với hành vi hợp lệ; không dùng undo/redo sai làm oracle.
- [ ] Patch baseline được review, sửa đúng undo/redo từng thao tác và gọi auto-save thực sự và áp dụng cùng chính sách fingerprint, I/O và durability đã chốt cho cả ba cấu hình. Patch giới hạn ở thay đổi cần thiết để đạt hành vi tương đương.
- [ ] Mỗi số liệu có provenance; workload không hợp lệ của bản nguyên trạng được đánh dấu và loại khỏi phép tính speedup.

## Điều hướng

[Mục lục](../README.md) · [Phase 1](phase-1-prototype.md)
