# Known bugs và hành vi sai của source Python

Trạng thái: danh sách bug đã xác minh trên source commit `14cac519e00998ba5d8ec316539f32571355fc51`, môi trường ghi trong [kiểm kê source](source-inventory.md).  
Tham chiếu: [Compatibility matrix](compatibility-matrix.md) · [Behavior contract](behavior-contract.md) · [Plan](../csv-rust-migration-plan.md).

## 0. Quy ước

- **Xác minh**: `probe` = chạy code thật trong thư mục tạm; `đọc` = suy ra từ source, chưa chạy; `test` = test suite hiện tại.
- **Không dùng làm oracle**: mọi mục ở đây là hành vi sai. Fixture correctness phải **không** lấy các hành vi này làm expected output.
- Mức độ: `critical` = mất dữ liệu hoặc sai dữ liệu im lặng; `high` = sai chức năng người dùng thấy; `medium` = sai trong trường hợp biên; `low` = chất lượng/khả năng bảo trì.

## 1. Undo/redo

### BUG-01 — Undo nhảy về snapshot gần nhất, không khôi phục đúng một thao tác (critical)

`HistoryManager.undo()` chỉ lùi `current_index` rồi tìm snapshot gần nhất **trước** vị trí đó. Snapshot chỉ được tạo mỗi 5 thao tác, nên undo một lần có thể nhảy qua nhiều thao tác.

Xác minh (probe): load 5 dòng → 3 filter liên tiếp còn 3 dòng → `undo` một lần trả về **5 dòng** (trạng thái sau `load`), không phải 4 dòng.

Vi phạm trực tiếp plan §6: "Undo/redo phải khôi phục đúng một thao tác, kể cả giữa hai checkpoint".

### BUG-02 — Redo không khôi phục trạng thái sau thao tác (critical)

`HistoryManager.redo()` lấy snapshot tại `current_index` sau khi tăng, nhưng snapshot đó là trạng thái **trước** thao tác tại vị trí đó. Kết quả: redo trả về trạng thái cũ hơn.

Xác minh (probe): 5 → 4 → 3 dòng; `undo` cho 5 dòng (sai), `redo` cho 5 dòng (sai), `redo` lần hai vẫn 5 dòng. Redo không bao giờ đưa về 4 hay 3 dòng.

### BUG-03 — Undo báo `success: true` khi không có snapshot (high)

Khi không tìm thấy snapshot, `undo()` trả `{"success": False, "error": "No snapshot available for undo"}` ở tầng session, nhưng khi tìm thấy snapshot cũ hơn thì vẫn báo thành công dù khôi phục sai. Trường hợp `current_index` về -1 vẫn báo thành công và giữ nguyên `df`.

Xác minh (probe): 4 thao tác với `snapshot_interval=5`; `undo` trả `success: true` và `df` không đổi (3 dòng).

### BUG-04 — `restore_to_operation` khôi phục trạng thái trước thao tác đích (high)

Snapshot gắn với thao tác là trạng thái **trước** khi thao tác chạy (`current_data` được truyền vào `add_operation` sau khi `df` đã bị thay đổi ở hầu hết tool, nhưng snapshot lấy tại thời điểm gọi). Với `load`, snapshot là dữ liệu sau load. Ngữ nghĩa không nhất quán giữa các tool.

Xác minh (probe): load 3 dòng → filter còn 2 dòng → `restore_to_operation(op_filter)` trả về **3 dòng**, tức trạng thái trước filter, không phải sau.

### BUG-05 — `restore_to_operation` xoá nhánh redo (medium)

Theo plan, chỉ mutation mới được cắt nhánh redo. `restore_to_operation` hiện `redo_stack.clear()`, làm mất khả năng redo sau khi chỉ xem lại lịch sử.

Xác minh (đọc): `history_manager.py` dòng 351.

## 2. Auto-save

### BUG-06 — Auto-save không bao giờ chạy từ mutation path (critical)

`CSVSession.trigger_auto_save_if_needed()` được định nghĩa nhưng **không được gọi ở bất kỳ đâu** trong `src/`. Mọi tool mutation chỉ gọi `session.record_operation(...)`, đặt `metadata["needs_autosave"] = True`, rồi trả về. Không có lần ghi file nào.

Xác minh (probe): load file nguồn → filter → chờ 200 ms → file nguồn **không đổi**; `needs_autosave` vẫn `True`. Gọi `trigger_auto_save_if_needed()` thủ công thì file mới đổi.

Vi phạm plan §8: "Auto-save được gọi thực sự từ mutation path".

### BUG-07 — Auto-save mặc định bật với overwrite (critical)

