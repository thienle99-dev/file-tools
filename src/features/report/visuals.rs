//! Visual operations.

use super::*;
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};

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

pub fn set_visual_visibility(
    doc: &mut Value,
    page: Option<&str>,
    visual: &str,
    visible: bool,
) -> Result<Value, String> {
    let location = find_visual(doc, page, visual)?;
    let section = &mut sections_mut(doc)?[location.page_index];
    let container = &mut section["visualContainers"][location.visual_index];
    let previous = container
        .get("isHidden")
        .and_then(Value::as_bool)
        .map(|v| !v);
    container["isHidden"] = json!(!visible);
    Ok(
        json!({"page": page_name(section)?, "name": visual, "previous_visible": previous, "visible": visible}),
    )
}

pub fn set_visual_z_order(
    doc: &mut Value,
    page: Option<&str>,
    visual: &str,
    z: i64,
) -> Result<Value, String> {
    let location = find_visual(doc, page, visual)?;
    let section = &mut sections_mut(doc)?[location.page_index];
    let container = &mut section["visualContainers"][location.visual_index];
    let previous = container.get("z").cloned().unwrap_or(Value::Null);
    container["z"] = json!(z);
    update_config_position(container, |position| position["z"] = json!(z))?;
    Ok(json!({"page": page_name(section)?, "name": visual, "previous_z": previous, "z": z}))
}

pub(crate) fn locate_visuals_on_page(
    doc: &Value,
    page: &str,
    visuals: &[String],
) -> Result<Vec<usize>, String> {
    if visuals.len() < 2 {
        return Err("invalid_visual_selection: at least two visuals are required".into());
    }
    let page_index = find_page_index(doc, page)?;
    let section = &sections(doc)?[page_index];
    let containers = section
        .get("visualContainers")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    if containers.len() > MAX_VISUALS_PER_PAGE {
        return Err(format!(
            "too_many_visuals: page has more than {MAX_VISUALS_PER_PAGE}"
        ));
    }
    let mut by_name = HashMap::<String, Vec<usize>>::new();
    for (index, container) in containers.iter().enumerate() {
        if let Some(name) = visual_name(container) {
            by_name.entry(name).or_default().push(index);
        }
    }
    let mut indexes = Vec::with_capacity(visuals.len());
    let mut selected = HashSet::with_capacity(visuals.len());
    for name in visuals {
        let index = match name.parse::<usize>() {
            Ok(index) if index < containers.len() => index,
            _ => {
                let hits = by_name
                    .get(name)
                    .ok_or_else(|| format!("visual_not_found: no visual named '{name}'"))?;
                if hits.len() > 1 {
                    return Err(format!(
                        "ambiguous_visual: '{}' appears on {} pages; pass page",
                        name,
                        hits.len()
                    ));
                }
                hits[0]
            }
        };
        if !selected.insert(index) {
            return Err(
                "invalid_visual_selection: visuals must be unique on the target page".into(),
            );
        }
        indexes.push(index);
    }
    Ok(indexes)
}

pub(crate) fn group_id_path(container: &Value) -> Option<bool> {
    if container.get("groupId").is_some() {
        return Some(false);
    }
    visual_config(container)
        .ok()
        .filter(|config| config.get("groupId").is_some())
        .map(|_| true)
}

pub fn group_visuals(
    doc: &mut Value,
    page: &str,
    visuals: &[String],
    group_id: Option<&str>,
) -> Result<Value, String> {
    let indexes = locate_visuals_on_page(doc, page, visuals)?;
    let page_index = find_page_index(doc, page)?;
    let group_paths: Vec<bool> = indexes
        .iter()
        .map(|index| group_id_path(&sections(doc).unwrap()[page_index]["visualContainers"][*index]))
        .collect::<Option<Vec<_>>>()
        .ok_or_else(|| {
            "unsupported_visual_grouping: layout has no existing groupId schema".to_string()
        })?;
    if group_paths.iter().any(|path| *path != group_paths[0]) {
        return Err("unsupported_visual_grouping: groupId storage differs between visuals".into());
    }
    let id = group_id
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| uuid::Uuid::new_v4().simple().to_string());
    let containers = sections_mut(doc)?[page_index]["visualContainers"]
        .as_array_mut()
        .ok_or_else(|| "invalid_visual_containers: expected an array".to_string())?;
    for (index, in_config) in indexes.iter().zip(group_paths) {
        let container = &mut containers[*index];
        if in_config {
            let config = ensure_visual_config(container)?;
            config.insert("groupId".into(), json!(id));
            store_visual_config(container)?;
        } else {
            container["groupId"] = json!(id);
        }
    }
    Ok(json!({"page": page, "group_id": id, "visuals": visuals}))
}

