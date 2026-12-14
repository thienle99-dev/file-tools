//! Bounded formula storage, validation, dependency inspection, and calculation.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::LazyLock;

use serde_json::{json, Value};

use super::cells::{
    column_name, find_sheet_mut, frame_grid, grid_frame, grow_grid, parse_cell, parse_range,
};
use super::manager::WorkbookManager;
use super::types::{CellRange, WorkbookSheet};

const MAX_FORMULAS: usize = 10_000;
const MAX_FORMULA_BYTES: usize = 8_192;
const MAX_FORMULA_DEPTH: usize = 512;
static CELL_REFERENCE_REGEX: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(r"\$?[A-Za-z]{1,3}\$?[1-9][0-9]*")
        .expect("static formula cell reference regex")
});
/// Ranges first, then single cells, so `A1:B2` is not read as two cells.
static FORMULA_REFERENCE_REGEX: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(
        r"(\$?[A-Za-z]{1,3}\$?[1-9][0-9]*):(\$?[A-Za-z]{1,3}\$?[1-9][0-9]*)|(\$?[A-Za-z]{1,3}\$?[1-9][0-9]*)",
    )
    .expect("static formula reference regex")
});

impl WorkbookManager {
    pub async fn set_formula(
        &self,
        id: &str,
        sheet_name: &str,
        range: &str,
        formula: &str,
    ) -> Result<Value, String> {
        let area = parse_range(range)?;
        if formula.len() > MAX_FORMULA_BYTES {
            return Err("formula_too_long: maximum is 8192 bytes".into());
        }
        let formula = normalize_formula(formula)?;
        // Parse once before changing the worksheet so a malformed formula never partially writes.
        parse_formula(&formula, |_, _| Ok(Some(0.0)))?;
        let height = area.end_row - area.start_row + 1;
        let width = area.end_column - area.start_column + 1;
        let handle = self.handle(id).await?;
        let mut record = handle.write().await;
        let sheet = find_sheet_mut(&mut record.sheets, sheet_name)?;
        let formula_count = sheet
            .cell_metadata
            .values()
            .filter(|metadata| metadata.formula.is_some())
            .count();
        let new_formulas = (area.start_row..=area.end_row)
            .flat_map(|row| (area.start_column..=area.end_column).map(move |column| (row, column)))
            .filter(|key| {
                sheet
                    .cell_metadata
                    .get(key)
                    .is_none_or(|meta| meta.formula.is_none())
            })
            .count();
        if formula_count.saturating_add(new_formulas) > MAX_FORMULAS {
            return Err(format!(
                "too_many_formulas: maximum is {MAX_FORMULAS} per worksheet"
            ));
        }
        let translated = (area.start_row..=area.end_row)
            .flat_map(|row| (area.start_column..=area.end_column).map(move |column| (row, column)))
            .map(|(row, column)| {
                translate_formula(&formula, area.start_row, area.start_column, row, column)
                    .map(|formula| (row, column, formula))
            })
            .collect::<Result<Vec<_>, _>>()?;
        let mut grid = frame_grid(&sheet.frame);
        grow_grid(&mut grid, area.end_row, area.end_column);
        for (row, column, formula) in translated {
            grid[row - 1][column - 1] = Value::Null;
            sheet
                .cell_metadata
                .entry((row, column))
                .or_default()
                .formula = Some(formula);
        }
        sheet.frame = grid_frame(grid)?;
        Ok(json!({"range":range,"formula":formula,"cells_set":height*width}))
    }

    pub async fn get_formulas(
        &self,
        id: &str,
        sheet_name: Option<&str>,
        range: Option<&str>,
    ) -> Result<Value, String> {
        let area = range.map(parse_range).transpose()?;
        let snapshot = self.get(id).await?;
        let sheets = match sheet_name {
            Some(name) => vec![snapshot
                .sheets
                .iter()
                .find(|s| s.name.eq_ignore_ascii_case(name))
                .ok_or_else(|| format!("sheet_not_found: {name}"))?],
            None => snapshot.sheets.iter().collect(),
        };
        let formulas=sheets.into_iter().flat_map(|sheet|sheet.cell_metadata.iter().filter_map(move |(&(row,column),meta)|{
            let formula=meta.formula.as_ref()?;
            if area.is_some_and(|a|row<a.start_row||row>a.end_row||column<a.start_column||column>a.end_column){return None;}
            Some(json!({"sheet_name":sheet.name,"cell":cell_name(row,column),"formula":formula}))
        })).collect::<Vec<_>>();
        Ok(json!({"formulas":formulas,"count":formulas.len()}))
    }

    pub async fn validate_formulas(
        &self,
        id: &str,
        sheet_name: Option<&str>,
    ) -> Result<Value, String> {
        let snapshot = self.get(id).await?;
        let sheets = selected_sheets(&snapshot.sheets, sheet_name)?;
        let mut issues = Vec::new();
        for sheet in sheets {
            let formulas = formula_map(sheet);
            if formulas.len() > MAX_FORMULAS {
                return Err(format!(
                    "too_many_formulas: maximum is {MAX_FORMULAS} per worksheet"
                ));
            }
            for (&(row, column), formula) in &formulas {
                if let Err(error) = parse_formula(formula, |_, _| Ok(Some(1.0))) {
                    issues.push(
                        json!({"sheet_name":sheet.name,"cell":cell_name(row,column),"error":error}),
                    );
                }
            }
            for cycle in find_cycles(&formulas) {
                issues.push(json!({"sheet_name":sheet.name,"cell":cell_name(cycle[0].0,cycle[0].1),"error":"formula_cycle","cycle":cycle.iter().map(|&(r,c)|cell_name(r,c)).collect::<Vec<_>>()}));
            }
        }
        Ok(json!({"valid":issues.is_empty(),"issues":issues,"issue_count":issues.len()}))
    }

