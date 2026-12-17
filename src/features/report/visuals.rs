//! Visual read, create, delete, copy and type operations, plus fields and sort.

use super::*;
use serde_json::{json, Value};
use std::collections::HashSet;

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
        "visible": !container.get("isHidden").and_then(Value::as_bool).unwrap_or(false),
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

pub(crate) fn visual_name_exists(doc: &Value, name: &str) -> bool {
    sections(doc).ok().is_some_and(|pages| {
        pages.iter().any(|page| {
            page.get("visualContainers")
                .and_then(Value::as_array)
                .is_some_and(|items| {
                    items
                        .iter()
                        .any(|item| visual_name(item).as_deref() == Some(name))
                })
        })
    })
}

pub(crate) fn generated_visual_name(doc: &Value) -> String {
    loop {
        let name = format!("{}", uuid::Uuid::new_v4().simple());
        if !visual_name_exists(doc, &name) {
            return name;
        }
    }
}

pub(crate) fn set_container_visual_name(container: &mut Value, name: &str) -> Result<(), String> {
    let config = ensure_visual_config(container)?;
    config.insert("name".into(), json!(name));
    store_visual_config(container)
}

pub(crate) fn page_containers_mut(page: &mut Value) -> Result<&mut Vec<Value>, String> {
    let containers = page
        .as_object_mut()
        .ok_or_else(|| "invalid_page: page must be an object".to_string())?
        .entry("visualContainers")
        .or_insert_with(|| json!([]));
    containers
        .as_array_mut()
        .ok_or_else(|| "invalid_visual_containers: expected an array".to_string())
}

pub(crate) fn normalized_visual_name(
    doc: &Value,
    requested: Option<&str>,
    fallback: &str,
) -> Result<String, String> {
    let name = requested.unwrap_or(fallback).trim();
    if name.is_empty() {
        return Err("invalid_visual_name: name cannot be empty".into());
    }
    if visual_name_exists(doc, name) {
        return Err(format!("duplicate_visual_name: '{name}' already exists"));
    }
    Ok(name.to_string())
}

/// Add a complete legacy visual-container template to a page. The config must
/// contain a `singleVisual` object; data/query references are preserved as-is.
pub fn create_visual(
    doc: &mut Value,
    page: &str,
    template: &Value,
    name: Option<&str>,
    x: Option<f64>,
    y: Option<f64>,
) -> Result<Value, String> {
    let mut existing_names: HashSet<String> = sections(doc)?
        .iter()
        .flat_map(|section| {
            section
                .get("visualContainers")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(visual_name)
        })
        .collect();
    create_visual_with_names(doc, page, template, name, x, y, &mut existing_names)
}

pub(crate) fn create_visual_with_names(
    doc: &mut Value,
    page: &str,
    template: &Value,
    name: Option<&str>,
    x: Option<f64>,
    y: Option<f64>,
    existing_names: &mut HashSet<String>,
) -> Result<Value, String> {
    if !template.is_object() {
        return Err("invalid_visual_template: expected a visual-container object".into());
    }
    let mut container = template.clone();
    let config = visual_config(&container)?;
    if !config.get("singleVisual").is_some_and(Value::is_object) {
        return Err("invalid_visual_template: config.singleVisual must be an object".into());
    }
    let page_index = find_page_index(doc, page)?;
    let fallback = loop {
        let candidate = uuid::Uuid::new_v4().simple().to_string();
        if !existing_names.contains(&candidate) {
            break candidate;
        }
    };
    let name = name.unwrap_or(&fallback).trim();
    if name.is_empty() {
        return Err("invalid_visual_name: name cannot be empty".into());
    }
    if existing_names.contains(name) {
        return Err(format!("duplicate_visual_name: '{name}' already exists"));
    }
    let name = name.to_string();
    set_container_visual_name(&mut container, &name)?;
    if let Some(x) = x {
        validate_coordinate(x, "x")?;
        container["x"] = json!(x);
    }
    if let Some(y) = y {
        validate_coordinate(y, "y")?;
        container["y"] = json!(y);
    }
    if x.is_some() || y.is_some() {
        let container_x = container.get("x").and_then(Value::as_f64).unwrap_or(0.0);
        let container_y = container.get("y").and_then(Value::as_f64).unwrap_or(0.0);
        update_config_position(&mut container, |position| {
            position["x"] = json!(container_x);
            position["y"] = json!(container_y);
        })?;
    }
    let config = visual_config(&container)?;
    let visual_type = config
        .pointer("/singleVisual/visualType")
        .cloned()
        .unwrap_or(Value::Null);
    let position = visual_position(&container);
    let target = &mut sections_mut(doc)?[page_index];
    let containers = page_containers_mut(target)?;
    if containers.len() >= MAX_VISUALS_PER_PAGE {
        return Err(format!(
            "too_many_visuals: page limit is {MAX_VISUALS_PER_PAGE}"
        ));
    }
    let index = containers.len();
    containers.push(container);
    existing_names.insert(name.clone());
    Ok(
        json!({"page": page, "name": name, "type": visual_type, "index": index, "position": position}),
    )
}

