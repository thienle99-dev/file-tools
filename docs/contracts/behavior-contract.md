# Behavior contract — auto-save, undo/redo, file conflict, công thức, HTTP

Trạng thái: contract đề xuất cho Phase 0, cần review trước khi dùng làm oracle cho fixture.  
Tham chiếu: [Plan](../csv-rust-migration-plan.md) · [Compatibility matrix](compatibility-matrix.md) · [Known bugs](known-bugs.md) · [Technical stack](../technical-stack.md).

## 0. Nguyên tắc

1. Contract này **thay thế** hành vi sai trong [known bugs](known-bugs.md). Fixture correctness lấy contract này làm expected output, không lấy source Python hiện tại.
2. Mọi hành vi dưới đây phải kiểm chứng được bằng fixture có expected output tường minh.
3. Khi contract khác source Python, ghi vào mục "khác biệt có chủ đích" của compatibility matrix và hướng dẫn migrate.

## 1. Phân loại thao tác

| Class | Định nghĩa | Tạo revision | Cắt redo | Auto-save | Ghi file |
| --- | --- | --- | --- | --- | --- |
| **D** — data mutation | Thay đổi nội dung bảng | Có | Có | Có (nếu bật) | Không (trừ load) |
| **A** — audit | Chỉ đọc, ghi nhật ký | Không | Không | Không | Không |
| **U** — undo/redo | Điều hướng lịch sử | Không tạo revision mới | Có (mutation mới) | Có (nếu bật) | Không |
| **F** — file | Ghi/xoá file | Không | Không | Không | Có |

