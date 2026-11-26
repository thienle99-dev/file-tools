# Cấu trúc project

Tham chiếu: [Mục lục](README.md) · [Plan tổng thể](csv-rust-migration-plan.md).

Đây là cấu trúc đích theo nhóm chức năng trong một Cargo package. Mỗi nhóm có adapter và service riêng; CSV được triển khai trước. Hiện chỉ có tài liệu Markdown; tạo source, test và cấu hình khi bắt đầu phase tương ứng. Tách crate khi có nhu cầu thực tế.

## Cây thư mục đích

```text
file-tools/
├── Cargo.toml                  # Dependency, feature flags và binary
├── Cargo.lock                  # Commit lockfile cho executable
├── rust-toolchain.toml         # Toolchain đã chốt cùng dependency ở phase 1
├── README.md                   # Cài đặt và cách chạy sau khi có prototype
├── CHANGELOG.md                # Lịch sử thay đổi đã thực hiện
├── src/
│   ├── main.rs                 # CLI, runtime, cấu hình và khởi tạo dependency
│   ├── lib.rs                  # Export module cho binary và integration tests
│   ├── config.rs               # Cấu hình server và cấu hình từng nhóm chức năng
│   ├── error.rs                # Lỗi chung; lỗi riêng đặt trong feature khi cần
│   ├── server.rs               # Tổng hợp đăng ký MCP từ các feature, chọn transport
│   ├── features/
│   │   ├── mod.rs
│   │   ├── csv/
│   │   │   ├── mod.rs          # Biên module và đăng ký tools/resources/prompts CSV
│   │   │   ├── tools/          # DTO/schema và adapter MCP theo nhóm tool CSV
│   │   │   │   ├── mod.rs
│   │   │   │   ├── io.rs
│   │   │   │   ├── transformations.rs
│   │   │   │   ├── analytics.rs
│   │   │   │   ├── validation.rs
│   │   │   │   ├── history.rs
│   │   │   │   └── autosave.rs
│   │   │   ├── service.rs      # Use case CSV: mutation → history → auto-save
│   │   │   ├── session/
│   │   │   │   ├── mod.rs
│   │   │   │   ├── manager.rs  # Registry, TTL, quota và khóa từng session CSV
│   │   │   │   └── state.rs    # DataFrame, revision và trạng thái chưa lưu
│   │   │   ├── engine/         # Polars và quy tắc dữ liệu CSV
│   │   │   │   ├── mod.rs
│   │   │   │   ├── transformations.rs
│   │   │   │   ├── expressions.rs
│   │   │   │   ├── analytics.rs
│   │   │   │   └── validation.rs
│   │   │   ├── history/
│   │   │   │   ├── mod.rs
│   │   │   │   ├── operation.rs
│   │   │   │   └── storage.rs
│   │   │   ├── autosave/
│   │   │   │   ├── mod.rs
│   │   │   │   └── scheduler.rs
│   │   │   └── io/             # Parser/serializer và URL riêng của feature CSV
│   │   │       ├── mod.rs
│   │   │       ├── csv.rs
│   │   │       ├── url.rs
│   │   │       └── export.rs   # TSV/JSON/Excel/Parquet theo contract CSV hiện có
│   │   ├── json/               # Ví dụ mở rộng; chỉ tạo khi triển khai feature này
│   │   └── filesystem/         # Ví dụ mở rộng; chỉ tạo khi triển khai feature này
│   └── shared/
│       ├── mod.rs
│       └── file_io/            # Một bộ điều phối ghi dùng chung toàn server
│           ├── mod.rs
│           ├── write_coordinator.rs # Quyền ghi theo đích, identity và fingerprint
│           └── atomic_write.rs # Temp file, replace và yêu cầu durability
├── tests/                      # Integration/differential tests; unit test gần module
│   ├── common/
│   │   └── mod.rs              # Harness và assertions dùng chung
│   ├── fixtures/
│   │   └── csv/                # CSV mẫu và expected output nhỏ, có thể commit
│   ├── csv_compatibility.rs
│   ├── csv_history.rs
│   ├── file_conflicts.rs       # Hợp đồng bộ điều phối chung, kể cả owner khác feature
│   └── mcp_transports.rs       # Đăng ký tool và protocol trên stdio/HTTP
├── benchmarks/                 # Harness và script, không phải Cargo bench target mặc định
│   ├── generate_fixtures.py
│   ├── run.py                  # Orchestrate engine/process/MCP, lưu metadata
│   └── python/                # Prototype pandas/Polars và patch baseline riêng
├── docs/
│   ├── README.md
│   ├── csv-rust-migration-plan.md
│   ├── project-structure.md
│   ├── technical-stack.md      # Packages, toolchain và mapping implementation
│   ├── phases/
│   │   ├── phase-0-contract-baseline.md
│   │   ├── phase-1-prototype.md
│   │   ├── phase-2-engine-persistence.md
│   │   ├── phase-3-mcp-parity.md
│   │   └── phase-4-release.md
│   ├── contracts/             # Tạo ở phase 0 khi có contract và compatibility matrix
│   ├── benchmarks/            # Báo cáo, metadata và cách tái lập; không chứa data lớn
│   └── decisions/             # Quyết định tiếp tục/dừng, storage và tradeoff
└── .github/
    └── workflows/
        └── ci.yml             # Format, lint, tests và release build theo phase
```

