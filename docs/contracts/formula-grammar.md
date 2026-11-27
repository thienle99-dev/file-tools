# Grammar công thức cột

Trạng thái: chốt cho Phase 0. Đây là ngôn ngữ biểu thức **riêng** của CSV feature, không phải Python.  
Tham chiếu: [Behavior contract](behavior-contract.md#5-công-thức-cột) · [Technical stack §5](../technical-stack.md#regex-và-công-thức) · [Known bugs](known-bugs.md).

## 1. Kiểm kê cú pháp đang dùng

Rà soát toàn bộ source, docs và test của checkout Python:

| Nguồn | Cú pháp | Chạy được với `df.eval`? |
| --- | --- | --- |
| `transformations.py` docstring | `col1 + col2` | Có |
| `docs/docs/tutorials/quickstart.md` | `quantity * price` | Có |
| `README.md` | `Q{(month-1)//3 + 1}` | **Không** — đây là f-string, không phải biểu thức |
| `tests/test_integration.py` | `lambda row: 'High' if ... else ...` | **Không** — `lambda` và `IfExp` không được hỗ trợ |

Kết luận: chỉ **một** cú pháp trong tài liệu thực sự chạy được. Hai cú pháp còn lại là lỗi tài liệu, không phải tính năng.

## 2. Hành vi thực tế của `df.eval`

Đã xác minh trên pandas 3.1.0:

| Biểu thức | Kết quả |
| --- | --- |
| `a + b` | OK, trả cột |
| `a * 2` | OK, trả cột |
| `a > 1` | OK, trả boolean |
| `a.sum()` | OK, trả **scalar broadcast** — không phải giá trị từng dòng |
| `a.mean()` | OK, scalar broadcast |
| `a.str.len()` | Lỗi `AttributeError` |
| `a @ b` | Lỗi `SyntaxError` |
| `a if a > 1 else 0` | Lỗi `NotImplementedError: 'IfExp' nodes are not implemented` |
| `__import__('os').system(...)` | Bị pandas chặn |

Vấn đề nghiêm trọng: `a.sum()` chạy được và trả **một giá trị lặp lại cho mọi dòng**. Người dùng gõ nhầm sẽ nhận cột sai mà không có lỗi. Đây là lý do phải chốt grammar đóng thay vì để `df.eval` tự do.

## 3. Grammar đề xuất

```
expr           := or_expr
or_expr        := and_expr ( "or" and_expr )*
and_expr       := not_expr ( "and" not_expr )*
not_expr       := "not" not_expr | comparison
comparison     := additive ( ( "==" | "!=" | "<" | "<=" | ">" | ">=" ) additive )?
additive       := multiplicative ( ( "+" | "-" ) multiplicative )*
multiplicative := unary ( ( "*" | "/" | "%" ) unary )*
unary          := "-" unary | primary
primary        := number
                | string
                | column_ref
                | function_call
                | "(" expr ")"
function_call  := ident "(" [ expr ( "," expr )* ] ")"
column_ref     := ident | "`" ident "`"
number         := [0-9]+ ( "." [0-9]+ )?
string         := '"' [^"]* '"' | "'" [^']* "'"
ident          := [A-Za-z_][A-Za-z0-9_]*
```

Ghi chú:

- Tên cột có ký tự đặc biệt (dấu cách, dấu chấm, tiếng Việt) phải bọc trong backtick: `` `tổng tiền` ``.
- Không có gán, không có thuộc tính, không có subscript, không có lambda.
- Không có `@` (matmul), không có `**` (luỹ thừa) trong tập đầu.

## 4. Hàm hỗ trợ

Danh sách **đóng**. Gọi hàm ngoài danh sách trả lỗi.

| Nhóm | Hàm | Ghi chú |
| --- | --- | --- |
| Số | `abs(x)`, `round(x)`, `round(x, n)`, `min(a, b)`, `max(a, b)` | `min`/`max` hai tham số, không phải aggregate |
| Chuỗi | `len(s)`, `upper(s)`, `lower(s)`, `trim(s)` | Chỉ trên cột chuỗi |
| Null | `is_null(x)`, `coalesce(a, b)` | `coalesce` trả `b` khi `a` null |
| Điều kiện | `if(cond, a, b)` | **Hàm**, thay cho `IfExp` Python |

Không hỗ trợ: `sum`, `mean`, `count`, `std` và mọi aggregate. Aggregate thuộc `group_by_aggregate`, không thuộc công thức cột.

## 5. Null và dtype

| Quy tắc | Hành vi |
| --- | --- |
| Null lan truyền | `null + 1 = null`, `null > 1 = null` |
| `is_null(x)` | Trả boolean, không null |
| `coalesce(a, b)` | Trả `b` khi `a` null |
| `if(cond, a, b)` | `cond` null → trả null |
| Chia cho 0 | Trả null, không lỗi |
| Dtype kết quả | Số học → float; so sánh → boolean; chuỗi → string |

Dtype kết quả phải chốt bằng fixture, không suy ra từ pandas.

## 6. Lỗi

| Mã | Khi nào |
| --- | --- |
| `unsupported_expression` | Cú pháp ngoài grammar, kèm vị trí |
| `unknown_function` | Gọi hàm ngoài danh sách §4 |
| `unknown_column` | Tham chiếu cột không tồn tại |
| `type_mismatch` | Ví dụ `upper()` trên cột số |

Mọi lỗi **không** được đổi bảng hoặc tạo revision.

## 7. Fixture

| ID | Biểu thức | Expected |
| --- | --- | --- |
| F-19a | `a + b` | Cột tổng, dtype float |
| F-19b | `a * 2` | Cột nhân đôi |
| F-19c | `a > 1` | Cột boolean |
| F-19d | `if(a > 1, "high", "low")` | Cột chuỗi |
| F-19e | `coalesce(a, 0)` | Null thành 0 |
| F-19f | `upper(s)` | Chuỗi in hoa |
| F-19g | `` `tổng tiền` * 2 `` | Tên cột có dấu cách + tiếng Việt |
| F-20a | `a if a > 1 else 0` | `unsupported_expression` |
| F-20b | `lambda row: 1` | `unsupported_expression` |
| F-20c | `a.sum()` | `unknown_function` |
| F-20d | `Q{(month-1)//3 + 1}` | `unsupported_expression` |
| F-20e | `a @ b` | `unsupported_expression` |
| F-20f | `nosuchfunc(a)` | `unknown_function` |
| F-20g | `nosuchcol + 1` | `unknown_column` |
| F-21a | `a + 1` với `a` có null | Null lan truyền |
| F-21b | `coalesce(a, 0)` với `a` toàn null | Toàn 0 |
| F-21c | `a / 0` | Null, không lỗi |
| F-21d | `if(is_null(a), 0, a)` | Null thành 0 |

## 8. Khác biệt có chủ đích so với Python

1. **Không dùng `df.eval`.** Thay bằng parser riêng trong `features/csv/engine/expressions.rs`.
2. **Không hỗ trợ `lambda` và `IfExp`.** Dùng hàm `if(...)`.
3. **Không hỗ trợ aggregate trong công thức.** `a.sum()` trả lỗi thay vì scalar broadcast.
4. **Không hỗ trợ f-string.** `Q{...}` trả lỗi.
5. **Tên cột đặc biệt dùng backtick**, không dùng `df["..."]`.

## 9. Điều hướng

[Mục lục](../README.md) · [Behavior contract](behavior-contract.md) · [Known bugs](known-bugs.md) · [Quyết định Phase 0](../decisions/phase-0-decisions.md)
