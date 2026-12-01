# Kế hoạch chuyển CSV Editor sang Rust

Ngày lập: 2026-11-26  
Source tham chiếu: `/Users/thienlvc/Documents/mcp/csv-editor`  
Project đích: `/Users/thienlvc/Documents/mcp/file-tools`  
Trạng thái: kế hoạch đề xuất; chưa triển khai hoặc chạy benchmark.

Điều hướng: [Mục lục](README.md) · [Cấu trúc project](project-structure.md) · [Changelog](../CHANGELOG.md).

## 1. Mục tiêu và quyết định ban đầu

Xây dựng CSV MCP server bằng Rust, dùng Polars cho xử lý bảng và MCP SDK chính thức `rmcp` cho giao tiếp. Giữ khả năng quản lý session, biến đổi, phân tích, validation, undo/redo và auto-save của source hiện tại.

Rust là hướng ưu tiên để khảo sát, chưa phải kết luận về mức tăng tốc. Chỉ tiếp tục port toàn bộ sau khi có bằng chứng về tính đúng đắn, hiệu năng và chi phí bảo trì. Không mở rộng sang các loại file khác chỉ vì project tên `file-tools`.

Các mục tiêu cần đo:

- Giảm thời gian khởi động và peak RSS so với Python hiện tại.
- Cải thiện thời gian xử lý các thao tác CSV thực tế.
- Phát hành executable không cần môi trường Python.
- Giữ contract MCP hoặc ghi rõ các thay đổi có chủ đích.

## 2. Hiện trạng cần tính đến

