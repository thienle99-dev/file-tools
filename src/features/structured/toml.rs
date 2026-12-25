//! TOML reading and path-based editing.
//!
//! `toml_edit` keeps the original document representation, so an edit rewrites
//! only the edited value: comments, key order and layout elsewhere in the file
//! survive. A failed operation never touches the file because the whole
//! document is patched in memory first.

use std::path::Path;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value as JsonValue};
use toml_edit::{Array, DocumentMut, InlineTable, Item, Table, Value};

use crate::shared::file_io::write_coordinator::WriteCoordinator;

use super::path::{format_path, parse_path, Segment};
use super::{deserialize_present_value, read_text, write_text};

/// Largest preview returned by `patch_toml`.
const PREVIEW_LIMIT: usize = 64 * 1024;

/// One TOML patch operation.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct TomlPatchOperation {
    /// `set`, `remove` or `insert`.
    pub op: String,
    /// Dot + index path, e.g. `server.ports[0].name`.
    pub path: String,
    /// Value for `set` and `insert`. TOML has no null, so a null value is
    /// rejected with `unsupported_value`.
    #[serde(default, deserialize_with = "deserialize_present_value")]
    #[schemars(with = "Option<serde_json::Value>")]
    pub value: Option<JsonValue>,
    /// Zero-based position for `insert`; appends when omitted.
    #[serde(default)]
    pub index: Option<usize>,
}

#[derive(Debug, Clone, Serialize)]
pub struct TomlReadResult {
    pub value: JsonValue,
    #[serde(rename = "type")]
    pub value_type: &'static str,
    pub path: String,
    pub size_bytes: u64,
    pub had_bom: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct TomlPatchResult {
    pub applied: bool,
    pub changed: bool,
    pub operations: usize,
    pub before_bytes: u64,
    pub after_bytes: u64,
    /// Resulting TOML, capped at 64 KiB.
    pub content: String,
    pub truncated: bool,
}

/// Parses a TOML document, tolerating a UTF-8 BOM.
fn parse_toml(content: &str) -> Result<DocumentMut, String> {
    let body = content.strip_prefix('\u{feff}').unwrap_or(content);
    body.parse::<DocumentMut>()
        .map_err(|error| format!("invalid_toml: {error}"))
}

fn value_to_json(value: &Value) -> JsonValue {
    match value {
        Value::String(text) => JsonValue::String(text.value().clone()),
        Value::Integer(number) => JsonValue::from(*number.value()),
        Value::Float(number) => serde_json::Number::from_f64(*number.value())
            .map(JsonValue::Number)
            .unwrap_or(JsonValue::Null),
        Value::Boolean(flag) => JsonValue::Bool(*flag.value()),
        Value::Datetime(datetime) => JsonValue::String(datetime.value().to_string()),
        Value::Array(array) => JsonValue::Array(array.iter().map(value_to_json).collect()),
        Value::InlineTable(table) => {
            let mut object = Map::new();
            for (key, value) in table.iter() {
                object.insert(key.to_string(), value_to_json(value));
            }
            JsonValue::Object(object)
        }
    }
}

fn item_to_json(item: &Item) -> JsonValue {
    match item {
        Item::None => JsonValue::Null,
        Item::Value(value) => value_to_json(value),
        Item::Table(table) => {
            let mut object = Map::new();
            for (key, value) in table.iter() {
                object.insert(key.to_string(), item_to_json(value));
            }
            JsonValue::Object(object)
        }
        Item::ArrayOfTables(tables) => JsonValue::Array(
            tables
                .iter()
                .map(|table| {
                    let mut object = Map::new();
                    for (key, value) in table.iter() {
                        object.insert(key.to_string(), item_to_json(value));
                    }
                    JsonValue::Object(object)
                })
                .collect(),
        ),
    }
}

fn json_type(value: &JsonValue) -> &'static str {
    match value {
        JsonValue::Object(_) => "mapping",
        JsonValue::Array(_) => "sequence",
        _ => "scalar",
    }
}

