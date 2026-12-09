//! Page operations.

use super::*;
use serde_json::{json, Value};
use std::collections::HashSet;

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

pub(crate) fn section_config(section: &Value) -> Result<Value, String> {
    match section.get("config") {
        Some(Value::String(text)) => {
            serde_json::from_str(text).map_err(|error| format!("invalid_page_config: {error}"))
        }
        Some(value @ Value::Object(_)) => Ok(value.clone()),
        Some(Value::Null) | None => Ok(json!({})),
        Some(_) => Err("invalid_page_config: expected a stringified JSON object".into()),
    }
}

pub(crate) fn set_section_config(section: &mut Value, config: &Value) -> Result<(), String> {
    if !config.is_object() {
        return Err("invalid_page_config: expected an object".into());
    }
    section["config"] = Value::String(
        serde_json::to_string(config).map_err(|error| format!("invalid_page_config: {error}"))?,
    );
    Ok(())
}

pub(crate) fn page_visual_names(
    doc: &Value,
    page: &str,
    requested: Option<&[String]>,
) -> Result<Vec<String>, String> {
    let page_index = find_page_index(doc, page)?;
    let section = &sections(doc)?[page_index];
    let containers = section
        .get("visualContainers")
        .and_then(Value::as_array)
        .ok_or_else(|| "invalid_page: visualContainers must be an array".to_string())?;
    let names = if let Some(requested) = requested {
        if requested.is_empty() {
            return Err("invalid_visuals: provide at least one visual or omit the list".into());
        }
        requested
            .iter()
            .map(|visual| {
                get_visual(doc, Some(page), visual)?["name"]
                    .as_str()
                    .map(str::to_string)
                    .ok_or_else(|| format!("invalid_visual_name: {visual}"))
            })
            .collect::<Result<Vec<_>, String>>()?
    } else {
        containers
            .iter()
            .enumerate()
            .map(|(index, container)| {
                let config = visual_config(container)?;
                Ok(config
                    .get("name")
                    .and_then(Value::as_str)
                    .map(str::to_string)
                    .unwrap_or_else(|| index.to_string()))
            })
            .collect::<Result<Vec<_>, String>>()?
    };
    let mut seen = HashSet::new();
    if names.iter().any(|name| !seen.insert(name.clone())) {
        return Err(
            "duplicate_visual: layout operation contains the same visual more than once".into(),
        );
    }
    Ok(names)
}

pub fn resize_report_page(
    doc: &mut Value,
    page: &str,
    width: f64,
    height: f64,
) -> Result<Value, String> {
    if width <= 0.0 || height <= 0.0 {
        return Err("invalid_page_size: width and height must be positive".into());
    }
    validate_coordinate(width, "width")?;
    validate_coordinate(height, "height")?;
    let index = find_page_index(doc, page)?;
    let section = &mut sections_mut(doc)?[index];
    section["width"] = json!(width);
    section["height"] = json!(height);
    Ok(json!({"page": page_name(section)?, "width": width, "height": height}))
}

pub fn set_page_background(
    doc: &mut Value,
    page: &str,
    background: &Value,
) -> Result<Value, String> {
    if !background.is_array() {
        return Err("invalid_page_background: expected a Power BI background array".into());
    }
    let index = find_page_index(doc, page)?;
    let section = &mut sections_mut(doc)?[index];
    let name = page_name(section)?.to_string();
    let mut config = section_config(section)?;
    config["background"] = background.clone();
    set_section_config(section, &config)?;
    Ok(json!({"page": name, "background": background}))
}

pub fn snap_visuals_to_grid(
    doc: &mut Value,
    page: &str,
    visuals: Option<&[String]>,
    grid_size: f64,
) -> Result<Value, String> {
    if grid_size <= 0.0 {
        return Err("invalid_grid_size: grid_size must be positive".into());
    }
    validate_coordinate(grid_size, "grid_size")?;
    let names = page_visual_names(doc, page, visuals)?;
    let mut results = Vec::with_capacity(names.len());
    for name in names {
        let info = get_visual(doc, Some(page), &name)?;
        let x = info["position"]["x"]
            .as_f64()
            .ok_or("invalid_visual_geometry: x must be numeric")?;
        let y = info["position"]["y"]
            .as_f64()
            .ok_or("invalid_visual_geometry: y must be numeric")?;
        let snapped_x = (x / grid_size).round() * grid_size;
        let snapped_y = (y / grid_size).round() * grid_size;
        let result = set_position(doc, Some(page), &name, snapped_x, snapped_y)?;
        results.push(result);
    }
    Ok(json!({"page": page, "grid_size": grid_size, "count": results.len(), "visuals": results}))
}