    pub async fn calculate_workbook(
        &self,
        id: &str,
        sheet_name: Option<&str>,
    ) -> Result<Value, String> {
        let handle = self.handle(id).await?;
        let mut record = handle.write().await;
        let sheets = if let Some(name) = sheet_name {
            vec![record
                .sheets
                .iter()
                .position(|s| s.name.eq_ignore_ascii_case(name))
                .ok_or_else(|| format!("sheet_not_found: {name}"))?]
        } else {
            (0..record.sheets.len()).collect()
        };
        let mut total = 0;
        let mut updates = Vec::new();
        for index in sheets {
            let sheet = &record.sheets[index];
            let formulas = formula_map(sheet);
            if formulas.len() > MAX_FORMULAS {
                return Err(format!(
                    "too_many_formulas: maximum is {MAX_FORMULAS} per worksheet"
                ));
            }
            let mut grid = frame_grid(&sheet.frame);
            let mut cache = HashMap::new();
            let mut visiting = Vec::new();
            let keys = formulas.keys().copied().collect::<Vec<_>>();
            if let (Some(max_row), Some(max_column)) = (
                keys.iter().map(|(row, _)| *row).max(),
                keys.iter().map(|(_, column)| *column).max(),
            ) {
                grow_grid(&mut grid, max_row, max_column);
            }
            for key in keys {
                let value = eval_cell(key, &formulas, &grid, &mut cache, &mut visiting)?;
                grid[key.0 - 1][key.1 - 1] = json!(value);
            }
            total += formulas.len();
            updates.push((index, grid_frame(grid)?));
        }
        for (index, frame) in updates {
            record.sheets[index].frame = frame;
        }
        Ok(
            json!({"calculated":total,"sheets_calculated":sheet_name.map_or(record.sheets.len(),|_|1)}),
        )
    }

    pub async fn get_formula_dependencies(
        &self,
        id: &str,
        sheet_name: &str,
        cell: &str,
    ) -> Result<Value, String> {
        let key = parse_cell(cell)?;
        let snapshot = self.get(id).await?;
        let sheet = snapshot
            .sheets
            .iter()
            .find(|s| s.name.eq_ignore_ascii_case(sheet_name))
            .ok_or_else(|| format!("sheet_not_found: {sheet_name}"))?;
        let formula_cells = sheet
            .cell_metadata
            .iter()
            .filter_map(|(&cell, metadata)| metadata.formula.as_ref().map(|_| cell))
            .collect::<std::collections::HashSet<_>>();
        let formula = sheet
            .cell_metadata
            .get(&key)
            .and_then(|metadata| metadata.formula.as_deref());
        let references = formula
            .map(formula_references)
            .transpose()?
            .unwrap_or_default();
        let dependencies = references
            .iter()
            .map(|&(r, c)| {
                json!({"cell":cell_name(r,c),"is_formula":formula_cells.contains(&(r,c))})
            })
            .collect::<Vec<_>>();
        let dependents = sheet
            .cell_metadata
            .iter()
            .filter_map(|(&target, metadata)| {
                let formula = metadata.formula.as_deref()?;
                formula_references_cell(formula, key)
                    .then(|| json!({"cell":cell_name(target.0,target.1),"formula":formula}))
            })
            .collect::<Vec<_>>();
        Ok(
            json!({"cell":cell_name(key.0,key.1),"formula":formula,"dependencies":dependencies,"dependents":dependents}),
        )
    }

    pub async fn fill_formula(
        &self,
        id: &str,
        sheet_name: &str,
        source_cell: &str,
        destination_range: &str,
    ) -> Result<Value, String> {
        let source = parse_cell(source_cell)?;
        let area = parse_range(destination_range)?;
        let handle = self.handle(id).await?;
        let mut record = handle.write().await;
        let sheet = find_sheet_mut(&mut record.sheets, sheet_name)?;
        let formula = sheet
            .cell_metadata
            .get(&source)
            .and_then(|meta| meta.formula.clone())
            .ok_or_else(|| format!("formula_not_found: {}", cell_name(source.0, source.1)))?;
        let cells = (area.end_row - area.start_row + 1)
            .saturating_mul(area.end_column - area.start_column + 1);
        let formula_count = sheet
            .cell_metadata
            .values()
            .filter(|metadata| metadata.formula.is_some())
            .count();
        let new_formulas = (area.start_row..=area.end_row)
            .flat_map(|row| (area.start_column..=area.end_column).map(move |column| (row, column)))
            .filter(|key| {
                sheet
                    .cell_metadata
                    .get(key)
                    .is_none_or(|meta| meta.formula.is_none())
            })
            .count();
        if cells > MAX_FORMULAS || formula_count.saturating_add(new_formulas) > MAX_FORMULAS {
            return Err(format!(
                "too_many_formulas: maximum is {MAX_FORMULAS} per worksheet"
            ));
        }
        let translated = (area.start_row..=area.end_row)
            .flat_map(|row| (area.start_column..=area.end_column).map(move |column| (row, column)))
            .map(|(row, column)| {
                translate_formula(&formula, source.0, source.1, row, column)
                    .map(|formula| (row, column, formula))
            })
            .collect::<Result<Vec<_>, _>>()?;
        let mut grid = frame_grid(&sheet.frame);
        grow_grid(&mut grid, area.end_row, area.end_column);
        for (row, column, formula) in translated {
            grid[row - 1][column - 1] = Value::Null;
            sheet
                .cell_metadata
                .entry((row, column))
                .or_default()
                .formula = Some(formula);
        }
        sheet.frame = grid_frame(grid)?;
        Ok(
            json!({"source_cell":source_cell,"destination_range":destination_range,"cells_filled":cells}),
        )
    }
}