`AutoSaveConfig.__init__` mặc định `enabled=True`, `mode=AFTER_OPERATION`, `strategy=OVERWRITE`. Nếu auto-save được nối đúng, mọi mutation sẽ ghi đè file nguồn mà người dùng không yêu cầu.

Xác minh (probe): `CSVSession()` mới có `enabled=True`, `mode=after_operation`, `strategy=overwrite`.

Plan §3 yêu cầu: session mới **mặc định tắt** auto-save; overwrite phải bật tường minh.

### BUG-08 — `disable_auto_save` không tắt được (high)

`CSVSession.disable_auto_save()` đặt `self.auto_save_config.enabled = False`, nhưng `AutoSaveManager` giữ **tham chiếu tới cùng object config**, nên thực tế tắt được. Tuy nhiên test `test_enable_disable_auto_save` fail vì `configure_auto_save` tạo config mới qua `AutoSaveConfig.from_dict`, và `from_dict` mặc định `enabled=False` khi thiếu khoá — hành vi không nhất quán với `__init__` mặc định `True`.

Xác minh (test): `test_enable_disable_auto_save` fail với `assert True is False`.

### BUG-09 — `AutoSaveConfig.from_dict` và `__init__` mặc định khác nhau (medium)

`__init__` mặc định `enabled=True`, `mode=AFTER_OPERATION`, `strategy=OVERWRITE`. `from_dict` mặc định `enabled=False`, `mode="disabled"`, `strategy="backup"`. Cùng một class, hai bộ mặc định.

Xác minh (đọc): `auto_save.py` dòng 39–41 so với 82–84.

### BUG-10 — `record_operation` nhận string làm hỏng history (high)

`record_operation` gọi `operation_type.value`, nên truyền string sẽ `AttributeError`. Test hiện tại truyền string và fail.

Xác minh (test): 6 test trong `test_auto_save.py` fail với `'str' object has no attribute 'value'`.

### BUG-11 — Periodic save không được khởi động khi bật qua `configure_auto_save` (medium)

`enable_auto_save` gọi `start_periodic_save`, nhưng `start_periodic_save` chỉ tạo task khi `mode` là `PERIODIC`/`HYBRID`. Nếu đổi mode sau đó mà không gọi lại `enable_auto_save`, task không được tạo. Không có đường cập nhật mode khi đang chạy.

Xác minh (đọc): `csv_session.py` dòng 219–221, `auto_save.py` dòng 109–113.

### BUG-12 — `_save_callback` không atomic, không kiểm tra conflict (critical)

`_save_callback` ghi trực tiếp bằng `df.to_csv(file_path, ...)`, không temp file, không replace, không fingerprint, không kiểm tra file bị sửa ngoài. Hai session cùng đích ghi sẽ ghi đè lẫn nhau.

Xác minh (đọc): `csv_session.py` dòng 159–191.

### BUG-13 — `_save_callback` không tạo thư mục cha cho mọi strategy (medium)

`_save_callback` có `file_path.parent.mkdir(parents=True, exist_ok=True)`, nhưng `export_csv` thì không. Hành vi không nhất quán giữa auto-save và export.

Xác minh (probe): `export_csv` tới thư mục không tồn tại trả `Cannot save file into a non-existent directory`.

## 3. History persistence

### BUG-14 — `_save_history` ghi lại toàn bộ snapshot mỗi thao tác (critical)

Mỗi `add_operation` gọi `_save_history`, và `_save_history` duyệt **toàn bộ** history rồi `pickle.dump` lại **mọi** snapshot. Chi phí O(n²) theo số thao tác và kích thước dữ liệu.

Xác minh (probe): `snapshot_interval=1`, DataFrame 2.000 dòng — 20 thao tác 21,5 ms; 40 thao tác 69,5 ms; 80 thao tác 261,7 ms. Tăng siêu tuyến tính rõ rệt.

### BUG-15 — Snapshot dùng pickle, không có schema/version (high)

Snapshot là `pickle.dump(DataFrame)`. Không có version, không kiểm tra dtype, không an toàn khi đọc từ nguồn không tin cậy. Plan §3 cấm đọc pickle cũ trong executable Rust.

Xác minh (đọc): `history_manager.py` dòng 166–170.

### BUG-16 — `_load_history` nuốt lỗi và trả history rỗng (medium)

`_load_history` bọc toàn bộ trong `try/except` chỉ log lỗi. Checkpoint hỏng dẫn tới history rỗng im lặng, không báo cho client.

Xác minh (đọc): `history_manager.py` dòng 147–148.

### BUG-17 — `_save_history` nuốt lỗi ghi (medium)

Tương tự, lỗi ghi history chỉ log. Mutation vẫn báo thành công dù history không bền vững.

Xác minh (đọc): `history_manager.py` dòng 186–187.

