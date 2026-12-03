//! Column formula parser following a closed grammar.
//!
//! See `docs/contracts/formula-grammar.md`. Does not use `df.eval`, does not
//! execute arbitrary code. The parser is a hand-written recursive-descent
//! tokenizer + AST that compiles to a Polars `Expr`.
//!
//! Grammar (closed):
//! ```text
//! expr           := or_expr
//! or_expr        := and_expr ( "or" and_expr )*
//! and_expr       := not_expr ( "and" not_expr )*
//! not_expr       := "not" not_expr | comparison
//! comparison     := additive ( ( "==" | "!=" | "<" | "<=" | ">" | ">=" ) additive )?
//! additive       := multiplicative ( ( "+" | "-" ) multiplicative )*
//! multiplicative := unary ( ( "*" | "/" | "%" ) unary )*
//! unary          := "-" unary | primary
//! primary        := number | string | column_ref | function_call | "(" expr ")"
//! function_call  := ident "(" [ expr ( "," expr )* ] ")"
//! column_ref     := ident | "`" ident "`"
//! ```

use polars::prelude::*;

/// Formula parse error.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum FormulaError {
    #[error("unsupported_expression: {0}")]
    Unsupported(String),
    #[error("unknown_function: {0}")]
    UnknownFunction(String),
    #[error("unknown_column: {0}")]
    UnknownColumn(String),
    #[error("type_mismatch: {0}")]
    TypeMismatch(String),
}

/// Functions allowed in formulas (closed list).
pub const ALLOWED_FUNCTIONS: &[&str] = &[
    "abs", "round", "min", "max", "len", "upper", "lower", "trim", "is_null", "coalesce", "if",
];

// ---------------------------------------------------------------------------
// Tokenizer
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Num(f64),
    Str(String),
    Ident(String),
    Backtick(String),
    Op(&'static str),
    LParen,
    RParen,
    Comma,
}

fn tokenize(input: &str) -> Result<Vec<Tok>, FormulaError> {
    let chars: Vec<char> = input.chars().collect();
    let mut i = 0;
    let mut out = Vec::new();
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        match c {
            '(' => {
                out.push(Tok::LParen);
                i += 1;
            }
            ')' => {
                out.push(Tok::RParen);
                i += 1;
            }
            ',' => {
                out.push(Tok::Comma);
                i += 1;
            }
            '`' => {
                i += 1;
                let start = i;
                while i < chars.len() && chars[i] != '`' {
                    i += 1;
                }
                if i >= chars.len() {
                    return Err(FormulaError::Unsupported("unterminated backtick".into()));
                }
                let name: String = chars[start..i].iter().collect();
                i += 1; // closing backtick
                out.push(Tok::Backtick(name));
            }
            '"' | '\'' => {
                let quote = c;
                i += 1;
                let start = i;
                while i < chars.len() && chars[i] != quote {
                    i += 1;
                }
                if i >= chars.len() {
                    return Err(FormulaError::Unsupported("unterminated string".into()));
                }
                let s: String = chars[start..i].iter().collect();
                i += 1;
                out.push(Tok::Str(s));
            }
            '0'..='9' => {
                let start = i;
                while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.') {
                    i += 1;
                }
                let text: String = chars[start..i].iter().collect();
                let n: f64 = text
                    .parse()
                    .map_err(|_| FormulaError::Unsupported(format!("bad number: {text}")))?;
                out.push(Tok::Num(n));
            }
            c if c.is_alphabetic() || c == '_' => {
                let start = i;
                while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '_') {
                    i += 1;
                }
                let word: String = chars[start..i].iter().collect();
                match word.as_str() {
                    "and" => out.push(Tok::Op("and")),
                    "or" => out.push(Tok::Op("or")),
                    "not" => out.push(Tok::Op("not")),
                    _ => out.push(Tok::Ident(word)),
                }
            }
            _ => {
                // Multi-char operators first.
                let two: String = chars[i..(i + 2).min(chars.len())].iter().collect();
                let op2 = match two.as_str() {
                    "==" => Some("=="),
                    "!=" => Some("!="),
                    "<=" => Some("<="),
                    ">=" => Some(">="),
                    _ => None,
                };
                if let Some(op) = op2 {
                    out.push(Tok::Op(op));
                    i += 2;
                    continue;
                }
                let op1 = match c {
                    '+' => Some("+"),
                    '-' => Some("-"),
                    '*' => Some("*"),
                    '/' => Some("/"),
                    '%' => Some("%"),
                    '<' => Some("<"),
                    '>' => Some(">"),
                    _ => None,
                };
                match op1 {
                    Some(op) => {
                        out.push(Tok::Op(op));
                        i += 1;
                    }
                    None => {
                        // A `.` followed by an identifier is a method call like `a.sum()`,
                        // which the closed grammar does not allow: report it as an unknown
                        // function (contract F-20c) rather than a generic syntax error.
                        if c == '.' {
                            let mut j = i + 1;
                            let start = j;
                            while j < chars.len() && (chars[j].is_alphanumeric() || chars[j] == '_')
                            {
                                j += 1;
                            }
                            if j > start {
                                let method: String = chars[start..j].iter().collect();
                                return Err(FormulaError::UnknownFunction(method));
                            }
                        }
                        return Err(FormulaError::Unsupported(format!(
                            "unexpected character: {c}"
                        )));
                    }
                }
            }
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// AST
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
enum Node {
    Num(f64),
    Str(String),
    Col(String),
    Unary(&'static str, Box<Node>),
    Binary(&'static str, Box<Node>, Box<Node>),
    Call(String, Vec<Node>),
}

struct Parser {
    toks: Vec<Tok>,
    pos: usize,
}

impl Parser {
    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.pos)
    }

