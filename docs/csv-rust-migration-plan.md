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
- Các lỗi auto-save và test đã biết phải được ghi riêng khỏi regression của bản port. Không dùng toàn bộ hành vi hiện tại làm chuẩn nếu hành vi đó đã sai.
- Trong checkout Python này, dùng `.venv/bin/python -m pytest` hoặc `uv run --no-sync`; không thay môi trường chỉ để lập baseline.

## 3. Phạm vi tương thích

Lập bảng cho từng tool với tên, schema, mặc định, output JSON và lỗi. Phân loại riêng tác động lên dữ liệu session, audit history, undo/redo và file. `group_by_aggregate` thay bảng trong session, tạo revision có thể undo và theo chính sách auto-save. `get_statistics` và các phân tích chỉ đọc vẫn ghi audit nếu contract yêu cầu. Audit không tạo revision dữ liệu, không cắt nhánh redo và không kích hoạt auto-save. Fixture kiểm tra `group → undo` và `edit → statistics → undo → redo`, bao gồm dữ liệu, history và số lần ghi file.

Session mới mặc định tắt auto-save. Ghi đè đích gắn với session chỉ khi cấu hình bật auto-save với chiến lược overwrite rõ ràng. Manual save và export là yêu cầu ghi tường minh. Ghi thay đổi mặc định này vào compatibility matrix và hướng dẫn migrate. Benchmark chế độ bật phải cấu hình overwrite tường minh trên bản sao fixture.

Chốt các hành vi sau bằng fixture trước khi triển khai:

- CSV có delimiter/quote/newline khác nhau, BOM, encoding, header trùng hoặc thiếu, Unicode tiếng Việt và dữ liệu lỗi.
- Null so với chuỗi rỗng, NaN/Infinity trong JSON, boolean, nullable integer, precision số và timezone.
- Thứ tự dòng khi filter/sort/group, thứ tự cột, quy tắc duplicate và địa chỉ dòng sau khi xóa/lọc.
- Công thức cột: kiểm kê cú pháp đang dùng, định nghĩa tập biểu thức hỗ trợ và lỗi cho cú pháp không hỗ trợ; không thực thi mã tùy ý.
- Các định dạng export thực sự được public API hỗ trợ; bao gồm Excel nếu vẫn giữ tính năng hiện tại. Chọn thư viện và kiểm tra fidelity riêng cho từng định dạng.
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
- Cấu hình và thực thi giới hạn file, session, lịch sử và RAM; CSV nhỏ trên đĩa vẫn có thể nở lớn khi parse.
- Server tổng hợp đăng ký từ từng feature; giữ tên/schema tool CSV theo contract. Kiểm tra từng tên trước khi chèn vào router và dừng khởi động nếu trùng, kèm tên hai feature. `shared/` không phụ thuộc feature; chỉ trích xuất thêm abstraction khi có nhu cầu dùng chung thực tế.

## 6. Thiết kế undo/redo và lưu dữ liệu

Đánh giá hai cách: snapshot có chia sẻ buffer cho phạm vi prototype, hoặc checkpoint kết hợp operation log cho lịch sử dài. Đo chi phí thực tế khi sửa cột để tránh giữ lại nhiều buffer cũ.

- Undo/redo phải khôi phục đúng một thao tác, kể cả giữa hai checkpoint; không chỉ quay về snapshot gần nhất.
- Mutation mới sau undo phải loại nhánh redo.
- Nếu replay operation log, lưu đủ thông tin để replay xác định; không tải lại URL hoặc chạy lại thao tác có side effect.
- Chuẩn bị bảng và history của revision mới trước khi công bố. Với history bền vững, ghi và đồng bộ checkpoint/log cần thiết trước, sau đó thay thế manifest revision có version làm điểm commit bền vững. Manifest là nguồn sự thật khi restart. Nếu lỗi trước điểm commit, giữ revision cũ và dọn artifact chưa tham chiếu. Sau điểm commit, công bố revision mới trong session trước khi trả kết quả. Nếu manifest đã replace nhưng bước đồng bộ cuối báo lỗi, báo trạng thái durability chưa xác định và kiểm tra lại manifest trước khi cho phép mutation tiếp theo. Client không tự chạy lại mutation trong trường hợp này. Với mode history chỉ trong RAM, cập nhật bảng và history cùng lúc dưới khóa session. Kiểm tra round-trip dtype trước khi chốt Arrow IPC hoặc Parquet.
- Auto-save chạy sau commit mutation. Nếu lưu file thất bại, phản hồi phải cho biết mutation đã commit, revision nào đang dirty và lỗi lưu nào xảy ra. Lần thử lại thao tác lưu dùng revision đã commit còn phù hợp hoặc revision hiện tại theo chính sách save. Không chạy lại mutation chỉ để lưu. Recovery chỉ phục hồi revision đã commit và nhận diện file export hoặc auto-save chưa phản ánh revision đó.
- Có giới hạn history và dọn checkpoint không còn tham chiếu.
- Save dùng file tạm cùng filesystem rồi replace; xác định yêu cầu flush/fsync và chính sách backup.
- Kiểm tra save thất bại, restore thất bại và restart với checkpoint thiếu/hỏng. Kiểm tra hai session ghi cùng file qua đường dẫn thường/alias, file bị sửa bên ngoài, đích export đã tồn tại, hủy request hoặc đóng session khi save đang chạy, và export một lần nhả quyền ghi khi hoàn tất; lỗi conflict không được thay đổi file hoặc xóa dữ liệu chưa lưu trong session.

## 7. Các giai đoạn thực hiện

Checklist, điều kiện bắt đầu, đầu ra và nghiệm thu được quản lý tại từng file phase. Cập nhật tiến độ trong file phase; chỉ đánh dấu hoàn thành khi đã có bằng chứng nghiệm thu.

| Phase | Tài liệu | Trạng thái |
| --- | --- | --- |
| 0 | [Contract và baseline](phases/phase-0-contract-baseline.md) | Chưa bắt đầu |
| 1 | [Prototype một luồng hoàn chỉnh](phases/phase-1-prototype.md) | Chưa bắt đầu |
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