fn selected_sheets<'a>(
    sheets: &'a [WorkbookSheet],
    name: Option<&str>,
) -> Result<Vec<&'a WorkbookSheet>, String> {
    match name {
        Some(name) => Ok(vec![sheets
            .iter()
            .find(|s| s.name.eq_ignore_ascii_case(name))
            .ok_or_else(|| format!("sheet_not_found: {name}"))?]),
        None => Ok(sheets.iter().collect()),
    }
}
fn formula_map(sheet: &WorkbookSheet) -> BTreeMap<(usize, usize), String> {
    sheet
        .cell_metadata
        .iter()
        .filter_map(|(&key, meta)| meta.formula.clone().map(|formula| (key, formula)))
        .collect()
}
fn normalize_formula(formula: &str) -> Result<String, String> {
    let formula = formula.trim();
    if formula.is_empty() {
        return Err("invalid_formula: formula must not be empty".into());
    }
    let formula = if formula.starts_with('=') {
        formula.to_string()
    } else {
        format!("={formula}")
    };
    Ok(formula)
}
fn cell_name(row: usize, column: usize) -> String {
    format!("{}{}", column_name(column), row)
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct CellRef {
    row: usize,
    column: usize,
}
#[derive(Debug, Clone, PartialEq)]
enum Token {
    Number(f64),
    Cell(CellRef),
    Ident(String),
    Plus,
    Minus,
    Star,
    Slash,
    Caret,
    LParen,
    RParen,
    Comma,
    Colon,
}
fn tokenize(formula: &str) -> Result<Vec<Token>, String> {
    let input = formula.strip_prefix('=').unwrap_or(formula);
    let chars = input.chars().collect::<Vec<_>>();
    let mut tokens = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let ch = chars[i];
        if ch.is_whitespace() {
            i += 1;
            continue;
        }
        let simple = match ch {
            '+' => Some(Token::Plus),
            '-' => Some(Token::Minus),
            '*' => Some(Token::Star),
            '/' => Some(Token::Slash),
            '^' => Some(Token::Caret),
            '(' => Some(Token::LParen),
            ')' => Some(Token::RParen),
            ',' => Some(Token::Comma),
            ':' => Some(Token::Colon),
            _ => None,
        };
        if let Some(token) = simple {
            tokens.push(token);
            i += 1;
            continue;
        }
        if ch.is_ascii_digit() || ch == '.' {
            let start = i;
            i += 1;
            while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.') {
                i += 1;
            }
            let number = chars[start..i]
                .iter()
                .collect::<String>()
                .parse::<f64>()
                .map_err(|_| {
                    format!("formula_syntax: invalid number at character {}", start + 1)
                })?;
            if !number.is_finite() {
                return Err("formula_syntax: number must be finite".into());
            }
            tokens.push(Token::Number(number));
            continue;
        }
        if ch == '$' || ch.is_ascii_alphabetic() {
            let start = i;
            if ch == '$' {
                i += 1;
            }
            while i < chars.len() && chars[i].is_ascii_alphabetic() {
                i += 1;
            }
            if i < chars.len() && chars[i] == '$' {
                i += 1;
            }
            let digits = i;
            while i < chars.len() && chars[i].is_ascii_digit() {
                i += 1;
            }
            let part = chars[start..i].iter().collect::<String>();
            if digits < i {
                let (row, column) = parse_cell(&part)
                    .map_err(|_| format!("formula_syntax: invalid cell reference {part}"))?;
                tokens.push(Token::Cell(CellRef { row, column }));
            } else if part.chars().all(|c| c.is_ascii_alphabetic() || c == '$') {
                tokens.push(Token::Ident(part.trim_matches('$').to_ascii_uppercase()));
            } else {
                return Err(format!("formula_syntax: invalid token {part}"));
            }
            continue;
        }
        return Err(format!("formula_syntax: unexpected character {ch}"));
    }
    if tokens.len() > 4096 {
        return Err("formula_too_complex: maximum is 4096 tokens".into());
    }
    Ok(tokens)
}

