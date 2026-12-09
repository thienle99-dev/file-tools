//! Report, page and visual filters plus interactions.

use super::*;
use serde_json::{json, Value};
use std::collections::HashSet;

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

pub fn add_report_filter(doc: &mut Value, filter: &Value) -> Result<Value, String> {
    if !filter.is_object() {
        return Err("invalid_filter: expected a JSON object".into());
    }
    let mut filters = filters_of(doc)?
        .as_array()
        .cloned()
        .ok_or_else(|| "invalid_filters: report filters must be an array".to_string())?;
    filters.push(filter.clone());
    let result = Value::Array(filters);
    store_filters(doc, &result)?;
    Ok(
        json!({"scope": "report", "count": result.as_array().map(Vec::len).unwrap_or(0), "filters": result}),
    )
}

pub fn remove_report_filter(
    doc: &mut Value,
    filter_name: Option<&str>,
    index: Option<usize>,
) -> Result<Value, String> {
    if filter_name.is_some() == index.is_some() {
        return Err("invalid_filter_selector: provide exactly one of filter_name or index".into());
    }
    let mut filters = filters_of(doc)?
        .as_array()
        .cloned()
        .ok_or_else(|| "invalid_filters: report filters must be an array".to_string())?;
    let target_index = if let Some(index) = index {
        if index >= filters.len() {
            return Err(format!("filter_not_found: index {index} is out of range"));
        }
        index
    } else {
        let name = filter_name.expect("validated selector");
        filters
            .iter()
            .position(|filter| {
                filter
                    .get("name")
                    .or_else(|| filter.get("Name"))
                    .and_then(Value::as_str)
                    == Some(name)
            })
            .ok_or_else(|| format!("filter_not_found: no report filter named '{name}'"))?
    };
    let removed = filters.remove(target_index);
    let result = Value::Array(filters);
    store_filters(doc, &result)?;
    Ok(
        json!({"scope": "report", "removed": removed, "count": result.as_array().map(Vec::len).unwrap_or(0)}),
    )
}

pub fn clear_filters(
    doc: &mut Value,
    scope: &str,
    page: Option<&str>,
    visual: Option<&str>,
) -> Result<Value, String> {
    match scope {
        "report" => {
            let removed = filters_of(doc)?.as_array().map(Vec::len).unwrap_or(0);
            store_filters(doc, &json!([]))?;
            Ok(json!({"scope": scope, "cleared": removed}))
        }
        "page" => {
            let page = page.ok_or_else(|| "missing_page: scope=page requires page".to_string())?;
            let index = find_page_index(doc, page)?;
            let section = &mut sections_mut(doc)?[index];
            let removed = page_filters(section)?.as_array().map(Vec::len).unwrap_or(0);
            store_filters(section, &json!([]))?;
            Ok(json!({"scope": scope, "page": page_name(section)?, "cleared": removed}))
        }
        "visual" => {
            let page =
                page.ok_or_else(|| "missing_page: scope=visual requires page".to_string())?;
            let visual =
                visual.ok_or_else(|| "missing_visual: scope=visual requires visual".to_string())?;
            let location = find_visual(doc, Some(page), visual)?;
            let section = &mut sections_mut(doc)?[location.page_index];
            let page_name = page_name(section)?.to_string();
            let container = &mut section["visualContainers"][location.visual_index];
            let removed = visual_filters(container)?
                .as_array()
                .map(Vec::len)
                .unwrap_or(0);
            store_filters(container, &json!([]))?;
            Ok(
                json!({"scope": scope, "page": page_name, "visual": visual_name(container).unwrap_or_else(|| visual.to_string()), "cleared": removed}),
            )
        }
        "all" => {
            let mut cleared = json!({"report": 0usize, "pages": 0usize, "visuals": 0usize});
            let report_count = filters_of(doc)?.as_array().map(Vec::len).unwrap_or(0);
            store_filters(doc, &json!([]))?;
            cleared["report"] = json!(report_count);
            for section in sections_mut(doc)? {
                let page_count = page_filters(section)?.as_array().map(Vec::len).unwrap_or(0);
                store_filters(section, &json!([]))?;
                cleared["pages"] =
                    json!(cleared["pages"].as_u64().unwrap_or(0) + page_count as u64);
                if let Some(containers) = section
                    .get_mut("visualContainers")
                    .and_then(Value::as_array_mut)
                {
                    for container in containers {
                        let count = visual_filters(container)?
                            .as_array()
                            .map(Vec::len)
                            .unwrap_or(0);
                        store_filters(container, &json!([]))?;
                        cleared["visuals"] =
                            json!(cleared["visuals"].as_u64().unwrap_or(0) + count as u64);
                    }
                }
            }
            Ok(json!({"scope": scope, "cleared": cleared}))
        }
        other => Err(format!(
            "invalid_scope: '{other}' is not report, page, visual, or all"
        )),
    }
}