- Python >=3.11, FastMCP 3.x, pandas và NumPy; dependency lấy từ `pyproject.toml`.
- `src/csv_editor/server.py` đăng ký 39 tools; phải kiểm kê trực tiếp từ file này trước khi port.
- Logic được chia trong `tools/io_operations.py`, `transformations.py`, `analytics.py`, `validation.py`, `history_operations.py` và `auto_save_operations.py`.
- Session giữ DataFrame hiện tại, bản gốc; history tạo snapshot định kỳ, mặc định mỗi 5 thao tác, và dùng pickle cho snapshot.
- Một số công thức phụ thuộc `df.eval()`; null/NaN, datetime, index và dtype có thể khác Polars.
- Các lỗi đã kiểm tra được ghi trong [Phase 0](phases/phase-0-contract-baseline.md#known-bugs-và-fixture). Dùng expected output độc lập cho các ca đã biết sai. Ghi riêng lỗi source và regression của bản port.
- Trong checkout Python này, dùng `.venv/bin/python -m pytest` hoặc `uv run --no-sync`; không thay môi trường chỉ để lập baseline.

## 3. Phạm vi tương thích

Lập bảng cho từng tool với tên, schema, mặc định, output JSON và lỗi. Phân loại riêng tác động lên dữ liệu session, audit history, undo/redo và file. `group_by_aggregate` thay bảng trong session, tạo revision có thể undo và theo chính sách auto-save. `get_statistics` và các phân tích chỉ đọc vẫn ghi audit nếu contract yêu cầu. Một lời gọi tool cấp cao ghi tối đa một audit entry; helper analytics gọi nội bộ không ghi audit lồng nhau. Audit không tạo revision dữ liệu, không cắt nhánh redo và không kích hoạt auto-save. Fixture kiểm tra `group → undo`, `edit → statistics → undo → redo` và `profile_data` có correlation/outlier bật, bao gồm dữ liệu, history và số lần ghi file.

Load không truyền ID tạo session mới. Khi có ID, ID không tồn tại hoặc đã hết hạn trả lỗi thay vì tự tạo session. Load lỗi giữ nguyên các session hiện tại và không chiếm quota mới. Chỉ công bố session hoặc thay dữ liệu sau khi parse và các bước chuẩn bị bắt buộc thành công. Ghi khác biệt với Python vào compatibility matrix.

Session mới mặc định tắt auto-save. Ghi đè đích gắn với session chỉ khi cấu hình bật auto-save với chiến lược overwrite rõ ràng. Manual save và export là yêu cầu ghi tường minh. Ghi thay đổi mặc định này vào compatibility matrix và hướng dẫn migrate. Benchmark chế độ bật phải cấu hình overwrite tường minh trên bản sao fixture.

Chốt các hành vi sau bằng fixture trước khi triển khai:

- CSV có delimiter/quote/newline khác nhau, BOM, encoding, header trùng hoặc thiếu, Unicode tiếng Việt và dữ liệu lỗi. Dùng schema từ `tools/list` làm mốc contract MCP. Phân biệt tham số nội bộ của Python `load_csv` như `header`, `na_values`, `parse_dates` với tham số đã công khai. Nếu bổ sung tham số, ghi rõ đây là phần mở rộng và kiểm thử qua MCP.
- Tên cột trong session phải duy nhất. Chốt cách xử lý header trùng trong fixture nạp CSV. Rename/select tạo tên trùng phải báo lỗi trước khi đổi bảng hoặc revision. Cho phép rename hoán đổi tên nếu kết quả cuối vẫn duy nhất.
- Dùng cùng quy tắc JSON cho tool output và resource. Chuẩn hóa NaN và ±Infinity thành JSON null tại biên API theo contract và giữ nguyên giá trị trong engine. Kiểm tra raw resource text bằng parser JSON nghiêm ngặt.
- Null so với chuỗi rỗng, NaN/Infinity trong JSON, boolean, nullable integer, precision số và timezone. Bảng 0 dòng phải có phản hồi quality hữu hạn hoặc lỗi có mã rõ ràng. Chốt output trong Phase 0 và kiểm tra bằng JSON encoder nghiêm ngặt.
- Chốt bảng quy tắc ép bool cho chuỗi, số, null và token lạ, cùng kết quả của các chế độ xử lý lỗi. Fixture phải bao gồm chuỗi `false`, `0`, `true` và chuỗi rỗng.
- Kiểm tra rule schema/quality trước khi chấm điểm. Rule không được hỗ trợ, cột được chỉ định nhưng không tồn tại, và rule áp dụng sai kiểu cột phải có lỗi rõ ràng. Trường hợp không có rule nào áp dụng phải có kết quả riêng theo contract. Phân biệt rule không hợp lệ với dữ liệu không đạt một rule hợp lệ.
- Anomaly detection kiểm tra từng tên method và sensitivity hữu hạn trong [0, 1]. Giữ địa chỉ dòng gốc khi loại null khỏi phép tính. Bảng rỗng có kết quả riêng theo contract. Chốt cách tính điểm trước khi port và tính trên toàn bộ tập kết quả. Giới hạn số mẫu trả về độc lập với phép tính điểm.
- Value counts phải giữ riêng bucket null và giá trị thực. Chốt dạng biểu diễn JSON theo kiểu dữ liệu, cách giữ tương thích cho các key không trùng và hành vi khi key kiểu cũ bị trùng.
- Ép `float` phải tạo cột float kể cả khi mọi giá trị đầu vào là số nguyên. Với target `int`, số có phần lẻ, giá trị vượt miền và token sai được xử lý theo mode đã công bố. Mode `coerce` sinh null cho từng giá trị không chuyển được, và `raise` giữ nguyên bảng và revision khi có lỗi. Kiểm kê tương thích của `ignore` trước khi công bố. Đếm lỗi từ các giá trị chuyển thất bại, kể cả khi cột đã có null.
- Mean/median nhận cả kiểu số nullable. Chốt cách nâng kiểu khi giá trị điền có phần lẻ, trả kết quả rõ ràng với cột toàn null hoặc sai kiểu, và ghi các cột được điền hoặc bỏ qua.
- `remove_duplicates` giữ chuỗi `first`, `last`, `none` trong schema MCP và tài liệu. `none` loại mọi dòng thuộc nhóm trùng. Nếu thêm alias Boolean phải ghi là mở rộng API.
- Thứ tự dòng khi filter/sort/group, thứ tự cột, quy tắc duplicate và địa chỉ dòng sau khi xóa/lọc. Fixture phải bao gồm `or` với điều kiện chọn một phần bảng và lọc sau khi drop null tạo index không liên tiếp. Chốt riêng ngữ nghĩa điều kiện rỗng và mode không hợp lệ.
- Công thức cột: kiểm kê cú pháp đang dùng, định nghĩa tập biểu thức hỗ trợ và lỗi cho cú pháp không hỗ trợ; không thực thi mã tùy ý.
- `preview` của cả ba tool load trả tối đa 5 dòng đầu. Metadata như số dòng và shape vẫn mô tả toàn bộ bảng. Ghi giới hạn mới của `load_csv` vào compatibility matrix.
- Các định dạng export thực sự được public API hỗ trợ; bao gồm Excel nếu vẫn giữ tính năng hiện tại. Chọn thư viện và kiểm tra fidelity riêng cho từng định dạng.
- Với resource `csv://{session_id}/data`, giữ phản hồi toàn bảng khi nằm trong giới hạn. Phase 0 chốt giới hạn dòng và byte phản hồi. Với bảng vượt trần, trả lỗi rõ ràng kèm hướng dẫn dùng export và giữ nguyên session. Thực thi giới hạn trước khi dựng toàn bộ danh sách records.
- MCP tools, resources, prompts, lỗi, stdio và Streamable HTTP. HTTP trong phạm vi release này dành cho một người dùng cục bộ tin cậy. Chỉ bind loopback và kiểm tra `Origin` nếu có. Từ chối bind ngoài loopback. Session CSV dùng chung trong process local và vẫn có thể truy cập qua tools/resources theo contract. Mở rộng sang remote hoặc nhiều người dùng cần thiết kế riêng về xác thực, quyền truy cập session trên tools/resources và giới hạn đường dẫn. [MCP Streamable HTTP](https://github.com/modelcontextprotocol/modelcontextprotocol/blob/main/docs/specification/2026-07-28/basic/transports/streamable-http.mdx)

Không tự đọc pickle cũ trong executable Rust. Nếu cần di chuyển history cũ, thiết kế tiện ích Python xuất dữ liệu sang định dạng mới, kèm version và kiểm tra kiểu dữ liệu.

## 4. Benchmark trước khi quyết định port toàn bộ

Tách benchmark thành hai nhóm:

- **Baseline nguyên trạng:** Python + pandas tại source commit đã ghi nhận, không sửa hành vi. Chỉ dùng để mô tả hiện trạng; đánh dấu workload không hợp lệ nếu undo/redo sai hoặc auto-save không thực sự chạy. Không dùng kết quả đó tính speedup cho workload tương đương chức năng.
- **Baseline tương đương chức năng:** Python + pandas với patch benchmark riêng sửa undo/redo từng thao tác, kích hoạt auto-save và áp dụng cơ chế phát hiện xung đột khi ghi theo contract, prototype Python + Polars và prototype Rust + Polars. Cả ba phải vượt cùng fixture correctness và giữ cùng mức đảm bảo history/lưu dữ liệu. Python + Polars giúp phân biệt lợi ích do engine với lợi ích do đổi ngôn ngữ.

Lưu patch Python, source commit, lệnh chạy và cấu hình cùng báo cáo. Đánh giá patch baseline trước khi đo; không gộp tối ưu hiệu năng vào patch sửa correctness. Không tự sửa checkout Python gốc để tạo baseline.

Go là phương án đối chiếu tùy chọn nếu vẫn còn phân vân về ngôn ngữ. Chỉ so sánh khi đã chọn engine và bảo đảm cùng chức năng; không lấy vòng lặp Go đơn giản so với phép toán DataFrame khác ngữ nghĩa.

### Dữ liệu và workload

- Sinh fixture tái lập bằng seed cố định: nhiều số, nhiều chuỗi, mixed types, null và trường CSV có quote/newline.
- Các cỡ mục tiêu: khoảng 10 MB, 100 MB và 500 MB; ghi số dòng/cột và kích thước thực tế. Cỡ gần giới hạn 1 GB chỉ chạy khi máy đủ tài nguyên.
- Đo riêng startup đến MCP initialize thành công, load, filter, sort, thêm/sửa cột, group/aggregate, thống kê, export và undo/redo.
- Đo luồng liên tiếp: load → filter → sửa cột → undo → redo → save.
- Đo cả engine trực tiếp và end-to-end qua MCP để thấy overhead serialization/transport.
- Tách trường hợp auto-save tắt/bật, giữ cùng mức đảm bảo history; không so bản Rust tắt snapshot với bản Python bật snapshot. Khi bật auto-save, thời gian end-to-end phải bao gồm mọi lần ghi theo contract, kể cả ghi do undo/redo và lần save cuối. Chờ ghi hoàn tất, xác thực nội dung file trước khi kết thúc lượt đo; không chỉ đo thời gian enqueue tác vụ lưu.
- Đo một session và nhiều session độc lập, ghi rõ mức concurrency và giới hạn RAM.

Bộ workload bắt buộc trước cổng quyết định giai đoạn 1:

1. Startup đến MCP initialize và load CSV.
2. Luồng load → filter → sửa cột → undo → redo → save, chạy riêng với auto-save tắt và bật chế độ after-operation/overwrite trên bản sao input. Kiểm tra trạng thái sau từng bước, bao gồm undo/redo giữa hai checkpoint và qua ranh giới checkpoint.
3. Sort nhiều cột và group/aggregate ít nhất count, sum, mean trên fixture có null và nhóm trùng; so sánh theo quy tắc thứ tự và tolerance đã chốt.
4. Đo engine trực tiếp và end-to-end qua stdio cho các workload trên, ở ba cỡ dữ liệu mục tiêu. Kiểm thử nhiều session cùng file thuộc correctness, không dùng làm phép đo throughput session độc lập.

Thống kê còn lại, HTTP và các định dạng export ngoài CSV được đo tại nghiệm thu cuối sau khi đã triển khai. Không dùng phép đo còn thiếu để kết luận prototype đã đạt mục tiêu.

### Cách đo và báo cáo

- Cùng máy, input, đầu ra, storage, số thread và policy history; Rust chạy release build.
- Cả ba cấu hình tương đương chức năng dùng cùng chính sách conflict, thuật toán fingerprint BLAKE3, thời điểm kiểm tra file identity và cập nhật fingerprint. Chốt cùng số lượt đọc/ghi logic dự kiến trên mỗi thao tác, cách replace và yêu cầu flush/fsync. Ghi số lượt và bytes đọc/ghi thực tế, phân biệt I/O của ứng dụng với ảnh hưởng của filesystem cache. Kiểm tra kết quả conflict và nội dung file theo cùng fixture trước khi đo.
- Với benchmark MCP, cả ba cấu hình tương đương chức năng phải trả cùng schema và tối đa 5 dòng trong `preview`. Ghi kích thước phản hồi thực tế theo byte. Số đo load nguyên trạng với toàn bộ bảng trong `preview` được báo riêng.
- Báo riêng thời gian xử lý dữ liệu, kiểm tra conflict/fingerprint và ghi file. Giữ đủ chi phí này trong kết quả end-to-end.
- Ghi phiên bản OS/CPU/RAM, runtime, thư viện, cấu hình và commit của mỗi prototype.
- Warm-up trước phép đo steady-state; startup đo bằng process mới. Ghi tình trạng filesystem cache, không gọi cold-cache nếu chưa kiểm soát được.
- Tối thiểu 10 lượt đo mỗi trường hợp; báo median, độ phân tán, peak RSS và throughput. Nếu báo p95, dùng tối thiểu 30 lượt và nêu số mẫu.
- Xác thực kết quả trước khi so tốc độ; float dùng tolerance được định nghĩa theo phép tính.
- Không công bố hệ số tăng tốc trước khi có kết quả thực tế.

### Cổng quyết định đề xuất

Cả ba cấu hình tương đương chức năng phải vượt kiểm tra correctness. Mỗi ca benchmark bắt buộc phải có kết quả hoặc ngoại lệ OOM được ghi nhận theo quy tắc bên dưới. Baseline nguyên trạng dùng để tham khảo. Chốt workload, ngưỡng, target và giới hạn RAM trước khi đo prototype. Áp dụng quy tắc mặc định sau cho quyết định sau Phase 1:

- So với pandas tương đương chức năng, luồng edit/undo/redo/save qua stdio phải giảm median latency ít nhất 50% hoặc peak RSS ít nhất 40% trong từng ca 100 MB và 500 MB, với auto-save bật và tắt. Xét từng ca riêng. Metric còn lại và median latency của các workload bắt buộc khác không được xấu hơn quá 10%.
- So với Python + Polars, Rust cần giảm median latency hoặc peak RSS ít nhất 20% trong ít nhất một ca chính 100/500 MB đã chốt trước khi đo. Cùng giới hạn regression 10% cho các ca và metric đã dùng ở trên.
- OOM hoặc vượt giới hạn RAM của Rust trên ca bắt buộc là không đạt. Nếu baseline OOM trên cùng giới hạn, báo ca đó là không tính được tỷ lệ. Ghi riêng kết quả Rust hoàn thành dưới giới hạn. Ca đó cần quyết định ngoại lệ có lý do hoặc đo lại theo một cấu hình chung đã ghi nhận cho cả ba bản trước khi kết luận.

Nếu Python + Polars đã đạt mục tiêu và chênh lệch với Rust nhỏ, cân nhắc dừng rewrite. Nếu ưu tiên deployment/startup thay vì xử lý dữ liệu, ghi rõ lý do tiếp tục ngay cả khi chưa đạt ngưỡng throughput.

## 5. Kiến trúc đề xuất

Khởi đầu bằng một Cargo package, tổ chức theo nhóm chức năng dưới `features/`. CSV có adapter, service, engine, session, history và auto-save riêng trong `features/csv/`. Cơ chế ghi file dùng chung nằm trong `shared/file_io/`; chỉ tách workspace/crate khi có nhu cầu thực tế.

Cây thư mục, trách nhiệm module và hướng phụ thuộc được mô tả trong [Cấu trúc project](project-structure.md). Crate, feature flags và mapping implementation nằm trong [Technical stack và packages](technical-stack.md). Đây là cấu trúc đích; tạo module theo nhu cầu từng phase.

- Dùng Tokio cho I/O; đưa tác vụ CPU/blocking sang worker phù hợp và giới hạn concurrency, tránh chồng quá nhiều worker với thread pool Polars.
- Tuần tự hóa mutation trên từng session; session khác vẫn hoạt động độc lập.
- Mỗi mutation CSV thành công tạo một revision nhất quán, cập nhật history và kích hoạt auto-save qua cùng service CSV. Nhóm chức năng mới có service riêng; không buộc dùng DataFrame/session/history của CSV.
- Auto-save gắn với revision cụ thể để bản lưu cũ không ghi đè revision mới; định nghĩa rõ xử lý lỗi lưu sau mutation.
- Mọi đường ghi file (export, manual save, auto-save) đi qua một bộ điều phối theo file đích ở `shared/file_io/`, ngoài khóa theo session. `main.rs` tạo một instance dùng chung cho toàn server, truyền vào từng feature; owner được phân biệt theo feature và session/request. Trong cùng process, mỗi file chỉ có một owner được quyền ghi; owner thứ hai yêu cầu cùng đích nhận lỗi `file_conflict`. Với CSV, mỗi session có owner riêng. Chuẩn hóa đường dẫn và xét symlink/hard link với file đã tồn tại; khi file chưa tồn tại, chuẩn hóa thư mục cha và tên file. Đích chỉnh sửa hoặc auto-save gắn với session giữ quyền đến khi đóng session hoặc chuyển đích. Export một lần sang đích khác giữ quyền đến khi tác vụ ghi kết thúc. Export vào đích đã gắn với chính session dùng quyền hiện tại. Với mọi lượt ghi, tác vụ ghi giữ quyền trong suốt quá trình replace hoặc dọn file tạm, kể cả khi client hủy request. Close, TTL, eviction và shutdown dùng cùng luồng đóng, dừng việc mới rồi chờ tác vụ đang ghi trước khi giải phóng quyền.
- Khi load hoặc nhận đích ghi, lưu fingerprint nội dung/identity file (hoặc trạng thái chưa tồn tại). Trước khi replace, kiểm tra lại; nếu file đã bị sửa/xóa/thay thế bên ngoài thì trả `file_conflict`, giữ dữ liệu session và không tự ghi đè. Với overwrite, kiểm tra phải nằm trong phần thao tác ghi được tuần tự hóa; cập nhật fingerprint sau mỗi save thành công. Ghi nhận chi phí fingerprint vào benchmark.
- Fingerprint không bảo đảm chống được process ngoài sửa file đúng khoảng giữa kiểm tra và replace. Bản đầu chỉ cam kết ngăn ghi đè giữa các session trong cùng process và phát hiện thay đổi ngoài trước kiểm tra; không hỗ trợ nhiều server cùng ghi một file. Tài liệu triển khai phải nêu giới hạn này; yêu cầu phối hợp nhiều writer cần cơ chế riêng trước khi mở rộng phạm vi.
- Dùng lazy/streaming khi phù hợp; không giả định mọi edit, sort hoặc undo đều stream được. Materialize tại ranh giới cần trạng thái cụ thể.
- Resolve và validate cấu hình khi khởi động. Loader, session manager, `get_server_info` và `health_check` đọc chung cấu hình hiệu lực. Dùng contract cấu hình bên dưới. Áp dụng giới hạn input theo đường nạp, quota session, TTL, retention và giới hạn RAM. CSV nhỏ trên đĩa vẫn có thể nở lớn khi parse.
- Tên tool được công bố trong capabilities phải khớp registry MCP. Phân biệt nhãn mô tả tính năng với tên tool có thể gọi. Sinh danh sách tên từ các đăng ký thành công của cấu hình đang chạy. Chọn `get_correlation_matrix` và `get_value_counts` làm tên trong metadata capability. Test đối chiếu với `tools/list`.

### Contract cấu hình runtime

| Biến môi trường | Mặc định | Phạm vi áp dụng |
| --- | --- | --- |
| `CSV_MAX_FILE_SIZE` | 1024 MiB | Trần byte dữ liệu CSV đi vào parser qua file, URL và content. Chặn vượt trần trước khi cập nhật session. Với URL, đếm byte nhận được cho parser kể cả khi không có Content-Length. Trần RAM dùng quy tắc riêng |
| `CSV_SESSION_TIMEOUT` | 60 phút | TTL không hoạt động của session. Tính theo đồng hồ monotonic và áp dụng luồng đóng session khi hết hạn |
| `CSV_MAX_SESSIONS` | 100 | Số session đồng thời. Mặc định giữ mức runtime Python hiện tại. Giá trị 10 từng xuất hiện trong tài liệu Python được áp dụng khi đặt tường minh |

Các biến nhận số nguyên dương. Chỉ dùng mặc định khi biến vắng mặt. Chuỗi rỗng, số 0, số âm, số thập phân và giá trị gây tràn khi đổi đơn vị làm process thoát khác 0 trước khi mở transport. Báo tên biến và định dạng kỳ vọng trên stderr. Đọc một lần khi khởi động. Giữ các trường hiện có của `get_server_info` và `health_check`, lấy cùng nguồn cấu hình cho giá trị trùng nghĩa. `max_file_size_mb` là tên trường tương thích và được tài liệu hóa theo MiB.
- Server tổng hợp đăng ký từ từng feature; giữ tên/schema tool CSV theo contract. Kiểm tra từng tên trước khi chèn vào router và dừng khởi động nếu trùng, kèm tên hai feature. `shared/` không phụ thuộc feature; chỉ trích xuất thêm abstraction khi có nhu cầu dùng chung thực tế.

## 6. Thiết kế undo/redo và lưu dữ liệu

Đánh giá hai cách: snapshot có chia sẻ buffer cho phạm vi prototype, hoặc checkpoint kết hợp operation log cho lịch sử dài. Đo chi phí thực tế khi sửa cột để tránh giữ lại nhiều buffer cũ.

- Undo/redo phải khôi phục đúng một thao tác, kể cả giữa hai checkpoint; không chỉ quay về snapshot gần nhất.
- `clear_history` xóa undo/redo và audit hiển thị của session, giữ nguyên bảng và file nguồn. Lấy bảng hiện tại làm mốc khôi phục nội bộ cho lần sửa kế tiếp. Nếu bật recovery bền vững, công bố mốc mới trước khi dọn checkpoint cũ. `get_history`, thống kê history và `export_history` phải đọc cùng trạng thái. Kiểm kê ý nghĩa `operations_count` và tách rõ nếu cần số đếm lũy kế.
- `export_history` chỉ nhận JSON hoặc CSV, kiểm tra định dạng trước khi mở đích. Ghi qua bộ điều phối file chung, áp dụng quyền theo lần export và báo thành công sau khi artifact được ghi.
- Mutation mới sau undo phải loại nhánh redo. Trong chế độ recovery session bền vững, lưu con trỏ và metadata đủ để khôi phục nhánh redo sau restart. Revision đã công bố và khả năng undo/redo phải nhất quán.
- Nếu replay operation log, lưu đủ thông tin để replay xác định; không tải lại URL hoặc chạy lại thao tác có side effect.
- Chuẩn bị bảng và history của revision mới trước khi công bố. Với history bền vững, ghi và đồng bộ checkpoint/log cần thiết trước, sau đó thay thế manifest revision có version làm điểm commit bền vững. Manifest là nguồn sự thật khi restart. Nếu lỗi trước điểm commit, giữ revision cũ và dọn artifact chưa tham chiếu. Sau điểm commit, công bố revision mới trong session trước khi trả kết quả. Nếu manifest đã replace nhưng bước đồng bộ cuối báo lỗi, báo trạng thái durability chưa xác định và kiểm tra lại manifest trước khi cho phép mutation tiếp theo. Client không tự chạy lại mutation trong trường hợp này. Với mode history chỉ trong RAM, cập nhật bảng và history cùng lúc dưới khóa session. Kiểm tra round-trip dtype trước khi chốt Arrow IPC hoặc Parquet.
- Auto-save chạy sau commit mutation. Nếu lưu file thất bại, phản hồi phải cho biết mutation đã commit, revision nào đang dirty và lỗi lưu nào xảy ra. Lần thử lại thao tác lưu dùng revision đã commit còn phù hợp hoặc revision hiện tại theo chính sách save. Không chạy lại mutation chỉ để lưu. Recovery chỉ phục hồi revision đã commit và nhận diện file export hoặc auto-save chưa phản ánh revision đó.
- Lập lịch checkpoint theo số thứ tự revision tăng dần. Khi retention cắt history, checkpoint vẫn đi theo chu kỳ đã cấu hình. Ghi checkpoint mới khi cần và giữ lại checkpoint đã commit còn được tham chiếu. Dọn checkpoint khi không còn được tham chiếu.
- Save dùng file tạm cùng filesystem rồi replace. Xác định yêu cầu flush/fsync theo contract.
- Export không chỉ định đường dẫn và backup/versioned phải tạo đích riêng bằng cơ chế tạo file không ghi đè. Thử lại với tên mới nếu trùng. Retention chỉ xóa artifact đã được ghi nhận thuộc quyền quản lý của session, sau khi lượt backup mới đã commit.
- Overwrite file nguồn giữ định dạng nguồn. Khi cấu hình format không phù hợp với nguồn đã nạp, trả lỗi trước khi ghi và yêu cầu export sang đích riêng tương ứng. Chốt cách giữ delimiter và encoding nguồn trong contract.
- Kiểm tra save thất bại, restore thất bại và restart với checkpoint thiếu/hỏng. Kiểm tra hai session ghi cùng file qua đường dẫn thường/alias, file bị sửa bên ngoài, đích export đã tồn tại, hủy request hoặc đóng session khi save đang chạy, và export một lần nhả quyền ghi khi hoàn tất; lỗi conflict không được thay đổi file hoặc xóa dữ liệu chưa lưu trong session.

## 7. Các giai đoạn thực hiện

Checklist, điều kiện bắt đầu, đầu ra và nghiệm thu được quản lý tại từng file phase. Cập nhật tiến độ trong file phase; chỉ đánh dấu hoàn thành khi đã có bằng chứng nghiệm thu.

| Phase | Tài liệu | Trạng thái |
| --- | --- | --- |
| 0 | [Contract và baseline](phases/phase-0-contract-baseline.md) | Contract, kiểm kê, patch, generator và quyết định xong; review độc lập lần hai đã xác nhận, còn 2 finding lifecycle mở |
| 1 | [Prototype một luồng hoàn chỉnh](phases/phase-1-prototype.md) | Prototype và benchmark một phần đã có; cổng quyết định còn đóng |
| 2 | [Hoàn thiện engine và persistence](phases/phase-2-engine-persistence.md) | Chưa bắt đầu |
| 3 | [Analytics, validation và MCP parity](phases/phase-3-mcp-parity.md) | Chưa bắt đầu |
| 4 | [Kiểm chứng và phát hành](phases/phase-4-release.md) | Chưa bắt đầu |

Thứ tự thực hiện: phase 0 → phase 1 → quyết định tiếp tục/dừng → phase 2 → phase 3 → phase 4. Khi thay đổi phạm vi, cập nhật plan và phase liên quan; ghi thay đổi đã thực hiện trong [changelog](../CHANGELOG.md).

## 8. Điều kiện hoàn thành

- Toàn bộ 39 tools có mapping và test tương ứng hoặc thay đổi phạm vi được ghi rõ.
- Không mất dữ liệu trong luồng edit/undo/redo/save và các tình huống lỗi đã định nghĩa.
- Hành vi CSV, dtype, công thức và output JSON được tài liệu hóa.
- Auto-save được gọi thực sự từ mutation path và kiểm chứng bằng test.
- Kết quả performance tái lập được, phân biệt engine-only và MCP end-to-end; số liệu nguyên trạng tách khỏi so sánh tương đương chức năng và có patch baseline kèm theo.
- Mọi đường save/export tuân thủ chính sách file conflict; test xác nhận không ghi đè giữa các session trong cùng process và tài liệu nêu giới hạn với writer bên ngoài.
- Người dùng có thể chạy binary, cấu hình MCP và quay lại bản Python trong giai đoạn chuyển đổi.

## 9. Tham khảo kỹ thuật

- MCP Rust SDK: https://github.com/modelcontextprotocol/rust-sdk
- MCP Go SDK, nếu cần đối chiếu: https://github.com/modelcontextprotocol/go-sdk
- Polars và khác biệt với pandas: https://docs.pola.rs/user-guide/migration/pandas/
- Polars streaming: https://docs.pola.rs/user-guide/concepts/streaming/
- pandas performance: https://pandas.pydata.org/pandas-docs/stable/user_guide/enhancingperf.html

Kiểm tra phiên bản và feature flags thực tế khi khởi tạo project; kế hoạch này không pin phiên bản thư viện.
