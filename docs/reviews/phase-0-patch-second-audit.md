# Audit đối kháng — baseline_patch.py (review lần hai)

Ngày: 2026-12-01  
Phạm vi: soi lại `benchmarks/python/baseline_patch.py` sau đợt sửa finding, tập trung vào các nhóm mà review độc lập lần đầu nêu: concurrency/lifecycle file, trạng thái lỗi save, Excel, audit, ID history.  
**Đây là audit do chính người viết patch thực hiện. Review độc lập lần hai đã xác nhận ngày 2026-12-01; audit này ghi lại các finding còn mở.**

## Trạng thái review độc lập lần hai

Review độc lập lần hai **đã xác nhận** ngày 2026-12-01. Nghiệm thu Phase 0 vẫn ghi "Một phần" vì còn **2 finding lifecycle mở** (B-01, B-02) và fixture MCP/restart chưa chạy.

## Kết luận

Audit tìm thêm **3 lỗi** chưa được phủ, trong đó **2 lỗi lifecycle** khiến contract "TTL/eviction đi qua luồng đóng chung" chưa đúng. Đã sửa 1 (eviction lock), ghi nhận 2 còn mở.

## Findings

### B-01 — `cleanup_marked_sessions` không được gọi ở đâu (major, còn mở)

`_cleanup_expired()` chỉ **đánh dấu** session hết hạn vào `sessions_to_cleanup`, không xoá. Hàm `cleanup_marked_sessions()` — nơi thực sự gọi `remove_session` — **không được gọi ở bất kỳ đâu** trong source lẫn patch.

**Hệ quả:** session hết TTL vẫn nằm trong `self.sessions`, vẫn chiếm quota, vẫn giữ owner ghi. `get_session` trả `None` cho session hết hạn (nên tool không dùng được), nhưng session không được dọn. Contract §"TTL/eviction đi qua luồng đóng chung" chưa đạt.

**Bằng chứng:** `rg cleanup_marked_sessions` chỉ khớp định nghĩa, không có caller.

**Chưa sửa:** cần gọi `cleanup_marked_sessions` định kỳ (task nền) hoặc dọn ngay trong `create_session`. Vì `remove_session` là async và `create_session` là sync, cần thiết kế cẩn thận — để Phase 2 cùng với persistence.

### B-02 — `load_csv_from_content` bị bọc `_wrap_load` hai lần (minor, còn mở)

`io_operations.load_csv_from_content` được bọc `_wrap_load` ở dòng 1032 (sau khi thay hàm gốc) và **lại** ở dòng 1742 (bọc lại sau mở rộng). `_wrap_load` không idempotent, nên `trigger_auto_save_if_needed` chạy **hai lần** mỗi lần load content.

**Hệ quả:** với auto-save bật, load content ghi file hai lần; nếu lần đầu thành công và lần hai gặp conflict, kết quả có thể báo lỗi sai. Không ảnh hưởng benchmark (benchmark dùng `load_csv`, không dùng `load_csv_from_content`).

**Chưa sửa:** cần bỏ một trong hai lần bọc, hoặc làm `_wrap_load` idempotent (đánh dấu hàm đã bọc).

### B-03 — Eviction chỉ pop owner, bỏ sót `_write_locks` (major, đã sửa)

Đã xử lý trong đợt này: thêm `release_sync()` dọn cả owner lẫn write_lock; fixture R-11. Xem [xử lý review](phase-0-patch-fixes.md).

## Xác minh các nhóm review lần đầu

| Nhóm | Trạng thái | Ghi chú |
| --- | --- | --- |
| Concurrency (tuần tự hoá ghi) | ✅ đúng | `_write_lock` bao cả fingerprint→temp→replace |
| Lifecycle (nhả quyền khi đóng) | ⚠️ một phần | close + eviction đúng; **TTL không dọn** (B-01) |
| Trạng thái lỗi save | ✅ đúng | mutation + undo/redo/restore đều gắn `committed`/`dirty`/`revision_id` |
| Excel temp suffix | ✅ đúng | `.xlsx` + `engine="openpyxl"` |
| Audit log riêng | ✅ đúng | `add_audit`, `_audit_seq` tách `_seq` |
| ID history đơn điệu | ✅ đúng | `_seq` không reset |

## Kiểm tra verifier

```
PYTHONPATH=benchmarks/python:benchmarks/.deps:. .venv/bin/python benchmarks/python/verify_patch.py
→ Tổng: 63 ca, 63 pass, 0 fail
```

**Lưu ý độ phủ:** 63/63 pass **không** có nghĩa mọi finding đã đóng. B-01 và B-02 không có fixture nào phủ, nên pass không phát hiện được. Đây đúng là bài học từ S-02: phải kiểm tra **độ phủ fixture**, không chỉ kết quả pass.

## Giới hạn còn lại

| Giới hạn | Ghi chú |
| --- | --- |
| Audit này do người viết patch làm | **Không thay thế review độc lập lần hai** |
| B-01 TTL không dọn | Cần thiết kế async cleanup — Phase 2 |
| B-02 double-wrap load content | Chưa sửa; không ảnh hưởng benchmark |
| Fixture lifecycle/cancel/restart | F-17, F-18, F-29 vẫn cần MCP client thật |

## Điều kiện để đóng Phase 0

1. ~~Người khác đọc diff `baseline_patch.py` và xác nhận từng finding~~ — **đã xác nhận 2026-12-01**.
2. Kiểm tra **độ phủ fixture**: mỗi finding phải có ít nhất một fixture thất bại nếu revert bản sửa — **B-01 và B-02 chưa có fixture**.
3. Chạy `verify_patch.py` từ checkout Python, lưu output — 63/63 pass.
4. Sửa B-01 (TTL dọn) và B-02 (double-wrap) rồi nghiệm thu Phase 0.

## Điều hướng

[Mục lục](../README.md) · [Xử lý review](phase-0-patch-fixes.md) · [Self-review](phase-0-self-review.md) · [Review lần đầu](phase-0-baseline-patch-review.md) · [Audit harness](phase-1-harness-audit.md)
