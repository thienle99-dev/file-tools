# Self-review — sửa đổi sau review độc lập

Ngày: 2026-11-27  
Phạm vi: review lại **chính các sửa đổi của tôi** trong [xử lý review](phase-0-patch-fixes.md).  
**Đây là self-review, không thay thế review độc lập.** Người viết không thể tự đánh dấu nghiệm thu.

## Kết luận

Self-review tìm thêm **6 lỗi** trong đợt sửa trước, trong đó **2 lỗi nghiêm trọng** khiến một số finding của review độc lập chưa thực sự được sửa. Đã sửa hết và thêm fixture hồi quy S-01…S-06.

## Findings

### S-01 — Eviction không nhả quyền ghi (critical)

`_create_session` khi vượt `max_sessions` chỉ dừng timer rồi `pop` session, **không nhả owner** trong coordinator. Session mới ghi cùng đích sẽ nhận `file_conflict` vĩnh viễn.

Đây là finding #2 của review độc lập (nhả quyền khi đóng session) **chưa được sửa trọn**: tôi chỉ nối `remove_session`, bỏ sót eviction.

Xác minh (probe): owner còn trong `_owners` sau eviction → `True`.

**Đã sửa:** eviction nhả owner qua `COORDINATOR._owners.pop(key, None)`.

### S-02 — Patch `clear_history` là dead code (critical)

Tôi patch `HistoryManager.clear_history`, nhưng session dùng `PerOperationHistory` (thay thế ở bước 3.2). Patch đó **không bao giờ chạy**. F-61 (undo sau clear) vì thế không được thực thi — fixture cũ không phủ nên không lộ.

Xác minh (probe): sau `clear_history`, `operations` rỗng, `can_undo=False`, undo trả `no_operations_to_undo`.

**Đã sửa:** implement `clear_history` trên `PerOperationHistory`, giữ baseline ẩn; `can_undo` cho phép undo về baseline ẩn; `get_history` ẩn baseline.

### S-03 — Undo/redo/restore thiếu `revision_id` trong `save` (major)

`_attach_save_status` không nhận `revision_id`, nên kết quả undo/redo/restore có `save` nhưng thiếu revision — trái contract §3.3 (phải nêu revision dirty).

Xác minh (probe): `undo save={'success': True, 'dirty': False}` — không có `revision_id`.

**Đã sửa:** truyền `revision_id` của revision hiện tại sau undo/redo, và `operation_id` cho restore.

### S-04 — `_seq` dùng chung cho audit và operation (minor)

Audit ID và operation ID lấy từ cùng `_seq`, nên dải ID xen nhau (`_000001` op, `_000002` audit, `_000003` op). Khó đọc log, dễ nhầm khi đối chiếu.

Xác minh (probe): `audit ids: [..._audit_000002]`, `op ids: [..._000001, ..._000003]`.

**Đã sửa:** thêm `_audit_seq` riêng.

### S-05 — `_inode_index` giữ entry cũ sau replace ngoài (minor)

Khi file bị thay thế bên ngoài, inode cũ còn trong `_inode_index`. Nếu inode đó được tái sử dụng cho file khác, hai file khác nhau có thể trùng key.

Xác minh (probe): key vẫn ổn định theo đường dẫn nên chưa gây lỗi ngay, nhưng chỉ mục phình và có rủi ro tái sử dụng inode.

**Đã sửa một phần:** ghi đè ánh xạ inode mới về key sau mỗi lần ghi. Rủi ro tái sử dụng inode vẫn còn — ghi nhận là giới hạn.

### S-06 — `_write_locks` tăng vô hạn (minor)

Mỗi đích mới tạo một `asyncio.Lock` không bao giờ được dọn. Với nhiều file, dict phình theo thời gian.

Xác minh (probe): 30 file → `write_locks` 1 → 31.

**Đã sửa:** `release` dọn lock khi không còn owner và lock không bị giữ.

## Kết quả verifier

```
PYTHONPATH=benchmarks/python:benchmarks/.deps:. .venv/bin/python benchmarks/python/verify_patch.py
→ Tổng: 62 ca, 62 pass, 0 fail
```

Trong đó 6 ca S-01…S-06 là fixture hồi quy cho đúng các lỗi self-review.

## Bài học

| Vấn đề | Nguyên nhân gốc |
| --- | --- |
| S-01 | Sửa theo finding nhưng không rà hết mọi đường thoát session |
| S-02 | Patch lên class không còn được dùng; fixture cũ không phủ F-61 |
| S-03 | Helper dùng chung nhưng tham số không đủ cho mọi caller |
| S-04, S-05, S-06 | Chi tiết vệ sinh dữ liệu, không ảnh hưởng correctness ngay |

S-02 là lỗi đáng chú ý nhất: fixture pass 56/56 nhưng một finding vẫn chưa được sửa, vì **không có fixture nào kiểm tra F-61**. Đây là lý do review độc lập cần kiểm tra cả **độ phủ fixture**, không chỉ kết quả pass.

## Giới hạn còn lại

| Giới hạn | Ghi chú |
| --- | --- |
| Rủi ro tái sử dụng inode | Chỉ mục inode có thể trỏ sai nếu OS tái dùng inode |
| Fixture lifecycle/cancel/restart | F-17, F-18, F-29 vẫn cần MCP client thật |
| **Review độc lập lần hai** | **Chưa có** — self-review không thay thế được |

## Điều hướng

[Mục lục](../README.md) · [Review độc lập](phase-0-baseline-patch-review.md) · [Xử lý review](phase-0-patch-fixes.md) · [Báo cáo baseline](../benchmarks/phase-0-baseline-report.md)