## Ranh giới trách nhiệm

- `main.rs` dựng dependency và truyền cùng một bộ điều phối ghi file cho các feature. `server.rs` tổng hợp đăng ký tools/resources/prompts từ từng feature và thực thi giới hạn HTTP local; không chứa nghiệp vụ CSV hoặc service toàn cục cho mọi tool.
- `features/csv/tools/` sở hữu schema, validate input, format output và mapping lỗi MCP của CSV. `features/csv/mod.rs` cung cấp điểm đăng ký của nhóm này. Tên tool và schema CSV hiện tại được giữ theo compatibility matrix; không tự thêm prefix khi tổ chức lại source.
- `features/csv/service.rs` điều phối use case CSV. Service công bố DataFrame và history cùng revision tại điểm commit đã định nghĩa trong plan, rồi xử lý auto-save. Analytics thay bảng đi qua mutation path. Analytics chỉ đọc có thể ghi audit riêng theo contract. Read và export cũng qua service để lấy revision nhất quán.
- `features/csv/session/`, `history/` và `autosave/` thuộc riêng CSV. `engine/` xử lý Polars; không tự cập nhật registry, history hoặc auto-save. Parser, serializer và các định dạng export của CSV nằm trong `features/csv/io/`.
- `shared/file_io/` chứa cơ chế ghi dùng chung, không phụ thuộc Polars, CSV session hoặc MCP. Owner của quyền ghi là định danh phân biệt được feature và session/request; không giả định mọi feature đều có session. Mọi feature ghi cùng đường dẫn phải dùng cùng instance coordinator do `main.rs` tạo.
- `shared/file_io/write_coordinator.rs` kiểm soát quyền ghi và phát hiện conflict theo chính sách trong plan. `atomic_write.rs` ghi/replace file trong phạm vi quyền ghi đó. Save, export và auto-save đều đi qua coordinator; lưu checkpoint/backup phải tuân thủ cùng quy tắc ownership nếu ghi vào đường dẫn dùng chung.
- `error.rs` chỉ chứa lỗi thật sự dùng chung, ví dụ file conflict; lỗi riêng CSV nằm trong feature khi phát sinh. Feature adapter map lỗi thành MCP output/error.

Hướng phụ thuộc: `main → server → features/<nhóm>/tools → features/<nhóm>/service → module nội bộ và shared/file_io`. `shared/` không import `features/`; các feature không truy cập module nội bộ của nhau. Đây là quy tắc review trong một package, chưa phải ranh giới được Cargo cưỡng chế.