pub fn delete_visual(doc: &mut Value, page: Option<&str>, visual: &str) -> Result<Value, String> {
    let location = find_visual(doc, page, visual)?;
    let target = &mut sections_mut(doc)?[location.page_index];
    let page_label = page_name(target)?.to_string();
    let containers = target
        .get_mut("visualContainers")
        .and_then(Value::as_array_mut)
        .ok_or_else(|| "invalid_visual_containers: expected an array".to_string())?;
    let removed = containers.remove(location.visual_index);
    let remaining_visuals = containers.len();
    let config = visual_config(&removed)?;
    Ok(json!({
        "page": page_label,
        "name": config.get("name").cloned().unwrap_or(json!(visual)),
        "type": config.pointer("/singleVisual/visualType").cloned().unwrap_or(Value::Null),
        "remaining_visuals": remaining_visuals,
    }))
}

pub(crate) fn copy_visual(
    doc: &mut Value,
    source_page: Option<&str>,
    visual: &str,
    target_page: &str,
    new_name: Option<&str>,
    offset_x: f64,
    offset_y: f64,
) -> Result<Value, String> {
    validate_coordinate(offset_x, "offset_x")?;
    validate_coordinate(offset_y, "offset_y")?;
    let source = find_visual(doc, source_page, visual)?;
    let target_index = find_page_index(doc, target_page)?;
    let resolved_target_page = page_name(&sections(doc)?[target_index])?.to_string();
    let source_container =
        sections(doc)?[source.page_index]["visualContainers"][source.visual_index].clone();
    let source_config = visual_config(&source_container)?;
    let source_name = source_config
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or(visual);
    let fallback = format!("{source_name}_copy");
    let chosen = if let Some(name) = new_name {
        normalized_visual_name(doc, Some(name), &fallback)?
    } else if !visual_name_exists(doc, &fallback) {
        fallback
    } else {
        generated_visual_name(doc)
    };
    let mut clone = source_container;
    set_container_visual_name(&mut clone, &chosen)?;
    let current_x = clone.get("x").and_then(Value::as_f64).unwrap_or(0.0);
    let current_y = clone.get("y").and_then(Value::as_f64).unwrap_or(0.0);
    let next_x = current_x + offset_x;
    let next_y = current_y + offset_y;
    validate_coordinate(next_x, "x")?;
    validate_coordinate(next_y, "y")?;
    clone["x"] = json!(next_x);
    clone["y"] = json!(next_y);
    update_config_position(&mut clone, |position| {
        position["x"] = json!(next_x);
        position["y"] = json!(next_y);
    })?;
    let target = &mut sections_mut(doc)?[target_index];
    let containers = page_containers_mut(target)?;
    if containers.len() >= MAX_VISUALS_PER_PAGE {
        return Err(format!(
            "too_many_visuals: page limit is {MAX_VISUALS_PER_PAGE}"
        ));
    }
    let index = containers.len();
    containers.push(clone);
    Ok(json!({
        "source_page": page_name(&sections(doc)?[source.page_index])?,
        "target_page": resolved_target_page,
        "source_name": source_name,
        "name": chosen,
        "index": index,
        "position": {"x": next_x, "y": next_y},
    }))
}

pub fn duplicate_visual(
    doc: &mut Value,
    page: Option<&str>,
    visual: &str,
    new_name: Option<&str>,
    offset_x: f64,
    offset_y: f64,
) -> Result<Value, String> {
    let location = find_visual(doc, page, visual)?;
    let target_page = page_name(&sections(doc)?[location.page_index])?.to_string();
    copy_visual(
        doc,
        page,
        visual,
        &target_page,
        new_name,
        offset_x,
        offset_y,
    )
}

