# Phase 9 — Word, PowerPoint và PDF

[Roadmap và nghiệm thu chung](../roadmap.md) · Đề xuất · P2 · Phụ thuộc Phase 6 và 7

Tạo hợp đồng và slide từ dữ liệu Phase 6, đồng thời đưa bảng trong PDF vào session để phân tích.

## Nền tảng chung

Tách phần đọc package, kiểm tra relationship và ghi thay đổi OOXML từ Excel thành module dùng chung. Mỗi tài liệu có session riêng. Preview và apply chạy cùng phép biến đổi trên bản sao, chỉ cập nhật session khi toàn bộ thao tác hợp lệ. Save ghi nguyên tử và kiểm tra fingerprint. Giải phóng session khi đóng hoặc hết TTL.

## Các bước triển khai

- [ ] **DOCX chỉ đọc.** `load_docx`, `get_docx_info`, `read_docx`, `search_docx`, `read_docx_tables` trả kết quả theo đoạn hoặc bảng và giới hạn dung lượng.
- [ ] **DOCX template.** `replace_docx_text`, `fill_docx_template` tìm placeholder qua nhiều run trong một đoạn, giữ style của run đầu và liệt kê biến còn thiếu. `update_docx_table`, `insert_docx_image`, `save_docx` giữ numbering, header, footer và relationship ngoài vùng sửa.
- [ ] **PPTX.** `load_pptx`, `get_pptx_info`, `list_slides`, `read_slide` trả ID slide và shape. `duplicate_slide`, `reorder_slides`, `delete_slide` cập nhật thứ tự và liên kết, giữ master, layout và theme.
- [ ] **PPTX template.** `replace_slide_text`, `insert_slide_image`, `update_slide_table`, `fill_pptx_template`, `save_pptx` dùng ID shape để tránh sửa nhầm placeholder cùng tên.
- [ ] **PDF thao tác trang.** Mở rộng [PDF hiện có](../pdf-tools-plan.md) với `merge_pdf`, `split_pdf`, `extract_pdf_pages`, `rotate_pdf_pages`, `reorder_pdf_pages`, `add_pdf_watermark`. Đánh số trang từ 1. Preview liệt kê thứ tự và file đích trước khi xuất.
- [ ] **PDF trích xuất.** `extract_pdf_images` và `extract_pdf_tables` trả nguồn trang và vùng dữ liệu. Cho phép chuyển bảng được chọn thành session. Đánh dấu ô suy đoán và bảng có cấu trúc chưa rõ.
- [ ] **Backend tùy chọn.** Tách `render_pdf_page` và `ocr_pdf` theo Cargo feature. Công bố khả năng thực tế qua discovery. Giới hạn số trang, pixel và thời gian xử lý.

## Nghiệm thu

- [ ] Điền hợp đồng có placeholder tách run và slide có nhiều shape từ dữ liệu mẫu. Mở lại bằng Word và PowerPoint, kiểm tra định dạng và liên kết.
- [ ] Tách, xoay và ghép lại PDF theo thứ tự đã biết. Đối chiếu bảng với dữ liệu chuẩn.
- [ ] Kiểm tra PDF scan, file hỏng và bản build thiếu OCR. Các tool PDF hiện có tiếp tục hoạt động.