pub fn equalize_visual_sizes(
    doc: &mut Value,
    page: &str,
    visuals: &[String],
    width: Option<f64>,
    height: Option<f64>,
) -> Result<Value, String> {
    if visuals.is_empty() {
        return Err("invalid_visuals: provide at least one visual".into());
    }
    let names = page_visual_names(doc, page, Some(visuals))?;
    let first = get_visual(doc, Some(page), &names[0])?;
    let width = width.unwrap_or(first["position"]["width"].as_f64().unwrap_or(0.0));
    let height = height.unwrap_or(first["position"]["height"].as_f64().unwrap_or(0.0));
    if width <= 0.0 || height <= 0.0 {
        return Err("invalid_size: target width and height must be positive".into());
    }
    validate_coordinate(width, "width")?;
    validate_coordinate(height, "height")?;
    let results = names
        .iter()
        .map(|name| resize(doc, Some(page), name, width, height))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(
        json!({"page": page, "width": width, "height": height, "count": results.len(), "visuals": results}),
    )
}

pub fn set_visual_spacing(
    doc: &mut Value,
    page: &str,
    visuals: &[String],
    direction: &str,
    spacing: f64,
    start_x: Option<f64>,
    start_y: Option<f64>,
) -> Result<Value, String> {
    if visuals.is_empty() {
        return Err("invalid_visuals: provide at least one visual".into());
    }
    if !matches!(direction, "horizontal" | "vertical") {
        return Err("invalid_direction: expected horizontal or vertical".into());
    }
    if spacing < 0.0 {
        return Err("invalid_spacing: spacing must be non-negative".into());
    }
    validate_coordinate(spacing, "spacing")?;
    if let Some(x) = start_x {
        validate_coordinate(x, "start_x")?;
    }
    if let Some(y) = start_y {
        validate_coordinate(y, "start_y")?;
    }
    let names = page_visual_names(doc, page, Some(visuals))?;
    let first = get_visual(doc, Some(page), &names[0])?;
    let mut cursor_x = start_x.unwrap_or(
        first["position"]["x"]
            .as_f64()
            .ok_or("invalid_visual_geometry: x must be numeric")?,
    );
    let mut cursor_y = start_y.unwrap_or(
        first["position"]["y"]
            .as_f64()
            .ok_or("invalid_visual_geometry: y must be numeric")?,
    );
    let mut results = Vec::with_capacity(names.len());
    for name in names {
        let info = get_visual(doc, Some(page), &name)?;
        let result = set_position(doc, Some(page), &name, cursor_x, cursor_y)?;
        results.push(result);
        if direction == "horizontal" {
            cursor_x += info["position"]["width"]
                .as_f64()
                .ok_or("invalid_visual_geometry: width must be numeric")?
                + spacing;
        } else {
            cursor_y += info["position"]["height"]
                .as_f64()
                .ok_or("invalid_visual_geometry: height must be numeric")?
                + spacing;
        }
    }
    Ok(
        json!({"page": page, "direction": direction, "spacing": spacing, "count": results.len(), "visuals": results}),
    )
}

