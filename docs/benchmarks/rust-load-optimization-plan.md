# Kế hoạch tối ưu `load` của Rust

## Mục tiêu

Giảm thời gian nạp CSV lớn trong Rust engine mà không đổi dữ liệu, dtype, phát hiện sửa file ngoài hoặc mức sử dụng bộ nhớ vượt ngưỡng chấp nhận được.

## Baseline hiện tại

Benchmark Rust engine trên fixture 500 MB (6.193.486 dòng), macOS arm64, Python 3.11.18 / Polars Python 2.2.0; 3 warmup, 10 lượt đo:

| Stage | Autosave tắt | Autosave bật |
| --- | ---: | ---: |
| Đọc và parse CSV | 945 ms | 723 ms |
| Fingerprint file nguồn | 130 ms | 95 ms |
| Đăng ký session/revision | 0,01 ms | 0,01 ms |

Đây là số median theo stage từ [artifact profiling](../../benchmarks/results/phase-1-benchmark-2026-12-01T140147368025000.json). Chênh lệch giữa hai nhóm lớn dù autosave không ảnh hưởng tới load; có thể do cache và thứ tự chạy. Dùng các số này để xác định thứ tự ưu tiên, chưa dùng làm kết luận hiệu năng cuối.

### Tiến độ đo

Đã chạy lại Rust engine và Python + Polars với 30 lượt đo, 5 warmup, fixture 500 MB. Rust `load`: median **751 ms**, p95 **815 ms**; Python + Polars: median **432 ms**, p95 **493 ms** (autosave tắt). Các stage Rust ổn định hơn: parse median **666–673 ms**, fingerprint **77–80 ms**, session **≤0,01 ms**. Xem [artifact 30 lượt](../../benchmarks/results/phase-1-benchmark-2026-12-01T141106467512000.json).

Sàng lọc parser trên fixture 100 MB, 8 lượt xen kẽ, mỗi lượt trong process và thư mục tạm riêng:

| Cấu hình | Median parse | Peak RSS median | Kết luận |
| --- | ---: | ---: | --- |
| Mặc định | 149,46 ms | 452,8 MB | Baseline |
| 1 thread | 152,77 ms | — | Không nhanh hơn |
| 2 thread | 151,16 ms | — | Không nhanh hơn |
| 4 thread | 146,54 ms | — | Chênh lệch nhỏ, chưa đủ để đổi mặc định |
| `rechunk` | 153,10 ms | 515,9 MB | Chậm hơn, tăng RSS khoảng 63 MB |
| `low_memory` | 150,73 ms | 452,6 MB | Không cải thiện tốc độ/RSS |

Các lượt sàng lọc này chỉ có 8 mẫu mỗi cấu hình; không dùng để khẳng định p95 hoặc chọn một cấu hình thắng sát nút. Chưa đổi mặc định production.

Thêm hai phép thử xen kẽ:

| Cấu hình | Fixture | Median parse | Ghi chú |
| --- | ---: | ---: | --- |
| Schema fixture tường minh | 100 MB | 153,64 ms | Inference mặc định 153,47 ms; không nhanh hơn đáng kể |
| `chunk_size=65.536` | 100 MB | 156,06 ms | Gần mặc định |
| `chunk_size=262.144` (mặc định) | 100 MB | 153,51 ms | Baseline |
| `chunk_size=524.288` | 100 MB | 153,80 ms | Gần mặc định |
| `chunk_size=1.048.576` | 100 MB | 150,37 ms | Dao động lớn, cần xác nhận |
| `chunk_size=262.144` (mặc định) | 500 MB | 1.012,94 ms | 10 lượt xen kẽ |
| `chunk_size=1.048.576` | 500 MB | 1.009,57 ms | Chênh 0,3%, chưa đáng đổi |
| Release mặc định | 500 MB | 711,83 ms parse / 793,66 ms load | Baseline native CPU, 12 cặp xen kẽ |
| Release `target-cpu=native` | 500 MB | 708,16 ms parse / 788,95 ms load | Nhanh hơn khoảng 0,5–0,6%; RSS bằng nhau |

Schema fixture khớp schema suy luận và hai DataFrame bằng nhau trên fixture 100 MB (Polars Python); benchmark Rust đọc thành công và hoàn thành workload. Vì fixture có schema cố định, đây không chứng minh schema đó phù hợp cho CSV tuỳ ý.

### Candidate matrix