### BUG-18 — Trim history không dọn snapshot khi `current_index` âm (medium)

Khi `len(history) > max_history`, code `pop(0)` và `current_index -= 1`, có thể đưa `current_index` về -1 trong khi vẫn còn history. Snapshot của entry bị bỏ chỉ được xoá nếu `data_snapshot is not None`.

Xác minh (đọc): `history_manager.py` dòng 229–237.

## 4. Session lifecycle

### BUG-19 — TTL cleanup không bao giờ chạy tự động (high)

`cleanup_marked_sessions()` được định nghĩa nhưng **không được gọi** ở đâu. Session hết hạn chỉ bị đánh dấu vào `sessions_to_cleanup`, không bị xoá. RAM tích luỹ.

Xác minh (đọc + grep): không có caller trong `src/`.

### BUG-20 — Eviction không gọi `clear()` (high)

`create_session` khi vượt `max_sessions` xoá session cũ nhất bằng `del self.sessions[...]` trực tiếp, **không** gọi `await session.clear()`. Periodic task và history manager của session bị bỏ không được dừng/dọn.

Xác minh (đọc): `csv_session.py` dòng 387–390.

### BUG-21 — `remove_session` là async nhưng nhiều nơi gọi không await (high)

`SessionManager.remove_session` là `async`, nhưng `tests/conftest.py` và `test_basic.py` gọi `manager.remove_session(...)` không `await`. Session không bị xoá, gây rò rỉ giữa test.

Xác minh (test): `test_session_cleanup` fail — session vẫn tồn tại sau khi gọi remove.

### BUG-22 — `list_sessions` bỏ qua session chưa load dữ liệu (low)

`list_sessions` lọc `if session.df is not None`. Session vừa tạo nhưng chưa load không hiện trong danh sách, dù vẫn chiếm slot `max_sessions`.

Xác minh (probe): `SessionManager` với 1 session rỗng → `list_sessions()` trả 0.

### BUG-23 — `health_check` đếm cả session hết hạn (low)

`health_check` dùng `len(session_manager.sessions)`, gồm cả session đã hết TTL nhưng chưa dọn. Số liệu không phản ánh session còn dùng được.

Xác minh (đọc): `server.py` dòng 32.

## 5. Transformations

### BUG-24 — `filter_rows` mode `or` bắt đầu từ mask toàn `True` (critical)

`mask = pd.Series([True] * len(df))`, rồi với mode khác `and` thì `mask = mask | condition_mask`. Vì mask khởi đầu toàn `True`, OR luôn trả về **toàn bộ** dòng.

Xác minh (probe): 4 dòng, filter `a==1 OR a==2` → `rows_after: 4`, `rows_filtered: 0`.

### BUG-25 — `filter_rows` mode không hợp lệ bị coi là `or` (medium)

Chỉ `mode == "and"` được xử lý; mọi giá trị khác rơi vào nhánh `else` (OR). `mode="xor"` không báo lỗi.

Xác minh (probe): `mode="xor"` trả `rows_after: 3` trên 3 dòng.

### BUG-26 — `fill_missing_values` forward/backward hỏng trên pandas 3.x (high)

Dùng `fillna(method="ffill")`/`fillna(method="bfill")`, đã bị loại bỏ ở pandas 3.x.

Xác minh (probe): cả `forward` và `backward` trả `NDFrame.fillna() got an unexpected keyword argument 'method'`.

### BUG-27 — `fill_missing_values` drop không reset index (medium)

`dropna` giữ index gốc, trong khi `filter_rows`/`sort_data`/`remove_duplicates` đều `reset_index(drop=True)`. Địa chỉ dòng không nhất quán giữa các tool.

Xác minh (probe): 3 dòng index `[0,1,2]`, drop dòng null → index `[0,2]`.

### BUG-28 — `change_column_type` sang `str` biến null thành chuỗi `"nan"` (high)

`df[column].astype(str)` chuyển `NaN` thành `"nan"`. Tương tự `update_column` với `upper`/`lower`/`strip`/`replace`/`extract`/`split` đều `astype(str)` trước.

Xác minh (probe): `["x", None]` → `["x", "nan"]` sau cast `str`; `["a.b", None, "c.d"]` → `["a-b", "nan", "c-d"]` sau replace.

### BUG-29 — `change_column_type` sang `bool` luôn `True` cho chuỗi (high)

`astype(bool)` trên chuỗi không rỗng luôn `True`, kể cả `"false"`.

Xác minh (probe): `["true","false","yes"]` → `[True, True, True]`.

### BUG-30 — `add_column` formula chạy `df.eval` không qua `validate_expression` (critical)

