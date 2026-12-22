# Báo cáo benchmark Phase 4 — bản đủ tính năng

Trạng thái: **đã đo lại Rust engine và Rust MCP trên binary đủ tính năng (2026-12-22), 0 invalid run trên 96 ca.** Baseline pandas và Python + Polars **không còn trong harness** (`run.py --configs` chỉ nhận `rust_engine` và `rust`), nên phần đối chiếu cổng quyết định của Phase 1 chưa tính lại được. Đây là ngoại lệ có chủ đích, ghi ở §5.

Tham chiếu: [Hồ sơ performance Phase 1](phase-1-performance.md) · [Plan §4](../csv-rust-migration-plan.md#4-benchmark-trước-khi-quyết-định-port-toàn-bộ) · [Phase 4](../phases/phase-4-release.md).

## 1. Kết luận ngắn

- **Không có lượt đo không hợp lệ**: 96/96 ca (10/100/500 MB × `rust_engine`/`rust` × auto-save tắt/bật × 8 case) qua kiểm tra số dòng, số cột và byte file sau save.
- **Startup trong thư mục làm việc sạch**: **12,99 ms** (`discovery`) và **14,75 ms** (`full`), median 10 lượt.
- **Luồng liên tục qua stdio** (`load → filter → add_column → undo → redo → save`): 100 MB **310 ms** (auto-save tắt) / **584 ms** (bật); 500 MB **880 ms** / **1640 ms**.
- **Nhiều session (100 MB)**: `shared` 3,28 → 5,08 sess/s (N=1 → 8); `processes` 3,14 → 5,60 sess/s.
- **Chưa đối chiếu được với pandas/Python + Polars**: harness hiện chỉ chạy cấu hình Rust, và checkout Python `csv-editor` không có trong môi trường này.

## 2. Sửa harness trước khi đo

Ba lỗi harness phải sửa trước khi số đo có nghĩa:

| # | Vấn đề | Sửa |
| --- | --- | --- |
| 1 | Server mặc định `--tool-mode discovery` (chỉ meta-tool), nên `tools/list` không có `load_csv`, `filter_rows`, … và preflight báo thiếu tool | Thêm `--tool-mode full` vào `run.py`, `flow.py`, `multi_session.py`, `startup.py`; `startup.py` đo cả hai chế độ |
| 2 | Server ghi và **phục hồi** `.csv_checkpoints/` theo thư mục làm việc; harness chạy với cwd = repo root nên mỗi lần đo đổ checkpoint vào repo | Cả bốn script chạy server/engine trong thư mục tạm riêng và tự dọn |
| 3 | `bench_rust_engine` đổi cwd nhưng `--csv` vẫn tương đối | Resolve fixture thành đường dẫn tuyệt đối trước khi đổi cwd |

**Hệ quả với số liệu cũ:** lần đo 03:40 cùng ngày chạy bằng harness chưa sửa, với cwd = repo root chứa **94 GB** `.csv_checkpoints/` (3.711 mục). Server phục hồi session từ thư mục đó lúc khởi động, nên RSS của cấu hình `rust` bị thổi lên (100 MB: 1.613,9 MB so với 461,0 MB khi cwd sạch) và startup đo được 7,3 s thay vì ~13 ms. **Lần đo 03:40 không dùng làm báo cáo.** Thư mục rác đã được xoá.

## 3. Môi trường và provenance

| Trường | Giá trị |
| --- | --- |
| OS | Darwin 27.2.0, arm64 |
| CPU / RAM | Apple M5, 10 core / 24 GB |
| Python | 3.11.18 (`benchmarks/.deps`, Polars Python 2.2.0) |
| Rust | Polars 0.55.2, binary `70fda3eb…`, 79,6 MB |
| Commit | `7e02f83e4f5a` (working tree dirty: sửa harness ở §2) |
| Lượt đo | 10 lượt/ca, warm-up 3 (multi-session: 5 lượt, warm-up 2) |

Artifact:

| Artifact | Nội dung |
| --- | --- |
| `benchmarks/results/phase-1-benchmark-2026-12-22T042655946632000.json` | Engine + MCP, 10/100/500 MB, auto-save tắt/bật |
| `benchmarks/results/phase-1-startup-2026-12-22T040913.json` | Startup, hai chế độ catalog |
| `benchmarks/results/phase-1-flow-2026-12-22T042920.json` | Luồng liên tục qua stdio, 100/500 MB |
| `benchmarks/results/phase-1-multisession-2026-12-22T045032.json` | Nhiều session, 100 MB, N=1/2/4/8 |

## 4. Kết quả

### 4.1 Engine và MCP theo case (median, ms)

| Case | 10 MB eng/mcp | 100 MB eng/mcp | 500 MB eng/mcp |
| --- | ---: | ---: | ---: |
| load | 46,4 / 36,5 | 301,0 / 207,8 | 1.353,3 / 679,8 |
| filter | 22,5 / 17,5 | 61,2 / 20,9 | 302,1 / 29,0 |
| add_column | 20,5 / 15,9 | 79,5 / 16,9 | 461,4 / 17,0 |
| undo | 8,3 / 8,1 | 7,9 / 7,9 | 8,8 / 8,1 |
| redo | 8,2 / 8,7 | 8,0 / 8,0 | 9,0 / 8,8 |
| save | 11,8 / 12,2 | 43,8 / 42,6 | 216,2 / 154,3 |
| sort | 22,2 / 18,8 | 107,8 / 42,0 | 551,8 / 179,3 |
| group_by | 16,0 / 16,1 | 17,8 / 17,8 | 36,5 / 23,8 |

Auto-save bật làm mọi mutation chậm đi rõ rệt vì mỗi thao tác ghi lại toàn bộ file: 500 MB `undo` 8,8 → 219,2 ms (engine), `sort` 551,8 → 869,2 ms.

Peak RSS (MB, lấy từ ca `load`):

| Cấu hình | 10 MB | 100 MB | 500 MB |
| --- | ---: | ---: | ---: |
| `rust` (MCP), auto-save tắt | 88,5 | 461,0 | 1.893,1 |
| `rust` (MCP), auto-save bật | 103,7 | 462,5 | 1.894,4 |
| `rust_engine`, auto-save tắt | 730,7 | 5.471,8 | 7.756,7 |
| `rust_engine`, auto-save bật | 721,7 | 5.225,8 | 7.980,2 |

### 4.2 Startup

| Chế độ catalog | Median | Min | Max |
| --- | ---: | ---: | ---: |
| `discovery` (mặc định) | 12,99 ms | 11,69 ms | 15,18 ms |
| `full` | 14,75 ms | 13,73 ms | 16,27 ms |

Chênh lệch giữa hai chế độ nhỏ; chi phí dựng registry 259 tool không đáng kể so với khởi động process.

### 4.3 Luồng liên tục qua stdio

| Fixture | Auto-save tắt | Auto-save bật |
| --- | ---: | ---: |
| 100 MB | 310,11 ms | 584,13 ms |
| 500 MB | 879,73 ms | 1.640,11 ms |

### 4.4 Nhiều session (100 MB)

| Mô hình | N=1 | N=2 | N=4 | N=8 |
| --- | ---: | ---: | ---: | ---: |
| `shared` throughput | 3,28 sess/s | 3,94 | 4,45 | 5,08 |
| `processes` throughput | 3,14 sess/s | 4,16 | 5,29 | 5,60 |
| `shared` peak RSS | 337,5 MB | 637,2 MB | 1.202,9 MB | 2.397,9 MB |
| `processes` peak RSS | 337,7 MB | 675,1 MB | 1.350,5 MB | 2.698,8 MB |

`processes` scale tốt hơn ở N lớn, cùng xu hướng với lần đo 7.

## 5. Điểm mở

1. **Không có baseline pandas / Python + Polars.** `run.py --configs` chỉ nhận `rust_engine` và `rust`; checkout Python `csv-editor` không có trong môi trường này. Cổng quyết định của Phase 1 (latency/RSS so với hai baseline) **chưa tính lại được**.
2. **Peak RSS của `rust_engine` không tái lập giữa hai lần đo cùng binary.** 100 MB, auto-save tắt: 1.767,0 MB (03:40) so với 5.471,8 MB (04:26). Cùng binary `70fda3eb…`, cùng 1.249.240 dòng, cùng `cache_hit=false`. Chạy A/B lại (cwd = repo root sạch: 5.196,2 MB; cwd = thư mục tạm: 5.290,0 MB) xác nhận giá trị ~5,2 GB là giá trị tái lập được, nên con số 1.767 MB là ngoại lệ của môi trường lúc 03:40 (máy đang churn 94 GB checkpoint). **Chưa giải thích được cơ chế**, nên không dùng RSS engine để kết luận cổng.
3. **RSS engine là peak của cả process qua 13 lượt** (3 warm-up + 10 đo), không phải RSS của một lượt — hạn chế đã ghi ở [Phase 1 §7](phase-1-performance.md#7-giới-hạn-còn-lại).
4. **p95 không báo** vì chỉ 10 lượt; cần ≥30 lượt nếu muốn p95.
5. **Working tree dirty** khi đo (sửa harness §2). Binary hash ghi trong manifest nên vẫn truy vết được, nhưng muốn artifact "sạch" thì phải commit harness trước rồi đo lại.

## 6. Tái lập

```sh
cargo build --release
PYTHONPATH=benchmarks/.deps python3.11 benchmarks/run.py --sizes 10 100 500 --runs 10 --warmup 3
PYTHONPATH=benchmarks/.deps python3.11 benchmarks/startup.py --runs 10
PYTHONPATH=benchmarks/.deps python3.11 benchmarks/flow.py --sizes 100 500 --runs 10 --warmup 3
PYTHONPATH=benchmarks/.deps python3.11 benchmarks/multi_session.py --size 100 --sessions 1 2 4 8 --runs 5 --warmup 2
```

Cả bốn script chạy server trong thư mục tạm riêng, nên không ghi `.csv_checkpoints/` vào repo.