#[derive(Debug, Clone)]
enum EvalValue {
    Number(f64),
    Range(Vec<Option<f64>>),
}
struct Parser<'a> {
    tokens: Vec<Token>,
    position: usize,
    resolve: Box<dyn FnMut(usize, usize) -> Result<Option<f64>, String> + 'a>,
}
impl<'a> Parser<'a> {
    fn new(
        formula: &str,
        resolve: impl FnMut(usize, usize) -> Result<Option<f64>, String> + 'a,
    ) -> Result<Self, String> {
        Ok(Self {
            tokens: tokenize(formula)?,
            position: 0,
            resolve: Box::new(resolve),
        })
    }
    fn parse(mut self) -> Result<f64, String> {
        let value = self.expr()?;
        if self.position != self.tokens.len() {
            return Err("formula_syntax: unexpected trailing token".into());
        }
        match value {
            EvalValue::Number(value) if value.is_finite() => Ok(value),
            EvalValue::Number(_) => Err("formula_error: result is not finite".into()),
            EvalValue::Range(_) => {
                Err("formula_syntax: range must be used in a supported function".into())
            }
        }
    }
    fn expr(&mut self) -> Result<EvalValue, String> {
        let mut left = self.term()?;
        loop {
            let op = match self.peek() {
                Some(Token::Plus) => 1,
                Some(Token::Minus) => -1,
                _ => break,
            };
            self.position += 1;
            let right = self.term()?;
            left = EvalValue::Number(number(left)? + number(right)? * f64::from(op));
        }
        Ok(left)
    }
    fn term(&mut self) -> Result<EvalValue, String> {
        let mut left = self.power()?;
        loop {
            let op = match self.peek() {
                Some(Token::Star) => Token::Star,
                Some(Token::Slash) => Token::Slash,
                _ => break,
            };
            self.position += 1;
            let right = self.power()?;
            let a = number(left)?;
            let b = number(right)?;
            left = EvalValue::Number(match op {
                Token::Star => a * b,
                _ if b == 0.0 => return Err("formula_division_by_zero".into()),
                _ => a / b,
            });
        }
        Ok(left)
    }
    fn power(&mut self) -> Result<EvalValue, String> {
        let left = self.unary()?;
        if self.peek() == Some(&Token::Caret) {
            self.position += 1;
            let right = self.power()?;
            Ok(EvalValue::Number(number(left)?.powf(number(right)?)))
        } else {
            Ok(left)
        }
    }
    fn unary(&mut self) -> Result<EvalValue, String> {
        if self.peek() == Some(&Token::Minus) {
            self.position += 1;
            return Ok(EvalValue::Number(-number(self.unary()?)?));
        }
        if self.peek() == Some(&Token::Plus) {
            self.position += 1;
            return self.unary();
        }
        self.primary()
    }
    fn primary(&mut self) -> Result<EvalValue, String> {
        let token = self
            .tokens
            .get(self.position)
            .cloned()
            .ok_or_else(|| "formula_syntax: expected value".to_string())?;
        self.position += 1;
        match token {
            Token::Number(n) => Ok(EvalValue::Number(n)),
            Token::Cell(first) => {
                if self.peek() == Some(&Token::Colon) {
                    self.position += 1;
                    let Some(Token::Cell(last)) = self.tokens.get(self.position).cloned() else {
                        return Err("formula_syntax: expected cell reference after ':'".into());
                    };
                    self.position += 1;
                    if last.row < first.row || last.column < first.column {
                        return Err("formula_syntax: reversed cell range".into());
                    }
                    let count =
                        (last.row - first.row + 1).saturating_mul(last.column - first.column + 1);
                    if count > 100_000 {
                        return Err("formula_range_too_large: maximum is 100000 cells".into());
                    }
                    let mut values = Vec::with_capacity(count);
                    for row in first.row..=last.row {
                        for column in first.column..=last.column {
                            values.push((self.resolve)(row, column)?);
                        }
                    }
                    Ok(EvalValue::Range(values))
                } else {
                    Ok(EvalValue::Number(
                        (self.resolve)(first.row, first.column)?.ok_or_else(|| {
                            format!(
                                "formula_non_numeric_reference: {}",
                                cell_name(first.row, first.column)
                            )
                        })?,
                    ))
                }
            }
            Token::LParen => {
                let value = self.expr()?;
                self.expect(Token::RParen, "expected ')'")?;
                Ok(value)
            }
            Token::Ident(name) => {
                if self.peek() != Some(&Token::LParen) {
                    return Err(format!("formula_unknown_name: {name}"));
                }
                self.position += 1;
                let mut args = Vec::new();
                if self.peek() != Some(&Token::RParen) {
                    loop {
                        args.push(self.expr()?);
                        if self.peek() == Some(&Token::Comma) {
                            self.position += 1;
                            continue;
                        }
                        break;
                    }
                }
                self.expect(Token::RParen, "expected ')' after function arguments")?;
                function(&name, args)
            }
            _ => Err("formula_syntax: expected number, cell, or function".into()),
        }
    }
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.position)
    }
    fn expect(&mut self, expected: Token, message: &str) -> Result<(), String> {
        if self.peek() == Some(&expected) {
            self.position += 1;
            Ok(())
        } else {
            Err(format!("formula_syntax: {message}"))
        }
    }
}
fn number(value: EvalValue) -> Result<f64, String> {
    match value {
        EvalValue::Number(n) => Ok(n),
        EvalValue::Range(_) => Err("formula_syntax: range cannot be used in arithmetic".into()),
    }
}
fn function(name: &str, args: Vec<EvalValue>) -> Result<EvalValue, String> {
    if !matches!(
        name,
        "SUM" | "COUNT" | "AVERAGE" | "MIN" | "MAX" | "ABS" | "ROUND"
    ) {
        return Err(format!("formula_unsupported_function: {name}"));
    }
    let (mut count, mut sum, mut min, mut max) = (0usize, 0.0, f64::INFINITY, f64::NEG_INFINITY);
    let (mut first, mut second) = (None, None);
    let mut consume = |value: f64| {
        count += 1;
        sum += value;
        min = min.min(value);
        max = max.max(value);
        match count {
            1 => first = Some(value),
            2 => second = Some(value),
            _ => {}
        }
    };
    for argument in args {
        match argument {
            EvalValue::Number(value) => consume(value),
            EvalValue::Range(values) => {
                for value in values.into_iter().flatten() {
                    consume(value);
                }
            }
        }
    }
    let result = match name {
        "SUM" => sum,
        "COUNT" => count as f64,
        "AVERAGE" if count > 0 => sum / count as f64,
        "MIN" if count > 0 => min,
        "MAX" if count > 0 => max,
        "ABS" if count == 1 => first.expect("one value was consumed").abs(),
        "ROUND" if count == 2 => {
            let value = first.expect("first value was consumed");
            let digits = second.expect("second value was consumed");
            let scale = 10_f64.powf(digits.trunc().clamp(-12.0, 12.0));
            (value * scale).round() / scale
        }
        "AVERAGE" | "MIN" | "MAX" => {
            return Err(format!("formula_error: {name} requires numeric arguments"));
        }
        "ABS" => return Err("formula_error: ABS requires one argument".into()),
        "ROUND" => return Err("formula_error: ROUND requires two arguments".into()),
        _ => return Err(format!("formula_unsupported_function: {name}")),
    };
    Ok(EvalValue::Number(result))
}
fn parse_formula(
    formula: &str,
    resolve: impl FnMut(usize, usize) -> Result<Option<f64>, String>,
) -> Result<f64, String> {
    Parser::new(formula, resolve)?.parse()
}

