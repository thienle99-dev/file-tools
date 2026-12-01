# Xử lý review độc lập — baseline patch Phase 0

Ngày xử lý: 2026-11-27  
Review nguồn: [phase-0-baseline-patch-review.md](phase-0-baseline-patch-review.md)  
Tham chiếu: [Báo cáo baseline](../benchmarks/phase-0-baseline-report.md) · [Behavior contract](../contracts/behavior-contract.md).

## Kết luận review

Review độc lập kết luận **chưa chấp nhận** patch làm baseline tương đương chức năng, với 8 finding Major và 2 Minor. Tài liệu này ghi cách xử lý từng finding và bằng chứng.

## Trạng thái xử lý

| # | Finding | Mức | Trạng thái | Bằng chứng |
| --- | --- | --- | --- | --- |
| 1 | Cùng owner có thể ghi đồng thời một đích | Major | **Đã sửa** | `_write_lock` tuần tự hoá toàn bộ thao tác ghi theo key; fixture R-01 |
| 2 | Quyền ghi không giải phóng khi đóng session | Major | **Đã sửa** | `remove_session` dừng timer rồi nhả owner; fixture R-02 |
| 3 | Export cùng đích nhả quyền của chính session | Major | **Đã sửa** | `release_after` chỉ bật khi đích khác đích session; fixture R-03 |
| 4 | Lỗi auto-save bị che như mutation thành công | Major | **Đã sửa** | Kết quả có `save` với `committed`/`dirty`/`revision_id`/`error`; fixture R-04 |
| 5 | Auto-save Excel ghi vào temp `.tmp` | Major | **Đã sửa** | `temp_suffix` khớp định dạng + `engine="openpyxl"`; fixture R-05 |
| 6 | Audit analytics bị bỏ hẳn | Major | **Đã sửa** | `add_audit` ghi log riêng, không cắt redo; fixture R-06 |
| 7 | Operation ID lặp sau retention | Major | **Đã sửa** | `_seq` đơn điệu, không reset; fixture R-07 |
| 8 | Key sentinel null va chạm dữ liệu | Major | **Đã sửa** | Thêm `value_counts_typed` có tag kiểu; fixture R-08 |
| 9 | Default export đổi thành lỗi | Minor | **Đã sửa** | `ExportFormat(format or "csv")`; fixture R-09 |
| 10 | Hard link chưa hợp nhất | Minor | **Đã sửa** | Chỉ mục inode → key; fixture R-10 |
| 11 | Eviction chỉ pop owner, bỏ sót `_write_locks` | Major | **Đã sửa** | `release_sync` dọn cả owner lẫn lock; fixture R-11 |
| 12 | Session hết TTL không được dọn (`cleanup_marked_sessions` không có caller) | Major | **Đã sửa** | `_create_session` dọn session hết hạn + nhả owner; fixture R-12 |
| 13 | `load_csv_from_content` bị bọc `_wrap_load` hai lần | Minor | **Đã sửa** | Bỏ lần bọc ở 3.11, giữ 4.24; fixture R-13 |
| 14 | Đóng session khi save đang chạy không chờ write (F-18) | Major | **Đã sửa** | `_remove_session` chờ write_lock rồi mới nhả owner; fixture R-14; test Rust `close_waits_for_running_write_before_releasing` |
| 15 | Huỷ request khi save đang chạy rò owner (F-17) | Major | **Đã sửa** | `write()` nhả owner trong `except CancelledError`; fixture R-15 |

## Chi tiết sửa

### 1. Tuần tự hoá ghi theo đích

Trước: `_lock` chỉ giữ khi kiểm tra fingerprint, thả trước khi tạo temp và replace. Hai write cùng owner có thể đan xen.

Sau: thêm `_write_locks: dict[str, asyncio.Lock]`, mỗi key đích có một lock riêng. Toàn bộ chuỗi kiểm tra fingerprint → temp → fsync → replace → cập nhật fingerprint nằm trong lock đó.

### 2. Nhả quyền khi đóng session

Trước: `release_session` là helper không được nối vào đâu.

Sau: bọc `SessionManager.remove_session` để dừng periodic timer rồi nhả owner trên đích đã gắn. TTL/eviction đi qua `remove_session` nên cũng được phủ.