`add_column` gọi `df.eval(formula)` trực tiếp. `validate_expression` tồn tại trong `utils/validators.py` nhưng **không được gọi**. `df.eval` chặn `__import__` nhưng vẫn là bề mặt thực thi biểu thức tùy ý trong ngữ cảnh pandas.

Xác minh (probe): `a + b` OK; `__import__('os').system(...)` bị chặn bởi pandas; nhưng `a.sum()`, `a.mean()` chạy được và trả scalar broadcast — không nằm trong tập biểu thức an toàn dự kiến.

### BUG-31 — `add_column` formula không hỗ trợ lambda/if-expression (high)

Docstring và test integration dùng `formula="lambda row: ..."`, nhưng `df.eval` không hỗ trợ `lambda` hay `IfExp`.

Xác minh (probe): `a if a > 1 else 0` → `NotImplementedError: 'IfExp' nodes are not implemented`.

### BUG-32 — `group_by_aggregate` thay bảng nhưng không có đường quay lại đúng (critical)

Tool thay `session.df` bằng bảng group. Vì BUG-01, `undo` sau group không khôi phục đúng bảng trước group.

Xác minh (probe): 3 dòng `g,v` → group còn 2 dòng `g,v_sum` → `undo` trả 3 dòng `g,v` (đúng trong trường hợp này vì snapshot `load` trùng), nhưng với nhiều thao tác trước đó sẽ sai.

### BUG-33 — `update_column` `split` với `value` không phải int bị bỏ qua (low)

`split` chỉ dùng `value` khi `isinstance(value, int)`; nếu không, luôn lấy phần tử 0.

Xác minh (đọc): `transformations.py` dòng 557–565.

## 6. Analytics

### BUG-34 — `get_statistics` trả lỗi khi mọi cột numeric đều null (medium)

`select_dtypes(include=[np.number])` loại cột toàn null, dẫn tới `numeric_df.empty` và lỗi `No numeric columns found`, dù cột đó là numeric theo schema.

Xác minh (probe): DataFrame `{"a":[None,None,None]}` → `{'success': False, 'error': 'No numeric columns found'}`.

### BUG-35 — `get_value_counts` gộp null với chuỗi `"NaN"` (high)

Khoá được tạo bằng `str(value) if not pd.isna(value) else "NaN"`. Giá trị chuỗi thật `"NaN"` trùng khoá với null.

Xác minh (probe): `["NaN","x",None,"x"]` → `{'x': 2, 'NaN': 1}`, `unique_values: 3` — null và `"NaN"` bị gộp.

### BUG-36 — `detect_outliers` dùng index gốc làm địa chỉ dòng (medium)

`outlier_indices = df.index[outlier_mask].tolist()` trả index gốc, không phải vị trí 0-based. Sau `fill_missing_values(drop)` index không reset, nên địa chỉ không khớp với các tool khác.

Xác minh (probe): index `[10..14]` → `outlier_indices: [14]`.

### BUG-37 — `get_correlation_matrix` bỏ cột hằng khỏi output nhưng vẫn giữ trong `columns_analyzed` (medium)

Cột hằng cho `NaN` correlation; code bỏ qua giá trị `NaN` nhưng vẫn liệt kê cột trong `columns_analyzed`.

Xác minh (probe): cột `b` hằng → `correlation_matrix['b'] = {}` nhưng `columns_analyzed` vẫn có `b`.

### BUG-38 — `profile_data` gọi lại `get_correlation_matrix`/`detect_outliers` tạo thêm entry history (medium)

`profile_data` gọi hai tool con, mỗi tool gọi `record_operation`, nên một lần `profile_data` tạo 3 entry và có thể cắt redo 3 lần.

Xác minh (đọc): `analytics.py` dòng 672, 678.

## 7. Validation

### BUG-39 — `find_anomalies` dùng `set` cho `affected_rows` rồi cắt 1000 (medium)

`affected_rows` là `set`, sau đó `list(...)[:1000]`. Thứ tự không xác định, kết quả không tái lập giữa các lần chạy.

Xác minh (đọc): `validation.py` dòng 614, 786.

### BUG-40 — `find_anomalies` tính `anomaly_score` sai (medium)

`anomaly_cells = len(affected_rows) * len(affected_columns)` giả định mọi ô giao nhau đều bất thường, phóng đại mức độ.

Xác minh (đọc): `validation.py` dòng 792–796.

### BUG-41 — `validate_schema` nhận `type` không khớp test/docstring (medium)

Docstring dùng `"int"`, `"float"`, `"str"`, `"bool"`, `"datetime"`. Test integration dùng `"string"`, `"numeric"`. `"string"`/`"numeric"` không khớp nhánh nào nên **không được kiểm tra**, im lặng bỏ qua.

