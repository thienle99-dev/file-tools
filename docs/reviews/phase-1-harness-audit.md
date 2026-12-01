# Audit đối kháng — harness và số liệu Phase 1

Ngày: 2026-12-01  
Phạm vi: soi lại `benchmarks/run.py`, `benchmarks/flow.py`, `benchmarks/startup.py`, `benchmarks/multi_session.py`, `benchmarks/python/bench_worker*.py`, và các artifact trong `benchmarks/results/`.  
**Đây là audit do chính người viết harness thực hiện, KHÔNG thay thế review độc lập.** Người viết không thể tự đánh dấu nghiệm thu.

## Kết luận

Audit tìm thấy **1 lỗi nghiêm trọng** trong harness nhiều session (đã sửa) khiến kết luận "server không scale theo session" là **sai**. Các harness khác (run/flow/startup) không tìm thấy lỗi cùng loại, nhưng còn giới hạn phương pháp chưa xử lý.

## Findings

### A-01 — Client nhiều session tuần tự hoá trên lock (critical, đã sửa)

`multi_session.py` bản đầu dùng `threading.Lock` bao quanh **cả** send+recv trong `Client.call()`. N thread trong mode `shared` vì thế **xếp hàng trên lock**, mỗi thời điểm chỉ một request chạy. Phép đo "N session song song" thực chất đo **N session tuần tự**.

**Bằng chứng:** throughput `shared` phẳng ~15 sess/s ở N=1,2,4,8 (100 MB) — dấu hiệu tuần tự hoá, không phải giới hạn server.

**Đã sửa:** viết lại client bằng asyncio — một reader task đọc stdout và dispatch phản hồi theo `id`, nhiều coroutine gửi request đồng thời trên cùng kết nối mà không chặn nhau.

**Sau khi sửa (10 MB):** `shared` throughput 53 → 72 sess/s khi N=1→4, tức **có** tăng. Kết luận cũ "server không scale" bị bác bỏ; số liệu 100 MB được đo lại.

**Bài học:** lỗi này cùng loại với 3 lỗi "so lệch tầng" ở lần đo 4 — phía đo áp một ràng buộc (lock) mà phía được đo không có, làm sai kết luận về hệ thống.

### A-02 — `flow.py` đo pandas và Rust khác schema (đã xử lý, còn giới hạn)

`flow.py` phải đọc số cột qua `get_session_info` cho pandas vì `add_column`/`undo`/`redo` của pandas không trả `columns`. Điều này thêm **3 round-trip MCP** cho pandas mà Rust không có, làm pandas trông chậm hơn thực tế.

**Ảnh hưởng:** cổng vs pandas đạt qua latency với biên rất lớn (86–93%), nên 3 round-trip thêm không đổi kết luận. Nhưng con số tuyệt đối của pandas trong `flow.py` **không so trực tiếp** được với Rust.

**Chưa sửa:** cần thêm `columns` vào response pandas hoặc đo cả hai qua cùng một đường.

### A-03 — `run.py` đo pandas ở tầng tool, Rust qua stdio (đã ghi, còn giới hạn)

Bảng 4.1/4.2: pandas gọi thẳng `io_operations`/`transformations`, Rust đi qua MCP stdio. Đây là so sánh **bất lợi cho Rust**, nên kết luận "Rust nhanh hơn" vẫn giữ, nhưng không phải so sánh cùng tầng.

**Đã ghi** trong báo cáo §5.1. Phép đo cùng tầng là `flow.py` (§4.4).

### A-04 — Sort đo 5 lượt, không phải 10 (đã ghi)

Sau khi tối ưu `sort_data`, chỉ đo lại Rust với 5 lượt; số liệu Python dùng từ lần đo 6. Median từ 5 lượt kém ổn định hơn 10 lượt.

**Đã ghi** trong giới hạn §7.

### A-05 — RSS `rust_engine` không so được (đã ghi)

Bench engine chạy cả 10 lượt trong một process; MCP spawn process mới mỗi lượt. Đã ghi trong §5.3.

## Kiểm tra tính nhất quán số liệu

| Kiểm tra | Kết quả |
| --- | --- |
| Số liệu trong `phase-1-performance.md` khớp artifact JSON | ✅ khớp (đối chiếu bằng script) |
| Số liệu trong `README.md` khớp artifact | ✅ khớp |
| SHA-256 artifact trong archive khớp file thật | ✅ khớp |
| Invalid run = 0 ở mọi ca | ✅ |
| Bảng markdown cân cột | ✅ |

## Giới hạn còn lại

| Giới hạn | Ghi chú |
| --- | --- |
| Audit này do người viết harness làm | **Không thay thế review độc lập** |
| A-02, A-03: pandas đo khác đường | Cần đo cùng tầng để so tuyệt đối |
| A-04: sort 5 lượt | Cần đo lại 10 lượt nếu dùng cho quyết định |
| Chưa có người thứ hai chạy lại harness | Số liệu chưa tái lập độc lập |

## Điều kiện để review độc lập thực sự

1. Người khác chạy lại `run.py`, `flow.py`, `startup.py`, `multi_session.py` trên máy tương đương.
2. Đối chiếu artifact mới với artifact trong archive.
3. Kiểm tra độ phủ fixture (không chỉ pass/fail) — bài học từ S-02.
4. Ký duyệt hoặc bác bỏ từng ngưỡng cổng.

## Điều hướng

[Mục lục](../README.md) · [Báo cáo performance](../benchmarks/phase-1-performance.md) · [Review 7 lỗi](phase-1-benchmark-review.md) · [Phase 1](../phases/phase-1-prototype.md)