pub fn get_visual_interactions(doc: &Value, page: &str) -> Result<Value, String> {
    let index = find_page_index(doc, page)?;
    let section = &sections(doc)?[index];
    let config = section_config(section)?;
    let interactions = page_interactions(&config)?.to_vec();
    Ok(
        json!({"page": page_name(section)?, "uses_default_behavior": interactions.is_empty(), "interactions": interactions}),
    )
}

pub fn set_visual_interactions(
    doc: &mut Value,
    page: &str,
    interactions: &Value,
) -> Result<Value, String> {
    let entries = interactions
        .as_array()
        .ok_or_else(|| "invalid_visual_interactions: interactions must be an array".to_string())?;
    let page_index = find_page_index(doc, page)?;
    let section_view = &sections(doc)?[page_index];
    let mut seen = HashSet::new();
    for entry in entries {
        let source = entry
            .get("source")
            .and_then(Value::as_str)
            .ok_or_else(|| "invalid_visual_interactions: each entry requires source".to_string())?;
        let target = entry
            .get("target")
            .and_then(Value::as_str)
            .ok_or_else(|| "invalid_visual_interactions: each entry requires target".to_string())?;
        let kind = entry
            .get("type")
            .and_then(Value::as_str)
            .ok_or_else(|| "invalid_visual_interactions: each entry requires type".to_string())?;
        if !matches!(
            kind,
            "Default" | "DataFilter" | "HighlightFilter" | "NoFilter"
        ) {
            return Err(format!(
                "invalid_interaction_type: unsupported type '{kind}'"
            ));
        }
        let _ = get_visual(doc, Some(page), source)?;
        let _ = get_visual(doc, Some(page), target)?;
        if !seen.insert((source.to_string(), target.to_string())) {
            return Err(format!(
                "duplicate_visual_interaction: {source} -> {target}"
            ));
        }
    }
    let mut config = section_config(section_view)?;
    config["visualInteractions"] = interactions.clone();
    let section = &mut sections_mut(doc)?[page_index];
    let page_name = page_name(section)?.to_string();
    set_section_config(section, &config)?;
    Ok(json!({"page": page_name, "count": entries.len(), "interactions": interactions}))
}

pub fn get_slicer_sync(doc: &Value, page: &str, visual: &str) -> Result<Value, String> {
    let info = get_visual(doc, Some(page), visual)?;
    let visual_type = info["type"].as_str().unwrap_or("");
    if !visual_type.to_ascii_lowercase().contains("slicer") {
        return Err("not_a_slicer: visual type is not a slicer".into());
    }
    let group = info["config"]
        .pointer("/singleVisual/syncGroup")
        .cloned()
        .unwrap_or(Value::Null);
    Ok(
        json!({"page": info["page"], "visual": info["name"], "sync_group": group, "visible": info["visible"]}),
    )
}

