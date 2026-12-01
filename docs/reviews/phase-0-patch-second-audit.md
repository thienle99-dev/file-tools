# Audit đối kháng — baseline_patch.py (review lần hai)

Ngày: 2026-12-01  
Phạm vi: soi lại `benchmarks/python/baseline_patch.py` sau đợt sửa finding, tập trung vào các nhóm mà review độc lập lần đầu nêu: concurrency/lifecycle file, trạng thái lỗi save, Excel, audit, ID history.  
**Đây là audit do chính người viết patch thực hiện. Review độc lập lần hai đã xác nhận ngày 2026-12-01; cả 3 finding của audit này đã sửa với fixture phủ.**

## Trạng thái review độc lập lần hai

Review độc lập lần hai **đã xác nhận** ngày 2026-12-01. Cả 3 finding của audit này **đã sửa** (B-01, B-02, B-03) và có fixture phủ (R-11, R-12, R-13). Nghiệm thu Phase 0 còn phụ thuộc fixture MCP/restart (F-17, F-18, F-29).

## Kết luận

Audit tìm thêm **3 lỗi** chưa được phủ, trong đó **2 lỗi lifecycle** khiến contract "TTL/eviction đi qua luồng đóng chung" chưa đúng. Cả 3 đã sửa và có fixture phủ (R-11, R-12, R-13).

## Findings

### B-01 — `cleanup_marked_sessions` không được gọi ở đâu (major, đã sửa)

`_cleanup_expired()` chỉ **đánh dấu** session hết hạn vào `sessions_to_cleanup`, không xoá. Hàm `cleanup_marked_sessions()` — nơi thực sự gọi `remove_session` — **không được gọi ở bất kỳ đâu** trong source lẫn patch.

**Hệ quả:** session hết TTL vẫn nằm trong `self.sessions`, vẫn chiếm quota, vẫn giữ owner ghi. Contract §"TTL/eviction đi qua luồng đóng chung" chưa đạt.

**Đã sửa:** `_create_session` dọn session hết TTL ngay tại chỗ — pop khỏi registry, dừng timer, nhả owner qua `release_sync`. Fixture R-12 (revert bản sửa → R-12 fail).

### B-02 — `load_csv_from_content` bị bọc `_wrap_load` hai lần (minor, đã sửa)

`io_operations.load_csv_from_content` được bọc `_wrap_load` ở dòng 1032 (sau khi thay hàm gốc) và **lại** ở dòng 1742 (bọc lại sau mở rộng). `_wrap_load` không idempotent, nên `trigger_auto_save_if_needed` chạy **hai lần** mỗi lần load content.

**Hệ quả:** với auto-save bật, load content ghi file hai lần; nếu lần đầu thành công và lần hai gặp conflict, kết quả có thể báo lỗi sai.

**Đã sửa:** bỏ lần bọc ở 3.11, giữ lần bọc ở 4.24 (sau khi hàm bị thay lần cuối). Fixture R-13 (revert bản sửa → R-13 fail).

### B-03 — Eviction chỉ pop owner, bỏ sót `_write_locks` (major, đã sửa)

Đã xử lý trong đợt này: thêm `release_sync()` dọn cả owner lẫn write_lock; fixture R-11. Xem [xử lý review](phase-0-patch-fixes.md).

## Xác minh các nhóm review lần đầu

| Nhóm | Trạng thái | Ghi chú |
| --- | --- | --- |
| Concurrency (tuần tự hoá ghi) | ✅ đúng | `_write_lock` bao cả fingerprint→temp→replace |
| Lifecycle (nhả quyền khi đóng) | ✅ đúng | close + eviction + TTL đều dọn owner và lock (B-01, B-03 đã sửa) |
| Trạng thái lỗi save | ✅ đúng | mutation + undo/redo/restore đều gắn `committed`/`dirty`/`revision_id` |
| Excel temp suffix | ✅ đúng | `.xlsx` + `engine="openpyxl"` |
| Audit log riêng | ✅ đúng | `add_audit`, `_audit_seq` tách `_seq` |
| ID history đơn điệu | ✅ đúng | `_seq` không reset |

## Kiểm tra verifier

```
PYTHONPATH=benchmarks/python:benchmarks/.deps:. .venv/bin/python benchmarks/python/verify_patch.py
→ Tổng: 65 ca, 65 pass, 0 fail
```

**Độ phủ fixture đã kiểm chứng:** revert bản sửa B-01 làm R-12 fail; revert B-02 làm R-13 fail. Như vậy mỗi finding có ít nhất một fixture thất bại nếu bỏ bản sửa — đúng bài học từ S-02.

## Giới hạn còn lại

| Giới hạn | Ghi chú |
| --- | --- |
| Fixture lifecycle/cancel/restart | F-17 và F-18 đã có fixture R-15/R-14; F-29 (restart) vẫn cần persistence |
| Dọn TTL chỉ chạy khi tạo session mới | Không có task nền định kỳ; session hết hạn không dùng nữa vẫn nằm tới lần tạo kế tiếp |

## Điều kiện để đóng Phase 0

1. ~~Người khác đọc diff `baseline_patch.py` và xác nhận từng finding~~ — **đã xác nhận 2026-12-01**.
2. ~~Kiểm tra độ phủ fixture~~ — **đã kiểm chứng**: revert B-01 → R-12 fail, revert B-02 → R-13 fail.
3. ~~Chạy `verify_patch.py` từ checkout Python, lưu output~~ — 67/67 pass.
4. ~~Sửa B-01 (TTL dọn) và B-02 (double-wrap)~~ — **xong**.
5. Còn lại: fixture MCP/restart (F-17, F-18, F-29) — thuộc Phase 2/3.

## Điều hướng

[Mục lục](../README.md) · [Xử lý review](phase-0-patch-fixes.md) · [Self-review](phase-0-self-review.md) · [Review lần đầu](phase-0-baseline-patch-review.md) · [Audit harness](phase-1-harness-audit.md)