| Giải pháp | Tiềm năng | Rủi ro | Trạng thái |
| --- | --- | --- | --- |
| Fixed schema | Thấp–trung bình | Thấp | Đã thử trên fixture; không có lợi ích đo được. Chỉ dùng khi caller cung cấp schema đáng tin cậy. |
| Tuning `n_threads` | Trung bình | Thấp | Đã sàng lọc 1/2/4/default; chưa có cấu hình thắng rõ. |
| Tuning `chunk_size` | Thấp–trung bình | Thấp | Đã thử 65.536–1.048.576; chênh 500 MB chỉ 0,3%. Giữ mặc định. |
| `rechunk(false)` | Tuỳ dữ liệu | Thấp | Đây là mặc định; bật `rechunk` chậm hơn và tăng RSS trên fixture. |
| Release + native CPU | Tuỳ CPU | Thấp | Đã đo 12 cặp trên 500 MB; nhanh hơn khoảng 0,5–0,6%, chưa đáng đổi production. Build native phụ thuộc CPU đích. |
| Cache Arrow IPC | Cao khi mở lại file | Trung bình | Đã có prototype benchmark opt-in theo BLAKE3 + parser options; kết quả sơ bộ bên dưới. Chưa bật production; cần xác nhận trên fixture lớn và chính sách dung lượng. |
| DuckDB → Polars | Chưa xác định | Trung bình | Chưa thử; cần đo cả chi phí chuyển dữ liệu sang Polars. |
| Lazy architecture | Tuỳ workload | Cao | Chưa thử; ảnh hưởng session, history, undo/redo và semantics của thao tác. |

## Các bước

### 1. Ổn định phép đo

- Chạy Rust và Python xen kẽ trên cùng fixture, với cùng trạng thái cache và cùng tuỳ chọn đọc.
- Đo tối thiểu 30 lượt sau warmup để có p95; giữ số dòng, dtype, kết quả và peak RSS.
- Ghi rõ phiên bản Polars Rust/Python. Hiện benchmark đang dùng Polars Rust 0.55.2 và Python 2.2.0.
- Giữ riêng thời gian parse, fingerprint và session trong artifact.

**Trạng thái:** baseline 30 lượt đã có p95; phép đo parse/fingerprint/session được tách. Cần dùng lại cách chạy xen kẽ và thư mục tạm riêng cho các phép A/B tiếp theo.

### 2. A/B cấu hình parser

Thử từng biến riêng trên fixture 500 MB:

- Số thread: mặc định, 1, 2, 4 và số lõi phù hợp.
- `rechunk`: bật/tắt; ghi nhận cả thời gian parse và peak RSS.
- `low_memory`: bật/tắt để xác định tradeoff giữa tốc độ và bộ nhớ.
- `chunk_size`: thử 65.536, 262.144 (mặc định), 524.288 và 1.048.576 dòng.
- Schema tường minh chỉ thử với schema đã biết/chốt; không ép dtype chung cho CSV tuỳ ý.

Các cờ benchmark hiện có để sàng lọc cấu hình:

```sh
target/release/file-tools --command bench --csv benchmarks/data/fixture_500mb.csv \
  --runs 10 --warmup 3 --read-threads 4

target/release/file-tools --command bench --csv benchmarks/data/fixture_500mb.csv \
  --runs 10 --warmup 3 --read-rechunk

target/release/file-tools --command bench --csv benchmarks/data/fixture_500mb.csv \
  --runs 10 --warmup 3 --read-low-memory

target/release/file-tools --command bench --csv benchmarks/data/fixture_500mb.csv \
  --runs 10 --warmup 3 --read-chunk-size 1048576

target/release/file-tools --command bench --csv benchmarks/data/fixture_500mb.csv \
  --runs 10 --warmup 3 --fixture-schema
```

Sau khi tìm được cấu hình thắng ở 500 MB, kiểm tra lại ở 10 MB và 100 MB để tránh làm chậm file nhỏ.

**Trạng thái:** đã thử số thread, `rechunk`, `low_memory`, schema fixture, `chunk_size` và release `target-cpu=native`; chưa có cải thiện đủ rõ để đổi mặc định production.

### 2.1. Prototype cache Arrow IPC (sơ bộ)

Lệnh benchmark chấp nhận `--cache-dir <path>`. Cache dùng BLAKE3 của nội dung CSV cùng parser options, phiên bản Polars và `ARROW_CACHE_FORMAT_VERSION` làm key; tăng format version khi thay đổi biểu diễn/semantics cache độc lập với nâng Polars. DataFrame được ghi thành Arrow IPC qua file atomic. File cache lỗi/không đọc được thì benchmark parse lại CSV. Cache này chưa được nối vào `load_csv` production. Dung lượng mặc định tối đa 2 GiB (`--cache-max-bytes` để đổi mức; đặt 0 để dọn sạch và không ghi cache). Khi vượt giới hạn, xóa các file `.arrow` ít được dùng gần đây trước; hit cập nhật mtime để duy trì thứ tự LRU. Dọn cache chạy lúc bắt đầu và sau khi ghi entry.

Sàng lọc 2 lượt trên fixture 100 MB (1.249.240 dòng), cùng process/cache directory:

| Thử nghiệm | Lượt 1 | Lượt 2 | Ghi chú |
| --- | ---: | ---: | --- |
| Không cache | 141 ms | 176 ms | Load gồm parse CSV và fingerprint nguồn |
| Cache IPC | 226 ms | 112 ms | Lượt 1 gồm parse + hash + ghi IPC; lượt 2 là cache hit |

