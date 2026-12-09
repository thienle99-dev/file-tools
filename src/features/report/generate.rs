//! Report generation, recommendation, optimization and audits.

use super::*;
use serde_json::{json, Value};
use std::collections::HashSet;

pub(crate) fn generate_report_page_inner(
    doc: &mut Value,
    source_page: &str,
    spec: &Value,
) -> Result<Value, String> {
    if !spec.is_object() {
        return Err("invalid_page_spec: spec must be an object".into());
    }
    let display_name = spec
        .get("display_name")
        .or_else(|| spec.get("name"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .ok_or("invalid_page_spec: display_name is required")?;
    let visuals = spec
        .get("visuals")
        .and_then(Value::as_array)
        .ok_or("invalid_page_spec: visuals must be an array")?;
    let page = duplicate_page(doc, source_page, Some(display_name))?;
    let page_id = page["name"]
        .as_str()
        .ok_or("invalid_page_spec: generated page has no internal name")?
        .to_string();
    let page_index = find_page_index(doc, &page_id)?;
    {
        let section = &mut sections_mut(doc)?[page_index];
        section["visualContainers"] = json!([]);
        store_filters(section, &json!([]))?;
    }
    if spec.get("width").is_some_and(|value| !value.is_null())
        && spec.get("width").and_then(Value::as_f64).is_none()
    {
        return Err("invalid_page_spec: width must be numeric".into());
    }
    if spec.get("height").is_some_and(|value| !value.is_null())
        && spec.get("height").and_then(Value::as_f64).is_none()
    {
        return Err("invalid_page_spec: height must be numeric".into());
    }
    if let Some(width) = spec.get("width").and_then(Value::as_f64) {
        let current_height = sections(doc)?[page_index]
            .get("height")
            .and_then(Value::as_f64)
            .unwrap_or(0.0);
        resize_report_page(doc, &page_id, width, current_height)?;
    }
    if let Some(height) = spec.get("height").and_then(Value::as_f64) {
        let current_width = sections(doc)?[page_index]
            .get("width")
            .and_then(Value::as_f64)
            .unwrap_or(0.0);
        resize_report_page(doc, &page_id, current_width, height)?;
    }
    if let Some(filters) = spec.get("filters") {
        let page_index = find_page_index(doc, &page_id)?;
        store_filters(&mut sections_mut(doc)?[page_index], filters)?;
    }
    if let Some(background) = spec.get("background").filter(|value| !value.is_null()) {
        set_page_background(doc, &page_id, background)?;
    }
    let mut created = Vec::with_capacity(visuals.len());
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
    for (index, visual) in visuals.iter().enumerate() {
        let template = visual
            .get("template")
            .ok_or_else(|| format!("invalid_page_spec: visual {index} needs a template"))?;
        let name = visual
            .get("name")
            .and_then(Value::as_str)
            .map(str::to_string);
        let x = visual.get("x").and_then(Value::as_f64);
        let y = visual.get("y").and_then(Value::as_f64);
        created.push(create_visual_with_names(
            doc,
            &page_id,
            template,
            name.as_deref(),
            x,
            y,
            &mut existing_names,
        )?);
    }
    Ok(json!({
        "page": page_id,
        "display_name": page_display_name(&sections(doc)?[page_index]),
        "visual_count": created.len(),
        "visuals": created,
    }))
}

pub fn generate_report_page(
    doc: &mut Value,
    source_page: &str,
    spec: &Value,
) -> Result<Value, String> {
    let mut working = doc.clone();
    let result = generate_report_page_inner(&mut working, source_page, spec)?;
    *doc = working;
    Ok(result)
}

pub fn generate_dashboard(
    doc: &mut Value,
    source_page: &str,
    pages: &[Value],
) -> Result<Value, String> {
    if pages.is_empty() {
        return Err("invalid_dashboard_spec: pages cannot be empty".into());
    }
    let mut working = doc.clone();
    let mut generated = Vec::with_capacity(pages.len());
    for (index, page) in pages.iter().enumerate() {
        generated.push(
            generate_report_page_inner(&mut working, source_page, page)
                .map_err(|error| format!("dashboard_page_failed: index {index}: {error}"))?,
        );
    }
    order_generated_pages(&mut working, source_page, &generated)?;
    *doc = working;
    Ok(json!({"page_count": generated.len(), "pages": generated, "atomic": true}))
}

pub(crate) fn order_generated_pages(
    doc: &mut Value,
    source_page: &str,
    generated: &[Value],
) -> Result<(), String> {
    let source_index = find_page_index(doc, source_page)?;
    let source_name = page_name(&sections(doc)?[source_index])?.to_string();
    let generated_names: Vec<String> = generated
        .iter()
        .map(|page| {
            page.get("page")
                .and_then(Value::as_str)
                .map(str::to_string)
                .ok_or_else(|| "invalid_generated_page: missing internal page name".to_string())
        })
        .collect::<Result<_, _>>()?;
    let generated_set: HashSet<&str> = generated_names.iter().map(String::as_str).collect();
    let mut order: Vec<String> = sections(doc)?
        .iter()
        .map(|section| page_name(section).map(str::to_string))
        .collect::<Result<Vec<String>, String>>()?
        .into_iter()
        .filter(|name| !generated_set.contains(name.as_str()))
        .collect();
    let source_index = order
        .iter()
        .position(|name| name == &source_name)
        .ok_or_else(|| format!("page_not_found: no page named '{source_page}'"))?;
    order.splice(source_index + 1..source_index + 1, generated_names);
    reorder_pages(doc, &order)?;
    Ok(())
}

pub fn recommend_visual_types(columns: &[Value], intent: Option<&str>) -> Result<Value, String> {
    if columns.is_empty() {
        return Err("invalid_columns: provide at least one column description".into());
    }
    let mut numeric = 0usize;
    let mut categorical = 0usize;
    let mut temporal = 0usize;
    let mut names = Vec::new();
    for column in columns {
        let name = column
            .get("name")
            .and_then(Value::as_str)
            .or_else(|| column.as_str())
            .ok_or("invalid_columns: every column needs a name")?;
        names.push(name);
        let kind = column
            .get("data_type")
            .or_else(|| column.get("type"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_ascii_lowercase();
        if [
            "number",
            "numeric",
            "integer",
            "int",
            "decimal",
            "currency",
            "whole number",
            "float",
            "double",
        ]
        .iter()
        .any(|value| kind.contains(value))
        {
            numeric += 1;
        } else if ["date", "time", "datetime"]
            .iter()
            .any(|value| kind.contains(value))
        {
            temporal += 1;
        } else {
            categorical += 1;
        }
    }
    let mut recommendations = Vec::new();
    if temporal > 0 && numeric > 0 {
        recommendations.push(json!({"visual_type":"lineChart","rank":1,"reason":"A time field and numeric measure suit a trend chart."}));
        recommendations.push(json!({"visual_type":"clusteredColumnChart","rank":2,"reason":"Compare numeric values over discrete time periods."}));
    } else if categorical > 0 && numeric > 0 {
        recommendations.push(json!({"visual_type":"clusteredBarChart","rank":1,"reason":"Compare a numeric measure across categories."}));
        recommendations.push(json!({"visual_type":"clusteredColumnChart","rank":2,"reason":"Show category-by-category magnitude."}));
        if categorical > 1 {
            recommendations.push(json!({"visual_type":"matrix","rank":3,"reason":"Inspect multiple categorical dimensions with a numeric measure."}));
        }
    } else if numeric >= 2 {
        recommendations.push(json!({"visual_type":"scatterChart","rank":1,"reason":"Compare the relationship between two numeric measures."}));
    } else if numeric == 1 {
        recommendations.push(
            json!({"visual_type":"card","rank":1,"reason":"Summarize a single numeric value."}),
        );
        recommendations.push(json!({"visual_type":"kpi","rank":2,"reason":"Use when a target or trend context is also available."}));
    } else {
        recommendations.push(json!({"visual_type":"table","rank":1,"reason":"Show categorical fields without a numeric measure."}));
        if categorical > 1 {
            recommendations.push(json!({"visual_type":"matrix","rank":2,"reason":"Compare combinations of categorical fields."}));
        }
    }
    let intent = intent.unwrap_or("").to_ascii_lowercase();
    if intent.contains("trend") || intent.contains("over time") {
        recommendations.sort_by_key(|entry| {
            if entry["visual_type"] == "lineChart" {
                0
            } else {
                entry["rank"].as_i64().unwrap_or(99) as i32
            }
        });
    }
    Ok(json!({"columns": names, "intent": intent, "recommendations": recommendations}))
}

pub fn optimize_report_layout(
    doc: &mut Value,
    page: &str,
    columns: Option<usize>,
    margin: f64,
    gap: f64,
) -> Result<Value, String> {
    if margin < 0.0 || gap < 0.0 {
        return Err("invalid_layout_spacing: margin and gap must be non-negative".into());
    }
    validate_coordinate(margin, "margin")?;
    validate_coordinate(gap, "gap")?;
    let page_index = find_page_index(doc, page)?;
    let section = &sections(doc)?[page_index];
    let names = page_visual_names(doc, page, None)?;
    if names.is_empty() {
        return Err("empty_page: cannot optimize a page without visuals".into());
    }
    let width = section.get("width").and_then(Value::as_f64).unwrap_or(0.0);
    let height = section.get("height").and_then(Value::as_f64).unwrap_or(0.0);
    if width <= 0.0 || height <= 0.0 {
        return Err("invalid_page_size: optimization requires positive canvas dimensions".into());
    }
    let cols = columns.unwrap_or_else(|| (names.len() as f64).sqrt().ceil() as usize);
    if cols == 0 || cols > names.len() {
        return Err("invalid_columns: columns must be between 1 and the visual count".into());
    }
    let rows = names.len().div_ceil(cols);
    let cell_width = (width - 2.0 * margin - gap * (cols.saturating_sub(1) as f64)) / cols as f64;
    let cell_height = (height - 2.0 * margin - gap * (rows.saturating_sub(1) as f64)) / rows as f64;
    if cell_width <= 0.0 || cell_height <= 0.0 {
        return Err("invalid_layout_spacing: margin and gap leave no space for visuals".into());
    }
    let mut working = doc.clone();
    let mut changes = Vec::with_capacity(names.len());
    let section = &mut sections_mut(&mut working)?[page_index];
    let containers = section
        .get_mut("visualContainers")
        .and_then(Value::as_array_mut)
        .ok_or_else(|| "invalid_visual_containers: expected an array".to_string())?;
    for (index, (name, container)) in names.iter().zip(containers.iter_mut()).enumerate() {
        let x = margin + (index % cols) as f64 * (cell_width + gap);
        let y = margin + (index / cols) as f64 * (cell_height + gap);
        container["x"] = json!(x);
        container["y"] = json!(y);
        container["width"] = json!(cell_width);
        container["height"] = json!(cell_height);
        update_config_position(container, |position| {
            position["x"] = json!(x);
            position["y"] = json!(y);
            position["width"] = json!(cell_width);
            position["height"] = json!(cell_height);
        })?;
        changes.push(json!({"visual": name, "position": {"x": x, "y": y, "width": cell_width, "height": cell_height}}));
    }
    *doc = working;
    Ok(
        json!({"page": page, "columns": cols, "rows": rows, "count": changes.len(), "visuals": changes}),
    )
}

pub fn apply_design_system(
    doc: &mut Value,
    theme: Option<&str>,
    visual_format: Option<&Value>,
    page_background: Option<&Value>,
    pages: Option<&[String]>,
    available_themes: &[Value],
) -> Result<Value, String> {
    if theme.is_none() && visual_format.is_none() && page_background.is_none() {
        return Err(
            "empty_design_system: provide a theme, visual_format, or page_background".into(),
        );
    }
    let mut working = doc.clone();
    let theme_result = theme
        .map(|theme| set_theme(&mut working, theme, available_themes))
        .transpose()?;
    let page_indexes = match pages {
        Some(pages) => {
            if pages.is_empty() {
                return Err("invalid_pages: provide at least one page".into());
            }
            let mut unique = HashSet::new();
            pages
                .iter()
                .map(|page| {
                    let index = find_page_index(&working, page)?;
                    if !unique.insert(index) {
                        return Err(format!("duplicate_page: '{page}' appears more than once"));
                    }
                    Ok(index)
                })
                .collect::<Result<Vec<_>, String>>()?
        }
        None => (0..sections(&working)?.len()).collect(),
    };
    let page_names: Vec<String> = page_indexes
        .iter()
        .map(|index| page_name(&sections(&working)?[*index]).map(str::to_string))
        .collect::<Result<_, _>>()?;
    let mut background_count = 0;
    let mut format_count = 0;
    for page in &page_names {
        if let Some(background) = page_background {
            set_page_background(&mut working, page, background)?;
            background_count += 1;
        }
        if let Some(format) = visual_format {
            if !format.is_object() {
                return Err("invalid_visual_format: format must be an object".into());
            }
            let names = page_visual_names(&working, page, None)?;
            for visual in names {
                set_visual_format(&mut working, Some(page), &visual, format)?;
                format_count += 1;
            }
        }
    }
    *doc = working;
    Ok(
        json!({"theme": theme_result, "pages": page_names, "backgrounds_applied": background_count, "visuals_formatted": format_count}),
    )
}

pub fn generate_mobile_layout(
    doc: &Value,
    page: Option<&str>,
    canvas_width: f64,
    margin: f64,
    gap: f64,
    visual_height: f64,
) -> Result<Value, String> {
    for (value, name) in [
        (canvas_width, "canvas_width"),
        (visual_height, "visual_height"),
    ] {
        if value <= 0.0 {
            return Err(format!("invalid_mobile_layout: {name} must be positive"));
        }
        validate_coordinate(value, name)?;
    }
    if margin < 0.0 || gap < 0.0 || canvas_width <= 2.0 * margin {
        return Err("invalid_mobile_layout: margin/gap are invalid for the canvas width".into());
    }
    validate_coordinate(margin, "margin")?;
    validate_coordinate(gap, "gap")?;
    let page_indexes = match page {
        Some(page) => vec![find_page_index(doc, page)?],
        None => (0..sections(doc)?.len()).collect(),
    };
    let mut pages = Vec::new();
    for page_index in page_indexes {
        let section = &sections(doc)?[page_index];
        let visuals: Vec<Value> = section
            .get("visualContainers")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .enumerate()
            .map(|(index, container)| {
            let config = visual_config(container)?;
            let name = config.get("name").and_then(Value::as_str).map(str::to_string).unwrap_or_else(|| index.to_string());
            let y = margin + index as f64 * (visual_height + gap);
            Ok(json!({"visual": name, "type": config.pointer("/singleVisual/visualType").cloned().unwrap_or(Value::Null), "position": {"x": margin, "y": y, "width": canvas_width - 2.0 * margin, "height": visual_height}}))
        }).collect::<Result<_, String>>()?;
        let content_height = margin * 2.0
            + visuals.len() as f64 * visual_height
            + visuals.len().saturating_sub(1) as f64 * gap;
        pages.push(json!({"name": page_name(section)?, "display_name": page_display_name(section), "visuals": visuals, "content_height": content_height}));
    }
    Ok(
        json!({"schema":"file-tools.mobile-layout.v1", "canvas_width":canvas_width, "margin":margin, "gap":gap, "pages":pages, "applied":false}),
    )
}

pub fn audit_report_accessibility(doc: &Value, page: Option<&str>) -> Result<Value, String> {
    let page_indexes = match page {
        Some(page) => vec![find_page_index(doc, page)?],
        None => (0..sections(doc)?.len()).collect(),
    };
    let mut findings = Vec::new();
    let mut visuals_checked = 0usize;
    for page_index in page_indexes {
        let section = &sections(doc)?[page_index];
        let page_label = page_name(section)?;
        if page_display_name(section).trim().is_empty() {
            findings
                .push(json!({"severity":"medium", "kind":"missing_page_name", "page":page_label}));
        }
        let Some(containers) = section.get("visualContainers").and_then(Value::as_array) else {
            continue;
        };
        for (index, container) in containers.iter().enumerate() {
            visuals_checked += 1;
            let config = match visual_config(container) {
                Ok(config) => config,
                Err(error) => {
                    findings.push(json!({"severity":"high", "kind":"invalid_visual_config", "page":page_label, "visual_index":index, "message":error}));
                    continue;
                }
            };
            let name = config.get("name").and_then(Value::as_str).unwrap_or("");
            let alt_text = container
                .get("altText")
                .and_then(Value::as_str)
                .or_else(|| {
                    config
                        .pointer("/singleVisual/altText")
                        .and_then(Value::as_str)
                })
                .or_else(|| {
                    config
                        .pointer("/singleVisual/description")
                        .and_then(Value::as_str)
                });
            if visual_title(&config).as_deref().is_none_or(str::is_empty)
                && alt_text.is_none_or(str::is_empty)
            {
                findings.push(json!({"severity":"medium", "kind":"missing_visual_label", "page":page_label, "visual":name, "message":"visual has no readable title or alt-text field recognized in Report/Layout"}));
            }
            if let Some(text) = alt_text {
                if text.chars().count() > 500 {
                    findings.push(json!({"severity":"low", "kind":"long_alt_text", "page":page_label, "visual":name, "characters":text.chars().count()}));
                }
            }
        }
    }
    Ok(
        json!({"scope":page.unwrap_or("report"), "visuals_checked":visuals_checked, "finding_count":findings.len(), "findings":findings, "method":"heuristic Report/Layout inspection"}),
    )
}

pub fn audit_report_design(doc: &Value, page: Option<&str>) -> Result<Value, String> {
    let page_indexes = match page {
        Some(page) => vec![find_page_index(doc, page)?],
        None => (0..sections(doc)?.len()).collect(),
    };
    let mut findings = Vec::new();
    let mut canvases = HashSet::<(u64, u64)>::new();
    let mut backgrounds = HashSet::<String>::new();
    let mut layouts = Vec::new();
    for page_index in &page_indexes {
        let section = &sections(doc)?[*page_index];
        let page_label = page_name(section)?;
        if let (Some(width), Some(height)) = (
            section.get("width").and_then(Value::as_f64),
            section.get("height").and_then(Value::as_f64),
        ) {
            canvases.insert((width.to_bits(), height.to_bits()));
        }
        let config = section_config(section)?;
        backgrounds.insert(
            serde_json::to_string(config.get("background").unwrap_or(&Value::Null))
                .unwrap_or_default(),
        );
        layouts.push(validate_report_layout(doc, page_label)?);
        for issue in layouts
            .last()
            .and_then(|layout| layout.get("issues"))
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            findings.push(json!({"kind":"layout_issue", "page":page_label, "detail":issue}));
        }
    }
    if canvases.len() > 1 {
        findings.push(json!({"kind":"inconsistent_canvas_sizes", "severity":"low", "size_variants":canvases.len()}));
    }
    if backgrounds.len() > 1 {
        findings.push(json!({"kind":"inconsistent_page_backgrounds", "severity":"low", "background_variants":backgrounds.len()}));
    }
    for group in find_duplicate_visuals(doc, page)?["duplicate_groups"]
        .as_array()
        .into_iter()
        .flatten()
    {
        findings.push(json!({"kind":"duplicate_visuals", "severity":"medium", "visuals":group}));
    }
    if doc
        .get("theme")
        .and_then(Value::as_str)
        .is_none_or(str::is_empty)
    {
        findings.push(json!({"kind":"theme_not_set", "severity":"low", "message":"report does not name an active theme"}));
    }
    Ok(
        json!({"scope":page.unwrap_or("report"), "page_count":page_indexes.len(), "finding_count":findings.len(), "findings":findings, "layout_checks":layouts.len()}),
    )
}

pub fn export_report_template(
    doc: &Value,
    name: &str,
    pages: Option<&[String]>,
) -> Result<Value, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("invalid_template_name: name cannot be empty".into());
    }
    let indexes = match pages {
        Some(pages) => {
            if pages.is_empty() {
                return Err("invalid_pages: provide at least one page".into());
            }
            let mut seen = HashSet::new();
            pages
                .iter()
                .map(|page| {
                    let index = find_page_index(doc, page)?;
                    if !seen.insert(index) {
                        return Err(format!("duplicate_page: '{page}' appears more than once"));
                    }
                    Ok(index)
                })
                .collect::<Result<Vec<_>, String>>()?
        }
        None => (0..sections(doc)?.len()).collect(),
    };
    let mut page_templates = Vec::with_capacity(indexes.len());
    for index in indexes {
        let section = &sections(doc)?[index];
        let visuals = section
            .get("visualContainers")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let visuals = visuals.iter().enumerate().map(|(index, visual)| {
            let config = visual_config(visual)?;
            let mut container_template = visual.clone();
            if let Some(object) = container_template.as_object_mut() {
                object.remove("id");
            }
            Ok(json!({"name":config.get("name").cloned().unwrap_or(json!(format!("visual_{index}"))), "type":config.pointer("/singleVisual/visualType").cloned().unwrap_or(Value::Null), "template":container_template}))
        }).collect::<Result<Vec<_>, String>>()?;
        let config = section_config(section)?;
        page_templates.push(json!({"display_name":page_display_name(section), "width":section.get("width").cloned().unwrap_or(Value::Null), "height":section.get("height").cloned().unwrap_or(Value::Null), "background":config.get("background").cloned().unwrap_or(Value::Null), "filters":page_filters(section)?, "visuals":visuals}));
    }
    Ok(
        json!({"schema":"file-tools.report-template.v1", "name":name, "source_page_count":page_templates.len(), "pages":page_templates}),
    )
}

pub fn generate_report_from_template(
    doc: &mut Value,
    source_page: &str,
    template: &Value,
) -> Result<Value, String> {
    if template.get("schema").and_then(Value::as_str) != Some("file-tools.report-template.v1") {
        return Err("invalid_report_template: unsupported or missing schema".into());
    }
    let pages = template
        .get("pages")
        .and_then(Value::as_array)
        .ok_or("invalid_report_template: pages must be an array")?;
    if pages.is_empty() {
        return Err("invalid_report_template: pages cannot be empty".into());
    }
    let mut working = doc.clone();
    let mut generated = Vec::with_capacity(pages.len());
    for (index, page_template) in pages.iter().enumerate() {
        let mut spec = page_template.clone();
        if let Some(visuals) = spec.get_mut("visuals").and_then(Value::as_array_mut) {
            for visual in visuals {
                // Imported templates can be generated in the same report as their source.
                // Let the legacy visual name allocator produce collision-free names.
                visual["name"] = Value::Null;
            }
        }
        generated.push(
            generate_report_page_inner(&mut working, source_page, &spec)
                .map_err(|error| format!("template_page_failed: index {index}: {error}"))?,
        );
    }
    order_generated_pages(&mut working, source_page, &generated)?;
    *doc = working;
    Ok(
        json!({"template":template.get("name"), "page_count":generated.len(), "pages":generated, "atomic":true}),
    )
}