Xác minh (đọc): `validation.py` dòng 81–90 so với `test_integration.py` dòng 259–264.

### BUG-42 — `check_data_quality` trả `metrics` trong test nhưng code không tạo (high)

Test integration đọc `result["quality_results"]["metrics"]`, nhưng implementation không có khoá `metrics`.

Xác minh (đọc): `validation.py` dòng 276–281 so với `test_integration.py` dòng 280.

## 8. I/O và export

### BUG-43 — `export_csv` gọi thẳng với string format sẽ lỗi (high)

`export_csv` implementation so sánh `format == ExportFormat.CSV`. Nếu truyền string `"csv"`, mọi so sánh sai và rơi vào nhánh `else` trả lỗi, hoặc `extensions[format]` ném `TypeError`. Wrapper MCP che lỗi này bằng cách convert trước.

Xác minh (probe): gọi implementation với string → `TypeError: 'NoneType' object is not subscriptable`.

### BUG-44 — `export_csv` không tạo thư mục cha (medium)

Khác với `_save_callback`, `export_csv` không `mkdir`.

Xác minh (probe): export tới `nodir/out.csv` → `Cannot save file into a non-existent directory`.

### BUG-45 — `export_csv` ghi trực tiếp, không atomic, không conflict check (critical)

`df.to_csv(file_path, ...)` ghi đè trực tiếp. Không temp file, không fingerprint, không kiểm tra file bị sửa ngoài.

Xác minh (đọc): `io_operations.py` dòng 284–297.

### BUG-46 — `load_csv_from_content` với `has_header=False` trả lỗi validation (high)

Pandas tạo cột tên integer `0, 1, ...`. `OperationResult.columns_affected` khai báo `list[str]`, nên pydantic từ chối.

Xác minh (probe): `has_header=False` → `2 validation errors for OperationResult ... Input should be a valid string`.

### BUG-47 — `load_csv` trả `preview` toàn bộ dữ liệu (high)

`data.preview = df.to_dict("records")` trả **mọi** dòng, không phải preview. Với file lớn, response MCP phình rất lớn.

Xác minh (đọc): `io_operations.py` dòng 94.

### BUG-48 — `load_csv_from_url` không giới hạn bytes/timeout (high)

`pd.read_csv(url, ...)` tải trực tiếp, không timeout, không giới hạn kích thước thực nhận.

Xác minh (đọc): `io_operations.py` dòng 138.

### BUG-49 — `validate_file_path` chặn `~` và `..` nhưng không sandbox thư mục gốc (medium)

Chỉ chặn chuỗi `..` và tiền tố `~`. Đường dẫn tuyệt đối bất kỳ vẫn được chấp nhận nếu extension hợp lệ.

Xác minh (probe): `/etc/passwd` bị chặn vì extension; nhưng `/Users/.../bất_kỳ.csv` sẽ được chấp nhận.

### BUG-50 — `export_csv` với `format` không hợp lệ trả lỗi muộn (low)

`ExportFormat(format)` ném `ValueError` ở wrapper trước khi vào implementation, nhưng implementation cũng có nhánh `else` không bao giờ chạm tới.

Xác minh (đọc): `server.py` dòng 159.

## 9. Server, transport, CLI

### BUG-51 — HTTP mặc định bind `0.0.0.0` (critical)

CLI mặc định `--host 0.0.0.0`, mở server ra mọi interface. Plan §3 yêu cầu chỉ loopback.

Xác minh (đọc): `server.py` dòng 616.

### BUG-52 — Không kiểm tra `Origin` cho HTTP (high)

Không có middleware kiểm tra `Origin`. Bất kỳ trang web nào cũng có thể gọi server local.

Xác minh (đọc): `server.py` dòng 633–636.

### BUG-53 — `health_check` lỗi khi gọi ngoài MCP session (medium)

`await ctx.info(...)` ném `RuntimeError` khi không có MCP session, rồi bị bắt và trả `success: false`.

Xác minh (probe): gọi `mcp.call_tool("health_check", {})` trực tiếp → `RuntimeError: session is not available`.

### BUG-54 — Không có kiểm tra trùng tên tool khi đăng ký (medium)

FastMCP tự xử lý trùng tên, nhưng project không có điểm kiểm tra chung trước khi chèn route. Plan §5 yêu cầu dừng khởi động nếu trùng.

Xác minh (đọc): `server.py` không có logic kiểm tra.

### BUG-55 — `data_operations.py` chỉ re-export, gây nhầm lẫn (low)

File 3 dòng, không có logic, nhưng nằm trong danh sách module.

Xác minh (đọc).

## 10. Test suite hiện tại

Chạy `.venv/bin/python -m pytest -q` trên baseline: **8 failed, 29 passed, 4 errors**.

