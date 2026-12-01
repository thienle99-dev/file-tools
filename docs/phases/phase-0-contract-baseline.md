# Phase 0 — Contract và baseline

Trạng thái: **review tĩnh đã hoàn tất nhưng patch baseline chưa đạt nghiệm thu do các finding Major; fixture MCP client/restart vẫn còn.**  
Tham chiếu: [Plan tổng thể](../csv-rust-migration-plan.md) · [Cấu trúc project](../project-structure.md).

## Điều kiện bắt đầu

Có source Python và ghi lại commit tham chiếu. Chưa cần tạo Rust package; không sửa checkout Python gốc khi tạo baseline.

## Công việc

- [x] Ghi source commit, kiểm kê 39 tools và các resources/prompts. → [Kiểm kê source](../contracts/source-inventory.md)
- [x] Lập compatibility matrix và danh sách known bugs. → [Compatibility matrix](../contracts/compatibility-matrix.md) · [Known bugs](../contracts/known-bugs.md)
- [x] Chốt contract cho auto-save, undo/redo, file conflict, công thức và HTTP local. Ghi rõ auto-save mặc định tắt, overwrite cần bật tường minh, và phân loại từng tool theo dữ liệu, audit, undo/redo và file. Tạo fixture kiểm tra file nguồn sau mutation đầu tiên, group rồi undo, và edit rồi statistics rồi undo/redo. → [Behavior contract](../contracts/behavior-contract.md)
- [x] Tạo fixture correctness và patch Python benchmark riêng cho undo/redo, auto-save và phát hiện xung đột khi ghi. Lưu provenance và review độc lập. → `benchmarks/python/baseline_patch.py`, `benchmarks/python/verify_patch.py`; 67/67 fixture pass. [Review độc lập](../reviews/phase-0-baseline-patch-review.md) tìm 10 finding, [đã sửa](../reviews/phase-0-patch-fixes.md); [self-review](../reviews/phase-0-self-review.md) tìm thêm 6, đã sửa; [audit lần hai](../reviews/phase-0-patch-second-audit.md) tìm thêm 3 (B-01, B-02, B-03), đã sửa hết; F-17 (huỷ request khi save) và F-18 (đóng session khi save) đã sửa với fixture R-15 và R-14. **Review độc lập lần hai đã xác nhận (2026-12-01).**
- [x] Chạy baseline nguyên trạng và baseline pandas tương đương chức năng. Phân loại workload hợp lệ và báo cáo riêng. Chốt cấu hình, workload và ngưỡng so với cả hai baseline trước khi đo prototype. → [Báo cáo baseline](../benchmarks/phase-0-baseline-report.md)

## Known bugs và fixture

Các ca ghi nhận từ source Python. Những kết quả tái hiện trực tiếp dùng pandas 3.1.0 và dữ liệu nhỏ trong thư mục tạm.