pub fn ungroup_visuals(doc: &mut Value, page: &str, visuals: &[String]) -> Result<Value, String> {
    let indexes = locate_visuals_on_page(doc, page, visuals)?;
    let page_index = find_page_index(doc, page)?;
    let paths: Vec<bool> = indexes
        .iter()
        .map(|index| group_id_path(&sections(doc).unwrap()[page_index]["visualContainers"][*index]))
        .collect::<Option<Vec<_>>>()
        .ok_or_else(|| {
            "unsupported_visual_grouping: layout has no existing groupId schema".to_string()
        })?;
    if paths.iter().any(|path| *path != paths[0]) {
        return Err("unsupported_visual_grouping: groupId storage differs between visuals".into());
    }
    let containers = sections(doc)?[page_index]["visualContainers"]
        .as_array()
        .unwrap();
    let current_ids = indexes
        .iter()
        .map(|index| {
            let item = &containers[*index];
            if paths[0] {
                visual_config(item)
                    .ok()?
                    .get("groupId")?
                    .as_str()
                    .map(str::to_string)
            } else {
                item.get("groupId")?.as_str().map(str::to_string)
            }
        })
        .collect::<Option<Vec<_>>>();
    let current_ids = current_ids
        .ok_or_else(|| "visual_group_not_found: selected visuals are not grouped".to_string())?;
    if current_ids.iter().any(|id| id != &current_ids[0]) {
        return Err("visual_group_mismatch: all selected visuals must share one group".into());
    }
    let containers = sections_mut(doc)?[page_index]["visualContainers"]
        .as_array_mut()
        .unwrap();
    for (index, in_config) in indexes.iter().zip(paths) {
        let container = &mut containers[*index];
        if in_config {
            let config = ensure_visual_config(container)?;
            config.remove("groupId");
            store_visual_config(container)?;
        } else if let Some(object) = container.as_object_mut() {
            object.remove("groupId");
        }
    }
    Ok(json!({"page": page, "group_id": current_ids[0], "visuals": visuals, "ungrouped": true}))
}

pub(crate) fn lock_key(container: &Value) -> Option<(bool, &'static str)> {
    for key in ["isLocked", "locked", "positionLocked"] {
        if container.get(key).is_some_and(Value::is_boolean) {
            return Some((false, key));
        }
    }
    visual_config(container).ok().and_then(|config| {
        ["isLocked", "locked", "positionLocked"]
            .into_iter()
            .find(|key| config.get(*key).is_some_and(Value::is_boolean))
            .map(|key| (true, key))
    })
}