/// Follows `segments` through a JSON value. A numeric segment falls back to a
/// mapping key, matching the YAML side.
fn navigate_json<'a>(mut current: &'a JsonValue, segments: &[Segment]) -> Option<&'a JsonValue> {
    for segment in segments {
        current = match (segment, current) {
            (Segment::Key(key), JsonValue::Object(object)) => object.get(key)?,
            (Segment::Index(index), JsonValue::Array(items)) => items.get(*index)?,
            (Segment::Index(index), JsonValue::Object(object)) => object.get(&index.to_string())?,
            _ => return None,
        };
    }
    Some(current)
}

/// Reads a TOML file, optionally narrowing to one path.
pub fn read_toml(
    path: &Path,
    max_bytes: u64,
    query: Option<&str>,
) -> Result<TomlReadResult, String> {
    let content = read_text(path, max_bytes)?;
    let size_bytes = content.len() as u64;
    let had_bom = content.starts_with('\u{feff}');
    let document = parse_toml(&content)?;
    let whole = item_to_json(&Item::Table(document.as_table().clone()));

    let (value, value_type) = match query.map(str::trim).filter(|q| !q.is_empty()) {
        None => (whole, "mapping"),
        Some(query) => {
            let segments = parse_path(query)?;
            let value = navigate_json(&whole, &segments)
                .ok_or_else(|| format!("path_not_found: no value at {query}"))?;
            (value.clone(), json_type(value))
        }
    };

    Ok(TomlReadResult {
        value,
        value_type,
        path: query.unwrap_or("").to_string(),
        size_bytes,
        had_bom,
    })
}

/// Converts JSON into a TOML value. TOML has no null, so null is rejected.
fn json_to_toml_value(value: &JsonValue) -> Result<Value, String> {
    match value {
        JsonValue::Null => Err("unsupported_value: TOML has no null".into()),
        JsonValue::Bool(flag) => Ok(Value::from(*flag)),
        JsonValue::Number(number) => {
            if let Some(integer) = number.as_i64() {
                Ok(Value::from(integer))
            } else if let Some(float) = number.as_f64() {
                Ok(Value::from(float))
            } else {
                Err(format!("unsupported_value: {number} does not fit TOML"))
            }
        }
        JsonValue::String(text) => Ok(Value::from(text.clone())),
        JsonValue::Array(items) => {
            let mut array = Array::new();
            for item in items {
                array.push(json_to_toml_value(item)?);
            }
            Ok(Value::Array(array))
        }
        JsonValue::Object(object) => {
            let mut table = InlineTable::new();
            for (key, item) in object {
                table.insert(key, json_to_toml_value(item)?);
            }
            Ok(Value::InlineTable(table))
        }
    }
}

/// A container a path segment can be applied to.
enum Parent<'a> {
    /// A standard table, which can gain new sub-tables.
    Table(&'a mut Table),
    /// An inline table, which can only hold values.
    InlineTable(&'a mut InlineTable),
    /// An array.
    Array(&'a mut Array),
}

fn parent_of(item: &mut Item) -> Option<Parent<'_>> {
    match item {
        Item::Table(table) => Some(Parent::Table(table)),
        Item::Value(Value::InlineTable(table)) => Some(Parent::InlineTable(table)),
        Item::Value(Value::Array(array)) => Some(Parent::Array(array)),
        _ => None,
    }
}

fn parent_of_value(value: &mut Value) -> Option<Parent<'_>> {
    match value {
        Value::InlineTable(table) => Some(Parent::InlineTable(table)),
        Value::Array(array) => Some(Parent::Array(array)),
        _ => None,
    }
}

