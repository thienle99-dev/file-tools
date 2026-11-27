# Review độc lập — baseline patch Phase 0

Ngày review: 2026-11-26  
Phạm vi: đọc tĩnh `benchmarks/python/baseline_patch.py`, `benchmarks/python/verify_patch.py`, behavior contract và báo cáo baseline. Không sửa patch/source Python và không chạy lại verifier trong lượt review này. Báo cáo 46/46 pass hiện có được xem là bằng chứng trước đó, không phải xác minh độc lập của review này.

## Kết luận

**Chưa chấp nhận patch làm baseline tương đương chức năng.** Có lỗi ở tuần tự hóa file, quyền sở hữu theo vòng đời session, báo lỗi auto-save, ghi Excel, uniqueness của operation ID và một số contract analytics. Giữ benchmark hiệu năng ở trạng thái chưa đủ điều kiện cho đến khi sửa các blocker và bổ sung fixture hồi quy.

## Findings

### Major — cùng owner có thể ghi đồng thời một đích

`WriteCoordinator.write` chỉ giữ `_lock` khi kiểm tra fingerprint, sau đó thả lock trước khi tạo temp file và replace. `acquire` cho phép nhiều tác vụ cùng owner đi qua. Hai mutation/save đồng thời của cùng session vì thế có thể cùng đọc một fingerprint rồi replace theo thứ tự không xác định; nội dung cũ hơn có thể ghi sau nội dung mới và fingerprint cuối không đại diện revision được yêu cầu. Xem `baseline_patch.py:89-98, 148-175`.

**Cần:** tuần tự hóa toàn bộ thao tác ghi theo key đích, từ kiểm tra fingerprint tới replace và cập nhật fingerprint; thêm fixture hai write đồng thời cùng owner và kiểm tra revision cuối.

### Major — quyền ghi không được giải phóng khi đóng session

`release_session` chỉ là helper, nhưng patch không nối nó vào `remove_session`, TTL, eviction hay shutdown. Owner của auto-save có thể tồn tại sau khi session đóng và chặn session mới. Xem `baseline_patch.py:100-108`; source lifecycle nằm ở `csv_editor/models/csv_session.py`.

**Cần:** nối mọi đường close/eviction/shutdown vào quy trình dừng write rồi nhả owner; fixture đóng session rồi session khác nhận cùng đích.

### Major — export cùng đích có thể nhả quyền sở hữu của chính session

Export luôn dùng owner `csv:{session_id}` và `release_after=True`. Khi export vào file đang được session giữ cho auto-save, `write` chấp nhận cùng owner rồi `finally` xóa owner đó. Xem `baseline_patch.py:533-555, 177-179`.

**Cần:** phân biệt quyền session gắn với đích và quyền export một lần; export dùng quyền hiện có của cùng session không được giải phóng quyền lâu dài. Thêm fixture auto-save → export cùng đích → session khác thử acquire.

### Major — lỗi auto-save bị che như thể mutation thành công đầy đủ

Mutation wrapper và `undo`/`redo`/`restore` bỏ qua kết quả trả về từ `trigger_auto_save_if_needed`. Conflict hoặc lỗi I/O sau khi revision commit vẫn trả kết quả thành công bình thường, không nêu revision dirty. Xem `baseline_patch.py:412-452, 596-604`. Điều này trái behavior contract §3.3.

**Cần:** trả trạng thái phân biệt mutation đã commit với save thất bại, kèm revision và lỗi, đồng thời không chạy lại mutation. Thêm fixture lỗi ghi sau commit cho mutation và undo.

### Major — auto-save Excel ghi vào temp suffix `.tmp`

Coordinator tạo tên temp kết thúc `.tmp`; `_save_callback` gọi `DataFrame.to_excel(tmp, index=False)` mà không chỉ định engine. Pandas suy engine từ phần mở rộng và không nhận `.tmp` như workbook Excel, nên cấu hình Excel sẽ lỗi trước replace. Xem `baseline_patch.py:155-157, 475-488`.

**Cần:** chọn engine tường minh hoặc temp suffix tương thích định dạng; fixture auto-save Excel parse được artifact cuối.

### Major — audit analytics bị bỏ hẳn

`record_operation` return với mọi loại operation thuộc `_NON_REVISION_OPS`, không ghi qua kho audit riêng. Các tool statistics/profile vì vậy không có audit entry, dù behavior contract phân loại A là audit và plan yêu cầu mỗi lời gọi cấp cao ghi tối đa một entry. Xem `baseline_patch.py:378-405`.

**Cần:** tách audit log khỏi revision history; helper nội bộ không ghi lồng, tool cấp cao ghi đúng một audit entry. Fixture profile có correlation/outlier và kiểm tra một entry, redo vẫn nguyên.

### Major — operation ID lặp sau retention

ID được tính từ `len(self.operations)`. Khi danh sách đạt `max_history=100`, mỗi lần thêm mới lại sinh hậu tố `000100` sau khi phần tử cũ bị cắt. Restore theo ID trở nên mơ hồ và history không còn định danh duy nhất. Cắt nhánh redo cũng có thể tái sử dụng ID đã phát hành. Xem `baseline_patch.py:216-238`.

**Cần:** dùng sequence đơn điệu không reset khi cắt nhánh/retention hoặc ID duy nhất; fixture vượt cap và cắt redo, kiểm tra mọi ID duy nhất và restore đúng entry.

### Major — key sentinel của null vẫn có thể va chạm dữ liệu

`get_value_counts` đổi null thành chuỗi `"<null>"`. Nếu cột có cả null và giá trị literal `"<null>"`, hai bucket lại đè nhau. F-25 chỉ kiểm tra chuỗi `"NaN"`, nên chưa chứng minh schema tránh collision tổng quát. Xem `baseline_patch.py:729-733`.

**Cần:** output bucket có tag/type hoặc danh sách cặp value/count; thêm fixture null cùng `"<null>"` và `"NaN"` cho count/normalize.

### Minor — default export đổi thành lỗi ở helper Python

Wrapper khai báo `format=None`, rồi gọi `ExportFormat(format)`. Gọi trực tiếp helper mà bỏ `format` trước đây dùng CSV mặc định nhưng patch sẽ ném `ValueError`. MCP wrapper có thể truyền default rõ ràng, nhưng helper public vẫn lệch. Xem `baseline_patch.py:509-520`.

**Cần:** giữ default `ExportFormat.CSV` và fixture gọi helper không truyền format.

### Minor — đường dẫn hard link chưa được hợp nhất

`Path.resolve()` xử lý symlink nhưng không chuẩn hóa hai hard link cùng inode thành một key. Hai alias hard link có thể nhận hai owner và ghi đè cùng file. Contract §4.2 yêu cầu xét hard link. Xem `baseline_patch.py:58-65`.

**Cần:** dùng file identity cho file tồn tại (device/inode trên hệ hỗ trợ), hoặc thu hẹp và ghi rõ contract/giới hạn; fixture hai hard link.

## Cổng tiếp theo

1. Sửa các finding Major trong artifact patch baseline, không sửa checkout Python gốc.
2. Thêm fixture cho từng finding mới và các ca lifecycle/cancel/restart còn thiếu.
3. Chạy verifier từ checkout Python theo hướng dẫn đã ghi, lưu output/provenance mới.
4. Review độc lập lại diff và đánh dấu nghiệm thu Phase 0 sau khi mọi blocker đóng.

Patch hiện tại chưa được dùng để kết luận speedup Rust so với baseline tương đương chức năng.
