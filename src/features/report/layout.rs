//! Layout codec and shared document accessors.

use super::*;
use serde_json::{json, Map, Value};

pub fn decode_layout(bytes: &[u8]) -> Result<String, String> {
    if bytes.starts_with(&[0xFF, 0xFE]) {
        return decode_utf16(&bytes[2..], true);
    }
    if bytes.starts_with(&[0xFE, 0xFF]) {
        return decode_utf16(&bytes[2..], false);
    }
    let sample = &bytes[..bytes.len().min(64)];
    let even_zero = sample.iter().step_by(2).filter(|b| **b == 0).count();
    let odd_zero = sample
        .iter()
        .skip(1)
        .step_by(2)
        .filter(|b| **b == 0)
        .count();
    if odd_zero >= 2 && odd_zero > even_zero {
        return decode_utf16(bytes, true);
    }
    if even_zero >= 2 && even_zero > odd_zero {
        return decode_utf16(bytes, false);
    }
    String::from_utf8(bytes.to_vec()).map_err(|e| format!("invalid_layout_encoding: {e}"))
}

pub(crate) fn decode_utf16(bytes: &[u8], little_endian: bool) -> Result<String, String> {
    if !bytes.len().is_multiple_of(2) {
        return Err("invalid_layout_encoding: UTF-16 payload has an odd length".into());
    }
    let units = bytes.as_chunks::<2>().0.iter().map(|pair| {
        if little_endian {
            u16::from_le_bytes([pair[0], pair[1]])
        } else {
            u16::from_be_bytes([pair[0], pair[1]])
        }
    });
    String::from_utf16(&units.collect::<Vec<_>>())
        .map_err(|e| format!("invalid_layout_encoding: {e}"))
}

/// Encode back to the encoding PBIX expects for `Report/Layout`.
pub fn encode_layout(text: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len() * 2);
    for unit in text.encode_utf16() {
        out.extend_from_slice(&unit.to_le_bytes());
    }
    out
}

pub fn parse_layout(bytes: &[u8]) -> Result<Value, String> {
    let text = decode_layout(bytes)?;
    let text = text.trim_start_matches('\u{feff}');
    let doc: Value = serde_json::from_str(text).map_err(|e| format!("invalid_layout_json: {e}"))?;
    if !doc.is_object() {
        return Err("invalid_layout_json: expected a JSON object".into());
    }
    sections(&doc)?;
    Ok(doc)
}

pub fn serialize_layout(doc: &Value) -> Result<Vec<u8>, String> {
    let text = serde_json::to_string(doc).map_err(|e| format!("invalid_layout_json: {e}"))?;
    Ok(encode_layout(&text))
}

/* ------------------------------------------------------------------------- */
/* Shared helpers                                                             */
/* ------------------------------------------------------------------------- */

pub(crate) fn sections(doc: &Value) -> Result<&Vec<Value>, String> {
    doc.get("sections")
        .and_then(Value::as_array)
        .ok_or_else(|| "invalid_layout: missing sections array".to_string())
}

pub(crate) fn sections_mut(doc: &mut Value) -> Result<&mut Vec<Value>, String> {
    doc.get_mut("sections")
        .and_then(Value::as_array_mut)
        .ok_or_else(|| "invalid_layout: missing sections array".to_string())
}

pub(crate) fn page_name(section: &Value) -> Result<&str, String> {
    section
        .get("name")
        .and_then(Value::as_str)
        .ok_or_else(|| "invalid_layout: page is missing name".to_string())
}

pub(crate) fn page_display_name(section: &Value) -> String {
    section
        .get("displayName")
        .and_then(Value::as_str)
        .unwrap_or_else(|| page_name(section).unwrap_or(""))
        .to_string()
}

pub(crate) fn page_ordinal(section: &Value, fallback: usize) -> i64 {
    section
        .get("ordinal")
        .and_then(Value::as_i64)
        .unwrap_or(fallback as i64)
}

pub(crate) fn report_config(doc: &Value) -> Result<Value, String> {
    match doc.get("config") {
        Some(Value::String(text)) => {
            serde_json::from_str(text).map_err(|e| format!("invalid_report_config: {e}"))
        }
        Some(value @ Value::Object(_)) => Ok(value.clone()),
        Some(Value::Null) | None => Ok(json!({})),
        Some(_) => Err("invalid_report_config: expected a stringified JSON object".into()),
    }
}