Scheduler CSV gửi yêu cầu lưu tới service CSV qua kênh được quản lý theo vòng đời session. Close, TTL, eviction và shutdown dùng cùng luồng đóng ở service. Chuyển session sang trạng thái đang đóng, ngừng nhận việc mới, dừng scheduler và chờ các tác vụ ghi đã bắt đầu kết thúc trước khi giải phóng quyền ghi đích. Chờ ngoài khóa trạng thái mà tác vụ ghi cần để hoàn tất.

Tác vụ ghi giữ quyền ghi theo lần ghi đến khi hoàn thành replace hoặc dọn file tạm. Hủy request chỉ hủy việc chờ phản hồi nếu tác vụ đã bắt đầu. Tác vụ vẫn được theo dõi để cập nhật kết quả và hoàn tất luồng đóng. Thao tác trên đích chỉnh sửa hoặc auto-save dùng quyền của session. Export một lần sang đích khác giữ quyền trong phạm vi tác vụ ghi.

## Thêm tool hoặc nhóm chức năng

1. Với tool CSV: thêm schema/adapter trong `features/csv/tools/`, nghiệp vụ trong service/engine phù hợp, đăng ký qua feature CSV và bổ sung contract cùng test. Tiếp tục dùng mutation/history/auto-save path chung của CSV.
2. Với nhóm mới: khi có yêu cầu triển khai, tạo `features/<nhóm>/` với `mod.rs`, adapter và service riêng theo nhu cầu; khai báo module và kết nối đăng ký vào server hiện có. Không sao chép session/history/auto-save của CSV nếu nhóm mới chưa cần các cơ chế này.
3. Giữ tên tool CSV hiện tại và chọn tên phân biệt cho tool mới. Server đăng ký từng tool qua một điểm kiểm tra chung trước khi chèn vào router, kể cả khi các tool thuộc cùng feature. Khi phát hiện trùng, dừng khởi động và báo tên tool cùng feature của hai đăng ký. Test dùng hai đăng ký trùng tên và xác nhận router không thay thế route đã có.
4. Với thao tác ghi file: nhận cùng coordinator từ composition root, dùng owner riêng và tuân thủ conflict/atomic-write contract. Kiểm tra hai owner thuộc các feature khác nhau cùng yêu cầu ghi một đích; không tạo coordinator riêng cho từng feature.
5. Chỉ đưa parser, lịch sử hoặc abstraction khác vào `shared/` khi feature thứ hai có nhu cầu tương đương đã được xác minh. Không đưa nghiệp vụ CSV vào shared chỉ để dự phòng mở rộng.

`json/` và `filesystem/` trong cây là ví dụ mở rộng, chưa thuộc phạm vi port hoặc tiêu chí hoàn thành hiện tại. Export JSON/Excel hiện có vẫn thuộc CSV; không đồng nghĩa đã triển khai feature JSON/Excel độc lập.

## Lộ trình tạo module

| Phase | Phạm vi cấu trúc |
| --- | --- |
| 0 | Contract, fixtures, harness và patch Python baseline; chưa cần Cargo package |
| 1 | Một Cargo package, stdio, `features/csv/` với service/session/engine cơ bản, history tối thiểu và auto-save after-operation; `shared/file_io/` dùng chung; tạo test tương ứng |
| 2 | Hoàn thiện expressions, persistence, recovery, scheduler, URL và export formats bên trong feature CSV |
| 3 | Hoàn thiện analytics/validation, đăng ký CSV tools/resources/prompts và HTTP qua server tổng hợp |
| 4 | Hoàn thiện CI, đóng gói, hướng dẫn dùng, benchmark cuối và release notes |

Các file trên là bản đồ trách nhiệm, không yêu cầu tạo sẵn file rỗng. Dữ liệu benchmark lớn, kết quả chạy tạm, checkpoint và backup cần có đường dẫn runtime riêng và được loại khỏi Git khi triển khai.
