# File Tools

CSV tools viết bằng Rust + Polars, cung cấp qua MCP. Tài liệu chi tiết nằm trong [`docs/README.md`](docs/README.md).

## Benchmark CSV

Đo trực tiếp Rust engine và Python + Polars trên cùng fixture CSV 500 MB, macOS arm64, Python 3.11.18 / Polars 2.2.0. Mỗi cấu hình có 3 lượt warmup và 10 lượt đo; bảng ghi median thời gian (ms). Các lượt đều hợp lệ.

| Thao tác | Autosave | Rust engine | Python + Polars |
| --- | --- | ---: | ---: |
| Load | Tắt | 772 | 484 |
| Filter | Tắt | 12 | 14 |
| Save | Tắt | 217 | 186 |
| Filter | Bật | 318 | 483 |
| Save | Bật | 210 | 179 |

Đây là benchmark engine trực tiếp, không tính overhead MCP. `save` đo toàn bộ đường ghi, gồm fingerprint và đồng bộ file. Kết quả phụ thuộc máy và cache; xem [artifact đầy đủ](benchmarks/results/phase-1-benchmark-2026-12-01T135150462512000.json) để biết RSS, min/max và provenance.

Chạy lại sau khi build release:

```sh
cargo build --release
PYTHONPATH=benchmarks/.deps python3.11 benchmarks/run.py \
  --sizes 500 --runs 10 --warmup 3 \
  --configs rust_engine python_polars
```