pub(crate) fn set_report_config(doc: &mut Value, config: &Value) -> Result<(), String> {
    let text = serde_json::to_string(config).map_err(|e| format!("invalid_report_config: {e}"))?;
    doc["config"] = Value::String(text);
    Ok(())
}

pub(crate) fn active_section_index(doc: &Value) -> Option<usize> {
    report_config(doc)
        .ok()
        .and_then(|config| config.get("activeSectionIndex").and_then(Value::as_u64))
        .map(|index| index as usize)
}

pub(crate) fn find_page_index(doc: &Value, query: &str) -> Result<usize, String> {
    let list = sections(doc)?;
    if list.len() > MAX_PAGES {
        return Err(format!("too_many_pages: layout has more than {MAX_PAGES}"));
    }
    let by_name: Vec<usize> = list
        .iter()
        .enumerate()
        .filter(|(_, page)| page.get("name").and_then(Value::as_str) == Some(query))
        .map(|(index, _)| index)
        .collect();
    if by_name.len() == 1 {
        return Ok(by_name[0]);
    }
    let by_display: Vec<usize> = list
        .iter()
        .enumerate()
        .filter(|(_, page)| page.get("displayName").and_then(Value::as_str) == Some(query))
        .map(|(index, _)| index)
        .collect();
    match by_display.len() {
        1 => Ok(by_display[0]),
        0 => {
            if let Ok(index) = query.parse::<usize>() {
                if index < list.len() {
                    return Ok(index);
                }
            }
            Err(format!("page_not_found: no page named '{query}'"))
        }
        _ => Err(format!(
            "ambiguous_page: '{}' matches {} pages; use the internal page name",
            query,
            by_display.len()
        )),
    }
}

pub(crate) fn visual_name(container: &Value) -> Option<String> {
    visual_config(container).ok().and_then(|config| {
        config
            .get("name")
            .and_then(Value::as_str)
            .map(str::to_string)
    })
}

pub(crate) fn visual_config(container: &Value) -> Result<Value, String> {
    match container.get("config") {
        Some(Value::String(text)) => {
            serde_json::from_str(text).map_err(|e| format!("invalid_visual_config: {e}"))
        }
        Some(value @ Value::Object(_)) => Ok(value.clone()),
        _ => Err("invalid_visual_config: visual container has no config".into()),
    }
}

pub(crate) fn ensure_visual_config(
    container: &mut Value,
) -> Result<&mut Map<String, Value>, String> {
    let parsed = match container.get("config") {
        Some(Value::String(text)) => serde_json::from_str::<Value>(text)
            .map_err(|e| format!("invalid_visual_config: {e}"))?,
        Some(value @ Value::Object(_)) => value.clone(),
        _ => return Err("invalid_visual_config: visual container has no config".into()),
    };
    if !parsed.is_object() {
        return Err("invalid_visual_config: expected a JSON object".into());
    }
    container["config"] = parsed;
    Ok(container["config"].as_object_mut().expect("object"))
}

pub(crate) fn store_visual_config(container: &mut Value) -> Result<(), String> {
    let value = container
        .get("config")
        .cloned()
        .ok_or_else(|| "invalid_visual_config: missing config".to_string())?;
    let text = serde_json::to_string(&value).map_err(|e| format!("invalid_visual_config: {e}"))?;
    container["config"] = Value::String(text);
    Ok(())
}

pub(crate) fn visual_title(config: &Value) -> Option<String> {
    let entries = config
        .pointer("/singleVisual/vcObjects/title")?
        .as_array()?;
    for entry in entries {
        if let Some(expr) = entry.pointer("/properties/text/expr") {
            if let Some(text) = literal_string(expr) {
                return Some(text);
            }
        }
    }
    None
}

pub(crate) fn literal_string(expr: &Value) -> Option<String> {
    let raw = expr.pointer("/Literal/Value").and_then(Value::as_str)?;
    Some(unquote_literal(raw))
}

pub(crate) fn unquote_literal(raw: &str) -> String {
    let stripped = raw
        .strip_prefix('\'')
        .and_then(|value| value.strip_suffix('\''))
        .unwrap_or(raw);
    stripped.replace("''", "'")
}

pub(crate) fn quote_literal(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''"))
}

