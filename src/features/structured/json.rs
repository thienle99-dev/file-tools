//! JSON read, query, patch (RFC 6902), validation, formatting and diff.
//!
//! Reads are bounded by the server-wide max file size. Mutating tools patch an
//! in-memory document first, so a failed operation never touches the file.

use std::path::Path;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::shared::file_io::write_coordinator::WriteCoordinator;

use super::{bounded_limit, read_text, write_text};

/// Result of reading a JSON file, optionally at a JSON Pointer.
#[derive(Debug, Clone, Serialize)]
pub struct JsonReadResult {
    pub value: Value,
    #[serde(rename = "type")]
    pub value_type: &'static str,
    pub pointer: String,
    pub size_bytes: u64,
    pub had_bom: bool,
}

/// One JSONPath or JSON Pointer match.
#[derive(Debug, Clone, Serialize)]
pub struct JsonQueryMatch {
    pub path: String,
    pub value: Value,
}

#[derive(Debug, Clone, Serialize)]
pub struct JsonQueryResult {
    pub matches: Vec<JsonQueryMatch>,
    pub count: usize,
    pub truncated: bool,
    pub query_type: &'static str,
}

/// One RFC 6902 operation.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct JsonPatchOperation {
    /// `add`, `remove`, `replace`, `move`, `copy` or `test`.
    pub op: String,
    /// JSON Pointer target.
    pub path: String,
    /// Source pointer for `move` and `copy`.
    #[serde(default)]
    pub from: Option<String>,
    /// Operation value; may be JSON null.
    #[serde(default, deserialize_with = "deserialize_present_value")]
    #[schemars(with = "Option<serde_json::Value>")]
    pub value: Option<Value>,
}

/// Deserializes a present field, preserving an explicit JSON `null` as
/// `Some(Value::Null)`. A missing field still yields `None`.
fn deserialize_present_value<'de, D>(deserializer: D) -> Result<Option<Value>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Value::deserialize(deserializer).map(Some)
}

#[derive(Debug, Clone, Serialize)]
pub struct JsonPatchResult {
    pub applied: bool,
    pub changed: bool,
    pub operations: usize,
    pub before_bytes: u64,
    pub after_bytes: u64,
    pub result: Value,
}