pub fn lock_visuals(
    doc: &mut Value,
    page: &str,
    visuals: &[String],
    locked: bool,
) -> Result<Value, String> {
    let indexes = locate_visuals_on_page(doc, page, visuals)?;
    let page_index = find_page_index(doc, page)?;
    let lock_keys: Vec<(bool, &'static str)> = indexes
        .iter()
        .map(|index| lock_key(&sections(doc).unwrap()[page_index]["visualContainers"][*index]))
        .collect::<Option<Vec<_>>>()
        .ok_or_else(|| {
            "unsupported_visual_lock: layout does not expose a recognized boolean lock field"
                .to_string()
        })?;
    if lock_keys.iter().any(|key| *key != lock_keys[0]) {
        return Err("unsupported_visual_lock: lock field differs between visuals".into());
    }
    let (in_config, key) = lock_keys[0];
    let containers = sections_mut(doc)?[page_index]["visualContainers"]
        .as_array_mut()
        .ok_or_else(|| "invalid_visual_containers: expected an array".to_string())?;
    for index in &indexes {
        let container = &mut containers[*index];
        if in_config {
            let config = ensure_visual_config(container)?;
            config.insert(key.into(), json!(locked));
            store_visual_config(container)?;
        } else {
            container[key] = json!(locked);
        }
    }
    Ok(json!({"page": page, "visuals": visuals, "locked": locked, "field": key}))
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

pub(crate) fn validate_coordinate(value: f64, name: &str) -> Result<(), String> {
    if !value.is_finite() {
        return Err(format!("invalid_coordinate: {name} must be finite"));
    }
    Ok(())
}

pub(crate) fn update_config_position(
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
    update_properties_at(doc, location, visual, properties, &tokens, path)
}

pub(crate) fn update_properties_at(
    doc: &mut Value,
    location: VisualLocation,
    visual: &str,
    properties: &Value,
    tokens: &[String],
    path: &str,
) -> Result<Value, String> {
    let section = &mut sections_mut(doc)?[location.page_index];
    let container = &mut section["visualContainers"][location.visual_index];
    {
        let config = ensure_visual_config(container)?;
        let mut target = Value::Object(config.clone());
        let mut cursor = &mut target;
        for token in tokens {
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

/// Return only the visual's formatting buckets, leaving query and field data out.
pub fn get_visual_format(doc: &Value, page: Option<&str>, visual: &str) -> Result<Value, String> {
    let info = get_visual(doc, page, visual)?;
    let single = &info["config"]["singleVisual"];
    let mut format = Map::new();
    for key in ["objects", "vcObjects", "visualStyles"] {
        if let Some(value) = single.get(key) {
            format.insert(key.to_string(), value.clone());
        }
    }
    Ok(json!({"page": info["page"], "name": info["name"], "type": info["type"], "format": format}))
}

pub fn set_visual_format(
    doc: &mut Value,
    page: Option<&str>,
    visual: &str,
    format: &Value,
) -> Result<Value, String> {
    if !format.is_object() {
        return Err("invalid_visual_format: format must be a JSON object".into());
    }
    update_properties(doc, page, visual, format, Some("/singleVisual"))
}

pub fn reset_visual_format(
    doc: &mut Value,
    page: Option<&str>,
    visual: &str,
) -> Result<Value, String> {
    let location = find_visual(doc, page, visual)?;
    let section = &mut sections_mut(doc)?[location.page_index];
    let container = &mut section["visualContainers"][location.visual_index];
    let config = ensure_visual_config(container)?;
    let single = config
        .get_mut("singleVisual")
        .and_then(Value::as_object_mut)
        .ok_or_else(|| "invalid_visual_config: singleVisual must be an object".to_string())?;
    let removed: Vec<String> = ["objects", "vcObjects", "visualStyles"]
        .into_iter()
        .filter(|key| single.remove(*key).is_some())
        .map(str::to_string)
        .collect();
    store_visual_config(container)?;
    Ok(json!({"page": page_name(section)?, "name": visual, "removed": removed}))
}

pub fn copy_visual_format(
    doc: &mut Value,
    source_page: Option<&str>,
    source_visual: &str,
    target_page: Option<&str>,
    target_visual: &str,
) -> Result<Value, String> {
    let source = get_visual(doc, source_page, source_visual)?;
    let source_single = &source["config"]["singleVisual"];
    let mut source_format = Map::new();
    for key in ["objects", "vcObjects", "visualStyles"] {
        if let Some(value) = source_single.get(key) {
            source_format.insert(key.to_string(), value.clone());
        }
    }
    let source_format = Value::Object(source_format);
    let target = get_visual(doc, target_page, target_visual)?;
    if source["type"] != target["type"] {
        return Err("incompatible_visual_types: formatting can only be copied between visuals of the same type".into());
    }
    let location = VisualLocation {
        page_index: target["page_index"].as_u64().unwrap_or_default() as usize,
        visual_index: target["visual_index"].as_u64().unwrap_or_default() as usize,
    };
    let section = &mut sections_mut(doc)?[location.page_index];
    let container = &mut section["visualContainers"][location.visual_index];
    let config = ensure_visual_config(container)?;
    let single = config
        .get_mut("singleVisual")
        .and_then(Value::as_object_mut)
        .ok_or_else(|| "invalid_visual_config: singleVisual must be an object".to_string())?;
    for key in ["objects", "vcObjects", "visualStyles"] {
        single.remove(key);
    }
    if let Some(format) = source_format.as_object() {
        single.extend(
            format
                .iter()
                .map(|(key, value)| (key.clone(), value.clone())),
        );
    }
    store_visual_config(container)?;
    Ok(json!({"source": source["name"], "target": target["name"], "format": source_format}))
}

pub fn set_visual_format_bucket(
    doc: &mut Value,
    page: Option<&str>,
    visual: &str,
    path: &str,
    properties: &Value,
) -> Result<Value, String> {
    update_properties(doc, page, visual, properties, Some(path))
}

pub fn set_visual_axes(
    doc: &mut Value,
    page: Option<&str>,
    visual: &str,
    x_axis: Option<&Value>,
    y_axis: Option<&Value>,
) -> Result<Value, String> {
    let mut axes = Map::new();
    if let Some(value) = x_axis {
        axes.insert("categoryAxis".into(), value.clone());
    }
    if let Some(value) = y_axis {
        axes.insert("valueAxis".into(), value.clone());
    }
    if axes.is_empty() {
        return Err("invalid_visual_axes: provide x_axis or y_axis".into());
    }
    set_visual_format_bucket(
        doc,
        page,
        visual,
        "/singleVisual/objects",
        &Value::Object(axes),
    )
}

pub fn batch_format_visuals(
    doc: &mut Value,
    page: Option<&str>,
    visuals: &[String],
    format: &Value,
) -> Result<Value, String> {
    if visuals.is_empty() {
        return Err("invalid_visuals: provide at least one visual".into());
    }
    if !format.is_object() {
        return Err("invalid_visual_format: format must be a JSON object".into());
    }
    let list = sections(doc)?;
    let scoped_page = match page {
        Some(query) => Some(find_page_index(doc, query)?),
        None => None,
    };
    let page_indexes: Vec<usize> = match scoped_page {
        Some(index) => vec![index],
        None => (0..list.len()).collect(),
    };
    let mut scoped_visual_count = None;
    let mut locations_by_name = HashMap::<String, Vec<VisualLocation>>::new();
    for page_index in page_indexes {
        let section = &list[page_index];
        let containers = section
            .get("visualContainers")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        if containers.len() > MAX_VISUALS_PER_PAGE {
            return Err(format!(
                "too_many_visuals: page has more than {MAX_VISUALS_PER_PAGE}"
            ));
        }
        if Some(page_index) == scoped_page {
            scoped_visual_count = Some(containers.len());
        }
        for (visual_index, container) in containers.iter().enumerate() {
            if let Some(name) = visual_name(container) {
                locations_by_name
                    .entry(name)
                    .or_default()
                    .push(VisualLocation {
                        page_index,
                        visual_index,
                    });
            }
        }
    }
    let tokens = parse_pointer("/singleVisual")?;
    let mut results = Vec::with_capacity(visuals.len());
    for visual in visuals {
        let location = match (scoped_page, visual.parse::<usize>()) {
            (Some(page_index), Ok(index))
                if scoped_visual_count.is_some_and(|count| index < count) =>
            {
                VisualLocation {
                    page_index,
                    visual_index: index,
                }
            }
            _ => {
                let hits = locations_by_name
                    .get(visual)
                    .ok_or_else(|| format!("visual_not_found: no visual named '{visual}'"))?;
                if hits.len() > 1 {
                    return Err(format!(
                        "ambiguous_visual: '{}' appears on {} pages; pass page",
                        visual,
                        hits.len()
                    ));
                }
                hits[0]
            }
        };
        results.push(update_properties_at(
            doc,
            location,
            visual,
            format,
            &tokens,
            "/singleVisual",
        )?);
    }
    Ok(json!({"count": results.len(), "results": results}))
}

pub(crate) fn parse_pointer(path: &str) -> Result<Vec<String>, String> {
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

pub(crate) fn deep_merge(target: &mut Value, patch: &Value) {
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
