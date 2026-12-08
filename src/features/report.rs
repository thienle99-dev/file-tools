//! Legacy Power BI report layout editing.
//!
//! PBIX packages store the report layout in the `Report/Layout` entry as
//! UTF-16LE JSON. The document has `sections` (pages), stringified section
//! `filters`/`config`, visual containers with stringified `config`, `query`
//! and `filters`, and bookmarks inside the report `config` string.
//!
//! All functions here operate on a parsed `serde_json::Value`; the MCP adapter
//! handles reading and atomically writing the package entry.

use std::collections::{BTreeMap, HashMap, HashSet};

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{json, Map, Value};

pub(crate) mod tools;

pub fn registrations() -> Vec<crate::server::ToolRegistration> {
    crate::server::registrations_for(
        tools::router()
            .list_all()
            .into_iter()
            .map(|tool| tool.name.to_string()),
        "report",
    )
}

pub const LAYOUT_COMPONENT: &str = "Report/Layout";
/// Guard against a hostile layout nesting more pages than we can reasonably
/// expose in one response.
pub const MAX_PAGES: usize = 500;
pub const MAX_VISUALS_PER_PAGE: usize = 5_000;

/* ------------------------------------------------------------------------- */
/* Parameters                                                                 */
/* ------------------------------------------------------------------------- */

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ReportSessionParams {
    pub session_id: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ReportPageParams {
    pub session_id: String,
    /// Page internal name or display name.
    pub page: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ResizeReportPageParams {
    pub session_id: String,
    pub page: String,
    pub width: f64,
    pub height: f64,
    pub dry_run: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SetPageBackgroundParams {
    pub session_id: String,
    pub page: String,
    /// Power BI-compatible raw `section.config.background` value.
    pub background: Value,
    pub dry_run: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SnapVisualsToGridParams {
    pub session_id: String,
    pub page: String,
    /// Visual names or page-scoped indexes. Omit to include every visual.
    pub visuals: Option<Vec<String>>,
    pub grid_size: f64,
    pub dry_run: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct EqualizeVisualSizesParams {
    pub session_id: String,
    pub page: String,
    pub visuals: Vec<String>,
    /// Missing dimensions use the first visual's corresponding dimension.
    pub width: Option<f64>,
    pub height: Option<f64>,
    pub dry_run: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SetVisualSpacingParams {
    pub session_id: String,
    pub page: String,
    pub visuals: Vec<String>,
    /// `horizontal` or `vertical`; the first visual anchors the sequence.
    pub direction: String,
    pub spacing: f64,
    pub start_x: Option<f64>,
    pub start_y: Option<f64>,
    pub dry_run: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct FitVisualsToPageParams {
    pub session_id: String,
    pub page: String,
    /// Visual names or page-scoped indexes. Omit to include every visual.
    pub visuals: Option<Vec<String>>,
    pub margin: Option<f64>,
    pub dry_run: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct CreateLayoutTemplateParams {
    pub session_id: String,
    pub page: String,
    pub name: String,
    /// Visual names or page-scoped indexes. Omit to include every visual.
    pub visuals: Option<Vec<String>>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ApplyLayoutTemplateParams {
    pub session_id: String,
    pub page: String,
    /// Template returned by `create_layout_template`.
    pub template: Value,
    /// Scale coordinates and dimensions proportionally to the target canvas.
    pub scale_to_page: Option<bool>,
    pub dry_run: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ValidateReportLayoutParams {
    pub session_id: String,
    pub page: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct RenderReportWireframeParams {
    pub session_id: String,
    pub page: String,
    pub include_labels: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct RenameReportPageParams {
    pub session_id: String,
    pub page: String,
    pub display_name: String,
    /// Preview only unless explicitly set to false. Defaults to true.
    pub dry_run: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ReorderReportPagesParams {
    pub session_id: String,
    /// Page names/display names in the new order. Every page must appear once.
    pub order: Vec<String>,
    /// Preview only unless explicitly set to false. Defaults to true.
    pub dry_run: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct DuplicateReportPageParams {
    pub session_id: String,
    pub page: String,
    /// Defaults to "<original> (copy)".
    pub display_name: Option<String>,
    /// Preview only unless explicitly set to false. Defaults to true.
    pub dry_run: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct DeleteReportPageParams {
    pub session_id: String,
    pub page: String,
    /// Preview only unless explicitly set to false. Defaults to true.
    pub dry_run: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ListReportVisualsParams {
    pub session_id: String,
    /// Optional page filter; omit to list every page.
    pub page: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ReportVisualParams {
    pub session_id: String,
    /// Visual name from `config.name`, or a 0-based index when `page` is set.
    pub visual: String,
    pub page: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SetVisualPositionParams {
    pub session_id: String,
    pub visual: String,
    pub page: Option<String>,
    pub x: f64,
    pub y: f64,
    /// Preview only unless explicitly set to false. Defaults to true.
    pub dry_run: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ResizeVisualParams {
    pub session_id: String,
    pub visual: String,
    pub page: Option<String>,
    pub width: f64,
    pub height: f64,
    /// Preview only unless explicitly set to false. Defaults to true.
    pub dry_run: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct UpdateVisualTitleParams {
    pub session_id: String,
    pub visual: String,
    pub page: Option<String>,
    pub title: String,
    /// Show or hide the visual title. Defaults to `true`.
    pub show: Option<bool>,
    /// Preview only unless explicitly set to false. Defaults to true.
    pub dry_run: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct UpdateVisualPropertiesParams {
    pub session_id: String,
    pub visual: String,
    pub page: Option<String>,
    /// Object deep-merged into the visual properties.
    pub properties: Value,
    /// JSON Pointer inside the visual config. Defaults to `/singleVisual` and
    /// must stay under `/singleVisual`.
    pub path: Option<String>,
    /// Preview only unless explicitly set to false. Defaults to true.
    pub dry_run: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct VisualFormatTargetParams {
    pub session_id: String,
    pub visual: String,
    pub page: Option<String>,
    pub dry_run: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SetVisualFormatParams {
    pub session_id: String,
    pub visual: String,
    pub page: Option<String>,
    /// Compatible legacy `singleVisual` formatting properties.
    pub format: Value,
    pub dry_run: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct CopyVisualFormatParams {
    pub session_id: String,
    pub source_visual: String,
    pub source_page: Option<String>,
    pub target_visual: String,
    pub target_page: Option<String>,
    pub dry_run: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct VisualFormatBucketParams {
    pub session_id: String,
    pub visual: String,
    pub page: Option<String>,
    /// Compatible properties for the selected legacy visual formatting bucket.
    pub properties: Value,
    pub dry_run: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SetVisualAxesParams {
    pub session_id: String,
    pub visual: String,
    pub page: Option<String>,
    pub x_axis: Option<Value>,
    pub y_axis: Option<Value>,
    pub dry_run: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct BatchFormatVisualsParams {
    pub session_id: String,
    pub page: Option<String>,
    pub visuals: Vec<String>,
    /// Formatting object deep-merged into each visual's `singleVisual`.
    pub format: Value,
    pub dry_run: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct CreateVisualParams {
    pub session_id: String,
    pub page: String,
    /// Complete visual-container object copied from a compatible legacy layout.
    pub template: Value,
    pub name: Option<String>,
    pub x: Option<f64>,
    pub y: Option<f64>,
    pub dry_run: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct DeleteVisualParams {
    pub session_id: String,
    pub visual: String,
    pub page: Option<String>,
    pub dry_run: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct DuplicateVisualParams {
    pub session_id: String,
    pub visual: String,
    pub page: Option<String>,
    pub new_name: Option<String>,
    pub offset_x: Option<f64>,
    pub offset_y: Option<f64>,
    pub dry_run: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct CopyVisualToPageParams {
    pub session_id: String,
    pub visual: String,
    pub source_page: Option<String>,
    pub target_page: String,
    pub new_name: Option<String>,
    pub offset_x: Option<f64>,
    pub offset_y: Option<f64>,
    pub dry_run: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ChangeVisualTypeParams {
    pub session_id: String,
    pub visual: String,
    pub page: Option<String>,
    pub visual_type: String,
    pub dry_run: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SetVisualFieldsParams {
    pub session_id: String,
    pub visual: String,
    pub page: Option<String>,
    /// Complete `singleVisual.projections` object for the target visual.
    pub projections: Value,
    /// Complete semantic query used by the visual. The adapter serializes it
    /// back into the legacy layout's stringified query field.
    pub query: Value,
    pub dry_run: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SetVisualSortParams {
    pub session_id: String,
    pub visual: String,
    pub page: Option<String>,
    /// Complete `Query.OrderBy` array using the legacy semantic-query shape.
    pub order_by: Value,
    pub dry_run: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SetVisualVisibilityParams {
    pub session_id: String,
    pub visual: String,
    pub page: Option<String>,
    pub visible: bool,
    pub dry_run: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SetVisualZOrderParams {
    pub session_id: String,
    pub visual: String,
    pub page: Option<String>,
    pub z: i64,
    pub dry_run: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct GroupVisualsParams {
    pub session_id: String,
    pub page: String,
    pub visuals: Vec<String>,
    pub group_id: Option<String>,
    pub dry_run: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct UngroupVisualsParams {
    pub session_id: String,
    pub page: String,
    pub visuals: Vec<String>,
    pub dry_run: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct LockVisualsParams {
    pub session_id: String,
    pub page: String,
    pub visuals: Vec<String>,
    pub locked: bool,
    pub dry_run: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct GetReportFiltersParams {
    pub session_id: String,
    /// `report` (default), `page`, `visual`, or `all`.
    pub scope: Option<String>,
    pub page: Option<String>,
    pub visual: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct UpdateReportFiltersParams {
    pub session_id: String,
    /// `report`, `page`, or `visual`.
    pub scope: String,
    /// Filter array, stored back as the layout's stringified `filters`.
    pub filters: Value,
    pub page: Option<String>,
    pub visual: Option<String>,
    /// Preview only unless explicitly set to false. Defaults to true.
    pub dry_run: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct AddReportFilterParams {
    pub session_id: String,
    pub filter: Value,
    pub dry_run: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct RemoveReportFilterParams {
    pub session_id: String,
    /// Match the filter's `name` or `Name` property.
    pub filter_name: Option<String>,
    /// Zero-based report-filter index. Provide this or `filter_name`.
    pub index: Option<usize>,
    pub dry_run: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SetPageFiltersParams {
    pub session_id: String,
    pub page: String,
    pub filters: Value,
    pub dry_run: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SetVisualFiltersParams {
    pub session_id: String,
    pub page: String,
    pub visual: String,
    pub filters: Value,
    pub dry_run: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ClearFiltersParams {
    pub session_id: String,
    /// `report`, `page`, `visual`, or `all`.
    pub scope: String,
    pub page: Option<String>,
    pub visual: Option<String>,
    pub dry_run: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct GetVisualInteractionsParams {
    pub session_id: String,
    pub page: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SetVisualInteractionsParams {
    pub session_id: String,
    pub page: String,
    /// Complete page `visualInteractions` array with source, target and type.
    pub interactions: Value,
    pub dry_run: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct GetSlicerSyncParams {
    pub session_id: String,
    pub page: String,
    pub visual: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SlicerSyncTarget {
    pub page: String,
    pub visual: String,
    /// Optional page-specific visibility for this slicer copy.
    pub visible: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SetSlicerSyncParams {
    pub session_id: String,
    pub group_name: String,
    pub slicers: Vec<SlicerSyncTarget>,
    pub field_changes: Option<bool>,
    pub filter_changes: Option<bool>,
    pub dry_run: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SetDrillthroughFieldsParams {
    pub session_id: String,
    pub page: String,
    /// Complete legacy drillthrough filter array for the target page.
    pub fields: Value,
    /// Complete pod/binding object; `boundSection` must match this page.
    pub pod: Value,
    pub dry_run: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct FindFieldReferencesParams {
    pub session_id: String,
    /// Field name such as `Sales.Amount` or a query reference such as `Sum(Sales.Amount)`.
    pub field: String,
    pub page: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ReplaceFieldReferencesParams {
    pub session_id: String,
    /// Exact field/query reference to replace, such as `Sales.Amount`.
    pub from_field: String,
    /// Replacement field/query reference, such as `Sales.NetAmount`.
    pub to_field: String,
    pub page: Option<String>,
    pub dry_run: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ReplaceMeasureReferencesParams {
    pub session_id: String,
    /// Exact measure reference, such as `Sales.Total`.
    pub from_measure: String,
    /// Replacement measure reference, such as `Sales.NetTotal`.
    pub to_measure: String,
    pub page: Option<String>,
    pub dry_run: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct VisualRename {
    pub page: String,
    /// Existing visual name or page-scoped index.
    pub visual: String,
    pub new_name: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct RenameVisualsBatchParams {
    pub session_id: String,
    pub renames: Vec<VisualRename>,
    pub dry_run: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct FindDuplicateVisualsParams {
    pub session_id: String,
    pub page: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct FindBrokenReferencesParams {
    pub session_id: String,
    /// Model schema: `{ "tables": [{ "name": "Sales", "columns": [], "measures": [] }] }`.
    pub model_schema: Value,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct FindOrphanResourcesParams {
    pub session_id: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct VisualDependenciesParams {
    pub session_id: String,
    pub page: String,
    pub visual: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct PageDependenciesParams {
    pub session_id: String,
    pub page: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct BatchReportOperationsParams {
    pub session_id: String,
    /// Ordered operations. `operation` is replace_field_references, replace_measure_references, or rename_visuals_batch; arguments use that tool's parameters except session_id and dry_run.
    pub operations: Vec<Value>,
    pub dry_run: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct GenerateReportPageParams {
    pub session_id: String,
    /// Existing page used as the legacy structural seed; its visuals and filters are cleared.
    pub source_page: String,
    /// `{display_name, width?, height?, background?, filters?, visuals:[{template,name?,x?,y?}]}`.
    pub spec: Value,
    pub dry_run: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct GenerateDashboardParams {
    pub session_id: String,
    /// Existing page used as a structural seed for each generated page.
    pub source_page: String,
    /// Ordered array of page specifications accepted by generate_report_page.
    pub pages: Vec<Value>,
    pub dry_run: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct RecommendVisualTypesParams {
    pub columns: Vec<Value>,
    pub intent: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct OptimizeReportLayoutParams {
    pub session_id: String,
    pub page: String,
    pub columns: Option<usize>,
    pub margin: Option<f64>,
    pub gap: Option<f64>,
    pub dry_run: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ApplyDesignSystemParams {
    pub session_id: String,
    pub theme: Option<String>,
    /// Compatible legacy visual formatting object merged into every visual.
    pub visual_format: Option<Value>,
    /// Power BI-compatible section.config.background array applied to selected pages.
    pub page_background: Option<Value>,
    pub pages: Option<Vec<String>>,
    pub dry_run: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct GenerateMobileLayoutParams {
    pub session_id: String,
    pub page: Option<String>,
    pub canvas_width: Option<f64>,
    pub margin: Option<f64>,
    pub gap: Option<f64>,
    pub visual_height: Option<f64>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct AuditReportParams {
    pub session_id: String,
    pub page: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ExportReportTemplateParams {
    pub session_id: String,
    pub name: String,
    pub pages: Option<Vec<String>>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct GenerateReportFromTemplateParams {
    pub session_id: String,
    /// Existing page used as the structural seed for each generated page.
    pub source_page: String,
    pub template: Value,
    pub dry_run: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SetReportThemeParams {
    pub session_id: String,
    /// Theme name found in `get_report_theme.available`.
    pub theme: String,
    /// Preview only unless explicitly set to false. Defaults to true.
    pub dry_run: Option<bool>,
}

/* ------------------------------------------------------------------------- */
/* Encoding                                                                   */
/* ------------------------------------------------------------------------- */

/// Decode a `Report/Layout` payload. Legacy PBIX uses UTF-16LE without a BOM;
/// PBIR-legacy extracted files may be UTF-8. A BOM wins when present.
pub fn decode_layout(bytes: &[u8]) -> Result<String, String> {
    if bytes.starts_with(&[0xFF, 0xFE]) {
        return decode_utf16(&bytes[2..], true);
    }
    if bytes.starts_with(&[0xFE, 0xFF]) {
        return decode_utf16(&bytes[2..], false);
    }
    let sample = &bytes[..bytes.len().min(64)];
    let even_zero = sample.iter().step_by(2).filter(|b| **b == 0).count();
    let odd_zero = sample
        .iter()
        .skip(1)
        .step_by(2)
        .filter(|b| **b == 0)
        .count();
    if odd_zero >= 2 && odd_zero > even_zero {
        return decode_utf16(bytes, true);
    }
    if even_zero >= 2 && even_zero > odd_zero {
        return decode_utf16(bytes, false);
    }
    String::from_utf8(bytes.to_vec()).map_err(|e| format!("invalid_layout_encoding: {e}"))
}

fn decode_utf16(bytes: &[u8], little_endian: bool) -> Result<String, String> {
    if !bytes.len().is_multiple_of(2) {
        return Err("invalid_layout_encoding: UTF-16 payload has an odd length".into());
    }
    let units = bytes.as_chunks::<2>().0.iter().map(|pair| {
        if little_endian {
            u16::from_le_bytes([pair[0], pair[1]])
        } else {
            u16::from_be_bytes([pair[0], pair[1]])
        }
    });
    String::from_utf16(&units.collect::<Vec<_>>())
        .map_err(|e| format!("invalid_layout_encoding: {e}"))
}

/// Encode back to the encoding PBIX expects for `Report/Layout`.
pub fn encode_layout(text: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len() * 2);
    for unit in text.encode_utf16() {
        out.extend_from_slice(&unit.to_le_bytes());
    }
    out
}

pub fn parse_layout(bytes: &[u8]) -> Result<Value, String> {
    let text = decode_layout(bytes)?;
    let text = text.trim_start_matches('\u{feff}');
    let doc: Value = serde_json::from_str(text).map_err(|e| format!("invalid_layout_json: {e}"))?;
    if !doc.is_object() {
        return Err("invalid_layout_json: expected a JSON object".into());
    }
    sections(&doc)?;
    Ok(doc)
}

pub fn serialize_layout(doc: &Value) -> Result<Vec<u8>, String> {
    let text = serde_json::to_string(doc).map_err(|e| format!("invalid_layout_json: {e}"))?;
    Ok(encode_layout(&text))
}

/* ------------------------------------------------------------------------- */
/* Shared helpers                                                             */
/* ------------------------------------------------------------------------- */

fn sections(doc: &Value) -> Result<&Vec<Value>, String> {
    doc.get("sections")
        .and_then(Value::as_array)
        .ok_or_else(|| "invalid_layout: missing sections array".to_string())
}

fn sections_mut(doc: &mut Value) -> Result<&mut Vec<Value>, String> {
    doc.get_mut("sections")
        .and_then(Value::as_array_mut)
        .ok_or_else(|| "invalid_layout: missing sections array".to_string())
}

fn page_name(section: &Value) -> Result<&str, String> {
    section
        .get("name")
        .and_then(Value::as_str)
        .ok_or_else(|| "invalid_layout: page is missing name".to_string())
}

fn page_display_name(section: &Value) -> String {
    section
        .get("displayName")
        .and_then(Value::as_str)
        .unwrap_or_else(|| page_name(section).unwrap_or(""))
        .to_string()
}

fn page_ordinal(section: &Value, fallback: usize) -> i64 {
    section
        .get("ordinal")
        .and_then(Value::as_i64)
        .unwrap_or(fallback as i64)
}

fn report_config(doc: &Value) -> Result<Value, String> {
    match doc.get("config") {
        Some(Value::String(text)) => {
            serde_json::from_str(text).map_err(|e| format!("invalid_report_config: {e}"))
        }
        Some(value @ Value::Object(_)) => Ok(value.clone()),
        Some(Value::Null) | None => Ok(json!({})),
        Some(_) => Err("invalid_report_config: expected a stringified JSON object".into()),
    }
}

fn set_report_config(doc: &mut Value, config: &Value) -> Result<(), String> {
    let text = serde_json::to_string(config).map_err(|e| format!("invalid_report_config: {e}"))?;
    doc["config"] = Value::String(text);
    Ok(())
}

fn active_section_index(doc: &Value) -> Option<usize> {
    report_config(doc)
        .ok()
        .and_then(|config| config.get("activeSectionIndex").and_then(Value::as_u64))
        .map(|index| index as usize)
}

fn find_page_index(doc: &Value, query: &str) -> Result<usize, String> {
    let list = sections(doc)?;
    if list.len() > MAX_PAGES {
        return Err(format!("too_many_pages: layout has more than {MAX_PAGES}"));
    }
    let by_name: Vec<usize> = list
        .iter()
        .enumerate()
        .filter(|(_, page)| page.get("name").and_then(Value::as_str) == Some(query))
        .map(|(index, _)| index)
        .collect();
    if by_name.len() == 1 {
        return Ok(by_name[0]);
    }
    let by_display: Vec<usize> = list
        .iter()
        .enumerate()
        .filter(|(_, page)| page.get("displayName").and_then(Value::as_str) == Some(query))
        .map(|(index, _)| index)
        .collect();
    match by_display.len() {
        1 => Ok(by_display[0]),
        0 => {
            if let Ok(index) = query.parse::<usize>() {
                if index < list.len() {
                    return Ok(index);
                }
            }
            Err(format!("page_not_found: no page named '{query}'"))
        }
        _ => Err(format!(
            "ambiguous_page: '{}' matches {} pages; use the internal page name",
            query,
            by_display.len()
        )),
    }
}

fn visual_name(container: &Value) -> Option<String> {
    visual_config(container).ok().and_then(|config| {
        config
            .get("name")
            .and_then(Value::as_str)
            .map(str::to_string)
    })
}

fn visual_config(container: &Value) -> Result<Value, String> {
    match container.get("config") {
        Some(Value::String(text)) => {
            serde_json::from_str(text).map_err(|e| format!("invalid_visual_config: {e}"))
        }
        Some(value @ Value::Object(_)) => Ok(value.clone()),
        _ => Err("invalid_visual_config: visual container has no config".into()),
    }
}

fn ensure_visual_config(container: &mut Value) -> Result<&mut Map<String, Value>, String> {
    let parsed = match container.get("config") {
        Some(Value::String(text)) => serde_json::from_str::<Value>(text)
            .map_err(|e| format!("invalid_visual_config: {e}"))?,
        Some(value @ Value::Object(_)) => value.clone(),
        _ => return Err("invalid_visual_config: visual container has no config".into()),
    };
    if !parsed.is_object() {
        return Err("invalid_visual_config: expected a JSON object".into());
    }
    container["config"] = parsed;
    Ok(container["config"].as_object_mut().expect("object"))
}

fn store_visual_config(container: &mut Value) -> Result<(), String> {
    let value = container
        .get("config")
        .cloned()
        .ok_or_else(|| "invalid_visual_config: missing config".to_string())?;
    let text = serde_json::to_string(&value).map_err(|e| format!("invalid_visual_config: {e}"))?;
    container["config"] = Value::String(text);
    Ok(())
}

fn visual_title(config: &Value) -> Option<String> {
    let entries = config
        .pointer("/singleVisual/vcObjects/title")?
        .as_array()?;
    for entry in entries {
        if let Some(expr) = entry.pointer("/properties/text/expr") {
            if let Some(text) = literal_string(expr) {
                return Some(text);
            }
        }
    }
    None
}

fn literal_string(expr: &Value) -> Option<String> {
    let raw = expr.pointer("/Literal/Value").and_then(Value::as_str)?;
    Some(unquote_literal(raw))
}

fn unquote_literal(raw: &str) -> String {
    let stripped = raw
        .strip_prefix('\'')
        .and_then(|value| value.strip_suffix('\''))
        .unwrap_or(raw);
    stripped.replace("''", "'")
}

fn quote_literal(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''"))
}

fn filters_of(object: &Value) -> Result<Value, String> {
    match object.get("filters") {
        None | Some(Value::Null) => Ok(json!([])),
        Some(Value::String(text)) => {
            serde_json::from_str(text).map_err(|e| format!("invalid_filters: {e}"))
        }
        Some(value) => Ok(value.clone()),
    }
}

fn store_filters(object: &mut Value, filters: &Value) -> Result<(), String> {
    if !filters.is_array() {
        return Err("invalid_filters: expected a JSON array".into());
    }
    let text = serde_json::to_string(filters).map_err(|e| format!("invalid_filters: {e}"))?;
    object["filters"] = Value::String(text);
    Ok(())
}

#[derive(Debug, Clone, Copy)]
struct VisualLocation {
    page_index: usize,
    visual_index: usize,
}

fn find_visual(doc: &Value, page: Option<&str>, visual: &str) -> Result<VisualLocation, String> {
    let list = sections(doc)?;
    let page_indexes: Vec<usize> = match page {
        Some(query) => vec![find_page_index(doc, query)?],
        None => (0..list.len()).collect(),
    };
    let mut hits = Vec::new();
    for page_index in page_indexes {
        let containers = list[page_index]
            .get("visualContainers")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        if containers.len() > MAX_VISUALS_PER_PAGE {
            return Err(format!(
                "too_many_visuals: page has more than {MAX_VISUALS_PER_PAGE}"
            ));
        }
        if page.is_some() {
            if let Ok(index) = visual.parse::<usize>() {
                if index < containers.len() {
                    hits.push(VisualLocation {
                        page_index,
                        visual_index: index,
                    });
                    continue;
                }
            }
        }
        for (visual_index, container) in containers.iter().enumerate() {
            if visual_name(container).as_deref() == Some(visual) {
                hits.push(VisualLocation {
                    page_index,
                    visual_index,
                });
            }
        }
    }
    hits.sort_by_key(|location| (location.page_index, location.visual_index));
    hits.dedup_by_key(|location| (location.page_index, location.visual_index));
    match hits.len() {
        1 => Ok(hits.remove(0)),
        0 => Err(format!("visual_not_found: no visual named '{visual}'")),
        _ => Err(format!(
            "ambiguous_visual: '{}' appears on {} pages; pass page",
            visual,
            hits.len()
        )),
    }
}

fn page_filters(section: &Value) -> Result<Value, String> {
    filters_of(section)
}

fn visual_filters(container: &Value) -> Result<Value, String> {
    filters_of(container)
}

fn visual_position(container: &Value) -> Value {
    json!({
        "x": container.get("x").cloned().unwrap_or(json!(0)),
        "y": container.get("y").cloned().unwrap_or(json!(0)),
        "width": container.get("width").cloned().unwrap_or(json!(0)),
        "height": container.get("height").cloned().unwrap_or(json!(0)),
        "z": container.get("z").cloned().unwrap_or(json!(0)),
    })
}

fn visual_summary(page: &Value, page_index: usize, container: &Value) -> Value {
    let config = visual_config(container);
    let (kind, title, roles, error) = match &config {
        Ok(config) => (
            config
                .pointer("/singleVisual/visualType")
                .and_then(Value::as_str)
                .map(str::to_string),
            visual_title(config),
            config
                .pointer("/singleVisual/projections")
                .and_then(Value::as_object)
                .map(|map| map.keys().cloned().collect::<Vec<_>>())
                .unwrap_or_default(),
            Value::Null,
        ),
        Err(error) => (None, None, Vec::new(), json!(error)),
    };
    json!({
        "page": page_name(page).unwrap_or(""),
        "page_display_name": page_display_name(page),
        "page_index": page_index,
        "name": config.as_ref().ok().and_then(|c| c.get("name")).cloned().unwrap_or(Value::Null),
        "type": kind,
        "title": title,
        "visible": !container.get("isHidden").and_then(Value::as_bool).unwrap_or(false),
        "position": visual_position(container),
        "roles": roles,
        "has_filters": filters_of(container).map(|f| f.as_array().is_some_and(|a| !a.is_empty())).unwrap_or(false),
        "config_error": error,
    })
}

/* ------------------------------------------------------------------------- */
/* Pages                                                                      */
/* ------------------------------------------------------------------------- */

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

fn section_config(section: &Value) -> Result<Value, String> {
    match section.get("config") {
        Some(Value::String(text)) => {
            serde_json::from_str(text).map_err(|error| format!("invalid_page_config: {error}"))
        }
        Some(value @ Value::Object(_)) => Ok(value.clone()),
        Some(Value::Null) | None => Ok(json!({})),
        Some(_) => Err("invalid_page_config: expected a stringified JSON object".into()),
    }
}

fn set_section_config(section: &mut Value, config: &Value) -> Result<(), String> {
    if !config.is_object() {
        return Err("invalid_page_config: expected an object".into());
    }
    section["config"] = Value::String(
        serde_json::to_string(config).map_err(|error| format!("invalid_page_config: {error}"))?,
    );
    Ok(())
}

fn page_visual_names(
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

fn escape_xml(value: &str) -> String {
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

fn bookmark_names_for_section(doc: &Value, section: &str) -> Vec<String> {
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

/* ------------------------------------------------------------------------- */
/* Visuals                                                                    */
/* ------------------------------------------------------------------------- */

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

fn visual_name_exists(doc: &Value, name: &str) -> bool {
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

fn generated_visual_name(doc: &Value) -> String {
    loop {
        let name = format!("{}", uuid::Uuid::new_v4().simple());
        if !visual_name_exists(doc, &name) {
            return name;
        }
    }
}

fn set_container_visual_name(container: &mut Value, name: &str) -> Result<(), String> {
    let config = ensure_visual_config(container)?;
    config.insert("name".into(), json!(name));
    store_visual_config(container)
}

fn page_containers_mut(page: &mut Value) -> Result<&mut Vec<Value>, String> {
    let containers = page
        .as_object_mut()
        .ok_or_else(|| "invalid_page: page must be an object".to_string())?
        .entry("visualContainers")
        .or_insert_with(|| json!([]));
    containers
        .as_array_mut()
        .ok_or_else(|| "invalid_visual_containers: expected an array".to_string())
}

fn normalized_visual_name(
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

fn create_visual_with_names(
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

fn copy_visual(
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

fn query_as_value(container: &Value) -> Result<Value, String> {
    match container.get("query") {
        Some(Value::String(text)) => {
            serde_json::from_str(text).map_err(|error| format!("invalid_visual_query: {error}"))
        }
        Some(value @ Value::Object(_)) => Ok(value.clone()),
        _ => Err("invalid_visual_query: query object is missing".into()),
    }
}

fn set_query_value(container: &mut Value, query: &Value) -> Result<(), String> {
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

fn find_semantic_query_mut(value: &mut Value) -> Option<&mut Value> {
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

fn locate_visuals_on_page(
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

fn group_id_path(container: &Value) -> Option<bool> {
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

fn lock_key(container: &Value) -> Option<(bool, &'static str)> {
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

fn validate_coordinate(value: f64, name: &str) -> Result<(), String> {
    if !value.is_finite() {
        return Err(format!("invalid_coordinate: {name} must be finite"));
    }
    Ok(())
}

fn update_config_position(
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

fn update_properties_at(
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

fn parse_pointer(path: &str) -> Result<Vec<String>, String> {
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

fn deep_merge(target: &mut Value, patch: &Value) {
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

/* ------------------------------------------------------------------------- */
/* Fields and dependencies                                                    */
/* ------------------------------------------------------------------------- */

fn parse_query_fields(query: &Value) -> (Vec<Value>, Vec<Value>) {
    let mut selects = Vec::new();
    let mut filters = Vec::new();
    let mut queries = Vec::new();
    collect_queries(query, &mut queries);
    for query in queries {
        let aliases = query_aliases(query);
        if let Some(items) = query.get("Select").and_then(Value::as_array) {
            for item in items {
                if let Some(field) = field_from_any(item, &aliases) {
                    selects.push(field);
                }
            }
        }
        if let Some(where_clause) = query.get("Where") {
            collect_filter_fields(where_clause, &aliases, &mut filters);
        }
    }
    dedupe_fields(&mut selects);
    dedupe_fields(&mut filters);
    (selects, filters)
}

fn collect_queries<'a>(value: &'a Value, out: &mut Vec<&'a Value>) {
    if value.get("From").and_then(Value::as_array).is_some()
        && value.get("Select").and_then(Value::as_array).is_some()
    {
        out.push(value);
    }
    match value {
        Value::Object(map) => {
            for (key, child) in map {
                if key != "Select" && key != "Where" {
                    collect_queries(child, out);
                }
            }
        }
        Value::Array(items) => {
            for child in items {
                collect_queries(child, out);
            }
        }
        _ => {}
    }
}

fn find_semantic_query(value: &Value) -> Option<&Value> {
    if value.get("From").and_then(Value::as_array).is_some()
        && value.get("Select").and_then(Value::as_array).is_some()
    {
        return Some(value);
    }
    match value {
        Value::Object(map) => map.values().find_map(find_semantic_query),
        Value::Array(items) => items.iter().find_map(find_semantic_query),
        _ => None,
    }
}

fn query_aliases(query: &Value) -> HashMap<String, String> {
    let mut aliases = HashMap::new();
    if let Some(from) = query.get("From").and_then(Value::as_array) {
        for entry in from {
            if let (Some(name), Some(entity)) = (
                entry.get("Name").and_then(Value::as_str),
                entry.get("Entity").and_then(Value::as_str),
            ) {
                aliases.insert(name.to_string(), entity.to_string());
            }
        }
    }
    aliases
}

fn field_from_any(value: &Value, aliases: &HashMap<String, String>) -> Option<Value> {
    if let Some(column) = value.get("Column") {
        return field_from_body("column", column, value, aliases, None);
    }
    if let Some(measure) = value.get("Measure") {
        return field_from_body("measure", measure, value, aliases, None);
    }
    if let Some(aggregation) = value.get("Aggregation") {
        let function = aggregation
            .get("Function")
            .and_then(Value::as_i64)
            .map(aggregation_name);
        let inner = aggregation.get("Expression")?;
        let mut field = field_from_any(inner, aliases)
            .or_else(|| field_from_body("column", inner, value, aliases, None))?;
        field["kind"] = json!("aggregation");
        field["aggregation"] = function.clone().map(Value::String).unwrap_or(Value::Null);
        if let Some(name) = value.get("Name").and_then(Value::as_str) {
            field["name"] = json!(name);
        }
        return Some(field);
    }
    if let Some(hierarchy) = value.get("Hierarchy") {
        let property = hierarchy
            .get("Hierarchy")
            .and_then(Value::as_str)
            .or_else(|| hierarchy.get("Property").and_then(Value::as_str))?;
        let source = find_source_ref(hierarchy);
        let entity = source.and_then(|source| aliases.get(source)).cloned();
        return Some(json!({
            "name": value.get("Name").cloned().unwrap_or(json!(property)),
            "kind": "hierarchy",
            "entity": entity,
            "property": property,
            "aggregation": null,
        }));
    }
    None
}

fn field_from_body(
    kind: &str,
    body: &Value,
    outer: &Value,
    aliases: &HashMap<String, String>,
    aggregation: Option<String>,
) -> Option<Value> {
    let property = body.get("Property").and_then(Value::as_str)?;
    let source = find_source_ref(body);
    let entity = source.and_then(|source| aliases.get(source)).cloned();
    let default_name = match &entity {
        Some(entity) => format!("{entity}.{property}"),
        None => property.to_string(),
    };
    Some(json!({
        "name": outer.get("Name").and_then(Value::as_str).unwrap_or(&default_name),
        "kind": kind,
        "entity": entity,
        "property": property,
        "aggregation": aggregation,
    }))
}

fn find_source_ref(value: &Value) -> Option<&str> {
    match value {
        Value::Object(map) => {
            if let Some(source_ref) = map.get("SourceRef").and_then(Value::as_object) {
                if let Some(source) = source_ref.get("Source").and_then(Value::as_str) {
                    return Some(source);
                }
            }
            for child in map.values() {
                if let Some(found) = find_source_ref(child) {
                    return Some(found);
                }
            }
            None
        }
        Value::Array(items) => items.iter().find_map(find_source_ref),
        _ => None,
    }
}

fn aggregation_name(function: i64) -> String {
    match function {
        0 => "sum",
        1 => "average",
        2 => "count",
        3 => "min",
        4 => "max",
        5 => "count_non_null",
        6 => "median",
        7 => "standard_deviation",
        8 => "variance",
        _ => "aggregate",
    }
    .to_string()
}

fn collect_filter_fields(value: &Value, aliases: &HashMap<String, String>, out: &mut Vec<Value>) {
    if let Some(column) = value.get("Column") {
        if let Some(field) = field_from_body("column", column, value, aliases, None) {
            out.push(field);
        }
    }
    match value {
        Value::Object(map) => {
            for (key, child) in map {
                if key != "Column" {
                    collect_filter_fields(child, aliases, out);
                }
            }
        }
        Value::Array(items) => {
            for child in items {
                collect_filter_fields(child, aliases, out);
            }
        }
        _ => {}
    }
}

fn dedupe_fields(fields: &mut Vec<Value>) {
    let mut seen = HashSet::new();
    fields.retain(|field| {
        let key = field
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        seen.insert(key)
    });
}

fn projection_fields(config: &Value) -> Vec<Value> {
    let mut out = Vec::new();
    if let Some(projections) = config
        .pointer("/singleVisual/projections")
        .and_then(Value::as_object)
    {
        for (role, entries) in projections {
            if let Some(entries) = entries.as_array() {
                for entry in entries {
                    if let Some(query_ref) = entry.get("queryRef").and_then(Value::as_str) {
                        let mut field = parse_query_ref(query_ref);
                        field["role"] = json!(role);
                        out.push(field);
                    }
                }
            }
        }
    }
    out
}

fn parse_query_ref(query_ref: &str) -> Value {
    let mut aggregation = Value::Null;
    let mut inner = query_ref.trim();
    if let Some(open) = inner.find('(') {
        if inner.ends_with(')') {
            aggregation = json!(inner[..open].to_lowercase());
            inner = &inner[open + 1..inner.len() - 1];
        }
    }
    let mut parts = inner.rsplitn(2, '.');
    let property = parts.next().unwrap_or(inner).to_string();
    let entity = parts.next().map(str::to_string);
    json!({
        "name": query_ref,
        "query_ref": query_ref,
        "kind": if aggregation.is_null() { "column" } else { "aggregation" },
        "entity": entity,
        "property": property,
        "aggregation": aggregation,
    })
}

pub fn visual_fields(doc: &Value, page: Option<&str>, visual: &str) -> Result<Value, String> {
    let location = find_visual(doc, page, visual)?;
    let section = &sections(doc)?[location.page_index];
    let container = &section["visualContainers"][location.visual_index];
    visual_fields_for_container(section, container, visual)
}

fn visual_fields_for_container(
    section: &Value,
    container: &Value,
    visual: &str,
) -> Result<Value, String> {
    let config = visual_config(container)?;
    let mut projections = projection_fields(&config);
    let query_value = match container.get("query") {
        Some(Value::String(text)) => serde_json::from_str::<Value>(text).ok(),
        Some(value) => Some(value.clone()),
        None => None,
    };
    let (mut selects, mut filters) = query_value
        .as_ref()
        .map(parse_query_fields)
        .unwrap_or_else(|| (Vec::new(), Vec::new()));
    let aliases = query_value
        .as_ref()
        .and_then(find_semantic_query)
        .map(query_aliases)
        .unwrap_or_default();
    let mut visual_filter_fields = Vec::new();
    collect_filter_fields(
        &visual_filters(container)?,
        &aliases,
        &mut visual_filter_fields,
    );
    filters.extend(visual_filter_fields);
    dedupe_fields(&mut filters);
    // Enrich projection refs with measure/column details from the query.
    let by_name: HashMap<String, Value> = selects
        .iter()
        .filter_map(|field| {
            field
                .get("name")
                .and_then(Value::as_str)
                .map(|name| (name.to_string(), field.clone()))
        })
        .collect();
    for projection in &mut projections {
        if let Some(name) = projection.get("name").and_then(Value::as_str) {
            if let Some(detail) = by_name.get(name) {
                projection["kind"] = detail.get("kind").cloned().unwrap_or(json!("column"));
                projection["aggregation"] =
                    detail.get("aggregation").cloned().unwrap_or(Value::Null);
            }
        }
    }
    let mut merged = projections.clone();
    merged.extend(selects.clone());
    merged.extend(filters.clone());
    dedupe_fields(&mut merged);
    Ok(json!({
        "page": page_name(section)?,
        "visual": config.get("name").cloned().unwrap_or(json!(visual)),
        "visual_type": config.pointer("/singleVisual/visualType").cloned().unwrap_or(Value::Null),
        "count": merged.len(),
        "fields": merged,
        "projections": projections,
        "select": std::mem::take(&mut selects),
        "filters": filters,
    }))
}

pub fn dependencies(doc: &Value) -> Result<Value, String> {
    let list = sections(doc)?;
    let mut pages = Vec::new();
    let mut field_usage: BTreeMap<String, (Value, HashSet<String>, usize)> = BTreeMap::new();
    let mut visual_count = 0usize;
    for section in list {
        let name = page_name(section).unwrap_or("");
        let display = page_display_name(section);
        let containers = section.get("visualContainers").and_then(Value::as_array);
        let page_visual_count = containers.map_or(0, Vec::len);
        visual_count += page_visual_count;
        pages.push(json!({
            "name": name,
            "display_name": display,
            "visual_count": page_visual_count,
        }));
        for container in containers.into_iter().flatten() {
            let config = match visual_config(container) {
                Ok(config) => config,
                Err(_) => continue,
            };
            let mut fields = projection_fields(&config);
            let (selects, filters) = match container.get("query") {
                Some(Value::String(text)) => serde_json::from_str::<Value>(text)
                    .map(|query| parse_query_fields(&query))
                    .unwrap_or_else(|_| (Vec::new(), Vec::new())),
                Some(value) => parse_query_fields(value),
                None => (Vec::new(), Vec::new()),
            };
            fields.extend(selects);
            fields.extend(filters);
            dedupe_fields(&mut fields);
            for field in fields {
                let key = field
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                if key.is_empty() {
                    continue;
                }
                let entry = field_usage
                    .entry(key)
                    .or_insert_with(|| (field.clone(), HashSet::new(), 0));
                entry.1.insert(display.clone());
                entry.2 += 1;
            }
        }
    }
    let field_usage: Vec<Value> = field_usage
        .into_values()
        .map(|(field, pages, count)| {
            json!({
                "field": field.get("name").cloned().unwrap_or(Value::Null),
                "kind": field.get("kind").cloned().unwrap_or(Value::Null),
                "entity": field.get("entity").cloned().unwrap_or(Value::Null),
                "property": field.get("property").cloned().unwrap_or(Value::Null),
                "aggregation": field.get("aggregation").cloned().unwrap_or(Value::Null),
                "used_by_visuals": count,
                "pages": pages.into_iter().collect::<Vec<_>>(),
            })
        })
        .collect();
    let bookmarks = bookmarks(doc)?;
    Ok(json!({
        "summary": {
            "pages": list.len(),
            "visuals": visual_count,
            "fields": field_usage.len(),
            "bookmarks": bookmarks.get("count").cloned().unwrap_or(json!(0)),
        },
        "pages": pages,
        "field_usage": field_usage,
        "bookmarks": bookmarks.get("bookmarks").cloned().unwrap_or(json!([])),
    }))
}

#[derive(Clone)]
struct FieldKey {
    entity: Option<String>,
    property: String,
    aggregation: Option<String>,
}

fn parse_field_key(value: &str) -> Result<FieldKey, String> {
    let value = value.trim();
    if value.is_empty() {
        return Err("invalid_field: field reference cannot be empty".into());
    }
    let (aggregation, inner) = if let Some(open) = value.find('(') {
        if !value.ends_with(')') {
            return Err("invalid_field: malformed aggregation reference".into());
        }
        (
            Some(value[..open].trim().to_ascii_lowercase()),
            &value[open + 1..value.len() - 1],
        )
    } else {
        (None, value)
    };
    let (entity, property) = match inner.rsplit_once('.') {
        Some((entity, property)) if !entity.is_empty() && !property.is_empty() => {
            (Some(entity.to_string()), property.to_string())
        }
        _ => (None, inner.to_string()),
    };
    if property.is_empty() {
        return Err("invalid_field: field property cannot be empty".into());
    }
    Ok(FieldKey {
        entity,
        property,
        aggregation,
    })
}

fn field_matches(field: &Value, key: &FieldKey) -> bool {
    let property_matches = field.get("property").and_then(Value::as_str) == Some(&key.property);
    let entity_matches = key
        .entity
        .as_deref()
        .is_none_or(|entity| field.get("entity").and_then(Value::as_str) == Some(entity));
    let aggregation_matches = key.aggregation.as_deref().is_none_or(|aggregation| {
        field
            .get("aggregation")
            .and_then(Value::as_str)
            .is_some_and(|actual| actual.eq_ignore_ascii_case(aggregation))
    });
    property_matches && entity_matches && aggregation_matches
}

pub fn find_field_references(
    doc: &Value,
    field: &str,
    page: Option<&str>,
) -> Result<Value, String> {
    let key = parse_field_key(field)?;
    let list = sections(doc)?;
    let page_indexes = match page {
        Some(page) => vec![find_page_index(doc, page)?],
        None => (0..list.len()).collect(),
    };
    let mut references = Vec::new();
    for page_index in page_indexes {
        let section = &list[page_index];
        let Some(containers) = section.get("visualContainers").and_then(Value::as_array) else {
            continue;
        };
        for container in containers {
            let Some(name) = visual_name(container) else {
                continue;
            };
            let fields = visual_fields_for_container(section, container, &name)?;
            for matched in fields["fields"].as_array().into_iter().flatten() {
                if field_matches(matched, &key) {
                    references.push(json!({
                        "page": page_name(section)?,
                        "visual": name,
                        "field": matched,
                    }));
                }
            }
        }
    }
    Ok(json!({"field": field, "count": references.len(), "references": references}))
}

fn source_alias_entity(value: &Value, aliases: &HashMap<String, String>) -> Option<String> {
    find_source_ref(value).and_then(|alias| aliases.get(alias).cloned())
}

fn replace_source_aliases(value: &mut Value, source: &str, target: &str) {
    match value {
        Value::Object(map) => {
            if let Some(source_ref) = map.get_mut("SourceRef").and_then(Value::as_object_mut) {
                if source_ref.get("Source").and_then(Value::as_str) == Some(source) {
                    source_ref.insert("Source".into(), json!(target));
                }
            }
            for child in map.values_mut() {
                replace_source_aliases(child, source, target);
            }
        }
        Value::Array(items) => {
            for child in items {
                replace_source_aliases(child, source, target);
            }
        }
        _ => {}
    }
}

fn replace_field_nodes(
    value: &mut Value,
    aliases: &HashMap<String, String>,
    target_alias: &str,
    from: &FieldKey,
    to: &FieldKey,
    measures_only: bool,
) -> usize {
    let mut replaced = 0;
    if let Value::Object(map) = value {
        for kind in ["Column", "Measure"] {
            if measures_only && kind != "Measure" {
                continue;
            }
            if let Some(body) = map.get_mut(kind) {
                let property_matches =
                    body.get("Property").and_then(Value::as_str) == Some(&from.property);
                let entity_matches = from.entity.as_deref().is_none_or(|entity| {
                    source_alias_entity(body, aliases).as_deref() == Some(entity)
                });
                if property_matches && entity_matches {
                    if let Some(object) = body.as_object_mut() {
                        object.insert("Property".into(), json!(to.property));
                    }
                    if to.entity != from.entity {
                        if let Some(old_alias) = find_source_ref(body).map(str::to_string) {
                            replace_source_aliases(body, &old_alias, target_alias);
                        }
                    }
                    replaced += 1;
                }
            }
        }
    }
    match value {
        Value::Object(map) => {
            for child in map.values_mut() {
                replaced +=
                    replace_field_nodes(child, aliases, target_alias, from, to, measures_only);
            }
        }
        Value::Array(items) => {
            for child in items {
                replaced +=
                    replace_field_nodes(child, aliases, target_alias, from, to, measures_only);
            }
        }
        _ => {}
    }
    replaced
}

fn replace_query_references(value: &mut Value, from: &FieldKey, to: &FieldKey) -> usize {
    let mut count = 0;
    match value {
        Value::Object(map) => {
            for item in map.values_mut() {
                count += replace_query_references(item, from, to);
            }
        }
        Value::Array(items) => {
            for item in items {
                count += replace_query_references(item, from, to);
            }
        }
        Value::String(reference) => {
            if let Ok(parsed) = parse_field_key(reference) {
                if parsed.property == from.property
                    && parsed.entity == from.entity
                    && from.aggregation.as_deref().is_none_or(|aggregation| {
                        parsed.aggregation.as_deref() == Some(aggregation)
                    })
                {
                    let replacement = match (&parsed.aggregation, &to.entity) {
                        (Some(aggregation), Some(entity)) => {
                            format!(
                                "{}({entity}.{property})",
                                aggregation,
                                property = to.property
                            )
                        }
                        (Some(aggregation), None) => {
                            format!("{}({})", aggregation, to.property)
                        }
                        (None, Some(entity)) => format!("{entity}.{}", to.property),
                        (None, None) => to.property.clone(),
                    };
                    *reference = replacement;
                    count += 1;
                }
            }
        }
        _ => {}
    }
    count
}

fn replace_query_field_refs_scoped(
    query: &mut Value,
    from: &FieldKey,
    to: &FieldKey,
    measures_only: bool,
) -> usize {
    let mut aliases = HashMap::new();
    let mut query_nodes = Vec::new();
    collect_queries(query, &mut query_nodes);
    // Alias maps are scoped to a visual query. Power BI's legacy layout normally
    // contains one semantic query per visual; this map also handles nested shape commands.
    if let Some(from) = query_nodes.first() {
        aliases = query_aliases(from);
    }
    let mut target_alias = to.entity.as_ref().and_then(|entity| {
        aliases
            .iter()
            .find_map(|(alias, table)| (table == entity).then(|| alias.clone()))
    });
    let mut replace_count = 0;
    fn visit(
        value: &mut Value,
        from: &FieldKey,
        to: &FieldKey,
        target_alias: &mut Option<String>,
        replace_count: &mut usize,
        measures_only: bool,
    ) {
        if let Some(query) = find_semantic_query_mut(value) {
            let aliases = query_aliases(query);
            if let Some(entity) = &to.entity {
                let alias = target_alias.get_or_insert_with(|| {
                    if let Some(existing) = aliases
                        .iter()
                        .find_map(|(alias, table)| (table == entity).then(|| alias.clone()))
                    {
                        existing
                    } else {
                        let mut index = 0usize;
                        let alias = loop {
                            let candidate = format!("T{index}");
                            if !aliases.contains_key(&candidate) {
                                break candidate;
                            }
                            index += 1;
                        };
                        alias
                    }
                });
                if !aliases.values().any(|table| table == entity) {
                    if let Some(from) = query.get_mut("From").and_then(Value::as_array_mut) {
                        from.push(json!({"Name": alias, "Entity": entity}));
                    }
                }
            }
            let target_alias = target_alias.as_deref().unwrap_or("");
            *replace_count +=
                replace_field_nodes(query, &aliases, target_alias, from, to, measures_only);
        } else {
            match value {
                Value::Object(map) => {
                    for child in map.values_mut() {
                        visit(child, from, to, target_alias, replace_count, measures_only);
                    }
                }
                Value::Array(items) => {
                    for child in items {
                        visit(child, from, to, target_alias, replace_count, measures_only);
                    }
                }
                _ => {}
            }
        }
    }
    visit(
        query,
        from,
        to,
        &mut target_alias,
        &mut replace_count,
        measures_only,
    );
    replace_count + replace_query_references(query, from, to)
}

fn replace_field_references_inner(
    doc: &mut Value,
    from: &str,
    to: &str,
    page: Option<&str>,
    measures_only: bool,
) -> Result<Value, String> {
    let from_key = parse_field_key(from)?;
    let to_key = parse_field_key(to)?;
    if measures_only && from_key.aggregation.is_some() {
        return Err("invalid_measure: provide a measure name without aggregation wrapper".into());
    }
    if from_key.entity != to_key.entity && (from_key.entity.is_none() || to_key.entity.is_none()) {
        return Err("invalid_field_replacement: cross-table replacements require qualified source and target names".into());
    }
    if from_key.property == to_key.property && from_key.entity == to_key.entity {
        return Err("invalid_field_replacement: source and target are identical".into());
    }
    let indexes = match page {
        Some(page) => vec![find_page_index(doc, page)?],
        None => (0..sections(doc)?.len()).collect(),
    };
    let mut results = Vec::new();
    for page_index in indexes {
        let section_name = page_name(&sections(doc)?[page_index])?.to_string();
        let visual_count = sections(doc)?[page_index]
            .get("visualContainers")
            .and_then(Value::as_array)
            .map(Vec::len)
            .unwrap_or(0);
        for visual_index in 0..visual_count {
            let section = &mut sections_mut(doc)?[page_index];
            let container = &mut section["visualContainers"][visual_index];
            let mut config = visual_config(container)?;
            let mut count = 0usize;
            let mut query = match container.get("query") {
                Some(_) => Some(query_as_value(container)?),
                None => None,
            };
            let measure_present = query.as_ref().is_some_and(|query| {
                parse_query_fields(query).0.iter().any(|field| {
                    field.get("kind").and_then(Value::as_str) == Some("measure")
                        && field_matches(field, &from_key)
                })
            });
            if !measures_only || measure_present {
                if let Some(projections) = config.pointer_mut("/singleVisual/projections") {
                    count += replace_query_references(projections, &from_key, &to_key);
                    store_visual_config(container)?;
                    config = visual_config(container)?;
                }
            }
            if let Some(query) = query.as_mut() {
                let refs =
                    replace_query_field_refs_scoped(query, &from_key, &to_key, measures_only);
                count += refs;
                if refs > 0 {
                    set_query_value(container, query)?;
                }
            }
            if let Some(query) = query.as_ref() {
                let aliases = find_semantic_query(query)
                    .map(query_aliases)
                    .unwrap_or_default();
                let target_alias = to_key
                    .entity
                    .as_ref()
                    .and_then(|entity| {
                        aliases
                            .iter()
                            .find_map(|(alias, table)| (table == entity).then_some(alias.as_str()))
                    })
                    .unwrap_or("");
                let mut filters = filters_of(container)?;
                let replacements = replace_field_nodes(
                    &mut filters,
                    &aliases,
                    target_alias,
                    &from_key,
                    &to_key,
                    measures_only,
                );
                if replacements > 0 {
                    store_filters(container, &filters)?;
                    count += replacements;
                }
            }
            if count > 0 {
                results.push(json!({
                    "page": section_name,
                    "visual": config.get("name").and_then(Value::as_str).unwrap_or(""),
                    "replacements": count,
                }));
            }
        }
    }
    let count = results
        .iter()
        .map(|entry| entry["replacements"].as_u64().unwrap_or(0))
        .sum::<u64>();
    Ok(
        json!({"from": from, "to": to, "count": count, "visuals_changed": results.len(), "changes": results}),
    )
}

pub fn replace_field_references(
    doc: &mut Value,
    from: &str,
    to: &str,
    page: Option<&str>,
) -> Result<Value, String> {
    replace_field_references_inner(doc, from, to, page, false)
}

pub fn replace_measure_references(
    doc: &mut Value,
    from: &str,
    to: &str,
    page: Option<&str>,
) -> Result<Value, String> {
    replace_field_references_inner(doc, from, to, page, true)
}

pub fn rename_visuals_batch(doc: &mut Value, renames: &[VisualRename]) -> Result<Value, String> {
    if renames.is_empty() {
        return Err("invalid_renames: provide at least one rename".into());
    }
    let mut targets = Vec::with_capacity(renames.len());
    let mut seen = HashSet::new();
    let mut destination_names = HashSet::new();
    let mut page_indexes = HashMap::<String, usize>::new();
    let mut visuals_by_page = HashMap::<usize, (usize, HashMap<String, Vec<usize>>)>::new();
    for rename in renames {
        let new_name = rename.new_name.trim();
        if new_name.is_empty() {
            return Err("invalid_visual_name: new_name cannot be empty".into());
        }
        let page_index = if let Some(index) = page_indexes.get(&rename.page) {
            *index
        } else {
            let index = find_page_index(doc, &rename.page)?;
            page_indexes.insert(rename.page.clone(), index);
            index
        };
        if let std::collections::hash_map::Entry::Vacant(entry) = visuals_by_page.entry(page_index)
        {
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
            let mut names = HashMap::<String, Vec<usize>>::new();
            for (index, container) in containers.iter().enumerate() {
                if let Some(name) = visual_name(container) {
                    names.entry(name).or_default().push(index);
                }
            }
            entry.insert((containers.len(), names));
        }
        let (visual_count, names) = &visuals_by_page[&page_index];
        let visual_index = match rename.visual.parse::<usize>() {
            Ok(index) if index < *visual_count => index,
            _ => {
                let hits = names.get(&rename.visual).ok_or_else(|| {
                    format!("visual_not_found: no visual named '{}'", rename.visual)
                })?;
                if hits.len() > 1 {
                    return Err(format!(
                        "ambiguous_visual: '{}' appears on {} pages; pass page",
                        rename.visual,
                        hits.len()
                    ));
                }
                hits[0]
            }
        };
        let key = (page_index, visual_index);
        if !seen.insert(key) {
            return Err("duplicate_visual_rename: a visual appears more than once".into());
        }
        if !destination_names.insert((page_index, new_name.to_string())) {
            return Err(format!(
                "duplicate_visual_name: multiple visuals would be named '{new_name}' on page '{}'",
                rename.page
            ));
        }
        targets.push((
            key,
            rename.page.clone(),
            rename.visual.clone(),
            new_name.to_string(),
        ));
    }
    let mut names_after_renames = HashMap::<usize, HashSet<String>>::new();
    for (location, page, _, new_name) in &targets {
        if let std::collections::hash_map::Entry::Vacant(entry) =
            names_after_renames.entry(location.0)
        {
            let section = &sections(doc)?[location.0];
            let mut names = HashSet::new();
            if let Some(containers) = section.get("visualContainers").and_then(Value::as_array) {
                for (index, container) in containers.iter().enumerate() {
                    if !seen.contains(&(location.0, index)) {
                        if let Some(name) = visual_name(container) {
                            names.insert(name);
                        }
                    }
                }
            }
            entry.insert(names);
        }
        if names_after_renames[&location.0].contains(new_name) {
            return Err(format!(
                "duplicate_visual_name: '{new_name}' already exists on page '{page}'"
            ));
        }
    }
    let mut results = Vec::new();
    for (location, page, old_name, new_name) in targets {
        let section = &mut sections_mut(doc)?[location.0];
        let container = &mut section["visualContainers"][location.1];
        let config = ensure_visual_config(container)?;
        let previous = config.insert("name".into(), json!(new_name));
        store_visual_config(container)?;
        results.push(json!({"page": page, "previous_name": previous, "name": new_name, "selected_as": old_name}));
    }
    Ok(json!({"count": results.len(), "renamed": results}))
}

pub fn find_duplicate_visuals(doc: &Value, page: Option<&str>) -> Result<Value, String> {
    let indexes = match page {
        Some(page) => vec![find_page_index(doc, page)?],
        None => (0..sections(doc)?.len()).collect(),
    };
    let mut groups: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    for page_index in indexes {
        let section = &sections(doc)?[page_index];
        let Some(containers) = section.get("visualContainers").and_then(Value::as_array) else {
            continue;
        };
        if containers.len() > MAX_VISUALS_PER_PAGE {
            return Err(format!(
                "too_many_visuals: page has more than {MAX_VISUALS_PER_PAGE}"
            ));
        }
        for container in containers {
            let Ok(config) = visual_config(container) else {
                continue;
            };
            let query = query_as_value(container)
                .unwrap_or_else(|_| container.get("query").cloned().unwrap_or(Value::Null));
            let key = json!({
                "type": config.pointer("/singleVisual/visualType").cloned().unwrap_or(Value::Null),
                "projections": config.pointer("/singleVisual/projections").cloned().unwrap_or(json!({})),
                "query": query,
                "filters": visual_filters(container).unwrap_or(Value::Null),
            }).to_string();
            groups.entry(key).or_default().push(json!({
                "page": page_name(section)?,
                "visual": config.get("name").cloned().unwrap_or(Value::Null),
                "type": config.pointer("/singleVisual/visualType").cloned().unwrap_or(Value::Null),
            }));
        }
    }
    let duplicates: Vec<Vec<Value>> = groups
        .into_values()
        .filter(|group| group.len() > 1)
        .collect();
    Ok(json!({"count": duplicates.len(), "duplicate_groups": duplicates}))
}

fn model_fields(model_schema: &Value) -> Result<HashMap<String, HashMap<String, u8>>, String> {
    let tables = model_schema
        .get("tables")
        .ok_or("invalid_model_schema: expected a tables property")?;
    let mut output = HashMap::new();
    match tables {
        Value::Array(tables) => {
            for table in tables {
                let name = table
                    .get("name")
                    .or_else(|| table.get("Name"))
                    .and_then(Value::as_str)
                    .ok_or("invalid_model_schema: every table needs a name")?;
                let mut fields = HashMap::<String, u8>::new();
                for (key, kind) in [("columns", "column"), ("measures", "measure")] {
                    if let Some(items) = table.get(key).and_then(Value::as_array) {
                        for item in items {
                            let field = item.as_str().or_else(|| item.get("name").and_then(Value::as_str))
                                .ok_or("invalid_model_schema: fields must be strings or objects with name")?;
                            *fields.entry(field.to_string()).or_default() |=
                                if kind == "column" { 1 } else { 2 };
                        }
                    }
                }
                output.insert(name.to_string(), fields);
            }
        }
        Value::Object(tables) => {
            for (name, table) in tables {
                let mut fields = HashMap::<String, u8>::new();
                for (key, kind) in [("columns", "column"), ("measures", "measure")] {
                    if let Some(items) = table.get(key).and_then(Value::as_array) {
                        for item in items {
                            let field = item.as_str().or_else(|| item.get("name").and_then(Value::as_str))
                                .ok_or("invalid_model_schema: fields must be strings or objects with name")?;
                            *fields.entry(field.to_string()).or_default() |=
                                if kind == "column" { 1 } else { 2 };
                        }
                    }
                }
                output.insert(name.clone(), fields);
            }
        }
        _ => return Err("invalid_model_schema: tables must be an array or object".into()),
    }
    Ok(output)
}

pub fn find_broken_references(doc: &Value, model_schema: &Value) -> Result<Value, String> {
    let schema = model_fields(model_schema)?;
    let mut broken = Vec::new();
    let pages = sections(doc)?;
    for section in pages {
        let Some(containers) = section.get("visualContainers").and_then(Value::as_array) else {
            continue;
        };
        let page = page_name(section)?;
        let mut name_counts = HashMap::<String, usize>::new();
        for name in containers.iter().filter_map(visual_name) {
            *name_counts.entry(name).or_default() += 1;
        }
        if !name_counts.is_empty() && pages.len() > MAX_PAGES {
            return Err(format!("too_many_pages: layout has more than {MAX_PAGES}"));
        }
        if !name_counts.is_empty() && containers.len() > MAX_VISUALS_PER_PAGE {
            return Err(format!(
                "too_many_visuals: page has more than {MAX_VISUALS_PER_PAGE}"
            ));
        }
        for container in containers {
            let Some(name) = visual_name(container) else {
                continue;
            };
            // `find_visual` treats a numeric identifier as the visual's array
            // index on an explicit page. Preserve that precedence while
            // avoiding a full page scan for ordinary names.
            let indexed_container = name
                .parse::<usize>()
                .ok()
                .filter(|index| *index < containers.len())
                .map(|index| &containers[index]);
            let field_container = if let Some(indexed) = indexed_container {
                indexed
            } else {
                if let Some(count) = name_counts.get(&name).filter(|count| **count > 1) {
                    return Err(format!(
                        "ambiguous_visual: '{}' appears on {} pages; pass page",
                        name, count
                    ));
                }
                container
            };
            let fields = visual_fields_for_container(section, field_container, &name)?;
            for field in fields["fields"].as_array().into_iter().flatten() {
                let (Some(entity), Some(property)) =
                    (field["entity"].as_str(), field["property"].as_str())
                else {
                    continue;
                };
                let kind = field["kind"].as_str().unwrap_or("column");
                let expected_kind = if kind == "measure" { 2 } else { 3 };
                let exists = schema.get(entity).is_some_and(|fields| {
                    fields
                        .get(property)
                        .is_some_and(|available_kinds| available_kinds & expected_kind != 0)
                });
                if !exists {
                    broken.push(json!({"page": page, "visual": name, "field": field}));
                }
            }
        }
    }
    Ok(json!({"count": broken.len(), "broken_references": broken}))
}

pub fn find_orphan_resources(doc: &Value, resources: &[String]) -> Result<Value, String> {
    let serialized = serde_json::to_string(doc)
        .map_err(|error| format!("invalid_layout: {error}"))?
        .to_ascii_lowercase();
    let mut resource_candidates = Vec::new();
    let mut patterns = Vec::new();
    for resource in resources {
        let lower = resource.to_ascii_lowercase();
        if !lower.contains("staticresources/") {
            continue;
        }
        let file = lower.rsplit('/').next().unwrap_or(&lower).to_string();
        let stem = file
            .rsplit_once('.')
            .map(|(stem, _)| stem)
            .unwrap_or(&file)
            .to_string();
        patterns.push(regex::escape(&file));
        patterns.push(regex::escape(&stem));
        resource_candidates.push((resource, file, stem));
    }
    let matcher = regex::RegexSet::new(&patterns).ok();
    let matched_patterns = matcher.as_ref().map(|set| set.matches(&serialized));
    let mut orphan_candidates = Vec::new();
    for (index, (resource, file, stem)) in resource_candidates.iter().enumerate() {
        let is_referenced = if let Some(matches) = &matched_patterns {
            matches.matched(index * 2) || matches.matched(index * 2 + 1)
        } else {
            serialized.contains(file) || serialized.contains(stem)
        };
        if !is_referenced {
            orphan_candidates.push(json!({"resource": resource, "confidence": "candidate", "reason": "resource path/name was not found in Report/Layout"}));
        }
    }
    Ok(
        json!({"count": orphan_candidates.len(), "candidate_orphans": orphan_candidates, "scope": "Report/Layout references only"}),
    )
}

pub fn get_visual_dependencies(doc: &Value, page: &str, visual: &str) -> Result<Value, String> {
    let location = find_visual(doc, Some(page), visual)?;
    let section = &sections(doc)?[location.page_index];
    let container = &section["visualContainers"][location.visual_index];
    let fields = visual_fields_for_container(section, container, visual)?;
    let canonical_name = fields["visual"].as_str().unwrap_or(visual);
    let config = section_config(section)?;
    let interactions = page_interactions(&config)?
        .iter()
        .filter(|entry| {
            entry.get("source").and_then(Value::as_str) == Some(canonical_name)
                || entry.get("target").and_then(Value::as_str) == Some(canonical_name)
        })
        .cloned()
        .collect::<Vec<_>>();
    let filters = visual_filters(container)?;
    Ok(
        json!({"page": fields["page"], "visual": fields["visual"], "fields": fields["fields"], "filters": filters, "interactions": interactions}),
    )
}

fn page_interactions(config: &Value) -> Result<&[Value], String> {
    match config.get("visualInteractions") {
        Some(Value::Array(interactions)) => Ok(interactions),
        Some(_) => Err(
            "invalid_visual_interactions: page config visualInteractions must be an array".into(),
        ),
        None => Ok(&[]),
    }
}

pub fn get_page_dependencies(doc: &Value, page: &str) -> Result<Value, String> {
    let index = find_page_index(doc, page)?;
    let section = &sections(doc)?[index];
    let visuals = section
        .get("visualContainers")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let mut interactions_by_visual = HashMap::<String, Vec<Value>>::new();
    let config = section_config(section)?;
    let interactions = page_interactions(&config)?;
    for interaction in interactions {
        let source = interaction.get("source").and_then(Value::as_str);
        let target = interaction.get("target").and_then(Value::as_str);
        if let Some(source) = source {
            interactions_by_visual
                .entry(source.to_string())
                .or_default()
                .push(interaction.clone());
        }
        if let Some(target) = target.filter(|target| Some(*target) != source) {
            interactions_by_visual
                .entry(target.to_string())
                .or_default()
                .push(interaction.clone());
        }
    }
    let mut fields = BTreeMap::<String, Value>::new();
    let mut visual_dependencies = Vec::new();
    for container in visuals {
        let Some(name) = visual_name(container) else {
            continue;
        };
        let field_details = visual_fields_for_container(section, container, &name)?;
        let dependencies = json!({
            "page": field_details["page"],
            "visual": field_details["visual"],
            "fields": field_details["fields"],
            "filters": visual_filters(container)?,
            "interactions": interactions_by_visual.get(&name).cloned().unwrap_or_default(),
        });
        for field in dependencies["fields"].as_array().into_iter().flatten() {
            let key = field["name"].as_str().unwrap_or("").to_string();
            if !key.is_empty() {
                fields.entry(key).or_insert_with(|| field.clone());
            }
        }
        visual_dependencies.push(dependencies);
    }
    let bookmarks = bookmark_names_for_section(doc, page_name(section)?);
    Ok(json!({
        "page": page_name(section)?,
        "visual_count": visuals.len(),
        "visuals": visual_dependencies,
        "fields": fields.into_values().collect::<Vec<_>>(),
        "filters": page_filters(section)?,
        "bookmarks": bookmarks,
    }))
}

fn replace_batch_operation(doc: &mut Value, operation: &Value) -> Result<Value, String> {
    let name = operation
        .get("operation")
        .and_then(Value::as_str)
        .ok_or("invalid_batch_operation: operation name is required")?;
    let args = operation
        .get("arguments")
        .filter(|value| value.is_object())
        .ok_or("invalid_batch_operation: arguments must be an object")?;
    match name {
        "replace_field_references" => {
            let p: ReplaceFieldReferencesBatchArgs = serde_json::from_value(args.clone())
                .map_err(|error| format!("invalid_batch_operation: {error}"))?;
            replace_field_references(doc, &p.from_field, &p.to_field, p.page.as_deref())
        }
        "replace_measure_references" => {
            let p: ReplaceMeasureReferencesBatchArgs = serde_json::from_value(args.clone())
                .map_err(|error| format!("invalid_batch_operation: {error}"))?;
            replace_measure_references(doc, &p.from_measure, &p.to_measure, p.page.as_deref())
        }
        "rename_visuals_batch" => {
            let p: RenameVisualsBatchArgs = serde_json::from_value(args.clone())
                .map_err(|error| format!("invalid_batch_operation: {error}"))?;
            rename_visuals_batch(doc, &p.renames)
        }
        _ => Err(format!(
            "unsupported_batch_operation: '{name}' is not allowed"
        )),
    }
}

#[derive(Debug, Deserialize)]
struct ReplaceFieldReferencesBatchArgs {
    from_field: String,
    to_field: String,
    page: Option<String>,
}
#[derive(Debug, Deserialize)]
struct ReplaceMeasureReferencesBatchArgs {
    from_measure: String,
    to_measure: String,
    page: Option<String>,
}
#[derive(Debug, Deserialize)]
struct RenameVisualsBatchArgs {
    renames: Vec<VisualRename>,
}

pub fn batch_report_operations(doc: &mut Value, operations: &[Value]) -> Result<Value, String> {
    if operations.is_empty() {
        return Err("invalid_batch: provide at least one operation".into());
    }
    let mut results = Vec::with_capacity(operations.len());
    let mut working = doc.clone();
    for (index, operation) in operations.iter().enumerate() {
        let result = replace_batch_operation(&mut working, operation)
            .map_err(|error| format!("batch_operation_failed: index {index}: {error}"))?;
        results.push(result);
    }
    *doc = working;
    Ok(json!({"operation_count": results.len(), "results": results, "atomic": true}))
}

fn generate_report_page_inner(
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

fn order_generated_pages(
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

/* ------------------------------------------------------------------------- */
/* Filters                                                                    */
/* ------------------------------------------------------------------------- */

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

/* ------------------------------------------------------------------------- */
/* Theme                                                                      */
/* ------------------------------------------------------------------------- */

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

/* ------------------------------------------------------------------------- */
/* Tests                                                                      */
/* ------------------------------------------------------------------------- */

#[cfg(test)]
mod tests {
    use super::*;

    fn visual1_config_json() -> String {
        serde_json::to_string(&json!({
            "name": "visual1",
            "layouts": [{"position": {"x": 10.0, "y": 20.0, "z": 1, "width": 400.0, "height": 300.0}}],
            "singleVisual": {
                "visualType": "barChart",
                "projections": {"Values": [{"queryRef": "Sum(Sales.Amount)"}]},
                "vcObjects": {"title": [{"properties": {"text": {"expr": {"Literal": {"Value": "'Revenue'"}}}}}]}
            }
        }))
        .unwrap()
    }

    fn visual1_query_json() -> String {
        serde_json::to_string(&json!({
            "Commands": [{"SemanticQueryDataShapeCommand": {"Query": {
                "Version": 2,
                "From": [{"Name": "s", "Entity": "Sales"}],
                "Select": [{"Aggregation": {"Expression": {"Column": {"Expression": {"SourceRef": {"Source": "s"}}, "Property": "Amount"}}, "Function": 0}, "Name": "Sum(Sales.Amount)"}],
                "Where": [{"Condition": {"In": {"Expressions": [{"Column": {"Expression": {"SourceRef": {"Source": "s"}}, "Property": "Country"}}], "Values": [["Germany"]]}}}]
            }}}]
        }))
        .unwrap()
    }

    fn visual2_config_json() -> String {
        serde_json::to_string(&json!({
            "name": "visual2",
            "layouts": [{"position": {"x": 500.0, "y": 20.0, "z": 2, "width": 300.0, "height": 200.0}}],
            "singleVisual": {"visualType": "card", "projections": {"Values": [{"queryRef": "Sum(Sales.Quantity)"}]}}
        }))
        .unwrap()
    }

    fn visual2_query_json() -> String {
        serde_json::to_string(&json!({
            "Commands": [{"SemanticQueryDataShapeCommand": {"Query": {
                "Version": 2,
                "From": [{"Name": "s", "Entity": "Sales"}],
                "Select": [{"Aggregation": {"Expression": {"Column": {"Expression": {"SourceRef": {"Source": "s"}}, "Property": "Quantity"}}, "Function": 0}, "Name": "Sum(Sales.Quantity)"}]
            }}}]
        }))
        .unwrap()
    }

    fn report_config_json() -> String {
        serde_json::to_string(&json!({
            "version": "3.18",
            "themeCollection": {
                "baseTheme": {"name": "CY17SU12", "version": "3.18", "type": 2},
                "customTheme": {"name": "Electric", "version": "3.18", "type": 2}
            },
            "activeSectionIndex": 0,
            "bookmarks": [
                {
                    "name": "BookmarkGroup",
                    "displayName": "Group",
                    "children": [{
                        "name": "Bookmark1",
                        "displayName": "Overview home",
                        "explorationState": {
                            "version": "1.0",
                            "activeSection": "ReportSection1",
                            "sections": {
                                "ReportSection1": {
                                    "visualContainers": {
                                        "visual2": {"singleVisual": {"display": {"mode": "hidden"}}}
                                    }
                                }
                            }
                        }
                    }]
                }
            ]
        }))
        .unwrap()
    }

    fn layout() -> Value {
        json!({
            "id": 0,
            "theme": "Electric",
            "filters": "[]",
            "sections": [
                {
                    "name": "ReportSection1",
                    "displayName": "Overview",
                    "ordinal": 0,
                    "width": 1280,
                    "height": 720,
                    "filters": "[]",
                    "visualContainers": [
                        {
                            "x": 10.0, "y": 20.0, "z": 1, "width": 400.0, "height": 300.0,
                            "config": visual1_config_json(),
                            "query": visual1_query_json(),
                            "filters": "[]"
                        },
                        {
                            "x": 500.0, "y": 20.0, "z": 2, "width": 300.0, "height": 200.0,
                            "config": visual2_config_json(),
                            "query": visual2_query_json(),
                            "filters": "[]"
                        }
                    ],
                    "config": "{\"background\":[]}"
                },
                {
                    "name": "ReportSection2",
                    "displayName": "Details",
                    "ordinal": 1,
                    "width": 1280,
                    "height": 720,
                    "isHidden": false,
                    "filters": "[{\"name\":\"PageFilter\"}]",
                    "visualContainers": [],
                    "config": "{}"
                }
            ],
            "config": report_config_json()
        })
    }

    #[test]
    fn lists_pages_and_visuals() {
        let doc = layout();
        let pages = list_pages(&doc).unwrap();
        assert_eq!(pages["count"], 2);
        assert_eq!(pages["pages"][0]["name"], "ReportSection1");
        assert_eq!(pages["pages"][0]["visual_count"], 2);
        assert_eq!(pages["pages"][1]["filter_count"], 1);

        let overview = get_page(&doc, "Overview").unwrap();
        assert_eq!(overview["visuals"][0]["type"], "barChart");
        assert_eq!(overview["visuals"][0]["title"], "Revenue");

        let visuals = list_visuals(&doc, None).unwrap();
        assert_eq!(visuals["count"], 2);
        assert_eq!(visuals["visuals"][0]["name"], "visual1");
    }

    #[test]
    fn renames_reorders_duplicates_and_deletes_pages() {
        let mut doc = layout();
        rename_page(&mut doc, "ReportSection1", "Home").unwrap();
        assert_eq!(
            list_pages(&doc).unwrap()["pages"][0]["display_name"],
            "Home"
        );

        reorder_pages(
            &mut doc,
            &["Details".to_string(), "ReportSection1".to_string()],
        )
        .unwrap();
        let pages = list_pages(&doc).unwrap();
        assert_eq!(pages["pages"][0]["display_name"], "Details");
        assert_eq!(pages["pages"][0]["ordinal"], 0);
        assert_eq!(pages["pages"][1]["display_name"], "Home");

        let duplicated = duplicate_page(&mut doc, "Home", None).unwrap();
        assert_eq!(duplicated["display_name"], "Home (copy)");
        assert_eq!(duplicated["index"], 2);
        assert_eq!(sections(&doc).unwrap()[2]["displayName"], "Home (copy)");
        assert_ne!(sections(&doc).unwrap()[2]["name"], "ReportSection1");

        let deleted = delete_page(&mut doc, "Home (copy)").unwrap();
        assert_eq!(deleted["remaining_pages"], 2);
        assert_eq!(sections(&doc).unwrap().len(), 2);
    }

    #[test]
    fn moves_resizes_titles_and_merges_properties() {
        let mut doc = layout();
        let moved = set_position(&mut doc, None, "visual1", 15.5, 25.5).unwrap();
        assert_eq!(moved["position"]["x"], 15.5);
        assert_eq!(moved["position"]["y"], 25.5);
        let config = visual_config(&sections(&doc).unwrap()[0]["visualContainers"][0]).unwrap();
        assert_eq!(config["layouts"][0]["position"]["x"], 15.5);

        resize(&mut doc, Some("Overview"), "visual1", 500.0, 350.0).unwrap();
        let position = get_position(&doc, Some("Overview"), "visual1").unwrap();
        assert_eq!(position["position"]["width"], 500.0);
        assert_eq!(position["config_position"]["height"], 350.0);

        update_title(&mut doc, None, "visual1", "Revenue O'Brien", None).unwrap();
        let info = get_visual(&doc, None, "visual1").unwrap();
        assert_eq!(info["title"], "Revenue O'Brien");
        let raw = info["config"]["singleVisual"]["vcObjects"]["title"][0]["properties"]["text"]
            ["expr"]["Literal"]["Value"]
            .as_str()
            .unwrap();
        assert_eq!(raw, "'Revenue O''Brien'");

        update_properties(
            &mut doc,
            None,
            "visual1",
            &json!({"objects": {"labels": [{"properties": {"show": {"expr": {"Literal": {"Value": "true"}}}}}]}}),
            Some("/singleVisual"),
        )
        .unwrap();
        let info = get_visual(&doc, None, "visual1").unwrap();
        assert!(info["config"]["singleVisual"]["objects"]["labels"].is_array());
        assert!(
            update_properties(&mut doc, None, "visual1", &json!({"x": 1}), Some("/name")).is_err()
        );
    }

    #[test]
    fn creates_deletes_duplicates_and_copies_visuals() {
        let mut doc = layout();
        let template = sections(&doc).unwrap()[0]["visualContainers"][0].clone();

        let created = create_visual(
            &mut doc,
            "Details",
            &template,
            Some("details_visual"),
            Some(12.0),
            Some(18.0),
        )
        .unwrap();
        assert_eq!(created["name"], "details_visual");
        assert_eq!(created["position"]["x"], 12.0);
        assert_eq!(
            sections(&doc).unwrap()[1]["visualContainers"]
                .as_array()
                .unwrap()
                .len(),
            1
        );

        let duplicated = duplicate_visual(
            &mut doc,
            Some("Overview"),
            "visual1",
            Some("visual1_copy"),
            15.0,
            25.0,
        )
        .unwrap();
        assert_eq!(duplicated["name"], "visual1_copy");
        assert_eq!(duplicated["position"]["x"], 25.0);
        assert_eq!(duplicated["position"]["y"], 45.0);

        let copied = copy_visual_to_page(
            &mut doc,
            Some("Overview"),
            "visual2",
            "Details",
            Some("visual2_details"),
            5.0,
            6.0,
        )
        .unwrap();
        assert_eq!(copied["target_page"], "ReportSection2");
        assert_eq!(copied["name"], "visual2_details");

        let deleted = delete_visual(&mut doc, Some("Overview"), "visual1_copy").unwrap();
        assert_eq!(deleted["name"], "visual1_copy");
        assert!(get_visual(&doc, Some("Overview"), "visual1_copy").is_err());
    }

    #[test]
    fn changes_visual_type_fields_sort_visibility_and_z_order() {
        let mut doc = layout();
        let changed = change_visual_type(&mut doc, None, "visual1", "lineChart").unwrap();
        assert_eq!(changed["previous_type"], "barChart");
        assert_eq!(
            get_visual(&doc, None, "visual1").unwrap()["type"],
            "lineChart"
        );

        let projections = json!({"Values": [{"queryRef": "Sum(Sales.Quantity)"}]});
        let query = json!({"Commands": [{"SemanticQueryDataShapeCommand": {"Query": {
            "Version": 2,
            "From": [{"Name": "s", "Entity": "Sales"}],
            "Select": [{"Name": "Sum(Sales.Quantity)"}]
        }}}]});
        set_visual_fields(&mut doc, None, "visual1", &projections, &query).unwrap();
        let info = get_visual(&doc, None, "visual1").unwrap();
        assert_eq!(info["projections"], projections);
        assert_eq!(
            info["query"]["Commands"][0]["SemanticQueryDataShapeCommand"]["Query"]["Select"][0]
                ["Name"],
            "Sum(Sales.Quantity)"
        );

        let order_by =
            json!([{"Direction": 1, "Expression": {"Column": {"Property": "Quantity"}}}]);
        set_visual_sort(&mut doc, None, "visual1", &order_by).unwrap();
        let sorted = get_visual(&doc, None, "visual1").unwrap();
        assert_eq!(
            sorted["query"]["Commands"][0]["SemanticQueryDataShapeCommand"]["Query"]["OrderBy"],
            order_by
        );

        set_visual_visibility(&mut doc, None, "visual1", false).unwrap();
        assert_eq!(get_visual(&doc, None, "visual1").unwrap()["visible"], false);
        let visual = &sections(&doc).unwrap()[0]["visualContainers"][0];
        assert_eq!(visual["isHidden"], true);

        set_visual_z_order(&mut doc, None, "visual1", 12).unwrap();
        let position = get_position(&doc, None, "visual1").unwrap();
        assert_eq!(position["position"]["z"], 12);
        assert_eq!(position["config_position"]["z"], 12);
    }

    #[test]
    fn groups_and_locks_only_when_layout_schema_has_fields() {
        let mut doc = layout();
        let names = vec!["visual1".into(), "visual2".into()];
        assert!(group_visuals(&mut doc, "Overview", &names, None)
            .unwrap_err()
            .starts_with("unsupported_visual_grouping:"));
        assert!(lock_visuals(&mut doc, "Overview", &names, true)
            .unwrap_err()
            .starts_with("unsupported_visual_lock:"));

        for container in sections_mut(&mut doc).unwrap()[0]["visualContainers"]
            .as_array_mut()
            .unwrap()
        {
            container["groupId"] = Value::Null;
            container["isLocked"] = json!(false);
        }
        let grouped = group_visuals(&mut doc, "Overview", &names, Some("group-1")).unwrap();
        assert_eq!(grouped["group_id"], "group-1");
        assert_eq!(
            sections(&doc).unwrap()[0]["visualContainers"][0]["groupId"],
            "group-1"
        );
        assert_eq!(
            lock_visuals(&mut doc, "Overview", &names, true).unwrap()["locked"],
            true
        );
        assert_eq!(
            sections(&doc).unwrap()[0]["visualContainers"][1]["isLocked"],
            true
        );
        assert_eq!(
            ungroup_visuals(&mut doc, "Overview", &names).unwrap()["ungrouped"],
            true
        );
        assert!(sections(&doc).unwrap()[0]["visualContainers"][0]
            .get("groupId")
            .is_none());
    }

    #[test]
    fn reads_and_updates_filters_at_each_scope() {
        let mut doc = layout();
        let report = filters(
            &doc,
            &GetReportFiltersParams {
                session_id: "s".into(),
                scope: None,
                page: None,
                visual: None,
            },
        )
        .unwrap();
        assert_eq!(report["count"], 0);

        let page = filters(
            &doc,
            &GetReportFiltersParams {
                session_id: "s".into(),
                scope: Some("page".into()),
                page: Some("Details".into()),
                visual: None,
            },
        )
        .unwrap();
        assert_eq!(page["count"], 1);

        update_filters(
            &mut doc,
            &UpdateReportFiltersParams {
                session_id: "s".into(),
                scope: "page".into(),
                filters: json!([{"name": "New"}]),
                page: Some("Overview".into()),
                visual: None,
                dry_run: None,
            },
        )
        .unwrap();
        let page = filters(
            &doc,
            &GetReportFiltersParams {
                session_id: "s".into(),
                scope: Some("page".into()),
                page: Some("Overview".into()),
                visual: None,
            },
        )
        .unwrap();
        assert_eq!(page["count"], 1);
        assert_eq!(page["filters"][0]["name"], "New");
    }

    #[test]
    fn reads_fields_and_dependencies() {
        let doc = layout();
        let fields = visual_fields(&doc, None, "visual1").unwrap();
        assert_eq!(fields["count"], 2);
        assert_eq!(fields["select"][0]["entity"], "Sales");
        assert_eq!(fields["select"][0]["property"], "Amount");
        assert_eq!(fields["select"][0]["aggregation"], "sum");
        assert_eq!(fields["filters"][0]["property"], "Country");

        let deps = dependencies(&doc).unwrap();
        assert_eq!(deps["summary"]["pages"], 2);
        assert_eq!(deps["summary"]["visuals"], 2);
        assert!(deps["field_usage"]
            .as_array()
            .unwrap()
            .iter()
            .any(|field| field["field"] == "Sum(Sales.Amount)"));
    }

    #[test]
    fn validates_model_references_for_array_and_object_schema_shapes() {
        let doc = layout();
        let schema = json!({
            "tables": {
                "Sales": {
                    "columns": ["Amount", "Quantity", "Country"],
                    "measures": ["Total"]
                }
            }
        });
        assert_eq!(find_broken_references(&doc, &schema).unwrap()["count"], 0);

        let missing = json!({
            "tables": [{
                "name": "Sales",
                "columns": ["Amount", "Country"],
                "measures": []
            }]
        });
        let result = find_broken_references(&doc, &missing).unwrap();
        assert_eq!(result["count"], 1);
        assert_eq!(
            result["broken_references"][0]["field"]["property"],
            "Quantity"
        );
    }

    #[test]
    fn reports_only_unreferenced_static_resources_as_candidates() {
        let doc = json!({
            "sections": [{"config": r#"{"image":"staticResources/logo.png"}"#}]
        });
        let resources = vec![
            "StaticResources/logo.png".to_string(),
            "StaticResources/unused.svg".to_string(),
        ];
        let result = find_orphan_resources(&doc, &resources).unwrap();
        assert_eq!(result["count"], 1);
        assert_eq!(
            result["candidate_orphans"][0]["resource"],
            "StaticResources/unused.svg"
        );
    }

    #[test]
    fn reads_theme_and_bookmarks() {
        let doc = layout();
        let themes =
            json!([{"name": "Electric", "path": "BuiltInThemes/Electric.json", "kind": "builtin"}]);
        let info = theme_info(&doc, themes.as_array().unwrap()).unwrap();
        assert_eq!(info["active"], "Electric");
        assert_eq!(info["custom_theme"]["name"], "Electric");

        let mut doc = layout();
        set_theme(&mut doc, "Electric", themes.as_array().unwrap()).unwrap();
        assert!(set_theme(&mut doc, "Missing", themes.as_array().unwrap()).is_err());

        let bookmarks = bookmarks(&doc).unwrap();
        assert_eq!(bookmarks["count"], 2);
        assert_eq!(bookmarks["bookmarks"][1]["active_page"], "Overview");
        assert_eq!(bookmarks["bookmarks"][1]["hidden_visuals"][0], "visual2");
    }

    #[test]
    fn layout_encoding_round_trips_utf16le() {
        let text = "{\"sections\":[]}";
        let bytes = encode_layout(text);
        assert_eq!(&bytes[..2], &[b'{', 0]);
        assert_eq!(decode_layout(&bytes).unwrap(), text);
        let utf8 = text.as_bytes();
        assert_eq!(decode_layout(utf8).unwrap(), text);
        let raw = parse_layout(&encode_layout(&layout().to_string())).unwrap();
        assert_eq!(list_pages(&raw).unwrap()["count"], 2);
    }

    #[test]
    fn rejects_unknown_pages_and_duplicate_names() {
        let mut doc = layout();
        assert!(get_page(&doc, "Missing").is_err());
        assert!(rename_page(&mut doc, "Overview", "Details").is_err());
        assert!(delete_page(&mut doc, "Overview").is_ok());
        assert!(delete_page(&mut doc, "Details").is_err());
        assert!(delete_page(&mut doc, "Overview").is_err());
        assert!(reorder_pages(&mut doc, &["Overview".to_string()]).is_err());
    }
}