Cache hit sơ bộ thấp hơn median 2 lượt không cache khoảng 29%; lượt tạo cache chậm hơn đáng kể. Chỉ có hai mẫu và một fixture, nên đây là kiểm tra tính khả thi, chưa phải kết luận benchmark. Peak RSS process cache khoảng 699 MB so với khoảng 590 MB không cache trong các lần đo này; cần đo riêng process và workload thực tế trước khi cân nhắc bật mặc định.

Đo nhanh ban đầu trên fixture 500 MB (6.193.486 dòng), 2 lượt mỗi cấu hình, chạy cache trước rồi baseline:

| Thử nghiệm | Lượt 1 | Lượt 2 | Ghi chú |
| --- | ---: | ---: | --- |
| Không cache | 1.886 ms | 1.574 ms | Đọc/parse CSV và fingerprint |
| Cache IPC | 944 ms | 682 ms | Lượt đầu tạo cache; lượt hai cache hit |

Lượt hit đọc IPC khoảng 559 ms và tính fingerprint khoảng 123 ms; tổng load khoảng 682 ms trong lần đo đầu. Peak RSS process là khoảng 2,73 GB với cache và 1,88 GB baseline. Do chỉ có hai lượt và thứ tự cố định, đã chạy thêm bốn process đơn lẻ xen kẽ theo thứ tự cache–CSV–CSV–cache:

| Thứ tự | Cấu hình | Load | Fingerprint/hash | IPC read | Peak RSS |
| ---: | --- | ---: | ---: | ---: | ---: |
| 1 | Cache hit | 2.042 ms | 1.093 ms | 949 ms | 1,50 GiB |
| 2 | CSV trực tiếp | 1.892 ms | 285 ms | — | 1,21 GiB |
| 3 | CSV trực tiếp | 2.030 ms | 325 ms | — | 1,20 GiB |
| 4 | Cache hit | 1.153 ms | 249 ms | 904 ms | 1,21 GiB |

Kết quả full-workload xen kẽ dao động mạnh, nên benchmark được bổ sung cờ `--load-only` để loại filter/edit/save/sort/group khỏi phép đo và RSS. Chạy bốn process xen kẽ cache–CSV–CSV–cache trên cùng fixture 500 MB:

| Thứ tự | Cấu hình | Load | CSV parse | Fingerprint/hash | IPC read | Peak RSS |
| ---: | --- | ---: | ---: | ---: | ---: | ---: |
| 1 | Cache hit | 735 ms | — | 115 ms | 620 ms | 1,58 GiB |
| 2 | CSV trực tiếp | 905 ms | 826 ms | 80 ms | — | 1,43 GiB |
| 3 | CSV trực tiếp | 847 ms | 758 ms | 89 ms | — | 1,40 GiB |
| 4 | Cache hit | 620 ms | — | 118 ms | 502 ms | 1,58 GiB |

Median hai cache hit là 678 ms, median hai CSV trực tiếp là 876 ms (khoảng 23% nhanh hơn). RSS cache tăng khoảng 12%. Chỉ có hai mẫu mỗi nhóm trên một máy/fixture; đây là tín hiệu tốt hơn phép full-workload nhưng vẫn chưa đủ để bật production. Quota/LRU, quota 0, và fallback từ file IPC hỏng đã được kiểm tra thủ công; versioning Polars/IPC format được đưa vào key để cache cũ không được hit sau khi đổi version.

### 3. Giảm chi phí fingerprint nếu còn đáng kể

- Đo riêng chi phí BLAKE3 trong `coordinator.remember`.
- Thử tính fingerprint song song với lúc parse hoặc truyền fingerprint đã tính từ cùng luồng đọc.
- Giữ kiểm tra nội dung trước khi ghi để không bỏ sót trường hợp file bị sửa ngoài.

**Hoàn tất khi:** tổng load giảm mà chi phí parse không tăng và hành vi phát hiện file sửa ngoài vẫn đúng.

### 4. Xác nhận hồi quy

- Chạy lại load/filter/save, autosave bật/tắt, ở 10/100/500 MB.
- Kiểm tra số dòng, dtype và nội dung CSV đầu ra; so sánh peak RSS.
- Chỉ giữ thay đổi có lợi trên toàn workload đã chọn, không chỉ một phép đo đơn lẻ.

## Ưu tiên

Session/revision hiện gần như không tốn thời gian. Parser là mục tiêu đầu tiên; fingerprint là mục tiêu thứ hai. Các tuỳ chọn parser và native CPU đã thử chưa đem lại lợi ích rõ. Bước tiếp theo là đánh giá cache Arrow IPC cho lần mở lại file, nếu workload có mở lại cùng dữ liệu nhiều lần. DuckDB và lazy architecture là hướng nghiên cứu riêng nếu các thay đổi ít rủi ro không đủ.