pub(crate) fn filters_of(object: &Value) -> Result<Value, String> {
    match object.get("filters") {
        None | Some(Value::Null) => Ok(json!([])),
        Some(Value::String(text)) => {
            serde_json::from_str(text).map_err(|e| format!("invalid_filters: {e}"))
        }
        Some(value) => Ok(value.clone()),
    }
}

pub(crate) fn store_filters(object: &mut Value, filters: &Value) -> Result<(), String> {
    if !filters.is_array() {
        return Err("invalid_filters: expected a JSON array".into());
    }
    let text = serde_json::to_string(filters).map_err(|e| format!("invalid_filters: {e}"))?;
    object["filters"] = Value::String(text);
    Ok(())
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct VisualLocation {
    pub(crate) page_index: usize,
    pub(crate) visual_index: usize,
}

pub(crate) fn find_visual(
    doc: &Value,
    page: Option<&str>,
    visual: &str,
) -> Result<VisualLocation, String> {
    let list = sections(doc)?;
    let page_indexes: Vec<usize> = match page {
        Some(query) => vec![find_page_index(doc, query)?],
        None => (0..list.len()).collect(),
    };
    let mut hits = Vec::new();
    for page_index in page_indexes {
        let containers = list[page_index]
            .get("visualContainers")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        if containers.len() > MAX_VISUALS_PER_PAGE {
            return Err(format!(
                "too_many_visuals: page has more than {MAX_VISUALS_PER_PAGE}"
            ));
        }
        if page.is_some() {
            if let Ok(index) = visual.parse::<usize>() {
                if index < containers.len() {
                    hits.push(VisualLocation {
                        page_index,
                        visual_index: index,
                    });
                    continue;
                }
            }
        }
        for (visual_index, container) in containers.iter().enumerate() {
            if visual_name(container).as_deref() == Some(visual) {
                hits.push(VisualLocation {
                    page_index,
                    visual_index,
                });
            }
        }
    }
    hits.sort_by_key(|location| (location.page_index, location.visual_index));
    hits.dedup_by_key(|location| (location.page_index, location.visual_index));
    match hits.len() {
        1 => Ok(hits.remove(0)),
        0 => Err(format!("visual_not_found: no visual named '{visual}'")),
        _ => Err(format!(
            "ambiguous_visual: '{}' appears on {} pages; pass page",
            visual,
            hits.len()
        )),
    }
}

pub(crate) fn page_filters(section: &Value) -> Result<Value, String> {
    filters_of(section)
}

pub(crate) fn visual_filters(container: &Value) -> Result<Value, String> {
    filters_of(container)
}

pub(crate) fn visual_position(container: &Value) -> Value {
    json!({
        "x": container.get("x").cloned().unwrap_or(json!(0)),
        "y": container.get("y").cloned().unwrap_or(json!(0)),
        "width": container.get("width").cloned().unwrap_or(json!(0)),
        "height": container.get("height").cloned().unwrap_or(json!(0)),
        "z": container.get("z").cloned().unwrap_or(json!(0)),
    })
}

pub(crate) fn visual_summary(page: &Value, page_index: usize, container: &Value) -> Value {
    let config = visual_config(container);
    let (kind, title, roles, error) = match &config {
        Ok(config) => (
            config
                .pointer("/singleVisual/visualType")
                .and_then(Value::as_str)
                .map(str::to_string),
            visual_title(config),
            config
                .pointer("/singleVisual/projections")
                .and_then(Value::as_object)
                .map(|map| map.keys().cloned().collect::<Vec<_>>())
                .unwrap_or_default(),
            Value::Null,
        ),
        Err(error) => (None, None, Vec::new(), json!(error)),
    };
    json!({
        "page": page_name(page).unwrap_or(""),
        "page_display_name": page_display_name(page),
        "page_index": page_index,
        "name": config.as_ref().ok().and_then(|c| c.get("name")).cloned().unwrap_or(Value::Null),
        "type": kind,
        "title": title,
        "visible": !container.get("isHidden").and_then(Value::as_bool).unwrap_or(false),
        "position": visual_position(container),
        "roles": roles,
        "has_filters": filters_of(container).map(|f| f.as_array().is_some_and(|a| !a.is_empty())).unwrap_or(false),
        "config_error": error,
    })
}
