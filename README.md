# File Tools

CSV tools viết bằng Rust + Polars, cung cấp qua MCP (stdio/HTTP). Port từ `csv-editor` Python sang Rust. Tài liệu chi tiết nằm trong [`docs/README.md`](docs/README.md).

- 20 tool CSV: `health_check`, `get_server_info`, `load_csv`, `load_csv_from_content`, `get_session_info`, `list_sessions`, `close_session`, `filter_rows`, `sort_data`, `select_columns`, `rename_columns`, `remove_columns`, `add_column`, `group_by_aggregate`, `undo`, `redo`, `get_history`, `save_csv`, `configure_auto_save`, `get_auto_save_status`.
- History snapshot sau mỗi thao tác, undo/redo đúng một bước; auto-save mặc định tắt (after-operation/periodic/hybrid × overwrite/backup/versioned/custom).
- Ghi file atomic qua write coordinator dùng chung: owner theo đích, fingerprint BLAKE3, temp + fsync + replace, phát hiện file bị sửa ngoài.

## Build và chạy

```sh
cargo build --release
./target/release/file-tools --transport stdio --log-level info
```

Cấu hình runtime đọc một lần khi khởi động; biến sai làm process thoát khác 0 và báo tên biến trên stderr trước khi nhận MCP:

| Biến | Mặc định | Ý nghĩa |
| --- | --- | --- |
| `CSV_MAX_FILE_SIZE` | 1024 (MiB) | Trần byte dữ liệu CSV đi vào parser |
| `CSV_SESSION_TIMEOUT` | 60 (phút) | TTL không hoạt động của session |
| `CSV_MAX_SESSIONS` | 100 | Số session đồng thời |

CLI: `--command serve|bench`, `--transport stdio|http`, `--host` (chỉ loopback), `--port`, `--log-level`.

## Benchmark CSV

Đo trên macOS arm64 (Apple M5, 24 GB), Python 3.11.18 / Polars 2.2.0 / pandas 3.1.0. Mỗi cấu hình 3 lượt warm-up + 10 lượt đo, bảng ghi median (ms). Mọi lượt hợp lệ (0 invalid run). Fixture sinh bằng seed cố định: 10 MB (126.330 dòng), 100 MB (1.249.240 dòng), 500 MB (6.193.486 dòng), 9 cột.

### Đọc kết quả cho đúng

Có **bốn** cấu hình, không phải hai:

| Cấu hình | Là gì | Đo qua |
| --- | --- | --- |
| `rust_engine` | Engine Rust gọi trực tiếp, không qua MCP | in-process |
| `rust` | Binary Rust đầy đủ qua MCP stdio | stdio |
| `python_polars` | Prototype Python + Polars | in-process |
| `python_pandas` | Baseline pandas tương đương chức năng (đã vá correctness) | in-process hoặc stdio |

**Ở tầng engine thuần, Rust chậm hơn Python + Polars ở `load` và `save`** — cả hai đều dùng Polars, nhưng đường đọc/ghi của bản Python nhanh hơn, và Rust trả thêm chi phí fingerprint BLAKE3 (~240 ms ở 500 MB). Đây là lý do bảng engine bên dưới trông như Rust chậm hơn.

**Nhưng bức tranh tổng thể khác:** so với baseline pandas (đối chứng hợp lệ cho quyết định port), Rust nhanh hơn nhiều; và peak RSS của Rust thấp hơn cả pandas lẫn Polars. Xem các bảng dưới.

### Engine trực tiếp, 500 MB (Rust engine vs Python + Polars)

| Thao tác | Autosave | Rust engine | Python + Polars |
| --- | --- | ---: | ---: |
| Load | Tắt | 772 | 484 |
| Filter | Tắt | 12 | 14 |
| Save | Tắt | 217 | 186 |
| Filter | Bật | 318 | 483 |
| Save | Bật | 210 | 179 |

Đây là benchmark engine trực tiếp, không tính overhead MCP. `save` đo toàn bộ đường ghi, gồm fingerprint và đồng bộ file. Artifact: [`phase-1-benchmark-2026-12-01T135150462512000.json`](benchmarks/results/phase-1-benchmark-2026-12-01T135150462512000.json).

### Bốn cấu hình, 100/500 MB (tổng luồng load→filter→add→undo→redo→save)