#[derive(Debug, Clone, Serialize)]
pub struct JsonValidation {
    pub valid: bool,
    pub error: Option<String>,
    pub line: Option<usize>,
    pub column: Option<usize>,
    pub top_level_type: Option<&'static str>,
    pub size_bytes: u64,
    pub had_bom: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct JsonFormatResult {
    pub applied: bool,
    pub changed: bool,
    pub before_bytes: u64,
    pub after_bytes: u64,
    pub content: String,
    pub truncated: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct JsonDifference {
    pub path: String,
    pub kind: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub left: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub right: Option<Value>,
}

#[derive(Debug, Clone, Serialize)]
pub struct JsonDiffResult {
    pub identical: bool,
    pub differences: Vec<JsonDifference>,
    pub truncated: bool,
    pub left_size_bytes: u64,
    pub right_size_bytes: u64,
}

/// Largest preview returned by `format_json`.
const PREVIEW_LIMIT: usize = 64 * 1024;

fn value_type(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

/// Parses JSON, tolerating a UTF-8 BOM.
pub fn parse_json(content: &str) -> Result<Value, String> {
    let body = content.strip_prefix('\u{feff}').unwrap_or(content);
    serde_json::from_str(body).map_err(|error| {
        format!(
            "invalid_json: line {} column {}: {}",
            error.line(),
            error.column(),
            error
        )
    })
}

/// Reads a JSON file and optionally resolves a JSON Pointer.
pub fn read_json(
    path: &Path,
    max_bytes: u64,
    pointer: Option<&str>,
) -> Result<JsonReadResult, String> {
    let content = read_text(path, max_bytes)?;
    let size_bytes = content.len() as u64;
    let had_bom = content.starts_with('\u{feff}');
    let document = parse_json(&content)?;
    let pointer = pointer.unwrap_or("");
    let value = if pointer.is_empty() {
        document
    } else {
        document
            .pointer(pointer)
            .cloned()
            .ok_or_else(|| format!("pointer_not_found: no value at {pointer}"))?
    };
    Ok(JsonReadResult {
        value_type: value_type(&value),
        value,
        pointer: pointer.to_string(),
        size_bytes,
        had_bom,
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum QueryType {
    Pointer,
    JsonPath,
}

impl QueryType {
    fn label(self) -> &'static str {
        match self {
            QueryType::Pointer => "pointer",
            QueryType::JsonPath => "jsonpath",
        }
    }
}

fn resolve_query_type(query: &str, requested: Option<&str>) -> Result<QueryType, String> {
    match requested.map(str::trim).filter(|value| !value.is_empty()) {
        Some("pointer") => Ok(QueryType::Pointer),
        Some("jsonpath") => Ok(QueryType::JsonPath),
        Some(other) => Err(format!(
            "invalid_query_type: expected \"pointer\" or \"jsonpath\", got {other}"
        )),
        None if query.is_empty() || query.starts_with('/') => Ok(QueryType::Pointer),
        None => Ok(QueryType::JsonPath),
    }
}

/// Queries a JSON file with a JSON Pointer or a JSONPath subset.
pub fn query_json(
    path: &Path,
    max_bytes: u64,
    query: &str,
    query_type: Option<&str>,
    max_results: Option<usize>,
) -> Result<JsonQueryResult, String> {
    let content = read_text(path, max_bytes)?;
    let document = parse_json(&content)?;
    let query_type = resolve_query_type(query, query_type)?;
    let limit = bounded_limit(max_results, 200, 1000);

    let matches = match query_type {
        QueryType::Pointer => {
            let pointer = if query.is_empty() { "" } else { query };
            document
                .pointer(pointer)
                .map(|value| {
                    vec![JsonQueryMatch {
                        path: pointer.to_string(),
                        value: value.clone(),
                    }]
                })
                .unwrap_or_default()
        }
        QueryType::JsonPath => {
            let steps = parse_jsonpath(query)?;
            let (found, truncated) = evaluate_jsonpath_limited(&document, &steps, limit);
            let matches = found
                .into_iter()
                .map(|(path, value)| JsonQueryMatch {
                    path,
                    value: value.clone(),
                })
                .collect::<Vec<_>>();
            return Ok(JsonQueryResult {
                count: matches.len(),
                matches,
                truncated,
                query_type: query_type.label(),
            });
        }
    };

    let count = matches.len();
    let truncated = count > limit;
    let mut matches = matches;
    matches.truncate(limit);
    let count = matches.len();
    Ok(JsonQueryResult {
        matches,
        count,
        truncated,
        query_type: query_type.label(),
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Step {
    Key(String),
    Index(isize),
    Wildcard,
    RecursiveKey(String),
    RecursiveWildcard,
}

/// Parses a JSONPath subset: `$`, `.key`, `['key']`, `[n]`, `[*]`, `..key`
/// and `..*`.
fn parse_jsonpath(query: &str) -> Result<Vec<Step>, String> {
    let query = query.trim();
    if query.is_empty() {
        return Err("invalid_jsonpath: query is empty".into());
    }
    let normalized;
    let query = if query.starts_with('$') {
        query
    } else {
        normalized = format!("${query}");
        &normalized
    };
    let bytes = query.as_bytes();
    let mut index = 1;
    let mut steps = Vec::new();

    while index < bytes.len() {
        match bytes[index] {
            b'.' => {
                if bytes.get(index + 1) == Some(&b'.') {
                    index += 2;
                    if bytes.get(index) == Some(&b'*') {
                        steps.push(Step::RecursiveWildcard);
                        index += 1;
                    } else {
                        let start = index;
                        while index < bytes.len() && !matches!(bytes[index], b'.' | b'[') {
                            index += 1;
                        }
                        if start == index {
                            return Err("invalid_jsonpath: expected a key after '..'".into());
                        }
                        steps.push(Step::RecursiveKey(query[start..index].to_string()));
                    }
                } else {
                    index += 1;
                    if bytes.get(index) == Some(&b'*') {
                        steps.push(Step::Wildcard);
                        index += 1;
                    } else {
                        let start = index;
                        while index < bytes.len() && !matches!(bytes[index], b'.' | b'[') {
                            index += 1;
                        }
                        if start == index {
                            return Err("invalid_jsonpath: expected a key after '.'".into());
                        }
                        steps.push(Step::Key(query[start..index].to_string()));
                    }
                }
            }
            b'[' => {
                index += 1;
                while bytes.get(index).is_some_and(u8::is_ascii_whitespace) {
                    index += 1;
                }
                if bytes.get(index) == Some(&b'*') {
                    index += 1;
                    while bytes.get(index).is_some_and(u8::is_ascii_whitespace) {
                        index += 1;
                    }
                    if bytes.get(index) != Some(&b']') {
                        return Err("invalid_jsonpath: expected ']' after '*'".into());
                    }
                    index += 1;
                    steps.push(Step::Wildcard);
                    continue;
                }
                if matches!(bytes.get(index), Some(b'\'') | Some(b'"')) {
                    let quote = bytes[index];
                    index += 1;
                    let mut key = String::new();
                    let mut closed = false;
                    while index < bytes.len() {
                        let byte = bytes[index];
                        if byte == b'\\' {
                            index += 1;
                            match bytes.get(index) {
                                Some(escaped) => {
                                    key.push(*escaped as char);
                                    index += 1;
                                }
                                None => {
                                    return Err("invalid_jsonpath: dangling escape in key".into())
                                }
                            }
                        } else if byte == quote {
                            index += 1;
                            closed = true;
                            break;
                        } else {
                            let rest = &query[index..];
                            let ch = rest
                                .chars()
                                .next()
                                .ok_or_else(|| "invalid_jsonpath: unterminated key".to_string())?;
                            key.push(ch);
                            index += ch.len_utf8();
                        }
                    }
                    if !closed {
                        return Err("invalid_jsonpath: unterminated quoted key".into());
                    }
                    while bytes.get(index).is_some_and(u8::is_ascii_whitespace) {
                        index += 1;
                    }
                    if bytes.get(index) != Some(&b']') {
                        return Err("invalid_jsonpath: expected ']' after key".into());
                    }
                    index += 1;
                    steps.push(Step::Key(key));
                    continue;
                }
                let start = index;
                if bytes.get(index) == Some(&b'-') {
                    index += 1;
                }
                let digits = index;
                while bytes.get(index).is_some_and(u8::is_ascii_digit) {
                    index += 1;
                }
                if digits == index {
                    return Err(format!(
                        "invalid_jsonpath: expected a key, '*' or index at byte {start}"
                    ));
                }
                let raw = &query[start..index];
                let parsed = raw
                    .parse::<isize>()
                    .map_err(|_| format!("invalid_jsonpath: index {raw} is out of range"))?;
                while bytes.get(index).is_some_and(u8::is_ascii_whitespace) {
                    index += 1;
                }
                if bytes.get(index) != Some(&b']') {
                    return Err("invalid_jsonpath: expected ']' after index".into());
                }
                index += 1;
                steps.push(Step::Index(parsed));
            }
            other => {
                return Err(format!(
                    "invalid_jsonpath: unexpected character '{}' at byte {index}",
                    other as char
                ))
            }
        }
    }

    Ok(steps)
}

fn pointer_token(token: &str) -> String {
    token.replace('~', "~0").replace('/', "~1")
}

fn child_pointer(parent: &str, token: &str) -> String {
    format!("{parent}/{}", pointer_token(token))
}

fn evaluate_jsonpath_limited<'a>(
    document: &'a Value,
    steps: &[Step],
    limit: usize,
) -> (Vec<(String, &'a Value)>, bool) {
    if steps.is_empty() {
        return (vec![(String::new(), document)], false);
    }
    let prefix = evaluate_jsonpath(document, &steps[..steps.len() - 1]);
    let mut matches = Vec::with_capacity(limit.saturating_add(1));
    for (path, value) in prefix {
        if collect_final_step(value, &path, steps.last().unwrap(), &mut matches, limit + 1) {
            break;
        }
    }
    let truncated = matches.len() > limit;
    matches.truncate(limit);
    (matches, truncated)
}

fn collect_final_step<'a>(
    value: &'a Value,
    path: &str,
    step: &Step,
    out: &mut Vec<(String, &'a Value)>,
    cap: usize,
) -> bool {
    match step {
        Step::Key(key) => {
            if let Some(child) = value.get(key.as_str()) {
                out.push((child_pointer(path, key), child));
            }
        }
        Step::Index(requested) => {
            if let Some(items) = value.as_array() {
                let len = items.len() as isize;
                let resolved = if *requested < 0 {
                    len + *requested
                } else {
                    *requested
                };
                if resolved >= 0 && resolved < len {
                    out.push((
                        child_pointer(path, &resolved.to_string()),
                        &items[resolved as usize],
                    ));
                }
            }
        }
        Step::Wildcard => match value {
            Value::Object(map) => {
                for (key, child) in map {
                    out.push((child_pointer(path, key), child));
                    if out.len() >= cap {
                        return true;
                    }
                }
            }
            Value::Array(items) => {
                for (index, child) in items.iter().enumerate() {
                    out.push((child_pointer(path, &index.to_string()), child));
                    if out.len() >= cap {
                        return true;
                    }
                }
            }
            _ => {}
        },
        Step::RecursiveKey(key) => {
            if collect_recursive_limited(value, path, Some(key), out, cap) {
                return true;
            }
        }
        Step::RecursiveWildcard => {
            if collect_recursive_limited(value, path, None, out, cap) {
                return true;
            }
        }
    }
    out.len() >= cap
}

fn collect_recursive_limited<'a>(
    value: &'a Value,
    path: &str,
    key: Option<&str>,
    out: &mut Vec<(String, &'a Value)>,
    cap: usize,
) -> bool {
    match value {
        Value::Object(map) => {
            for (name, child) in map {
                let child_path = child_pointer(path, name);
                if key.is_none() || key == Some(name.as_str()) {
                    out.push((child_path.clone(), child));
                    if out.len() >= cap {
                        return true;
                    }
                }
                if collect_recursive_limited(child, &child_path, key, out, cap) {
                    return true;
                }
            }
        }
        Value::Array(items) => {
            for (index, child) in items.iter().enumerate() {
                let child_path = child_pointer(path, &index.to_string());
                if key.is_none() {
                    out.push((child_path.clone(), child));
                    if out.len() >= cap {
                        return true;
                    }
                }
                if collect_recursive_limited(child, &child_path, key, out, cap) {
                    return true;
                }
            }
        }
        _ => {}
    }
    false
}

fn evaluate_jsonpath<'a>(document: &'a Value, steps: &[Step]) -> Vec<(String, &'a Value)> {
    let mut current: Vec<(String, &Value)> = vec![(String::new(), document)];
    for step in steps {
        let mut next = Vec::new();
        match step {
            Step::Key(key) => {
                for (path, value) in current {
                    if let Some(child) = value.get(key.as_str()) {
                        next.push((child_pointer(&path, key), child));
                    }
                }
            }
            Step::Index(requested) => {
                for (path, value) in current {
                    let Some(items) = value.as_array() else {
                        continue;
                    };
                    let len = items.len() as isize;
                    let resolved = if *requested < 0 {
                        len + *requested
                    } else {
                        *requested
                    };
                    if resolved >= 0 && resolved < len {
                        let child = &items[resolved as usize];
                        next.push((child_pointer(&path, &resolved.to_string()), child));
                    }
                }
            }
            Step::Wildcard => {
                for (path, value) in current {
                    match value {
                        Value::Object(map) => {
                            for (key, child) in map {
                                next.push((child_pointer(&path, key), child));
                            }
                        }
                        Value::Array(items) => {
                            for (index, child) in items.iter().enumerate() {
                                next.push((child_pointer(&path, &index.to_string()), child));
                            }
                        }
                        _ => {}
                    }
                }
            }
            Step::RecursiveKey(key) => {
                for (path, value) in current {
                    collect_recursive(value, &path, Some(key), &mut next);
                }
            }
            Step::RecursiveWildcard => {
                for (path, value) in current {
                    collect_recursive(value, &path, None, &mut next);
                }
            }
        }
        current = next;
    }
    current
}

fn collect_recursive<'a>(
    value: &'a Value,
    path: &str,
    key: Option<&str>,
    out: &mut Vec<(String, &'a Value)>,
) {
    match value {
        Value::Object(map) => {
            for (name, child) in map {
                let child_path = child_pointer(path, name);
                if key.is_none() || key == Some(name.as_str()) {
                    out.push((child_path.clone(), child));
                }
                collect_recursive(child, &child_path, key, out);
            }
        }
        Value::Array(items) => {
            for (index, child) in items.iter().enumerate() {
                let child_path = child_pointer(path, &index.to_string());
                if key.is_none() {
                    out.push((child_path.clone(), child));
                }
                collect_recursive(child, &child_path, key, out);
            }
        }
        _ => {}
    }
}

/// Applies RFC 6902 operations to a JSON file.
///
/// `dry_run` keeps the file untouched and only returns the resulting document.
pub fn patch_json(
    coordinator: &WriteCoordinator,
    path: &Path,
    max_bytes: u64,
    operations: &[JsonPatchOperation],
    dry_run: bool,
) -> Result<JsonPatchResult, String> {
    let original = read_text(path, max_bytes)?;
    let before_bytes = original.len() as u64;
    let mut document = parse_json(&original)?;
    for (index, operation) in operations.iter().enumerate() {
        apply_patch_operation(&mut document, operation)
            .map_err(|error| format!("{error} [operation {}]", index + 1))?;
    }

    let indent = detect_indent(&original);
    let output = with_trailing_newline(serialize_json(&document, indent.as_deref())?, &original);
    let after_bytes = output.len() as u64;
    let changed = output != original;
    if !dry_run && changed {
        write_text(coordinator, path, &output)?;
    }
    Ok(JsonPatchResult {
        applied: !dry_run && changed,
        changed,
        operations: operations.len(),
        before_bytes,
        after_bytes,
        result: document,
    })
}

fn apply_patch_operation(
    document: &mut Value,
    operation: &JsonPatchOperation,
) -> Result<(), String> {
    let value = || {
        operation.value.clone().ok_or_else(|| {
            format!(
                "invalid_patch: operation '{}' requires a value",
                operation.op
            )
        })
    };
    match operation.op.as_str() {
        "add" => add_value(document, &operation.path, value()?),
        "remove" => remove_value(document, &operation.path).map(|_| ()),
        "replace" => replace_value(document, &operation.path, value()?),
        "move" => {
            let from = operation
                .from
                .as_deref()
                .ok_or_else(|| "invalid_patch: move requires 'from'".to_string())?;
            let removed = remove_value(document, from)?;
            add_value(document, &operation.path, removed)
        }
        "copy" => {
            let from = operation
                .from
                .as_deref()
                .ok_or_else(|| "invalid_patch: copy requires 'from'".to_string())?;
            let copied = get_at(document, &pointer_tokens(from)?)
                .cloned()
                .ok_or_else(|| format!("pointer_not_found: no value at {from}"))?;
            add_value(document, &operation.path, copied)
        }
        "test" => {
            let expected = value()?;
            let actual = get_at(document, &pointer_tokens(&operation.path)?)
                .ok_or_else(|| format!("pointer_not_found: no value at {}", operation.path))?;
            if *actual == expected {
                Ok(())
            } else {
                Err(format!(
                    "patch_test_failed: value at {} does not match",
                    operation.path
                ))
            }
        }
        other => Err(format!("invalid_patch_op: unsupported operation '{other}'")),
    }
}

fn pointer_tokens(path: &str) -> Result<Vec<String>, String> {
    if path.is_empty() {
        return Ok(Vec::new());
    }
    if !path.starts_with('/') {
        return Err(format!(
            "invalid_pointer: expected an empty pointer or one starting with '/': {path}"
        ));
    }
    path.split('/')
        .skip(1)
        .map(|token| {
            let mut decoded = String::new();
            let mut chars = token.chars();
            while let Some(ch) = chars.next() {
                if ch == '~' {
                    match chars.next() {
                        Some('0') => decoded.push('~'),
                        Some('1') => decoded.push('/'),
                        _ => return Err(format!("invalid_pointer: bad '~' escape in {path}")),
                    }
                } else {
                    decoded.push(ch);
                }
            }
            Ok(decoded)
        })
        .collect()
}

fn array_index(token: &str, len: usize, allow_end: bool) -> Result<usize, String> {
    if token == "-" && allow_end {
        return Ok(len);
    }
    let index = token
        .parse::<usize>()
        .map_err(|_| format!("invalid_pointer: array index '{token}' is not a number"))?;
    if index > len || (!allow_end && index == len) {
        return Err(format!(
            "pointer_not_found: array index {index} is out of bounds"
        ));
    }
    Ok(index)
}

fn get_at<'a>(value: &'a Value, tokens: &[String]) -> Option<&'a Value> {
    let mut current = value;
    for token in tokens {
        current = match current {
            Value::Object(map) => map.get(token)?,
            Value::Array(items) => items.get(token.parse::<usize>().ok()?)?,
            _ => return None,
        };
    }
    Some(current)
}

fn get_at_mut<'a>(value: &'a mut Value, tokens: &[String]) -> Option<&'a mut Value> {
    let mut current = value;
    for token in tokens {
        current = match current {
            Value::Object(map) => map.get_mut(token)?,
            Value::Array(items) => {
                let index = token.parse::<usize>().ok()?;
                items.get_mut(index)?
            }
            _ => return None,
        };
    }
    Some(current)
}

fn add_value(document: &mut Value, path: &str, value: Value) -> Result<(), String> {
    let tokens = pointer_tokens(path)?;
    let Some((last, parents)) = tokens.split_last() else {
        *document = value;
        return Ok(());
    };
    let parent = get_at_mut(document, parents)
        .ok_or_else(|| format!("pointer_not_found: no parent at {path}"))?;
    match parent {
        Value::Object(map) => {
            map.insert(last.clone(), value);
            Ok(())
        }
        Value::Array(items) => {
            let index = array_index(last, items.len(), true)?;
            items.insert(index, value);
            Ok(())
        }
        _ => Err(format!(
            "invalid_patch_target: parent of {path} is not an object or array"
        )),
    }
}

fn remove_value(document: &mut Value, path: &str) -> Result<Value, String> {
    let tokens = pointer_tokens(path)?;
    let Some((last, parents)) = tokens.split_last() else {
        return Err("invalid_patch: cannot remove the document root".into());
    };
    let parent = get_at_mut(document, parents)
        .ok_or_else(|| format!("pointer_not_found: no parent at {path}"))?;
    match parent {
        Value::Object(map) => map
            .remove(last)
            .ok_or_else(|| format!("pointer_not_found: no value at {path}")),
        Value::Array(items) => {
            let index = array_index(last, items.len(), false)?;
            Ok(items.remove(index))
        }
        _ => Err(format!(
            "invalid_patch_target: parent of {path} is not an object or array"
        )),
    }
}

fn replace_value(document: &mut Value, path: &str, value: Value) -> Result<(), String> {
    let tokens = pointer_tokens(path)?;
    if tokens.is_empty() {
        *document = value;
        return Ok(());
    }
    let slot = get_at_mut(document, &tokens)
        .ok_or_else(|| format!("pointer_not_found: no value at {path}"))?;
    *slot = value;
    Ok(())
}

/// Detects the indentation already used by a document. `None` means compact.
fn detect_indent(content: &str) -> Option<Vec<u8>> {
    if !content.contains('\n') {
        return None;
    }
    for line in content.lines().skip(1) {
        let trimmed = line.trim_start();
        if trimmed.is_empty() || trimmed.len() == line.len() {
            continue;
        }
        let whitespace = &line[..line.len() - trimmed.len()];
        if whitespace.starts_with('\t') {
            return Some(vec![b'\t']);
        }
        return Some(vec![b' '; whitespace.len().clamp(1, 8)]);
    }
    Some(vec![b' '; 2])
}

fn serialize_json(value: &Value, indent: Option<&[u8]>) -> Result<String, String> {
    match indent {
        None => serde_json::to_string(value).map_err(|error| format!("json_serialize: {error}")),
        Some(indent) => {
            let mut buffer = Vec::new();
            let formatter = serde_json::ser::PrettyFormatter::with_indent(indent);
            let mut serializer = serde_json::Serializer::with_formatter(&mut buffer, formatter);
            value
                .serialize(&mut serializer)
                .map_err(|error| format!("json_serialize: {error}"))?;
            String::from_utf8(buffer).map_err(|error| format!("json_serialize: {error}"))
        }
    }
}

fn with_trailing_newline(mut output: String, original: &str) -> String {
    if original.ends_with('\n') && !output.ends_with('\n') {
        output.push('\n');
    }
    output
}

fn sort_json(value: &Value) -> Value {
    match value {
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            let mut sorted = Map::new();
            for key in keys {
                sorted.insert(key.clone(), sort_json(&map[key]));
            }
            Value::Object(sorted)
        }
        Value::Array(items) => Value::Array(items.iter().map(sort_json).collect()),
        other => other.clone(),
    }
}

/// Validates JSON syntax and reports line/column on failure.
pub fn validate_json(path: &Path, max_bytes: u64) -> Result<JsonValidation, String> {
    let content = read_text(path, max_bytes)?;
    let size_bytes = content.len() as u64;
    let had_bom = content.starts_with('\u{feff}');
    match parse_json(&content) {
        Ok(value) => Ok(JsonValidation {
            valid: true,
            error: None,
            line: None,
            column: None,
            top_level_type: Some(value_type(&value)),
            size_bytes,
            had_bom,
        }),
        Err(error) => {
            let (line, column) = parse_error_position(&error);
            Ok(JsonValidation {
                valid: false,
                error: Some(error),
                line,
                column,
                top_level_type: None,
                size_bytes,
                had_bom,
            })
        }
    }
}

fn parse_error_position(error: &str) -> (Option<usize>, Option<usize>) {
    // `invalid_json: line 3 column 7: ...`
    let after_line = error.split("line ").nth(1);
    let Some(rest) = after_line else {
        return (None, None);
    };
    let mut parts = rest.split(" column ");
    let line = parts.next().and_then(|value| value.trim().parse().ok());
    let column = parts
        .next()
        .and_then(|value| value.split(':').next())
        .and_then(|value| value.trim().parse().ok());
    (line, column)
}

/// Pretty-prints or compacts a JSON file. `indent` 0 compacts; default 2.
pub fn format_json(
    coordinator: &WriteCoordinator,
    path: &Path,
    max_bytes: u64,
    indent: Option<u8>,
    sort_keys: bool,
    dry_run: bool,
) -> Result<JsonFormatResult, String> {
    let indent = indent.unwrap_or(2);
    if indent > 8 {
        return Err("invalid_indent: must be between 0 and 8".into());
    }
    let original = read_text(path, max_bytes)?;
    let before_bytes = original.len() as u64;
    let mut document = parse_json(&original)?;
    if sort_keys {
        document = sort_json(&document);
    }
    let indent_bytes = if indent == 0 {
        None
    } else {
        Some(vec![b' '; indent as usize])
    };
    let output = with_trailing_newline(
        serialize_json(&document, indent_bytes.as_deref())?,
        &original,
    );
    let after_bytes = output.len() as u64;
    let changed = output != original;
    if !dry_run && changed {
        write_text(coordinator, path, &output)?;
    }
    let truncated = output.len() > PREVIEW_LIMIT;
    let content = if truncated {
        output
            .char_indices()
            .take_while(|(index, _)| *index < PREVIEW_LIMIT)
            .map(|(_, ch)| ch)
            .collect()
    } else {
        output
    };
    Ok(JsonFormatResult {
        applied: !dry_run && changed,
        changed,
        before_bytes,
        after_bytes,
        content,
        truncated,
    })
}

/// Compares two JSON files structurally.
pub fn diff_json(
    left_path: &Path,
    right_path: &Path,
    max_bytes: u64,
    max_differences: Option<usize>,
) -> Result<JsonDiffResult, String> {
    let left_content = read_text(left_path, max_bytes)?;
    let right_content = read_text(right_path, max_bytes)?;
    let left = parse_json(&left_content)?;
    let right = parse_json(&right_content)?;
    let limit = bounded_limit(max_differences, 200, 5000);

    let mut differences = Vec::new();
    let mut truncated = false;
    diff_values(&left, &right, "", limit, &mut differences, &mut truncated);

    Ok(JsonDiffResult {
        identical: differences.is_empty(),
        differences,
        truncated,
        left_size_bytes: left_content.len() as u64,
        right_size_bytes: right_content.len() as u64,
    })
}

fn diff_values(
    left: &Value,
    right: &Value,
    path: &str,
    limit: usize,
    out: &mut Vec<JsonDifference>,
    truncated: &mut bool,
) {
    if out.len() >= limit {
        *truncated = true;
        return;
    }
    if values_equal(left, right) {
        return;
    }
    match (left, right) {
        (Value::Object(left_map), Value::Object(right_map)) => {
            for (key, left_child) in left_map {
                if out.len() >= limit {
                    *truncated = true;
                    return;
                }
                let child_path = child_pointer(path, key);
                match right_map.get(key) {
                    Some(right_child) => {
                        diff_values(left_child, right_child, &child_path, limit, out, truncated)
                    }
                    None => out.push(JsonDifference {
                        path: child_path,
                        kind: "removed",
                        left: Some(left_child.clone()),
                        right: None,
                    }),
                }
            }
            for (key, right_child) in right_map {
                if left_map.contains_key(key) {
                    continue;
                }
                if out.len() >= limit {
                    *truncated = true;
                    return;
                }
                out.push(JsonDifference {
                    path: child_pointer(path, key),
                    kind: "added",
                    left: None,
                    right: Some(right_child.clone()),
                });
            }
        }
        (Value::Array(left_items), Value::Array(right_items)) => {
            let maximum = left_items.len().max(right_items.len());
            for index in 0..maximum {
                if out.len() >= limit {
                    *truncated = true;
                    return;
                }
                let child_path = child_pointer(path, &index.to_string());
                match (left_items.get(index), right_items.get(index)) {
                    (Some(left_child), Some(right_child)) => {
                        diff_values(left_child, right_child, &child_path, limit, out, truncated)
                    }
                    (Some(left_child), None) => out.push(JsonDifference {
                        path: child_path,
                        kind: "removed",
                        left: Some(left_child.clone()),
                        right: None,
                    }),
                    (None, Some(right_child)) => out.push(JsonDifference {
                        path: child_path,
                        kind: "added",
                        left: None,
                        right: Some(right_child.clone()),
                    }),
                    (None, None) => {}
                }
            }
        }
        _ => out.push(JsonDifference {
            path: path.to_string(),
            kind: "changed",
            left: Some(left.clone()),
            right: Some(right.clone()),
        }),
    }
}

/// Numbers compare by value so `1` and `1.0` are not reported as a difference.
fn values_equal(left: &Value, right: &Value) -> bool {
    match (left, right) {
        (Value::Number(left), Value::Number(right)) => {
            left.as_f64() == right.as_f64() && left.as_f64().is_some()
        }
        _ => left == right,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_temp(dir: &tempfile::TempDir, name: &str, content: &str) -> std::path::PathBuf {
        let path = dir.path().join(name);
        std::fs::write(&path, content).unwrap();
        path
    }

    fn operation(op: &str, path: &str) -> JsonPatchOperation {
        JsonPatchOperation {
            op: op.into(),
            path: path.into(),
            from: None,
            value: None,
        }
    }

    #[test]
    fn reads_pointer_and_reports_type() {
        let dir = tempfile::tempdir().unwrap();
        let path = write_temp(&dir, "report.json", r#"{"Report":{"Layout":{"rows":2}}}"#);
        let result = read_json(&path, 1000, Some("/Report/Layout/rows")).unwrap();
        assert_eq!(result.value, Value::from(2));
        assert_eq!(result.value_type, "number");
        assert!(read_json(&path, 1000, Some("/Report/Missing"))
            .unwrap_err()
            .starts_with("pointer_not_found:"));
    }

    #[test]
    fn queries_jsonpath_wildcards_indexes_and_recursive_keys() {
        let dir = tempfile::tempdir().unwrap();
        let path = write_temp(
            &dir,
            "layout.json",
            r#"{"Report":{"Layout":{"items":[{"id":1,"name":"a"},{"id":2,"name":"b"}],"rows":[1,2,3]}}}"#,
        );
        let names = query_json(&path, 1000, "$.Report.Layout.items[*].name", None, None).unwrap();
        assert_eq!(names.matches.len(), 2);
        assert_eq!(names.matches[1].path, "/Report/Layout/items/1/name");
        assert_eq!(names.matches[1].value, Value::from("b"));

        let recursive = query_json(&path, 1000, "$..id", None, None).unwrap();
        assert_eq!(recursive.matches.len(), 2);

        let index = query_json(&path, 1000, "$.Report.Layout.rows[-1]", None, None).unwrap();
        assert_eq!(index.matches[0].value, Value::from(3));

        let quoted =
            query_json(&path, 1000, "$['Report']['Layout']['rows'][0]", None, None).unwrap();
        assert_eq!(quoted.matches[0].value, Value::from(1));

        let pointer =
            query_json(&path, 1000, "/Report/Layout/rows/1", Some("pointer"), None).unwrap();
        assert_eq!(pointer.matches[0].value, Value::from(2));
        assert_eq!(pointer.query_type, "pointer");
    }

    #[test]
    fn query_limits_and_errors_are_reported() {
        let dir = tempfile::tempdir().unwrap();
        let path = write_temp(&dir, "list.json", r#"{"items":[1,2,3,4]}"#);
        let limited = query_json(&path, 1000, "$.items[*]", None, Some(2)).unwrap();
        assert_eq!(limited.matches.len(), 2);
        assert!(limited.truncated);
        assert!(query_json(&path, 1000, "$.items[", None, None)
            .unwrap_err()
            .starts_with("invalid_jsonpath:"));
        assert!(query_json(&path, 1000, "$.items", Some("xpath"), None)
            .unwrap_err()
            .starts_with("invalid_query_type:"));
    }

    #[test]
    fn applies_rfc6902_operations() {
        let dir = tempfile::tempdir().unwrap();
        let path = write_temp(
            &dir,
            "doc.json",
            "{\n  \"a\": 1,\n  \"items\": [\"x\", \"y\"]\n}\n",
        );
        let operations = vec![
            JsonPatchOperation {
                op: "add".into(),
                path: "/b".into(),
                from: None,
                value: Some(Value::from(true)),
            },
            JsonPatchOperation {
                op: "replace".into(),
                path: "/a".into(),
                from: None,
                value: Some(Value::from(2)),
            },
            JsonPatchOperation {
                op: "copy".into(),
                path: "/items/-".into(),
                from: Some("/items/0".into()),
                value: None,
            },
            JsonPatchOperation {
                op: "move".into(),
                path: "/moved".into(),
                from: Some("/b".into()),
                value: None,
            },
            JsonPatchOperation {
                op: "test".into(),
                path: "/a".into(),
                from: None,
                value: Some(Value::from(2)),
            },
            operation("remove", "/items/1"),
        ];
        let result =
            patch_json(&WriteCoordinator::new(), &path, 10_000, &operations, false).unwrap();
        assert!(result.applied);
        assert_eq!(
            result.result,
            serde_json::json!({"a": 2, "items": ["x", "x"], "moved": true})
        );
        let saved = std::fs::read_to_string(&path).unwrap();
        assert!(saved.contains("\n  \"a\": 2,"));
        assert!(saved.ends_with('\n'));
    }

    #[test]
    fn dry_run_patch_leaves_file_untouched_and_errors_abort() {
        let dir = tempfile::tempdir().unwrap();
        let path = write_temp(&dir, "doc.json", "{\"a\":1}");
        let add = JsonPatchOperation {
            op: "add".into(),
            path: "/b".into(),
            from: None,
            value: Some(Value::from(2)),
        };
        let preview = patch_json(
            &WriteCoordinator::new(),
            &path,
            1000,
            std::slice::from_ref(&add),
            true,
        )
        .unwrap();
        assert!(!preview.applied);
        assert_eq!(preview.result["b"], Value::from(2));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{\"a\":1}");

        let failing = JsonPatchOperation {
            op: "test".into(),
            path: "/a".into(),
            from: None,
            value: Some(Value::from(9)),
        };
        assert!(patch_json(
            &WriteCoordinator::new(),
            &path,
            1000,
            &[failing, add],
            false
        )
        .unwrap_err()
        .starts_with("patch_test_failed:"));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{\"a\":1}");
    }

    #[test]
    fn patch_supports_null_values_and_root_replacement() {
        let dir = tempfile::tempdir().unwrap();
        let path = write_temp(&dir, "doc.json", "{\"a\":1}");
        let add_null = JsonPatchOperation {
            op: "add".into(),
            path: "/b".into(),
            from: None,
            value: Some(Value::Null),
        };
        let replace_root = JsonPatchOperation {
            op: "replace".into(),
            path: "".into(),
            from: None,
            value: Some(serde_json::json!({"root": null})),
        };
        let result = patch_json(&WriteCoordinator::new(), &path, 1000, &[add_null], true).unwrap();
        assert_eq!(result.result, serde_json::json!({"a":1,"b":null}));
        let result =
            patch_json(&WriteCoordinator::new(), &path, 1000, &[replace_root], true).unwrap();
        assert_eq!(result.result, serde_json::json!({"root": null}));
    }

    #[test]
    fn removing_from_an_empty_array_reports_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let path = write_temp(&dir, "doc.json", "{\"items\":[]}");
        let error = patch_json(
            &WriteCoordinator::new(),
            &path,
            1000,
            &[operation("remove", "/items/0")],
            true,
        )
        .unwrap_err();
        assert!(error.starts_with("pointer_not_found:"), "{error}");
    }

    #[test]
    fn validates_syntax_with_position() {
        let dir = tempfile::tempdir().unwrap();
        let valid = write_temp(&dir, "ok.json", "{\"a\": [1, 2]}");
        let report = validate_json(&valid, 1000).unwrap();
        assert!(report.valid);
        assert_eq!(report.top_level_type, Some("object"));

        let invalid = write_temp(&dir, "bad.json", "{\n  \"a\": 1,\n}");
        let report = validate_json(&invalid, 1000).unwrap();
        assert!(!report.valid);
        assert_eq!(report.line, Some(3));
        assert!(report.error.unwrap().starts_with("invalid_json:"));
    }

    #[test]
    fn formats_with_indent_sort_and_compact() {
        let dir = tempfile::tempdir().unwrap();
        let path = write_temp(&dir, "doc.json", "{\"b\":1,\"a\":{\"z\":2,\"y\":3}}");
        let coordinator = WriteCoordinator::new();
        let pretty = format_json(&coordinator, &path, 1000, Some(4), true, true).unwrap();
        assert!(pretty.content.starts_with("{\n    \"a\": {"));
        assert!(pretty.content.contains("\"y\": 3"));
        assert!(!pretty.applied);
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "{\"b\":1,\"a\":{\"z\":2,\"y\":3}}"
        );

        let compact = format_json(&coordinator, &path, 1000, Some(0), false, true).unwrap();
        assert!(!compact.applied);
        assert_eq!(compact.content, "{\"b\":1,\"a\":{\"z\":2,\"y\":3}}");

        let applied = format_json(&coordinator, &path, 1000, Some(2), true, false).unwrap();
        assert!(applied.applied);
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "{\n  \"a\": {\n    \"y\": 3,\n    \"z\": 2\n  },\n  \"b\": 1\n}"
        );

        let compact = format_json(&coordinator, &path, 1000, Some(0), false, false).unwrap();
        assert!(compact.applied);
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "{\"a\":{\"y\":3,\"z\":2},\"b\":1}"
        );
    }

    #[test]
    fn diffs_objects_arrays_and_numeric_equivalence() {
        let dir = tempfile::tempdir().unwrap();
        let left = write_temp(
            &dir,
            "left.json",
            r#"{"a":1,"b":[1,2],"removed":true,"same":1.0}"#,
        );
        let right = write_temp(
            &dir,
            "right.json",
            r#"{"a":1.0,"b":[1,3],"added":"x","same":1}"#,
        );
        let result = diff_json(&left, &right, 1000, None).unwrap();
        assert!(!result.identical);
        let kinds: Vec<_> = result
            .differences
            .iter()
            .map(|difference| (difference.path.as_str(), difference.kind))
            .collect();
        assert_eq!(
            kinds,
            vec![
                ("/b/1", "changed"),
                ("/removed", "removed"),
                ("/added", "added"),
            ]
        );

        let same = diff_json(&left, &left, 1000, None).unwrap();
        assert!(same.identical);

        let limited = diff_json(&left, &right, 1000, Some(1)).unwrap();
        assert_eq!(limited.differences.len(), 1);
        assert!(limited.truncated);
    }
}
