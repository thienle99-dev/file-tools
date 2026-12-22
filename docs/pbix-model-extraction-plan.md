# Kế hoạch đọc semantic model nhúng trong PBIX

Trạng thái: đề xuất; phụ thuộc feasibility spike.

## Hiện trạng

`powerbi_model::load` hỗ trợ model.bim/TMSL, TMDL và PBIP source. `.pbix` trả lỗi rõ rằng embedded model extraction chưa hỗ trợ. PBIX manager hiện giữ DataModel opaque, không giải nén hay rewrite component này.

## Mục tiêu

- Cho phép các công cụ model hiện có nhận PBIX làm nguồn chỉ đọc nếu embedded model có thể được giải mã an toàn.
- Tái sử dụng parser/normalizer TMSL/TMDL hiện có sau bước trích xuất; giữ diagnostic khi gặp cấu trúc không hỗ trợ.
- Không thay đổi DataModel và không ghi lại PBIX trong phiên bản đầu.

## Feasibility spike bắt buộc

Trước khi chọn crate/format, làm spike đọc-only trên PBIX fixtures hợp lệ để xác định:

1. Cấu trúc container và encoding/compression của DataModel trên các phiên bản Power BI Desktop được hỗ trợ.
2. Có parser thư viện ổn định, an toàn và tương thích toolchain cho model metadata; không chạy code từ PBIX.
3. Giới hạn RAM/CPU và khả năng xử lý model lớn, malformed hoặc crafted input.
4. Phạm vi metadata có thể trích xuất (tables, columns, measures, relationships, partitions) và phần nào cần lưu diagnostic.
5. Điều kiện phân phối dependency, native code và binary đa nền tảng.

Nếu spike không tìm được đường parse đáng tin cậy, dừng tại đây và giữ thông báo `unsupported_model_source`; không tự triển khai reverse engineering rộng trong feature production.

## Phạm vi implementation nếu spike đạt

- Thêm adapter nguồn PBIX chỉ đọc trước `powerbi_model::load_path`; trả model normalized cùng diagnostics.
- Có giới hạn riêng cho kích thước DataModel sau giải nén và thời gian xử lý; từ chối zip bomb/malformed model trước khi tăng cấp phát không kiểm soát.
- Không xuất model tạm vào thư mục tùy ý. Nếu parser cần file, dùng temp directory riêng, quyền hạn tối thiểu và cleanup khi mọi đường lỗi kết thúc.
- Phân biệt `invalid_pbix`, `model_extraction_failed`, `unsupported_model_source`, `model_too_large` và lỗi parser.
- Các DAX tools tĩnh dùng model extracted; `powerbi_dax_query_runner` vẫn nhắm Power BI Service và không biến PBIX thành kết nối XMLA.

## Ngoài phạm vi

- Sửa hoặc serialize model nhúng; thay đổi PBIX/DataModel.
- Kết nối live XMLA/Analysis Services hoặc tự xác thực Power BI Service.
- Cam kết hỗ trợ mọi phiên bản PBIX mà chưa có fixture/compatibility evidence.

## Nghiệm thu

- PBIX fixture có model nhỏ, model lớn trong giới hạn, không model, component hỏng, container lỗi và model có construct ngoài coverage.
- Kết quả model từ PBIX khớp với model.bim/TMDL tương ứng về các object được hỗ trợ.
- Diagnostics giữ lại thông tin về construct chưa hỗ trợ; không làm model rỗng thành công im lặng.
- PBIX source bytes không đổi; đọc song song và lỗi parser không làm rò temp files/session.
- Kiểm tra kích thước sau giải nén, thời gian xử lý và memory cap trên fixtures phù hợp.

## Source và tài liệu cần cập nhật khi triển khai

- `src/features/powerbi_model.rs`; PBIX read API nếu cần; Cargo dependencies/lockfile và fixtures.
- Tài liệu giới hạn/resource policy, `docs/tool-catalog.md` và README.

## Rủi ro

- DataModel có thể cần parser native hoặc phụ thuộc không phù hợp binary đa nền tảng hiện tại.
- Kích thước sau giải nén và độ phức tạp định dạng có thể vượt giới hạn hợp lý cho MCP server.
- PBIX chứa construct/model version chưa được hỗ trợ; cần diagnostics thay vì coi kết quả thiếu là đầy đủ.
