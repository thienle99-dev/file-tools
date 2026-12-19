# Cài đặt, cấu hình client, chuyển đổi và rollback

Tài liệu này gom phần phát hành của Phase 4: cài binary, nối MCP client, chuyển từ
Python `csv-editor` sang bản Rust, và đường quay lại Python nếu cần.

Tham chiếu: [README](../../README.md) · [Compatibility matrix](../contracts/compatibility-matrix.md) ·
[Behavior contract](../contracts/behavior-contract.md) · [Tool catalog](../tool-catalog.md).

## 1. Cài đặt

### Binary phát hành

Tải binary cho OS/architecture của bạn từ release, đặt vào `PATH`, rồi kiểm tra:

```sh
file-tools --help
```

### Build từ source

```sh
# Rust 1.99.1 được pin trong rust-toolchain.toml
cargo build --release
./target/release/file-tools --help
```

## 2. Cấu hình client

Server chạy qua stdio cho client cục bộ:

```sh
file-tools --transport stdio --log-level info
```

Ví dụ cấu hình cho Codex, Claude Code, Grok Build và OpenCode nằm trong
[README § Connect an MCP client](../../README.md#connect-an-mcp-client).

### Runtime configuration

Đọc một lần lúc khởi động; giá trị sai làm server thoát trước khi nhận kết nối.

| Biến | Mặc định | Ý nghĩa |
| --- | --- | --- |
| `CSV_MAX_FILE_SIZE` | `1024` MiB | Kích thước CSV đầu vào tối đa |
| `CSV_SESSION_TIMEOUT` | `60` phút | Thời gian idle của session |
| `CSV_MAX_SESSIONS` | `100` | Số session đồng thời |
| `FILE_ALLOWED_ROOTS` | thư mục làm việc | Các root mà tool filesystem được phép chạm |

### Phạm vi HTTP

`--transport http` là Streamable HTTP **chỉ cho người dùng cục bộ**: server chỉ bind
loopback (`127.0.0.1`, `::1`, `localhost`), kiểm tra `Origin`/`Host`, và tắt êm khi
nhận Ctrl-C. Không dùng cho mạng công khai; nếu cần truy cập từ xa, đặt sau một
reverse proxy có xác thực riêng.

## 3. Chuyển từ Python `csv-editor`

### Tên tool

Public contract giữ nguyên tên tool và schema; xem
[compatibility matrix](../contracts/compatibility-matrix.md) cho từng nhóm và
[tool catalog](../tool-catalog.md) cho danh sách đầy đủ. Client đã cấu hình cho
bản Python chỉ cần đổi lệnh khởi động sang binary Rust.

### Khác biệt có chủ đích

Ghi trong [matrix § 11](../contracts/compatibility-matrix.md#11-khác-biệt-có-chủ-đích-cần-ghi-trong-hướng-dẫn-migrate).
Điểm cần biết trước khi chuyển:

- **Auto-save mặc định tắt.** Không có chiến lược `overwrite` ngầm; phải bật tường
  minh qua `configure_auto_save`. Trước khi bật, mọi thay đổi chỉ nằm trong session.
- **Audit tách khỏi revision.** Analytics/validation/export ghi một entry audit
  riêng, không tạo revision, không cắt redo, không auto-save.
- **Envelope output** là JSON phẳng `{"success": true, ...}`; lỗi có `code` ổn định.
- **Hủy yêu cầu**: hủy trước commit trả `cancelled` và session không đổi; hủy sau
  commit không rollback.

### Kiểm tra sau khi chuyển

1. `health_check` trả `serverInfo` name "CSV Editor".
2. `tools/list` khớp [tool catalog](../tool-catalog.md).
3. Chạy lại một luồng thật: `load_csv` → sửa → `export_csv` → so file kết quả.

## 4. Rollback sang Python

Bản Rust không ghi định dạng riêng vào file dữ liệu: CSV/Excel/JSON/XML/PBIX vẫn là
định dạng gốc. Vì vậy rollback chỉ là đổi lệnh khởi động:

1. Giữ checkout Python `csv-editor` (hoặc cài lại từ nguồn cũ) ở một thư mục riêng.
2. Trỏ cấu hình MCP client về lệnh Python cũ.
3. Khởi động lại client và chạy `health_check` để xác nhận server Python trả lời.

Lưu ý khi rollback:

- **Checkpoint nội bộ** (`.csv_checkpoints/`) là artifact của bản Rust; bản Python
  không đọc. Xoá thư mục này nếu muốn dọn sạch, không ảnh hưởng file dữ liệu.
- **Auto-save**: nếu đã bật auto-save ở bản Rust, file trên đĩa đã được ghi theo
  revision mới nhất. Bản Python sẽ đọc đúng file đó; không cần chuyển đổi.
- **Session** không tồn tại qua restart ở cả hai bản; rollback bắt đầu bằng `load_csv`.

## 5. Gỡ cài đặt

Xoá binary khỏi `PATH`, xoá entry cấu hình MCP client, và (tuỳ chọn) xoá
`.csv_checkpoints/` trong thư mục làm việc. Không có service hay registry entry nào
được cài.