fn formula_references(formula: &str) -> Result<Vec<(usize, usize)>, String> {
    let tokens = tokenize(formula)?;
    let mut refs = BTreeSet::new();
    let mut i = 0;
    while i < tokens.len() {
        if let Token::Cell(first) = tokens[i] {
            if matches!(tokens.get(i + 1), Some(Token::Colon)) {
                let Some(Token::Cell(last)) = tokens.get(i + 2) else {
                    return Err("formula_syntax: expected cell after range separator".into());
                };
                let area = CellRange {
                    start_row: first.row,
                    start_column: first.column,
                    end_row: last.row,
                    end_column: last.column,
                };
                if last.row < first.row || last.column < first.column {
                    return Err("formula_syntax: reversed cell range".into());
                }
                let count = (area.end_row - area.start_row + 1)
                    .saturating_mul(area.end_column - area.start_column + 1);
                if count > 100_000 {
                    return Err("formula_range_too_large: maximum is 100000 cells".into());
                }
                for r in area.start_row..=area.end_row {
                    for c in area.start_column..=area.end_column {
                        refs.insert((r, c));
                    }
                }
                i += 2;
            } else {
                refs.insert((first.row, first.column));
            }
        }
        i += 1;
    }
    Ok(refs.into_iter().collect())
}

fn formula_references_cell(formula: &str, target: (usize, usize)) -> bool {
    let Ok(tokens) = tokenize(formula) else {
        return false;
    };
    let mut i = 0;
    while i < tokens.len() {
        if let Token::Cell(first) = tokens[i] {
            if matches!(tokens.get(i + 1), Some(Token::Colon)) {
                let Some(Token::Cell(last)) = tokens.get(i + 2) else {
                    return false;
                };
                if last.row < first.row || last.column < first.column {
                    return false;
                }
                let count =
                    (last.row - first.row + 1).saturating_mul(last.column - first.column + 1);
                if count > 100_000 {
                    return false;
                }
                if (first.row..=last.row).contains(&target.0)
                    && (first.column..=last.column).contains(&target.1)
                {
                    return true;
                }
                i += 2;
            } else if (first.row, first.column) == target {
                return true;
            }
        }
        i += 1;
    }
    false
}

fn formula_references_to_formulas(
    formula: &str,
    formulas: &BTreeMap<(usize, usize), String>,
) -> Result<Vec<(usize, usize)>, String> {
    let tokens = tokenize(formula)?;
    let mut refs = BTreeSet::new();
    let mut i = 0;
    while i < tokens.len() {
        if let Token::Cell(first) = tokens[i] {
            if matches!(tokens.get(i + 1), Some(Token::Colon)) {
                let Some(Token::Cell(last)) = tokens.get(i + 2) else {
                    return Err("formula_syntax: expected cell after range separator".into());
                };
                if last.row < first.row || last.column < first.column {
                    return Err("formula_syntax: reversed cell range".into());
                }
                let count =
                    (last.row - first.row + 1).saturating_mul(last.column - first.column + 1);
                if count > 100_000 {
                    return Err("formula_range_too_large: maximum is 100000 cells".into());
                }
                refs.extend(
                    formulas
                        .range((first.row, 0)..=(last.row, usize::MAX))
                        .filter_map(|(&cell, _)| {
                            (first.column..=last.column)
                                .contains(&cell.1)
                                .then_some(cell)
                        }),
                );
                i += 2;
            } else if formulas.contains_key(&(first.row, first.column)) {
                refs.insert((first.row, first.column));
            }
        }
        i += 1;
    }
    Ok(refs.into_iter().collect())
}

