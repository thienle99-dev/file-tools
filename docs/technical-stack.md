# Technical stack và packages

Ngày cập nhật: 2026-11-26.  
Trạng thái: lựa chọn kỹ thuật dự kiến; project hiện mới có tài liệu, chưa có `Cargo.toml`, chưa cài crate hoặc build thử tổ hợp dependency.

Điều hướng: [Mục lục](README.md) · [Cấu trúc project](project-structure.md) · [Plan](csv-rust-migration-plan.md) · [Các phase](csv-rust-migration-plan.md#7-các-giai-đoạn-thực-hiện).

## 1. Quyết định nền tảng

- Một Rust Cargo package, tổ chức theo `features/csv/` và `shared/file_io/` như tài liệu cấu trúc. Cargo feature flags là cấu hình build; thư mục `features/` là cách tổ chức nghiệp vụ, không tự động trở thành Cargo feature.
- MCP dùng SDK chính thức `rmcp`; phase 1 có stdio, phase 3 bổ sung Streamable HTTP. [Tài liệu rmcp](https://docs.rs/rmcp/latest/rmcp/)
- DataFrame dùng Polars cho đọc CSV, biểu thức, filter/sort/group, thống kê và persistence dạng bảng; logic tương thích pandas thuộc engine CSV của project. [Tài liệu Polars](https://docs.rs/polars/latest/polars/)
- Tokio quản lý task, I/O và timer; tác vụ Polars/blocking chạy ngoài async worker với concurrency được giới hạn. Tokio không tự làm các phép DataFrame nhanh hơn. [Tài liệu Tokio](https://docs.rs/tokio/latest/tokio/)

## 2. Dependencies nền tảng — phase 1

Các hàng dưới là direct dependencies dự kiến. Chỉ thêm khi implementation thực sự dùng; dependency đã được SDK re-export có thể dùng qua re-export phù hợp thay vì khai báo thêm phiên bản độc lập.

| Package | Vai trò | Nơi dùng | Feature/API dự kiến |
| --- | --- | --- | --- |
| [`rmcp`](https://docs.rs/rmcp/latest/rmcp/) | MCP tools, resources, prompts và transport | `server.rs`, `features/csv/tools/` | `server`, `macros`, `schemars`, `transport-io`; tắt default rồi bật đủ feature cần thiết sau smoke test |
| [`tokio`](https://docs.rs/tokio/latest/tokio/) | Runtime, task, channel, khóa và lịch lưu | Composition root, service, session, scheduler | `rt-multi-thread`, `macros`, `sync`, `time`, `io-std`, `io-util`, `fs`, `signal`; thêm `net` khi chạy HTTP |
| [`polars`](https://docs.rs/polars/latest/polars/) | DataFrame và engine tính toán | `features/csv/engine/`, `io/`, `history/` | Bắt đầu bằng `lazy`, `csv`; thêm dtype/operation flags theo contract |
| [`serde`](https://docs.rs/serde/latest/serde/) | Serialize/deserialize DTO và metadata có version | CSV adapter, history, config | `derive` |
| [`serde_json`](https://docs.rs/serde_json/latest/serde_json/) | MCP JSON, export JSON và metadata history | CSV adapter, `io/export.rs`, history | Chuẩn hóa null/non-finite theo contract trước khi serialize |
| [`schemars`](https://docs.rs/schemars/latest/schemars/) | Sinh JSON Schema của input/output MCP | `features/csv/tools/` | `derive`; chọn phiên bản tương thích với `rmcp` |
| [`clap`](https://docs.rs/clap/latest/clap/) | Parse CLI: transport, host, port và cấu hình | `main.rs` | `derive`; giữ CLI cũ hoặc ghi rõ thay đổi |
| [`thiserror`](https://docs.rs/thiserror/latest/thiserror/) | Định nghĩa lỗi nghiệp vụ có kiểu | `error.rs`, lỗi nội bộ feature | Giữ mã lỗi ổn định; adapter map sang MCP |
| [`tracing`](https://docs.rs/tracing/latest/tracing/) | Event/span cho request, session và save | Các tầng xử lý | Ghi revision, thời lượng và kết quả |
| [`tracing-subscriber`](https://docs.rs/tracing-subscriber/latest/tracing_subscriber/) | Cấu hình log output và filter | `main.rs` | `fmt`, `env-filter`; cấu hình writer là stderr khi chạy stdio |
| [`uuid`](https://docs.rs/uuid/latest/uuid/) | ID session/operation | CSV session/history | `v4`; thêm `serde` chỉ khi serialize kiểu UUID trực tiếp |
| [`chrono`](https://docs.rs/chrono/latest/chrono/) | Timestamp UTC và parsing datetime theo contract | CSV metadata/engine | `serde` nếu lưu kiểu datetime; TTL dùng monotonic `Instant` của std/Tokio |
| [`tempfile`](https://docs.rs/tempfile/latest/tempfile/) | Temp file cùng thư mục đích trước replace | `shared/file_io/atomic_write.rs` | `NamedTempFile::new_in`; kiểm tra persist/replace theo OS |
| [`blake3`](https://docs.rs/blake3/latest/blake3/) | Fingerprint nội dung để phát hiện thay đổi ngoài | `shared/file_io/write_coordinator.rs` | Hash dữ liệu theo chunk, kết hợp file identity và kiểm tra tồn tại |

Thông tin feature flags phải được kiểm tra ở version đã resolve: [rmcp features](https://docs.rs/crate/rmcp/latest/features), [Polars features](https://docs.rs/crate/polars/latest/features). Các flags ở bảng là cấu hình dự kiến, chưa phải tổ hợp đã compile.

## 3. Dependencies theo tính năng — phase 2 và 3

| Package | Khi thêm | Vai trò và giới hạn |
| --- | --- | --- |
| [`reqwest`](https://docs.rs/reqwest/latest/reqwest/) | Phase 2: load URL | Async HTTP client dùng lại connection pool; timeout, redirect policy và giới hạn bytes thực nhận. Dùng `stream` khi đọc theo chunk và chọn TLS backend phù hợp version |
| [`futures-util`](https://docs.rs/futures-util/latest/futures_util/stream/) | Khi consume HTTP stream | `StreamExt`/`TryStreamExt` cho body streaming; chỉ khai báo nếu code trực tiếp dùng |
| [`encoding_rs`](https://docs.rs/encoding_rs/latest/encoding_rs/) | Phase 2: encoding ngoài UTF-8, hoặc sớm hơn nếu fixture phase 1 yêu cầu | Decode và encode các codec đã xác minh ở biên I/O. Xuất UTF-16 dùng adapter riêng |
| [`regex`](https://docs.rs/regex/latest/regex/) | Phase 2: schema pattern và thao tác chuỗi cần regex | Chỉ thêm direct dependency cho logic ngoài Polars; chốt cú pháp, capture và replacement qua fixture |
| [`rust_xlsxwriter`](https://docs.rs/rust_xlsxwriter/latest/rust_xlsxwriter/) | Phase 2: export `.xlsx` | Tạo workbook mới từ dữ liệu CSV; không chỉnh sửa workbook có sẵn. Mapping cell type, null, datetime và text/formula theo contract |
| [`axum`](https://docs.rs/axum/latest/axum/) | Phase 3: HTTP server | Host/router cho rmcp Streamable HTTP, bind loopback và kiểm tra Origin theo contract local. Chọn version tương thích với SDK |

Chỉ bật `rmcp/transport-streamable-http-server` ở cấu hình hỗ trợ HTTP. Phase 1 có thể bật `rmcp/client` và transport client cần thiết trong cấu hình test riêng để integration-test stdio; phase 3 bổ sung client HTTP theo harness đã chọn. HTTP client để tải CSV và MCP HTTP client là hai use case riêng.

## 4. Mapping chức năng CSV sang implementation

| Nhóm tool | Package/cách triển khai | Điểm cần tự xử lý |
| --- | --- | --- |
| Load file/content, filter, sort, select, rename, add/remove column | Polars CSV + expressions | Header, dtype inference, row ordering, schema và giới hạn tài nguyên |
| Cast, fill missing, duplicate, string update | Polars expressions, `regex` khi cần | Null/NaN, capture groups, Unicode, replacement và lỗi ép kiểu |
| Formula cho cột | Parser tập con trong `features/csv/engine/expressions.rs` → Polars expressions | Chốt grammar ở phase 0; có thể bắt đầu bằng tokenizer/parser nhỏ có giới hạn. Nếu cần parser crate, chọn sau khi chốt grammar, không thay `df.eval()` bằng script engine tùy ý |
| Statistics, group, outlier, profiling | Polars aggregation/expressions; Rust helper cho phần thiếu | Sample/population stddev, quantile interpolation, ddof, null và float tolerance theo pandas contract |
| Correlation | Polars cho Pearson/Spearman, Rust helper cho Kendall tau-b | Lọc quan sát hợp lệ theo từng cặp cột và đối chiếu ma trận với pandas |
| Schema/quality/anomaly validation | DTO Serde + rule engine CSV dùng Polars/regex | `schemars` sinh schema MCP, không thay engine kiểm tra schema dữ liệu CSV |
| Undo/redo, restore, export history | Logic history của project + Serde/JSON + checkpoint Polars | Revision, replay xác định, retention và manifest commit khi bật history bền vững. Phân biệt audit với revision có thể undo |
| CSV/TSV export | Polars CSV writer; delimiter cho TSV | Encoding, quote, line ending và index output |
| JSON export | Polars JSON hoặc adapter `serde_json`, tùy fidelity và benchmark | Giữ format records, thứ tự, datetime và non-finite theo contract |
| Parquet export/checkpoint | Polars Parquet; Arrow IPC là lựa chọn checkpoint cần đánh giá | Round-trip dtype và metadata version |
| Excel export | `rust_xlsxwriter` | Giới hạn worksheet, precision và kiểu cell; không yêu cầu crate đọc Excel vì source hiện tại không cung cấp import Excel |
| HTML/Markdown export | Renderer nhỏ của project trên dữ liệu/schema CSV | Escaping HTML, ký tự pipe/newline trong Markdown và index output; không bỏ hai định dạng này khỏi compatibility matrix |
| Auto-save/manual save/export | CSV service + Tokio + coordinator/tempfile/BLAKE3 dùng chung | Owner, revision, conflict, retry và durability. Mặc định auto-save tắt. Mọi đường ghi dùng cùng coordinator |

Polars feature flags bổ sung theo phase, sau khi kiểm tra tại version pin:

- Phase 1: `lazy`, `csv`; dtype flags cần cho fixtures, ví dụ `dtype-date`, `dtype-datetime` và `temporal` nếu sử dụng.
- Phase 2: `strings`, `regex` khi dùng biểu thức chuỗi; `ipc`/`parquet` theo checkpoint/export được chọn; `json` nếu chọn Polars JSON writer.
- Phase 3: kiểm tra `cov` cho Pearson và `rank` + `propagate_nans` cho API Spearman trên phiên bản Polars đã pin. Bật thêm flags theo biểu thức cần dùng. [Polars feature flags](https://docs.rs/crate/polars/latest/features)
- Streaming tùy version và operation; kiểm tra flag `streaming` cùng engine thực thi, không suy ra mọi tool đều xử lý ngoài RAM được.

## 5. Các khác biệt cần kiểm chứng trước khi chốt package

### Regex và công thức

Rust `regex` không hỗ trợ look-around/backreference như một số biểu thức Python. Cú pháp replacement cũng cần đối chiếu. Fixture phải quyết định trường hợp nào hỗ trợ hoặc trả lỗi rõ ràng; không âm thầm đổi kết quả. [Giới hạn regex](https://docs.rs/regex/latest/regex/)

Công thức cột là ngôn ngữ biểu thức riêng của CSV feature, có grammar và test; Polars là engine đánh giá biểu thức đã parse. Chưa chọn thêm crate parser hoặc evaluator cho tới khi có danh sách cú pháp cần giữ.

### Encoding

`encoding_rs` theo WHATWG Encoding Standard. Yêu cầu encoder UTF-16LE/BE sẽ trả encoder UTF-8. Nhãn ISO-8859-1 cũng được ánh xạ sang Windows-1252, nên cần xử lý riêng nếu contract giữ Latin-1 của Python. [Tài liệu encoding_rs](https://docs.rs/encoding_rs/latest/encoding_rs/#utf-16le-utf-16be-and-unicode-encoding-schemes)

Với CSV/TSV, ghi UTF-16 bằng adapter dùng `str::encode_utf16` và chuyển code unit sang bytes theo endianness đã chọn. Với `utf-16`, ghi BOM theo endianness chuẩn của contract, đối chiếu với baseline Python trên target. Với `utf-16-le` và `utf-16-be`, ghi theo byte order tương ứng và không thêm BOM. Fixture kiểm tra bytes cho cả ba tên encoding, gồm tiếng Việt, ký tự ngoài BMP và file lớn ghi theo từng chunk. Dùng lỗi rõ ràng cho codec ngoài contract hoặc ký tự không biểu diễn được.

### Correlation

- `pearson`: dùng biểu thức Pearson của Polars trên các cặp quan sát hợp lệ.
- `spearman`: lọc từng cặp trước khi xếp hạng, đối chiếu quy tắc ties và NaN với pandas. API Rust `spearman_rank_corr` cần `rank` và `propagate_nans`. [Polars Rust API](https://docs.pola.rs/api/rust/dev/polars_lazy/dsl/functions/fn.spearman_rank_corr.html)
- `kendall`: dùng helper Rust tính tau-b theo từng cặp bằng sắp xếp và cây Fenwick để đếm cặp nghịch thế, có xử lý ties và độ phức tạp O(n log n) mỗi cặp cột. Đối chiếu hệ số với SciPy `kendalltau(variant="b")` trên cùng các quan sát đã lọc. [SciPy Kendall tau](https://docs.scipy.org/doc/scipy/reference/generated/scipy.stats.kendalltau.html)

Đối chiếu output MCP của cả ba method với `pandas.DataFrame.corr` trong môi trường test đã pin pandas và SciPy. Fixture bao gồm ties, null/NaN lệch hàng giữa hai cột, cột hằng, cặp thiếu quan sát, giá trị đường chéo và quy tắc bỏ hệ số không xác định. [Pandas DataFrame.corr](https://pandas.pydata.org/docs/reference/api/pandas.DataFrame.corr.html)

### File persistence

`tempfile` giúp tạo/persist file tạm, không giải quyết ownership, stale revision hoặc conflict. Temp file phải cùng filesystem với đích; kiểm tra metadata/permission, replace, flush/fsync và parent-directory durability trên từng OS theo contract. Fingerprint không loại bỏ race với writer bên ngoài sau lần kiểm tra cuối. [API NamedTempFile](https://docs.rs/tempfile/latest/tempfile/struct.NamedTempFile.html)

### Binary và native dependencies

Không mặc định mọi dependency đều thuần Rust hoặc có thể cross-compile không cần linker/toolchain phụ trợ. Polars/compression, TLS crypto backend và Excel ZIP có dependency bắc cầu; kiểm tra dependency tree và build thực tế trên từng target trước khi quảng bá binary. Bản đầu ưu tiên build trên runner đúng OS/architecture.

## 6. Testing và benchmark tools

| Công cụ/package | Vai trò | Thời điểm |
| --- | --- | --- |
| Rust test harness + `#[tokio::test]` | Unit/integration, async lifecycle, history, save/conflict và MCP | Từ phase 1, thêm cùng implementation |
| `tempfile` | Thư mục/file riêng cho test, không ghi vào input thực | Từ phase 1; tái dùng dependency runtime |
| [`proptest`](https://docs.rs/proptest/latest/proptest/) | Sinh chuỗi mutation/undo/redo và trường CSV biên, thu nhỏ ca lỗi | Dev dependency khi triển khai property tests có giá trị |
| [`criterion`](https://docs.rs/criterion/latest/criterion/) | Microbenchmark engine nếu cần phân tích bottleneck | Tùy chọn; đặt target dưới `benches/`, khai báo `[[bench]]` với `harness = false` |
| Python harness | Fixture generator, chạy process/MCP và differential assertions | Phase 0–1; pandas baseline và prototype Python Polars tách môi trường, ghi version/lock |
| Python stdlib `subprocess`, `time.perf_counter` + OS resource measurement | Đo startup, end-to-end và peak RSS | Theo policy benchmark ở plan; harness phải ghi nguồn số liệu, đơn vị RSS và bảo đảm lấy process con đúng |
| `pytest`, `pandas`, Python `polars` | Correctness oracle/harness và hai baseline tương đương chức năng | Chỉ môi trường benchmark/test Python, không là dependency của executable Rust |

Criterion không thay đo startup hoặc peak RSS của process. Cả ba cấu hình tương đương chức năng dùng cùng chính sách kiểm tra conflict, BLAKE3, ngân sách đọc/ghi logic và durability theo [plan benchmark](csv-rust-migration-plan.md#4-benchmark-trước-khi-quyết-định-port-toàn-bộ). End-to-end phải chờ save hoàn tất. Báo riêng thời gian xử lý dữ liệu và thời gian ghi/kiểm tra conflict, đồng thời giữ số đo tổng thể. `benchmarks/` chứa script/harness và metadata; `benches/` chỉ tạo nếu dùng Cargo/Criterion benchmark.

## 7. Toolchain và quy tắc dependency

- Dùng Rust stable; chốt toolchain đủ mới cho MSRV của tổ hợp crate thực tế ở phase 1. Pin version trong `rust-toolchain.toml`, ghi `rust-version` trong Cargo manifest và commit `Cargo.lock` cho executable.
- `Cargo.toml` là nguồn dependency, version ranges và feature flags; lockfile giữ resolution đã kiểm chứng. Tài liệu này ghi lựa chọn và lý do, không phải lockfile.
- Kiểm tra riêng version `schemars`/`axum` mà rmcp dùng để tránh hai bộ type không tương thích. Không thêm trực tiếp Arrow/Parquet/Rayon chỉ vì Polars dùng chúng nếu code chưa gọi API riêng.
- Bắt đầu với feature set nhỏ; kiểm tra `default-features = false` thực sự build được, không copy manifest chưa kiểm chứng. Chọn TLS backend theo version reqwest/rmcp đã pin; tên flag TLS có thể thay đổi giữa các phiên bản.
- Không thêm database, ORM, Redis, script runtime hoặc plugin loading vào phạm vi ban đầu. History vẫn dùng file/checkpoint theo plan; nhóm tool mới có quyết định dependency riêng khi được triển khai.

Các lệnh dự kiến sau khi có Cargo package và lockfile; đây chưa phải kết quả kiểm tra đã chạy:

```sh
cargo fmt --all -- --check
cargo check --locked --all-targets
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --locked --release
cargo tree -e features
cargo tree -d
```

Khi có cấu hình HTTP tùy chọn, bổ sung CI matrix cho stdio-only và stdio + HTTP bằng tên Cargo feature của project đã chốt. Không giả định feature crate rmcp là feature được expose trực tiếp của project. [Cargo tree và feature graph](https://doc.rust-lang.org/cargo/commands/cargo-tree.html)

## 8. Checklist chốt stack ở phase 1

- [x] Tạo manifest tối thiểu cho stdio + CSV và resolve phiên bản tương thích trên toolchain đã chọn. → `Cargo.toml`, `rust-toolchain.toml`; xem §9.
- [ ] Ghi versions thực tế, feature flags, MSRV và commit lockfile; chạy smoke test MCP initialize + load/filter/save. **Versions đã ghi ở §9; smoke test MCP initialize đã có (`tests/mcp_transports.rs`); load/filter/save chưa có.**
- [ ] Kiểm tra JSON Schema sinh ra giữ contract cũ, đặc biệt optional/default/null và error mapping. **Schema của `health_check`/`get_server_info` đã sinh qua `schemars`; các tool CSV chưa.**
- [ ] Kiểm tra owner/coordinator dùng chung và history/auto-save path bằng behavioral tests. **Coordinator đã có test; history/auto-save chưa implement.**
- [x] Ghi build time, binary size và native toolchain cần cho target đầu tiên; sau đó bổ sung target khác ở phase phát hành. → §9.
- [ ] Cập nhật tài liệu này nếu package hoặc lựa chọn checkpoint/parser thay đổi; ghi quyết định vào `docs/decisions/` khi có tradeoff đáng lưu.

## 9. Kết quả chốt stack thực tế (Phase 1)

Đo trên macOS 27.2, Apple M5 10-core, 24 GB RAM, rustc 1.99.1 (Homebrew).

| Package | Version đã resolve |
| --- | --- |
| `rmcp` | 3.11.0 |
| `polars` | 0.55.2 |
| `tokio` | 1.54.1 |
| `schemars` | 1.2.3 |
| `clap` | 4.6.10 |
| `thiserror` | 2.0.21 |
| `blake3` | 1.8.7 |
| `tempfile` | 3.27.0 |

Feature flags đã bật và build thành công:

- `rmcp`: `server`, `macros`, `schemars`, `transport-io` (tắt default).
- `polars`: `lazy`, `csv`, `fmt` (tắt default).
- `tokio`: `rt-multi-thread`, `macros`, `sync`, `time`, `io-std`, `io-util`, `fs`, `signal`.

Số liệu build:

| Chỉ số | Giá trị |
| --- | --- |
| Build lần đầu (dev, cold) | ~2 phút (bao gồm toàn bộ dependency Polars) |
| Build incremental (dev) | 2.9 s |
| Build release (cold) | 2m 46s |
| Binary size (debug) | 9.2 MB → tăng khi thêm Polars lazy |
| Binary size (release) | 4.4 MB (chỉ khung) → **59 MB** (đủ tool CSV + Polars lazy engine) |
| Test | 59/59 pass (46 unit + 8 CSV flow + 5 MCP transport) |
| `cargo clippy -D warnings` | sạch |
| `cargo fmt --check` | sạch |

Feature flags Polars bật thêm khi implement tool CSV: `strings`, `temporal`, `is_in`, `regex`. `strings` cần `temporal` đi kèm vì `polars-expr` phụ thuộc `polars-time`; `contains_literal` cần `regex`.

**Binary release 59 MB** là điểm cần theo dõi: Polars lazy engine kéo theo nhiều crate. Phase 4 cần đánh giá `strip`, LTO và feature tối thiểu trước khi phát hành.

Smoke test MCP end-to-end (`tests/mcp_transports.rs`) xác nhận:

| Kiểm tra | Kết quả |
| --- | --- |
| `initialize` trả `serverInfo` | `CSV Editor 0.1.0` (không phải `rmcp`) |
| `tools/list` | `health_check`, `get_server_info` |
| `tools/call` trả `structuredContent` | Có, kèm text block tương thích |
| stdout chỉ chứa protocol | Đúng; log ra stderr |
| Env `CSV_MAX_SESSIONS`/`CSV_SESSION_TIMEOUT` | Áp dụng thật vào phản hồi tool |

Ghi chú:

- **Không có `rustup`** trên máy này; toolchain do Homebrew cài. `rust-toolchain.toml` vẫn ghi channel `1.99.1` để CI và máy khác tái lập được.
- `polars` kéo theo `polars-parquet`, `polars-io`, `polars-lazy` dù chưa bật feature `parquet`; đây là dependency bắc cầu, cần kiểm tra lại khi chốt release build.
- MSRV ghi trong manifest là `1.88`; chưa kiểm chứng bằng toolchain 1.88 thật. `rust_xlsxwriter` 0.105.0 yêu cầu Rust 1.88.
