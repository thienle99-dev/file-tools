//! Report-level analysis and documentation helpers built on Report/Layout primitives.
use super::common::{available_themes, layout_doc, MAX_THEME_BYTES};
use crate::features::prelude::*;
use crate::features::report::{
    audit_report_design, bookmarks, dependencies, get_visual_format, list_pages, list_visuals,
    theme_info, visual_fields,
};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ReportScope {
    session_id: String,
    page: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct DocumentParams {
    session_id: String,
    output_path: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ThemeParams {
    action: String,
    session_id: Option<String>,
    theme_name: Option<String>,
    base_theme: Option<String>,
    theme_json: Option<Value>,
    output_path: Option<String>,
    dry_run: Option<bool>,
}

fn validate_theme(theme: &Value) -> Result<(), String> {
    let object = theme
        .as_object()
        .ok_or_else(|| "invalid_theme: expected a JSON object".to_string())?;
    if !object
        .get("name")
        .and_then(Value::as_str)
        .is_some_and(|value| !value.trim().is_empty())
    {
        return Err("invalid_theme_name: Power BI themes require a non-empty name".into());
    }
    if let Some(colors) = object.get("dataColors") {
        if !colors
            .as_array()
            .is_some_and(|values| values.iter().all(Value::is_string))
        {
            return Err("invalid_theme_dataColors: expected an array of color strings".into());
        }
    }
    if let Some(styles) = object.get("visualStyles") {
        if !styles.is_object() {
            return Err("invalid_theme_visualStyles: expected an object".into());
        }
    }
    if let Some(text_classes) = object.get("textClasses") {
        if !text_classes.is_object() {
            return Err("invalid_theme_textClasses: expected an object".into());
        }
    }
    Ok(())
}

fn deep_merge(base: &mut Value, patch: &Value) {
    match (base, patch) {
        (Value::Object(base), Value::Object(patch)) => {
            for (key, value) in patch {
                deep_merge(base.entry(key.clone()).or_insert(Value::Null), value);
            }
        }
        (base, patch) => *base = patch.clone(),
    }
}

fn read_theme_component(
    server: &FileToolsServer,
    session: &str,
    themes: &[Value],
    name: &str,
) -> Result<(String, Value), String> {
    let path = themes
        .iter()
        .find(|theme| {
            theme
                .get("name")
                .and_then(Value::as_str)
                .is_some_and(|n| n.eq_ignore_ascii_case(name))
        })
        .and_then(|theme| theme.get("path"))
        .and_then(Value::as_str)
        .ok_or_else(|| format!("theme_not_found: {name}"))?
        .to_string();
    let bytes = server
        .pbix
        .read_component_bytes(session, &path, MAX_THEME_BYTES)?;
    let theme =
        serde_json::from_slice(&bytes).map_err(|error| format!("invalid_theme_json: {error}"))?;
    Ok((path, theme))
}

fn collect_style_values(value: &Value, values: &mut BTreeMap<String, BTreeSet<String>>) {
    match value {
        Value::Object(object) => {
            for (key, item) in object {
                let lower = key.to_ascii_lowercase();
                let category = if lower.contains("fontfamily") || lower == "fontface" {
                    Some("font_family")
                } else if lower.contains("fontsize") {
                    Some("font_size")
                } else if lower.contains("color") || lower == "fill" {
                    Some("color")
                } else {
                    None
                };
                if let Some(category) = category {
                    let value = item
                        .as_str()
                        .map(str::to_owned)
                        .or_else(|| item.as_number().map(ToString::to_string));
                    if let Some(value) = value {
                        values
                            .entry(category.to_string())
                            .or_default()
                            .insert(value);
                    }
                }
                collect_style_values(item, values);
            }
        }
        Value::Array(items) => {
            for item in items {
                collect_style_values(item, values);
            }
        }
        _ => {}
    }
}

fn page_spacing(doc: &Value, page: Option<&str>) -> Result<Vec<Value>, String> {
    let pages = list_pages(doc)?["pages"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let mut result = Vec::new();
    for page_info in pages {
        let name = page_info["name"].as_str().unwrap_or("");
        if page.is_some_and(|scope| !scope.eq_ignore_ascii_case(name)) {
            continue;
        }
        let visuals = list_visuals(doc, Some(name))?["visuals"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        let mut positions = visuals
            .iter()
            .filter_map(|visual| {
                let position = visual.get("position")?;
                Some((
                    position.get("x")?.as_f64()?,
                    position.get("y")?.as_f64()?,
                    position.get("width")?.as_f64()?,
                    position.get("height")?.as_f64()?,
                ))
            })
            .collect::<Vec<_>>();
        positions.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.0.total_cmp(&b.0)));
        let mut horizontal = BTreeSet::new();
        let mut vertical = BTreeSet::new();
        for pair in positions.windows(2) {
            let (x1, y1, w1, h1) = pair[0];
            let (x2, y2, _, _) = pair[1];
            if (y1 - y2).abs() <= 1.0 {
                let gap = (x2 - (x1 + w1)).round() as i64;
                if gap >= 0 {
                    horizontal.insert(gap);
                }
            }
            if (x1 - x2).abs() <= 1.0 {
                let gap = (y2 - (y1 + h1)).round() as i64;
                if gap >= 0 {
                    vertical.insert(gap);
                }
            }
        }
        result.push(json!({"page":name,"horizontal_gap_variants_px":horizontal,"vertical_gap_variants_px":vertical}));
    }
    Ok(result)
}

fn md_cell(value: &str) -> String {
    value.replace('|', "\\|").replace('\n', " ")
}

#[tool_router(router = tool_router_report_assistant, vis = "pub(crate)")]
impl FileToolsServer {
    #[tool(
        description = "Audit report layout plus color, font-family, font-size, and visual-spacing consistency signals. Findings are heuristic; palette variation can be intentional."
    )]
    async fn powerbi_report_consistency(
        &self,
        Parameters(p): Parameters<ReportScope>,
    ) -> Json<Value> {
        let result = (|| {
            let doc = layout_doc(&self.pbix, &p.session_id)?;
            let mut values = BTreeMap::new();
            let visuals = list_visuals(&doc, p.page.as_deref())?["visuals"]
                .as_array()
                .cloned()
                .unwrap_or_default();
            for visual in &visuals {
                let page = visual.get("page").and_then(Value::as_str);
                let name = visual.get("name").and_then(Value::as_str);
                if let Some(name) = name {
                    if let Ok(format) = get_visual_format(&doc, page, name) {
                        collect_style_values(&format, &mut values);
                    }
                }
            }
            let layout = audit_report_design(&doc, p.page.as_deref())?;
            let spacing = page_spacing(&doc, p.page.as_deref())?;
            let variants = values
                .iter()
                .map(|(category, values)| json!({"category":category,"distinct_values":values,"variant_count":values.len()}))
                .collect::<Vec<_>>();
            let mut findings = Vec::new();
            for (category, severity, message) in [
                (
                    "font_family",
                    "warning",
                    "Multiple font families appear in visual formatting.",
                ),
                (
                    "font_size",
                    "info",
                    "Multiple font sizes appear in visual formatting.",
                ),
            ] {
                if let Some(values) = values.get(category).filter(|values| values.len() > 1) {
                    findings.push(json!({"kind":format!("inconsistent_{category}"),"severity":severity,"values":values,"message":message}));
                }
            }
            for page_spacing in &spacing {
                for (axis, key) in [
                    ("horizontal", "horizontal_gap_variants_px"),
                    ("vertical", "vertical_gap_variants_px"),
                ] {
                    if page_spacing
                        .get(key)
                        .and_then(Value::as_array)
                        .is_some_and(|gaps| gaps.len() > 2)
                    {
                        findings.push(json!({"kind":"spacing_variants","severity":"info","page":page_spacing.get("page"),"axis":axis,"gaps_px":page_spacing.get(key)}));
                    }
                }
            }
            Ok(json!({
                "scope":p.page.as_deref().unwrap_or("report"),
                "layout_audit":layout,
                "style_variants":variants,
                "visual_spacing":spacing,
                "consistency_findings":findings,
                "limitations":"Style values are read from compatible legacy visual formatting buckets. Multiple colors, font sizes, or gaps are signals for review, not proof of inconsistency; PBIR is not supported by Report/Layout tools."
            }))
        })();
        archive_result(result)
    }

    #[tool(
        description = "Read, validate, create, or edit a Power BI theme JSON. New themes are returned or written only to output_path; editing an embedded theme previews by default and applies to the PBIX only with dry_run=false."
    )]
    async fn powerbi_theme_manager(&self, Parameters(p): Parameters<ThemeParams>) -> Json<Value> {
        let result = (|| match p.action.as_str() {
            "read" => {
                let session = p.session_id.as_deref().ok_or("session_id_required")?;
                let doc = layout_doc(&self.pbix, session)?;
                let themes = available_themes(&self.pbix, session)?;
                let info = theme_info(&doc, &themes)?;
                if let Some(name) = p.theme_name.as_deref() {
                    let (path, theme) = read_theme_component(self, session, &themes, name)?;
                    Ok(
                        json!({"theme_info":info,"theme_name":name,"component":path,"theme_json":theme}),
                    )
                } else {
                    Ok(json!({"theme_info":info,"available_themes":themes}))
                }
            }
            "validate" => {
                let theme = p.theme_json.as_ref().ok_or("theme_json_required")?;
                validate_theme(theme)?;
                Ok(
                    json!({"valid":true,"theme_json":theme,"limitations":"Checks the required theme name and basic object shapes only; Power BI's complete theme schema is not embedded."}),
                )
            }
            "create" => {
                let mut theme = p.theme_json.clone().ok_or("theme_json_required")?;
                if !theme.is_object() {
                    return Err("invalid_theme: expected a JSON object".into());
                }
                if let Some(name) = p.theme_name.as_deref() {
                    theme["name"] = json!(name);
                }
                validate_theme(&theme)?;
                let serialized = serde_json::to_string_pretty(&theme).map_err(|e| e.to_string())?;
                if let Some(path) = p.output_path.as_deref() {
                    crate::features::structured::write_text(
                        self.coordinator(),
                        std::path::Path::new(path),
                        &serialized,
                    )?;
                    Ok(
                        json!({"created":true,"output_path":path,"theme_json":theme,"embedded_in_pbix":false}),
                    )
                } else {
                    Ok(
                        json!({"created":false,"preview":true,"theme_json":theme,"note":"Pass output_path to write the JSON theme file."}),
                    )
                }
            }
            "edit" => {
                let session = p.session_id.as_deref().ok_or("session_id_required")?;
                let theme_name = p
                    .base_theme
                    .as_deref()
                    .or(p.theme_name.as_deref())
                    .ok_or("base_theme_or_theme_name_required")?;
                let patch = p.theme_json.as_ref().ok_or("theme_json_required")?;
                let themes = available_themes(&self.pbix, session)?;
                let kind = themes
                    .iter()
                    .find(|theme| {
                        theme
                            .get("name")
                            .and_then(Value::as_str)
                            .is_some_and(|n| n.eq_ignore_ascii_case(theme_name))
                    })
                    .and_then(|theme| theme.get("kind"))
                    .and_then(Value::as_str);
                if kind != Some("custom") {
                    return Err(format!(
                        "theme_not_editable: '{theme_name}' is not a custom embedded theme"
                    ));
                }
                let (component, mut base) =
                    read_theme_component(self, session, &themes, theme_name)?;
                deep_merge(&mut base, patch);
                validate_theme(&base)?;
                let serialized = serde_json::to_vec_pretty(&base).map_err(|e| e.to_string())?;
                let dry_run = p.dry_run.unwrap_or(true);
                let pbix_result =
                    if dry_run {
                        None
                    } else {
                        let output = base.clone();
                        Some(self.pbix
                        .update_component(session, &component, MAX_THEME_BYTES, |_| {
                            Ok((
                                serialized.clone(),
                                json!({"updated":true,"component":component,"theme_json":output}),
                            ))
                        })?)
                    };
                if let Some(path) = p.output_path.as_deref() {
                    let text = String::from_utf8(serialized.clone()).map_err(|e| e.to_string())?;
                    crate::features::structured::write_text(
                        self.coordinator(),
                        std::path::Path::new(path),
                        &text,
                    )?;
                }
                Ok(
                    json!({"dry_run":dry_run,"applied_to_pbix":!dry_run,"component":component,"output_path":p.output_path,"theme_json":base,"pbix_result":pbix_result,"note":"PBIX theme updates apply only to the in-memory session package."}),
                )
            }
            _ => Err("invalid_action: use read, validate, create, or edit".into()),
        })();
        archive_result(result)
    }

    #[tool(
        description = "Generate a Markdown report document covering pages, visuals, field mappings, filters, bookmarks, theme, and summary dependencies. Writes only when output_path is provided."
    )]
    async fn powerbi_report_documenter(
        &self,
        Parameters(p): Parameters<DocumentParams>,
    ) -> Json<Value> {
        let result = (|| {
            let doc = layout_doc(&self.pbix, &p.session_id)?;
            let pages = list_pages(&doc)?["pages"]
                .as_array()
                .cloned()
                .unwrap_or_default();
            let dependencies = dependencies(&doc)?;
            let bookmarks = bookmarks(&doc)?;
            let themes = available_themes(&self.pbix, &p.session_id)?;
            let theme = theme_info(&doc, &themes)?;
            let mut markdown = String::from("# Power BI report documentation\n\n");
            markdown.push_str(&format!(
                "- Pages: {}\n- Visuals: {}\n- Fields: {}\n- Bookmarks: {}\n\n",
                dependencies
                    .pointer("/summary/pages")
                    .and_then(Value::as_u64)
                    .unwrap_or(0),
                dependencies
                    .pointer("/summary/visuals")
                    .and_then(Value::as_u64)
                    .unwrap_or(0),
                dependencies
                    .pointer("/summary/fields")
                    .and_then(Value::as_u64)
                    .unwrap_or(0),
                bookmarks.get("count").and_then(Value::as_u64).unwrap_or(0)
            ));
            markdown.push_str(&format!(
                "- Active theme: {}\n\n",
                theme
                    .get("active")
                    .and_then(Value::as_str)
                    .unwrap_or("Not identified")
            ));
            for page in pages {
                let name = page.get("name").and_then(Value::as_str).unwrap_or("");
                let display = page
                    .get("display_name")
                    .and_then(Value::as_str)
                    .unwrap_or(name);
                let page_doc = crate::features::report::get_page(&doc, name)?;
                markdown.push_str(&format!(
                    "## {}\n\nCanvas: {} × {} px. Visuals: {}. Filters: {}.\n\n",
                    md_cell(display),
                    page_doc.get("width").and_then(Value::as_f64).unwrap_or(0.0),
                    page_doc
                        .get("height")
                        .and_then(Value::as_f64)
                        .unwrap_or(0.0),
                    page_doc
                        .get("visual_count")
                        .and_then(Value::as_u64)
                        .unwrap_or(0),
                    page_doc
                        .get("filters")
                        .and_then(Value::as_array)
                        .map_or(0, Vec::len)
                ));
                if let Some(visuals) = page_doc.get("visuals").and_then(Value::as_array) {
                    markdown.push_str("| Visual | Type | Title | Fields |\n|---|---|---|---|\n");
                    for visual in visuals {
                        let visual_name = visual.get("name").and_then(Value::as_str).unwrap_or("");
                        let mapping = visual_fields(&doc, Some(name), visual_name)
                            .unwrap_or(json!({"fields":[]}));
                        let fields = mapping
                            .get("fields")
                            .and_then(Value::as_array)
                            .into_iter()
                            .flatten()
                            .filter_map(|field| field.get("name").and_then(Value::as_str))
                            .collect::<Vec<_>>()
                            .join(", ");
                        markdown.push_str(&format!(
                            "| {} | {} | {} | {} |\n",
                            md_cell(visual_name),
                            md_cell(visual.get("type").and_then(Value::as_str).unwrap_or("")),
                            md_cell(visual.get("title").and_then(Value::as_str).unwrap_or("")),
                            md_cell(&fields)
                        ));
                    }
                    markdown.push('\n');
                }
                if let Some(filters) = page_doc
                    .get("filters")
                    .and_then(Value::as_array)
                    .filter(|a| !a.is_empty())
                {
                    markdown.push_str("Page filters:\n\n");
                    for filter in filters {
                        markdown.push_str(&format!("- `{}`\n", md_cell(&filter.to_string())));
                    }
                    markdown.push('\n');
                }
            }
            if let Some(items) = bookmarks
                .get("bookmarks")
                .and_then(Value::as_array)
                .filter(|a| !a.is_empty())
            {
                markdown.push_str("## Bookmarks\n\n");
                for bookmark in items {
                    markdown.push_str(&format!(
                        "- {}\n",
                        md_cell(
                            bookmark
                                .get("name")
                                .and_then(Value::as_str)
                                .unwrap_or("(unnamed)")
                        )
                    ));
                }
                markdown.push('\n');
            }
            if let Some(path) = p.output_path.as_deref() {
                crate::features::structured::write_text(
                    self.coordinator(),
                    std::path::Path::new(path),
                    &markdown,
                )?;
            }
            Ok(
                json!({"markdown":markdown,"written":p.output_path,"summary":dependencies.get("summary")}),
            )
        })();
        archive_result(result)
    }
}

pub(crate) fn router() -> rmcp::handler::server::router::tool::ToolRouter<FileToolsServer> {
    FileToolsServer::tool_router_report_assistant()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn validates_and_merges_theme_json() {
        let mut base = json!({"name":"base","dataColors":["#000000"],"visualStyles":{"*":{"*":{"fontSize":10}}}});
        let patch =
            json!({"dataColors":["#ffffff"],"visualStyles":{"*":{"*":{"fontFamily":"Aptos"}}}});
        deep_merge(&mut base, &patch);
        validate_theme(&base).unwrap();
        assert_eq!(base["dataColors"][0], "#ffffff");
        assert_eq!(base.pointer("/visualStyles/*/*/fontSize"), Some(&json!(10)));
        assert!(validate_theme(&json!({"unrecognized":true})).is_err());
    }

    #[test]
    fn collects_style_tokens_for_consistency_checks() {
        let mut values = BTreeMap::new();
        collect_style_values(
            &json!({"objects":{"title":{"fontFamily":"Aptos","fontSize":12,"color":"#112233"}}}),
            &mut values,
        );
        assert!(values["font_family"].contains("Aptos"));
        assert!(values["font_size"].contains("12"));
        assert!(values["color"].contains("#112233"));
    }
}