fn find_cycles(formulas: &BTreeMap<(usize, usize), String>) -> Vec<Vec<(usize, usize)>> {
    let mut graph = HashMap::new();
    for (&cell, formula) in formulas {
        if let Ok(refs) = formula_references_to_formulas(formula, formulas) {
            graph.insert(cell, refs);
        }
    }
    let mut state = HashMap::<(usize, usize), u8>::new();
    let mut stack = Vec::new();
    let mut cycles = Vec::new();
    for &cell in formulas.keys() {
        visit_cycle(cell, &graph, &mut state, &mut stack, &mut cycles);
    }
    cycles
}
fn visit_cycle(
    cell: (usize, usize),
    graph: &HashMap<(usize, usize), Vec<(usize, usize)>>,
    state: &mut HashMap<(usize, usize), u8>,
    stack: &mut Vec<(usize, usize)>,
    cycles: &mut Vec<Vec<(usize, usize)>>,
) {
    if stack.len() >= MAX_FORMULA_DEPTH {
        return;
    }
    match state.get(&cell).copied().unwrap_or(0) {
        2 => return,
        1 => {
            if let Some(start) = stack.iter().position(|x| *x == cell) {
                let mut cycle = stack[start..].to_vec();
                cycle.push(cell);
                cycles.push(cycle);
            }
            return;
        }
        _ => {}
    }
    state.insert(cell, 1);
    stack.push(cell);
    for next in graph.get(&cell).into_iter().flatten() {
        visit_cycle(*next, graph, state, stack, cycles);
    }
    stack.pop();
    state.insert(cell, 2);
}

fn eval_cell(
    cell: (usize, usize),
    formulas: &BTreeMap<(usize, usize), String>,
    grid: &[Vec<Value>],
    cache: &mut HashMap<(usize, usize), f64>,
    visiting: &mut Vec<(usize, usize)>,
) -> Result<f64, String> {
    if let Some(value) = cache.get(&cell) {
        return Ok(*value);
    }
    if visiting.contains(&cell) {
        return Err(format!("formula_cycle: {}", cell_name(cell.0, cell.1)));
    }
    if visiting.len() >= MAX_FORMULA_DEPTH {
        return Err("formula_dependency_depth_exceeded: maximum is 512".into());
    }
    let formula = formulas
        .get(&cell)
        .ok_or_else(|| format!("formula_not_found: {}", cell_name(cell.0, cell.1)))?;
    visiting.push(cell);
    let mut resolver = |row, column| {
        if formulas.contains_key(&(row, column)) {
            return eval_cell((row, column), formulas, grid, cache, visiting).map(Some);
        }
        Ok(grid
            .get(row - 1)
            .and_then(|r| r.get(column - 1))
            .and_then(Value::as_f64))
    };
    let result = parse_formula(formula, &mut resolver);
    visiting.pop();
    let value = result?;
    cache.insert(cell, value);
    Ok(value)
}

fn translate_formula(
    formula: &str,
    source_row: usize,
    source_column: usize,
    target_row: usize,
    target_column: usize,
) -> Result<String, String> {
    let mut output = String::with_capacity(formula.len());
    let mut last = 0;
    for m in CELL_REFERENCE_REGEX.find_iter(formula) {
        let before = m
            .start()
            .checked_sub(1)
            .and_then(|i| formula.as_bytes().get(i))
            .copied();
        let after = formula.as_bytes().get(m.end()).copied();
        if before.is_some_and(|b| b.is_ascii_alphanumeric() || b == b'_')
            || after.is_some_and(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'(')
        {
            continue;
        }
        let reference = &formula[m.start()..m.end()];
        let col_abs = reference.starts_with('$');
        let row_abs = reference.as_bytes().iter().rev().nth(1) == Some(&b'$');
        let (row, column) = parse_cell(reference)?;
        let new_row = if row_abs {
            row
        } else {
            row.checked_add_signed(target_row as isize - source_row as isize)
                .ok_or_else(|| {
                    "formula_fill_reference_error: row shifted before row 1".to_string()
                })?
        };
        let new_col = if col_abs {
            column
        } else {
            column
                .checked_add_signed(target_column as isize - source_column as isize)
                .ok_or_else(|| {
                    "formula_fill_reference_error: column shifted before column A".to_string()
                })?
        };
        if new_row > 1_048_576 || new_col > 16_384 {
            return Err(
                "formula_fill_reference_error: shifted reference exceeds Excel limits".into(),
            );
        }
        output.push_str(&formula[last..m.start()]);
        if col_abs {
            output.push('$');
        }
        output.push_str(&column_name(new_col));
        if row_abs {
            output.push('$');
        }
        output.push_str(&new_row.to_string());
        last = m.end();
    }
    output.push_str(&formula[last..]);
    Ok(output)
}

/// A parsed cell reference with its `$` anchors.
#[derive(Debug, Clone, Copy)]
struct FormulaRef {
    row: usize,
    column: usize,
    row_abs: bool,
    col_abs: bool,
}

impl FormulaRef {
    fn parse(reference: &str) -> Result<Self, String> {
        let col_abs = reference.starts_with('$');
        let row_abs = reference.as_bytes().iter().rev().nth(1) == Some(&b'$');
        let (row, column) = parse_cell(reference)?;
        Ok(Self {
            row,
            column,
            row_abs,
            col_abs,
        })
    }

    fn render(&self) -> String {
        let mut out = String::new();
        if self.col_abs {
            out.push('$');
        }
        out.push_str(&column_name(self.column));
        if self.row_abs {
            out.push('$');
        }
        out.push_str(&self.row.to_string());
        out
    }

    fn coord(&self, rows_axis: bool) -> usize {
        if rows_axis {
            self.row
        } else {
            self.column
        }
    }

    fn anchored(&self, rows_axis: bool) -> bool {
        if rows_axis {
            self.row_abs
        } else {
            self.col_abs
        }
    }

    fn with_coord(&self, coord: usize, rows_axis: bool) -> Self {
        let mut next = *self;
        if rows_axis {
            next.row = coord;
        } else {
            next.column = coord;
        }
        next
    }

    fn check_limits(&self) -> Result<(), String> {
        if self.row > 1_048_576 || self.column > 16_384 {
            return Err("formula_reference_error: shifted reference exceeds Excel limits".into());
        }
        Ok(())
    }
}