### 3. Export cùng đích

Trước: export luôn `release_after=True`, nên export vào đích của chính session xoá quyền lâu dài.

Sau: so `_path_key(file_path)` với `_path_key(session.file_path)`. Nếu trùng, `release_after=False` — dùng quyền hiện tại, không nhả.

### 4. Báo lỗi auto-save sau commit

Trước: wrapper bỏ qua kết quả `trigger_auto_save_if_needed`.

Sau: kết quả mutation có khoá `save`:

```json
{"success": true, "save": {"success": false, "committed": true,
 "revision_id": "...", "dirty": true, "error": "...", "code": "file_conflict"}}
```

Undo/redo/restore dùng cùng helper `_attach_save_status`.

### 5. Excel temp suffix

Trước: temp luôn `.tmp`; pandas không suy được engine Excel.

Sau: `_TEMP_SUFFIX` ánh xạ format → đuôi (`.xlsx` cho Excel), truyền vào `write(temp_suffix=...)`. Thêm `engine="openpyxl"` tường minh.

### 6. Audit log riêng

Trước: `record_operation` return sớm với operation audit, không ghi gì.

Sau: `PerOperationHistory.add_audit` ghi vào `self.audit`, không tạo revision, không cắt redo, không auto-save.

### 7. Operation ID đơn điệu

Trước: `f"{session_id}_{len(self.operations):06d}"` — sau retention, `len` ghim ở `max_history` nên ID lặp.

Sau: `self._seq += 1` mỗi lần, không reset khi cắt nhánh redo hay retention.

### 8. Value counts có tag kiểu

Trước: null → `"<null>"`, va chạm với literal `"<null>"`.

Sau: thêm `value_counts_typed` là danh sách `{kind, value, count}` với `kind ∈ {null, bool, number, string}`. Map cũ `value_counts` vẫn giữ cho key không trùng; key va chạm được đặt `null` để buộc dùng bản typed.

### 9. Default export

Trước: `ExportFormat(format)` ném `ValueError` khi `format=None`.

Sau: `ExportFormat(format or "csv")`.

### 10. Hard link

Trước: `Path.resolve()` chỉ hợp nhất symlink.

Sau: `_inode_of` lấy `(st_dev, st_ino)`; `_inode_index` ánh xạ inode → key. Sau `os.replace`, inode mới được ánh xạ về key cũ để lần truy cập sau vẫn trúng.

## Kết quả verifier

```
PYTHONPATH=benchmarks/python:benchmarks/.deps:. .venv/bin/python benchmarks/python/verify_patch.py
→ Tổng: 66 ca, 66 pass, 0 fail
```

Trong đó 15 ca R-01…R-15 là fixture hồi quy cho đúng các finding của review và audit, 6 ca S-01…S-06 cho self-review.

## Giới hạn còn lại

| Giới hạn | Ghi chú |
| --- | --- |
| Hard link trên filesystem không hỗ trợ | Fixture R-10 bỏ qua nếu `os.link` lỗi |
| Race với writer ngoài giữa kiểm tra và replace | Không loại bỏ được; contract §4.5 đã nêu |
| Fixture lifecycle/cancel/restart | F-17, F-18, F-29 vẫn cần MCP client thật |
| Review lại diff | Cần người review độc lập xác nhận lần hai |

## Cổng tiếp theo

Theo review §"Cổng tiếp theo":

1. ✅ Sửa các finding Major trong artifact patch baseline, không sửa checkout Python gốc.
2. ✅ Thêm fixture cho từng finding mới (R-01…R-10).
3. ✅ Chạy verifier từ checkout Python, lưu output (56/56 pass).
4. ⬜ **Review độc lập lại diff** và đánh dấu nghiệm thu Phase 0 sau khi mọi blocker đóng.

Bước 4 chưa hoàn tất: cần người review độc lập xác nhận. Patch **chưa** được dùng để kết luận speedup.

## Điều hướng

[Mục lục](../README.md) · [Review nguồn](phase-0-baseline-patch-review.md) · [Báo cáo baseline](../benchmarks/phase-0-baseline-report.md) · [Quyết định Phase 0](phase-0-decisions.md)