/// Follows one segment. When `create` is set, a missing mapping key gains an
/// empty container so `set` can build intermediate tables.
fn descend<'a>(parent: Parent<'a>, segment: &Segment, create: bool) -> Option<Parent<'a>> {
    match (parent, segment) {
        (Parent::Table(table), Segment::Key(key)) => {
            if create && !table.contains_key(key) {
                table.insert(key, Item::Table(Table::new()));
            }
            table.get_mut(key).and_then(parent_of)
        }
        (Parent::Table(table), Segment::Index(index)) => {
            // Fallback: a numeric segment used as a table key.
            let key = index.to_string();
            if create && !table.contains_key(&key) {
                table.insert(&key, Item::Table(Table::new()));
            }
            table.get_mut(&key).and_then(parent_of)
        }
        (Parent::InlineTable(table), Segment::Key(key)) => {
            if create && !table.contains_key(key) {
                table.insert(key, Value::InlineTable(InlineTable::new()));
            }
            table.get_mut(key).and_then(parent_of_value)
        }
        (Parent::InlineTable(table), Segment::Index(index)) => {
            let key = index.to_string();
            if create && !table.contains_key(&key) {
                table.insert(&key, Value::InlineTable(InlineTable::new()));
            }
            table.get_mut(&key).and_then(parent_of_value)
        }
        (Parent::Array(array), Segment::Index(index)) => {
            array.get_mut(*index).and_then(parent_of_value)
        }
        _ => None,
    }
}

/// Replaces the value of `item` with `value`, keeping the old value's decor so
/// an inline comment or surrounding whitespace survives.
fn replace_value(item: &mut Item, value: Value) {
    let mut value = value;
    if let Item::Value(old) = item {
        *value.decor_mut() = old.decor().clone();
    }
    *item = Item::Value(value);
}

/// Walks all but the last segment, returning the container that holds the last
/// one and the last segment itself. `create` lets `set` build missing
/// intermediate tables.
fn resolve_parent<'a>(
    root: &'a mut DocumentMut,
    segments: &[Segment],
    create: bool,
) -> Result<(Parent<'a>, Segment), String> {
    let (last, rest) = segments
        .split_last()
        .ok_or_else(|| "invalid_operation: the whole document cannot be replaced".to_string())?;
    let mut parent = Parent::Table(root.as_table_mut());
    for segment in rest {
        parent = descend(parent, segment, create)
            .ok_or_else(|| format!("path_not_found: no container at {}", format_path(rest)))?;
    }
    Ok((parent, last.clone()))
}

