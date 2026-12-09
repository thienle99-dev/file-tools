//! Report theme and bookmarks.

use super::*;
use serde_json::{json, Value};
use std::collections::HashMap;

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