| Khu vực | Hành vi hiện tại | Expected output hoặc yêu cầu kiểm chứng |
| --- | --- | --- |
| Undo/redo/restore | Undo/restore lấy snapshot gần nhất. Redo ở revision không có snapshot có thể báo lỗi sau khi đã đổi con trỏ | Khôi phục đúng revision giữa hai checkpoint. Khi thất bại, giữ nguyên bảng, con trỏ và nhánh redo |
| Ghi history | `_save_history` ghi đè toàn bộ snapshot còn giữ mỗi lần persist | Đếm số checkpoint được ghi. Giữ nguyên các checkpoint đã commit còn được tham chiếu |
| Retention | Đã tái hiện sau 120 thao tác. Với giới hạn 100 và chu kỳ 5, các mục cuối đều có snapshot | Chạy qua ngưỡng retention. Chu kỳ dựa trên số revision, số mục giữ không vượt giới hạn và vẫn phục hồi được revision còn hiệu lực |
| Mặc định auto-save | Python mặc định bật after-operation/overwrite nhưng tool sửa bảng chưa nối hook | Session mới giữ nguyên file nguồn sau mutation. Fixture bật overwrite tường minh để kiểm tra ghi đúng revision |
| Đích lưu khi nạp lại | Nạp file A rồi nạp từ nội dung giữ đích overwrite cũ. Đã kiểm tra đường dẫn đích trong source | Nạp từ nội dung hoặc URL vào cùng session bỏ liên kết với đích nguồn A. Overwrite cần một đích local hợp lệ đã được chọn. Thử lưu trên bản sao và xác nhận A giữ nguyên |
| Timer auto-save | Đã tái hiện timer cũ còn chạy sau khi bật periodic hai lần rồi disable | Mỗi session có tối đa một timer đang hoạt động. Reconfigure dừng timer cũ, xử lý lượt ghi đang chạy trước khi đổi quyền ghi. Sau disable hoặc close, timer cũ không phát sinh lượt ghi |
| Filter OR | Đã tái hiện `or` trả cả bảng do mask bắt đầu với True | Với `[1, 2, 3]` và `x == 2`, trả đúng `[2]`. Thêm fixture OR nhiều điều kiện |
| Filter sau drop null | Đã tái hiện filter báo thành công nhưng bỏ mất dòng vì mask lệch index | Drop null từ `[null, 2, 3]` rồi lọc `x == 3` phải trả `[3]`. Kiểm tra quy tắc địa chỉ dòng của các tool trả index trong compatibility matrix |
| Forward/backward fill | Forward đã tái hiện lỗi `fillna(method=...)` trên pandas 3.1.0. Backward gọi cùng API | Fixture riêng cho mỗi hướng, gồm null đầu/cuối và cột toàn null |
| Load nhận session ID không hợp lệ | Đã tái hiện ID không tồn tại vẫn trả thành công với ID mới | ID bỏ trống mới tạo session. ID không tồn tại hoặc hết hạn trả lỗi và giữ nguyên registry |
| Load file lỗi parse | Đã tái hiện load file CSV rỗng báo lỗi nhưng registry tăng một session | Parse lỗi không chiếm quota, không cắt session khác khi registry đầy và không thay bảng đang mở |
| TTL và eviction | Qua đọc source, TTL chỉ đánh dấu chờ cleanup. Không thấy caller cho cleanup. Eviction xóa mục registry trực tiếp | Test TTL/eviction đi qua luồng đóng chung, loại session khỏi danh sách hoạt động và dừng timer, giải phóng quyền ghi sau khi tác vụ hoàn tất |
| Redo sau mở lại history | Đã tái hiện với JSON history. Con trỏ và các entry được nạp lại nhưng redo biến mất | Với session được recovery, khôi phục cùng bảng, con trỏ và khả năng redo. Test edit → undo → restart → redo |
| Quality trên bảng rỗng | Đã tái hiện bảng có cột số và 0 dòng. Tool báo thành công với overall score NaN và không serialize được bằng JSON nghiêm ngặt | Chốt kết quả có schema rõ ràng cho bảng rỗng. Thêm fixture lọc hết dòng rồi gọi quality và kiểm tra JSON nghiêm ngặt |
| Quality với rule lạ | Đã tái hiện rule `type=typo` bị bỏ qua và trả `100.0 / Excellent` dù danh sách checks rỗng | Trả lỗi cho rule lạ. Thêm ca rule hợp lệ xen rule lạ và ca không có rule nào áp dụng |
| Value counts trùng key | Đã tái hiện hai chuỗi `NaN` và một null gộp thành một key `NaN` với count 1. Code dùng cùng key cho hai bucket và ghi đè count trước | Giữ hai bucket với count 2 và 1. Chốt schema có kiểu và cách biểu diễn map cũ khi có collision. Thêm fixture cả count lẫn normalize |
| Ép kiểu bool từ chuỗi | Đã tái hiện `["false", "0", "true", ""]` thành `[true, true, true, false]` theo truthiness của chuỗi. Cần chốt contract vì tool công khai nhận target `bool` | Chốt token true/false, null, chuỗi rỗng và giá trị lạ trước khi port. Kiểm tra bảng và history giữ nguyên nếu chính sách ép kiểu trả lỗi |
| Encoding khi export JSON | Qua gọi trực tiếp `export_csv(..., format=JSON, encoding="utf-16")`, tool trả thành công nhưng artifact bắt đầu bằng bytes UTF-8 (`[`), vì nhánh JSON không dùng tham số `encoding` | Chốt JSON luôn UTF-8 hoặc hỗ trợ encoding được yêu cầu. Không âm thầm bỏ qua tham số. Kiểm tra BOM/bytes và parse lại output với ký tự ngoài ASCII; ghi encoding từng format trong compatibility matrix |
| Trùng tên export và backup | Đã tái hiện hai lượt export tự đặt tên trong cùng một giây trả cùng đường dẫn. Tên backup cũng dùng timestamp theo giây qua đọc source | Export tự đặt tên và backup/versioned mỗi lượt có đích riêng. Dùng đồng hồ cố định và kiểm tra bytes của cả hai artifact |
| Overwrite sai định dạng | Đã tái hiện manual save dùng chiến lược overwrite ghi JSON vào file nguồn .csv và trả thành công | Từ chối cặp nguồn và format không phù hợp trước khi ghi. Bytes nguồn giữ nguyên. Xuất format khác ra đích riêng |
| Retention xóa file ngoài danh sách backup | Đã tái hiện backup cleanup xóa một file ghi chú có tên chứa session ID trong thư mục backup dùng chung | Chỉ xóa artifact đã đăng ký thuộc session. Fixture giữ cả file ngoài danh sách và backup thuộc session khác |
| Export history sai định dạng | Đã tái hiện format lạ trả success dù không tạo file | Trả lỗi có mã rõ ràng. Ca đích chưa tồn tại không tạo file. Ca đích đã tồn tại giữ nguyên bytes |
| Dọn history và số đếm session | Đã tái hiện `clear_history` trả thành công và danh sách history rỗng nhưng `operations_count` vẫn bằng 1 vì đọc danh sách cũ riêng | Xác định rõ số đếm đang giữ và số lũy kế nếu có. Đối chiếu danh sách, thống kê, export và thông tin session ngay sau clear |
| Undo sau dọn history | Đã tái hiện load → clear → filter → undo báo lỗi và bảng vẫn là kết quả filter | Sau clear giữ bảng làm mốc nội bộ. Undo lần sửa đầu tiên phải quay về bảng tại thời điểm clear. Revision trước clear không được khôi phục |
| Giới hạn runtime và biến môi trường | Qua MCP in-process, đặt size 1, TTL 2 và max sessions 3. Info báo size 1 và TTL 2, health vẫn báo TTL 60 và max sessions 100. Validator nhận file lớn hơn 1 MiB | Ghi mapping và khác biệt với Python từ [contract cấu hình](../csv-rust-migration-plan.md#contract-cấu-hình-runtime) vào compatibility matrix. Giữ mặc định quota runtime là 100 và áp dụng giá trị 10 khi đặt tường minh |
| Cấu hình số không hợp lệ | Đã tái hiện `CSV_MAX_FILE_SIZE=invalid` làm `get_server_info` lỗi khi bị gọi | Từ chối cấu hình không hợp lệ khi khởi động, nêu đúng biến và giá trị kỳ vọng |
| Capabilities lệch registry | Qua `tools/list`, hai tên được công bố `correlation_matrix` và `value_counts` không tồn tại. Tên đăng ký là `get_correlation_matrix` và `get_value_counts` | So tên capability có thể gọi với registry. Giữ tên tool đã đăng ký và ghi thay đổi của metadata vào compatibility matrix |
| Schema MCP của load | Qua MCP, `parse_dates` bị từ chối. Helper Python có thêm `header`, `na_values` và `parse_dates`, wrapper hiện không đăng ký các tham số đó | Chụp schema từ `tools/list`. Nếu thêm tham số, ghi phần mở rộng và kiểm thử qua MCP |
| Tên cột trùng sau rename | Qua MCP, đổi `a → b` khi đã có `b` trả thành công với hai cột `b`. Resource JSON chỉ giữ một giá trị nhưng shape vẫn báo hai cột | Từ chối rename/select sinh tên trùng trước commit. Thử rename hoán đổi và kiểm tra giá trị các cột còn đủ trong resource |
| Số không hữu hạn trong resource | Qua MCP, preview của CSV chứa `inf` trả JSON null, còn resource data phát token `Infinity` | Kiểm tra raw payload bằng JSON nghiêm ngặt trên cả tool và resource. NaN và ±Infinity dùng cùng quy tắc chuẩn hóa |
| Kích thước resource data | Qua đọc source, resource chuyển toàn bộ DataFrame thành records mà không giới hạn phản hồi | Chốt trần dòng và byte. Test vượt trần với bảng nhiều dòng và với một dòng chứa ô rất dài. Giữ file export làm đường lấy toàn bộ dữ liệu |
| Statistical anomaly với null | Đã tái hiện `[1, null, 2, 100]` gây lỗi Boolean index sai độ dài vì mask tính sau khi bỏ null rồi áp vào index đầy đủ | Tính trên giá trị hợp lệ và ánh xạ đúng địa chỉ dòng gốc. Fixture có null xen kẽ và ghi rõ quy tắc cho cột hằng/toàn null |
| Method và sensitivity | Đã tái hiện method `typo` và sensitivity âm vẫn được chấp nhận và trả 0 anomaly | Từ chối từng tham số không hợp lệ. Test riêng method lạ, method hợp lệ xen method lạ và sensitivity ngoài [0, 1] |
| Điểm anomaly | Đã tái hiện bảng 0 dòng chia cho 0. Qua đọc source, bảng khác dùng số hàng đã cắt ở 1000 và nhân với số cột bị ảnh hưởng để ước lượng số ô | Chốt phản hồi bảng rỗng. Tính điểm từ kết quả đầy đủ theo contract trước khi cắt mẫu. Fixture gồm trên 1000 dòng bị ảnh hưởng và hai cột có bất thường ở các dòng khác nhau |
| Quality tham chiếu cột thiếu | Đã tái hiện rule uniqueness cho cột không tồn tại bị bỏ qua và trả `100 / Excellent` | Báo lỗi cột thiếu. Test riêng trường hợp dùng danh sách cột mặc định |
| Schema rule sai kiểu cột | Đã tái hiện rule regex trên cột số bị bỏ qua và vẫn báo `is_valid=true` | Báo rule sai kiểu. Rule regex áp dụng đúng kiểu nhưng dữ liệu không khớp phải báo vi phạm dữ liệu |
| Cast float từ chuỗi số nguyên | Qua MCP, cast `["1", "2"]` sang float báo thành công nhưng `new_type=int64` | Target float tạo cột float. Đối chiếu cả dtype phản hồi và schema session |
| Cast int ở mode coerce | Qua MCP, `["1", "1.5", "bad"]` trả lỗi cả cột. Parse số thành công với 1.5 nhưng bước cast Int64 tiếp theo thất bại | `coerce` giữ 1, biến 1.5 và token sai thành null. Test tràn miền và null sẵn có. `raise` không đổi bảng hoặc revision |
| Fill mean bỏ qua nullable int | Qua MCP, cột `Int64` chứa `[1, null, 3]` báo thành công nhưng null vẫn còn | Mean điền 2. Thêm fixture median, kết quả có phần lẻ và cột toàn null |
| Keep của remove_duplicates | Qua MCP, `keep=false` bị schema từ chối dù docstring nói dùng False. `keep="none"` loại cả hai bản sao trong `[1, 1, 2]` | Ghi đúng chuỗi `none` trong tài liệu và contract, test qua MCP cùng `first`/`last` |
| Load preview | Load từ file dựng records cho cả bảng. Load từ URL/content trả tối đa 5 dòng | Cả ba đường load trả tối đa 5 dòng và giữ metadata toàn bảng. Ghi kích thước phản hồi trong benchmark MCP |

## Đầu ra

- Contract và compatibility matrix cho 39 tools, resources/prompts, cùng danh sách known bugs và thay đổi có chủ đích.
- Fixture có expected output, generator với seed cố định và hướng dẫn chạy lại.
- Báo cáo baseline nguyên trạng và baseline tương đương chức năng, kèm source commit, patch Python, cấu hình và lệnh chạy.

## Điều kiện nghiệm thu

- [x] Fixture phân biệt được lỗi hiện tại với hành vi hợp lệ; không dùng undo/redo sai làm oracle. → `benchmarks/python/verify_patch.py` 67/67 pass; [Known bugs](../contracts/known-bugs.md).
- [ ] Patch baseline dự kiến chỉ áp dụng trên bản sao riêng khi triển khai phase. So sánh cùng hành vi cho từng workload, gồm undo/redo, auto-save, fingerprint, I/O, durability và giới hạn preview. Chỉ đưa ca filter hoặc thao tác khác vào benchmark tương đương sau khi xác minh expected output. Patch giới hạn ở thay đổi cần thiết để đạt hành vi tương đương. **Review tĩnh phát hiện các blocker về ghi đồng thời, lifecycle owner, save failure, Excel, audit và operation ID. Còn F-17, F-18, F-27…F-30 cùng một số ca cần MCP client/restart.** → [Review](../reviews/phase-0-baseline-patch-review.md).
- [x] Mỗi số liệu có provenance; workload không hợp lệ của bản nguyên trạng được đánh dấu và loại khỏi phép tính speedup. → [Báo cáo baseline](../benchmarks/phase-0-baseline-report.md) §2, §3.2.
- [x] Fixture có generator seed cố định và hướng dẫn chạy lại. → `benchmarks/generate_fixtures.py`; [Báo cáo baseline](../benchmarks/phase-0-baseline-report.md) §5.1b.

## Điều hướng

[Mục lục](../README.md) · [Phase 1](phase-1-prototype.md)
