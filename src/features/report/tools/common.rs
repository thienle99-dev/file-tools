//! Shared Report/Layout access for the report tool groups.
//!
//! Reads are always safe; mutations default to `dry_run=true` and only touch
//! the in-memory package when the caller opts in with `dry_run=false`.
//! touch the in-memory package when the caller opts in with `dry_run=false`.

use super::*;
use crate::features::pbix::PbixManager;
use crate::features::report::*;
use serde_json::{json, Value};

/// Match the PBIX component read guard; report layouts grow with the report.
const MAX_LAYOUT_BYTES: u64 = 16 * 1024 * 1024;
pub(super) const MAX_THEME_BYTES: u64 = 1024 * 1024;
const MAX_THEMES: usize = 200;

fn layout_bytes(pbix: &PbixManager, session_id: &str) -> Result<Vec<u8>, String> {
    pbix.read_component_bytes(session_id, LAYOUT_COMPONENT, MAX_LAYOUT_BYTES)
        .map_err(|error| {
            let pbir = error.starts_with("component_not_found")
                && pbix
                    .components(session_id)
                    .map(|components| {
                        components
                            .iter()
                            .any(|name| name == "Report/definition/report.json")
                    })
                    .unwrap_or(false);
            if pbir {
                "unsupported_report_format: this PBIX uses the PBIR report format (Report/definition) and has no legacy Report/Layout component".into()
            } else {
                error
            }
        })
}

pub(super) fn layout_doc(pbix: &PbixManager, session_id: &str) -> Result<Value, String> {
    parse_layout(&layout_bytes(pbix, session_id)?)
}

/// Read, apply, and optionally persist a layout mutation. The dry-run path
/// evaluates the mutation on a private copy so validation errors are identical.
pub(super) fn mutate_report<T: Serialize>(
    pbix: &PbixManager,
    session_id: &str,
    dry_run: Option<bool>,
    mutate: impl FnOnce(&mut Value) -> Result<T, String>,
) -> Result<Value, String> {
    if dry_run.unwrap_or(true) {
        let mut doc = layout_doc(pbix, session_id)?;
        let result = mutate(&mut doc)?;
        return Ok(json!({"dry_run": true, "applied": false, "result": result}));
    }
    pbix.update_component(session_id, LAYOUT_COMPONENT, MAX_LAYOUT_BYTES, |bytes| {
        let mut doc = parse_layout(bytes)?;
        let result = mutate(&mut doc)?;
        let bytes = serialize_layout(&doc)?;
        Ok((
            bytes,
            json!({"dry_run": false, "applied": true, "result": result}),
        ))
    })
}

pub(super) fn available_themes(pbix: &PbixManager, session_id: &str) -> Result<Vec<Value>, String> {
    let mut themes = Vec::new();
    for name in pbix.components(session_id)? {
        if themes.len() >= MAX_THEMES {
            break;
        }
        let lower = name.to_ascii_lowercase();
        if !lower.ends_with(".json") || !lower.contains("staticresources") {
            continue;
        }
        let Ok(bytes) = pbix.read_component_bytes(session_id, &name, MAX_THEME_BYTES) else {
            continue;
        };
        let parsed = serde_json::from_slice::<Value>(&bytes).ok();
        let path_hint = lower.contains("themes/");
        let looks_like_theme = parsed.as_ref().is_some_and(|value| {
            [
                "dataColors",
                "visualStyles",
                "textClasses",
                "background",
                "foreground",
                "tableAccent",
            ]
            .iter()
            .any(|key| value.get(*key).is_some())
        });
        if !path_hint && !looks_like_theme {
            continue;
        }
        let theme_name = parsed
            .as_ref()
            .and_then(|value| value.get("name"))
            .and_then(Value::as_str)
            .map(str::to_string)
            .or_else(|| {
                name.rsplit('/')
                    .next()
                    .and_then(|file| file.strip_suffix(".json"))
                    .map(str::to_string)
            });
        let Some(theme_name) = theme_name else {
            continue;
        };
        let kind = if lower.contains("builtinthemes/") {
            "builtin"
        } else if lower.contains("basethemes/") {
            "base"
        } else {
            "custom"
        };
        themes.push(json!({"name": theme_name, "path": name, "kind": kind}));
    }
    themes.sort_by(|a, b| {
        a["name"]
            .as_str()
            .unwrap_or("")
            .cmp(b["name"].as_str().unwrap_or(""))
    });
    themes.dedup_by(|a, b| a["name"] == b["name"]);
    Ok(themes)
}
