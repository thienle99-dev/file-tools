//! Parser công thức cột theo grammar đóng.
//!
//! Xem `docs/contracts/formula-grammar.md`. Không dùng `df.eval`, không thực
//! thi mã tuỳ ý. Phase 1 chỉ cần khung; parser đầy đủ thuộc Phase 2.

/// Lỗi parse công thức.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum FormulaError {
    #[error("unsupported_expression: {0}")]
    Unsupported(String),
    #[error("unknown_function: {0}")]
    UnknownFunction(String),
    #[error("unknown_column: {0}")]
    UnknownColumn(String),
}

/// Hàm được phép trong công thức (danh sách đóng).
pub const ALLOWED_FUNCTIONS: &[&str] = &[
    "abs", "round", "min", "max", "len", "upper", "lower", "trim", "is_null", "coalesce", "if",
];

/// Kiểm tra sơ bộ công thức có nằm trong grammar đóng không.
///
/// Phase 1 chỉ chặn các cấu trúc đã biết là ngoài grammar. Parser đầy đủ
/// (tokenizer + AST) thuộc Phase 2.
pub fn validate(formula: &str, columns: &[String]) -> Result<(), FormulaError> {
    let lowered = formula.to_ascii_lowercase();

    for (needle, label) in [
        ("lambda", "lambda"),
        ("else", "IfExp"),
        ("@", "matmul"),
        ("{", "f-string"),
        ("[", "subscript"),
    ] {
        if lowered.contains(needle) {
            return Err(FormulaError::Unsupported(label.to_string()));
        }
    }

    // Định danh phải là cột hoặc hàm được phép.
    // Token theo sau dấu `(` là lời gọi hàm; còn lại là tham chiếu cột.
    let tokens: Vec<&str> = lowered
        .split(|c: char| !c.is_alphanumeric() && c != '_')
        .filter(|t| !t.is_empty())
        .collect();
    for (i, token) in tokens.iter().enumerate() {
        if token.chars().next().is_some_and(|c| c.is_ascii_digit()) {
            continue;
        }
        if matches!(*token, "and" | "or" | "not" | "true" | "false") {
            continue;
        }
        // Xác định token có phải lời gọi hàm không: ký tự ngay sau token là `(`.
        let is_call = lowered
            .find(&format!("{token}("))
            .is_some_and(|pos| pos + token.len() < lowered.len());

        if is_call {
            if !ALLOWED_FUNCTIONS.contains(token) {
                return Err(FormulaError::UnknownFunction(token.to_string()));
            }
            continue;
        }
        if ALLOWED_FUNCTIONS.contains(token) {
            // Tên hàm dùng như biến: chấp nhận để báo lỗi cột rõ hơn.
            continue;
        }
        if !columns.iter().any(|c| c.eq_ignore_ascii_case(token)) {
            return Err(FormulaError::UnknownColumn(token.to_string()));
        }
        let _ = i;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cols() -> Vec<String> {
        vec!["a".into(), "b".into()]
    }

    #[test]
    fn accepts_simple_arithmetic() {
        assert!(validate("a + b", &cols()).is_ok());
        assert!(validate("a * 2", &cols()).is_ok());
    }

    #[test]
    fn rejects_lambda() {
        assert!(matches!(
            validate("lambda row: 1", &cols()),
            Err(FormulaError::Unsupported(_))
        ));
    }

    #[test]
    fn rejects_ifexp() {
        assert!(matches!(
            validate("a if a > 1 else 0", &cols()),
            Err(FormulaError::Unsupported(_))
        ));
    }

    #[test]
    fn rejects_unknown_column() {
        assert!(matches!(
            validate("nosuchcol + 1", &cols()),
            Err(FormulaError::UnknownColumn(_))
        ));
    }

    #[test]
    fn rejects_unknown_function_call() {
        assert!(matches!(
            validate("a.sum()", &cols()),
            Err(FormulaError::UnknownFunction(_))
        ));
        assert!(matches!(
            validate("nosuchfunc(a)", &cols()),
            Err(FormulaError::UnknownFunction(_))
        ));
    }

    #[test]
    fn accepts_allowed_function_call() {
        assert!(validate("abs(a)", &cols()).is_ok());
        assert!(validate("coalesce(a, 0)", &cols()).is_ok());
    }
}
