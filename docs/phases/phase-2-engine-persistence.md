# Phase 2 — Hoàn thiện engine và persistence

Trạng thái: đang thực hiện; các hạng mục đã có implementation một phần nhưng chưa nghiệm thu.
Tham chiếu: [Plan tổng thể](../csv-rust-migration-plan.md) · [Cấu trúc project](../project-structure.md).

## Điều kiện bắt đầu

Phase 1 đã ghi quyết định tiếp tục port. Nếu cổng benchmark chưa đạt hoặc quyết định dừng, không triển khai phase này trước khi cập nhật quyết định.

## Công việc

- [ ] Port các transformations còn lại và tập biểu thức đã chốt trong `features/csv/engine/`; service CSV tiếp tục sở hữu mutation path. Đối chiếu fixture cast bool/float/int, fill mean/median trên nullable numeric, keep của dedup và rename/select sinh tên trùng trong compatibility matrix. Kiểm tra dtype và bảng/revision sau lỗi cast. **Tiến độ: 4 transformation còn lại đã port và có tool MCP — `change_column_type` (bảng token bool theo contract §7.4), `fill_missing_values` (drop/fill/forward/backward/mean/median/mode), `remove_duplicates` (first/last/none), `update_column` (replace/extract/split/strip/upper/lower/fill). Parser công thức đầy đủ cho `add_column` đã xong: tokenizer + AST recursive-descent theo `formula-grammar.md`, compile sang Polars `Expr` (số học, so sánh, logic, `if`, `abs`/`round`/`min`/`max`, `len`/`upper`/`lower`/`trim`, `is_null`/`coalesce`, cột backtick).**
- [ ] Hoàn thiện history, checkpoint, restore và retention. Chốt manifest revision làm điểm commit bền vững, ghi checkpoint/log trước manifest và xác định thứ tự đồng bộ cùng quy tắc dọn artifact chưa tham chiếu. **Tiến độ: `restore_to_operation` (giữ nhánh redo, đặt con trỏ tại revision đích), `clear_history` (giữ bảng làm mốc ẩn cho undo kế tiếp), `export_history` (JSON/CSV qua write coordinator, format lạ trả lỗi) đã có tool MCP. IPC checkpoint, manifest atomic replace và phục hồi session lúc khởi động đã có; checkpoint artifact hiện dùng tên duy nhất để lần ghi mới không ghi đè artifact cũ trước khi manifest commit. Ba MCP test restart recovery đạt: edit→undo→restart→redo, clear→restart→edit→undo, và bỏ qua session khi checkpoint thiếu. Unit test lỗi manifest trước replace xác nhận checkpoint cũ vẫn đọc được. Còn nghiệm thu lỗi đồng bộ sau replace, metadata hỏng, retention 100 revisions và lịch checkpoint chu kỳ theo contract.**
- [ ] Hoàn thiện cấu hình auto-save, periodic/hybrid, manual save, backup/versioned/custom và lỗi lưu trên bộ điều phối ghi đã có từ giai đoạn 1. **Tiến độ: `disable_auto_save` (tắt + dừng timer, contract §7.9) và `trigger_manual_save` (lưu theo strategy target, trả save_path + dirty/error) đã có tool MCP. Còn lại: kiểm thử backup/versioned/custom end-to-end và retention file backup.**
- [ ] Port input URL/content và các output formats trong `features/csv/io/` theo phạm vi tương thích; mọi ghi file đi qua `shared/file_io/`. Export JSON/Excel của CSV không tạo feature riêng. Kiểm tra trần input cho content và URL, gồm response theo chunk không có Content-Length. Kiểm tra bytes và BOM cho CSV/TSV dùng `utf-16`, `utf-16-le` và `utf-16-be` theo [technical stack](../technical-stack.md#encoding). **Tiến độ: `export_csv` hỗ trợ `csv`/`tsv`/`json`/`excel`/`parquet`/`html`/`markdown` qua write coordinator; Excel dùng XLSX row-major constant-memory writer. CSV/TSV hỗ trợ UTF-16 với BOM cho `utf-16` và không BOM cho endian tường minh. Encoding ngoài phạm vi bị từ chối trước khi ghi. `load_csv_from_url` tải qua `reqwest` (rustls), trần byte kiểm theo chunk thực nhận (không cần Content-Length), nạp xong mới ghi session và bỏ đích overwrite cũ. Còn lại: nghiệm thu round-trip/bytes cho tất cả định dạng và ghi rõ giới hạn kiểu cell/precision.**

## Đầu ra

- Engine biến đổi, history/checkpoint và cơ chế lưu file được kiểm chứng.
- Đặc tả recovery sau restart: session nào được phục hồi, revision nào bền vững, và cách xử lý metadata/checkpoint thiếu hoặc hỏng.
- **Hành vi recovery hiện có (chưa nghiệm thu):** lúc khởi động, server quét `.csv_checkpoints/*.manifest.json` và chỉ nạp session có session ID an toàn, tên manifest khớp ID, manifest hợp lệ, cùng toàn bộ checkpoint được tham chiếu đọc được. Manifest lỗi, checkpoint thiếu/hỏng hoặc cursor không hợp lệ làm bỏ qua toàn bộ session đó; không phục hồi một phần. `current_seq` chọn revision hiện tại, các revision còn trong manifest được dựng lại để giữ undo/redo. File nguồn/đích lưu, cấu hình autosave và timer không được phục hồi; dirty revision được giữ trong metadata. Các artifact không được manifest tham chiếu không tham gia recovery. Việc cô lập metadata hỏng, chẩn đoán cho người dùng, cleanup artifact mồ côi và xác minh thứ tự commit vẫn còn mở.
- Mapping input/output formats và các khác biệt tương thích đã được ghi rõ.

## Điều kiện nghiệm thu

- [ ] Undo/redo và restore đạt đúng revision. Retention giữ trạng thái còn tham chiếu. Sau ngưỡng 100 mục của fixture, checkpoint tiếp tục theo chu kỳ và checkpoint cũ không bị ghi lại mỗi thao tác. Test clear history giữ bảng và file nguồn, đồng bộ danh sách/số đếm/export và tạo mốc để undo lần sửa kế tiếp. Với recovery bền vững, kiểm tra restart sau clear.
- [ ] Test lỗi ghi history trước commit, restart trước/sau khi thay manifest, và auto-save thất bại sau commit. Xác nhận revision đã commit, trạng thái dirty và retry chỉ thực hiện save. Với session được recovery, thêm ca edit → undo → restart → redo và đối chiếu bảng, cursor cùng nhánh redo.
- [ ] Periodic/hybrid, manual save, export dữ liệu và export history đều dùng bộ điều phối ghi theo file. Test export history format lạ trả lỗi và giữ bytes đích. Lỗi/conflict giữ dữ liệu session. Reconfigure rồi disable/close không để timer cũ lưu. Nạp từ URL/content sau file local không giữ đích overwrite cũ.
- [ ] Các định dạng xuất trong phạm vi tương thích round-trip đúng theo contract. Kiểm tra encoding JSON với giá trị khác UTF-8, ký tự ngoài ASCII, bytes/BOM và parse lại; mỗi format phải áp dụng hoặc từ chối rõ tham số encoding theo contract. Kiểm tra hai export tự đặt tên và hai backup trong cùng một giây giữ artifact riêng, retention giữ file ngoài danh sách, và overwrite sai định dạng giữ nguyên bytes file nguồn. Forward và backward fill vượt fixture Phase 0. Lọc sau drop null không mất dòng khớp.

## Điều hướng

[Phase 1](phase-1-prototype.md) · [Phase 3](phase-3-mcp-parity.md)
