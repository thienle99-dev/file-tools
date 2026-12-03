# Review benchmark Phase 1 — 7 lỗi phương pháp

Ngày: 2026-11-27  
Phạm vi: review harness `benchmarks/run.py`, artifact `phase-1-benchmark.json`, và báo cáo `phase-1-performance.md`.  
Kết luận: **lần đo không hợp lệ cho quyết định.** Cổng performance đóng cho tới khi sửa xong.

## Tóm tắt

| # | Lỗi | Mức | Trạng thái |
| --- | --- | --- | --- |
| 1 | RSS không phải peak RSS | critical | **Một phần** — mỗi cấu hình chạy process riêng và lấy high-water RSS; cần đảm bảo workload correctness và đo phạm vi cùng nhau trước khi dùng cổng |
| 2 | Provenance không bền vững | critical | **Một phần** — artifact cũ được checksum; harness mới thêm manifest và unique output, cần xác minh artifact chạy mới |
| 3 | Không xác thực workload | critical | **Chưa đạt** — worker Polars có chế độ exact riêng nhưng chưa chạy trước benchmark; Rust MCP chưa kiểm tra chính xác bytes auto-save |
| 4 | So sánh lệch tầng | high | **Đã sửa ở cấu trúc báo cáo** — engine so engine, MCP để riêng; chưa có benchmark mới đủ căn cứ |
| 5 | Throughput luôn 0 | medium | **Đang sửa** — Rust engine xuất số dòng theo ca; cần xác minh artifact mới và sửa nghĩa throughput ở các backend |
| 6 | RSS của `rust_engine` = 0 | medium | **Đã sửa trong code** — process bench lấy `getrusage`; cần correctness/repro run mới |
| 7 | Mẫu `rust_engine` giả | critical | **Đã sửa trong code** — harness nhận samples thô; artifact `152044` có giá trị khác nhau. Không suy ra workload hợp lệ từ điều này |

Lần đo trước: `benchmarks/results/phase-1-benchmark-2026-11-27T152044.json`, 0 invalid run theo kiểm tra nông của harness; không dùng để mở cổng. Checksum và trạng thái từng artifact ở [archive](../benchmarks/phase-1-artifact-archive.md). Xem [báo cáo performance](../benchmarks/phase-1-performance.md).

## Bổ sung sau lần đo 2 — 3 lỗi đo còn lại

Khi bổ sung 500 MB, phát hiện thêm ba lỗi cùng loại "so lệch tầng": phía Rust kiểm tra **ngoài** process đo, phía Python kiểm tra **trong** process đo.

| # | Lỗi | Bằng chứng | Trạng thái |
| --- | --- | --- | --- |
| 8 | `frame_sha256()` tạo chuỗi + bytes CSV trong process Python được đo | Peak RSS 1364 → 2374 MB khi hash frame 500 MB | **Đã sửa** — hash qua file tạm, đọc theo chunk |
| 9 | `pl.read_csv(out)` nạp lại toàn bộ file trong process được đo | Cùng bản chất với #8 | **Đã sửa** — đếm dòng bằng `csv.reader` theo luồng |
| 10 | Worker Python giữ 2 frame validate trong process được đo | Peak RSS 1364 → 1678 MB khi giữ `expected_filter` + `expected_add` | **Đã sửa** — lượt đo dùng kiểm tra rẻ; so khớp từng ô chỉ ở lượt `--exact` riêng |

Hệ quả trước khi sửa: RSS Python bị báo cao giả (889 MB @100 MB, 3339 MB @500 MB). Sau khi sửa: 584 MB và 2048 MB.

Lần đo 4 (đủ 10/100/500 MB, harness đã sửa): `benchmarks/results/phase-1-benchmark-2026-11-27T172045.json`, 0 invalid run.


## 1. RSS không phải peak RSS (critical)

`peak_rss_kb()` chạy `ps -o rss= -p <pid>` — đây là **RSS tại một thời điểm**, không phải peak.

Nghiêm trọng hơn: phía Python đo `peak_rss_kb(os.getpid())`, tức **process harness**, không phải process workload. Harness tích luỹ bộ nhớ qua các lượt (mỗi lượt tạo `CsvService` mới, không giải phóng), nên RSS đo được phản ánh cả rác của lượt trước.

**Hệ quả:** con số "RSS thấp hơn 58%" không đủ căn cứ. Cổng quyết định dựa trên RSS chưa được chứng minh.

**Cách sửa:** dùng `os.wait4()` để lấy `ru_maxrss` thật của process con; với Python, chạy workload trong process riêng.

## 2. Provenance không bền vững (critical)

`benchmarks/results/` nằm trong `.gitignore`. File JSON đã bị ghi đè nhiều lần trong quá trình phát triển, nên không thể chứng minh artifact khớp với lần đo tạo ra báo cáo.