pub fn fit_visuals_to_page(
    doc: &mut Value,
    page: &str,
    visuals: Option<&[String]>,
    margin: f64,
) -> Result<Value, String> {
    if margin < 0.0 {
        return Err("invalid_margin: margin must be non-negative".into());
    }
    validate_coordinate(margin, "margin")?;
    let page_index = find_page_index(doc, page)?;
    let section = &sections(doc)?[page_index];
    let page_width = section.get("width").and_then(Value::as_f64).unwrap_or(0.0);
    let page_height = section.get("height").and_then(Value::as_f64).unwrap_or(0.0);
    if page_width <= 0.0
        || page_height <= 0.0
        || margin * 2.0 >= page_width
        || margin * 2.0 >= page_height
    {
        return Err(
            "invalid_canvas: page dimensions must be positive and leave room after margins".into(),
        );
    }
    let names = page_visual_names(doc, page, visuals)?;
    let mut rects = Vec::with_capacity(names.len());
    for name in &names {
        let info = get_visual(doc, Some(page), name)?;
        let p = &info["position"];
        let (x, y, width, height) = (
            p["x"].as_f64(),
            p["y"].as_f64(),
            p["width"].as_f64(),
            p["height"].as_f64(),
        );
        let (Some(x), Some(y), Some(width), Some(height)) = (x, y, width, height) else {
            return Err(format!(
                "invalid_visual_geometry: {name} has incomplete position"
            ));
        };
        if width <= 0.0 || height <= 0.0 {
            return Err(format!(
                "invalid_visual_geometry: {name} has non-positive size"
            ));
        }
        rects.push((name.clone(), x, y, width, height));
    }
    let min_x = rects
        .iter()
        .map(|rect| rect.1)
        .fold(f64::INFINITY, f64::min);
    let min_y = rects
        .iter()
        .map(|rect| rect.2)
        .fold(f64::INFINITY, f64::min);
    let max_x = rects
        .iter()
        .map(|rect| rect.1 + rect.3)
        .fold(f64::NEG_INFINITY, f64::max);
    let max_y = rects
        .iter()
        .map(|rect| rect.2 + rect.4)
        .fold(f64::NEG_INFINITY, f64::max);
    let bounds_width = max_x - min_x;
    let bounds_height = max_y - min_y;
    if bounds_width <= 0.0 || bounds_height <= 0.0 {
        return Err("invalid_visual_bounds: selected visuals have empty bounds".into());
    }
    let scale = ((page_width - 2.0 * margin) / bounds_width)
        .min((page_height - 2.0 * margin) / bounds_height);
    let mut results = Vec::with_capacity(rects.len());
    for (name, x, y, width, height) in rects {
        let nx = margin + (x - min_x) * scale;
        let ny = margin + (y - min_y) * scale;
        set_position(doc, Some(page), &name, nx, ny)?;
        results.push(resize(
            doc,
            Some(page),
            &name,
            width * scale,
            height * scale,
        )?);
    }
    Ok(
        json!({"page": page, "scale": scale, "margin": margin, "count": results.len(), "visuals": results}),
    )
}

pub fn create_layout_template(
    doc: &Value,
    page: &str,
    name: &str,
    visuals: Option<&[String]>,
) -> Result<Value, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("invalid_template_name: name cannot be empty".into());
    }
    let page_index = find_page_index(doc, page)?;
    let section = &sections(doc)?[page_index];
    let names = page_visual_names(doc, page, visuals)?;
    let entries = names
        .iter()
        .map(|visual| {
            let info = get_visual(doc, Some(page), visual)?;
            Ok(json!({"name": info["name"], "type": info["type"], "position": info["position"]}))
        })
        .collect::<Result<Vec<_>, String>>()?;
    Ok(json!({
        "schema": "file-tools.report-layout-template.v1",
        "name": name,
        "source_page": page_name(section)?,
        "canvas": {"width": section.get("width").cloned().unwrap_or(Value::Null), "height": section.get("height").cloned().unwrap_or(Value::Null)},
        "visuals": entries,
    }))
}