Cộng median từng thao tác, auto-save tắt/bật:

| Cỡ | Autosave | Rust MCP | Python + pandas | Python + Polars | Rust engine |
| --- | --- | ---: | ---: | ---: | ---: |
| 100 MB | Tắt | 206 | 1142 | 121 | 243 |
| 100 MB | Bật | 557 | 4507 | 382 | 579 |
| 500 MB | Tắt | 896 | 5237 | 574 | 1183 |
| 500 MB | Bật | 2348 | 21043 | 1715 | 2454 |

Peak RSS (MB):

| Cỡ | Autosave | Rust MCP | Python + pandas | Python + Polars | Rust engine |
| --- | --- | ---: | ---: | ---: | ---: |
| 100 MB | Tắt | 308 | 597 | 603 | 421 |
| 100 MB | Bật | 308 | 632 | 599 | 422 |
| 500 MB | Tắt | 1429 | 2405 | 2047 | 1805 |
| 500 MB | Bật | 1429 | 2351 | 2036 | 1818 |

RSS của `rust_engine` không so trực tiếp được với ba cấu hình kia: bench engine chạy cả 10 lượt trong một process nên allocator giữ bộ nhớ đã giải phóng; MCP spawn process mới mỗi lượt.

### Luồng edit/undo/redo/save liên tục qua stdio

Một luồng `load → filter → add_column → undo → redo → save` qua MCP stdio, đo wall-clock tổng (gồm mọi round-trip). Rust và pandas đều đo qua stdio:

| Cỡ | Autosave | Rust | Python + pandas | Giảm latency |
| --- | --- | ---: | ---: | ---: |
| 100 MB | Tắt | 191 | 1415 | **86.5%** |
| 100 MB | Bật | 530 | 5482 | **90.3%** |
| 500 MB | Tắt | 821 | 7419 | **88.9%** |
| 500 MB | Bật | 1856 | 25406 | **92.7%** |

### Startup đến MCP `initialize`

| Cấu hình | median | min | max |
| --- | --- | ---: | ---: |
| Rust | 9.78 ms | 8.22 | 11.32 |
| Python + pandas | 588.86 ms | 578.01 | 630.47 |

### Cổng quyết định Phase 1

| Ngưỡng | Yêu cầu | Kết quả |
| --- | --- | --- |
| vs pandas tương đương | Giảm latency ≥50% **hoặc** RSS ≥40% trong từng ca 100/500 MB, auto-save bật/tắt | ✅ luồng liên tục giảm 86–93% latency; RSS giảm 39–51% |
| vs Python + Polars | Giảm latency **hoặc** RSS ≥20% trong ≥1 ca chính 100/500 MB | ✅ RSS giảm 30–49% |

Tóm lại: **Rust thắng baseline pandas rõ rệt về latency và RSS, và thắng Python + Polars về RSS**; chỉ thua Polars về latency ở tầng engine thuần. Còn mở: sort/group, nhiều session, review độc lập. Chi tiết và giới hạn ở [báo cáo performance](docs/benchmarks/phase-1-performance.md).

## Chạy lại benchmark

```sh
cargo build --release

# Bốn cấu hình, 10/100/500 MB (cần checkout csv-editor cho baseline pandas)
PYTHONPATH=benchmarks/.deps python3.11 benchmarks/run.py \
  --sizes 10 100 500 --runs 10 --warmup 3

# Chỉ engine Rust vs Polars
PYTHONPATH=benchmarks/.deps python3.11 benchmarks/run.py \
  --sizes 500 --runs 10 --warmup 3 --configs rust_engine python_polars

# Startup và luồng liên tục qua stdio
PYTHONPATH=benchmarks/.deps python3.11 benchmarks/startup.py --runs 10
PYTHONPATH=benchmarks/.deps python3.11 benchmarks/flow.py --sizes 100 500 --runs 10 --warmup 3
```

Kết quả phụ thuộc máy và cache. Artifact đầy đủ (RSS, min/max, provenance) nằm trong [`benchmarks/results/`](benchmarks/results/); bảng lưu vết checksum ở [artifact archive](docs/benchmarks/phase-1-artifact-archive.md).

## Test

```sh
cargo test --release
```

54 unit test + 7 integration auto-save + 8 integration CSV flow + 5 integration MCP transport.