/// Moves one coordinate on the shifted axis. `None` means the cell was deleted.
fn shift_coord(
    coord: usize,
    anchored: bool,
    start: usize,
    count: usize,
    insert: bool,
) -> Option<usize> {
    if insert {
        if coord >= start && !anchored {
            coord.checked_add(count)
        } else {
            Some(coord)
        }
    } else if coord >= start && coord < start + count {
        None
    } else if coord >= start + count && !anchored {
        Some(coord - count)
    } else {
        Some(coord)
    }
}

fn shift_single(
    reference: &FormulaRef,
    start: usize,
    count: usize,
    insert: bool,
    rows_axis: bool,
) -> Result<String, String> {
    let coord = reference.coord(rows_axis);
    match shift_coord(coord, reference.anchored(rows_axis), start, count, insert) {
        None => Ok("#REF!".to_string()),
        Some(new_coord) => {
            let next = reference.with_coord(new_coord, rows_axis);
            next.check_limits()?;
            Ok(next.render())
        }
    }
}

fn shift_range(
    first: &FormulaRef,
    last: &FormulaRef,
    start: usize,
    count: usize,
    insert: bool,
    rows_axis: bool,
) -> Result<String, String> {
    let first_coord = first.coord(rows_axis);
    let last_coord = last.coord(rows_axis);
    // A deleted endpoint collapses to the edge of the surviving range, as Excel
    // does; when the two edges cross, the whole range is gone.
    let new_first =
        shift_coord(first_coord, first.anchored(rows_axis), start, count, insert).unwrap_or(start);
    let new_last = shift_coord(last_coord, last.anchored(rows_axis), start, count, insert)
        .unwrap_or_else(|| start.saturating_sub(1));
    if new_first > new_last {
        return Ok("#REF!".to_string());
    }
    let a = first.with_coord(new_first, rows_axis);
    let b = last.with_coord(new_last, rows_axis);
    a.check_limits()?;
    b.check_limits()?;
    Ok(format!("{}:{}", a.render(), b.render()))
}

/// Sheet spec in front of the `!` at `start`, quoted or bare.
///
/// A 3D spec (`Sheet1:Sheet3`) is returned whole, colon included.
fn sheet_prefix(formula: &str, start: usize) -> Option<&str> {
    let bang = start.checked_sub(1)?;
    if formula.as_bytes().get(bang) != Some(&b'!') {
        return None;
    }
    let before = &formula[..bang];
    if let Some(stripped) = before.strip_suffix('\'') {
        let open = stripped.rfind('\'')?;
        return Some(&stripped[open + 1..]);
    }
    let name_start = before
        .rfind(|c: char| !(c.is_alphanumeric() || c == '_' || c == '.' || c == ':'))
        .map(|index| index + 1)
        .unwrap_or(0);
    (name_start < before.len()).then(|| &before[name_start..])
}