pub fn apply_layout_template(
    doc: &mut Value,
    page: &str,
    template: &Value,
    scale_to_page: bool,
) -> Result<Value, String> {
    if template.get("schema").and_then(Value::as_str)
        != Some("file-tools.report-layout-template.v1")
    {
        return Err("invalid_layout_template: unsupported or missing schema".into());
    }
    let entries = template
        .get("visuals")
        .and_then(Value::as_array)
        .ok_or_else(|| "invalid_layout_template: visuals must be an array".to_string())?;
    if entries.is_empty() {
        return Err("invalid_layout_template: visuals cannot be empty".into());
    }
    let page_index = find_page_index(doc, page)?;
    let target = &sections(doc)?[page_index];
    let target_width = target.get("width").and_then(Value::as_f64).unwrap_or(0.0);
    let target_height = target.get("height").and_then(Value::as_f64).unwrap_or(0.0);
    let source_width = template
        .pointer("/canvas/width")
        .and_then(Value::as_f64)
        .unwrap_or(0.0);
    let source_height = template
        .pointer("/canvas/height")
        .and_then(Value::as_f64)
        .unwrap_or(0.0);
    if scale_to_page
        && (source_width <= 0.0
            || source_height <= 0.0
            || target_width <= 0.0
            || target_height <= 0.0)
    {
        return Err("invalid_layout_template: scaling requires positive source and target canvas dimensions".into());
    }
    let (sx, sy) = if scale_to_page {
        (target_width / source_width, target_height / source_height)
    } else {
        (1.0, 1.0)
    };
    let mut seen = HashSet::new();
    let mut changes = Vec::with_capacity(entries.len());
    for entry in entries {
        let name = entry
            .get("name")
            .and_then(Value::as_str)
            .ok_or_else(|| "invalid_layout_template: each visual needs a name".to_string())?;
        if !seen.insert(name.to_string()) {
            return Err(format!("invalid_layout_template: duplicate visual {name}"));
        }
        let _ = get_visual(doc, Some(page), name)?;
        let p = entry
            .get("position")
            .ok_or_else(|| format!("invalid_layout_template: {name} has no position"))?;
        let x = p
            .get("x")
            .and_then(Value::as_f64)
            .ok_or_else(|| format!("invalid_layout_template: {name} x must be numeric"))?
            * sx;
        let y = p
            .get("y")
            .and_then(Value::as_f64)
            .ok_or_else(|| format!("invalid_layout_template: {name} y must be numeric"))?
            * sy;
        let width = p
            .get("width")
            .and_then(Value::as_f64)
            .ok_or_else(|| format!("invalid_layout_template: {name} width must be numeric"))?
            * sx;
        let height = p
            .get("height")
            .and_then(Value::as_f64)
            .ok_or_else(|| format!("invalid_layout_template: {name} height must be numeric"))?
            * sy;
        for (value, key) in [(x, "x"), (y, "y"), (width, "width"), (height, "height")] {
            validate_coordinate(value, key)?;
        }
        if width <= 0.0 || height <= 0.0 {
            return Err(format!(
                "invalid_layout_template: {name} size must be positive"
            ));
        }
        changes.push((name.to_string(), x, y, width, height));
    }
    let mut results = Vec::with_capacity(changes.len());
    for (name, x, y, width, height) in changes {
        set_position(doc, Some(page), &name, x, y)?;
        results.push(resize(doc, Some(page), &name, width, height)?);
    }
    Ok(
        json!({"page": page, "template": template.get("name"), "scaled": scale_to_page, "count": results.len(), "visuals": results}),
    )
}

pub fn validate_report_layout(doc: &Value, page: &str) -> Result<Value, String> {
    let page_index = find_page_index(doc, page)?;
    let section = &sections(doc)?[page_index];
    let page_width = section.get("width").and_then(Value::as_f64).unwrap_or(0.0);
    let page_height = section.get("height").and_then(Value::as_f64).unwrap_or(0.0);
    let mut issues = Vec::new();
    if page_width <= 0.0 || page_height <= 0.0 {
        issues.push(json!({"kind": "canvas_dimensions_missing", "message": "page width and height must be positive to validate bounds"}));
    }
    let mut valid_rects = Vec::new();
    for (index, container) in section
        .get("visualContainers")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .enumerate()
    {
        let name = visual_config(container)
            .ok()
            .and_then(|config| {
                config
                    .get("name")
                    .and_then(Value::as_str)
                    .map(str::to_string)
            })
            .unwrap_or_else(|| index.to_string());
        let geometry =
            ["x", "y", "width", "height"].map(|key| container.get(key).and_then(Value::as_f64));
        let [Some(x), Some(y), Some(width), Some(height)] = geometry else {
            issues.push(json!({"kind": "invalid_geometry", "visual": name, "message": "position requires numeric x, y, width and height"}));
            continue;
        };
        if ![x, y, width, height].iter().all(|value| value.is_finite())
            || width <= 0.0
            || height <= 0.0
        {
            issues.push(json!({"kind": "invalid_geometry", "visual": name, "position": visual_position(container)}));
            continue;
        }
        if page_width > 0.0
            && page_height > 0.0
            && (x < 0.0 || y < 0.0 || x + width > page_width || y + height > page_height)
        {
            issues.push(json!({"kind": "canvas_overflow", "visual": name, "position": visual_position(container), "canvas": {"width": page_width, "height": page_height}}));
        }
        if !container
            .get("isHidden")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            valid_rects.push((name, x, y, width, height));
        }
    }
    // Sort by the left edge so pages with separated visuals avoid comparing
    // every possible pair. Dense overlaps still require reporting each pair.
    valid_rects.sort_by(|a, b| a.1.total_cmp(&b.1));
    let mut overlap_count = 0usize;
    let mut overlaps_truncated = false;
    for i in 0..valid_rects.len() {
        for j in (i + 1)..valid_rects.len() {
            let a = &valid_rects[i];
            let b = &valid_rects[j];
            if b.1 >= a.1 + a.3 {
                break;
            }
            if a.1 < b.1 + b.3 && a.1 + a.3 > b.1 && a.2 < b.2 + b.4 && a.2 + a.4 > b.2 {
                overlap_count += 1;
                if overlap_count <= 1000 {
                    issues.push(json!({"kind": "visual_overlap", "visuals": [a.0, b.0]}));
                } else {
                    overlaps_truncated = true;
                }
            }
        }
    }
    let non_overlap_issues = issues.len().saturating_sub(overlap_count.min(1000));
    Ok(json!({
        "page": page_name(section)?,
        "valid": issues.is_empty(),
        "issue_count": non_overlap_issues + overlap_count,
        "overlap_count": overlap_count,
        "issues_truncated": overlaps_truncated,
        "issues": issues
    }))
}

