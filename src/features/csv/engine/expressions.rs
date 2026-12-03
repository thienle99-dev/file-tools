//! Column formula parser following a closed grammar.
//!
//! See `docs/contracts/formula-grammar.md`. Does not use `df.eval`, does not
//! execute arbitrary code. Phase 1 only needs the skeleton; the full parser
//! belongs to Phase 2.

/// Formula parse error.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum FormulaError {
    #[error("unsupported_expression: {0}")]
    Unsupported(String),
    #[error("unknown_function: {0}")]
    UnknownFunction(String),
    #[error("unknown_column: {0}")]
    UnknownColumn(String),
}

/// Functions allowed in formulas (closed list).
pub const ALLOWED_FUNCTIONS: &[&str] = &[
    "abs", "round", "min", "max", "len", "upper", "lower", "trim", "is_null", "coalesce", "if",
];

/// Preliminary check whether a formula stays within the closed grammar.
///
/// Phase 1 only blocks known out-of-grammar constructs. The full parser
/// (tokenizer + AST) belongs to Phase 2.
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

    // Identifiers must be a column or an allowed function.
    // A token followed by `(` is a function call; otherwise it is a column reference.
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
        // Determine whether the token is a function call: the char right after the token is `(`.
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
            // Function name used as a variable: accept so the column error is clearer.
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