/// Shifts the cell references inside a formula after rows or columns are
/// inserted or deleted, mirroring Excel:
///
/// - relative references on the shifted axis move with the data;
/// - absolute references (`$A$1`, `$A1`, `A$1`) keep the anchored part;
/// - references to deleted cells become `#REF!`;
/// - ranges shrink when an edge is deleted and become `#REF!` when they vanish;
/// - references to other sheets are left alone.
///
/// References on the other axis never change.
pub(super) fn shift_formula_references(
    formula: &str,
    sheet_name: &str,
    start: usize,
    count: usize,
    insert: bool,
    rows_axis: bool,
) -> Result<String, String> {
    let mut output = String::with_capacity(formula.len());
    let mut last = 0;
    for m in FORMULA_REFERENCE_REGEX.find_iter(formula) {
        let before = m
            .start()
            .checked_sub(1)
            .and_then(|i| formula.as_bytes().get(i))
            .copied();
        let after = formula.as_bytes().get(m.end()).copied();
        if before.is_some_and(|b| b.is_ascii_alphanumeric() || b == b'_')
            || after.is_some_and(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'(')
        {
            continue;
        }
        // A reference to another sheet is not affected by edits on this one.
        // A 3D spec (`Sheet1:Sheet3!A1`) spans several sheets, so it is left
        // alone rather than shifted by a guess about sheet order.
        if let Some(prefix) = sheet_prefix(formula, m.start()) {
            if prefix.contains(':') || !prefix.eq_ignore_ascii_case(sheet_name) {
                continue;
            }
        }
        let text = &formula[m.start()..m.end()];
        output.push_str(&formula[last..m.start()]);
        match text.split_once(':') {
            Some((first, second)) => {
                let first = FormulaRef::parse(first)?;
                let second = FormulaRef::parse(second)?;
                output.push_str(&shift_range(
                    &first, &second, start, count, insert, rows_axis,
                )?);
            }
            None => {
                let reference = FormulaRef::parse(text)?;
                output.push_str(&shift_single(&reference, start, count, insert, rows_axis)?);
            }
        }
        last = m.end();
    }
    output.push_str(&formula[last..]);
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn evaluates_arithmetic_functions_and_ranges() {
        assert_eq!(
            parse_formula("=SUM(A1:A3)*2+ROUND(1.25,1)", |r, c| Ok(Some(
                (r + c) as f64
            )))
            .unwrap(),
            19.3
        );
    }
    #[test]
    fn translates_relative_and_absolute_references() {
        assert_eq!(
            translate_formula("=A1+$B$2+C$3+$D4", 1, 1, 2, 3).unwrap(),
            "=C2+$B$2+E$3+$D5"
        );
    }
    #[test]
    fn rejects_division_by_zero_and_unknown_functions() {
        assert!(parse_formula("=1/0", |_, _| Ok(None)).is_err());
        assert!(parse_formula("=BOGUS(1)", |_, _| Ok(None)).is_err());
    }
    #[test]
    fn extracts_cell_references() {
        assert_eq!(formula_references("=A2+B2").unwrap(), vec![(2, 1), (2, 2)]);
    }

    #[test]
    fn shifts_relative_references_on_insert() {
        // Insert one row at row 2: references at or after row 2 move down.
        assert_eq!(
            shift_formula_references("=A1+B2+C3", "Sheet1", 2, 1, true, true).unwrap(),
            "=A1+B3+C4"
        );
        // Insert two columns at column B: references at or after B move right.
        assert_eq!(
            shift_formula_references("=A1+B1+C1", "Sheet1", 2, 2, true, false).unwrap(),
            "=A1+D1+E1"
        );
    }

    #[test]
    fn shifts_relative_references_on_delete() {
        // Delete row 2: later references move up, the deleted one becomes #REF!.
        assert_eq!(
            shift_formula_references("=A1+B2+C3", "Sheet1", 2, 1, false, true).unwrap(),
            "=A1+#REF!+C2"
        );
        // Delete column B: C1 becomes B1.
        assert_eq!(
            shift_formula_references("=A1+C1", "Sheet1", 2, 1, false, false).unwrap(),
            "=A1+B1"
        );
    }

    #[test]
    fn keeps_absolute_references_anchored() {
        // Row axis: $A$1 and A$1 keep their row; $A2 keeps its column only.
        assert_eq!(
            shift_formula_references("=$A$1+A$1+$A2+A2", "Sheet1", 2, 1, true, true).unwrap(),
            "=$A$1+A$1+$A3+A3"
        );
        // Column axis: $A$1 and $A1 keep their column; B$1 keeps its row only.
        assert_eq!(
            shift_formula_references("=$A$1+$A1+B$1+B1", "Sheet1", 2, 1, true, false).unwrap(),
            "=$A$1+$A1+C$1+C1"
        );
    }

    #[test]
    fn leaves_other_axis_and_function_names_alone() {
        // Row insert must not touch column letters, and LOG10 is not a cell.
        assert_eq!(
            shift_formula_references("=LOG10(A2)+SUM(B2:B4)", "Sheet1", 2, 1, true, true).unwrap(),
            "=LOG10(A3)+SUM(B3:B5)"
        );
    }

    #[test]
    fn shrinks_ranges_when_an_edge_is_deleted() {
        // Deleting rows 2-3 from A1:A5 leaves A1:A3.
        assert_eq!(
            shift_formula_references("=SUM(A1:A5)", "Sheet1", 2, 2, false, true).unwrap(),
            "=SUM(A1:A3)"
        );
        // The first edge inside the deleted block collapses to the block start.
        assert_eq!(
            shift_formula_references("=SUM(A2:A5)", "Sheet1", 2, 2, false, true).unwrap(),
            "=SUM(A2:A3)"
        );
        // A range fully inside the deleted block is gone.
        assert_eq!(
            shift_formula_references("=SUM(A2:A3)", "Sheet1", 2, 2, false, true).unwrap(),
            "=SUM(#REF!)"
        );
        // Ranges move as a whole on insert.
        assert_eq!(
            shift_formula_references("=SUM(A1:A5)", "Sheet1", 2, 1, true, true).unwrap(),
            "=SUM(A1:A6)"
        );
    }

    #[test]
    fn leaves_references_to_other_sheets_alone() {
        // Editing Sheet1 must not move a reference into Sheet2.
        assert_eq!(
            shift_formula_references("=Sheet2!A5+A5", "Sheet1", 2, 1, true, true).unwrap(),
            "=Sheet2!A5+A6"
        );
        // A reference back into the edited sheet does move.
        assert_eq!(
            shift_formula_references("=Sheet1!A5", "Sheet1", 2, 1, true, true).unwrap(),
            "=Sheet1!A6"
        );
        // Quoted sheet names work too, and matching is case-insensitive.
        assert_eq!(
            shift_formula_references("='My Sheet'!A5+'my sheet'!A5", "My Sheet", 2, 1, true, true)
                .unwrap(),
            "='My Sheet'!A6+'my sheet'!A6"
        );
    }

    #[test]
    fn leaves_3d_references_alone() {
        // A 3D spec spans several sheets; sheet order is unknown here, so the
        // reference is kept as written instead of shifted by a guess.
        assert_eq!(
            shift_formula_references("=SUM(Sheet1:Sheet3!A5)", "Sheet1", 2, 1, true, true).unwrap(),
            "=SUM(Sheet1:Sheet3!A5)"
        );
        assert_eq!(
            shift_formula_references("=SUM(Sheet1:Sheet3!A5)", "Sheet3", 2, 1, true, true).unwrap(),
            "=SUM(Sheet1:Sheet3!A5)"
        );
    }

    #[test]
    fn shifts_spill_reference_anchors() {
        // `A5#` refers to the spill range of A5, so the anchor moves with it.
        assert_eq!(
            shift_formula_references("=SUM(A5#)", "Sheet1", 2, 1, true, true).unwrap(),
            "=SUM(A6#)"
        );
        assert_eq!(
            shift_formula_references("=SUM(B1#)", "Sheet1", 2, 1, true, false).unwrap(),
            "=SUM(C1#)"
        );
    }
}