pub fn render_report_wireframe(
    doc: &Value,
    page: &str,
    include_labels: bool,
) -> Result<Value, String> {
    use std::fmt::Write as _;
    let page_index = find_page_index(doc, page)?;
    let section = &sections(doc)?[page_index];
    let width = section
        .get("width")
        .and_then(Value::as_f64)
        .filter(|value| value.is_finite() && *value > 0.0)
        .ok_or_else(|| "invalid_canvas: page width must be positive".to_string())?;
    let height = section
        .get("height")
        .and_then(Value::as_f64)
        .filter(|value| value.is_finite() && *value > 0.0)
        .ok_or_else(|| "invalid_canvas: page height must be positive".to_string())?;
    let mut svg = String::with_capacity(1024);
    write!(&mut svg, "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{width}\" height=\"{height}\" viewBox=\"0 0 {width} {height}\"><rect width=\"100%\" height=\"100%\" fill=\"white\"/><g font-family=\"Arial,sans-serif\" font-size=\"12\"> ").unwrap();
    let mut rendered = 0usize;
    let mut skipped = 0usize;
    for (index, container) in section
        .get("visualContainers")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .enumerate()
    {
        let rect =
            ["x", "y", "width", "height"].map(|key| container.get(key).and_then(Value::as_f64));
        let [Some(x), Some(y), Some(w), Some(h)] = rect else {
            skipped += 1;
            continue;
        };
        if ![x, y, w, h].iter().all(|value| value.is_finite()) || w <= 0.0 || h <= 0.0 {
            skipped += 1;
            continue;
        }
        let config = visual_config(container).unwrap_or_else(|_| json!({}));
        let label = config
            .get("name")
            .and_then(Value::as_str)
            .map(str::to_string)
            .unwrap_or_else(|| format!("visual-{index}"));
        let fill = if container
            .get("isHidden")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            "#f3f4f6"
        } else {
            "#e8f1fb"
        };
        write!(&mut svg, "<rect x=\"{x}\" y=\"{y}\" width=\"{w}\" height=\"{h}\" rx=\"3\" fill=\"{fill}\" stroke=\"#2563eb\" stroke-width=\"1\"/>").unwrap();
        if include_labels {
            let label: String = label.chars().take(256).collect();
            write!(
                &mut svg,
                "<text x=\"{}\" y=\"{}\">{}</text>",
                x + 6.0,
                y + 18.0,
                escape_xml(&label)
            )
            .unwrap();
        }
        rendered += 1;
    }
    svg.push_str("</g></svg>");
    Ok(
        json!({"page": page_name(section)?, "width": width, "height": height, "rendered_visuals": rendered, "skipped_visuals": skipped, "svg": svg}),
    )
}

pub(crate) fn escape_xml(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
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

pub(crate) fn bookmark_names_for_section(doc: &Value, section: &str) -> Vec<String> {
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
