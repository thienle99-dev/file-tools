//! YAML reading and path-based editing.
//!
//! Parsing keeps the original syntax tree, so an edit splices only the edited
//! node: comments, key order, whitespace and line endings elsewhere in the file
//! survive. A failed operation never touches the file because the whole
//! document is patched in memory first.

use std::path::Path;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use yaml_edit::path::YamlPath;
use yaml_edit::{Document, ScalarValue, YamlFile, YamlNode};

use crate::shared::file_io::write_coordinator::WriteCoordinator;

use super::path::{format_path, parse_path};
use super::{deserialize_present_value, read_text, write_text};

/// Largest preview returned by `patch_yaml`.
const PREVIEW_LIMIT: usize = 64 * 1024;

/// One YAML patch operation.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct YamlPatchOperation {
    /// `set`, `remove` or `insert`.
    pub op: String,
    /// Dot + index path, e.g. `server.ports[0].name`.
    pub path: String,
    /// Value for `set` and `insert`; may be YAML null.
    #[serde(default, deserialize_with = "deserialize_present_value")]
    #[schemars(with = "Option<serde_json::Value>")]
    pub value: Option<Value>,
    /// Zero-based position for `insert`; appends when omitted.
    #[serde(default)]
    pub index: Option<usize>,
}

#[derive(Debug, Clone, Serialize)]
pub struct YamlReadResult {
    pub value: Value,
    #[serde(rename = "type")]
    pub value_type: &'static str,
    pub path: String,
    pub size_bytes: u64,
    pub had_bom: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct YamlPatchResult {
    pub applied: bool,
    pub changed: bool,
    pub operations: usize,
    pub before_bytes: u64,
    pub after_bytes: u64,
    /// Resulting YAML, capped at 64 KiB.
    pub content: String,
    pub truncated: bool,
}

/// Parses a YAML document, tolerating a UTF-8 BOM.
fn parse_yaml(content: &str) -> Result<Document, String> {
    let body = content.strip_prefix('\u{feff}').unwrap_or(content);
    let parsed = YamlFile::parse(body);
    if let Some(error) = parsed.positioned_errors().first() {
        return Err(format!("invalid_yaml: {error}"));
    }
    parsed
        .tree()
        .document()
        .ok_or_else(|| "invalid_yaml: no document found".to_string())
}

/// Converts a YAML node into JSON, collecting warnings for values JSON cannot
/// represent exactly.
fn node_to_json(node: &YamlNode, warnings: &mut Vec<String>) -> Value {
    match node {
        YamlNode::Scalar(scalar) => {
            let value = ScalarValue::from_scalar(scalar);
            match value.scalar_type() {
                yaml_edit::ScalarType::Null => Value::Null,
                yaml_edit::ScalarType::Boolean => value
                    .to_bool()
                    .map(Value::Bool)
                    .unwrap_or_else(|| Value::String(scalar.as_string())),
                yaml_edit::ScalarType::Integer => value
                    .to_i64()
                    .map(Value::from)
                    .unwrap_or_else(|| Value::String(scalar.as_string())),
                yaml_edit::ScalarType::Float => value
                    .to_f64()
                    .and_then(serde_json::Number::from_f64)
                    .map(Value::Number)
                    .unwrap_or_else(|| Value::String(scalar.as_string())),
                _ => Value::String(scalar.as_string()),
            }
        }
        YamlNode::Mapping(mapping) => {
            let mut object = Map::new();
            for (key, value) in mapping.iter() {
                // A quoted key keeps its quotes in the raw text; unquote scalars
                // so the JSON key is the key's value.
                let key = key
                    .as_scalar()
                    .map(|scalar| scalar.as_string())
                    .unwrap_or_else(|| key.to_string());
                object.insert(key, node_to_json(&value, warnings));
            }
            Value::Object(object)
        }
        YamlNode::Sequence(sequence) => Value::Array(
            sequence
                .values()
                .map(|value| node_to_json(&value, warnings))
                .collect(),
        ),
        YamlNode::Alias(alias) => {
            warnings.push(format!(
                "alias_not_resolved: {} is reported as text",
                alias.value()
            ));
            Value::String(alias.value())
        }
        YamlNode::TaggedNode(tagged) => {
            warnings.push("tagged_node: the tag is dropped and only the value is reported".into());
            match tagged.as_mapping() {
                Some(mapping) => node_to_json(&YamlNode::Mapping(mapping), warnings),
                None => match tagged.as_sequence() {
                    Some(sequence) => node_to_json(&YamlNode::Sequence(sequence), warnings),
                    None => tagged.as_string().map(Value::String).unwrap_or(Value::Null),
                },
            }
        }
    }
}

fn node_type(node: &YamlNode) -> &'static str {
    match node {
        YamlNode::Scalar(_) => "scalar",
        YamlNode::Mapping(_) => "mapping",
        YamlNode::Sequence(_) => "sequence",
        YamlNode::Alias(_) => "alias",
        YamlNode::TaggedNode(_) => "tagged",
    }
}

