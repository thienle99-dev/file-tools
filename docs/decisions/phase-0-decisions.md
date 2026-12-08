# Quyết định Phase 0

Trạng thái: các quyết định kỹ thuật đã chốt trong Phase 0, kèm tradeoff và việc còn mở.  
Tham chiếu: [Plan](../csv-rust-migration-plan.md) · [Behavior contract](../contracts/behavior-contract.md) · [Báo cáo baseline](../benchmarks/phase-0-baseline-report.md).

## D-01 — Baseline nguyên trạng không dùng làm oracle

**Quyết định:** mọi workload liên quan undo/redo, auto-save, conflict, filter OR, cast, value counts, quality, resource đều bị loại khỏi phép tính speedup của bản nguyên trạng.

**Lý do:** 81 bug đã xác minh; bản nguyên trạng không thực hiện đúng chức năng nên thời gian đo không đại diện cho cùng công việc.

**Tradeoff:** mất một mốc so sánh "như người dùng thật đang chạy". Bù lại bằng baseline tương đương chức năng có patch.

## D-02 — Patch baseline chỉ sửa correctness

**Quyết định:** `benchmarks/python/baseline_patch.py` không chứa tối ưu hiệu năng. Mọi thay đổi phục vụ đúng hành vi contract.

**Lý do:** plan §4 cấm gộp tối ưu hiệu năng vào patch sửa correctness, vì sẽ làm sai lệch so sánh.

**Tradeoff:** baseline tương đương chậm hơn baseline nguyên trạng ở một số ca (thêm fingerprint, fsync, snapshot mỗi thao tác). Đây là chi phí thật của việc đúng chức năng, phải giữ trong phép đo.

## D-03 — Snapshot sau mỗi thao tác cho prototype

**Quyết định:** `PerOperationHistory` chụp snapshot **sau** mỗi revision, thay vì mỗi 5 thao tác.

**Lý do:** contract yêu cầu undo khôi phục đúng một thao tác kể cả giữa checkpoint. Snapshot thưa không thể đảm bảo điều này mà không có operation log.

**Tradeoff:** RAM và I/O cao hơn. Plan §6 cho phép đánh giá hai cách (snapshot chia sẻ buffer vs checkpoint + operation log); Phase 0 chọn cách đơn giản nhất đúng contract, để Phase 1 đo chi phí thật rồi quyết định.

## D-04 — Write coordinator giữ quyền theo session

**Quyết định:** đích chỉnh sửa/auto-save gắn với session giữ quyền đến khi đóng session hoặc chuyển đích. Export một lần nhả quyền sau khi ghi.

**Lý do:** plan §5 yêu cầu mỗi file chỉ một owner trong process; hai session cùng đích phải nhận `file_conflict`.

**Tradeoff:** session giữ file lâu có thể chặn export từ session khác tới cùng đích. Chấp nhận vì đúng contract và dễ giải thích.

## D-05 — Fingerprint BLAKE3 thay vì hash khác

**Quyết định:** dùng BLAKE3 cho cả ba cấu hình tương đương chức năng.

**Lý do:** plan §4 yêu cầu cùng thuật toán để so sánh công bằng; BLAKE3 nhanh và có binding Rust chính thức.

**Tradeoff:** thêm dependency `blake3` cho môi trường benchmark Python. Cài vào `benchmarks/.deps` để không sửa `.venv` của checkout gốc.

## D-06 — Audit tách khỏi revision

**Quyết định:** analytics, validation, export, get_history không tạo revision, không cắt nhánh redo, không auto-save.

**Lý do:** plan §3 phân biệt rõ audit với revision dữ liệu. Nếu không tách, đọc thống kê sẽ làm hỏng undo.

**Tradeoff:** mất dấu vết audit trong history hiển thị. Nếu cần, ghi audit vào kênh riêng (chưa triển khai).

## D-07 — Fixture generator dùng seed riêng cho từng cỡ

**Quyết định:** `seed = base_seed + int(size_mb)`.

**Lý do:** nếu dùng cùng seed, file 10 MB sẽ là tiền tố của file 100 MB, làm phép đo 100 MB bị ảnh hưởng bởi cache của lần chạy 10 MB.

**Tradeoff:** không thể so sánh trực tiếp "cùng dữ liệu, khác cỡ". Chấp nhận vì mục tiêu là đo scaling theo cỡ, không phải so nội dung.

## D-08 — Preview 5 dòng cho cả ba tool load

**Quyết định:** `preview` tối đa 5 dòng; metadata (shape, số dòng) mô tả toàn bảng.

**Lý do:** plan §3 yêu cầu thống nhất ba đường load. Hiện tại `load_csv` trả toàn bộ bảng (BUG-47), làm phản hồi MCP phình.

