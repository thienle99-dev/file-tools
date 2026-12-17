//! Visual position, size, visibility, z-order, grouping and locking.

use super::*;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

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
