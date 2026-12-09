//! Report layout parameter DTOs.

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::Value;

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