    fn next(&mut self) -> Option<Tok> {
        let t = self.toks.get(self.pos).cloned();
        if t.is_some() {
            self.pos += 1;
        }
        t
    }

    fn expect(&mut self, want: &Tok) -> Result<(), FormulaError> {
        match self.next() {
            Some(t) if &t == want => Ok(()),
            other => Err(FormulaError::Unsupported(format!(
                "expected {want:?}, got {other:?}"
            ))),
        }
    }

    fn parse_expr(&mut self) -> Result<Node, FormulaError> {
        self.parse_or()
    }

    fn parse_or(&mut self) -> Result<Node, FormulaError> {
        let mut left = self.parse_and()?;
        while matches!(self.peek(), Some(Tok::Op("or"))) {
            self.next();
            let right = self.parse_and()?;
            left = Node::Binary("or", Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn parse_and(&mut self) -> Result<Node, FormulaError> {
        let mut left = self.parse_not()?;
        while matches!(self.peek(), Some(Tok::Op("and"))) {
            self.next();
            let right = self.parse_not()?;
            left = Node::Binary("and", Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn parse_not(&mut self) -> Result<Node, FormulaError> {
        if matches!(self.peek(), Some(Tok::Op("not"))) {
            self.next();
            let inner = self.parse_not()?;
            return Ok(Node::Unary("not", Box::new(inner)));
        }
        self.parse_comparison()
    }

    fn parse_comparison(&mut self) -> Result<Node, FormulaError> {
        let left = self.parse_additive()?;
        let op = match self.peek() {
            Some(Tok::Op(op @ ("==" | "!=" | "<" | "<=" | ">" | ">="))) => Some(*op),
            _ => None,
        };
        if let Some(op) = op {
            self.next();
            let right = self.parse_additive()?;
            return Ok(Node::Binary(op, Box::new(left), Box::new(right)));
        }
        Ok(left)
    }

    fn parse_additive(&mut self) -> Result<Node, FormulaError> {
        let mut left = self.parse_multiplicative()?;
        loop {
            let op = match self.peek() {
                Some(Tok::Op(op @ ("+" | "-"))) => Some(*op),
                _ => None,
            };
            match op {
                Some(op) => {
                    self.next();
                    let right = self.parse_multiplicative()?;
                    left = Node::Binary(op, Box::new(left), Box::new(right));
                }
                None => break,
            }
        }
        Ok(left)
    }

    fn parse_multiplicative(&mut self) -> Result<Node, FormulaError> {
        let mut left = self.parse_unary()?;
        loop {
            let op = match self.peek() {
                Some(Tok::Op(op @ ("*" | "/" | "%"))) => Some(*op),
                _ => None,
            };
            match op {
                Some(op) => {
                    self.next();
                    let right = self.parse_unary()?;
                    left = Node::Binary(op, Box::new(left), Box::new(right));
                }
                None => break,
            }
        }
        Ok(left)
    }

    fn parse_unary(&mut self) -> Result<Node, FormulaError> {
        if matches!(self.peek(), Some(Tok::Op("-"))) {
            self.next();
            let inner = self.parse_unary()?;
            return Ok(Node::Unary("-", Box::new(inner)));
        }
        self.parse_primary()
    }

    fn parse_primary(&mut self) -> Result<Node, FormulaError> {
        match self.next() {
            Some(Tok::Num(n)) => Ok(Node::Num(n)),
            Some(Tok::Str(s)) => Ok(Node::Str(s)),
            Some(Tok::Backtick(name)) => Ok(Node::Col(name)),
            Some(Tok::Ident(name)) => {
                if matches!(self.peek(), Some(Tok::LParen)) {
                    self.next(); // consume '('
                    let mut args = Vec::new();
                    if !matches!(self.peek(), Some(Tok::RParen)) {
                        loop {
                            args.push(self.parse_expr()?);
                            match self.peek() {
                                Some(Tok::Comma) => {
                                    self.next();
                                }
                                _ => break,
                            }
                        }
                    }
                    self.expect(&Tok::RParen)?;
                    Ok(Node::Call(name, args))
                } else {
                    Ok(Node::Col(name))
                }
            }
            Some(Tok::LParen) => {
                let inner = self.parse_expr()?;
                self.expect(&Tok::RParen)?;
                Ok(inner)
            }
            other => Err(FormulaError::Unsupported(format!(
                "unexpected token: {other:?}"
            ))),
        }
    }
}

// ---------------------------------------------------------------------------
// Compile AST -> Polars Expr
// ---------------------------------------------------------------------------

fn compile(node: &Node, columns: &[String]) -> Result<Expr, FormulaError> {
    match node {
        Node::Num(n) => Ok(lit(*n)),
        Node::Str(s) => Ok(lit(s.as_str())),
        Node::Col(name) => {
            if !columns.iter().any(|c| c == name) {
                return Err(FormulaError::UnknownColumn(name.clone()));
            }
            Ok(col(name.as_str()))
        }
        Node::Unary(op, inner) => {
            let e = compile(inner, columns)?;
            match *op {
                "-" => Ok(-e),
                "not" => Ok(e.not()),
                _ => Err(FormulaError::Unsupported(format!("unary {op}"))),
            }
        }
        Node::Binary(op, l, r) => {
            let le = compile(l, columns)?;
            let re = compile(r, columns)?;
            match *op {
                "+" => Ok(le + re),
                "-" => Ok(le - re),
                "*" => Ok(le * re),
                "/" => Ok(le / re),
                "%" => Ok(le % re),
                "==" => Ok(le.eq(re)),
                "!=" => Ok(le.neq(re)),
                "<" => Ok(le.lt(re)),
                "<=" => Ok(le.lt_eq(re)),
                ">" => Ok(le.gt(re)),
                ">=" => Ok(le.gt_eq(re)),
                "and" => Ok(le.and(re)),
                "or" => Ok(le.or(re)),
                _ => Err(FormulaError::Unsupported(format!("binary {op}"))),
            }
        }
        Node::Call(name, args) => compile_call(name, args, columns),
    }
}

fn compile_call(name: &str, args: &[Node], columns: &[String]) -> Result<Expr, FormulaError> {
    let lower = name.to_ascii_lowercase();
    if !ALLOWED_FUNCTIONS.contains(&lower.as_str()) {
        return Err(FormulaError::UnknownFunction(name.to_string()));
    }
    let arity_err = |want: usize| {
        FormulaError::Unsupported(format!("{lower} cần {want} tham số, có {}", args.len()))
    };
    match lower.as_str() {
        "abs" => {
            if args.len() != 1 {
                return Err(arity_err(1));
            }
            Ok(compile(&args[0], columns)?.abs())
        }
        "round" => {
            if args.is_empty() || args.len() > 2 {
                return Err(arity_err(1));
            }
            let e = compile(&args[0], columns)?;
            let decimals = if args.len() == 2 {
                match &args[1] {
                    Node::Num(n) => *n as u32,
                    _ => return Err(FormulaError::Unsupported("round cần số nguyên".into())),
                }
            } else {
                0
            };
            Ok(e.round(decimals, RoundMode::HalfAwayFromZero))
        }
        "min" | "max" => {
            if args.len() != 2 {
                return Err(arity_err(2));
            }
            let a = compile(&args[0], columns)?;
            let b = compile(&args[1], columns)?;
            if lower == "min" {
                polars::lazy::dsl::functions::min_horizontal([a, b])
                    .map_err(|e| FormulaError::Unsupported(e.to_string()))
            } else {
                polars::lazy::dsl::functions::max_horizontal([a, b])
                    .map_err(|e| FormulaError::Unsupported(e.to_string()))
            }
        }
        "len" => {
            if args.len() != 1 {
                return Err(arity_err(1));
            }
            Ok(compile(&args[0], columns)?
                .cast(DataType::String)
                .str()
                .len_chars())
        }
        "upper" => {
            if args.len() != 1 {
                return Err(arity_err(1));
            }
            Ok(compile(&args[0], columns)?
                .cast(DataType::String)
                .str()
                .to_uppercase())
        }
        "lower" => {
            if args.len() != 1 {
                return Err(arity_err(1));
            }
            Ok(compile(&args[0], columns)?
                .cast(DataType::String)
                .str()
                .to_lowercase())
        }
        "trim" => {
            if args.len() != 1 {
                return Err(arity_err(1));
            }
            Ok(compile(&args[0], columns)?
                .cast(DataType::String)
                .str()
                .strip_chars(lit(NULL)))
        }
        "is_null" => {
            if args.len() != 1 {
                return Err(arity_err(1));
            }
            Ok(compile(&args[0], columns)?.is_null())
        }
        "coalesce" => {
            if args.len() != 2 {
                return Err(arity_err(2));
            }
            let a = compile(&args[0], columns)?;
            let b = compile(&args[1], columns)?;
            Ok(coalesce(&[a, b]))
        }
        "if" => {
            if args.len() != 3 {
                return Err(arity_err(3));
            }
            let cond = compile(&args[0], columns)?;
            let a = compile(&args[1], columns)?;
            let b = compile(&args[2], columns)?;
            Ok(ternary_expr(cond, a, b))
        }
        _ => Err(FormulaError::UnknownFunction(name.to_string())),
    }
}

// ---------------------------------------------------------------------------
// Public API
// ---------------------------------------------------------------------------

/// Parse a formula and compile it to a Polars `Expr`.
pub fn compile_formula(formula: &str, columns: &[String]) -> Result<Expr, FormulaError> {
    let toks = tokenize(formula)?;
    if toks.is_empty() {
        return Err(FormulaError::Unsupported("empty formula".into()));
    }
    let mut parser = Parser { toks, pos: 0 };
    let ast = parser.parse_expr()?;
    if parser.pos != parser.toks.len() {
        return Err(FormulaError::Unsupported(format!(
            "trailing tokens at position {}",
            parser.pos
        )));
    }
    compile(&ast, columns)
}

/// Validate a formula against the closed grammar and the available columns.
pub fn validate(formula: &str, columns: &[String]) -> Result<(), FormulaError> {
    compile_formula(formula, columns).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cols() -> Vec<String> {
        vec!["a".into(), "b".into(), "s".into()]
    }

    #[test]
    fn accepts_simple_arithmetic() {
        assert!(validate("a + b", &cols()).is_ok());
        assert!(validate("a * 2", &cols()).is_ok());
        assert!(validate("(a - b) / 2", &cols()).is_ok());
    }

    #[test]
    fn accepts_comparison_and_logic() {
        assert!(validate("a > 1", &cols()).is_ok());
        assert!(validate("a > 1 and b < 2", &cols()).is_ok());
        assert!(validate("not (a == b)", &cols()).is_ok());
    }

    #[test]
    fn accepts_functions() {
        assert!(validate("abs(a)", &cols()).is_ok());
        assert!(validate("round(a, 2)", &cols()).is_ok());
        assert!(validate("min(a, b)", &cols()).is_ok());
        assert!(validate("upper(s)", &cols()).is_ok());
        assert!(validate("coalesce(a, 0)", &cols()).is_ok());
        assert!(validate("if(a > 1, \"high\", \"low\")", &cols()).is_ok());
    }

    #[test]
    fn accepts_backtick_column() {
        let c = vec!["tổng tiền".into()];
        assert!(validate("`tổng tiền` * 2", &c).is_ok());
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
    fn rejects_matmul_and_fstring() {
        assert!(matches!(
            validate("a @ b", &cols()),
            Err(FormulaError::Unsupported(_))
        ));
        assert!(matches!(
            validate("Q{(a-1)//3 + 1}", &cols()),
            Err(FormulaError::Unsupported(_))
        ));
    }

    #[test]
    fn rejects_trailing_tokens() {
        assert!(matches!(
            validate("a b", &cols()),
            Err(FormulaError::Unsupported(_))
        ));
    }
}