fn apply_operation(
    document: &mut DocumentMut,
    operation: &TomlPatchOperation,
) -> Result<(), String> {
    let segments = parse_path(&operation.path)?;
    match operation.op.as_str() {
        "set" => {
            let value = operation
                .value
                .as_ref()
                .ok_or_else(|| "invalid_operation: set needs a value".to_string())?;
            let value = json_to_toml_value(value)?;
            let (parent, last) = resolve_parent(document, &segments, true)?;
            match (parent, last) {
                (Parent::Table(table), Segment::Key(key)) => {
                    match table.get_mut(&key) {
                        Some(existing) => replace_value(existing, value),
                        None => {
                            table.insert(&key, Item::Value(value));
                        }
                    }
                    Ok(())
                }
                (Parent::Table(table), Segment::Index(index)) => {
                    let key = index.to_string();
                    match table.get_mut(&key) {
                        Some(existing) => replace_value(existing, value),
                        None => {
                            table.insert(&key, Item::Value(value));
                        }
                    }
                    Ok(())
                }
                (Parent::InlineTable(table), Segment::Key(key)) => {
                    table.insert(key, value);
                    Ok(())
                }
                (Parent::InlineTable(table), Segment::Index(index)) => {
                    table.insert(index.to_string(), value);
                    Ok(())
                }
                (Parent::Array(array), Segment::Index(index)) => {
                    if index < array.len() {
                        array.remove(index);
                        array.insert(index, value);
                        Ok(())
                    } else {
                        Err(format!(
                            "path_not_found: index {index} is past the end of the array"
                        ))
                    }
                }
                (Parent::Array(_), Segment::Key(key)) => {
                    Err(format!("invalid_operation: {key} is not an array index"))
                }
            }
        }
        "remove" => {
            let (parent, last) = resolve_parent(document, &segments, false)?;
            match (parent, last) {
                (Parent::Table(table), Segment::Key(key)) => table
                    .remove(&key)
                    .map(|_| ())
                    .ok_or_else(|| format!("path_not_found: no key {key}")),
                (Parent::Table(table), Segment::Index(index)) => table
                    .remove(&index.to_string())
                    .map(|_| ())
                    .ok_or_else(|| format!("path_not_found: no key {index}")),
                (Parent::InlineTable(table), Segment::Key(key)) => table
                    .remove(&key)
                    .map(|_| ())
                    .ok_or_else(|| format!("path_not_found: no key {key}")),
                (Parent::InlineTable(table), Segment::Index(index)) => table
                    .remove(&index.to_string())
                    .map(|_| ())
                    .ok_or_else(|| format!("path_not_found: no key {index}")),
                (Parent::Array(array), Segment::Index(index)) => {
                    if index < array.len() {
                        array.remove(index);
                        Ok(())
                    } else {
                        Err(format!(
                            "path_not_found: index {index} is past the end of the array"
                        ))
                    }
                }
                (Parent::Array(_), Segment::Key(key)) => {
                    Err(format!("invalid_operation: {key} is not an array index"))
                }
            }
        }
        "insert" => {
            let value = operation
                .value
                .as_ref()
                .ok_or_else(|| "invalid_operation: insert needs a value".to_string())?;
            let value = json_to_toml_value(value)?;
            // The path names the array to insert into.
            let (parent, last) = resolve_parent(document, &segments, false)?;
            match (parent, last) {
                (Parent::Table(table), Segment::Key(key)) => {
                    insert_into_array(table.get_mut(&key), value, operation)
                }
                (Parent::Table(table), Segment::Index(index)) => {
                    insert_into_array(table.get_mut(&index.to_string()), value, operation)
                }
                (Parent::InlineTable(table), Segment::Key(key)) => match table.get_mut(&key) {
                    Some(value_at) => insert_into_value(value_at, value, operation),
                    None => Err(format!("path_not_found: no value at {}", operation.path)),
                },
                (Parent::InlineTable(table), Segment::Index(index)) => {
                    match table.get_mut(&index.to_string()) {
                        Some(value_at) => insert_into_value(value_at, value, operation),
                        None => Err(format!("path_not_found: no value at {}", operation.path)),
                    }
                }
                (Parent::Array(array), Segment::Index(index)) => {
                    let Some(value_at) = array.get_mut(index) else {
                        return Err(format!("path_not_found: no value at {}", operation.path));
                    };
                    insert_into_value(value_at, value, operation)
                }
                (Parent::Array(_), Segment::Key(key)) => {
                    Err(format!("invalid_operation: {key} is not an array index"))
                }
            }
        }
        other => Err(format!(
            "invalid_operation: expected set, remove or insert, got {other}"
        )),
    }
}

/// Inserts `value` into the array held by `item`.
fn insert_into_array(
    item: Option<&mut Item>,
    value: Value,
    operation: &TomlPatchOperation,
) -> Result<(), String> {
    let item = item.ok_or_else(|| format!("path_not_found: no value at {}", operation.path))?;
    let Item::Value(Value::Array(array)) = item else {
        return Err(format!(
            "invalid_operation: {} is not a sequence",
            operation.path
        ));
    };
    insert_at(array, value, operation)
}

/// Inserts `value` into `value` when it is an array.
fn insert_into_value(
    value: &mut Value,
    new_value: Value,
    operation: &TomlPatchOperation,
) -> Result<(), String> {
    let Value::Array(array) = value else {
        return Err(format!(
            "invalid_operation: {} is not a sequence",
            operation.path
        ));
    };
    insert_at(array, new_value, operation)
}

fn insert_at(
    array: &mut Array,
    value: Value,
    operation: &TomlPatchOperation,
) -> Result<(), String> {
    let index = operation.index.unwrap_or(array.len());
    if index > array.len() {
        return Err(format!(
            "path_not_found: index {index} is past the end of the array"
        ));
    }
    array.insert(index, value);
    Ok(())
}

