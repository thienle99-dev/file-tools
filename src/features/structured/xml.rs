//! XML reading and selector-based editing.
//!
//! The reader keeps byte offsets for every element so patches splice the
//! original text instead of re-serializing the whole document. That preserves
//! declarations, comments, namespaces and formatting outside the edited node.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use quick_xml::events::{BytesStart, Event};
use quick_xml::Reader;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::shared::file_io::write_coordinator::WriteCoordinator;

use super::{read_text, write_text};

/// Deepest nesting accepted while parsing; prevents stack exhaustion.
const MAX_XML_DEPTH: usize = 256;

/// Largest preview returned by `patch_xml`.
const PREVIEW_LIMIT: usize = 64 * 1024;

#[derive(Debug, Clone)]
struct XmlNode {
    name: String,
    attributes: Vec<(String, String)>,
    text: String,
    children: Vec<XmlNode>,
    /// Byte offset of the opening `<`.
    start: usize,
    /// Byte offset just after the opening tag's `>`.
    start_end: usize,
    /// Byte offset of the closing tag's `<` (equals `start_end` when empty).
    end_start: usize,
    /// Byte offset just after the closing tag's `>`.
    end: usize,
    self_closing: bool,
}

#[derive(Debug, Clone)]
struct XmlDocument {
    root: XmlNode,
    element_count: usize,
}

/// A JSON-friendly view of an XML element.
#[derive(Debug, Clone, Serialize)]
pub struct XmlNodeView {
    /// Absolute selector for this node, e.g. `/Report[1]/Layout[1]/Item[2]`.
    pub path: String,
    pub name: String,
    pub attributes: BTreeMap<String, String>,
    pub text: String,
    pub children: Vec<XmlNodeView>,
    #[serde(skip_serializing_if = "is_false")]
    pub truncated: bool,
}

fn is_false(value: &bool) -> bool {
    !*value
}

#[derive(Debug, Clone, Serialize)]
pub struct XmlReadResult {
    pub nodes: Vec<XmlNodeView>,
    pub count: usize,
    pub element_count: usize,
}

/// One XML patch operation.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct XmlPatchOperation {
    /// `set_text`, `set_attribute`, `remove_attribute`, `remove_element`,
    /// `insert_child` or `replace_element`.
    pub op: String,
    /// Absolute (`/root/item[2]`) or descendant (`//item`) selector.
    pub path: String,
    /// Attribute name for attribute operations.
    #[serde(default)]
    pub name: Option<String>,
    /// Text, attribute value or raw XML fragment, depending on `op`.
    #[serde(default)]
    pub value: Option<String>,
    /// Zero-based child position for `insert_child`; appends when omitted.
    #[serde(default)]
    pub index: Option<usize>,
    /// Apply to every match instead of requiring exactly one.
    #[serde(default)]
    pub all: Option<bool>,
}

#[derive(Debug, Clone, Serialize)]
pub struct XmlPatchResult {
    pub applied: bool,
    pub changed: bool,
    pub operations: usize,
    pub before_bytes: u64,
    pub after_bytes: u64,
    /// Resulting XML, capped at 64 KiB.
    pub xml: String,
    pub truncated: bool,
}

fn parse_attributes(start: &BytesStart<'_>) -> Result<Vec<(String, String)>, String> {
    let mut attributes = Vec::new();
    for attribute in start.attributes() {
        let attribute = attribute.map_err(|error| format!("invalid_xml: {error}"))?;
        let name = String::from_utf8_lossy(attribute.key.as_ref()).into_owned();
        let value = attribute
            .unescape_value()
            .map_err(|error| format!("invalid_xml: {error}"))?;
        attributes.push((name, value.into_owned()));
    }
    Ok(attributes)
}

