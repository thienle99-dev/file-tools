# Báo cáo baseline Phase 0

Trạng thái: baseline nguyên trạng đã chạy; baseline tương đương chức năng đã có patch và vượt fixture correctness. Chưa chạy benchmark hiệu năng (thuộc Phase 1).  
Tham chiếu: [Kiểm kê source](../contracts/source-inventory.md) · [Known bugs](../contracts/known-bugs.md) · [Behavior contract](../contracts/behavior-contract.md) · [Plan §4](../csv-rust-migration-plan.md#4-benchmark-trước-khi-quyết-định-port-toàn-bộ).

## 1. Phạm vi

Phase 0 yêu cầu hai baseline **tách biệt**:

| Baseline | Mục đích | Được dùng tính speedup? |
| --- | --- | --- |
| **Nguyên trạng** | Mô tả hiện trạng, phát hiện workload không hợp lệ | **Không** |
| **Tương đương chức năng** | Đối chứng hợp lệ cho prototype Rust/Polars | **Có** |

Báo cáo này ghi cả hai. Benchmark hiệu năng (latency, peak RSS, throughput) thuộc Phase 1; Phase 0 chỉ chốt correctness, cấu hình, workload và ngưỡng.

## 2. Provenance

| Trường | Giá trị |
| --- | --- |
| Source commit | `14cac519e00998ba5d8ec316539f32571355fc51` |
| Source path | `/Users/thienlvc/Documents/mcp/csv-editor` |
| Patch | `benchmarks/python/baseline_patch.py` |
| Verify script | `benchmarks/python/verify_patch.py` |
| Python | 3.11.18 |
| pandas | 3.1.0 |
| numpy | 2.4.6 |
| fastmcp | 3.4.11 |
| blake3 | 1.0.11 (cài trong `benchmarks/.deps`, không sửa `.venv` của checkout) |
| OS / CPU / RAM | macOS 27.2 / Apple M5 10-core / 24 GB |

Checkout Python gốc **không bị sửa**. `git status` chỉ còn `AGENTS.md` untracked (có sẵn, không thuộc source). Artifact runtime do probe tạo (131 file trong `.csv_history/`, `.csv_backups/`) đã được xoá; 263 file có sẵn từ trước được giữ nguyên.

## 3. Baseline nguyên trạng

### 3.1 Test suite

```
.venv/bin/python -m pytest -q
→ 8 failed, 29 passed, 4 errors
```

| Nhóm lỗi | Test | Nguyên nhân |
| --- | --- | --- |
| `record_operation` nhận string | 6 test trong `test_auto_save.py` | BUG-10 |
| Auto-save bật/tắt không nhất quán | `test_enable_disable_auto_save` | BUG-08, BUG-09 |
| `remove_session` không await | `test_session_cleanup` | BUG-21 |
| Fixture `session_id` không tồn tại | 4 error trong `test_integration.py` | test sai, không phải bug source |

`test_integration.py` là script chạy tay, không phải pytest test. Không dùng làm oracle.

### 3.2 Workload không hợp lệ của bản nguyên trạng

Các workload sau **phải bị loại** khỏi phép tính speedup vì bản nguyên trạng không thực hiện đúng chức năng:

| Workload | Lý do không hợp lệ | Bug |
| --- | --- | --- |
| Bất kỳ luồng undo/redo | Undo nhảy snapshot, redo trả trạng thái cũ | BUG-01, BUG-02 |
| Bất kỳ luồng auto-save | Auto-save không bao giờ chạy từ mutation path | BUG-06 |
| Auto-save bật mặc định | Ghi đè file nguồn ngoài ý muốn | BUG-07 |
| Hai session cùng đích ghi | Không có conflict detection | BUG-12, BUG-45 |
| `filter_rows` mode `or` | Luôn trả toàn bộ dòng | BUG-24 |
| Filter sau `fill_missing_values(drop)` | Mask lệch index, mất dòng khớp | BUG-67 |
| `fill_missing_values` forward/backward | Lỗi API pandas 3.x | BUG-26 |
| `change_column_type` sang `str`/`bool` có null | Null thành `"nan"`, bool luôn `True` | BUG-28, BUG-29 |
| `get_value_counts` có null | Gộp null với chuỗi `"NaN"` | BUG-35 |
| `load_csv_from_content` `has_header=False` | Lỗi validation pydantic | BUG-46 |
| `group_by_aggregate` rồi undo | Không quay lại đúng bảng | BUG-32 |
| `export_csv` ghi đè | Không atomic, không conflict check | BUG-45 |
| Load với session ID không tồn tại | Tự tạo session mới thay vì lỗi | BUG-62 |
| Load file lỗi parse | Vẫn chiếm một session | BUG-63 |
| Quality trên bảng 0 dòng | `overall_score` NaN, không serialize JSON nghiêm ngặt | BUG-69 |
| Quality với rule lạ | Trả 100/Excellent dù checks rỗng | BUG-70 |
| Rename tạo tên cột trùng | Hai cột cùng tên, resource mất giá trị | BUG-68 |
| Overwrite sai định dạng | Ghi JSON vào file nguồn `.csv` | BUG-72 |
| Backup cleanup | Xoá file ngoài danh sách backup | BUG-73 |
| Resource data | Trả toàn bộ bảng, phát `Infinity` | BUG-75, BUG-76 |
| Retention qua ngưỡng 100 | Chụp snapshot mỗi thao tác | BUG-56 |
| Nạp lại từ content/URL | Giữ đích overwrite cũ | BUG-57 |
| Bật periodic hai lần | Timer cũ vẫn chạy | BUG-58 |
| Redo sau restart | Mất nhánh redo | BUG-59 |
| Undo sau `clear_history` | Báo lỗi, bảng vẫn là kết quả filter | BUG-61 |
| Cấu hình runtime | Env không thực thi; info và health lệch nhau | BUG-64, BUG-65 |
| Capabilities | Công bố tên tool không tồn tại | BUG-66 |
| Hai export trong cùng giây | Trùng đường dẫn | BUG-71 |
| `export_history` format lạ | Trả success, không tạo file | BUG-74 |
| `find_anomalies` có null | Boolean index sai độ dài | BUG-77 |
| `find_anomalies` method lạ / sensitivity ngoài [0,1] | Chấp nhận, trả 0 anomaly | BUG-78 |
| Điểm anomaly | Tính từ mẫu đã cắt 1000 | BUG-79 |
| Quality tham chiếu cột thiếu | Bỏ qua, trả 100/Excellent | BUG-80 |
| Schema rule regex trên cột số | Bỏ qua, vẫn `is_valid=true` | BUG-81 |

Kết luận: **bản nguyên trạng không thể dùng làm baseline cho bất kỳ workload nào liên quan undo/redo, auto-save, conflict, hoặc các tool có bug ở trên.** Chỉ dùng để mô tả hiện trạng.

## 4. Baseline tương đương chức năng

### 4.1 Patch

`benchmarks/python/baseline_patch.py` áp dụng trong process, **không sửa file nguồn**. Patch giới hạn ở thay đổi cần thiết để đạt hành vi tương đương; **không** tối ưu hiệu năng.

| # | Thay đổi | Bug được sửa |
| --- | --- | --- |
| 1 | `AutoSaveConfig` mặc định tắt | BUG-07, BUG-09 |
| 2 | `trigger_save` giữ mã lỗi `file_conflict` | — |
| 3 | `HistoryManager` → `PerOperationHistory` (snapshot sau mỗi thao tác) | BUG-01, BUG-02, BUG-03, BUG-04 |
| 4 | `record_operation` ghi snapshot sau thao tác, bỏ qua audit | BUG-38 |
| 5 | `undo`/`redo`/`restore` khôi phục đúng một thao tác | BUG-01, BUG-02, BUG-05 |
| 6 | `trigger_auto_save_if_needed` được gọi từ mutation path | BUG-06 |
| 7 | `_save_callback` qua write coordinator (atomic + fingerprint BLAKE3) | BUG-12, BUG-13 |
| 8 | `export_csv` qua write coordinator, không tạo revision | BUG-43, BUG-44, BUG-45 |
| 9 | Bọc 11 tool mutation: snapshot sau, auto-save sau | BUG-06 |
| 10 | `load_csv` ghi nhận fingerprint file nguồn | — |
| 11 | `filter_rows` mode `or` khởi đầu từ mask rỗng | BUG-24, BUG-25 |
| 12 | `value_counts` tách null khỏi chuỗi `"NaN"` | BUG-35 |
| 13 | `load_csv_from_content` ép tên cột thành chuỗi | BUG-46 |
| 14 | `fill_missing_values` reset index sau mọi strategy | BUG-67 |
| 15 | `rename_columns` từ chối tên trùng, cho phép hoán đổi | BUG-68 |
| 16 | `change_column_type` bool theo bảng token | BUG-29 |
| 17 | forward/backward fill dùng `ffill`/`bfill` | BUG-26 |
| 18 | quality validate rule, cột thiếu, bảng rỗng | BUG-69, BUG-70, BUG-80 |
| 19 | `find_anomalies` validate method và sensitivity | BUG-77, BUG-78, BUG-79 |
| 20 | export tự đặt tên có hậu tố duy nhất | BUG-71 |
| 21 | overwrite kiểm tra định dạng khớp nguồn | BUG-72 |
| 22 | backup cleanup chỉ xoá artifact của session | BUG-73 |
| 23 | `export_history` từ chối format lạ | BUG-74 |
| 24 | load với session ID không tồn tại trả lỗi | BUG-62 |
| 25 | load parse trước, chỉ tạo session sau khi thành công | BUG-63 |
| 26 | preview tối đa 5 dòng cho `load_csv` | BUG-47 |
| 27 | nạp từ content bỏ đích overwrite cũ | BUG-57 |
| 28 | `enable_auto_save` dừng timer cũ | BUG-58 |
| 29 | capabilities dùng tên tool thật | BUG-66 |
| 30 | `SessionManager` đọc cấu hình runtime | BUG-64, BUG-65 |
| 31 | resource data giới hạn dòng/byte, JSON nghiêm ngặt | BUG-75, BUG-76 |
| 32 | eviction dừng timer trước khi bỏ session | BUG-38 (lifecycle) |
| 33 | cast `str` giữ null là null | BUG-28 |
| 34 | validator grammar công thức trước `df.eval` | BUG-30, BUG-31 |

### 4.2 Write coordinator trong patch

| Thành phần | Hành vi |
| --- | --- |
| Owner | `csv:<session_id>`; đích chỉnh sửa/auto-save giữ quyền đến khi đóng session |
| Export một lần | `release_after=True`, nhả quyền sau khi ghi xong |
| Fingerprint | BLAKE3 theo chunk 1 MB |
| Kiểm tra | Trước replace, so fingerprint; khác → `file_conflict` |
| Ghi | Temp file cùng thư mục → `fsync` file → `os.replace` → `fsync` thư mục cha |
| Chuẩn hoá | Resolve symlink nếu tồn tại; nếu không, chuẩn hoá thư mục cha + tên file |

### 4.3 Kết quả fixture correctness

```
PYTHONPATH=benchmarks/python:benchmarks/.deps:. .venv/bin/python benchmarks/python/verify_patch.py
→ Tổng: 56 ca, 56 pass, 0 fail
```

Trong đó 10 ca R-01…R-10 là fixture hồi quy cho review độc lập; xem [xử lý review](../reviews/phase-0-patch-fixes.md).

| Fixture | Kịch bản | Kết quả |
| --- | --- | --- |
| F-01 | load → filter → undo | PASS: 4 → 5 dòng |
| F-02 | load → filter → sort → undo → undo | PASS |
| F-03 | load → filter → undo → redo | PASS: `[3,4]` |
| F-04 | load → filter → undo → mutation mới | PASS: redo branch cleared |
| F-05 | 6 mutation → undo giữa checkpoint | PASS: 5 → 6 dòng |
| F-06 | undo qua ranh giới checkpoint | PASS: `[15,16,17,18,19,20,20]` |
| F-07 | group → undo | PASS: cột `g,v` khôi phục |
| F-08 | edit → statistics → undo | PASS: history=2, undo về 6 dòng |
| F-09 | edit → statistics → undo → redo | PASS: 4 dòng |
| F-10 | edit → export → undo | PASS: history=2, undo về 4 dòng |
| F-11 | mutation đầu tiên, auto-save tắt | PASS: file nguồn không đổi |
| F-12 | auto-save after_operation/overwrite | PASS: file = `[2,3]` |
| F-13 | undo với auto-save bật | PASS: file = `[1,2,3]` |
| F-14 | hai session cùng đích ghi | PASS: session 2 nhận `file_conflict` |
| F-15 | file bị sửa ngoài trước save | PASS: `file_conflict`, file giữ nguyên |
| F-16 | export một lần nhả quyền | PASS: owner released |
| F-22 | `filter_rows` mode `or` | PASS: 2 dòng |
| F-23 | forward/backward fill | PASS: cả hai hướng |
| F-25 | `value_counts` null vs `"NaN"` | PASS: 3 khoá riêng biệt |
| F-26 | `load_csv_from_content` `has_header=False` | PASS |
| F-39 | quality trên bảng 0 dòng | PASS: `empty_dataframe` |
| F-40 | quality với rule lạ | PASS: `unsupported_rule` |
| F-42 | ép bool theo bảng token | PASS: `[False, False, True, NA]` |
| F-52 | rename tạo tên trùng / hoán đổi | PASS: từ chối trùng, cho phép hoán đổi |
| F-55 | preview tối đa 5 dòng | PASS: 5 dòng, shape 100 |
| F-56 | filter sau drop null | PASS: không mất dòng |
| F-57 | nạp từ content bỏ đích cũ | PASS |
| F-58 | một timer auto-save mỗi session | PASS: timer cũ cancelled |
| F-62 | load với session ID không tồn tại | PASS: `invalid_session` |
| F-63 | load lỗi parse không chiếm quota | PASS: sessions không tăng |
| F-66 | capabilities khớp registry | PASS |
| F-71 | hai export cùng giây | PASS: đường dẫn khác nhau |
| F-72 | overwrite sai định dạng | PASS: từ chối, bytes giữ nguyên |
| F-73 | backup cleanup không xoá file ngoài | PASS: file ghi chú còn |
| F-74 | `export_history` format lạ | PASS: từ chối, không tạo file |
| F-75 | resource data vượt trần | PASS: `resource_too_large` |
| F-76 | resource data không phát `Infinity` | PASS: JSON nghiêm ngặt hợp lệ |
| F-77 | `find_anomalies` với null | PASS: không crash |
| F-78 | `find_anomalies` method lạ / sensitivity | PASS: từ chối cả hai |
| F-80 | quality tham chiếu cột thiếu | PASS: `column_not_found` |
| F-19a | công thức `a + b` | PASS: `[4, 6]` |
| F-20a | công thức `IfExp` | PASS: từ chối |
| F-20c | công thức `a.sum()` | PASS: từ chối aggregate |
| F-24 | cast `str` có null | PASS: null giữ null, không thành `"nan"` |

### 4.4 Fixture chưa chạy trong Phase 0

Các fixture sau cần môi trường hoặc phase sau:

| Fixture | Lý do hoãn |
| --- | --- |
| F-17 huỷ request khi save đang chạy | Cần MCP client thật |
| F-18 đóng session khi save đang chạy | Cần MCP client thật |
| F-19–F-21 công thức | Cần chốt grammar trước |
| F-24 cast `str` có null | Cần quyết định contract |
| F-27 UTF-16 + BOM | Thuộc Phase 2 |
| F-28 Unicode tiếng Việt round-trip | Thuộc Phase 2 |
| F-29 restart với checkpoint hỏng | Thuộc Phase 2 |
| F-30 HTTP bind ngoài loopback | Thuộc Phase 3 |
| F-31–F-38, F-41, F-43–F-51, F-53, F-54, F-59–F-61, F-64, F-65, F-67–F-70, F-79, F-81 | Cần MCP client, restart, hoặc chờ chốt contract |

## 5. Cấu hình và workload đã chốt

### 5.1 Cỡ dữ liệu

| Cỡ | Mục đích |
| --- | --- |
| ~10 MB | Smoke, kiểm tra correctness nhanh |
| ~100 MB | Ca chính cho cổng quyết định |
| ~500 MB | Ca chính cho cổng quyết định |
| ~1 GB | Chỉ chạy khi máy đủ tài nguyên; không bắt buộc |

### 5.1b Fixture generator

`benchmarks/generate_fixtures.py`, seed mặc định `20261126`, seed riêng cho từng cỡ (`seed + int(size_mb)`).

```
python benchmarks/generate_fixtures.py --out benchmarks/data --sizes 10 100 500
```

Đặc điểm dữ liệu:

| Đặc điểm | Cách sinh |
| --- | --- |
| Nhiều số | `amount` (float 4 chữ số), `qty` (int) |
| Nhiều chuỗi | `name` (tên tiếng Việt có dấu), `category` (5 nhóm trùng) |
| Mixed types | `mixed` chọn từ `123`, `abc`, `45.6`, rỗng, `true` |
| Null | ~8% cho cột số, ~5% cho cột chuỗi |
| Cột hằng | `constant = 42` để test correlation |
| CSV đặc biệt | `note` chứa quote, dấu phẩy, newline, kết hợp |
| Unicode tiếng Việt | `name` |
| Ký tự ngoài BMP | `emoji` (😀 🚀 🇻🇳 🧪 📊) |

Mỗi file kèm `.meta.json` ghi seed, số dòng, số cột, kích thước thực tế, BLAKE2b. Chạy lại với cùng seed cho ra cùng bytes (đã kiểm chứng: SHA-256 trùng).

### 5.2 Workload bắt buộc (plan §4)

1. Startup đến MCP initialize và load CSV.
2. Luồng load → filter → sửa cột → undo → redo → save, chạy riêng với auto-save tắt và bật after-operation/overwrite trên bản sao input.
3. Sort nhiều cột và group/aggregate count, sum, mean trên fixture có null và nhóm trùng.
4. Đo engine trực tiếp và end-to-end qua stdio ở ba cỡ dữ liệu.

### 5.3 Ngưỡng cổng quyết định (chốt trước khi đo prototype)

| So sánh | Ngưỡng |
| --- | --- |
| vs pandas tương đương, luồng edit/undo/redo/save qua stdio | Giảm median latency ≥50% **hoặc** peak RSS ≥40%, xét riêng từng ca 100 MB và 500 MB, cả auto-save bật và tắt |
| vs pandas tương đương, metric còn lại và workload bắt buộc khác | Không xấu hơn quá 10% |
| vs Python + Polars | Giảm median latency **hoặc** peak RSS ≥20% trong ≥1 ca chính 100/500 MB |
| OOM hoặc vượt giới hạn RAM của Rust | Không đạt |
| Baseline OOM trên cùng giới hạn | Ca đó "không tính được tỷ lệ"; ghi riêng kết quả Rust |

### 5.4 Cách đo

- Cùng máy, input, đầu ra, storage, số thread, policy history; Rust chạy release build.
- Cả ba cấu hình dùng cùng chính sách conflict, BLAKE3, thời điểm kiểm tra fingerprint, số lượt đọc/ghi logic, cách replace, yêu cầu flush/fsync.
- Báo riêng thời gian xử lý dữ liệu, kiểm tra conflict/fingerprint, ghi file; giữ đủ chi phí trong end-to-end.
- Warm-up trước steady-state; startup đo bằng process mới.
- Tối thiểu 10 lượt mỗi trường hợp; báo median, độ phân tán, peak RSS, throughput. p95 cần ≥30 lượt.
- Xác thực kết quả trước khi so tốc độ; float dùng tolerance theo phép tính.

## 6. Điều kiện nghiệm thu Phase 0

| Điều kiện | Trạng thái | Bằng chứng |
| --- | --- | --- |
| Fixture phân biệt lỗi hiện tại với hành vi hợp lệ; không dùng undo/redo sai làm oracle | Đạt | `known-bugs.md` §1–§12; `verify_patch.py` 63/63 pass |
| Patch baseline được review, sửa đúng undo/redo từng thao tác, gọi auto-save thực sự, cùng chính sách fingerprint/I/O/durability cho cả ba cấu hình | **Một phần** | `baseline_patch.py`; 63/63 fixture pass. Review độc lập tìm 10 finding, đã sửa; self-review tìm thêm 6, đã sửa; audit lần hai tìm thêm 3. **Review độc lập lần hai đã xác nhận (2026-12-01); còn 2 finding lifecycle mở (B-01 TTL không dọn, B-02 double-wrap load content).** [Xử lý](../reviews/phase-0-patch-fixes.md) · [Self-review](../reviews/phase-0-self-review.md) · [Audit lần hai](../reviews/phase-0-patch-second-audit.md). |
| Patch giới hạn ở thay đổi cần thiết để đạt hành vi tương đương | Đạt | Không tối ưu hiệu năng |
| Mỗi số liệu có provenance | Đạt | §2 |
| Workload không hợp lệ của bản nguyên trạng được đánh dấu và loại khỏi speedup | Đạt | §3.2 |
| Fixture có generator seed cố định và hướng dẫn chạy lại | Đạt | `benchmarks/generate_fixtures.py`; §5.1b |

## 7. Việc còn lại trước Phase 1

1. **Xử lý findings của review độc lập** — concurrency/lifecycle file, trạng thái lỗi save, Excel, audit và ID history. → [Review](../reviews/phase-0-baseline-patch-review.md).
2. **Fixture cần MCP client / restart** — F-17, F-18, F-29, F-30 và một số ca còn lại.
3. **Chạy baseline hiệu năng** — thuộc Phase 1, không phải Phase 0.

Đã hoàn tất trong đợt này: fixture generator có seed cố định (`benchmarks/generate_fixtures.py`), chốt [grammar công thức](../contracts/formula-grammar.md), quyết định D-11 (cast `str` giữ null), D-12 (grammar đóng thay `df.eval`), D-13 (không hỗ trợ lambda/IfExp), tài liệu quyết định (`docs/decisions/phase-0-decisions.md`), và **xử lý 10 finding của review độc lập** ([chi tiết](../reviews/phase-0-patch-fixes.md)) với 10 fixture hồi quy R-01…R-10.

## 8. Điều hướng

[Mục lục](../README.md) · [Kiểm kê source](../contracts/source-inventory.md) · [Compatibility matrix](../contracts/compatibility-matrix.md) · [Known bugs](../contracts/known-bugs.md) · [Behavior contract](../contracts/behavior-contract.md) · [Phase 1](../phases/phase-1-prototype.md)