/// The document's root value, rebuilt from the public accessors.
fn document_root(document: &Document) -> Result<YamlNode, String> {
    if let Some(mapping) = document.as_mapping() {
        Ok(YamlNode::Mapping(mapping))
    } else if let Some(sequence) = document.as_sequence() {
        Ok(YamlNode::Sequence(sequence))
    } else if let Some(scalar) = document.as_scalar() {
        Ok(YamlNode::Scalar(scalar))
    } else {
        Err("invalid_yaml: document has no root value".to_string())
    }
}

/// Reads a YAML file, optionally narrowing to one path.
pub fn read_yaml(
    path: &Path,
    max_bytes: u64,
    query: Option<&str>,
) -> Result<YamlReadResult, String> {
    let content = read_text(path, max_bytes)?;
    let size_bytes = content.len() as u64;
    let had_bom = content.starts_with('\u{feff}');
    let document = parse_yaml(&content)?;
    let mut warnings = Vec::new();

    let (value, value_type) = match query.map(str::trim).filter(|q| !q.is_empty()) {
        None => {
            let root = document_root(&document)?;
            let value_type = node_type(&root);
            (node_to_json(&root, &mut warnings), value_type)
        }
        Some(query) => {
            let segments = parse_path(query)?;
            let node = document
                .try_get_path(&format_path(&segments))
                .map_err(|error| format!("path_not_found: {error}"))?;
            let value_type = node_type(&node);
            (node_to_json(&node, &mut warnings), value_type)
        }
    };

    Ok(YamlReadResult {
        value,
        value_type,
        path: query.unwrap_or("").to_string(),
        size_bytes,
        had_bom,
        warnings,
    })
}

/// Builds a YAML value from JSON. JSON is a subset of YAML, so the serialized
/// form parses back into the same tree with the right scalar types.
fn json_to_yaml_node(value: &Value) -> Result<YamlNode, String> {
    let text =
        serde_json::to_string(value).map_err(|error| format!("unsupported_value: {error}"))?;
    let parsed = YamlFile::parse(&text);
    if let Some(error) = parsed.positioned_errors().first() {
        return Err(format!("unsupported_value: {error}"));
    }
    let document = parsed
        .tree()
        .document()
        .ok_or_else(|| "unsupported_value: value did not parse".to_string())?;
    document_root(&document).map_err(|error| format!("unsupported_value: {error}"))
}

/// Applies one operation to the document.
fn apply_operation(document: &Document, operation: &YamlPatchOperation) -> Result<(), String> {
    let segments = parse_path(&operation.path)?;
    if segments.is_empty() {
        return Err("invalid_operation: the whole document cannot be replaced".into());
    }
    match operation.op.as_str() {
        "set" => {
            let value = operation
                .value
                .as_ref()
                .ok_or_else(|| "invalid_operation: set needs a value".to_string())?;
            let node = json_to_yaml_node(value)?;
            document
                .try_set_path(&format_path(&segments), node)
                .map_err(|error| format!("invalid_operation: {error}"))
        }
        "remove" => document
            .try_remove_path(&format_path(&segments))
            .map(|_| ())
            .map_err(|error| format!("path_not_found: {error}")),
        "insert" => {
            let value = operation
                .value
                .as_ref()
                .ok_or_else(|| "invalid_operation: insert needs a value".to_string())?;
            let node = json_to_yaml_node(value)?;
            // The path names the sequence to insert into.
            let target = document
                .try_get_path(&format_path(&segments))
                .map_err(|error| format!("path_not_found: {error}"))?;
            let sequence = match target {
                YamlNode::Sequence(sequence) => sequence,
                _ => {
                    return Err(format!(
                        "invalid_operation: {} is not a sequence",
                        operation.path
                    ))
                }
            };
            let index = operation.index.unwrap_or(sequence.len());
            if index > sequence.len() {
                return Err(format!(
                    "path_not_found: index {index} is past the end of the sequence"
                ));
            }
            sequence.insert(index, node);
            Ok(())
        }
        other => Err(format!(
            "invalid_operation: expected set, remove or insert, got {other}"
        )),
    }
}

