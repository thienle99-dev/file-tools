//! Visual format read/write/reset/copy/batch, plus title and property writes.

use super::*;
use serde_json::{json, Map, Value};
use std::collections::HashMap;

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
