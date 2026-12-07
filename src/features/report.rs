//! Legacy Power BI report layout editing.
//!
//! PBIX packages store the report layout in the `Report/Layout` entry as
//! UTF-16LE JSON. The document has `sections` (pages), stringified section
//! `filters`/`config`, visual containers with stringified `config`, `query`
//! and `filters`, and bookmarks inside the report `config` string.
//!
//! All functions here operate on a parsed `serde_json::Value`; the MCP adapter
//! handles reading and atomically writing the package entry.

use std::collections::{BTreeMap, HashMap, HashSet};

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{json, Map, Value};

pub const LAYOUT_COMPONENT: &str = "Report/Layout";
/// Guard against a hostile layout nesting more pages than we can reasonably
/// expose in one response.
pub const MAX_PAGES: usize = 500;
pub const MAX_VISUALS_PER_PAGE: usize = 5_000;

/* ------------------------------------------------------------------------- */
/* Parameters                                                                 */
/* ------------------------------------------------------------------------- */

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ReportSessionParams {
    pub session_id: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ReportPageParams {
    pub session_id: String,
    /// Page internal name or display name.
    pub page: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct RenameReportPageParams {
    pub session_id: String,
    pub page: String,
    pub display_name: String,
    /// Preview only unless explicitly set to false. Defaults to true.
    pub dry_run: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ReorderReportPagesParams {
    pub session_id: String,
    /// Page names/display names in the new order. Every page must appear once.
    pub order: Vec<String>,
    /// Preview only unless explicitly set to false. Defaults to true.
    pub dry_run: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct DuplicateReportPageParams {
    pub session_id: String,
    pub page: String,
    /// Defaults to "<original> (copy)".
    pub display_name: Option<String>,
    /// Preview only unless explicitly set to false. Defaults to true.
    pub dry_run: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct DeleteReportPageParams {
    pub session_id: String,
    pub page: String,
    /// Preview only unless explicitly set to false. Defaults to true.
    pub dry_run: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ListReportVisualsParams {
    pub session_id: String,
    /// Optional page filter; omit to list every page.
    pub page: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ReportVisualParams {
    pub session_id: String,
    /// Visual name from `config.name`, or a 0-based index when `page` is set.
    pub visual: String,
    pub page: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SetVisualPositionParams {
    pub session_id: String,
    pub visual: String,
    pub page: Option<String>,
    pub x: f64,
    pub y: f64,
    /// Preview only unless explicitly set to false. Defaults to true.
    pub dry_run: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ResizeVisualParams {
    pub session_id: String,
    pub visual: String,
    pub page: Option<String>,
    pub width: f64,
    pub height: f64,
    /// Preview only unless explicitly set to false. Defaults to true.
    pub dry_run: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct UpdateVisualTitleParams {
    pub session_id: String,
    pub visual: String,
    pub page: Option<String>,
    pub title: String,
    /// Show or hide the visual title. Defaults to `true`.
    pub show: Option<bool>,
    /// Preview only unless explicitly set to false. Defaults to true.
    pub dry_run: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct UpdateVisualPropertiesParams {
    pub session_id: String,
    pub visual: String,
    pub page: Option<String>,
    /// Object deep-merged into the visual properties.
    pub properties: Value,
    /// JSON Pointer inside the visual config. Defaults to `/singleVisual` and
    /// must stay under `/singleVisual`.
    pub path: Option<String>,
    /// Preview only unless explicitly set to false. Defaults to true.
    pub dry_run: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct GetReportFiltersParams {
    pub session_id: String,
    /// `report` (default), `page`, `visual`, or `all`.
    pub scope: Option<String>,
    pub page: Option<String>,
    pub visual: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct UpdateReportFiltersParams {
    pub session_id: String,
    /// `report`, `page`, or `visual`.
    pub scope: String,
    /// Filter array, stored back as the layout's stringified `filters`.
    pub filters: Value,
    pub page: Option<String>,
    pub visual: Option<String>,
    /// Preview only unless explicitly set to false. Defaults to true.
    pub dry_run: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SetReportThemeParams {
    pub session_id: String,
    /// Theme name found in `get_report_theme.available`.
    pub theme: String,
    /// Preview only unless explicitly set to false. Defaults to true.
    pub dry_run: Option<bool>,
}

/* ------------------------------------------------------------------------- */
/* Encoding                                                                   */
/* ------------------------------------------------------------------------- */

/// Decode a `Report/Layout` payload. Legacy PBIX uses UTF-16LE without a BOM;
/// PBIR-legacy extracted files may be UTF-8. A BOM wins when present.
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

fn decode_utf16(bytes: &[u8], little_endian: bool) -> Result<String, String> {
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

fn sections(doc: &Value) -> Result<&Vec<Value>, String> {
    doc.get("sections")
        .and_then(Value::as_array)
        .ok_or_else(|| "invalid_layout: missing sections array".to_string())
}

fn sections_mut(doc: &mut Value) -> Result<&mut Vec<Value>, String> {
    doc.get_mut("sections")
        .and_then(Value::as_array_mut)
        .ok_or_else(|| "invalid_layout: missing sections array".to_string())
}

fn page_name(section: &Value) -> Result<&str, String> {
    section
        .get("name")
        .and_then(Value::as_str)
        .ok_or_else(|| "invalid_layout: page is missing name".to_string())
}

fn page_display_name(section: &Value) -> String {
    section
        .get("displayName")
        .and_then(Value::as_str)
        .unwrap_or_else(|| page_name(section).unwrap_or(""))
        .to_string()
}

fn page_ordinal(section: &Value, fallback: usize) -> i64 {
    section
        .get("ordinal")
        .and_then(Value::as_i64)
        .unwrap_or(fallback as i64)
}

fn report_config(doc: &Value) -> Result<Value, String> {
    match doc.get("config") {
        Some(Value::String(text)) => {
            serde_json::from_str(text).map_err(|e| format!("invalid_report_config: {e}"))
        }
        Some(value @ Value::Object(_)) => Ok(value.clone()),
        Some(Value::Null) | None => Ok(json!({})),
        Some(_) => Err("invalid_report_config: expected a stringified JSON object".into()),
    }
}

fn set_report_config(doc: &mut Value, config: &Value) -> Result<(), String> {
    let text = serde_json::to_string(config).map_err(|e| format!("invalid_report_config: {e}"))?;
    doc["config"] = Value::String(text);
    Ok(())
}

fn active_section_index(doc: &Value) -> Option<usize> {
    report_config(doc)
        .ok()
        .and_then(|config| config.get("activeSectionIndex").and_then(Value::as_u64))
        .map(|index| index as usize)
}

fn find_page_index(doc: &Value, query: &str) -> Result<usize, String> {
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

fn visual_name(container: &Value) -> Option<String> {
    visual_config(container).ok().and_then(|config| {
        config
            .get("name")
            .and_then(Value::as_str)
            .map(str::to_string)
    })
}

fn visual_config(container: &Value) -> Result<Value, String> {
    match container.get("config") {
        Some(Value::String(text)) => {
            serde_json::from_str(text).map_err(|e| format!("invalid_visual_config: {e}"))
        }
        Some(value @ Value::Object(_)) => Ok(value.clone()),
        _ => Err("invalid_visual_config: visual container has no config".into()),
    }
}

fn ensure_visual_config(container: &mut Value) -> Result<&mut Map<String, Value>, String> {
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

fn store_visual_config(container: &mut Value) -> Result<(), String> {
    let value = container
        .get("config")
        .cloned()
        .ok_or_else(|| "invalid_visual_config: missing config".to_string())?;
    let text = serde_json::to_string(&value).map_err(|e| format!("invalid_visual_config: {e}"))?;
    container["config"] = Value::String(text);
    Ok(())
}

fn visual_title(config: &Value) -> Option<String> {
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

fn literal_string(expr: &Value) -> Option<String> {
    let raw = expr.pointer("/Literal/Value").and_then(Value::as_str)?;
    Some(unquote_literal(raw))
}

fn unquote_literal(raw: &str) -> String {
    let stripped = raw
        .strip_prefix('\'')
        .and_then(|value| value.strip_suffix('\''))
        .unwrap_or(raw);
    stripped.replace("''", "'")
}

fn quote_literal(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''"))
}

fn filters_of(object: &Value) -> Result<Value, String> {
    match object.get("filters") {
        None | Some(Value::Null) => Ok(json!([])),
        Some(Value::String(text)) => {
            serde_json::from_str(text).map_err(|e| format!("invalid_filters: {e}"))
        }
        Some(value) => Ok(value.clone()),
    }
}

fn store_filters(object: &mut Value, filters: &Value) -> Result<(), String> {
    if !filters.is_array() {
        return Err("invalid_filters: expected a JSON array".into());
    }
    let text = serde_json::to_string(filters).map_err(|e| format!("invalid_filters: {e}"))?;
    object["filters"] = Value::String(text);
    Ok(())
}

struct VisualLocation {
    page_index: usize,
    visual_index: usize,
}

fn find_visual(doc: &Value, page: Option<&str>, visual: &str) -> Result<VisualLocation, String> {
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

fn page_filters(section: &Value) -> Result<Value, String> {
    filters_of(section)
}

fn visual_filters(container: &Value) -> Result<Value, String> {
    filters_of(container)
}

fn visual_position(container: &Value) -> Value {
    json!({
        "x": container.get("x").cloned().unwrap_or(json!(0)),
        "y": container.get("y").cloned().unwrap_or(json!(0)),
        "width": container.get("width").cloned().unwrap_or(json!(0)),
        "height": container.get("height").cloned().unwrap_or(json!(0)),
        "z": container.get("z").cloned().unwrap_or(json!(0)),
    })
}

fn visual_summary(page: &Value, page_index: usize, container: &Value) -> Value {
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
        "position": visual_position(container),
        "roles": roles,
        "has_filters": filters_of(container).map(|f| f.as_array().is_some_and(|a| !a.is_empty())).unwrap_or(false),
        "config_error": error,
    })
}

/* ------------------------------------------------------------------------- */
/* Pages                                                                      */
/* ------------------------------------------------------------------------- */

pub fn list_pages(doc: &Value) -> Result<Value, String> {
    let list = sections(doc)?;
    let active = active_section_index(doc);
    let pages: Vec<Value> = list
        .iter()
        .enumerate()
        .map(|(index, page)| {
            json!({
                "name": page_name(page).unwrap_or(""),
                "display_name": page_display_name(page),
                "ordinal": page_ordinal(page, index),
                "index": index,
                "is_active": active == Some(index),
                "hidden": page.get("isHidden").and_then(Value::as_bool).unwrap_or(false),
                "width": page.get("width").cloned().unwrap_or(json!(0)),
                "height": page.get("height").cloned().unwrap_or(json!(0)),
                "visual_count": page.get("visualContainers").and_then(Value::as_array).map(Vec::len).unwrap_or(0),
                "filter_count": page_filters(page).ok().and_then(|f| f.as_array().map(Vec::len)).unwrap_or(0),
            })
        })
        .collect();
    Ok(json!({"count": pages.len(), "pages": pages}))
}

pub fn get_page(doc: &Value, page: &str) -> Result<Value, String> {
    let index = find_page_index(doc, page)?;
    let section = &sections(doc)?[index];
    let visuals: Vec<Value> = section
        .get("visualContainers")
        .and_then(Value::as_array)
        .map(|containers| {
            containers
                .iter()
                .map(|container| visual_summary(section, index, container))
                .collect()
        })
        .unwrap_or_default();
    Ok(json!({
        "name": page_name(section).unwrap_or(""),
        "display_name": page_display_name(section),
        "ordinal": page_ordinal(section, index),
        "index": index,
        "is_active": active_section_index(doc) == Some(index),
        "hidden": section.get("isHidden").and_then(Value::as_bool).unwrap_or(false),
        "width": section.get("width").cloned().unwrap_or(json!(0)),
        "height": section.get("height").cloned().unwrap_or(json!(0)),
        "filters": page_filters(section)?,
        "config": match section.get("config") {
            Some(Value::String(text)) => serde_json::from_str::<Value>(text).unwrap_or_else(|_| json!(text)),
            Some(value) => value.clone(),
            None => json!({}),
        },
        "visual_count": visuals.len(),
        "visuals": visuals,
    }))
}

pub fn rename_page(doc: &mut Value, page: &str, display_name: &str) -> Result<Value, String> {
    let display_name = display_name.trim();
    if display_name.is_empty() {
        return Err("invalid_page_name: display_name cannot be empty".into());
    }
    let index = find_page_index(doc, page)?;
    {
        let list = sections(doc)?;
        if list.iter().enumerate().any(|(other, section)| {
            other != index && page_display_name(section).trim() == display_name
        }) {
            return Err(format!(
                "duplicate_page_name: another page is already named '{display_name}'"
            ));
        }
    }
    let name = {
        let section = &mut sections_mut(doc)?[index];
        section["displayName"] = json!(display_name);
        page_name(section)?.to_string()
    };
    Ok(json!({
        "name": name,
        "display_name": display_name,
        "index": index,
    }))
}

pub fn reorder_pages(doc: &mut Value, order: &[String]) -> Result<Value, String> {
    let list = sections(doc)?;
    if order.len() != list.len() {
        return Err(format!(
            "invalid_page_order: expected {} pages, received {}",
            list.len(),
            order.len()
        ));
    }
    let active_name = active_section_index(doc)
        .and_then(|index| list.get(index))
        .and_then(|page| page_name(page).ok())
        .map(str::to_string);
    let mut indexes = Vec::with_capacity(order.len());
    let mut seen = HashSet::new();
    for query in order {
        let index = find_page_index(doc, query)?;
        if !seen.insert(index) {
            return Err(format!("invalid_page_order: page '{query}' appears twice"));
        }
        indexes.push(index);
    }
    let mut reordered = Vec::with_capacity(list.len());
    for (ordinal, index) in indexes.iter().enumerate() {
        let mut page = list[*index].clone();
        page["ordinal"] = json!(ordinal as i64);
        reordered.push(page);
    }
    *sections_mut(doc)? = reordered;
    let mut config = report_config(doc)?;
    if let Some(active_name) = active_name {
        let new_index = sections(doc)?
            .iter()
            .position(|page| page_name(page).ok() == Some(active_name.as_str()));
        if let Some(new_index) = new_index {
            config["activeSectionIndex"] = json!(new_index);
        }
    }
    set_report_config(doc, &config)?;
    list_pages(doc)
}

pub fn duplicate_page(
    doc: &mut Value,
    page: &str,
    display_name: Option<&str>,
) -> Result<Value, String> {
    let index = find_page_index(doc, page)?;
    let source = sections(doc)?[index].clone();
    let source_name = page_name(&source)?.to_string();
    let base_name = display_name
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| format!("{} (copy)", page_display_name(&source)));

    let mut candidate = base_name.clone();
    let mut suffix = 2;
    while sections(doc)?
        .iter()
        .any(|section| page_display_name(section).trim() == candidate)
    {
        candidate = format!("{base_name} ({suffix})");
        suffix += 1;
    }

    let mut clone = source;
    clone["name"] = json!(format!("ReportSection{}", uuid::Uuid::new_v4().simple()));
    clone["displayName"] = json!(candidate);
    clone.as_object_mut().map(|object| object.remove("id"));
    let new_name = page_name(&clone)?.to_string();

    let active_before = active_section_index(doc);
    let insert_at = index + 1;
    {
        let list = sections_mut(doc)?;
        list.insert(insert_at, clone);
        for (ordinal, section) in list.iter_mut().enumerate() {
            section["ordinal"] = json!(ordinal as i64);
        }
    }
    if let Some(active) = active_before {
        if insert_at <= active {
            let mut config = report_config(doc)?;
            config["activeSectionIndex"] = json!(active + 1);
            set_report_config(doc, &config)?;
        }
    }
    let pod_bound = doc
        .get("pods")
        .and_then(Value::as_array)
        .map(|pods| {
            pods.iter()
                .any(|pod| pod.get("boundSection").and_then(Value::as_str) == Some(&source_name))
        })
        .unwrap_or(false);
    Ok(json!({
        "source_page": source_name,
        "name": new_name,
        "display_name": candidate,
        "index": insert_at,
        "pod_reference_copied": false,
        "warning": if pod_bound { Some("source page has a pod binding; duplicate it manually if the copy is a tooltip/drillthrough target") } else { None },
    }))
}

pub fn delete_page(doc: &mut Value, page: &str) -> Result<Value, String> {
    let list = sections(doc)?;
    if list.len() <= 1 {
        return Err("last_page: cannot delete the only report page".into());
    }
    let index = find_page_index(doc, page)?;
    let removed_name = page_name(&list[index])?.to_string();
    let removed_display = page_display_name(&list[index]);
    let active_before = active_section_index(doc);
    sections_mut(doc)?.remove(index);
    {
        let list = sections_mut(doc)?;
        for (ordinal, section) in list.iter_mut().enumerate() {
            section["ordinal"] = json!(ordinal as i64);
        }
    }
    let mut config = report_config(doc)?;
    if let Some(active) = active_before {
        let new_active = if active == index {
            index.min(sections(doc)?.len().saturating_sub(1))
        } else if active > index {
            active - 1
        } else {
            active
        };
        config["activeSectionIndex"] = json!(new_active);
    }
    set_report_config(doc, &config)?;

    let mut removed_pods = 0;
    if let Some(pods) = doc.get_mut("pods").and_then(Value::as_array_mut) {
        let before = pods.len();
        pods.retain(|pod| {
            pod.get("boundSection").and_then(Value::as_str) != Some(removed_name.as_str())
        });
        removed_pods = before - pods.len();
    }
    let stale_bookmarks = bookmark_names_for_section(doc, &removed_name);
    Ok(json!({
        "deleted": removed_name,
        "display_name": removed_display,
        "remaining_pages": sections(doc)?.len(),
        "removed_pods": removed_pods,
        "stale_bookmarks": stale_bookmarks,
    }))
}

fn bookmark_names_for_section(doc: &Value, section: &str) -> Vec<String> {
    let config = match report_config(doc) {
        Ok(config) => config,
        Err(_) => return Vec::new(),
    };
    let mut names = Vec::new();
    fn walk(bookmarks: &[Value], section: &str, names: &mut Vec<String>) {
        for bookmark in bookmarks {
            let active = bookmark
                .pointer("/explorationState/activeSection")
                .and_then(Value::as_str);
            if active == Some(section) {
                if let Some(name) = bookmark.get("name").and_then(Value::as_str) {
                    names.push(name.to_string());
                }
            }
            if let Some(children) = bookmark.get("children").and_then(Value::as_array) {
                walk(children, section, names);
            }
        }
    }
    let bookmarks = config
        .get("bookmarks")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    walk(&bookmarks, section, &mut names);
    names
}

/* ------------------------------------------------------------------------- */
/* Visuals                                                                    */
/* ------------------------------------------------------------------------- */

pub fn list_visuals(doc: &Value, page: Option<&str>) -> Result<Value, String> {
    let list = sections(doc)?;
    let indexes: Vec<usize> = match page {
        Some(query) => vec![find_page_index(doc, query)?],
        None => (0..list.len()).collect(),
    };
    let mut visuals = Vec::new();
    for index in indexes {
        let section = &list[index];
        if let Some(containers) = section.get("visualContainers").and_then(Value::as_array) {
            for container in containers {
                visuals.push(visual_summary(section, index, container));
            }
        }
    }
    Ok(json!({"count": visuals.len(), "visuals": visuals}))
}

pub fn get_visual(doc: &Value, page: Option<&str>, visual: &str) -> Result<Value, String> {
    let location = find_visual(doc, page, visual)?;
    let section = &sections(doc)?[location.page_index];
    let container = &section["visualContainers"][location.visual_index];
    let config = visual_config(container)?;
    let name = config
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or(visual)
        .to_string();
    Ok(json!({
        "page": page_name(section)?,
        "page_display_name": page_display_name(section),
        "page_index": location.page_index,
        "visual_index": location.visual_index,
        "name": name,
        "type": config.pointer("/singleVisual/visualType").cloned().unwrap_or(Value::Null),
        "title": visual_title(&config),
        "position": visual_position(container),
        "filters": visual_filters(container)?,
        "projections": config.pointer("/singleVisual/projections").cloned().unwrap_or(json!({})),
        "query": match container.get("query") {
            Some(Value::String(text)) => serde_json::from_str::<Value>(text).unwrap_or_else(|_| json!(text)),
            Some(value) => value.clone(),
            None => Value::Null,
        },
        "config": config,
    }))
}

pub fn get_position(doc: &Value, page: Option<&str>, visual: &str) -> Result<Value, String> {
    let location = find_visual(doc, page, visual)?;
    let section = &sections(doc)?[location.page_index];
    let container = &section["visualContainers"][location.visual_index];
    let config = visual_config(container)?;
    Ok(json!({
        "page": page_name(section)?,
        "name": config.get("name").cloned().unwrap_or(json!(visual)),
        "type": config.pointer("/singleVisual/visualType").cloned().unwrap_or(Value::Null),
        "position": visual_position(container),
        "config_position": config.pointer("/layouts/0/position").cloned().unwrap_or(Value::Null),
    }))
}

pub fn set_position(
    doc: &mut Value,
    page: Option<&str>,
    visual: &str,
    x: f64,
    y: f64,
) -> Result<Value, String> {
    validate_coordinate(x, "x")?;
    validate_coordinate(y, "y")?;
    let location = find_visual(doc, page, visual)?;
    let section = &mut sections_mut(doc)?[location.page_index];
    let page_label = page_name(section)?.to_string();
    let container = &mut section["visualContainers"][location.visual_index];
    container["x"] = json!(x);
    container["y"] = json!(y);
    update_config_position(container, |position| {
        position["x"] = json!(x);
        position["y"] = json!(y);
    })?;
    let config = visual_config(container)?;
    Ok(json!({
        "page": page_label,
        "name": config.get("name").cloned().unwrap_or(json!(visual)),
        "position": visual_position(container),
    }))
}

pub fn resize(
    doc: &mut Value,
    page: Option<&str>,
    visual: &str,
    width: f64,
    height: f64,
) -> Result<Value, String> {
    if width <= 0.0 || height <= 0.0 {
        return Err("invalid_size: width and height must be positive".into());
    }
    validate_coordinate(width, "width")?;
    validate_coordinate(height, "height")?;
    let location = find_visual(doc, page, visual)?;
    let section = &mut sections_mut(doc)?[location.page_index];
    let page_label = page_name(section)?.to_string();
    let container = &mut section["visualContainers"][location.visual_index];
    container["width"] = json!(width);
    container["height"] = json!(height);
    update_config_position(container, |position| {
        position["width"] = json!(width);
        position["height"] = json!(height);
    })?;
    let config = visual_config(container)?;
    Ok(json!({
        "page": page_label,
        "name": config.get("name").cloned().unwrap_or(json!(visual)),
        "position": visual_position(container),
    }))
}

fn validate_coordinate(value: f64, name: &str) -> Result<(), String> {
    if !value.is_finite() {
        return Err(format!("invalid_coordinate: {name} must be finite"));
    }
    Ok(())
}

fn update_config_position(
    container: &mut Value,
    update: impl Fn(&mut Value),
) -> Result<(), String> {
    let config = ensure_visual_config(container)?;
    if let Some(layouts) = config.get_mut("layouts").and_then(Value::as_array_mut) {
        for layout in layouts {
            if let Some(position) = layout.get_mut("position") {
                update(position);
            }
        }
    }
    store_visual_config(container)
}

pub fn update_title(
    doc: &mut Value,
    page: Option<&str>,
    visual: &str,
    title: &str,
    show: Option<bool>,
) -> Result<Value, String> {
    let title = title.trim();
    if title.is_empty() {
        return Err("invalid_title: title cannot be empty".into());
    }
    let location = find_visual(doc, page, visual)?;
    let section = &mut sections_mut(doc)?[location.page_index];
    let container = &mut section["visualContainers"][location.visual_index];
    let previous = visual_config(container)
        .ok()
        .and_then(|config| visual_title(&config));
    {
        let config = ensure_visual_config(container)?;
        let single = config
            .entry("singleVisual")
            .or_insert_with(|| json!({}))
            .as_object_mut()
            .ok_or_else(|| "invalid_visual_config: singleVisual must be an object".to_string())?;
        let vc_objects = single
            .entry("vcObjects")
            .or_insert_with(|| json!({}))
            .as_object_mut()
            .ok_or_else(|| "invalid_visual_config: vcObjects must be an object".to_string())?;
        let entries = vc_objects
            .entry("title")
            .or_insert_with(|| json!([{"properties": {}}]))
            .as_array_mut()
            .ok_or_else(|| "invalid_visual_config: title must be an array".to_string())?;
        if entries.is_empty() {
            entries.push(json!({"properties": {}}));
        }
        let entry = entries[0]
            .as_object_mut()
            .ok_or_else(|| "invalid_visual_config: title entry must be an object".to_string())?;
        let properties = entry
            .entry("properties")
            .or_insert_with(|| json!({}))
            .as_object_mut()
            .ok_or_else(|| {
                "invalid_visual_config: title properties must be an object".to_string()
            })?;
        properties.insert(
            "text".into(),
            json!({"expr": {"Literal": {"Value": quote_literal(title)}}}),
        );
        properties.insert(
            "show".into(),
            json!({"expr": {"Literal": {"Value": if show.unwrap_or(true) { "true" } else { "false" }}}}),
        );
    }
    store_visual_config(container)?;
    Ok(json!({
        "page": page_name(section)?,
        "name": visual,
        "previous_title": previous,
        "title": title,
        "show": show.unwrap_or(true),
    }))
}

pub fn update_properties(
    doc: &mut Value,
    page: Option<&str>,
    visual: &str,
    properties: &Value,
    path: Option<&str>,
) -> Result<Value, String> {
    if !properties.is_object() {
        return Err("invalid_properties: expected a JSON object".into());
    }
    let path = path.unwrap_or("/singleVisual");
    let tokens = parse_pointer(path)?;
    if tokens.first().map(String::as_str) != Some("singleVisual") {
        return Err("invalid_properties_path: path must stay under /singleVisual".into());
    }
    let location = find_visual(doc, page, visual)?;
    let section = &mut sections_mut(doc)?[location.page_index];
    let container = &mut section["visualContainers"][location.visual_index];
    {
        let config = ensure_visual_config(container)?;
        let mut target = Value::Object(config.clone());
        let mut cursor = &mut target;
        for token in &tokens {
            if !cursor.is_object() {
                *cursor = json!({});
            }
            let object = cursor.as_object_mut().expect("object");
            cursor = object.entry(token.clone()).or_insert_with(|| json!({}));
        }
        deep_merge(cursor, properties);
        *config = target.as_object().cloned().expect("object");
    }
    store_visual_config(container)?;
    Ok(json!({
        "page": page_name(section)?,
        "name": visual,
        "path": path,
        "updated_keys": properties.as_object().map(|map| map.keys().cloned().collect::<Vec<_>>()).unwrap_or_default(),
    }))
}

fn parse_pointer(path: &str) -> Result<Vec<String>, String> {
    if path.is_empty() {
        return Ok(Vec::new());
    }
    if !path.starts_with('/') {
        return Err("invalid_properties_path: JSON Pointer must start with '/'".into());
    }
    Ok(path
        .split('/')
        .skip(1)
        .map(|token| token.replace("~1", "/").replace("~0", "~"))
        .collect())
}

fn deep_merge(target: &mut Value, patch: &Value) {
    match (target, patch) {
        (Value::Object(target), Value::Object(patch)) => {
            for (key, value) in patch {
                match target.get_mut(key) {
                    Some(slot) => deep_merge(slot, value),
                    None => {
                        target.insert(key.clone(), value.clone());
                    }
                }
            }
        }
        (slot, value) => *slot = value.clone(),
    }
}

/* ------------------------------------------------------------------------- */
/* Fields and dependencies                                                    */
/* ------------------------------------------------------------------------- */

fn parse_query_fields(query: &Value) -> (Vec<Value>, Vec<Value>) {
    let mut selects = Vec::new();
    let mut filters = Vec::new();
    let mut queries = Vec::new();
    collect_queries(query, &mut queries);
    for query in queries {
        let aliases = query_aliases(query);
        if let Some(items) = query.get("Select").and_then(Value::as_array) {
            for item in items {
                if let Some(field) = field_from_any(item, &aliases) {
                    selects.push(field);
                }
            }
        }
        if let Some(where_clause) = query.get("Where") {
            collect_filter_fields(where_clause, &aliases, &mut filters);
        }
    }
    dedupe_fields(&mut selects);
    dedupe_fields(&mut filters);
    (selects, filters)
}

fn collect_queries<'a>(value: &'a Value, out: &mut Vec<&'a Value>) {
    if value.get("From").and_then(Value::as_array).is_some()
        && value.get("Select").and_then(Value::as_array).is_some()
    {
        out.push(value);
    }
    match value {
        Value::Object(map) => {
            for (key, child) in map {
                if key != "Select" && key != "Where" {
                    collect_queries(child, out);
                }
            }
        }
        Value::Array(items) => {
            for child in items {
                collect_queries(child, out);
            }
        }
        _ => {}
    }
}

fn query_aliases(query: &Value) -> HashMap<String, String> {
    let mut aliases = HashMap::new();
    if let Some(from) = query.get("From").and_then(Value::as_array) {
        for entry in from {
            if let (Some(name), Some(entity)) = (
                entry.get("Name").and_then(Value::as_str),
                entry.get("Entity").and_then(Value::as_str),
            ) {
                aliases.insert(name.to_string(), entity.to_string());
            }
        }
    }
    aliases
}

fn field_from_any(value: &Value, aliases: &HashMap<String, String>) -> Option<Value> {
    if let Some(column) = value.get("Column") {
        return field_from_body("column", column, value, aliases, None);
    }
    if let Some(measure) = value.get("Measure") {
        return field_from_body("measure", measure, value, aliases, None);
    }
    if let Some(aggregation) = value.get("Aggregation") {
        let function = aggregation
            .get("Function")
            .and_then(Value::as_i64)
            .map(aggregation_name);
        let inner = aggregation.get("Expression")?;
        let mut field = field_from_any(inner, aliases)
            .or_else(|| field_from_body("column", inner, value, aliases, None))?;
        field["kind"] = json!("aggregation");
        field["aggregation"] = function.clone().map(Value::String).unwrap_or(Value::Null);
        if let Some(name) = value.get("Name").and_then(Value::as_str) {
            field["name"] = json!(name);
        }
        return Some(field);
    }
    if let Some(hierarchy) = value.get("Hierarchy") {
        let property = hierarchy
            .get("Hierarchy")
            .and_then(Value::as_str)
            .or_else(|| hierarchy.get("Property").and_then(Value::as_str))?;
        let source = find_source_ref(hierarchy);
        let entity = source.and_then(|source| aliases.get(source)).cloned();
        return Some(json!({
            "name": value.get("Name").cloned().unwrap_or(json!(property)),
            "kind": "hierarchy",
            "entity": entity,
            "property": property,
            "aggregation": null,
        }));
    }
    None
}

fn field_from_body(
    kind: &str,
    body: &Value,
    outer: &Value,
    aliases: &HashMap<String, String>,
    aggregation: Option<String>,
) -> Option<Value> {
    let property = body.get("Property").and_then(Value::as_str)?;
    let source = find_source_ref(body);
    let entity = source.and_then(|source| aliases.get(source)).cloned();
    let default_name = match &entity {
        Some(entity) => format!("{entity}.{property}"),
        None => property.to_string(),
    };
    Some(json!({
        "name": outer.get("Name").and_then(Value::as_str).unwrap_or(&default_name),
        "kind": kind,
        "entity": entity,
        "property": property,
        "aggregation": aggregation,
    }))
}

fn find_source_ref(value: &Value) -> Option<&str> {
    match value {
        Value::Object(map) => {
            if let Some(source_ref) = map.get("SourceRef").and_then(Value::as_object) {
                if let Some(source) = source_ref.get("Source").and_then(Value::as_str) {
                    return Some(source);
                }
            }
            for child in map.values() {
                if let Some(found) = find_source_ref(child) {
                    return Some(found);
                }
            }
            None
        }
        Value::Array(items) => items.iter().find_map(find_source_ref),
        _ => None,
    }
}

fn aggregation_name(function: i64) -> String {
    match function {
        0 => "sum",
        1 => "average",
        2 => "count",
        3 => "min",
        4 => "max",
        5 => "count_non_null",
        6 => "median",
        7 => "standard_deviation",
        8 => "variance",
        _ => "aggregate",
    }
    .to_string()
}

fn collect_filter_fields(value: &Value, aliases: &HashMap<String, String>, out: &mut Vec<Value>) {
    if let Some(column) = value.get("Column") {
        if let Some(field) = field_from_body("column", column, value, aliases, None) {
            out.push(field);
        }
    }
    match value {
        Value::Object(map) => {
            for (key, child) in map {
                if key != "Column" {
                    collect_filter_fields(child, aliases, out);
                }
            }
        }
        Value::Array(items) => {
            for child in items {
                collect_filter_fields(child, aliases, out);
            }
        }
        _ => {}
    }
}

fn dedupe_fields(fields: &mut Vec<Value>) {
    let mut seen = HashSet::new();
    fields.retain(|field| {
        let key = field
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        seen.insert(key)
    });
}

fn projection_fields(config: &Value) -> Vec<Value> {
    let mut out = Vec::new();
    if let Some(projections) = config
        .pointer("/singleVisual/projections")
        .and_then(Value::as_object)
    {
        for (role, entries) in projections {
            if let Some(entries) = entries.as_array() {
                for entry in entries {
                    if let Some(query_ref) = entry.get("queryRef").and_then(Value::as_str) {
                        let mut field = parse_query_ref(query_ref);
                        field["role"] = json!(role);
                        out.push(field);
                    }
                }
            }
        }
    }
    out
}

fn parse_query_ref(query_ref: &str) -> Value {
    let mut aggregation = Value::Null;
    let mut inner = query_ref.trim();
    if let Some(open) = inner.find('(') {
        if inner.ends_with(')') {
            aggregation = json!(inner[..open].to_lowercase());
            inner = &inner[open + 1..inner.len() - 1];
        }
    }
    let mut parts = inner.rsplitn(2, '.');
    let property = parts.next().unwrap_or(inner).to_string();
    let entity = parts.next().map(str::to_string);
    json!({
        "name": query_ref,
        "query_ref": query_ref,
        "kind": if aggregation.is_null() { "column" } else { "aggregation" },
        "entity": entity,
        "property": property,
        "aggregation": aggregation,
    })
}

pub fn visual_fields(doc: &Value, page: Option<&str>, visual: &str) -> Result<Value, String> {
    let location = find_visual(doc, page, visual)?;
    let section = &sections(doc)?[location.page_index];
    let container = &section["visualContainers"][location.visual_index];
    let config = visual_config(container)?;
    let mut projections = projection_fields(&config);
    let (mut selects, filters) = match container.get("query") {
        Some(Value::String(text)) => serde_json::from_str::<Value>(text)
            .map(|query| parse_query_fields(&query))
            .unwrap_or_else(|_| (Vec::new(), Vec::new())),
        Some(value) => parse_query_fields(value),
        None => (Vec::new(), Vec::new()),
    };
    // Enrich projection refs with measure/column details from the query.
    let by_name: HashMap<String, Value> = selects
        .iter()
        .filter_map(|field| {
            field
                .get("name")
                .and_then(Value::as_str)
                .map(|name| (name.to_string(), field.clone()))
        })
        .collect();
    for projection in &mut projections {
        if let Some(name) = projection.get("name").and_then(Value::as_str) {
            if let Some(detail) = by_name.get(name) {
                projection["kind"] = detail.get("kind").cloned().unwrap_or(json!("column"));
                projection["aggregation"] =
                    detail.get("aggregation").cloned().unwrap_or(Value::Null);
            }
        }
    }
    let mut merged = projections.clone();
    merged.extend(selects.clone());
    merged.extend(filters.clone());
    dedupe_fields(&mut merged);
    Ok(json!({
        "page": page_name(section)?,
        "visual": config.get("name").cloned().unwrap_or(json!(visual)),
        "visual_type": config.pointer("/singleVisual/visualType").cloned().unwrap_or(Value::Null),
        "count": merged.len(),
        "fields": merged,
        "projections": projections,
        "select": std::mem::take(&mut selects),
        "filters": filters,
    }))
}

pub fn dependencies(doc: &Value) -> Result<Value, String> {
    let list = sections(doc)?;
    let mut pages = Vec::new();
    let mut field_usage: BTreeMap<String, (Value, HashSet<String>, usize)> = BTreeMap::new();
    let mut visual_count = 0usize;
    for section in list {
        let name = page_name(section).unwrap_or("");
        let display = page_display_name(section);
        let containers = section
            .get("visualContainers")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        visual_count += containers.len();
        pages.push(json!({
            "name": name,
            "display_name": display,
            "visual_count": containers.len(),
        }));
        for container in &containers {
            let config = match visual_config(container) {
                Ok(config) => config,
                Err(_) => continue,
            };
            let mut fields = projection_fields(&config);
            let (selects, filters) = match container.get("query") {
                Some(Value::String(text)) => serde_json::from_str::<Value>(text)
                    .map(|query| parse_query_fields(&query))
                    .unwrap_or_else(|_| (Vec::new(), Vec::new())),
                Some(value) => parse_query_fields(value),
                None => (Vec::new(), Vec::new()),
            };
            fields.extend(selects);
            fields.extend(filters);
            dedupe_fields(&mut fields);
            for field in fields {
                let key = field
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                if key.is_empty() {
                    continue;
                }
                let entry = field_usage
                    .entry(key)
                    .or_insert_with(|| (field.clone(), HashSet::new(), 0));
                entry.1.insert(display.clone());
                entry.2 += 1;
            }
        }
    }
    let field_usage: Vec<Value> = field_usage
        .into_values()
        .map(|(field, pages, count)| {
            json!({
                "field": field.get("name").cloned().unwrap_or(Value::Null),
                "kind": field.get("kind").cloned().unwrap_or(Value::Null),
                "entity": field.get("entity").cloned().unwrap_or(Value::Null),
                "property": field.get("property").cloned().unwrap_or(Value::Null),
                "aggregation": field.get("aggregation").cloned().unwrap_or(Value::Null),
                "used_by_visuals": count,
                "pages": pages.into_iter().collect::<Vec<_>>(),
            })
        })
        .collect();
    let bookmarks = bookmarks(doc)?;
    Ok(json!({
        "summary": {
            "pages": list.len(),
            "visuals": visual_count,
            "fields": field_usage.len(),
            "bookmarks": bookmarks.get("count").cloned().unwrap_or(json!(0)),
        },
        "pages": pages,
        "field_usage": field_usage,
        "bookmarks": bookmarks.get("bookmarks").cloned().unwrap_or(json!([])),
    }))
}

/* ------------------------------------------------------------------------- */
/* Filters                                                                    */
/* ------------------------------------------------------------------------- */

pub fn filters(doc: &Value, params: &GetReportFiltersParams) -> Result<Value, String> {
    let scope = params.scope.as_deref().unwrap_or("report");
    match scope {
        "report" => Ok(json!({
            "scope": "report",
            "filters": filters_of(doc)?,
            "count": filters_of(doc)?.as_array().map(Vec::len).unwrap_or(0),
        })),
        "page" => {
            let page = params
                .page
                .as_deref()
                .ok_or_else(|| "missing_page: scope=page requires page".to_string())?;
            let index = find_page_index(doc, page)?;
            let section = &sections(doc)?[index];
            let filters = page_filters(section)?;
            Ok(json!({
                "scope": "page",
                "page": page_name(section)?,
                "display_name": page_display_name(section),
                "filters": filters,
                "count": filters.as_array().map(Vec::len).unwrap_or(0),
            }))
        }
        "visual" => {
            let page = params
                .page
                .as_deref()
                .ok_or_else(|| "missing_page: scope=visual requires page".to_string())?;
            let visual = params
                .visual
                .as_deref()
                .ok_or_else(|| "missing_visual: scope=visual requires visual".to_string())?;
            let location = find_visual(doc, Some(page), visual)?;
            let section = &sections(doc)?[location.page_index];
            let container = &section["visualContainers"][location.visual_index];
            let filters = visual_filters(container)?;
            Ok(json!({
                "scope": "visual",
                "page": page_name(section)?,
                "display_name": page_display_name(section),
                "visual": visual_name(container).unwrap_or_else(|| visual.to_string()),
                "filters": filters,
                "count": filters.as_array().map(Vec::len).unwrap_or(0),
            }))
        }
        "all" => {
            let list = sections(doc)?;
            let mut pages = Vec::new();
            let mut visual_filter_count = 0usize;
            for (index, section) in list.iter().enumerate() {
                let page_filters = page_filters(section)?;
                if let Some(containers) = section.get("visualContainers").and_then(Value::as_array)
                {
                    for container in containers {
                        if visual_filters(container)
                            .map(|filters| {
                                filters.as_array().is_some_and(|items| !items.is_empty())
                            })
                            .unwrap_or(false)
                        {
                            visual_filter_count += 1;
                        }
                    }
                }
                pages.push(json!({
                    "name": page_name(section)?,
                    "display_name": page_display_name(section),
                    "index": index,
                    "filters": page_filters,
                    "count": page_filters.as_array().map(Vec::len).unwrap_or(0),
                }));
            }
            let report_filters = filters_of(doc)?;
            Ok(json!({
                "scope": "all",
                "report_filters": report_filters,
                "report_count": report_filters.as_array().map(Vec::len).unwrap_or(0),
                "pages": pages,
                "visuals_with_filters": visual_filter_count,
            }))
        }
        other => Err(format!(
            "invalid_scope: '{other}' is not report, page, visual, or all"
        )),
    }
}

pub fn update_filters(
    doc: &mut Value,
    params: &UpdateReportFiltersParams,
) -> Result<Value, String> {
    if !params.filters.is_array() {
        return Err("invalid_filters: expected a JSON array".into());
    }
    match params.scope.as_str() {
        "report" => {
            store_filters(doc, &params.filters)?;
            Ok(json!({
                "scope": "report",
                "count": params.filters.as_array().map(Vec::len).unwrap_or(0),
                "filters": params.filters,
            }))
        }
        "page" => {
            let page = params
                .page
                .as_deref()
                .ok_or_else(|| "missing_page: scope=page requires page".to_string())?;
            let index = find_page_index(doc, page)?;
            let section = &mut sections_mut(doc)?[index];
            store_filters(section, &params.filters)?;
            Ok(json!({
                "scope": "page",
                "page": page_name(section)?,
                "display_name": page_display_name(section),
                "count": params.filters.as_array().map(Vec::len).unwrap_or(0),
                "filters": params.filters,
            }))
        }
        "visual" => {
            let page = params
                .page
                .as_deref()
                .ok_or_else(|| "missing_page: scope=visual requires page".to_string())?;
            let visual = params
                .visual
                .as_deref()
                .ok_or_else(|| "missing_visual: scope=visual requires visual".to_string())?;
            let location = find_visual(doc, Some(page), visual)?;
            let section = &mut sections_mut(doc)?[location.page_index];
            let page_label = page_name(section)?.to_string();
            let display_label = page_display_name(section);
            let container = &mut section["visualContainers"][location.visual_index];
            store_filters(container, &params.filters)?;
            Ok(json!({
                "scope": "visual",
                "page": page_label,
                "display_name": display_label,
                "visual": visual_name(container).unwrap_or_else(|| visual.to_string()),
                "count": params.filters.as_array().map(Vec::len).unwrap_or(0),
                "filters": params.filters,
            }))
        }
        other => Err(format!(
            "invalid_scope: '{other}' is not report, page, or visual"
        )),
    }
}

/* ------------------------------------------------------------------------- */
/* Theme                                                                      */
/* ------------------------------------------------------------------------- */

pub fn theme_info(doc: &Value, available: &[Value]) -> Result<Value, String> {
    let config = report_config(doc)?;
    let collection = config
        .get("themeCollection")
        .cloned()
        .unwrap_or_else(|| json!({}));
    Ok(json!({
        "active": doc.get("theme").cloned().unwrap_or(Value::Null),
        "base_theme": collection.get("baseTheme").cloned().unwrap_or(Value::Null),
        "custom_theme": collection.get("customTheme").cloned().unwrap_or(Value::Null),
        "theme_collection": collection,
        "available": available,
    }))
}

pub fn set_theme(doc: &mut Value, theme: &str, available: &[Value]) -> Result<Value, String> {
    let available_names: Vec<&str> = available
        .iter()
        .filter_map(|entry| entry.get("name").and_then(Value::as_str))
        .collect();
    if !available_names.contains(&theme) {
        return Err(format!(
            "theme_not_found: '{}' is not available; choose one of: {}",
            theme,
            if available_names.is_empty() {
                "none".to_string()
            } else {
                available_names.join(", ")
            }
        ));
    }
    let mut config = report_config(doc)?;
    let version = config
        .pointer("/themeCollection/customTheme/version")
        .cloned()
        .or_else(|| config.get("version").cloned())
        .unwrap_or_else(|| json!("3.18"));
    config["themeCollection"]["customTheme"] =
        json!({"name": theme, "version": version, "type": 2});
    set_report_config(doc, &config)?;
    doc["theme"] = json!(theme);
    theme_info(doc, available).map(|mut info| {
        info["changed"] = json!(true);
        info
    })
}

/* ------------------------------------------------------------------------- */
/* Bookmarks                                                                  */
/* ------------------------------------------------------------------------- */

pub fn bookmarks(doc: &Value) -> Result<Value, String> {
    let config = report_config(doc)?;
    let list = config
        .get("bookmarks")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let list_sections = sections(doc)?;
    let page_names: HashMap<String, String> = list_sections
        .iter()
        .filter_map(|section| {
            Some((
                page_name(section).ok()?.to_string(),
                page_display_name(section),
            ))
        })
        .collect();
    let mut flat = Vec::new();
    fn walk(
        entries: &[Value],
        parent: Option<&str>,
        depth: usize,
        page_names: &HashMap<String, String>,
        out: &mut Vec<Value>,
    ) {
        for entry in entries {
            let name = entry.get("name").and_then(Value::as_str).unwrap_or("");
            let display_name = entry
                .get("displayName")
                .and_then(Value::as_str)
                .unwrap_or(name);
            let active = entry
                .pointer("/explorationState/activeSection")
                .and_then(Value::as_str);
            let mut hidden = Vec::new();
            let mut overrides = 0usize;
            if let Some(section_map) = entry
                .pointer("/explorationState/sections")
                .and_then(Value::as_object)
            {
                for section in section_map.values() {
                    if let Some(containers) =
                        section.get("visualContainers").and_then(Value::as_object)
                    {
                        for (visual, state) in containers {
                            overrides += 1;
                            if state
                                .pointer("/singleVisual/display/mode")
                                .and_then(Value::as_str)
                                == Some("hidden")
                            {
                                hidden.push(visual.clone());
                            }
                        }
                    }
                }
            }
            out.push(json!({
                "name": name,
                "display_name": display_name,
                "parent": parent,
                "depth": depth,
                "children": entry.get("children").and_then(Value::as_array).map(Vec::len).unwrap_or(0),
                "active_section": active,
                "active_page": active.and_then(|section| page_names.get(section).map(String::as_str)),
                "hidden_visuals": hidden,
                "visual_overrides": overrides,
                "has_filters": entry.pointer("/explorationState/filters").is_some(),
            }));
            if let Some(children) = entry.get("children").and_then(Value::as_array) {
                walk(children, Some(name), depth + 1, page_names, out);
            }
        }
    }
    walk(&list, None, 0, &page_names, &mut flat);
    Ok(json!({"count": flat.len(), "bookmarks": flat}))
}

/* ------------------------------------------------------------------------- */
/* Tests                                                                      */
/* ------------------------------------------------------------------------- */

#[cfg(test)]
mod tests {
    use super::*;

    fn visual1_config_json() -> String {
        serde_json::to_string(&json!({
            "name": "visual1",
            "layouts": [{"position": {"x": 10.0, "y": 20.0, "z": 1, "width": 400.0, "height": 300.0}}],
            "singleVisual": {
                "visualType": "barChart",
                "projections": {"Values": [{"queryRef": "Sum(Sales.Amount)"}]},
                "vcObjects": {"title": [{"properties": {"text": {"expr": {"Literal": {"Value": "'Revenue'"}}}}}]}
            }
        }))
        .unwrap()
    }

    fn visual1_query_json() -> String {
        serde_json::to_string(&json!({
            "Commands": [{"SemanticQueryDataShapeCommand": {"Query": {
                "Version": 2,
                "From": [{"Name": "s", "Entity": "Sales"}],
                "Select": [{"Aggregation": {"Expression": {"Column": {"Expression": {"SourceRef": {"Source": "s"}}, "Property": "Amount"}}, "Function": 0}, "Name": "Sum(Sales.Amount)"}],
                "Where": [{"Condition": {"In": {"Expressions": [{"Column": {"Expression": {"SourceRef": {"Source": "s"}}, "Property": "Country"}}], "Values": [["Germany"]]}}}]
            }}}]
        }))
        .unwrap()
    }

    fn visual2_config_json() -> String {
        serde_json::to_string(&json!({
            "name": "visual2",
            "layouts": [{"position": {"x": 500.0, "y": 20.0, "z": 2, "width": 300.0, "height": 200.0}}],
            "singleVisual": {"visualType": "card", "projections": {"Values": [{"queryRef": "Sum(Sales.Quantity)"}]}}
        }))
        .unwrap()
    }

    fn visual2_query_json() -> String {
        serde_json::to_string(&json!({
            "Commands": [{"SemanticQueryDataShapeCommand": {"Query": {
                "Version": 2,
                "From": [{"Name": "s", "Entity": "Sales"}],
                "Select": [{"Aggregation": {"Expression": {"Column": {"Expression": {"SourceRef": {"Source": "s"}}, "Property": "Quantity"}}, "Function": 0}, "Name": "Sum(Sales.Quantity)"}]
            }}}]
        }))
        .unwrap()
    }

    fn report_config_json() -> String {
        serde_json::to_string(&json!({
            "version": "3.18",
            "themeCollection": {
                "baseTheme": {"name": "CY17SU12", "version": "3.18", "type": 2},
                "customTheme": {"name": "Electric", "version": "3.18", "type": 2}
            },
            "activeSectionIndex": 0,
            "bookmarks": [
                {
                    "name": "BookmarkGroup",
                    "displayName": "Group",
                    "children": [{
                        "name": "Bookmark1",
                        "displayName": "Overview home",
                        "explorationState": {
                            "version": "1.0",
                            "activeSection": "ReportSection1",
                            "sections": {
                                "ReportSection1": {
                                    "visualContainers": {
                                        "visual2": {"singleVisual": {"display": {"mode": "hidden"}}}
                                    }
                                }
                            }
                        }
                    }]
                }
            ]
        }))
        .unwrap()
    }

    fn layout() -> Value {
        json!({
            "id": 0,
            "theme": "Electric",
            "filters": "[]",
            "sections": [
                {
                    "name": "ReportSection1",
                    "displayName": "Overview",
                    "ordinal": 0,
                    "width": 1280,
                    "height": 720,
                    "filters": "[]",
                    "visualContainers": [
                        {
                            "x": 10.0, "y": 20.0, "z": 1, "width": 400.0, "height": 300.0,
                            "config": visual1_config_json(),
                            "query": visual1_query_json(),
                            "filters": "[]"
                        },
                        {
                            "x": 500.0, "y": 20.0, "z": 2, "width": 300.0, "height": 200.0,
                            "config": visual2_config_json(),
                            "query": visual2_query_json(),
                            "filters": "[]"
                        }
                    ],
                    "config": "{\"background\":[]}"
                },
                {
                    "name": "ReportSection2",
                    "displayName": "Details",
                    "ordinal": 1,
                    "width": 1280,
                    "height": 720,
                    "isHidden": false,
                    "filters": "[{\"name\":\"PageFilter\"}]",
                    "visualContainers": [],
                    "config": "{}"
                }
            ],
            "config": report_config_json()
        })
    }

    #[test]
    fn lists_pages_and_visuals() {
        let doc = layout();
        let pages = list_pages(&doc).unwrap();
        assert_eq!(pages["count"], 2);
        assert_eq!(pages["pages"][0]["name"], "ReportSection1");
        assert_eq!(pages["pages"][0]["visual_count"], 2);
        assert_eq!(pages["pages"][1]["filter_count"], 1);

        let overview = get_page(&doc, "Overview").unwrap();
        assert_eq!(overview["visuals"][0]["type"], "barChart");
        assert_eq!(overview["visuals"][0]["title"], "Revenue");

        let visuals = list_visuals(&doc, None).unwrap();
        assert_eq!(visuals["count"], 2);
        assert_eq!(visuals["visuals"][0]["name"], "visual1");
    }

    #[test]
    fn renames_reorders_duplicates_and_deletes_pages() {
        let mut doc = layout();
        rename_page(&mut doc, "ReportSection1", "Home").unwrap();
        assert_eq!(
            list_pages(&doc).unwrap()["pages"][0]["display_name"],
            "Home"
        );

        reorder_pages(
            &mut doc,
            &["Details".to_string(), "ReportSection1".to_string()],
        )
        .unwrap();
        let pages = list_pages(&doc).unwrap();
        assert_eq!(pages["pages"][0]["display_name"], "Details");
        assert_eq!(pages["pages"][0]["ordinal"], 0);
        assert_eq!(pages["pages"][1]["display_name"], "Home");

        let duplicated = duplicate_page(&mut doc, "Home", None).unwrap();
        assert_eq!(duplicated["display_name"], "Home (copy)");
        assert_eq!(duplicated["index"], 2);
        assert_eq!(sections(&doc).unwrap()[2]["displayName"], "Home (copy)");
        assert_ne!(sections(&doc).unwrap()[2]["name"], "ReportSection1");

        let deleted = delete_page(&mut doc, "Home (copy)").unwrap();
        assert_eq!(deleted["remaining_pages"], 2);
        assert_eq!(sections(&doc).unwrap().len(), 2);
    }

    #[test]
    fn moves_resizes_titles_and_merges_properties() {
        let mut doc = layout();
        let moved = set_position(&mut doc, None, "visual1", 15.5, 25.5).unwrap();
        assert_eq!(moved["position"]["x"], 15.5);
        assert_eq!(moved["position"]["y"], 25.5);
        let config = visual_config(&sections(&doc).unwrap()[0]["visualContainers"][0]).unwrap();
        assert_eq!(config["layouts"][0]["position"]["x"], 15.5);

        resize(&mut doc, Some("Overview"), "visual1", 500.0, 350.0).unwrap();
        let position = get_position(&doc, Some("Overview"), "visual1").unwrap();
        assert_eq!(position["position"]["width"], 500.0);
        assert_eq!(position["config_position"]["height"], 350.0);

        update_title(&mut doc, None, "visual1", "Revenue O'Brien", None).unwrap();
        let info = get_visual(&doc, None, "visual1").unwrap();
        assert_eq!(info["title"], "Revenue O'Brien");
        let raw = info["config"]["singleVisual"]["vcObjects"]["title"][0]["properties"]["text"]
            ["expr"]["Literal"]["Value"]
            .as_str()
            .unwrap();
        assert_eq!(raw, "'Revenue O''Brien'");

        update_properties(
            &mut doc,
            None,
            "visual1",
            &json!({"objects": {"labels": [{"properties": {"show": {"expr": {"Literal": {"Value": "true"}}}}}]}}),
            Some("/singleVisual"),
        )
        .unwrap();
        let info = get_visual(&doc, None, "visual1").unwrap();
        assert!(info["config"]["singleVisual"]["objects"]["labels"].is_array());
        assert!(
            update_properties(&mut doc, None, "visual1", &json!({"x": 1}), Some("/name")).is_err()
        );
    }

    #[test]
    fn reads_and_updates_filters_at_each_scope() {
        let mut doc = layout();
        let report = filters(
            &doc,
            &GetReportFiltersParams {
                session_id: "s".into(),
                scope: None,
                page: None,
                visual: None,
            },
        )
        .unwrap();
        assert_eq!(report["count"], 0);

        let page = filters(
            &doc,
            &GetReportFiltersParams {
                session_id: "s".into(),
                scope: Some("page".into()),
                page: Some("Details".into()),
                visual: None,
            },
        )
        .unwrap();
        assert_eq!(page["count"], 1);

        update_filters(
            &mut doc,
            &UpdateReportFiltersParams {
                session_id: "s".into(),
                scope: "page".into(),
                filters: json!([{"name": "New"}]),
                page: Some("Overview".into()),
                visual: None,
                dry_run: None,
            },
        )
        .unwrap();
        let page = filters(
            &doc,
            &GetReportFiltersParams {
                session_id: "s".into(),
                scope: Some("page".into()),
                page: Some("Overview".into()),
                visual: None,
            },
        )
        .unwrap();
        assert_eq!(page["count"], 1);
        assert_eq!(page["filters"][0]["name"], "New");
    }

    #[test]
    fn reads_fields_and_dependencies() {
        let doc = layout();
        let fields = visual_fields(&doc, None, "visual1").unwrap();
        assert_eq!(fields["count"], 2);
        assert_eq!(fields["select"][0]["entity"], "Sales");
        assert_eq!(fields["select"][0]["property"], "Amount");
        assert_eq!(fields["select"][0]["aggregation"], "sum");
        assert_eq!(fields["filters"][0]["property"], "Country");

        let deps = dependencies(&doc).unwrap();
        assert_eq!(deps["summary"]["pages"], 2);
        assert_eq!(deps["summary"]["visuals"], 2);
        assert!(deps["field_usage"]
            .as_array()
            .unwrap()
            .iter()
            .any(|field| field["field"] == "Sum(Sales.Amount)"));
    }

    #[test]
    fn reads_theme_and_bookmarks() {
        let doc = layout();
        let themes =
            json!([{"name": "Electric", "path": "BuiltInThemes/Electric.json", "kind": "builtin"}]);
        let info = theme_info(&doc, themes.as_array().unwrap()).unwrap();
        assert_eq!(info["active"], "Electric");
        assert_eq!(info["custom_theme"]["name"], "Electric");

        let mut doc = layout();
        set_theme(&mut doc, "Electric", themes.as_array().unwrap()).unwrap();
        assert!(set_theme(&mut doc, "Missing", themes.as_array().unwrap()).is_err());

        let bookmarks = bookmarks(&doc).unwrap();
        assert_eq!(bookmarks["count"], 2);
        assert_eq!(bookmarks["bookmarks"][1]["active_page"], "Overview");
        assert_eq!(bookmarks["bookmarks"][1]["hidden_visuals"][0], "visual2");
    }

    #[test]
    fn layout_encoding_round_trips_utf16le() {
        let text = "{\"sections\":[]}";
        let bytes = encode_layout(text);
        assert_eq!(&bytes[..2], &[b'{', 0]);
        assert_eq!(decode_layout(&bytes).unwrap(), text);
        let utf8 = text.as_bytes();
        assert_eq!(decode_layout(utf8).unwrap(), text);
        let raw = parse_layout(&encode_layout(&layout().to_string())).unwrap();
        assert_eq!(list_pages(&raw).unwrap()["count"], 2);
    }

    #[test]
    fn rejects_unknown_pages_and_duplicate_names() {
        let mut doc = layout();
        assert!(get_page(&doc, "Missing").is_err());
        assert!(rename_page(&mut doc, "Overview", "Details").is_err());
        assert!(delete_page(&mut doc, "Overview").is_ok());
        assert!(delete_page(&mut doc, "Details").is_err());
        assert!(delete_page(&mut doc, "Overview").is_err());
        assert!(reorder_pages(&mut doc, &["Overview".to_string()]).is_err());
    }
}