/// Applies patch operations to a YAML file; writes only when `dry_run` is false.
pub fn patch_yaml(
    coordinator: &WriteCoordinator,
    path: &Path,
    max_bytes: u64,
    operations: &[YamlPatchOperation],
    dry_run: bool,
) -> Result<YamlPatchResult, String> {
    let content = read_text(path, max_bytes)?;
    let before_bytes = content.len() as u64;
    let had_bom = content.starts_with('\u{feff}');
    let document = parse_yaml(&content)?;

    for operation in operations {
        apply_operation(&document, operation)?;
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

    Ok(YamlPatchResult {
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

    fn operation(op: &str, path: &str, value: Option<Value>) -> YamlPatchOperation {
        YamlPatchOperation {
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
            "app.yaml",
            "server:\n  host: localhost\n  ports:\n    - 80\n    - 443\n",
        );

        let whole = read_yaml(&path, 10_000, None).unwrap();
        assert_eq!(whole.value_type, "mapping");
        assert_eq!(whole.value["server"]["host"], Value::from("localhost"));

        let host = read_yaml(&path, 10_000, Some("server.host")).unwrap();
        assert_eq!(host.value_type, "scalar");
        assert_eq!(host.value, Value::from("localhost"));

        let port = read_yaml(&path, 10_000, Some("server.ports[1]")).unwrap();
        assert_eq!(port.value, Value::from(443));

        let missing = read_yaml(&path, 10_000, Some("server.missing")).unwrap_err();
        assert!(missing.starts_with("path_not_found:"), "{missing}");
    }

    #[test]
    fn set_remove_and_insert_keep_comments_and_order() {
        let dir = tempfile::tempdir().unwrap();
        let path = write_temp(
            &dir,
            "app.yaml",
            "# top comment\nserver:\n  host: localhost  # inline\n  ports:\n    - 80\n",
        );
        let coordinator = coordinator();

        let preview = patch_yaml(
            &coordinator,
            &path,
            10_000,
            &[operation(
                "set",
                "server.host",
                Some(Value::from("example.com")),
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

        let applied = patch_yaml(
            &coordinator,
            &path,
            10_000,
            &[
                operation("set", "server.host", Some(Value::from("example.com"))),
                operation("insert", "server.ports", Some(Value::from(443))),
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
        assert!(
            saved.find("host").unwrap() < saved.find("ports").unwrap(),
            "key order changed: {saved}"
        );

        patch_yaml(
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
        let broken = write_temp(&dir, "broken.yaml", "a: [1, 2\n");
        let error = read_yaml(&broken, 10_000, None).unwrap_err();
        assert!(error.starts_with("invalid_yaml:"), "{error}");

        let path = write_temp(&dir, "ok.yaml", "a: 1\n");
        let coordinator = coordinator();
        let bad_path = patch_yaml(
            &coordinator,
            &path,
            10_000,
            &[operation("set", "a..b", Some(Value::from(1)))],
            true,
        )
        .unwrap_err();
        assert!(bad_path.starts_with("invalid_path:"), "{bad_path}");

        let bad_op = patch_yaml(
            &coordinator,
            &path,
            10_000,
            &[operation("rename", "a", Some(Value::from(1)))],
            true,
        )
        .unwrap_err();
        assert!(bad_op.starts_with("invalid_operation:"), "{bad_op}");

        let insert_into_mapping = patch_yaml(
            &coordinator,
            &path,
            10_000,
            &[operation("insert", "a", Some(Value::from(1)))],
            true,
        )
        .unwrap_err();
        assert!(
            insert_into_mapping.starts_with("invalid_operation:"),
            "{insert_into_mapping}"
        );

        let too_large = read_yaml(&path, 1, None).unwrap_err();
        assert!(too_large.starts_with("file_too_large:"), "{too_large}");
    }

    #[test]
    fn writes_null_and_nested_objects() {
        let dir = tempfile::tempdir().unwrap();
        let path = write_temp(&dir, "app.yaml", "a: 1\n");
        let coordinator = coordinator();
        patch_yaml(
            &coordinator,
            &path,
            10_000,
            &[
                operation("set", "b", Some(Value::Null)),
                operation(
                    "set",
                    "c",
                    Some(serde_json::json!({"nested": [1, true, "x"]})),
                ),
            ],
            false,
        )
        .unwrap();
        let saved = std::fs::read_to_string(&path).unwrap();
        assert!(saved.contains("b: null"), "{saved}");
        let reread = read_yaml(&path, 10_000, Some("c.nested[2]")).unwrap();
        assert_eq!(reread.value, Value::from("x"));
    }
}
