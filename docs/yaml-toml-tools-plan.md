# Kế hoạch thêm YAML/TOML tools

Trạng thái: đã triển khai (2026-12-22). Nhóm `yaml_toml` gồm `read_yaml`, `patch_yaml`, `read_toml`, `patch_toml`, dùng `yaml-edit` 0.3 và `toml_edit` 0.25 với cú pháp path chung dot + index.

## Tóm tắt

Thêm YAML và TOML vào nhóm `structured` hiện có. Người dùng có thể đọc nội dung, truy vấn theo đường dẫn và preview hoặc áp dụng chỉnh sửa. Bản đầu tập trung vào chỉnh sửa giá trị và giữ nguyên comment/định dạng khi thư viện hỗ trợ.

## Thay đổi

- Thêm module và MCP tools cho YAML/TOML, đăng ký qua `structured` như JSON/XML.
- Cung cấp đọc file, truy vấn theo đường dẫn key/index, và chỉnh sửa với các thao tác `set`, `remove`, `insert`. Dùng một cú pháp đường dẫn thống nhất giữa hai định dạng.
- Mặc định chỉnh sửa ở chế độ preview; chỉ ghi khi `dry_run: false`. Ghi qua `WriteCoordinator` và atomic write hiện có.
- Dùng `toml_edit` cho TOML, vốn hỗ trợ giữ comment và điều khiển formatting; dùng `yaml_edit` cho YAML với round-trip giữ comment, whitespace và formatting. Xác minh API và khả năng tương thích toolchain trước khi chốt dependency.
- Trả lỗi rõ cho cú pháp không hợp lệ, đường dẫn không tồn tại, thao tác không hợp lệ và vượt giới hạn đọc. Không chuyển YAML/TOML sang JSON rồi serialize lại để ghi file.

## Kiểm thử và nghiệm thu

- Kiểm tra đọc/query với object lồng nhau, array/index, key thiếu và file rỗng.
- Kiểm tra `set`/`remove`/`insert` ở preview và apply; preview không đổi file, apply dùng atomic write.
- Round-trip xác nhận comment, thứ tự key, whitespace/format và line ending ngoài vùng sửa được giữ tối đa theo khả năng parser.
- Kiểm tra cú pháp lỗi, đường dẫn sai, kiểu dữ liệu không tương thích, file vượt giới hạn và conflict ghi.
- Cập nhật tool catalog và tài liệu; xác nhận tool JSON/XML hiện tại không đổi schema.

## Giả định

- Feature chỉ xử lý YAML/TOML, không bao gồm validation theo JSON Schema, chuyển đổi định dạng hay tự sửa cấu hình.
- `dry_run` mặc định là `true`; YAML/TOML giữ comment và formatting trong phạm vi thư viện hỗ trợ.
- Mỗi lần chỉnh sửa là một thao tác nguyên tử trên một file.