| Test | Lỗi | Bug liên quan |
| --- | --- | --- |
| `test_auto_save.py::test_session_with_auto_save_disabled` | `'str' object has no attribute 'value'` | BUG-10 |
| `test_auto_save.py::test_session_with_auto_save_after_operation` | như trên | BUG-10 |
| `test_auto_save.py::test_versioned_save_strategy` | như trên | BUG-10 |
| `test_auto_save.py::test_max_backups_cleanup` | như trên | BUG-10 |
| `test_auto_save.py::test_hybrid_mode` | như trên | BUG-10 |
| `test_auto_save.py::test_different_export_formats` | như trên | BUG-10 |
| `test_auto_save.py::test_enable_disable_auto_save` | `assert True is False` | BUG-08, BUG-09 |
| `test_basic.py::TestSessionManager::test_session_cleanup` | session vẫn tồn tại | BUG-21 |
| `test_integration.py::test_transformations` | fixture `session_id` không tồn tại | test sai, không phải bug source |
| `test_integration.py::test_analytics` | như trên | test sai |
| `test_integration.py::test_validation` | như trên | test sai |
| `test_integration.py::test_export` | như trên | test sai |

Bốn `ERROR` ở `test_integration.py` là do file này là script chạy tay, không phải pytest test (hàm nhận `session_id` như fixture). Không dùng làm oracle.

## 12. Bug bổ sung — rà soát mở rộng

Đợt rà soát sau khi plan mở rộng phát hiện thêm các lỗi dưới đây. Tất cả xác minh bằng **đọc source** (không probe).