pub fn copy_visual_to_page(
    doc: &mut Value,
    source_page: Option<&str>,
    visual: &str,
    target_page: &str,
    new_name: Option<&str>,
    offset_x: f64,
    offset_y: f64,
) -> Result<Value, String> {
    copy_visual(
        doc,
        source_page,
        visual,
        target_page,
        new_name,
        offset_x,
        offset_y,
    )
}

pub fn change_visual_type(
    doc: &mut Value,
    page: Option<&str>,
    visual: &str,
    visual_type: &str,
) -> Result<Value, String> {
    let visual_type = visual_type.trim();
    if visual_type.is_empty() {
        return Err("invalid_visual_type: type cannot be empty".into());
    }
    let location = find_visual(doc, page, visual)?;
    let section = &mut sections_mut(doc)?[location.page_index];
    let container = &mut section["visualContainers"][location.visual_index];
    let previous = visual_config(container)?
        .pointer("/singleVisual/visualType")
        .and_then(Value::as_str)
        .map(str::to_string);
    let config = ensure_visual_config(container)?;
    let single = config
        .entry("singleVisual")
        .or_insert_with(|| json!({}))
        .as_object_mut()
        .ok_or_else(|| "invalid_visual_config: singleVisual must be an object".to_string())?;
    single.insert("visualType".into(), json!(visual_type));
    store_visual_config(container)?;
    Ok(
        json!({"page": page_name(section)?, "name": visual, "previous_type": previous, "visual_type": visual_type}),
    )
}

pub(crate) fn query_as_value(container: &Value) -> Result<Value, String> {
    match container.get("query") {
        Some(Value::String(text)) => {
            serde_json::from_str(text).map_err(|error| format!("invalid_visual_query: {error}"))
        }
        Some(value @ Value::Object(_)) => Ok(value.clone()),
        _ => Err("invalid_visual_query: query object is missing".into()),
    }
}

pub(crate) fn set_query_value(container: &mut Value, query: &Value) -> Result<(), String> {
    if !query.is_object() {
        return Err("invalid_visual_query: expected an object".into());
    }
    if container.get("query").is_some_and(Value::is_string) {
        container["query"] = Value::String(
            serde_json::to_string(query)
                .map_err(|error| format!("invalid_visual_query: {error}"))?,
        );
    } else {
        container["query"] = query.clone();
    }
    Ok(())
}

pub fn set_visual_fields(
    doc: &mut Value,
    page: Option<&str>,
    visual: &str,
    projections: &Value,
    query: &Value,
) -> Result<Value, String> {
    if !projections.is_object() || !query.is_object() {
        return Err("invalid_visual_fields: projections and query must be objects".into());
    }
    let location = find_visual(doc, page, visual)?;
    let section = &mut sections_mut(doc)?[location.page_index];
    let container = &mut section["visualContainers"][location.visual_index];
    let config = ensure_visual_config(container)?;
    let single = config
        .entry("singleVisual")
        .or_insert_with(|| json!({}))
        .as_object_mut()
        .ok_or_else(|| "invalid_visual_config: singleVisual must be an object".to_string())?;
    single.insert("projections".into(), projections.clone());
    store_visual_config(container)?;
    set_query_value(container, query)?;
    Ok(
        json!({"page": page_name(section)?, "name": visual, "projections": projections, "query_updated": true}),
    )
}

pub(crate) fn find_semantic_query_mut(value: &mut Value) -> Option<&mut Value> {
    if value.get("Select").is_some() && value.get("From").is_some() {
        return Some(value);
    }
    match value {
        Value::Object(map) => map.values_mut().find_map(find_semantic_query_mut),
        Value::Array(items) => items.iter_mut().find_map(find_semantic_query_mut),
        _ => None,
    }
}

pub fn set_visual_sort(
    doc: &mut Value,
    page: Option<&str>,
    visual: &str,
    order_by: &Value,
) -> Result<Value, String> {
    if !order_by.is_array() {
        return Err("invalid_visual_sort: order_by must be an array".into());
    }
    let location = find_visual(doc, page, visual)?;
    let section = &mut sections_mut(doc)?[location.page_index];
    let container = &mut section["visualContainers"][location.visual_index];
    let mut query = query_as_value(container)?;
    let semantic = find_semantic_query_mut(&mut query).ok_or_else(|| {
        "unsupported_visual_query: semantic Query object was not found".to_string()
    })?;
    semantic["OrderBy"] = order_by.clone();
    set_query_value(container, &query)?;
    Ok(json!({"page": page_name(section)?, "name": visual, "order_by": order_by}))
}