/// Applies patch operations to a TOML file; writes only when `dry_run` is false.
pub fn patch_toml(
    coordinator: &WriteCoordinator,
    path: &Path,
    max_bytes: u64,
    operations: &[TomlPatchOperation],
    dry_run: bool,
) -> Result<TomlPatchResult, String> {
    let content = read_text(path, max_bytes)?;
    let before_bytes = content.len() as u64;
    let had_bom = content.starts_with('\u{feff}');
    let mut document = parse_toml(&content)?;

    for operation in operations {
        apply_operation(&mut document, operation)?;
    }

    let mut output = document.to_string();
    if had_bom {
        output.insert(0, '\u{feff}');
    }
    let after_bytes = output.len() as u64;
    let changed = output != content;

    if !dry_run && changed {
        write_text(coordinator, path, &output)?;
    }

    let truncated = output.len() > PREVIEW_LIMIT;
    let content_preview = if truncated {
        output
            .char_indices()
            .take_while(|(index, _)| *index < PREVIEW_LIMIT)
            .map(|(_, ch)| ch)
            .collect()
    } else {
        output
    };

    Ok(TomlPatchResult {
        applied: !dry_run && changed,
        changed,
        operations: operations.len(),
        before_bytes,
        after_bytes,
        content: content_preview,
        truncated,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::file_io::write_coordinator::WriteCoordinator;
    use std::sync::Arc;

    fn write_temp(dir: &tempfile::TempDir, name: &str, content: &str) -> std::path::PathBuf {
        let path = dir.path().join(name);
        std::fs::write(&path, content).unwrap();
        path
    }

    fn coordinator() -> Arc<WriteCoordinator> {
        Arc::new(WriteCoordinator::new())
    }

    fn operation(op: &str, path: &str, value: Option<JsonValue>) -> TomlPatchOperation {
        TomlPatchOperation {
            op: op.into(),
            path: path.into(),
            value,
            index: None,
        }
    }

    #[test]
    fn reads_whole_file_and_nested_paths() {
        let dir = tempfile::tempdir().unwrap();
        let path = write_temp(
            &dir,
            "app.toml",
            "[server]\nhost = \"localhost\"\nports = [80, 443]\n",
        );

        let whole = read_toml(&path, 10_000, None).unwrap();
        assert_eq!(whole.value_type, "mapping");
        assert_eq!(whole.value["server"]["host"], JsonValue::from("localhost"));

        let host = read_toml(&path, 10_000, Some("server.host")).unwrap();
        assert_eq!(host.value_type, "scalar");
        assert_eq!(host.value, JsonValue::from("localhost"));

        let port = read_toml(&path, 10_000, Some("server.ports[1]")).unwrap();
        assert_eq!(port.value, JsonValue::from(443));

        let missing = read_toml(&path, 10_000, Some("server.missing")).unwrap_err();
        assert!(missing.starts_with("path_not_found:"), "{missing}");
    }

    #[test]
    fn set_remove_and_insert_keep_comments_and_order() {
        let dir = tempfile::tempdir().unwrap();
        let path = write_temp(
            &dir,
            "app.toml",
            "# top comment\n[server]\nhost = \"localhost\" # inline\nports = [80]\n",
        );
        let coordinator = coordinator();

        let preview = patch_toml(
            &coordinator,
            &path,
            10_000,
            &[operation(
                "set",
                "server.host",
                Some(JsonValue::from("example.com")),
            )],
            true,
        )
        .unwrap();
        assert!(preview.changed);
        assert!(!preview.applied);
        assert!(preview.content.contains("example.com"));
        assert!(std::fs::read_to_string(&path)
            .unwrap()
            .contains("localhost"));

        let applied = patch_toml(
            &coordinator,
            &path,
            10_000,
            &[
                operation("set", "server.host", Some(JsonValue::from("example.com"))),
                operation("insert", "server.ports", Some(JsonValue::from(443))),
            ],
            false,
        )
        .unwrap();
        assert!(applied.applied);

        let saved = std::fs::read_to_string(&path).unwrap();
        assert!(saved.contains("# top comment"), "{saved}");
        assert!(saved.contains("# inline"), "{saved}");
        assert!(saved.contains("example.com"), "{saved}");
        assert!(saved.contains("443"), "{saved}");

        patch_toml(
            &coordinator,
            &path,
            10_000,
            &[operation("remove", "server.ports", None)],
            false,
        )
        .unwrap();
        let saved = std::fs::read_to_string(&path).unwrap();
        assert!(!saved.contains("443"), "{saved}");
        assert!(saved.contains("# top comment"), "{saved}");
    }

    #[test]
    fn rejects_bad_syntax_bad_paths_and_bad_operations() {
        let dir = tempfile::tempdir().unwrap();
        let broken = write_temp(&dir, "broken.toml", "[server\nhost = 1\n");
        let error = read_toml(&broken, 10_000, None).unwrap_err();
        assert!(error.starts_with("invalid_toml:"), "{error}");

        let path = write_temp(&dir, "ok.toml", "a = 1\n");
        let coordinator = coordinator();
        let bad_path = patch_toml(
            &coordinator,
            &path,
            10_000,
            &[operation("set", "a..b", Some(JsonValue::from(1)))],
            true,
        )
        .unwrap_err();
        assert!(bad_path.starts_with("invalid_path:"), "{bad_path}");

        let bad_op = patch_toml(
            &coordinator,
            &path,
            10_000,
            &[operation("rename", "a", Some(JsonValue::from(1)))],
            true,
        )
        .unwrap_err();
        assert!(bad_op.starts_with("invalid_operation:"), "{bad_op}");

        let null_value = patch_toml(
            &coordinator,
            &path,
            10_000,
            &[operation("set", "b", Some(JsonValue::Null))],
            true,
        )
        .unwrap_err();
        assert!(null_value.starts_with("unsupported_value:"), "{null_value}");

        let insert_into_table = patch_toml(
            &coordinator,
            &path,
            10_000,
            &[operation("insert", "a", Some(JsonValue::from(1)))],
            true,
        )
        .unwrap_err();
        assert!(
            insert_into_table.starts_with("invalid_operation:"),
            "{insert_into_table}"
        );

        let too_large = read_toml(&path, 1, None).unwrap_err();
        assert!(too_large.starts_with("file_too_large:"), "{too_large}");
    }

    #[test]
    fn set_creates_missing_intermediate_tables() {
        let dir = tempfile::tempdir().unwrap();
        let path = write_temp(&dir, "app.toml", "# keep me\na = 1\n");
        let coordinator = coordinator();
        patch_toml(
            &coordinator,
            &path,
            10_000,
            &[operation(
                "set",
                "new.nested.key",
                Some(JsonValue::from("v")),
            )],
            false,
        )
        .unwrap();

        let saved = std::fs::read_to_string(&path).unwrap();
        assert!(saved.contains("# keep me"), "{saved}");
        let reread = read_toml(&path, 10_000, Some("new.nested.key")).unwrap();
        assert_eq!(reread.value, JsonValue::from("v"));
    }

    #[test]
    fn insert_into_a_mapping_is_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let path = write_temp(&dir, "app.toml", "[server]\nhost = \"h\"\n");
        let coordinator = coordinator();
        let error = patch_toml(
            &coordinator,
            &path,
            10_000,
            &[operation("insert", "server", Some(JsonValue::from(1)))],
            true,
        )
        .unwrap_err();
        assert!(error.starts_with("invalid_operation:"), "{error}");
    }

    #[test]
    fn writes_nested_objects_and_arrays() {
        let dir = tempfile::tempdir().unwrap();
        let path = write_temp(&dir, "app.toml", "a = 1\n");
        let coordinator = coordinator();
        patch_toml(
            &coordinator,
            &path,
            10_000,
            &[operation(
                "set",
                "c",
                Some(serde_json::json!({"nested": [1, true, "x"]})),
            )],
            false,
        )
        .unwrap();
        let reread = read_toml(&path, 10_000, Some("c.nested[2]")).unwrap();
        assert_eq!(reread.value, JsonValue::from("x"));
    }
}