> **Nguồn chuẩn:** bảng known bugs ở [Phase 0](../phases/phase-0-contract-baseline.md#known-bugs-và-fixture) là danh sách kiểm kê chuẩn. Tài liệu này mở rộng chi tiết kỹ thuật và ánh xạ bug → fixture. Khi hai nơi khác nhau, Phase 0 thắng.

### 12.0 Bug bổ sung từ bảng Phase 0

**BUG-77 — Statistical anomaly với null gây lỗi Boolean index (critical)**

`find_anomalies`: `col_data = df[col].dropna()` rồi `z_scores = np.abs((col_data - col_data.mean()) / col_data.std())`. `z_scores` có độ dài bằng số giá trị **không null**, nhưng dòng kế tiếp dùng `df.index[z_scores > z_threshold]` với `df.index` **đầy đủ**. Lệch độ dài → `IndexError`/Boolean index sai.

Xác minh (đọc): `validation.py` dòng 625–632.

**BUG-78 — `find_anomalies` nhận method lạ và sensitivity ngoài [0,1] (high)**

`methods` là list; entry không khớp `statistical`/`pattern`/`missing` bị **bỏ qua im lặng**. `sensitivity` không được validate, dùng trực tiếp trong số học. `methods=["typo"]` trả `success: true` với 0 anomaly.

Xác minh (đọc): `validation.py` dòng 610–611, 620, 629–630, 638, 677.

**BUG-79 — Điểm anomaly tính từ dữ liệu đã cắt mẫu (medium)**

`affected_rows` bị cắt còn 1000 phần tử, rồi `anomaly_cells = len(affected_rows) * len(affected_columns)`. Điểm số phụ thuộc mẫu đã cắt, không phải kết quả đầy đủ. Bảng 0 dòng chia cho 0.

Xác minh (đọc): `validation.py` dòng 786, 792–796.

**BUG-80 — Quality tham chiếu cột thiếu bị bỏ qua, trả 100/Excellent (high)**

`check_data_quality` rule `uniqueness`: `if column and column in df.columns:` — cột không tồn tại thì **không** vào nhánh, `score_count` không tăng, `overall_score` giữ 100.0 → `Excellent`.

Xác minh (đọc): `validation.py` dòng 370–406, 536–548.

**BUG-81 — Schema rule sai kiểu cột bị bỏ qua, vẫn `is_valid=true` (high)**

`validate_schema`: khối `pattern` chỉ chạy khi cột là object/string. Rule regex trên cột số bị **bỏ qua hoàn toàn**, không sinh lỗi, `is_valid` vẫn `true`.

Xác minh (đọc): `validation.py` dòng 143–164, 226.

### 12.1 History, retention, recovery

**BUG-56 — Retention khiến mọi thao tác sau ngưỡng đều tạo snapshot (high)**

`take_snapshot = len(self.history) % self.snapshot_interval == 0`. Khi history đã đầy `max_history=100` và `snapshot_interval=5`, `len(history)` bị ghim ở 100, mà `100 % 5 == 0`, nên **mọi** thao tác sau đó đều chụp snapshot. Chi phí snapshot tăng vọt đúng lúc history dài nhất.

Xác minh (đọc): `history_manager.py` dòng 208–212, 229–231.

**BUG-57 — Nạp lại từ content/URL giữ đích overwrite cũ (high)**

`load_data` chỉ cập nhật `auto_save_manager.original_file_path` khi `file_path` truthy. Nạp file A rồi nạp từ content (`file_path=None`) vẫn giữ đích overwrite là A. Mutation sau đó ghi đè A.

Xác minh (đọc): `csv_session.py` dòng 88–98.

**BUG-58 — Bật periodic hai lần để lại timer cũ chạy (high)**

`enable_auto_save` tạo `AutoSaveManager` **mới** mỗi lần gọi, không dừng `periodic_task` của manager cũ. Bật periodic hai lần rồi disable chỉ dừng timer mới; timer cũ vẫn ghi.

Xác minh (đọc): `csv_session.py` dòng 208–229, `auto_save.py` dòng 109–124.

**BUG-59 — Redo mất sau khi nạp lại history từ JSON (high)**

`_load_history` nạp `history` và `current_index` nhưng **không** nạp `redo_stack`. Session recovery mất khả năng redo.

Xác minh (đọc): `history_manager.py` dòng 112–148.

**BUG-60 — `clear_history` không xoá số đếm legacy (medium)**

`clear_history` chỉ xoá `history_manager`; `operations_history` (legacy) còn nguyên. `get_info` đọc `len(self.operations_history)`, nên `operations_count` vẫn bằng 1 sau clear.

Xác minh (đọc): `csv_session.py` dòng 115, 358–370; `history_manager.py` dòng 363–384.

**BUG-61 — Undo sau `clear_history` báo lỗi và giữ bảng đã lọc (high)**

Sau clear, `current_index=-1`. Filter kế tiếp đưa `current_index=0`. Undo lùi về -1, vòng tìm snapshot `range(-1,-1,-1)` không chạy → `snapshot=None` → trả `No snapshot available`, bảng vẫn là kết quả filter. Không có mốc khôi phục sau clear.

Xác minh (đọc): `history_manager.py` dòng 254–280.

### 12.2 Session lifecycle và cấu hình

**BUG-62 — Load với session ID không tồn tại vẫn tạo session mới (high)**

`get_or_create_session`: nếu có `session_id` nhưng không tìm thấy, rơi xuống `create_session()`. Client gõ sai ID nhận session mới thay vì lỗi.

Xác minh (đọc): `csv_session.py` dòng 435–443.

**BUG-63 — Load lỗi parse vẫn chiếm một session (high)**

`load_csv` gọi `get_or_create_session` **trước** `pd.read_csv`. File rỗng hoặc lỗi parse vẫn để lại session trong registry, chiếm quota.

Xác minh (đọc): `io_operations.py` dòng 52–72.

**BUG-64 — Giới hạn runtime và biến môi trường không nhất quán (high)**

`SessionManager` hard-code `max_sessions=100`, `ttl_minutes=60`. `get_server_info` đọc `CSV_MAX_FILE_SIZE`/`CSV_SESSION_TIMEOUT` từ env. `health_check` đọc `session_manager.max_sessions`/`ttl_minutes`. Đặt env không thực thi giới hạn; info và health báo số khác nhau.

Xác minh (đọc): `csv_session.py` dòng 376–381; `server.py` dòng 42–43, 92–93.

**BUG-65 — Cấu hình số không hợp lệ làm `get_server_info` lỗi (medium)**

`int(os.getenv("CSV_MAX_FILE_SIZE", "1024"))` ném `ValueError` khi biến không phải số, thay vì từ chối khi khởi động.

Xác minh (đọc): `server.py` dòng 92–93.

**BUG-66 — Capabilities công bố tên tool không tồn tại (medium)**

`get_server_info` liệt kê `correlation_matrix` và `value_counts`, nhưng tên đăng ký thật là `get_correlation_matrix` và `get_value_counts`. Client tin metadata sẽ gọi sai tên.

Xác minh (đọc): `server.py` dòng 80–88 so với danh sách đăng ký.

### 12.3 Transformations

**BUG-67 — Filter sau drop null mất dòng khớp do lệch index (critical)**

`fill_missing_values(drop)` dùng `dropna` **không** reset index. `filter_rows` tạo `mask = pd.Series([True] * len(df))` với RangeIndex mặc định, rồi `df[mask]` căn theo index. Index không liên tiếp làm mask lệch, bỏ mất dòng thoả điều kiện.

Xác minh (đọc): `transformations.py` dòng 41, 87, 453–454.

**BUG-68 — Rename tạo tên cột trùng vẫn thành công (high)**

`rename_columns` gọi `df.rename(columns=mapping)` không kiểm tra duy nhất. Đổi `a → b` khi đã có `b` cho hai cột cùng tên `b`. Resource JSON chỉ giữ một giá trị nhưng shape vẫn báo hai cột.

Xác minh (đọc): `transformations.py` dòng 237.

### 12.4 Validation

**BUG-69 — Quality trên bảng 0 dòng trả score NaN (high)**

`completeness = 1 - (df[col].isna().sum() / len(df))` với `len(df)=0` cho `0/0` → NaN. `overall_score` thành NaN, không serialize được bằng JSON nghiêm ngặt, nhưng tool vẫn báo `success: true`.

Xác minh (đọc): `validation.py` dòng 306, 536–537.

**BUG-70 — Rule quality lạ bị bỏ qua, trả 100/Excellent (high)**

Vòng lặp chỉ xử lý `completeness`, `duplicates`, `uniqueness`, `data_types`, `outliers`, `consistency`. `type=typo` rơi qua mọi nhánh, `score_count=0`, `overall_score` giữ 100.0 → `Excellent` dù `checks` rỗng.

Xác minh (đọc): `validation.py` dòng 296–548.

### 12.5 I/O, export, retention file

**BUG-71 — Hai export trong cùng một giây trùng đường dẫn (high)**

Tên tự sinh dùng `strftime("%Y%m%d_%H%M%S")` (độ phân giải giây). Hai lượt export trong cùng giây ghi cùng file, lượt sau đè lượt trước. Backup/versioned dùng cùng mẫu timestamp.

Xác minh (đọc): `io_operations.py` dòng 261–275; `auto_save.py` dòng 190–198.

**BUG-72 — Overwrite sai định dạng ghi JSON vào file nguồn .csv (critical)**

`_save_callback` với strategy overwrite dùng `original_file_path` và `config.format`. Nếu config `format=json` còn nguồn là `.csv`, nó ghi JSON vào file `.csv` và báo thành công. Bytes nguồn bị phá.

Xác minh (đọc): `csv_session.py` dòng 159–191, `auto_save.py` dòng 179–188.

**BUG-73 — Dọn backup xoá file ngoài danh sách (critical)**

`_cleanup_old_backups` glob `*{session_id}*` trong `backup_dir` dùng chung rồi xoá file cũ nhất vượt `max_backups`. Một file ghi chú có tên chứa session ID cũng bị xoá.

Xác minh (đọc): `auto_save.py` dòng 203–227.

**BUG-74 — `export_history` format lạ trả success mà không tạo file (medium)**

`export_history` chỉ xử lý `json` và `csv`; format khác không làm gì nhưng vẫn `return True`.

Xác minh (đọc): `history_manager.py` dòng 386–422.

### 12.6 Resource và JSON

**BUG-75 — Resource data trả toàn bộ bảng, không giới hạn (high)**

`csv://{session_id}/data` trả `session.df.to_dict("records")` cho **toàn bộ** DataFrame, không trần dòng/byte. Bảng lớn làm phản hồi phình không kiểm soát.

Xác minh (đọc): `server.py` dòng 537–541.

**BUG-76 — Số không hữu hạn serialize khác nhau giữa tool và resource (high)**

Tool preview đi qua đường serialize của FastMCP (inf → `null`), còn resource data phát token `Infinity`. Cùng một giá trị, hai biểu diễn JSON khác nhau; `Infinity` không hợp lệ với JSON nghiêm ngặt.

Xác minh (đọc): `server.py` dòng 537–541 so với đường trả tool.

**BUG-82 — README dùng cú pháp công thức không hợp lệ (medium)**

`README.md` dòng 161 hướng dẫn `add_column(name="quarter", formula="Q{(month-1)//3 + 1}")`. Đây là cú pháp f-string, không phải biểu thức `df.eval`; chạy thực tế sẽ lỗi. Tài liệu hướng dẫn người dùng vào đường hỏng.

Xác minh (đọc): `README.md` dòng 161 so với `transformations.py` dòng 278.

**BUG-83 — Test integration dùng `lambda` cho công thức (medium)**

`tests/test_integration.py` dòng 184 dùng `formula="lambda row: ..."`. `df.eval` không hỗ trợ `lambda` hay `IfExp`, nên ví dụ này không chạy được. Đây là lỗi tài liệu/test, không phải tính năng.

Xác minh (đọc + probe): `df.eval("a if a > 1 else 0")` → `NotImplementedError: 'IfExp' nodes are not implemented`.

## 13. Điều hướng

[Mục lục](../README.md) · [Kiểm kê source](source-inventory.md) · [Compatibility matrix](compatibility-matrix.md) · [Behavior contract](behavior-contract.md)