**Tradeoff:** client muốn xem nhiều hơn phải dùng resource hoặc export. Chấp nhận vì kiểm soát kích thước phản hồi quan trọng hơn.

## D-09 — Resource data có trần dòng và byte

**Quyết định:** 10.000 dòng và 8 MiB; vượt trần trả lỗi kèm hướng dẫn export.

**Lý do:** plan §3 yêu cầu chốt trần và thực thi trước khi dựng records.

**Tradeoff:** ngưỡng cụ thể có thể cần chỉnh sau khi đo thực tế. Ghi là giá trị khởi điểm, không phải hằng số vĩnh viễn.

## D-10 — JSON nghiêm ngặt, non-finite thành null

**Quyết định:** NaN và ±Infinity chuẩn hoá thành `null` tại biên API; giữ nguyên trong engine.

**Lý do:** plan §3 yêu cầu cùng quy tắc cho tool và resource; `Infinity` không hợp lệ với JSON nghiêm ngặt.

**Tradeoff:** mất khả năng phân biệt NaN với null ở phía client. Chấp nhận vì tính tương thích JSON quan trọng hơn.

## D-11 — Cast `str` giữ null là null

**Quyết định:** `change_column_type(dtype="str")` và mọi thao tác chuỗi (`upper`, `lower`, `strip`, `replace`, `extract`, `split`) giữ null là null, **không** biến thành chuỗi `"nan"`.

**Lý do:** BUG-28 hiện tại dùng `astype(str)` biến `NaN` thành `"nan"`. Điều này phá dữ liệu im lặng: người dùng lọc `is_null` sau khi cast sẽ không tìm thấy dòng nào, và export ra CSV có chuỗi `"nan"` thật.

**Tradeoff:** khác pandas mặc định. Client quen `astype(str)` sẽ thấy khác. Chấp nhận vì đúng dữ liệu quan trọng hơn tương thích hành vi sai.

**Hệ quả cho contract:** cột string phải dùng nullable string dtype, không phải object với `NaN` lẫn lộn.

## D-12 — Công thức dùng grammar đóng, không dùng `df.eval`

**Quyết định:** thay `df.eval` bằng parser riêng theo [grammar công thức](../contracts/formula-grammar.md).

**Lý do:** `df.eval` cho phép `a.sum()` trả scalar broadcast — người dùng gõ nhầm nhận cột sai mà không có lỗi. Ngoài ra `df.eval` là bề mặt thực thi biểu thức, trái yêu cầu "không thực thi mã tùy ý" của plan §3.

**Tradeoff:** phải viết và bảo trì parser. Đổi lại: lỗi rõ ràng, không có hành vi bất ngờ, và port sang Rust dễ vì grammar đã đóng.

## D-13 — Không hỗ trợ lambda và IfExp

**Quyết định:** dùng hàm `if(cond, a, b)` thay cho `IfExp` Python.

**Lý do:** test integration hiện tại dùng `lambda row: ...` nhưng `df.eval` không chạy được — đây là lỗi tài liệu, không phải tính năng. Hàm `if(...)` biểu diễn được cùng logic mà parse được.

**Tradeoff:** người dùng quen Python phải học cú pháp mới. Chấp nhận vì `lambda` không thể port an toàn sang Rust.

## Việc còn mở

| # | Việc | Chặn gì |
| --- | --- | --- |
| O-01 | Review độc lập patch baseline | Điều kiện nghiệm thu Phase 0 |
| O-02 | ~~Chốt grammar công thức~~ | **Đã chốt** — [formula-grammar.md](../contracts/formula-grammar.md) |
| O-03 | Quyết định giữ hay bỏ `forward`/`backward` fill | F-23 — **đề xuất giữ**, patch đã sửa |
| O-04 | ~~Contract cho cast `str` có null~~ | **Đã chốt** — D-11 |
| O-05 | Ngưỡng resource data thật (10k dòng / 8 MiB chỉ là khởi điểm) | **Không áp dụng** — Rust không đăng ký resource (matrix §9) |
| O-06 | Có cần kênh audit riêng không | **Đã chốt** — audit ring-buffer trong session, đọc qua `get_history.audit`, tối đa 100 entry, không revision, không persist |
| O-07 | Chọn snapshot chia sẻ buffer hay checkpoint + operation log | Phase 1, sau khi đo |
| O-08 | Có giữ `**` (luỹ thừa) trong grammar không | Phase 2 |

## Điều hướng

[Mục lục](../README.md) · [Plan](../csv-rust-migration-plan.md) · [Báo cáo baseline](../benchmarks/phase-0-baseline-report.md) · [Phase 1](../phases/phase-1-prototype.md)
