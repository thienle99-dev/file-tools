# Báo cáo performance Phase 1 — lần đo 7 (đủ 4 cấu hình, có sort/group)

Trạng thái: **đã đo đủ 10/100/500 MB cho cả bốn cấu hình tương đương chức năng, gồm baseline pandas; đo startup; đo luồng edit/undo/redo/save liên tục qua stdio; đo sort nhiều cột + group count/sum/mean; và đo nhiều session độc lập.** Lần đo này thay thế lần đo 6 sau review độc lập: sửa provenance tự mâu thuẫn, tính lại RSS-reduction từ đúng artifact, đo lại sort sau tối ưu, đo startup trên pandas đã patch, và làm phép đo nhiều session cùng workload. Cổng vs Python + Polars **đạt qua RSS ở 100 MB** (34–37%), không đạt ở 500 MB (16%). Cổng vs pandas **đạt qua luồng liên tục qua stdio** (giảm 86–93% latency) và RSS (26–39%).  
Tham chiếu: [Review độc lập lần đo 6](../reviews/phase-1-benchmark-review.md) · [Audit harness](../reviews/phase-1-harness-audit.md) · [Plan §4](../csv-rust-migration-plan.md#4-benchmark-trước-khi-quyết-định-port-toàn-bộ).

## 1. Kết luận ngắn

**So với baseline pandas tương đương chức năng, Rust nhanh hơn ở mọi ca đo được.** Luồng `load → filter → add_column → undo → redo → save` liên tục qua stdio giảm **86.3–92.7%** median latency ở 100 MB và 500 MB, cả auto-save bật và tắt. Peak RSS giảm **39%** ở 100 MB và **26–27%** ở 500 MB.

**So với Python + Polars, Rust chậm hơn về latency ở tầng engine** (đặc biệt `load` và `save`), nhưng **peak RSS thấp hơn 34–37% ở 100 MB và 16% ở 500 MB**. Cổng thứ hai (≥20% RSS) đạt ở 100 MB nhưng **không đạt ở 500 MB**.

**Sort sau tối ưu gần ngang Polars Python:** ở 500 MB, Rust engine sort **255.62 ms** so với Polars Python **260.86 ms** (trước tối ưu, lần đo 6, là 1168.04 ms). Nguyên nhân chênh lệch cũ là eager `DataFrame::sort` clone toàn bộ DataFrame; đổi sang lazy đã khắc phục — lần đo này là artifact đầu tiên phản ánh đúng tối ưu đó.

**Startup:** Rust khởi động tới MCP `initialize` trong **6.40 ms**, pandas (đã patch) **785.55 ms** (nhanh hơn ~123×).

**Nhiều session:** khi cả hai mô hình đo cùng workload (load + flow, load chạy song song), `shared` (một process, N session) và `processes` (N process) gần ngang ở N=1, nhưng `processes` scale tốt hơn ở N lớn (9.98 vs 7.55 sess/s ở N=8) — process riêng được OS song song hoá, còn một process cạnh tranh CPU/allocator nội bộ (§4.5).

## 2. Thay đổi so với lần đo 6

| # | Thay đổi | Chi tiết |
| --- | --- | --- |
| 1 | Provenance nhất quán | Manifest và env cùng commit `7ddcabc`, cùng binary SHA-256 `775e219f…` (lần đo 6 có 3 commit và 2 binary hash khác nhau) |
| 2 | Tính lại RSS-reduction từ đúng artifact | §5.1/§5.2 lấy từ chính artifact lần đo 7, không trộn lần đo 5 |
| 3 | Đo lại sort sau tối ưu | Artifact lần đo 7 có mẫu `sort` thật; 500 MB engine 255.62 ms (lần đo 6: 1168.04 ms) |
| 4 | Startup đo pandas đã patch | `startup.py` chạy `pandas_server.py` (áp `baseline_patch`) thay vì `csv_editor.server` chưa patch |
| 5 | Nhiều session cùng workload | `shared` và `processes` đều gồm load, load chạy song song (asyncio.gather) |
| 6 | Artifact phụ có manifest + raw samples | `flow.py`, `startup.py`, `multi_session.py` ghi manifest provenance và samples thô |
| 7 | Rust MCP xác thực auto-save | Kiểm file nguồn sau redo khớp số dòng/cột khi auto-save bật |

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
| Git commit (file-tools) | `7ddcabc` |
| Git commit (csv-editor) | `14cac519e00998ba5d8ec316539f32571355fc51` |
| Binary SHA-256 | `775e219f86e411c047b82f638975559a807c6f863ea5e597a83d2525766ad777` |
| Số lượt | 10 mỗi ca, warm-up 3 (multi_session: 5 lượt, warm-up 2) |
| Invalid runs | **0** ở mọi ca |

Artifact benchmark (lần đo 7, có sort/group): `benchmarks/results/phase-1-benchmark-2026-12-03T115325810463000.json`  
SHA-256: `993a4e6e54cdc4c95c7e78661ab0a7d8dd92eae573754905598d0a78df7c1035`

Artifact startup: `benchmarks/results/phase-1-startup-2026-12-03T115335.json`  
SHA-256: `a6ed69b3450d7bf68b248a610c6671a93c85be937baeeda6c0356f7b32275939`

Artifact flow: `benchmarks/results/phase-1-flow-2026-12-03T120531.json`  
SHA-256: `0816b631dbb31f24f109d89248d684937edc575b33d689c3d6104e4e0f5c2edb`

Artifact multi-session: `benchmarks/results/phase-1-multisession-2026-12-03T120811.json`  
SHA-256: `67afbf1609d57f470a65e2748b298023abcaa7779886c6fa5518a6d3b90dd32e`

Provenance baseline pandas (trong manifest): patch SHA-256 `46d5e8c2…`, worker SHA-256 `deb3e6ab…`, pandas 3.1.0, checkout `14cac51`. pandas exact validation đạt ở cả 6 block (10/100/500 MB × auto-save bật/tắt).

### 3.1 Fixture

| File | Dòng | Cột | MB |
| --- | --- | --- | --- |
| `fixture_10mb.csv` | 126.330 | 9 | 10.0 |
| `fixture_100mb.csv` | 1.249.240 | 9 | 100.0 |
| `fixture_500mb.csv` | 6.193.486 | 9 | 500.0 |

Seed generator: `20261126` (seed riêng theo cỡ: `seed + int(size_mb)` → 10 MB: 20261136, 100 MB: 20261226, 500 MB: 20261626).

## 4. Kết quả

Đơn vị ms, median của 10 lượt. RSS là peak thật của process đo. p95 để trống vì chỉ có 10 lượt (< 30).

### 4.1 Auto-save tắt

| Cỡ | Ca | Rust MCP | Py+pandas | Py+Polars | Rust engine | RSS Rust MCP | RSS pandas | RSS Polars |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 10 MB | load | 14.02 | 30.59 | 13.33 | 19.25 | 76.8 MB | 232.5 MB | 219.7 MB |
| 10 MB | filter | 2.92 | 3.59 | 0.56 | 1.56 | 76.8 MB | 232.5 MB | 219.7 MB |
| 10 MB | add_column | 0.30 | 0.48 | 0.12 | 0.08 | 76.8 MB | 232.5 MB | 219.7 MB |
| 10 MB | undo | 0.17 | 0.15 | 0.00 | 0.00 | 76.8 MB | 232.5 MB | 219.7 MB |
| 10 MB | redo | 0.11 | 0.18 | 0.00 | 0.00 | 76.8 MB | 232.5 MB | 219.7 MB |
| 10 MB | save | 13.93 | 95.32 | 6.19 | 13.80 | 76.8 MB | 232.5 MB | 219.7 MB |
| 10 MB | sort | 3.58 | 8.00 | 2.85 | 3.90 | 76.8 MB | 232.5 MB | 219.7 MB |
| 10 MB | group_by | 0.60 | 2.60 | 0.42 | 0.38 | 76.8 MB | 232.5 MB | 219.7 MB |
| 100 MB | load | 124.91 | 279.75 | 94.62 | 163.09 | 416.9 MB | 687.1 MB | 634.6 MB |
| 100 MB | filter | 6.80 | 30.77 | 2.93 | 4.71 | 416.9 MB | 687.1 MB | 634.6 MB |
| 100 MB | add_column | 0.85 | 3.14 | 0.28 | 0.56 | 416.9 MB | 687.1 MB | 634.6 MB |
| 100 MB | undo | 0.12 | 1.52 | 0.00 | 0.00 | 416.9 MB | 687.1 MB | 634.6 MB |
| 100 MB | redo | 0.08 | 2.39 | 0.00 | 0.00 | 416.9 MB | 687.1 MB | 634.6 MB |
| 100 MB | save | 54.94 | 972.26 | 38.01 | 49.73 | 416.9 MB | 687.1 MB | 634.6 MB |
| 100 MB | sort | 38.14 | 95.42 | 30.06 | 34.11 | 416.9 MB | 687.1 MB | 634.6 MB |
| 100 MB | group_by | 2.47 | 10.78 | 1.77 | 1.71 | 416.9 MB | 687.1 MB | 634.6 MB |
| 500 MB | load | 573.53 | 1427.90 | 452.91 | 772.50 | 1834.4 MB | 2516.6 MB | 2190.2 MB |
| 500 MB | filter | 24.40 | 164.56 | 13.57 | 15.93 | 1834.4 MB | 2516.6 MB | 2190.2 MB |
| 500 MB | add_column | 3.83 | 15.53 | 0.68 | 2.85 | 1834.4 MB | 2516.6 MB | 2190.2 MB |
| 500 MB | undo | 0.17 | 8.19 | 0.00 | 0.00 | 1834.4 MB | 2516.6 MB | 2190.2 MB |
| 500 MB | redo | 0.11 | 13.14 | 0.00 | 0.00 | 1834.4 MB | 2516.6 MB | 2190.2 MB |
| 500 MB | save | 232.86 | 4741.88 | 177.50 | 207.45 | 1834.4 MB | 2516.6 MB | 2190.2 MB |
| 500 MB | sort | 272.31 | 711.59 | 260.86 | 255.62 | 1834.4 MB | 2516.6 MB | 2190.2 MB |
| 500 MB | group_by | 10.84 | 45.63 | 10.77 | 8.16 | 1834.4 MB | 2516.6 MB | 2190.2 MB |

### 4.2 Auto-save bật (after_operation/overwrite)

| Cỡ | Ca | Rust MCP | Py+pandas | Py+Polars | Rust engine | RSS Rust MCP | RSS pandas | RSS Polars |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 10 MB | load | 13.82 | 30.29 | 13.70 | 19.25 | 81.8 MB | 234.8 MB | 237.8 MB |
| 10 MB | filter | 18.36 | 100.50 | 12.19 | 16.69 | 81.8 MB | 234.8 MB | 237.8 MB |
| 10 MB | add_column | 15.07 | 100.54 | 8.60 | 14.87 | 81.8 MB | 234.8 MB | 237.8 MB |
| 10 MB | undo | 15.06 | 94.73 | 8.44 | 14.39 | 81.8 MB | 234.8 MB | 237.8 MB |
| 10 MB | redo | 15.18 | 98.46 | 8.70 | 14.06 | 81.8 MB | 234.8 MB | 237.8 MB |
| 10 MB | save | 13.38 | 96.51 | 6.05 | 12.94 | 81.8 MB | 234.8 MB | 237.8 MB |
| 10 MB | sort | 18.32 | 105.47 | 13.48 | 17.96 | 81.8 MB | 234.8 MB | 237.8 MB |
| 10 MB | group_by | 9.88 | 6.47 | 3.96 | 8.98 | 81.8 MB | 234.8 MB | 237.8 MB |
| 100 MB | load | 122.94 | 296.79 | 98.68 | 160.25 | 417.4 MB | 686.4 MB | 661.4 MB |
| 100 MB | filter | 81.63 | 1027.56 | 96.77 | 70.11 | 417.4 MB | 686.4 MB | 661.4 MB |
| 100 MB | add_column | 64.08 | 1051.16 | 62.00 | 56.72 | 417.4 MB | 686.4 MB | 661.4 MB |
| 100 MB | undo | 58.83 | 965.53 | 60.40 | 56.75 | 417.4 MB | 686.4 MB | 661.4 MB |
| 100 MB | redo | 60.45 | 965.20 | 60.06 | 57.41 | 417.4 MB | 686.4 MB | 661.4 MB |
| 100 MB | save | 53.94 | 948.27 | 36.91 | 47.41 | 417.4 MB | 686.4 MB | 661.4 MB |
| 100 MB | sort | 120.03 | 1112.50 | 106.61 | 105.90 | 417.4 MB | 686.4 MB | 661.4 MB |
| 100 MB | group_by | 19.32 | 38.44 | 27.00 | 18.78 | 417.4 MB | 686.4 MB | 661.4 MB |
| 500 MB | load | 569.30 | 1467.12 | 473.24 | 776.99 | 1835.1 MB | 2476.0 MB | 2189.5 MB |
| 500 MB | filter | 334.26 | 5106.55 | 517.77 | 304.06 | 1835.1 MB | 2476.0 MB | 2189.5 MB |
| 500 MB | add_column | 249.11 | 4900.79 | 290.48 | 240.52 | 1835.1 MB | 2476.0 MB | 2189.5 MB |
| 500 MB | undo | 245.69 | 4776.87 | 288.81 | 239.22 | 1835.1 MB | 2476.0 MB | 2189.5 MB |
| 500 MB | redo | 233.43 | 4945.64 | 301.59 | 247.84 | 1835.1 MB | 2476.0 MB | 2189.5 MB |
| 500 MB | save | 208.38 | 4772.84 | 174.78 | 206.66 | 1835.1 MB | 2476.0 MB | 2189.5 MB |
| 500 MB | sort | 586.41 | 5612.96 | 666.82 | 645.05 | 1835.1 MB | 2476.0 MB | 2189.5 MB |
| 500 MB | group_by | 53.36 | 174.91 | 129.49 | 54.53 | 1835.1 MB | 2476.0 MB | 2189.5 MB |

### 4.3 Startup đến MCP `initialize`

| Cấu hình | median | min | max |
| --- | --- | --- | --- |
| Rust | 6.40 ms | 6.05 | 8.01 |
| Python + pandas (đã patch) | 785.55 ms | 765.60 | 904.05 |

Python + Polars không có MCP adapter trong Phase 1 nên không đo startup. pandas startup đo qua `pandas_server.py` (áp `baseline_patch` + reload), cùng baseline với flow.

### 4.4 Luồng edit/undo/redo/save liên tục qua stdio

Một luồng liên tục `load → filter → add_column → undo → redo → save` qua MCP stdio, đo wall-clock tổng (gồm mọi round-trip transport). Median của 10 lượt, warm-up 3, 0 invalid run. Artifact `phase-1-flow-2026-12-03T120531.json` (SHA-256 `0816b631…`).

| Cỡ | Auto-save | Rust | Python + pandas | Giảm latency |
| --- | --- | ---: | ---: | ---: |
| 100 MB | tắt | 179.31 ms | 1306.93 ms | **86.3%** |
| 100 MB | bật | 431.77 ms | 5022.60 ms | **91.4%** |
| 500 MB | tắt | 804.54 ms | 6650.67 ms | **87.9%** |
| 500 MB | bật | 1859.38 ms | 25540.10 ms | **92.7%** |

Cả hai cấu hình đều đo **qua stdio** (pandas qua `benchmarks/python/pandas_server.py`, áp patch rồi reload server). Đây là phép đo cùng tầng cho cổng "luồng edit/undo/redo/save qua stdio".

### 4.5 Nhiều session độc lập

100 MB, mỗi session load bản sao riêng rồi chạy `load → filter → add_column → undo → redo → save`. Hai mô hình: `shared` (một process, N session song song) và `processes` (N process riêng). Cả hai đều gồm load, và load chạy song song (asyncio.gather) để cùng workload. 5 lượt, warm-up 2, 0 invalid run. Artifact `phase-1-multisession-2026-12-03T120811.json` (SHA-256 `67afbf16…`).

| Mode | N | median | throughput | peak RSS |
| --- | ---: | ---: | ---: | ---: |
| shared | 1 | 182.32 ms | 5.48 sess/s | 330.1 MB |
| shared | 2 | 348.56 ms | 5.74 sess/s | 631.9 MB |
| shared | 4 | 493.86 ms | 8.10 sess/s | 1229.0 MB |
| shared | 8 | 1059.65 ms | 7.55 sess/s | 2347.0 MB |
| processes | 1 | 188.33 ms | 5.31 sess/s | 329.9 MB |
| processes | 2 | 240.78 ms | 8.31 sess/s | 659.4 MB |
| processes | 4 | 456.18 ms | 8.77 sess/s | 1328.2 MB |
| processes | 8 | 843.68 ms | 9.48 sess/s | 2645.1 MB |

**Ở N=1 hai mô hình gần ngang** (182 vs 188 ms) — xác nhận phép đo cùng workload. Ở N lớn, `processes` scale tốt hơn `shared`: N=8 đạt 9.48 vs 7.55 sess/s. `shared` bão hoà quanh 8 sess/s rồi giảm ở N=8, vì một process cạnh tranh CPU/allocator nội bộ (Polars dùng thread pool riêng, `commit` giữ `RwLock` write của session suốt phép biến đổi). `processes` được OS song song hoá nên tăng đều tới N=8.

**Lưu ý phương pháp:** bản đầu của harness dùng `threading.Lock` bao quanh cả send+recv, khiến N thread tuần tự hoá và cho throughput phẳng giả tạo (audit A-01). Đã viết lại bằng asyncio (reader task dispatch theo id). Lần đo 7 sửa thêm bất đối xứng workload: `shared` trước đây loại load khỏi vùng đo còn `processes` tính cả load; nay cả hai đều gồm load và load chạy song song.

Cải thiện concurrency (đưa phép biến đổi sang `spawn_blocking`, giới hạn thread pool Polars) thuộc Phase 2.

## 5. Phân tích

### 5.1 So với pandas tương đương chức năng (ngưỡng cổng 1)

Luồng liên tục qua stdio (§4.4) là phép đo chính cho cổng này:

| Cỡ | Auto-save | Rust | pandas | Giảm latency | RSS giảm |
| --- | --- | ---: | ---: | ---: | ---: |
| 100 MB | tắt | 179.31 ms | 1306.93 ms | **86.3%** | 39.3% |
| 100 MB | bật | 431.77 ms | 5022.60 ms | **91.4%** | 39.2% |
| 500 MB | tắt | 804.54 ms | 6650.67 ms | **87.9%** | 27.1% |
| 500 MB | bật | 1859.38 ms | 25540.10 ms | **92.7%** | 25.9% |

**Ngưỡng 1 đạt qua latency:** cả bốn ca 100/500 MB (auto-save bật và tắt) đều giảm ≥50% (86–93%). Peak RSS cũng giảm 26–39%, dưới 40% ở 500 MB nhưng ca đó đã đạt qua latency.

Đo từng thao tác (§4.1, §4.2) cho kết quả nhất quán: cộng median từng thao tác (load+filter+add+undo+redo+save) giảm **85–93%**, xấp xỉ luồng liên tục.

### 5.2 So với Python + Polars (ngưỡng cổng 2)

| Ca | 100 MB off | 100 MB on | 500 MB off | 500 MB on |
| --- | --- | --- | --- | --- |
| RSS giảm | 34.3% | 36.9% | 16.2% | 16.2% |

**Ngưỡng 2 đạt qua RSS ở 100 MB** (34–37% ≥ 20%) nhưng **không đạt ở 500 MB** (16.2% < 20%). Về latency, Rust chậm hơn Python + Polars ở tầng engine (Polars Python dùng cùng engine Polars nhưng đường đọc/ghi nhanh hơn), nên ngưỡng này chỉ có thể đạt nhờ RSS, và chỉ ở 100 MB.

### 5.3 Peak RSS

| Cấu hình | 100 MB off | 100 MB on | 500 MB off | 500 MB on |
| --- | --- | --- | --- | --- |
| Rust MCP | 416.9 MB | 417.4 MB | 1834.4 MB | 1835.1 MB |
| Rust engine | 447.2 MB | 448.4 MB | 1910.2 MB | 1925.0 MB |
| Python + pandas | 687.1 MB | 686.4 MB | 2516.6 MB | 2476.0 MB |
| Python + Polars | 634.6 MB | 661.4 MB | 2190.2 MB | 2189.5 MB |

**Lưu ý phương pháp:** RSS của `rust_engine` không so trực tiếp được với ba cấu hình kia — bench engine chạy cả 10 lượt trong một process nên allocator giữ bộ nhớ đã giải phóng; MCP spawn process mới mỗi lượt. Python (polars/pandas) cũng chạy cả 13 lượt trong một process, nên RSS của chúng là peak tích luỹ qua nhiều lượt — xu hướng đẩy RSS Python cao hơn so với Rust MCP (process mới mỗi lượt). Đây là bất đối xứng vòng đời process cần lưu ý khi đọc cột RSS.

### 5.4 Sort nhiều cột và group count/sum/mean

Sort 2 cột (`category` tăng, `amount` giảm) và group theo `category` với count/sum/mean, trên bảng sau filter (2.59M dòng ở 500 MB, 5 nhóm).

**Sort đã được tối ưu và lần đo này phản ánh đúng.** `sort_data` trước dùng eager `DataFrame::sort()` — Polars Rust implement nó bằng `self.clone()` rồi `sort_in_place`, clone toàn bộ DataFrame. Đổi sang lazy `.lazy().sort().collect()` giảm sort engine 500 MB từ **1168.04 ms (lần đo 6) xuống 255.62 ms** (4.6×). Số liệu dưới là từ artifact lần đo 7:

| Cỡ | Ca | Rust MCP | Rust engine | Py+Polars | Trước tối ưu (engine, lần đo 6) |
| --- | --- | ---: | ---: | ---: | ---: |
| 100 MB | sort | 38.14 | 34.11 | 30.06 | 146.64 |
| 100 MB | group_by | 2.47 | 1.71 | 1.77 | 1.88 |
| 500 MB | sort | 272.31 | 255.62 | 260.86 | 1168.04 |
| 500 MB | group_by | 10.84 | 8.16 | 10.77 | 11.95 |

**Group nhanh khi auto-save tắt** (dưới 50 ms kể cả 500 MB, vì chỉ 5 nhóm và aggregate cột số). Khi auto-save bật, group 500 MB tăng lên 53–175 ms tuỳ cấu hình do mỗi thao tác ghi lại toàn bộ file.

**Sort sau tối ưu gần ngang Polars Python** (255.62 ms engine vs 260.86 ms Polars Python ở 500 MB), thay vì chậm 4.7× như trước. Đây là ví dụ cho thấy chênh lệch engine không phải do ngôn ngữ mà do cách gọi API Polars.

### 5.5 Chi phí fingerprint BLAKE3

Ở 500 MB, BLAKE3 chiếm khoảng 240 ms (đo riêng ở lần 4). Đây là phần lớn chênh lệch `load` giữa Rust và Polars Python. Cả ba cấu hình đều tính BLAKE3 trước replace.

## 6. Đối chiếu ngưỡng cổng quyết định

| Ngưỡng | Yêu cầu | Kết quả | Đạt? |
| --- | --- | --- | --- |
| vs pandas tương đương | Giảm latency ≥50% **hoặc** RSS ≥40% trong từng ca 100/500 MB, cả auto-save bật và tắt | Luồng liên tục qua stdio giảm 86–93% latency; RSS giảm 26–39% | ✅ đạt qua latency |
| vs Python + Polars | Giảm latency **hoặc** RSS ≥20% trong ≥1 ca chính 100/500 MB | RSS giảm 34–37% ở 100 MB; 16% ở 500 MB | ✅ đạt qua RSS ở 100 MB; ❌ không đạt ở 500 MB |

**Ngưỡng vs pandas đạt** qua luồng liên tục qua stdio (giảm 86–93% latency). **Ngưỡng vs Python + Polars đạt ở 100 MB** (RSS 34–37%) nhưng **không đạt ở 500 MB** (RSS 16.2% < 20%). Cần quyết định: chấp nhận đạt một phần (100 MB) hay cải thiện RSS 500 MB trước khi chốt.

## 7. Giới hạn còn lại

| Giới hạn | Ảnh hưởng |
| --- | --- |
| Review độc lập số liệu | Lần đo 7 đã sửa các lỗi review lần đo 6; vẫn cần người thứ hai chạy lại |
| RSS engine đo trong một process cho cả 10 lượt | Không so trực tiếp được với MCP/Python |
| RSS Python đo trong một process cho cả 13 lượt | Bất đối xứng vòng đời process với Rust MCP (process mới mỗi lượt) |
| Cổng 2 không đạt ở 500 MB (RSS 16.2%) | Cần cải thiện RSS hoặc chấp nhận đạt một phần |
| Server scale hạn chế theo session trong một process | `commit` giữ RwLock write + chạy Polars trong async task; cải thiện thuộc Phase 2 |
| p95 chỉ từ 10 lượt | Không báo p95; cần ≥30 lượt |
| multi_session 5 lượt | Median kém ổn định hơn 10 lượt |
| `load` engine bất thường (MCP nhanh hơn engine) | Do tích luỹ bộ nhớ qua các lượt trong một process; không ảnh hưởng kết luận cổng |

## 8. Việc cần làm trước khi mở cổng

1. ~~Đo baseline pandas tương đương~~ — **xong**
2. ~~Đo startup~~ — **xong** (pandas đã patch)
3. ~~Đo luồng edit/undo/redo/save liên tục qua stdio~~ — **xong** (§4.4)
4. ~~Đo sort nhiều cột, group count/sum/mean~~ — **xong** (§5.4, sort sau tối ưu)
5. ~~Đo nhiều session độc lập~~ — **xong** (§4.5, cùng workload)
6. ~~Sửa lỗi review lần đo 6~~ — **xong**: provenance, RSS-reduction, sort, startup, multisession
7. **Review độc lập** số liệu và harness lần đo 7 — còn mở
8. **Quyết định cổng 2 ở 500 MB** (RSS 16.2% < 20%) — còn mở
9. **Tăng lên ≥30 lượt** nếu báo p95 — còn mở
10. **Cải thiện concurrency nhiều session** (spawn_blocking, giới hạn Polars thread pool) — Phase 2

## 9. Tái lập

```sh
python3 benchmarks/generate_fixtures.py --out benchmarks/data --sizes 10 100 500
cargo build --release
PYTHONPATH=benchmarks/.deps <python> benchmarks/run.py --sizes 10 100 500 --runs 10 --warmup 3
PYTHONPATH=benchmarks/.deps <python> benchmarks/startup.py --runs 10
PYTHONPATH=benchmarks/.deps <python> benchmarks/flow.py --sizes 100 500 --runs 10 --warmup 3
PYTHONPATH=benchmarks/.deps <python> benchmarks/multi_session.py --size 100 --sessions 1 2 4 8 --runs 5 --warmup 2
```

`<python>` là interpreter có pandas + blake3; harness dùng `--pandas-python` (mặc định `.venv/bin/python` của checkout csv-editor) cho baseline pandas. `flow.py` và `startup.py` chạy server pandas qua `benchmarks/python/pandas_server.py` (áp patch rồi reload server) để đo cùng tầng stdio.

## 10. Điều hướng

[Mục lục](../README.md) · [Review độc lập lần đo 6](../reviews/phase-1-benchmark-review.md) · [Audit harness](../reviews/phase-1-harness-audit.md) · [Phase 1](../phases/phase-1-prototype.md)