fn parse_document(source: &str) -> Result<XmlDocument, String> {
    let mut reader = Reader::from_str(source);
    reader.config_mut().trim_text(false);
    // XML is byte-oriented; parse errors already carry positions.
    let mut stack: Vec<XmlNode> = Vec::new();
    let mut root: Option<XmlNode> = None;
    let mut element_count = 0usize;

    loop {
        let start = reader.buffer_position() as usize;
        let event = reader
            .read_event()
            .map_err(|error| format!("invalid_xml: {error} at byte {start}"))?;
        let end = reader.buffer_position() as usize;
        match event {
            Event::Start(element) => {
                if stack.len() >= MAX_XML_DEPTH {
                    return Err(format!(
                        "xml_too_deep: nesting exceeds {MAX_XML_DEPTH} levels"
                    ));
                }
                let name = String::from_utf8_lossy(element.name().as_ref()).into_owned();
                let attributes = parse_attributes(&element)?;
                element_count += 1;
                stack.push(XmlNode {
                    name,
                    attributes,
                    text: String::new(),
                    children: Vec::new(),
                    start,
                    start_end: end,
                    end_start: end,
                    end,
                    self_closing: false,
                });
            }
            Event::Empty(element) => {
                let name = String::from_utf8_lossy(element.name().as_ref()).into_owned();
                let attributes = parse_attributes(&element)?;
                element_count += 1;
                let node = XmlNode {
                    name,
                    attributes,
                    text: String::new(),
                    children: Vec::new(),
                    start,
                    start_end: end,
                    end_start: end,
                    end,
                    self_closing: true,
                };
                attach(&mut stack, &mut root, node)?;
            }
            Event::End(_) => {
                let mut node = stack.pop().ok_or_else(|| {
                    format!("invalid_xml: unexpected closing tag at byte {start}")
                })?;
                node.end_start = start;
                node.end = end;
                attach(&mut stack, &mut root, node)?;
            }
            Event::Text(text) => {
                if let Some(current) = stack.last_mut() {
                    let decoded = text
                        .xml10_content()
                        .map_err(|error| format!("invalid_xml: {error} at byte {start}"))?;
                    current.text.push_str(&decoded);
                }
            }
            Event::CData(data) => {
                if let Some(current) = stack.last_mut() {
                    current
                        .text
                        .push_str(&String::from_utf8_lossy(&data.into_inner()));
                }
            }
            Event::GeneralRef(reference) => {
                let resolved = reference
                    .resolve_char_ref()
                    .map_err(|error| format!("invalid_xml: {error} at byte {start}"))?;
                if let Some(character) = resolved {
                    if let Some(current) = stack.last_mut() {
                        current.text.push(character);
                    }
                } else {
                    let name = reference
                        .decode()
                        .map_err(|error| format!("invalid_xml: {error} at byte {start}"))?;
                    let character = match name.as_ref() {
                        "amp" => '&',
                        "lt" => '<',
                        "gt" => '>',
                        "apos" => '\'',
                        "quot" => '"',
                        other => {
                            return Err(format!(
                                "invalid_xml: unknown entity '&{other};' at byte {start}"
                            ))
                        }
                    };
                    if let Some(current) = stack.last_mut() {
                        current.text.push(character);
                    }
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }

    if let Some(unclosed) = stack.last() {
        return Err(format!("invalid_xml: unclosed element '{}'", unclosed.name));
    }
    let root = root.ok_or_else(|| "invalid_xml: no root element".to_string())?;
    Ok(XmlDocument {
        root,
        element_count,
    })
}

fn attach(stack: &mut [XmlNode], root: &mut Option<XmlNode>, node: XmlNode) -> Result<(), String> {
    if let Some(parent) = stack.last_mut() {
        parent.children.push(node);
        Ok(())
    } else if root.is_none() {
        *root = Some(node);
        Ok(())
    } else {
        Err("invalid_xml: multiple root elements".into())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Axis {
    Child,
    Descendant,
}

#[derive(Debug, Clone)]
struct Segment {
    axis: Axis,
    name: Option<String>,
    index: Option<usize>,
}

fn parse_selector(selector: &str) -> Result<Vec<Segment>, String> {
    let selector = selector.trim();
    if selector.is_empty() || selector == "/" {
        return Ok(Vec::new());
    }

    let mut rest = selector;
    let mut axis = if let Some(tail) = rest.strip_prefix("//") {
        rest = tail;
        Axis::Descendant
    } else if let Some(tail) = rest.strip_prefix('/') {
        rest = tail;
        Axis::Child
    } else {
        Axis::Child
    };

    let mut segments = Vec::new();
    while !rest.is_empty() {
        if rest.starts_with('/') {
            return Err(format!("invalid_selector: empty segment in '{selector}'"));
        }
        let name_end = rest.find(['/', '[']).unwrap_or(rest.len());
        let name = &rest[..name_end];
        if name.is_empty() {
            return Err(format!("invalid_selector: empty segment in '{selector}'"));
        }
        rest = &rest[name_end..];
        let mut index = None;
        if let Some(tail) = rest.strip_prefix('[') {
            let close = tail
                .find(']')
                .ok_or_else(|| format!("invalid_selector: missing ']' in '{selector}'"))?;
            let inner = tail[..close].trim();
            let parsed = inner
                .parse::<usize>()
                .map_err(|_| format!("invalid_selector: index '{inner}' is not a number"))?;
            if parsed == 0 {
                return Err("invalid_selector: indexes start at 1".into());
            }
            index = Some(parsed);
            rest = &tail[close + 1..];
        }
        segments.push(Segment {
            axis,
            name: if name == "*" {
                None
            } else {
                Some(name.to_string())
            },
            index,
        });
        if rest.is_empty() {
            break;
        }
        if let Some(tail) = rest.strip_prefix("//") {
            axis = Axis::Descendant;
            rest = tail;
        } else if let Some(tail) = rest.strip_prefix('/') {
            axis = Axis::Child;
            rest = tail;
        } else {
            return Err(format!(
                "invalid_selector: expected '/' or '[' in '{selector}'"
            ));
        }
    }
    Ok(segments)
}

fn name_matches(expected: &Option<String>, actual: &str) -> bool {
    expected.as_deref().is_none_or(|name| name == actual)
}

fn collect_descendants<'a>(node: &'a XmlNode, name: &Option<String>, out: &mut Vec<&'a XmlNode>) {
    for child in &node.children {
        if name_matches(name, &child.name) {
            out.push(child);
        }
        collect_descendants(child, name, out);
    }
}

fn select_nodes<'a>(root: &'a XmlNode, segments: &[Segment]) -> Vec<&'a XmlNode> {
    let mut current: Vec<&XmlNode> = vec![root];
    for (position, segment) in segments.iter().enumerate() {
        let mut candidates: Vec<&XmlNode> = Vec::new();
        match segment.axis {
            Axis::Child => {
                if position == 0 {
                    if name_matches(&segment.name, &root.name) {
                        candidates.push(root);
                    }
                } else {
                    for node in &current {
                        for child in &node.children {
                            if name_matches(&segment.name, &child.name) {
                                candidates.push(child);
                            }
                        }
                    }
                }
            }
            Axis::Descendant => {
                for node in &current {
                    if position == 0 && name_matches(&segment.name, &node.name) {
                        candidates.push(node);
                    }
                    collect_descendants(node, &segment.name, &mut candidates);
                }
            }
        }
        if let Some(index) = segment.index {
            candidates = if index <= candidates.len() {
                vec![candidates[index - 1]]
            } else {
                Vec::new()
            };
        }
        current = candidates;
        if current.is_empty() {
            break;
        }
    }
    current
}

fn element_path(node: &XmlNode, sibling_index: usize) -> String {
    format!("/{}[{sibling_index}]", node.name)
}

/// Maps only selected element offsets to absolute selectors, avoiding a
/// document-sized path map for narrow reads.
fn collect_target_paths(
    node: &XmlNode,
    path: &str,
    targets: &mut std::collections::HashSet<usize>,
    paths: &mut HashMap<usize, String>,
) -> bool {
    if targets.remove(&node.start) {
        paths.insert(node.start, path.to_string());
        if targets.is_empty() {
            return true;
        }
    }
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for child in &node.children {
        let count = counts.entry(child.name.as_str()).or_insert(0);
        *count += 1;
        let child_path = format!("{path}/{}[{count}]", child.name);
        if collect_target_paths(child, &child_path, targets, paths) {
            return true;
        }
    }
    false
}

fn build_view(node: &XmlNode, path: String, depth: usize, max_depth: usize) -> XmlNodeView {
    let truncated = depth >= max_depth && !node.children.is_empty();
    let mut children = Vec::new();
    if !truncated {
        let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
        for child in &node.children {
            let count = counts.entry(child.name.as_str()).or_insert(0);
            *count += 1;
            let child_path = format!("{path}/{}[{count}]", child.name);
            children.push(build_view(child, child_path, depth + 1, max_depth));
        }
    }
    XmlNodeView {
        path,
        name: node.name.clone(),
        attributes: node.attributes.iter().cloned().collect(),
        text: node.text.trim().to_string(),
        children,
        truncated,
    }
}

/// Reads an XML file, optionally narrowing to a selector.
pub fn read_xml(
    path: &Path,
    max_bytes: u64,
    selector: Option<&str>,
    max_depth: Option<usize>,
) -> Result<XmlReadResult, String> {
    let content = read_text(path, max_bytes)?;
    let document = parse_document(&content)?;
    let max_depth = max_depth.unwrap_or(32).clamp(1, 128);
    let segments = parse_selector(selector.unwrap_or(""))?;
    let matches = if segments.is_empty() {
        vec![&document.root]
    } else {
        select_nodes(&document.root, &segments)
    };
    if matches.is_empty() {
        return Err(format!(
            "selector_not_found: no element matches '{}'",
            selector.unwrap_or("")
        ));
    }
    let mut targets = matches.iter().map(|node| node.start).collect();
    let mut paths = HashMap::with_capacity(matches.len());
    let root_path = element_path(&document.root, 1);
    collect_target_paths(&document.root, &root_path, &mut targets, &mut paths);
    let mut nodes = Vec::new();
    for node in &matches {
        let path = paths
            .get(&node.start)
            .cloned()
            .unwrap_or_else(|| element_path(node, 1));
        nodes.push(build_view(node, path, 0, max_depth));
    }
    let count = nodes.len();
    Ok(XmlReadResult {
        nodes,
        count,
        element_count: document.element_count,
    })
}

/// Applies XML operations to a file. Operations run in order, and each one sees
/// the document produced by the previous operation.
pub fn patch_xml(
    coordinator: &WriteCoordinator,
    path: &Path,
    max_bytes: u64,
    operations: &[XmlPatchOperation],
    dry_run: bool,
) -> Result<XmlPatchResult, String> {
    let original = read_text(path, max_bytes)?;
    let before_bytes = original.len() as u64;
    let mut output = original.clone();
    for (index, operation) in operations.iter().enumerate() {
        output = apply_operation(&output, operation)
            .map_err(|error| format!("{error} [operation {}]", index + 1))?;
    }
    // A final parse catches any accidental structural damage.
    parse_document(&output)?;
    let after_bytes = output.len() as u64;
    let changed = output != original;
    if !dry_run && changed {
        write_text(coordinator, path, &output)?;
    }
    let truncated = output.len() > PREVIEW_LIMIT;
    let xml = if truncated {
        let mut preview = String::new();
        for (index, character) in output.char_indices() {
            if index >= PREVIEW_LIMIT {
                break;
            }
            preview.push(character);
        }
        preview
    } else {
        output
    };
    Ok(XmlPatchResult {
        applied: !dry_run && changed,
        changed,
        operations: operations.len(),
        before_bytes,
        after_bytes,
        xml,
        truncated,
    })
}

struct Edit {
    start: usize,
    end: usize,
    replacement: String,
}

fn apply_operation(source: &str, operation: &XmlPatchOperation) -> Result<String, String> {
    let document = parse_document(source)?;
    let segments = parse_selector(&operation.path)?;
    let matches = select_nodes(&document.root, &segments);
    if matches.is_empty() {
        return Err(format!(
            "selector_not_found: no element matches '{}'",
            operation.path
        ));
    }
    let all = operation.all.unwrap_or(false);
    if matches.len() > 1 && !all {
        return Err(format!(
            "ambiguous_selector: '{}' matched {} elements; add an index or set all=true",
            operation.path,
            matches.len()
        ));
    }

    let mut edits = Vec::with_capacity(matches.len());
    for node in matches {
        edits.push(edit_for(source, &document, node, operation)?);
    }
    apply_edits(source, edits)
}

fn edit_for(
    source: &str,
    document: &XmlDocument,
    node: &XmlNode,
    operation: &XmlPatchOperation,
) -> Result<Edit, String> {
    match operation.op.as_str() {
        "set_text" => {
            let value = operation
                .value
                .as_deref()
                .ok_or_else(|| "invalid_xml_op: set_text requires 'value'".to_string())?;
            let escaped = escape_text(value);
            if node.self_closing {
                let replacement = open_self_closing(source, node, &escaped);
                Ok(Edit {
                    start: node.start,
                    end: node.start_end,
                    replacement,
                })
            } else {
                Ok(Edit {
                    start: node.start_end,
                    end: node.end_start,
                    replacement: escaped,
                })
            }
        }
        "set_attribute" => {
            let name = operation
                .name
                .as_deref()
                .ok_or_else(|| "invalid_xml_op: set_attribute requires 'name'".to_string())?;
            let value = operation
                .value
                .as_deref()
                .ok_or_else(|| "invalid_xml_op: set_attribute requires 'value'".to_string())?;
            let tag = rebuild_start_tag(source, node, Some((name, value)), None)?;
            Ok(Edit {
                start: node.start,
                end: node.start_end,
                replacement: tag,
            })
        }
        "remove_attribute" => {
            let name = operation
                .name
                .as_deref()
                .ok_or_else(|| "invalid_xml_op: remove_attribute requires 'name'".to_string())?;
            let tag = rebuild_start_tag(source, node, None, Some(name))?;
            Ok(Edit {
                start: node.start,
                end: node.start_end,
                replacement: tag,
            })
        }
        "remove_element" => {
            if node.start == document.root.start {
                return Err("invalid_xml_op: cannot remove the root element".into());
            }
            Ok(Edit {
                start: node.start,
                end: node.end,
                replacement: String::new(),
            })
        }
        "insert_child" => {
            let fragment = operation
                .value
                .as_deref()
                .ok_or_else(|| "invalid_xml_op: insert_child requires 'value'".to_string())?;
            validate_fragment(fragment)?;
            if node.self_closing {
                let replacement = open_self_closing(source, node, fragment);
                Ok(Edit {
                    start: node.start,
                    end: node.start_end,
                    replacement,
                })
            } else {
                let position = match operation.index {
                    Some(index) if index < node.children.len() => node.children[index].start,
                    _ => node.end_start,
                };
                Ok(Edit {
                    start: position,
                    end: position,
                    replacement: fragment.to_string(),
                })
            }
        }
        "replace_element" => {
            let fragment = operation
                .value
                .as_deref()
                .ok_or_else(|| "invalid_xml_op: replace_element requires 'value'".to_string())?;
            // A replacement must itself be a complete, well-formed element.
            parse_document(fragment).map_err(|error| format!("invalid_xml_fragment: {error}"))?;
            Ok(Edit {
                start: node.start,
                end: node.end,
                replacement: fragment.to_string(),
            })
        }
        other => Err(format!("invalid_xml_op: unsupported operation '{other}'")),
    }
}

/// Rewrites a self-closing element as an open element with the given content.
fn open_self_closing(source: &str, node: &XmlNode, content: &str) -> String {
    let raw = source[node.start..node.start_end].trim_end();
    let opened = raw.strip_suffix("/>").unwrap_or(raw);
    format!("{opened}>{content}</{}>", node.name)
}

fn rebuild_start_tag(
    source: &str,
    node: &XmlNode,
    set: Option<(&str, &str)>,
    remove: Option<&str>,
) -> Result<String, String> {
    let mut attributes = node.attributes.clone();
    if let Some((name, value)) = set {
        if let Some(slot) = attributes.iter_mut().find(|(existing, _)| existing == name) {
            slot.1 = value.to_string();
        } else {
            attributes.push((name.to_string(), value.to_string()));
        }
    }
    if let Some(name) = remove {
        let before = attributes.len();
        attributes.retain(|(existing, _)| existing != name);
        if attributes.len() == before {
            return Err(format!("attribute_not_found: '{name}'"));
        }
    }

    let raw = source[node.start..node.start_end].trim_end();
    let self_closing = raw.ends_with("/>");
    let mut tag = String::from("<");
    tag.push_str(&node.name);
    for (name, value) in attributes {
        tag.push(' ');
        tag.push_str(&name);
        tag.push_str("=\"");
        tag.push_str(&escape_attribute(&value));
        tag.push('"');
    }
    if self_closing {
        tag.push_str("/>");
    } else {
        tag.push('>');
    }
    Ok(tag)
}

fn validate_fragment(fragment: &str) -> Result<(), String> {
    let wrapped = format!("<__fragment__>{fragment}</__fragment__>");
    parse_document(&wrapped)
        .map(|_| ())
        .map_err(|error| format!("invalid_xml_fragment: {error}"))
}

fn apply_edits(source: &str, mut edits: Vec<Edit>) -> Result<String, String> {
    edits.sort_by(|left, right| right.start.cmp(&left.start).then(right.end.cmp(&left.end)));

    let mut ascending: Vec<&Edit> = edits.iter().collect();
    ascending.sort_by_key(|edit| (edit.start, edit.end));
    let mut last_end = 0usize;
    for edit in ascending {
        if edit.start < last_end {
            return Err("overlapping_edits: selector matched nested elements".into());
        }
        last_end = last_end.max(edit.end);
    }

    let mut output = source.to_string();
    for edit in edits {
        if !output.is_char_boundary(edit.start) || !output.is_char_boundary(edit.end) {
            return Err("invalid_xml_edit: edit offsets split a UTF-8 character".into());
        }
        output.replace_range(edit.start..edit.end, &edit.replacement);
    }
    Ok(output)
}

fn escape_text(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn escape_attribute(value: &str) -> String {
    escape_text(value)
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_temp(dir: &tempfile::TempDir, name: &str, content: &str) -> std::path::PathBuf {
        let path = dir.path().join(name);
        std::fs::write(&path, content).unwrap();
        path
    }

    fn operation(op: &str, path: &str) -> XmlPatchOperation {
        XmlPatchOperation {
            op: op.into(),
            path: path.into(),
            name: None,
            value: None,
            index: None,
            all: None,
        }
    }

    const REPORT: &str = r#"<?xml version="1.0"?>
<Report id="r1">
  <Layout name="main">
    <Item id="1">First</Item>
    <Item id="2">Second</Item>
  </Layout>
  <Notes>Keep &amp; ship</Notes>
</Report>
"#;

    #[test]
    fn reads_tree_with_paths_attributes_and_entities() {
        let dir = tempfile::tempdir().unwrap();
        let path = write_temp(&dir, "report.xml", REPORT);
        let result = read_xml(&path, 10_000, None, None).unwrap();
        assert_eq!(result.count, 1);
        let root = &result.nodes[0];
        assert_eq!(root.name, "Report");
        assert_eq!(root.path, "/Report[1]");
        assert_eq!(root.attributes.get("id").map(String::as_str), Some("r1"));
        assert_eq!(root.children[0].path, "/Report[1]/Layout[1]");
        assert_eq!(
            root.children[0].children[1].path,
            "/Report[1]/Layout[1]/Item[2]"
        );
        assert_eq!(root.children[0].children[1].text, "Second");
        assert_eq!(root.children[1].text, "Keep & ship");
        assert_eq!(result.element_count, 5);
    }

    #[test]
    fn reads_selected_nodes_with_index_and_descendant_axes() {
        let dir = tempfile::tempdir().unwrap();
        let path = write_temp(&dir, "report.xml", REPORT);
        let selected = read_xml(&path, 10_000, Some("//Item"), None).unwrap();
        assert_eq!(selected.count, 2);
        assert_eq!(selected.nodes[0].path, "/Report[1]/Layout[1]/Item[1]");
        assert_eq!(selected.nodes[1].path, "/Report[1]/Layout[1]/Item[2]");
        let second = read_xml(&path, 10_000, Some("/Report/Layout/Item[2]"), None).unwrap();
        assert_eq!(second.nodes[0].text, "Second");
        assert_eq!(
            read_xml(&path, 10_000, Some("//Missing"), None)
                .unwrap_err()
                .split(':')
                .next(),
            Some("selector_not_found")
        );
        assert!(read_xml(&path, 10_000, Some("/Report/Layout[0]"), None)
            .unwrap_err()
            .starts_with("invalid_selector:"));
    }

    #[test]
    fn limits_depth_and_reports_truncation() {
        let dir = tempfile::tempdir().unwrap();
        let path = write_temp(&dir, "deep.xml", "<a><b><c><d/></c></b></a>");
        let result = read_xml(&path, 1000, None, Some(2)).unwrap();
        let root = &result.nodes[0];
        assert!(!root.truncated);
        assert!(root.children[0].children[0].truncated);
    }

    #[test]
    fn sets_text_and_attributes_preserving_surrounding_xml() {
        let dir = tempfile::tempdir().unwrap();
        let path = write_temp(&dir, "report.xml", REPORT);
        let coordinator = WriteCoordinator::new();
        let mut op = operation("set_text", "/Report/Layout/Item[1]");
        op.value = Some("Updated & safe".into());
        let mut attr = operation("set_attribute", "/Report/Layout");
        attr.name = Some("name".into());
        attr.value = Some("compact".into());
        let mut add = operation("set_attribute", "/Report/Layout/Item[2]");
        add.name = Some("flag".into());
        add.value = Some("yes".into());

        let result = patch_xml(&coordinator, &path, 10_000, &[op, attr, add], false).unwrap();
        assert!(result.applied);
        assert!(result.changed);
        let saved = std::fs::read_to_string(&path).unwrap();
        assert!(saved.starts_with("<?xml version=\"1.0\"?>"));
        assert!(saved.contains("<Item id=\"1\">Updated &amp; safe</Item>"));
        assert!(saved.contains("<Layout name=\"compact\">"));
        assert!(saved.contains("<Item id=\"2\" flag=\"yes\">Second</Item>"));
        assert!(saved.contains("Keep &amp; ship"));
    }

    #[test]
    fn dry_run_does_not_write_and_errors_abort() {
        let dir = tempfile::tempdir().unwrap();
        let path = write_temp(&dir, "report.xml", "<a><b>1</b></a>");
        let coordinator = WriteCoordinator::new();
        let mut op = operation("set_text", "/a/b");
        op.value = Some("2".into());
        let preview =
            patch_xml(&coordinator, &path, 1000, std::slice::from_ref(&op), true).unwrap();
        assert!(!preview.applied);
        assert!(preview.xml.contains("<a><b>2</b></a>"));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "<a><b>1</b></a>");

        let mut failing = operation("set_text", "/a/missing");
        failing.value = Some("x".into());
        assert!(patch_xml(&coordinator, &path, 1000, &[failing], false)
            .unwrap_err()
            .starts_with("selector_not_found:"));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "<a><b>1</b></a>");
    }

    #[test]
    fn removes_elements_and_attributes() {
        let dir = tempfile::tempdir().unwrap();
        let path = write_temp(
            &dir,
            "doc.xml",
            "<root><keep a=\"1\"/><drop b=\"2\">x</drop></root>",
        );
        let mut remove_attr = operation("remove_attribute", "/root/keep");
        remove_attr.name = Some("a".into());
        let result = patch_xml(
            &WriteCoordinator::new(),
            &path,
            1000,
            &[remove_attr, operation("remove_element", "/root/drop")],
            false,
        )
        .unwrap();
        assert_eq!(result.xml, "<root><keep/></root>");
        assert!(patch_xml(
            &WriteCoordinator::new(),
            &path,
            1000,
            &[operation("remove_element", "/root")],
            true
        )
        .unwrap_err()
        .starts_with("invalid_xml_op:"));
    }

    #[test]
    fn inserts_and_replaces_children() {
        let dir = tempfile::tempdir().unwrap();
        let path = write_temp(&dir, "doc.xml", "<root><a/><b/></root>");
        let mut insert = operation("insert_child", "/root");
        insert.value = Some("<before/>".into());
        insert.index = Some(1);
        let mut replace = operation("replace_element", "/root/b");
        replace.value = Some("<c id=\"3\"/>".into());
        let result = patch_xml(
            &WriteCoordinator::new(),
            &path,
            1000,
            &[insert, replace],
            false,
        )
        .unwrap();
        assert_eq!(result.xml, "<root><a/><before/><c id=\"3\"/></root>");
    }

    #[test]
    fn expands_self_closing_elements_for_text_and_children() {
        let dir = tempfile::tempdir().unwrap();
        let path = write_temp(&dir, "doc.xml", "<root><empty /></root>");
        let mut text = operation("set_text", "/root/empty");
        text.value = Some("value".into());
        let mut child = operation("insert_child", "/root/empty");
        child.value = Some("<inner/>".into());
        let result =
            patch_xml(&WriteCoordinator::new(), &path, 1000, &[text, child], false).unwrap();
        assert_eq!(result.xml, "<root><empty >value<inner/></empty></root>");
    }

    #[test]
    fn applies_wildcard_operations_with_all_flag() {
        let dir = tempfile::tempdir().unwrap();
        let path = write_temp(&dir, "doc.xml", "<root><i>1</i><i>2</i></root>");
        let mut op = operation("set_text", "//i");
        op.value = Some("x".into());
        assert!(patch_xml(
            &WriteCoordinator::new(),
            &path,
            1000,
            std::slice::from_ref(&op),
            true
        )
        .unwrap_err()
        .starts_with("ambiguous_selector:"));
        op.all = Some(true);
        let result = patch_xml(&WriteCoordinator::new(), &path, 1000, &[op], false).unwrap();
        assert_eq!(result.xml, "<root><i>x</i><i>x</i></root>");
    }

    #[test]
    fn rejects_malformed_xml_and_fragments() {
        let dir = tempfile::tempdir().unwrap();
        let path = write_temp(&dir, "bad.xml", "<root><a></root>");
        assert!(read_xml(&path, 1000, None, None)
            .unwrap_err()
            .starts_with("invalid_xml:"));

        let good = write_temp(&dir, "good.xml", "<root/>");
        let mut insert = operation("insert_child", "/root");
        insert.value = Some("<broken>".into());
        assert!(
            patch_xml(&WriteCoordinator::new(), &good, 1000, &[insert], true)
                .unwrap_err()
                .starts_with("invalid_xml_fragment:")
        );
    }
}
