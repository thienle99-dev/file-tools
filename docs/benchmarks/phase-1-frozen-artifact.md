# Artifact đóng băng — benchmark Phase 1 (lần đo 2026-11-27T15:04)

Trạng thái: **đóng băng để tham chiếu, KHÔNG dùng cho quyết định.** Lần đo này có 7 lỗi phương pháp đã xác nhận; xem [review](../reviews/phase-1-benchmark-review.md).

## 1. File

| Trường | Giá trị |
| --- | --- |
| Artifact | `benchmarks/results/frozen/phase-1-benchmark-2026-11-27T1504.json` |
| SHA-256 | `688349a3f2ca5f965c0964c496bbabe66b33852289d8b82ae51478158e70587f` |
| Thời điểm ghi | 2026-11-27 15:04:11 |
| Source commit | `8d660c2` |
| Binary SHA-256 (16 ký tự đầu) | `7c2df678a7f84d8d` |
| Binary size | 59.1 MB (release) |

## 2. Fixture

| File | SHA-256 (16 ký tự đầu) | Dòng | Cột | MB |
| --- | --- | --- | --- | --- |
| `fixture_10mb.csv` | `ef50c9d9b1a26490` | 126.330 | 9 | 10.0 |
| `fixture_100mb.csv` | `d818447cd4e61b2f` | 1.249.240 | 9 | 100.0 |

Seed generator: `20261226` (seed riêng theo cỡ: `seed + int(size_mb)`).

## 3. Lệnh chạy

```sh
cargo build --release
PYTHONPATH=benchmarks/.deps <python> benchmarks/run.py --sizes 10 100 --runs 10 --warmup 3
```

## 4. Môi trường

| Thành phần | Giá trị |
| --- | --- |
| OS | Darwin 27.2.0 |
| CPU | Apple M5, 10 core |
| RAM | 24 GB |
| Python | 3.11.18 |
| Polars (Python) | 2.2.0 |
| Polars (Rust) | 0.55.2 |
| Số lượt | 10 mỗi ca, warm-up 3 |

## 5. Lỗi phương pháp đã xác nhận

Lần đo này **không hợp lệ** cho quyết định vì:

| # | Lỗi | Bằng chứng |
| --- | --- | --- |
| 1 | RSS không phải peak | `ps -o rss=` một lần; Python đo process harness |
| 2 | Provenance không bền vững | `benchmarks/results/` bị `.gitignore`; file đã bị ghi đè |
| 3 | Không xác thực workload | Không kiểm `isError`, số dòng, bytes file |
| 4 | So sánh lệch tầng | Rust MCP cạnh Python engine |
| 5 | Throughput luôn 0 | `summarize(sub)` bỏ `rows` |
| 6 | RSS engine = 0 | `Sample(..., 0)` |
| 7 | Mẫu engine giả | 24/24 dòng `rust_engine` có `min == median == max == p95` |

## 6. Giá trị của artifact này

Chỉ để:

- Đối chiếu khi viết lại harness (kiểm tra số liệu mới có hợp lý không)
- Ghi lại rằng lần đo đầu **không** dùng được

**Không** dùng để: xác nhận cổng RSS, kết luận latency, hay quyết định tiếp tục/dừng.

## 7. Điều hướng

[Mục lục](../../README.md) · [Review benchmark](../reviews/phase-1-benchmark-review.md) · [Báo cáo performance](../benchmarks/phase-1-performance.md)
