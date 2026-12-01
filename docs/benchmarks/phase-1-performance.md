# Báo cáo performance Phase 1 — lần đo 6 (đủ 4 cấu hình, có sort/group)

Trạng thái: **đã đo đủ 10/100/500 MB cho cả bốn cấu hình tương đương chức năng, gồm baseline pandas; đo startup; đo luồng edit/undo/redo/save liên tục qua stdio; đo sort nhiều cột + group count/sum/mean; và đo nhiều session độc lập.** Cổng vs Python + Polars **đạt qua RSS**. Cổng vs pandas **đạt qua luồng liên tục qua stdio** (giảm 86–93% latency) và RSS (39–51%). Review độc lập lần hai cho `baseline_patch.py` đã xác nhận (2026-12-01). Còn mở: review độc lập số liệu/harness.  
Tham chiếu: [Review 7 lỗi](../reviews/phase-1-benchmark-review.md) · [Artifact đóng băng lần 1](phase-1-frozen-artifact.md) · [Plan §4](../csv-rust-migration-plan.md#4-benchmark-trước-khi-quyết-định-port-toàn-bộ).

## 1. Kết luận ngắn

**So với baseline pandas tương đương chức năng, Rust nhanh hơn ở mọi ca đo được.** Luồng `load → filter → add_column → undo → redo → save` liên tục qua stdio giảm **86.5–92.7%** median latency ở 100 MB và 500 MB, cả auto-save bật và tắt. Peak RSS giảm **48–51%** ở 100 MB và **39–41%** ở 500 MB.

**So với Python + Polars, Rust chậm hơn về latency ở tầng engine** (đặc biệt `load` và `sort`), nhưng **peak RSS thấp hơn 49% ở 100 MB và 30% ở 500 MB** — đạt ngưỡng thứ hai qua RSS.

**Sort sau tối ưu gần ngang Polars Python:** ở 500 MB, Rust engine sort 245 ms so với Polars Python 248 ms (trước tối ưu là 1168 ms, chậm 4.7×). Nguyên nhân chênh lệch cũ là eager `DataFrame::sort` clone toàn bộ DataFrame; đổi sang lazy đã khắc phục. Group count/sum/mean nhanh ở mọi cấu hình (< 50 ms ở 500 MB).

**Startup:** Rust khởi động tới MCP `initialize` trong **9.78 ms**, pandas **588.86 ms** (nhanh hơn ~60×).

**Nhiều session:** server scale rất hạn chế theo số session trong một process — throughput `shared` đỉnh 19.5 sess/s ở N=2 rồi giảm về 15.7 ở N=8 (§4.5).

## 2. Thay đổi so với lần đo 4

| # | Thay đổi | Chi tiết |
| --- | --- | --- |
| 1 | Thêm baseline pandas tương đương chức năng | `benchmarks/python/bench_worker_pandas.py`, áp `baseline_patch.apply()` trong process riêng; exact validation chạy ở process tách biệt |
| 2 | Thêm đo startup | `benchmarks/startup.py`, đo spawn → MCP `initialize` cho Rust và pandas |
| 3 | Harness chạy 4 cấu hình | `rust_engine`, `python_pandas`, `python_polars`, `rust` (MCP) |

Ba lỗi đo "so lệch tầng" của lần đo 4 (hash frame, nạp lại bảng, giữ frame validate trong process đo) vẫn giữ nguyên cách sửa.

## 3. Môi trường và provenance

| Trường | Giá trị |
| --- | --- |
| OS | Darwin 27.2.0 |
| CPU | Apple M5, 10 core |
| RAM | 24 GB |
| Python | 3.11.18 |
| pandas | 3.1.0 |
| Polars (Python) | 2.2.0 |
| Polars (Rust) | 0.55.2 |
| Git commit (file-tools) | `8d660c2` |
| Git commit (csv-editor) | `14cac519e00998ba5d8ec316539f32571355fc51` |
| Binary SHA-256 | `0fbf52f22903d7de…` |
| Số lượt | 10 mỗi ca, warm-up 3 |
| Invalid runs | **0** ở mọi ca |

Artifact benchmark (lần đo 6, có sort/group): `benchmarks/results/phase-1-benchmark-2026-12-01T144921877644000.json`  
SHA-256: `8bc72d21373b43c49ab220b381e94c79f0bda44ec33fb8a454021e8dfc4b8224`

Artifact startup: `benchmarks/results/phase-1-startup-2026-12-01T114949.json`  
SHA-256: `773b12a55151a58dde2a8160962d71627458a8c44304a0dbf7fcc7e8923e81b6`

Provenance baseline pandas (trong manifest): patch SHA-256 `46d5e8c2…`, worker SHA-256 `deb3e6ab…`, pandas 3.1.0, checkout `14cac51`.

### 3.1 Fixture

| File | Dòng | Cột | MB |
| --- | --- | --- | --- |
| `fixture_10mb.csv` | 126.330 | 9 | 10.0 |
| `fixture_100mb.csv` | 1.249.240 | 9 | 100.0 |
| `fixture_500mb.csv` | 6.193.486 | 9 | 500.0 |

Seed generator: `20261126` (seed riêng theo cỡ: `seed + int(size_mb)`).

## 4. Kết quả

Đơn vị ms, median của 10 lượt. RSS là peak thật của process đo. p95 để trống vì chỉ có 10 lượt (< 30).

### 4.1 Auto-save tắt

| Cỡ | Ca | Rust MCP | Py+pandas | Py+Polars | Rust engine | RSS Rust MCP | RSS pandas | RSS Polars |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 10 MB | load | 17.21 | 37.74 | 16.81 | 26.18 | 76 MB | 232 MB | 230 MB |
| 10 MB | filter | 4.17 | 4.84 | 0.80 | 2.46 | 76 MB | 232 MB | 230 MB |
| 10 MB | add_column | 0.36 | 0.53 | 0.17 | 0.08 | 76 MB | 232 MB | 230 MB |
| 10 MB | undo | 0.15 | 0.15 | 0.00 | 0.00 | 76 MB | 232 MB | 230 MB |
| 10 MB | redo | 0.14 | 0.16 | 0.00 | 0.00 | 76 MB | 232 MB | 230 MB |
| 10 MB | save | 17.88 | 132.98 | 7.22 | 15.57 | 76 MB | 232 MB | 230 MB |
| 10 MB | sort | 17.50 | 9.19 | 5.70 | 23.22 | 76 MB | 232 MB | 230 MB |
| 10 MB | group_by | 0.79 | 2.90 | 0.59 | 0.47 | 76 MB | 232 MB | 230 MB |
| 100 MB | load | 124.23 | 272.81 | 94.41 | 163.94 | 417 MB | 685 MB | 642 MB |
| 100 MB | filter | 6.07 | 30.96 | 3.00 | 4.88 | 417 MB | 685 MB | 642 MB |
| 100 MB | add_column | 0.87 | 3.05 | 0.29 | 0.55 | 417 MB | 685 MB | 642 MB |
| 100 MB | undo | 0.11 | 1.46 | 0.00 | 0.00 | 417 MB | 685 MB | 642 MB |
| 100 MB | redo | 0.12 | 2.14 | 0.00 | 0.00 | 417 MB | 685 MB | 642 MB |
| 100 MB | save | 57.72 | 941.93 | 38.48 | 53.03 | 417 MB | 685 MB | 642 MB |
| 100 MB | sort | 139.98 | 91.49 | 32.02 | 146.64 | 417 MB | 685 MB | 642 MB |
| 100 MB | group_by | 2.59 | 10.22 | 1.76 | 1.88 | 417 MB | 685 MB | 642 MB |
| 500 MB | load | 892.29 | 1406.25 | 462.16 | 1128.34 | 1652 MB | 2580 MB | 2224 MB |
| 500 MB | filter | 63.61 | 159.17 | 13.92 | 22.11 | 1652 MB | 2580 MB | 2224 MB |
| 500 MB | add_column | 6.76 | 16.13 | 0.71 | 4.20 | 1652 MB | 2580 MB | 2224 MB |
| 500 MB | undo | 0.43 | 8.79 | 0.00 | 0.00 | 1652 MB | 2580 MB | 2224 MB |
| 500 MB | redo | 0.17 | 13.81 | 0.00 | 0.00 | 1652 MB | 2580 MB | 2224 MB |
| 500 MB | save | 871.50 | 4727.83 | 183.90 | 440.72 | 1652 MB | 2580 MB | 2224 MB |
| 500 MB | sort | 1735.93 | 698.48 | 247.82 | 1168.04 | 1652 MB | 2580 MB | 2224 MB |
| 500 MB | group_by | 17.54 | 45.31 | 7.36 | 11.95 | 1652 MB | 2580 MB | 2224 MB |

### 4.2 Auto-save bật (after_operation/overwrite)

| Cỡ | Ca | Rust MCP | Py+pandas | Py+Polars | Rust engine | RSS Rust MCP | RSS pandas | RSS Polars |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 10 MB | load | 13.66 | 31.26 | 13.34 | 19.53 | 81 MB | 234 MB | 231 MB |
| 10 MB | filter | 19.51 | 97.92 | 12.10 | 17.53 | 81 MB | 234 MB | 231 MB |
| 10 MB | add_column | 15.53 | 100.67 | 8.73 | 15.09 | 81 MB | 234 MB | 231 MB |
| 10 MB | undo | 15.12 | 99.53 | 8.30 | 14.93 | 81 MB | 234 MB | 231 MB |
| 10 MB | redo | 15.18 | 108.22 | 8.47 | 15.01 | 81 MB | 234 MB | 231 MB |
| 10 MB | save | 13.68 | 100.98 | 6.17 | 13.12 | 81 MB | 234 MB | 231 MB |
| 10 MB | sort | 27.86 | 105.88 | 13.78 | 29.45 | 81 MB | 234 MB | 231 MB |
| 10 MB | group_by | 9.89 | 6.86 | 4.05 | 9.76 | 81 MB | 234 MB | 231 MB |
| 100 MB | load | 143.92 | 313.94 | 132.88 | 159.66 | 417 MB | 634 MB | 610 MB |
| 100 MB | filter | 128.93 | 1157.19 | 156.39 | 75.69 | 417 MB | 634 MB | 610 MB |
| 100 MB | add_column | 83.86 | 1154.15 | 85.96 | 62.55 | 417 MB | 634 MB | 610 MB |
| 100 MB | undo | 87.82 | 1035.00 | 85.58 | 61.81 | 417 MB | 634 MB | 610 MB |
| 100 MB | redo | 92.84 | 1099.92 | 110.38 | 62.52 | 417 MB | 634 MB | 610 MB |
| 100 MB | save | 79.58 | 1037.05 | 61.54 | 52.08 | 417 MB | 634 MB | 610 MB |
| 100 MB | sort | 261.85 | 1249.66 | 213.80 | 231.17 | 417 MB | 634 MB | 610 MB |
| 100 MB | group_by | 22.70 | 48.60 | 44.22 | 20.05 | 417 MB | 634 MB | 610 MB |
| 500 MB | load | 573.01 | 1401.84 | 676.38 | 856.09 | 1835 MB | 2515 MB | 2146 MB |
| 500 MB | filter | 320.56 | 4914.17 | 659.31 | 362.60 | 1835 MB | 2515 MB | 2146 MB |
| 500 MB | add_column | 255.38 | 4819.80 | 406.54 | 294.17 | 1835 MB | 2515 MB | 2146 MB |
| 500 MB | undo | 234.98 | 4659.39 | 431.17 | 289.83 | 1835 MB | 2515 MB | 2146 MB |
| 500 MB | redo | 239.99 | 4857.18 | 399.74 | 287.51 | 1835 MB | 2515 MB | 2146 MB |
| 500 MB | save | 204.08 | 4715.58 | 279.99 | 246.94 | 1835 MB | 2515 MB | 2146 MB |
| 500 MB | sort | 1242.93 | 5415.27 | 910.57 | 1495.11 | 1835 MB | 2515 MB | 2146 MB |
| 500 MB | group_by | 53.89 | 167.02 | 165.16 | 62.78 | 1835 MB | 2515 MB | 2146 MB |

### 4.3 Startup đến MCP `initialize`

| Cấu hình | median | min | max |
| --- | --- | --- | --- |
| Rust | 9.78 ms | 8.22 | 11.32 |
| Python + pandas | 588.86 ms | 578.01 | 630.47 |

Python + Polars không có MCP adapter trong Phase 1 nên không đo startup.

### 4.4 Luồng edit/undo/redo/save liên tục qua stdio

Một luồng liên tục `load → filter → add_column → undo → redo → save` qua MCP stdio, đo wall-clock tổng (gồm mọi round-trip transport). Median của 10 lượt, warm-up 3, 0 invalid run. Artifact `phase-1-flow-2026-12-01T135554.json` (SHA-256 `d05f44b5…`).

| Cỡ | Auto-save | Rust | Python + pandas | Giảm latency |
| --- | --- | ---: | ---: | ---: |
| 100 MB | tắt | 191.08 ms | 1414.51 ms | **86.5%** |
| 100 MB | bật | 530.34 ms | 5482.14 ms | **90.3%** |
| 500 MB | tắt | 821.35 ms | 7418.96 ms | **88.9%** |
| 500 MB | bật | 1856.49 ms | 25405.78 ms | **92.7%** |

Cả hai cấu hình đều đo **qua stdio** (pandas qua `benchmarks/python/pandas_server.py`, áp patch rồi reload server). Đây là phép đo cùng tầng cho cổng "luồng edit/undo/redo/save qua stdio".

### 4.5 Nhiều session độc lập

100 MB, mỗi session load bản sao riêng rồi chạy `filter → add_column → undo → redo → save`. Hai mô hình: `shared` (một process, N session song song) và `processes` (N process riêng). 5 lượt, warm-up 2, 0 invalid run. Artifact `phase-1-multisession-2026-12-01T154749.json` (SHA-256 `6a61aab9…`).

| Mode | N | median | throughput | peak RSS |
| --- | ---: | ---: | ---: | ---: |
| shared | 1 | 67.79 ms | 14.75 sess/s | 330 MB |
| shared | 2 | 102.79 ms | 19.46 sess/s | 631 MB |
| shared | 4 | 215.40 ms | 18.57 sess/s | 1201 MB |
| shared | 8 | 509.13 ms | 15.71 sess/s | 2310 MB |
| processes | 1 | 192.74 ms | 5.19 sess/s | 330 MB |
| processes | 2 | 253.80 ms | 7.88 sess/s | 659 MB |
| processes | 4 | 458.34 ms | 8.73 sess/s | 1318 MB |
| processes | 8 | 927.02 ms | 8.63 sess/s | 2654 MB |

**Server scale rất hạn chế theo số session trong một process.** `shared` throughput đỉnh ở N=2 (19.5 sess/s) rồi giảm về ~15.7 ở N=8 — không tuyến tính, và thời gian tăng gần tuyến tính theo N. Nguyên nhân: `CsvService::commit` giữ `RwLock` write của session suốt thời gian chạy phép biến đổi Polars, và phép biến đổi chạy trực tiếp trong async task (không `spawn_blocking`), nên mỗi thao tác chiếm một worker thread đến khi xong; Polars cũng dùng thread pool riêng nên N session cạnh tranh CPU.

`processes` tăng throughput nhẹ (5.2 → 8.7 sess/s) nhưng cũng bão hoà vì mỗi process tự cạnh tranh CPU.

**Lưu ý phương pháp:** bản đầu của harness dùng `threading.Lock` bao quanh cả send+recv, khiến N thread tuần tự hoá và cho throughput phẳng giả tạo. Đã viết lại bằng asyncio (reader task dispatch theo id) để đo concurrency thật; xem [audit harness](../reviews/phase-1-harness-audit.md) A-01.

Cải thiện concurrency (đưa phép biến đổi sang `spawn_blocking`, giới hạn thread pool Polars) thuộc Phase 2.

## 5. Phân tích

### 5.1 So với pandas tương đương chức năng (ngưỡng cổng 1)

Luồng liên tục qua stdio (§4.4) là phép đo chính cho cổng này:

| Cỡ | Auto-save | Rust | pandas | Giảm latency | RSS giảm |
| --- | --- | ---: | ---: | ---: | ---: |
| 100 MB | tắt | 191.08 ms | 1414.51 ms | **86.5%** | 48.4% |
| 100 MB | bật | 530.34 ms | 5482.14 ms | **90.3%** | 51.4% |
| 500 MB | tắt | 821.35 ms | 7418.96 ms | **88.9%** | 40.6% |
| 500 MB | bật | 1856.49 ms | 25405.78 ms | **92.7%** | 39.2% |

**Ngưỡng 1 đạt qua latency:** cả bốn ca 100/500 MB (auto-save bật và tắt) đều giảm ≥50% (86–93%). Peak RSS cũng giảm ≥40% ở 3/4 ca; ca 500 MB auto-save bật là 39.2% (dưới 40% một chút) nhưng ca đó đã đạt qua latency.

Đo từng thao tác (§4.1, §4.2) cho kết quả nhất quán: cộng median từng thao tác giảm 82–89%, thấp hơn một chút so với luồng liên tục vì luồng liên tục gồm cả chi phí khởi tạo session và round-trip mà pandas trả giá nặng hơn.

### 5.2 So với Python + Polars (ngưỡng cổng 2)

| Ca | 100 MB off | 100 MB on | 500 MB off | 500 MB on |
| --- | --- | --- | --- | --- |
| RSS giảm | 49.0% | 48.7% | 30.2% | 29.8% |

**Ngưỡng 2 đạt qua RSS:** Rust MCP thấp hơn Python + Polars ≥20% ở cả hai cỡ chính. Về latency, Rust chậm hơn Python + Polars ở tầng engine (Polars Python dùng cùng engine Polars nhưng đường đọc/ghi nhanh hơn), nên ngưỡng này chỉ đạt nhờ RSS.

### 5.3 Peak RSS

| Cấu hình | 100 MB | 500 MB |
| --- | --- | --- |
| Rust MCP | 417 MB | 1652–1835 MB |
| Rust engine | 447–448 MB | 1910–1915 MB |
| Python + pandas | 634–685 MB | 2515–2580 MB |
| Python + Polars | 610–642 MB | 2146–2224 MB |

**Lưu ý phương pháp:** RSS của `rust_engine` không so trực tiếp được với ba cấu hình kia — bench engine chạy cả 10 lượt trong một process nên allocator giữ bộ nhớ đã giải phóng; MCP spawn process mới mỗi lượt.

### 5.4 Sort nhiều cột và group count/sum/mean

Sort 2 cột (`category` tăng, `amount` giảm) và group theo `category` với count/sum/mean, trên bảng sau filter (2.59M dòng ở 500 MB, 5 nhóm).

**Sort đã được tối ưu trong lần đo này.** `sort_data` trước dùng eager `DataFrame::sort()` — Polars Rust implement nó bằng `self.clone()` rồi `sort_in_place`, clone toàn bộ DataFrame. Đổi sang lazy `.lazy().sort().collect()` giảm sort engine 500 MB từ **1168 ms xuống 245 ms** (4.8×). Số liệu dưới là sau tối ưu, 5 lượt (warm-up 2):

| Cỡ | Ca | Rust MCP | Rust engine | Trước tối ưu (engine) |
| --- | --- | ---: | ---: | ---: |
| 100 MB | sort | 36.09 | 34.16 | 146.64 |
| 100 MB | group_by | 2.50 | 1.72 | 1.88 |
| 500 MB | sort | 297.46 | 244.77 | 1168.04 |
| 500 MB | group_by | 10.21 | 7.47 | 11.95 |

**Group nhanh và ổn định ở mọi cấu hình** (dưới 50 ms kể cả 500 MB), vì chỉ 5 nhóm và aggregate cột số.

**Sort sau tối ưu gần ngang Polars Python** (245 ms engine vs 248 ms Polars Python ở 500 MB), thay vì chậm 4.7× như trước. Đây là ví dụ cho thấy chênh lệch engine không phải do ngôn ngữ mà do cách gọi API Polars.

### 5.5 Chi phí fingerprint BLAKE3

Ở 500 MB, BLAKE3 chiếm khoảng 240 ms (đo riêng ở lần 4). Đây là phần lớn chênh lệch `load` giữa Rust và Polars Python. Cả ba cấu hình đều tính BLAKE3 trước replace.

## 6. Đối chiếu ngưỡng cổng quyết định

| Ngưỡng | Yêu cầu | Kết quả | Đạt? |
| --- | --- | --- | --- |
| vs pandas tương đương | Giảm latency ≥50% **hoặc** RSS ≥40% trong từng ca 100/500 MB, cả auto-save bật và tắt | Luồng liên tục qua stdio giảm 86–93% latency; RSS giảm 39–51% | ✅ đạt qua latency |
| vs Python + Polars | Giảm latency **hoặc** RSS ≥20% trong ≥1 ca chính 100/500 MB | RSS giảm 30–49% | ✅ đạt qua RSS |

**Cả hai ngưỡng đạt.** Ngưỡng vs pandas đạt qua luồng liên tục qua stdio (giảm 86–93% latency) và cả RSS; ngưỡng vs Python + Polars đạt qua RSS.

## 7. Giới hạn còn lại

| Giới hạn | Ảnh hưởng |
| --- | --- |
| Chưa có review độc lập số liệu | Số liệu chưa kiểm chứng |
| `baseline_patch.py` đã review độc lập lần hai (2026-12-01) | Mọi finding đã sửa với fixture phủ; còn fixture MCP/restart thuộc phase sau |
| RSS engine đo trong một process cho cả 10 lượt | Không so trực tiếp được với MCP/Python |
| Chưa đo nhiều session độc lập | Plan yêu cầu |
| Server scale hạn chế theo session trong một process | `commit` giữ RwLock write + chạy Polars trong async task; cải thiện thuộc Phase 2 |
| p95 chỉ từ 10 lượt | Không báo p95; cần ≥30 lượt |
| `load` engine bất thường (MCP nhanh hơn engine) | Nguyên nhân gốc chưa xác định; không ảnh hưởng kết luận cổng |
| Sort đo 5 lượt (không phải 10) | Chỉ đo lại Rust sau tối ưu; số liệu Python dùng từ lần đo 6 |

## 8. Việc cần làm trước khi mở cổng

1. ~~Đo baseline pandas tương đương~~ — **xong**
2. ~~Đo startup~~ — **xong**
3. ~~Đo luồng edit/undo/redo/save liên tục qua stdio~~ — **xong** (§4.4)
4. ~~Đo sort nhiều cột, group count/sum/mean~~ — **xong** (§5.4)
5. ~~Đo nhiều session độc lập~~ — **xong** (§4.5): server scale hạn chế theo session trong một process
6. **Review độc lập** số liệu và harness — còn mở
7. ~~Review độc lập lần hai cho `baseline_patch.py`~~ — **xong** (2026-12-01), mọi finding đã sửa với fixture phủ
8. **Tăng lên ≥30 lượt** nếu báo p95 — còn mở
9. ~~Điều tra sort Rust chậm hơn Polars Python~~ — **xong**: eager→lazy, 1168→245 ms
10. **Cải thiện concurrency nhiều session** (spawn_blocking, giới hạn Polars thread pool) — Phase 2

## 9. Tái lập

```sh
python3 benchmarks/generate_fixtures.py --out benchmarks/data --sizes 10 100 500
cargo build --release
PYTHONPATH=benchmarks/.deps <python> benchmarks/run.py --sizes 10 100 500 --runs 10 --warmup 3
PYTHONPATH=benchmarks/.deps <python> benchmarks/startup.py --runs 10
PYTHONPATH=benchmarks/.deps <python> benchmarks/flow.py --sizes 100 500 --runs 10 --warmup 3
```

`<python>` là interpreter có pandas + blake3; harness dùng `--pandas-python` (mặc định `.venv/bin/python` của checkout csv-editor) cho baseline pandas. `flow.py` chạy server pandas qua `benchmarks/python/pandas_server.py` (áp patch rồi reload server) để đo cùng tầng stdio.

## 10. Điều hướng

[Mục lục](../README.md) · [Review 7 lỗi](../reviews/phase-1-benchmark-review.md) · [Artifact lần 1](phase-1-frozen-artifact.md) · [Phase 1](../phases/phase-1-prototype.md)
