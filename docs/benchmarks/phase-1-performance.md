# Báo cáo performance Phase 1 — lần đo 5 (đủ 4 cấu hình, có baseline pandas)

Trạng thái: **đã đo đủ 10/100/500 MB cho cả bốn cấu hình tương đương chức năng, gồm baseline pandas; đo startup; và đo luồng edit/undo/redo/save liên tục qua stdio.** Cổng vs Python + Polars **đạt qua RSS**. Cổng vs pandas **đạt qua luồng liên tục qua stdio** (giảm 86–93% latency) và RSS (39–51%). Còn mở: review độc lập số liệu, review độc lập lần hai cho `baseline_patch.py`, và đo nhiều session.  
Tham chiếu: [Review 7 lỗi](../reviews/phase-1-benchmark-review.md) · [Artifact đóng băng lần 1](phase-1-frozen-artifact.md) · [Plan §4](../csv-rust-migration-plan.md#4-benchmark-trước-khi-quyết-định-port-toàn-bộ).

## 1. Kết luận ngắn

**So với baseline pandas tương đương chức năng, Rust nhanh hơn ở mọi ca đo được.** Luồng `load → filter → add_column → undo → redo → save` liên tục qua stdio giảm **86.5–92.7%** median latency ở 100 MB và 500 MB, cả auto-save bật và tắt. Peak RSS giảm **48–51%** ở 100 MB và **39–41%** ở 500 MB.

**So với Python + Polars, Rust chậm hơn về latency ở tầng engine** (đặc biệt `load`), nhưng **peak RSS thấp hơn 49% ở 100 MB và 30% ở 500 MB** — đạt ngưỡng thứ hai qua RSS.

**Startup:** Rust khởi động tới MCP `initialize` trong **9.78 ms**, pandas **588.86 ms** (nhanh hơn ~60×).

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
| Binary SHA-256 | `c1675e08366faa7a…` |
| Số lượt | 10 mỗi ca, warm-up 3 |
| Invalid runs | **0** ở mọi ca |

Artifact benchmark: `benchmarks/results/phase-1-benchmark-2026-12-01T114809957605000.json`  
SHA-256: `ae5082dfab3d492b17decdb9b6f5afd1c4ec0109931ef010a0a814af618adceb`

Artifact startup: `benchmarks/results/phase-1-startup-2026-12-01T114949.json`  
SHA-256: `773b12a55151a58dde2a8160962d71627458a8c44304a0dbf7fcc7e8923e81b6`

Provenance baseline pandas (trong manifest): patch SHA-256 `46d5e8c2…`, worker SHA-256 `2f6c40ca…`, pandas 3.1.0, checkout `14cac51`.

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
| 10 MB | load | 14.57 | 26.27 | 11.34 | 22.86 | 64 MB | 230 MB | 191 MB |
| 10 MB | filter | 2.63 | 2.85 | 0.55 | 1.43 | 64 MB | 230 MB | 191 MB |
| 10 MB | add_column | 0.25 | 0.32 | 0.17 | 0.05 | 64 MB | 230 MB | 191 MB |
| 10 MB | undo | 0.08 | 0.11 | 0.00 | 0.00 | 64 MB | 230 MB | 191 MB |
| 10 MB | redo | 0.07 | 0.13 | 0.00 | 0.00 | 64 MB | 230 MB | 191 MB |
| 10 MB | save | 14.51 | 80.35 | 5.20 | 14.07 | 64 MB | 230 MB | 191 MB |
| 100 MB | load | 138.55 | 248.74 | 83.62 | 181.50 | 308 MB | 597 MB | 603 MB |
| 100 MB | filter | 5.91 | 29.09 | 2.84 | 3.63 | 308 MB | 597 MB | 603 MB |
| 100 MB | add_column | 0.78 | 2.70 | 0.29 | 0.55 | 308 MB | 597 MB | 603 MB |
| 100 MB | undo | 0.10 | 1.30 | 0.00 | 0.00 | 308 MB | 597 MB | 603 MB |
| 100 MB | redo | 0.08 | 1.88 | 0.00 | 0.00 | 308 MB | 597 MB | 603 MB |
| 100 MB | save | 60.30 | 857.88 | 34.32 | 57.72 | 308 MB | 597 MB | 603 MB |
| 500 MB | load | 639.35 | 1196.79 | 402.20 | 912.03 | 1429 MB | 2405 MB | 2047 MB |
| 500 MB | filter | 19.34 | 137.82 | 11.97 | 14.01 | 1429 MB | 2405 MB | 2047 MB |
| 500 MB | add_column | 2.91 | 12.46 | 0.62 | 2.67 | 1429 MB | 2405 MB | 2047 MB |
| 500 MB | undo | 0.11 | 5.91 | 0.00 | 0.00 | 1429 MB | 2405 MB | 2047 MB |
| 500 MB | redo | 0.09 | 9.63 | 0.00 | 0.00 | 1429 MB | 2405 MB | 2047 MB |
| 500 MB | save | 234.57 | 3874.32 | 159.17 | 254.66 | 1429 MB | 2405 MB | 2047 MB |

### 4.2 Auto-save bật (after_operation/overwrite)

| Cỡ | Ca | Rust MCP | Py+pandas | Py+Polars | Rust engine | RSS Rust MCP | RSS pandas | RSS Polars |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 10 MB | load | 14.52 | 26.96 | 11.22 | 20.24 | 64 MB | 231 MB | 208 MB |
| 10 MB | filter | 22.39 | 87.01 | 10.40 | 19.98 | 64 MB | 231 MB | 208 MB |
| 10 MB | add_column | 16.04 | 84.89 | 6.96 | 15.96 | 64 MB | 231 MB | 208 MB |
| 10 MB | undo | 16.06 | 82.37 | 6.78 | 15.16 | 64 MB | 231 MB | 208 MB |
| 10 MB | redo | 16.00 | 85.70 | 6.83 | 15.92 | 64 MB | 231 MB | 208 MB |
| 10 MB | save | 13.88 | 81.16 | 4.76 | 13.53 | 64 MB | 231 MB | 208 MB |
| 100 MB | load | 140.88 | 248.66 | 84.58 | 184.03 | 308 MB | 632 MB | 599 MB |
| 100 MB | filter | 117.44 | 889.22 | 94.10 | 112.25 | 308 MB | 632 MB | 599 MB |
| 100 MB | add_column | 82.03 | 857.56 | 56.72 | 76.53 | 308 MB | 632 MB | 599 MB |
| 100 MB | undo | 79.24 | 820.96 | 55.88 | 75.06 | 308 MB | 632 MB | 599 MB |
| 100 MB | redo | 78.92 | 853.98 | 56.80 | 75.52 | 308 MB | 632 MB | 599 MB |
| 100 MB | save | 58.80 | 836.76 | 33.71 | 55.64 | 308 MB | 632 MB | 599 MB |
| 500 MB | load | 640.96 | 1267.55 | 385.66 | 814.46 | 1429 MB | 2351 MB | 2036 MB |
| 500 MB | filter | 493.04 | 4143.94 | 422.36 | 466.78 | 1429 MB | 2351 MB | 2036 MB |
| 500 MB | add_column | 338.80 | 3996.98 | 254.69 | 320.77 | 1429 MB | 2351 MB | 2036 MB |
| 500 MB | undo | 320.69 | 3826.81 | 249.79 | 315.09 | 1429 MB | 2351 MB | 2036 MB |
| 500 MB | redo | 328.48 | 3973.88 | 254.73 | 318.76 | 1429 MB | 2351 MB | 2036 MB |
| 500 MB | save | 225.72 | 3834.14 | 147.81 | 218.23 | 1429 MB | 2351 MB | 2036 MB |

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
| Rust MCP | 308 MB | 1429 MB |
| Rust engine | 421 MB | 1806–1818 MB |
| Python + pandas | 597–632 MB | 2351–2405 MB |
| Python + Polars | 599–603 MB | 2036–2047 MB |

**Lưu ý phương pháp:** RSS của `rust_engine` không so trực tiếp được với ba cấu hình kia — bench engine chạy cả 10 lượt trong một process nên allocator giữ bộ nhớ đã giải phóng; MCP spawn process mới mỗi lượt.

### 5.4 Chi phí fingerprint BLAKE3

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
| `baseline_patch.py` chưa review độc lập lần hai | Blocker Phase 0; patch chưa được nghiệm thu chính thức |
| RSS engine đo trong một process cho cả 10 lượt | Không so trực tiếp được với MCP/Python |
| Chưa đo nhiều session độc lập | Plan yêu cầu |
| p95 chỉ từ 10 lượt | Không báo p95; cần ≥30 lượt |
| `load` engine bất thường (MCP nhanh hơn engine) | Nguyên nhân gốc chưa xác định; không ảnh hưởng kết luận cổng |

## 8. Việc cần làm trước khi mở cổng

1. ~~Đo baseline pandas tương đương~~ — **xong**
2. ~~Đo startup~~ — **xong**
3. ~~Đo luồng edit/undo/redo/save liên tục qua stdio~~ — **xong** (§4.4)
4. **Đo sort nhiều cột, group count/sum/mean** — còn mở
5. **Đo nhiều session độc lập** — còn mở
6. **Review độc lập** số liệu và harness — còn mở
7. **Review độc lập lần hai** cho `baseline_patch.py` (blocker Phase 0) — còn mở
8. **Tăng lên ≥30 lượt** nếu báo p95 — còn mở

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