Danh sách tool theo class nằm ở [compatibility matrix §10](compatibility-matrix.md#10-bảng-phân-loại-đích).

## 2. Revision và history

### 2.1 Định nghĩa revision

- Mỗi thao tác **D** thành công tạo đúng **một** revision mới.
- Revision gồm: `revision_id`, `parent_id`, `operation` (loại + tham số đã chuẩn hoá), `timestamp`, `shape`, `content_ref` (con trỏ tới checkpoint hoặc operation log).
- Revision là đơn vị undo/redo. Không có revision cho **A**, **F**, **U**.

### 2.2 Điểm commit

Thứ tự bắt buộc khi history bền vững:

1. Chuẩn bị bảng mới và history entry của revision mới.
2. Ghi checkpoint/log cần thiết và đồng bộ (`fsync`) chúng.
3. Replace **manifest revision** có version — đây là **điểm commit bền vững**.
4. Công bố revision mới trong session (đổi `df` hiện tại, cập nhật con trỏ history).
5. Trả kết quả cho client.
6. Chạy auto-save nếu bật.

Nếu lỗi ở bước 2–3: giữ revision cũ, dọn artifact chưa được tham chiếu, trả lỗi, **không** đổi `df`.

Nếu manifest đã replace nhưng bước đồng bộ cuối báo lỗi: trả trạng thái `durability_unknown`, chặn mutation tiếp theo cho tới khi kiểm tra lại manifest. Client **không** tự chạy lại mutation.

Với history chỉ trong RAM: cập nhật `df` và history cùng lúc dưới khoá session, không có manifest.

### 2.3 Undo

- `undo` khôi phục **đúng một** revision: trạng thái sau revision `N-1`.
- Undo giữa hai checkpoint và qua ranh giới checkpoint đều phải đúng.
- Undo khi không còn revision: trả `success: false`, `error: "no_operations_to_undo"`, không đổi `df`.
- Undo **không** tạo revision mới; nó di chuyển con trỏ hiện tại.
- Undo đẩy revision vừa bỏ vào nhánh redo.

### 2.4 Redo

- `redo` khôi phục **đúng một** revision: trạng thái sau revision `N+1`.
- Redo khi nhánh redo rỗng: trả `success: false`, `error: "no_operations_to_redo"`, không đổi `df`.
- Redo không tạo revision mới.

### 2.5 Mutation mới sau undo

- Mutation **D** mới khi đang ở giữa lịch sử phải **xoá toàn bộ** nhánh redo.
- **A**, **F**, **U** không được xoá nhánh redo.

### 2.6 Retention

- Giới hạn history theo số revision và/hoặc tổng dung lượng.
- Khi vượt giới hạn, bỏ revision cũ nhất **chỉ khi** không còn được tham chiếu bởi nhánh redo, checkpoint đang dùng, hoặc manifest.
- Dọn checkpoint không còn tham chiếu sau khi bỏ revision.
- Không bao giờ làm mất trạng thái còn được tham chiếu.

### 2.7 Restore

- `restore_to_operation` đưa session về trạng thái **sau** revision đích.
- Restore là thao tác **U**: không tạo revision, **không** xoá nhánh redo trừ khi contract chốt khác. Đề xuất: giữ nhánh redo, đặt con trỏ tại revision đích.
- Nếu revision đích không còn trong retention: trả lỗi rõ ràng, không đổi `df`.

## 3. Auto-save

### 3.1 Mặc định

- Session mới: **auto-save tắt**.
- Bật auto-save phải tường minh qua `configure_auto_save`.
- Chiến lược `overwrite` phải được chọn tường minh; không bao giờ là mặc định ngầm.

### 3.2 Thời điểm

- Auto-save chạy **sau** khi revision đã commit (bước 6 ở §2.2).
- Auto-save gắn với `revision_id` cụ thể. Bản lưu cũ không được ghi đè revision mới hơn.
- Undo/redo cũng kích hoạt auto-save nếu bật, vì chúng đổi trạng thái hiện tại.

### 3.3 Lỗi lưu

- Nếu lưu thất bại sau khi mutation đã commit, phản hồi phải nêu: mutation đã commit, `revision_id` đang dirty, lỗi lưu cụ thể.
- Retry chỉ **save** revision đã commit còn phù hợp (hoặc revision hiện tại theo chính sách), **không** chạy lại mutation.
- Recovery sau restart chỉ phục hồi revision đã commit; nhận diện file export/auto-save chưa phản ánh revision đó.

### 3.4 Chế độ

| Mode | Hành vi |
| --- | --- |
| `disabled` | Không tự lưu |
| `after_operation` | Lưu sau mỗi revision D/U |
| `periodic` | Lưu theo `interval_seconds` |
| `hybrid` | Cả hai |

### 3.5 Chiến lược đích

| Strategy | Đích | Ghi chú |
| --- | --- | --- |
| `overwrite` | File nguồn của session | Phải bật tường minh; đi qua write coordinator |
| `backup` | `backup_dir/backup_<session>_<ts>.<ext>` | Dọn theo `max_backups` |
| `versioned` | `backup_dir/version_<session>_v<NNNN>.<ext>` | Số version tăng đơn điệu |
| `custom` | `custom_path` | Phải bật tường minh |

Mọi strategy đi qua `shared/file_io/` với owner của session.

## 4. File conflict và write coordinator

### 4.1 Owner

- Mỗi file đích trong process chỉ có **một** owner được quyền ghi.
- Owner là định danh phân biệt được feature và session/request.
- Với CSV: mỗi session có owner riêng cho đích chỉnh sửa/auto-save của nó.
- Owner thứ hai yêu cầu cùng đích nhận lỗi `file_conflict`.

### 4.2 Chuẩn hoá đích

- Chuẩn hoá đường dẫn; xét symlink/hard link với file đã tồn tại.
- File chưa tồn tại: chuẩn hoá thư mục cha và tên file.

### 4.3 Vòng đời quyền

| Tình huống | Giữ quyền đến khi |
| --- | --- |
| Đích chỉnh sửa/auto-save gắn với session | Đóng session hoặc chuyển đích |
| Export một lần sang đích khác | Tác vụ ghi kết thúc |
| Export vào đích đã gắn với chính session | Dùng quyền hiện tại |
| Mọi lượt ghi | Replace hoặc dọn file tạm xong, kể cả khi client huỷ request |

- Close, TTL, eviction, shutdown dùng **cùng** luồng đóng: dừng nhận việc mới → dừng scheduler → chờ tác vụ ghi đang chạy → giải phóng quyền.
- Huỷ request chỉ huỷ việc chờ phản hồi nếu tác vụ đã bắt đầu; tác vụ vẫn được theo dõi để cập nhật kết quả và hoàn tất luồng đóng.

### 4.4 Fingerprint

- Khi load hoặc nhận đích ghi: lưu fingerprint nội dung/identity (hoặc trạng thái "chưa tồn tại").
- Trước khi replace: kiểm tra lại fingerprint.
- Nếu file bị sửa/xoá/thay thế bên ngoài: trả `file_conflict`, giữ dữ liệu session, **không** ghi đè.
- Với `overwrite`: kiểm tra nằm trong phần thao tác ghi được tuần tự hoá.
- Cập nhật fingerprint sau mỗi save thành công.
- Thuật toán: BLAKE3, hash theo chunk.

### 4.5 Giới hạn đã biết

- Fingerprint **không** chống được process ngoài sửa file đúng khoảng giữa kiểm tra và replace.
- Bản đầu chỉ cam kết: ngăn ghi đè giữa các session trong cùng process; phát hiện thay đổi ngoài **trước** kiểm tra.
- Không hỗ trợ nhiều server cùng ghi một file. Tài liệu triển khai phải nêu giới hạn này.

### 4.6 Atomic write

- Ghi file tạm **cùng filesystem** với đích.
- Replace bằng rename/persist.
- Chốt yêu cầu `flush`/`fsync` cho file và thư mục cha theo từng OS.
- Lỗi conflict không được thay đổi file hoặc xoá dữ liệu chưa lưu trong session.

## 5. Công thức cột

### 5.1 Nguyên tắc

- Công thức là **ngôn ngữ biểu thức riêng** của CSV feature, có grammar và test.
- Polars là engine đánh giá biểu thức đã parse.
- **Không** thực thi mã tuỳ ý. Không dùng `df.eval`, không dùng script engine.

Grammar đầy đủ, danh sách hàm và mã lỗi: [Grammar công thức](formula-grammar.md).

### 5.2 Tập biểu thức hỗ trợ (đề xuất chốt)

| Nhóm | Ví dụ | Ghi chú |
| --- | --- | --- |
| Số học | `a + b`, `a * 2`, `(a - b) / c` | Ưu tiên chuẩn |
| So sánh | `a > 1`, `a == b`, `a != b` | Trả boolean |
| Logic | `a > 1 and b < 2`, `not c` | `and`/`or`/`not` |
| Điều kiện | `if(a > 1, "high", "low")` | Hàm, **không** dùng `IfExp` Python |
| Hàm số | `abs(a)`, `round(a, 2)`, `min(a, b)`, `max(a, b)` | Danh sách đóng |
| Hàm chuỗi | `upper(s)`, `lower(s)`, `len(s)`, `trim(s)` | Chỉ trên cột chuỗi |
| Null | `is_null(a)`, `coalesce(a, 0)` | Null lan truyền theo quy tắc chốt |

### 5.3 Ngoài tập hỗ trợ

- `lambda`, `IfExp` Python, attribute access tuỳ ý, `@` (matmul), import, gọi hàm không nằm trong danh sách.
- Trả lỗi rõ ràng: `unsupported_expression` kèm vị trí, **không** im lặng đổi kết quả.

### 5.4 Null và dtype

- Null lan truyền: `null + 1 = null`.
- `coalesce` là cách duy nhất thay null có kiểm soát.
- Kết quả dtype theo quy tắc chốt trong fixture, không suy ra từ pandas.

## 6. HTTP local

### 6.1 Phạm vi

- HTTP trong phạm vi release này dành cho **một người dùng cục bộ tin cậy**.
- Chỉ bind **loopback** (`127.0.0.1`, `::1`).
- Từ chối bind ngoài loopback, kể cả khi cấu hình yêu cầu.
- Kiểm tra `Origin` nếu có.

### 6.2 Ngoài phạm vi

- Remote, nhiều người dùng, xác thực, phân quyền session trên tools/resources, giới hạn đường dẫn theo người dùng.
- Mở rộng sang các phạm vi này cần thiết kế riêng.

### 6.3 Lifecycle

- Hủy yêu cầu không để session/history ở trạng thái cập nhật dở.
- Định nghĩa rõ kết quả nếu hủy xảy ra **sau** commit mutation: mutation đã commit, phản hồi có thể không tới client, revision vẫn bền vững.
- Cơ chế (Rust): `tools/call` chạy trong scope mang `CancellationToken` của request. Mutation kiểm tra hủy tại hai điểm an toàn — trước khi lấy khóa session và sau khi engine tính xong nhưng **trước** khối commit. Khối commit (persist checkpoint → ghi history → cập nhật state) không có await point nên chạy trọn vẹn: hoặc commit đủ, hoặc không commit gì.
- Hủy trước commit trả lỗi `cancelled` và giữ nguyên bảng, history, revision_seq. Hủy sau commit không rollback; revision vẫn đọc được qua `get_history`, auto-save vẫn chạy để file khớp revision đã commit.
- Hủy không làm hỏng file: mọi lượt ghi đi qua atomic write (temp → fsync → replace), nên không có file dở dang kể cả khi client hủy giữa lúc ghi.
- Stdout của stdio chỉ chứa dữ liệu protocol; log ra stderr.

## 7. Envelope output

Envelope thực tế là JSON phẳng, không lồng `data`:

- Thành công: `{"success": true, ...khoá nghiệp vụ...}`.
- Lỗi: `{"success": false, "error": "...", "code": "..."}`, với `code` là tiền tố trước dấu `:` của `error` (helper `error_response`/`result_response` trong `src/features/adapter.rs`).

- `revision_id` chỉ có với thao tác **D**/**U**.
- Lỗi dùng mã ổn định: `invalid_session`, `column_not_found`, `file_conflict`, `unsupported_expression`, `no_operations_to_undo`, `no_operations_to_redo`, `save_failed`, `durability_unknown`, `cancelled`, `invalid_key`, `duplicate_key`, `key_not_found`, `unsupported_format`, `invalid_jsonl`, `unsupported_jsonl_value`, `invalid_parquet`, `unsupported_parquet_dtype`, `invalid_join_type`, `invalid_pivot`, `result_too_large`, `unsupported_encoding`, `memory_budget_exceeded`, `encoding_bom_required`, `invalid_encoding`, `decode_error`, `not_preservable`, `unsupported_change`, `source_conflict`, `invalid_reference`.

## 7.3 Envelope thành công theo nhóm

Ba dạng đang tồn tại:

| Dạng | Ví dụ | Nhóm |
| --- | --- | --- |
| Phẳng, nhiều khoá nghiệp vụ | `{success, session_id, revision_id, rows, columns, save}` | CSV (39 tool) |
| Một khoá nghiệp vụ | `{success, workbook}`, `{success, sheet}`, `{success, info}`, `{success, path}`, `{success, comparison}` | Excel, PDF, filesystem |
| Bọc `result` | `{success, result}` | Excel cells, text archive, PBIX, report, powerbi_model |

Quyết định:

- **CSV**: dạng phẳng là **chủ ý tương thích API** — khác biệt có chủ đích #4 trong [matrix](compatibility-matrix.md), đối chiếu ở [rust-parity](rust-parity.md). Không đổi.
- **Nhóm Rust-only** (Excel, text, filesystem, structured, PDF, PBIX, powerbi_model, report): không có contract matrix; khác biệt giữa ba dạng là **ngẫu nhiên, không chủ ý**. Giữ nguyên làm contract de-facto hiện tại; nếu muốn chuẩn hoá thì làm **đợt riêng** kèm bump version, vì đổi khoá thành công là breaking change cho MCP client.

## 7.1 JSON và số không hữu hạn

- Dùng **cùng** quy tắc JSON cho tool output và resource.
- NaN và ±Infinity chuẩn hoá thành `null` tại biên API; giữ nguyên giá trị trong engine.
- Kiểm tra raw resource text bằng parser JSON nghiêm ngặt (không chấp nhận `Infinity`/`NaN` token).
- Bảng 0 dòng: quality trả phản hồi hữu hạn hoặc lỗi có mã rõ ràng, không trả NaN.

## 7.2 Preview và resource data

| Đường | Giới hạn |
| --- | --- |
| `preview` của cả ba tool load | Tối đa **5 dòng đầu** |
| Metadata (shape, số dòng) | Mô tả **toàn bộ** bảng |
| Resource `csv://{session_id}/data` | Trong trần dòng/byte đã chốt: trả toàn bảng. Vượt trần: lỗi có hướng dẫn dùng export, giữ nguyên session |
| Thực thi trần resource | Kiểm tra **trước** khi dựng toàn bộ danh sách records |

## 7.3 Tên cột

- Tên cột trong session phải **duy nhất**.
- Header trùng khi nạp CSV: xử lý theo fixture đã chốt.
- Rename/select tạo tên trùng: báo lỗi **trước** khi đổi bảng hoặc revision.
- Rename hoán đổi (`a→b`, `b→a`) được phép nếu kết quả cuối vẫn duy nhất.

## 7.4 Ép kiểu bool

Chốt bảng token trước khi port:

| Đầu vào | Kết quả |
| --- | --- |
| `true`, `True`, `1` | `true` |
| `false`, `False`, `0` | `false` |
| null | null (hoặc lỗi theo chính sách) |
| chuỗi rỗng | lỗi hoặc null theo chính sách |
| token lạ | lỗi theo chính sách `errors` |

Nếu chính sách ép kiểu trả lỗi, bảng và history phải giữ nguyên.

## 7.5 Value counts

- Giữ **riêng** bucket null và giá trị thực.
- Chốt dạng biểu diễn JSON theo kiểu dữ liệu.
- Giữ tương thích cho key không trùng; chốt hành vi khi key kiểu cũ bị trùng.
- Fixture cho cả count lẫn normalize.

## 7.6 Quality rules

- Rule do caller truyền phải được **kiểm tra trước** khi chấm điểm.
- Rule không hỗ trợ: trả lỗi có mã rõ ràng.
- Không có rule nào áp dụng: kết quả riêng theo contract, không mặc định 100/Excellent.

## 7.7 Cấu hình runtime

Theo [plan §5](../csv-rust-migration-plan.md#contract-cấu-hình-runtime). Điểm then chốt:

- Đọc **một lần** khi khởi động, validate trước khi mở transport.
- Giá trị sai → process thoát khác 0, báo tên biến và định dạng kỳ vọng trên stderr.
- Loader, session manager, `get_server_info`, `health_check` đọc **cùng** nguồn cấu hình hiệu lực.
- Giữ trường cũ (`max_file_size_mb`) với giá trị lấy từ cùng nguồn.

## 7.8 Retention và checkpoint

- Lập lịch checkpoint theo **số thứ tự revision tăng dần**, không theo `len(history) % interval`.
- Khi retention cắt history, checkpoint vẫn đi theo chu kỳ đã cấu hình.
- Ghi checkpoint mới khi cần; giữ checkpoint đã commit còn được tham chiếu.
- Dọn checkpoint khi không còn được tham chiếu.
- Không chụp snapshot mỗi thao tác chỉ vì `len(history)` bị ghim ở giới hạn.

## 7.9 Timer auto-save

- Mỗi session có **tối đa một** timer đang hoạt động.
- Reconfigure dừng timer cũ, xử lý lượt ghi đang chạy trước khi đổi quyền ghi.
- Sau disable hoặc close, timer cũ không phát sinh lượt ghi.

## 7.10 Đích lưu và định dạng

- Nạp từ content hoặc URL vào cùng session **bỏ liên kết** với đích nguồn cũ. Overwrite cần một đích local hợp lệ đã chọn.
- Overwrite file nguồn **giữ định dạng nguồn**. Format không phù hợp → lỗi trước khi ghi, yêu cầu export sang đích riêng.
- Chốt cách giữ delimiter và encoding nguồn.
- Export tự đặt tên và backup/versioned tạo đích **riêng** bằng cơ chế không ghi đè; thử tên mới nếu trùng.
- Retention chỉ xoá artifact đã ghi nhận thuộc session, sau khi lượt backup mới đã commit.

## 7.11 `clear_history`

- Xoá undo/redo và audit hiển thị của session; **giữ nguyên bảng và file nguồn**.
- Audit hiển thị là ring-buffer trong session (tối đa 100 entry, đọc qua `get_history.audit`), không persist qua restart.
- Lấy bảng hiện tại làm **mốc khôi phục nội bộ** cho lần sửa kế tiếp.
- Nếu bật recovery bền vững: công bố mốc mới trước khi dọn checkpoint cũ.
- `get_history`, thống kê history và `export_history` đọc **cùng** trạng thái.
- Kiểm kê ý nghĩa `operations_count`; tách rõ nếu cần số đếm luỹ kế.

## 7.12 Load và session ID

- Load không truyền ID: tạo session mới.
- Load có ID: ID không tồn tại hoặc hết hạn → **trả lỗi**, không tự tạo session.
- Load lỗi: giữ nguyên session hiện tại, **không chiếm quota** mới.
- Chỉ công bố session hoặc thay dữ liệu **sau khi** parse và các bước chuẩn bị bắt buộc thành công.

## 7.13 TTL, eviction và luồng đóng

- TTL tính theo đồng hồ monotonic.
- TTL, eviction, close, shutdown dùng **cùng** luồng đóng: loại khỏi danh sách hoạt động → dừng timer → chờ tác vụ ghi → giải phóng quyền ghi.
- Eviction không được xoá registry trực tiếp mà bỏ qua luồng đóng.

## 7.14 Capabilities

- Tên tool công bố trong capabilities phải **khớp registry** MCP.
- Phân biệt nhãn mô tả tính năng với tên tool gọi được.
- Sinh danh sách tên từ các đăng ký thành công của cấu hình đang chạy.
- Test đối chiếu với `tools/list`.

## 7.15 Thứ tự dòng sau `group_by`

**Phát hiện (Phase 1):** thứ tự dòng sau `group_by` **không xác định** ở cả Polars Rust và Polars Python — chạy cùng input 3 lần cho 2 thứ tự khác nhau. Đây là hành vi của engine, không phải lỗi của bản port.

**Quyết định:** cả hai prototype sắp kết quả theo **cột group** sau khi aggregate, để kết quả tái lập được và hai cấu hình so sánh được với nhau.

**Hệ quả:**

- `group_by_aggregate` trả dòng đã sắp theo cột group, không theo thứ tự xuất hiện.
- Fixture phải so theo tập dòng hoặc theo thứ tự đã sắp, không theo thứ tự engine trả về.
- Baseline pandas cần cùng quy tắc để so sánh công bằng.

**Chưa chốt:** có nên cho caller chọn `maintain_order` không. Hiện cố định sắp theo cột group.

## 8. Fixture bắt buộc

### 8.1 Fixture correctness

| ID | Kịch bản | Expected |
| --- | --- | --- |
| F-01 | load → filter → undo | Trạng thái sau load, đúng một bước |
| F-02 | load → filter → sort → undo → undo | Trạng thái sau load, rồi sau filter |
| F-03 | load → filter → undo → redo | Trạng thái sau filter |
| F-04 | load → filter → undo → mutation mới | Nhánh redo rỗng |
| F-05 | load → 6 mutation → undo giữa checkpoint | Đúng một bước, không nhảy snapshot |
| F-06 | load → 6 mutation → undo qua ranh giới checkpoint | Đúng một bước |
| F-07 | group → undo | Bảng trước group, đủ cột và dòng |
| F-08 | edit → statistics → undo | Undo edit, không undo statistics |
| F-09 | edit → statistics → undo → redo | Redo edit |
| F-10 | edit → export → undo | Undo edit, không undo export |
| F-11 | mutation đầu tiên với auto-save tắt | File nguồn **không đổi** |
| F-12 | mutation với auto-save after_operation/overwrite | File nguồn đổi đúng nội dung revision |
| F-13 | undo với auto-save bật | File nguồn phản ánh trạng thái sau undo |
| F-14 | hai session cùng đích ghi | Session thứ hai nhận `file_conflict` |
| F-15 | file bị sửa ngoài trước save | `file_conflict`, dữ liệu session còn nguyên |
| F-16 | export một lần sang đích khác | Nhả quyền sau khi ghi xong |
| F-17 | huỷ request khi save đang chạy | Tác vụ hoàn tất, quyền nhả đúng |
| F-18 | đóng session khi save đang chạy | Chờ save xong rồi giải phóng quyền |
| F-19 | công thức trong tập hỗ trợ | Kết quả đúng, dtype đúng |
| F-20 | công thức ngoài tập hỗ trợ | `unsupported_expression`, không đổi bảng |
| F-21 | null trong công thức | Lan truyền đúng, `coalesce` đúng |
| F-22 | `filter_rows` mode `or` | Chỉ dòng thoả ít nhất một điều kiện |
| F-23 | `fill_missing_values` forward/backward | Điền đúng, không lỗi |
| F-24 | `change_column_type` sang `str` có null | Null giữ null, không thành `"nan"` |
| F-25 | `get_value_counts` có null và chuỗi `"NaN"` | Hai khoá riêng biệt |
| F-26 | `load_csv_from_content` `has_header=False` | Cột tên chuỗi hợp lệ |
| F-27 | CSV UTF-16/LE/BE + BOM | Bytes đúng theo contract encoding |
| F-28 | Unicode tiếng Việt qua load/export | Round-trip đúng |
| F-29 | restart với checkpoint thiếu/hỏng | Recovery theo đặc tả, không phục hồi revision chưa commit |
| F-30 | HTTP bind ngoài loopback | Từ chối khởi động |
| F-31 | retention qua ngưỡng 100 mục | Checkpoint theo chu kỳ revision, không chụp mỗi thao tác |
| F-32 | nạp file A rồi nạp từ content | Bỏ liên kết đích A; overwrite không ghi vào A |
| F-33 | bật periodic hai lần rồi disable | Chỉ một timer; sau disable không còn lượt ghi |
| F-34 | edit → undo → restart → redo | Bảng, con trỏ và nhánh redo khôi phục đúng |
| F-35 | load → clear → filter → undo | Undo về bảng tại thời điểm clear |
| F-36 | load với session ID không tồn tại | Trả lỗi, không tạo session |
| F-37 | load file CSV rỗng | Lỗi parse, registry không tăng, không cắt session khác |
| F-38 | TTL/eviction | Đi qua luồng đóng chung, dừng timer, giải phóng quyền ghi |
| F-39 | quality trên bảng 0 dòng | Phản hồi hữu hạn hoặc lỗi có mã, JSON nghiêm ngặt hợp lệ |
| F-40 | quality với rule lạ | Trả lỗi có mã; không trả 100/Excellent |
| F-41 | value counts có null và chuỗi `"NaN"` | Hai bucket riêng, count 2 và 1 |
| F-42 | ép bool từ `["false","0","true",""]` | Theo bảng token đã chốt |
| F-43 | hai export tự đặt tên trong cùng giây | Hai artifact riêng, bytes đúng |
| F-44 | manual save overwrite với format JSON trên nguồn .csv | Từ chối trước khi ghi, bytes nguồn giữ nguyên |
| F-45 | backup cleanup có file ghi chú chứa session ID | File ngoài danh sách được giữ |
| F-46 | `export_history` format lạ | Lỗi có mã, không tạo file |
| F-47 | `clear_history` rồi đọc history/statistics/export/info | Cùng trạng thái, số đếm nhất quán |
| F-48 | cấu hình runtime: size 1, TTL 2, max sessions 3 | Info và health báo cùng giá trị; giới hạn thực thi |
| F-49 | `CSV_MAX_FILE_SIZE=invalid` | Process thoát khác 0, báo tên biến trên stderr |
| F-50 | capabilities so với `tools/list` | Mọi tên công bố đều gọi được |
| F-51 | schema MCP của `load_csv` | Chụp từ `tools/list`; tham số mở rộng ghi rõ |
| F-52 | rename `a → b` khi đã có `b` | Từ chối trước commit; hoán đổi hợp lệ được phép |
| F-53 | resource data có `inf` | Tool và resource cùng quy tắc JSON; không phát `Infinity` |
| F-54 | resource data vượt trần dòng/byte | Lỗi có hướng dẫn export, session giữ nguyên |
| F-55 | load từ file/URL/content | Cả ba `preview` tối đa 5 dòng, metadata toàn bảng |
| F-56 | filter sau drop null tạo index không liên tiếp | Không mất dòng khớp |
| F-57 | filter `or` với điều kiện chọn một phần bảng | Trả đúng tập con |
| F-58 | điều kiện rỗng và mode không hợp lệ | Ngữ nghĩa chốt riêng, không im lặng trả toàn bảng |

### 8.2 Generator

- Seed cố định, ghi seed trong metadata.
- Sinh: nhiều số, nhiều chuỗi, mixed types, null, trường CSV có quote/newline, Unicode tiếng Việt, ký tự ngoài BMP.
- Cỡ: 10 MB, 100 MB, 500 MB; ghi số dòng/cột và kích thước thực tế.
- Hướng dẫn chạy lại trong `docs/benchmarks/`.

## 9. Điều hướng

[Mục lục](../README.md) · [Kiểm kê source](source-inventory.md) · [Compatibility matrix](compatibility-matrix.md) · [Known bugs](known-bugs.md)