**Đã làm:** đóng băng bản hiện tại vào `benchmarks/results/frozen/` kèm SHA-256, commit, hash binary, hash fixture; gỡ `benchmarks/results/` khỏi `.gitignore`.

## 3. Không xác thực workload (critical)

`RustClient.call()` chỉ trả `structuredContent`, bỏ qua `error` và `isError`. Không có bước nào xác minh:

- Số dòng sau filter/undo/redo có đúng không
- File sau `save_csv` có đúng nội dung không
- `configure_auto_save` có thật sự bật không

**Hệ quả:** lượt lỗi vẫn được tính vào median. Lỗi này đã xảy ra thật ở lần chạy đầu (binary cũ, `configure_auto_save` trả `tool not found`) và harness **không phát hiện được**.

## 4. So sánh lệch tầng (high)

Bảng chính đặt `rust` (end-to-end qua MCP) cạnh `python_polars` (engine trực tiếp). Đây không phải so sánh ngang hàng.

**Cách sửa:** `rust_engine` vs `python_polars` là bảng chính; Rust MCP báo riêng để thể hiện chi phí transport. Nếu chưa có MCP adapter cho Python, ghi rõ giới hạn.

## 5. Throughput luôn 0 (medium)

`summarize(sub)` ở cả 3 chỗ gọi đều bỏ tham số `rows`, nên `throughput_rows_per_s` mặc định bằng 0 ở 72/72 dòng.

## 6. RSS của `rust_engine` = 0 (medium)

`Sample(case, "rust_engine", size_mb, stats["median_ms"], 0)` — tham số cuối là `rss_kb`, luôn truyền 0. Không thể so bộ nhớ engine trực tiếp.

## 7. Mẫu `rust_engine` giả (critical)

`bench_rust_engine` lặp `stats["median_ms"]` 10 lần thay vì dùng 10 lượt thật:

```python
for _ in range(stats["runs"]):
    samples.append(Sample(case, "rust_engine", size_mb, stats["median_ms"], 0))
```

Artifact xác nhận **24/24 dòng `rust_engine` có `min == median == max == p95`**.

**Hệ quả:** toàn bộ cột `rust_engine` không phải thống kê. §5.1 và §5.2 của báo cáo (phân tích overhead MCP) không đủ căn cứ.

**Lưu ý:** báo cáo trước đó ghi "đã sửa" cho lỗi này — **sai**. Đã sửa lại trong báo cáo.

## Thứ tự sửa

1. Đo peak RSS thật trong process workload riêng cho từng cấu hình
2. Trả dữ liệu từng lượt từ Rust engine; tính median/min/max/p95 từ các lượt đó
3. Truyền số dòng thật để throughput không bằng 0
4. Kiểm tra lỗi MCP, success, số dòng sau filter/undo/redo, nội dung file sau save/auto-save
5. Chốt phép so sánh cùng tầng
6. Đảm bảo baseline tương đương chức năng: xử lý blocker Phase 0 patch review, chạy correctness trước benchmark
7. Chạy lại 10/100/500 MB, ≥10 lượt cho median, ≥30 nếu báo p95
8. Lưu samples thô và provenance

## Điều kiện mở lại cổng

- Correctness đạt
- Artifact tái lập được
- Các metric dùng trong ngưỡng quyết định đã được đo đúng

## Cập nhật — lần đo 7 (2026-12-03)

Review độc lập lần đo 6 tìm thêm lỗi toàn vẹn dữ liệu (RSS-reduction lấy từ lần đo khác, sort "sau tối ưu" không có artifact, provenance tự mâu thuẫn, startup đo pandas chưa patch, nhiều session lệch workload). Lần đo 7 đã sửa và đo lại:

| Lỗi | Trạng thái lần đo 7 |
| --- | --- |
| Provenance tự mâu thuẫn | **Đã sửa** — manifest và env cùng commit `7ddcabc`, cùng binary hash |
| RSS-reduction lấy từ lần đo khác | **Đã sửa** — tính từ chính artifact lần đo 7 |
| Sort "sau tối ưu" không có artifact | **Đã sửa** — artifact lần đo 7 có mẫu sort thật (500 MB engine 255.62 ms) |
| Startup đo pandas chưa patch | **Đã sửa** — startup chạy `pandas_server.py` (đã patch) |
| Nhiều session lệch workload | **Đã sửa** — cả hai mode gồm load, load song song |
| Rust MCP chưa xác thực auto-save | **Đã sửa** — kiểm file nguồn sau redo khi auto-save bật |

Kết quả lần đo 7: cổng vs pandas đạt qua latency (86–93%); cổng vs Python + Polars đạt qua RSS ở 100 MB (34–37%) nhưng **không đạt ở 500 MB** (16%). Xem [báo cáo performance](../benchmarks/phase-1-performance.md).

## Điều hướng

[Mục lục](../README.md) · [Artifact đóng băng](../benchmarks/phase-1-frozen-artifact.md) · [Báo cáo performance](../benchmarks/phase-1-performance.md)
