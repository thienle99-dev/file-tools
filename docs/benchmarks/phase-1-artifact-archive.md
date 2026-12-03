# Lưu vết artifact benchmark Phase 1

Các file dưới đây đã tồn tại trước khi cập nhật harness ngày 2026-11-27. Không file nào bị ghi đè. Checksum SHA-256 ghi nhận trước lần đo mới.

| Artifact | SHA-256 | Trạng thái |
| --- | --- | --- |
| `benchmarks/results/phase-1-benchmark-2026-11-27T151632.json` | `b8d3673167106c4516c7f750369a0a04e5b288293d5a649b96d1a104af1ab1fb` | Lịch sử, không dùng quyết định |
| `benchmarks/results/phase-1-benchmark-2026-11-27T151656.json` | `722318574207e793bae0be306337108487dc7921335308e54d8567f04638c1f6` | Lịch sử, không dùng quyết định |
| `benchmarks/results/phase-1-benchmark-2026-11-27T151705.json` | `d0dd5ef0b026e7a34e152ffaeac296be2cfbbe5d71fddda068a77fdf080beeac` | Lịch sử, không dùng quyết định |
| `benchmarks/results/phase-1-benchmark-2026-11-27T151956.json` | `f40ef709f831ec13864200c4cbc73248454762dc369f3e666306c41fc820c076` | Lịch sử, không dùng quyết định |
| `benchmarks/results/phase-1-benchmark-2026-11-27T152044.json` | `1d349d624df0ed4cd639c4195d7dcefe3b292d54593c618f5054db90738cbfcc` | Có raw engine samples, nhưng chưa xác thực workload/throughput đầy đủ; không dùng quyết định |
| `benchmarks/results/phase-1-benchmark.json` | `688349a3f2ca5f965c0964c496bbabe66b33852289d8b82ae51478158e70587f` | Bản cũ, không dùng quyết định |
| `benchmarks/results/frozen/phase-1-benchmark-2026-11-27T1504.json` | `688349a3f2ca5f965c0964c496bbabe66b33852289d8b82ae51478158e70587f` | Frozen; xem [bản đóng băng](phase-1-frozen-artifact.md) |
| `benchmarks/results/phase-1-benchmark-2026-12-01T114809957605000.json` | `ae5082dfab3d492b17decdb9b6f5afd1c4ec0109931ef010a0a814af618adceb` | Lần đo 5, đủ 4 cấu hình gồm pandas; dùng cho [báo cáo performance](phase-1-performance.md) |
| `benchmarks/results/phase-1-startup-2026-12-01T114949.json` | `773b12a55151a58dde2a8160962d71627458a8c44304a0dbf7fcc7e8923e81b6` | Đo startup Rust vs pandas |
| `benchmarks/results/phase-1-flow-2026-12-01T135554.json` | `d05f44b5346374196cb70d9d9cea259b431147094202bf301f32e619feb13380` | Luồng edit/undo/redo/save liên tục qua stdio, Rust vs pandas |
| `benchmarks/results/phase-1-benchmark-2026-12-01T144921877644000.json` | `8bc72d21373b43c49ab220b381e94c79f0bda44ec33fb8a454021e8dfc4b8224` | Lần đo 6, đủ 4 cấu hình + sort/group; dùng cho [báo cáo performance](phase-1-performance.md) |
| `benchmarks/results/phase-1-multisession-2026-12-01T153901.json` | `c2f7e4db4045c0d4ae930ab82d4873285910ee8b050d7e254141aaf96604a737` | **Không dùng** — client dùng threading+lock, đo tuần tự giả tạo (audit A-01) |
| `benchmarks/results/phase-1-multisession-2026-12-01T154749.json` | `6a61aab9e9b2d1fdfdbdc9b9685f6b81c2493411fac78a99529753bbb0227a05` | Nhiều session độc lập (asyncio, concurrency thật), 100 MB |

Artifact mới phải dùng tên duy nhất, chứa samples thô và manifest provenance. Thay đổi hoặc xóa artifact cần tạo artifact mới, không cập nhật file lịch sử.

## Lần đo 7 (2026-12-03) — thay thế lần đo 6 sau review độc lập

Lần đo 7 sửa các lỗi review lần đo 6: provenance nhất quán, RSS-reduction tính từ đúng artifact, sort sau tối ưu có artifact thật, startup đo pandas đã patch, nhiều session cùng workload. Dùng cho [báo cáo performance](phase-1-performance.md).

| Artifact | SHA-256 | Trạng thái |
| --- | --- | --- |
| `benchmarks/results/phase-1-benchmark-2026-12-03T115325810463000.json` | `993a4e6e54cdc4c95c7e78661ab0a7d8dd92eae573754905598d0a78df7c1035` | **Lần đo 7** — 4 cấu hình, 10/100/500 MB, autosave bật/tắt, 10 samples + 3 warm-up; pandas exact validation đạt cả 6 block, 0 invalid run; sort sau tối ưu |
| `benchmarks/results/phase-1-startup-2026-12-03T115335.json` | `a6ed69b3450d7bf68b248a610c6671a93c85be937baeeda6c0356f7b32275939` | Startup Rust vs pandas **đã patch** (qua `pandas_server.py`), có manifest + raw samples |
| `benchmarks/results/phase-1-flow-2026-12-03T120531.json` | `0816b631dbb31f24f109d89248d684937edc575b33d689c3d6104e4e0f5c2edb` | Luồng edit/undo/redo/save liên tục qua stdio, có manifest + raw samples |
| `benchmarks/results/phase-1-multisession-2026-12-03T120811.json` | `67afbf1609d57f470a65e2748b298023abcaa7779886c6fa5518a6d3b90dd32e` | Nhiều session, **cùng workload** (cả hai mode gồm load, load song song), có manifest + raw samples |

Manifest lần đo 7 ghi Rust source commit `7ddcabce96552e73d6c600160ce56c39e12ae792`, binary SHA-256 `775e219f86e411c047b82f638975559a807c6f863ea5e597a83d2525766ad777`, pandas source commit `14cac519e00998ba5d8ec316539f32571355fc51`, pandas `3.1.0`, hash patch/worker và fixture. Manifest và env cùng commit và cùng binary hash (không còn mâu thuẫn như lần đo 6).

## Artifact bổ sung sau khi thêm baseline pandas

| Artifact | SHA-256 | Trạng thái |
| --- | --- | --- |
| `benchmarks/results/phase-1-benchmark-2026-12-01T114809957605000.json` | `ae5082dfab3d492b17decdb9b6f5afd1c4ec0109931ef010a0a814af618adceb` | 4 cấu hình, 10/100/500 MB, autosave bật/tắt, 10 samples + 3 warm-up; pandas exact validation đạt, 0 invalid run |

Manifest ghi Rust source commit `8d660c2f78b8ac91dfbf22dcfd77207619d40f89`, pandas source commit `14cac519e00998ba5d8ec316539f32571355fc51`, pandas `3.1.0`, hash patch/worker, binary và fixture. Checkout Python có duy nhất `AGENTS.md` untracked, không sửa source trong lúc đo.