pub fn set_slicer_sync(doc: &mut Value, params: &SetSlicerSyncParams) -> Result<Value, String> {
    let group_name = params.group_name.trim();
    if group_name.is_empty() {
        return Err("invalid_sync_group: group_name cannot be empty".into());
    }
    if params.slicers.len() < 2 {
        return Err("invalid_sync_group: provide at least two slicer visuals".into());
    }
    let mut seen = HashSet::new();
    let mut locations = Vec::with_capacity(params.slicers.len());
    for target in &params.slicers {
        let info = get_visual(doc, Some(&target.page), &target.visual)?;
        if !info["type"]
            .as_str()
            .unwrap_or("")
            .to_ascii_lowercase()
            .contains("slicer")
        {
            return Err(format!(
                "not_a_slicer: '{}' on '{}' is not a slicer",
                target.visual, target.page
            ));
        }
        let key = (
            info["page"].as_str().unwrap_or("").to_string(),
            info["name"].as_str().unwrap_or("").to_string(),
        );
        if !seen.insert(key) {
            return Err("duplicate_slicer: a slicer appears more than once".into());
        }
        let location = find_visual(doc, Some(&target.page), &target.visual)?;
        locations.push((location, target));
    }
    for (location, target) in &locations {
        let section = &mut sections_mut(doc)?[location.page_index];
        let container = &mut section["visualContainers"][location.visual_index];
        {
            let config = ensure_visual_config(container)?;
            let single = config
                .get_mut("singleVisual")
                .and_then(Value::as_object_mut)
                .ok_or_else(|| {
                    "invalid_visual_config: singleVisual must be an object".to_string()
                })?;
            single.insert(
                "syncGroup".into(),
                json!({
                    "groupName": group_name,
                    "fieldChanges": params.field_changes.unwrap_or(true),
                    "filterChanges": params.filter_changes.unwrap_or(true),
                }),
            );
        }
        if let Some(visible) = target.visible {
            container["isHidden"] = json!(!visible);
        }
        store_visual_config(container)?;
    }
    Ok(
        json!({"group_name": group_name, "slicer_count": locations.len(), "field_changes": params.field_changes.unwrap_or(true), "filter_changes": params.filter_changes.unwrap_or(true)}),
    )
}

pub fn set_drillthrough_fields(
    doc: &mut Value,
    page: &str,
    fields: &Value,
    pod: &Value,
) -> Result<Value, String> {
    let fields = fields
        .as_array()
        .ok_or_else(|| "invalid_drillthrough_fields: fields must be an array".to_string())?;
    if fields.is_empty() {
        return Err("invalid_drillthrough_fields: provide at least one field filter".into());
    }
    let page_index = find_page_index(doc, page)?;
    let page_id = page_name(&sections(doc)?[page_index])?.to_string();
    if !pod.is_object() || pod.get("boundSection").and_then(Value::as_str) != Some(page_id.as_str())
    {
        return Err("invalid_drillthrough_pod: expected an object with boundSection matching the target page".into());
    }
    if pod.get("type").and_then(Value::as_str) != Some("Drillthrough") {
        return Err("invalid_drillthrough_pod: type must be Drillthrough".into());
    }
    if !pod
        .get("parameters")
        .and_then(Value::as_array)
        .is_some_and(|items| !items.is_empty())
    {
        return Err("invalid_drillthrough_pod: parameters must be a non-empty array".into());
    }
    let filter_names: HashSet<&str> = fields
        .iter()
        .filter_map(|field| field.get("name").and_then(Value::as_str))
        .collect();
    if filter_names.len() != fields.len() {
        return Err("invalid_drillthrough_fields: each field filter needs a unique name".into());
    }
    if fields
        .iter()
        .any(|field| field.get("howCreated").and_then(Value::as_str) != Some("Drillthrough"))
    {
        return Err(
            "invalid_drillthrough_fields: each filter must declare howCreated=Drillthrough".into(),
        );
    }
    for parameter in pod["parameters"].as_array().expect("validated parameters") {
        let bound = parameter
            .get("boundFilter")
            .and_then(Value::as_str)
            .ok_or_else(|| {
                "invalid_drillthrough_pod: each parameter requires boundFilter".to_string()
            })?;
        if !filter_names.contains(bound)
            || !parameter.get("fieldExpr").is_some_and(Value::is_object)
        {
            return Err(format!(
                "invalid_drillthrough_pod: parameter '{bound}' must reference a supplied field and include fieldExpr"
            ));
        }
    }
    let section = &mut sections_mut(doc)?[page_index];
    store_filters(section, &Value::Array(fields.clone()))?;
    let pods = doc
        .as_object_mut()
        .ok_or_else(|| "invalid_layout: expected an object".to_string())?
        .entry("pods")
        .or_insert_with(|| json!([]));
    let pods = pods
        .as_array_mut()
        .ok_or_else(|| "invalid_drillthrough_schema: report pods must be an array".to_string())?;
    if let Some(existing) = pods.iter_mut().find(|candidate| {
        candidate.get("name") == pod.get("name")
            && candidate.get("boundSection").and_then(Value::as_str) == Some(page_id.as_str())
    }) {
        *existing = pod.clone();
    } else {
        pods.push(pod.clone());
    }
    Ok(json!({"page": page_id, "field_count": fields.len(), "pod": pod}))
}
