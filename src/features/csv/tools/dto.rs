//! DTOs and schemas for CSV tools.
//!
//! Each tool group has its own parameter struct, generating JSON Schema via `schemars`.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Empty parameters.
#[derive(Debug, Default, Deserialize, JsonSchema)]
pub struct EmptyParams {}

#[derive(Debug, serde::Deserialize, JsonSchema)]
pub struct TextPathParams {
    pub file_path: String,
}

#[derive(Debug, serde::Deserialize, JsonSchema)]
pub struct WriteTextParams {
    pub file_path: String,
    pub content: String,
}

#[derive(Debug, serde::Deserialize, JsonSchema)]
pub struct MarkdownSectionParams {
    pub file_path: String,
    pub heading: String,
    /// One-based occurrence when the heading title is repeated.
    #[serde(default)]
    pub occurrence: Option<usize>,
}

#[derive(Debug, serde::Deserialize, JsonSchema)]
pub struct ReplaceMarkdownSectionParams {
    pub file_path: String,
    pub heading: String,
    pub content: String,
    #[serde(default)]
    pub occurrence: Option<usize>,
}

#[derive(Debug, serde::Deserialize, JsonSchema)]
pub struct SearchMarkdownParams {
    pub file_path: String,
    pub query: String,
    #[serde(default)]
    pub case_sensitive: Option<bool>,
    #[serde(default)]
    pub max_results: Option<usize>,
}

#[derive(Debug, serde::Deserialize, JsonSchema)]
pub struct ListFilesParams {
    pub directory: String,
    #[serde(default)]
    pub recursive: Option<bool>,
    #[serde(default)]
    pub pattern: Option<String>,
    #[serde(default)]
    pub max_results: Option<usize>,
}

#[derive(Debug, serde::Deserialize, JsonSchema)]
pub struct SearchFilesParams {
    pub path: String,
    pub pattern: String,
    #[serde(default)]
    pub recursive: Option<bool>,
    #[serde(default)]
    pub case_sensitive: Option<bool>,
    #[serde(default)]
    pub max_results: Option<usize>,
}

#[derive(Debug, serde::Deserialize, JsonSchema)]
pub struct ReadFileLinesParams {
    pub file_path: String,
    #[serde(default)]
    pub start_line: Option<usize>,
    #[serde(default)]
    pub line_count: Option<usize>,
}

#[derive(Debug, serde::Deserialize, JsonSchema)]
pub struct ApplyFilePatchParams {
    pub file_path: String,
    pub expected_text: String,
    pub replacement_text: String,
    #[serde(default)]
    pub dry_run: Option<bool>,
}

#[derive(Debug, serde::Deserialize, JsonSchema)]
pub struct DiffFilesParams {
    pub left_path: String,
    pub right_path: String,
    #[serde(default)]
    pub context_lines: Option<usize>,
}

#[derive(Debug, serde::Deserialize, JsonSchema)]
pub struct FileInfoParams {
    pub file_path: String,
    #[serde(default)]
    pub include_hash: Option<bool>,
}

#[derive(Debug, serde::Deserialize, JsonSchema)]
pub struct CreateDirectoryParams {
    pub directory: String,
    #[serde(default)]
    pub recursive: Option<bool>,
}

#[derive(Debug, serde::Deserialize, JsonSchema)]
pub struct CopyFileParams {
    pub source_path: String,
    pub destination_path: String,
    #[serde(default)]
    pub overwrite: Option<bool>,
}

#[derive(Debug, serde::Deserialize, JsonSchema)]
pub struct MoveFileParams {
    pub source_path: String,
    pub destination_path: String,
}

#[derive(Debug, serde::Deserialize, JsonSchema)]
pub struct DeleteFileParams {
    pub file_path: String,
    #[serde(default)]
    pub dry_run: Option<bool>,
}

#[derive(Debug, serde::Deserialize, JsonSchema)]
pub struct ReadFileBytesParams {
    pub file_path: String,
    #[serde(default)]
    pub offset: Option<u64>,
    #[serde(default)]
    pub byte_count: Option<usize>,
}

#[derive(Debug, serde::Deserialize, JsonSchema)]
pub struct FindFilesByContentParams {
    pub path: String,
    pub pattern: String,
    #[serde(default)]
    pub recursive: Option<bool>,
    #[serde(default)]
    pub case_sensitive: Option<bool>,
    #[serde(default)]
    pub max_results: Option<usize>,
}

#[derive(Debug, serde::Deserialize, JsonSchema)]
pub struct BatchReadFilesParams {
    pub file_paths: Vec<String>,
}

#[derive(Debug, serde::Deserialize, JsonSchema)]
pub struct FilePatchChange {
    pub file_path: String,
    pub expected_text: String,
    pub replacement_text: String,
}

#[derive(Debug, serde::Deserialize, JsonSchema)]
pub struct BatchApplyPatchesParams {
    pub patches: Vec<FilePatchChange>,
    #[serde(default)]
    pub dry_run: Option<bool>,
}

#[derive(Debug, serde::Deserialize, JsonSchema)]
pub struct ArchiveFilesParams {
    /// `create` or `extract`.
    pub operation: String,
    pub archive_path: String,
    #[serde(default)]
    pub source_paths: Vec<String>,
    #[serde(default)]
    pub destination_directory: Option<String>,
    #[serde(default)]
    pub dry_run: Option<bool>,
    #[serde(default)]
    pub overwrite: Option<bool>,
}

#[derive(Debug, serde::Deserialize, JsonSchema)]
pub struct InspectArchiveParams {
    pub archive_path: String,
}
#[derive(Debug, serde::Deserialize, JsonSchema)]
pub struct ListArchiveEntriesParams {
    pub archive_path: String,
}
#[derive(Debug, serde::Deserialize, JsonSchema)]
pub struct ExtractArchiveParams {
    pub archive_path: String,
    pub destination_directory: String,
    #[serde(default)]
    pub dry_run: Option<bool>,
}
#[derive(Debug, serde::Deserialize, JsonSchema)]
pub struct ExtractArchiveEntryParams {
    pub archive_path: String,
    pub entry_path: String,
    pub destination_path: String,
    #[serde(default)]
    pub overwrite: Option<bool>,
}
#[derive(Debug, serde::Deserialize, JsonSchema)]
pub struct ReadArchiveEntryParams {
    pub archive_path: String,
    pub entry_path: String,
    #[serde(default)]
    pub max_bytes: Option<u64>,
}
#[derive(Debug, serde::Deserialize, JsonSchema)]
pub struct ReplaceArchiveEntryParams {
    pub archive_path: String,
    pub entry_path: String,
    pub content: String,
    /// `utf-8` or `hex`.
    #[serde(default)]
    pub encoding: Option<String>,
    #[serde(default)]
    pub dry_run: Option<bool>,
}
#[derive(Debug, serde::Deserialize, JsonSchema)]
pub struct PackArchiveParams {
    pub source_directory: String,
    pub archive_path: String,
    #[serde(default)]
    pub recursive: Option<bool>,
    #[serde(default)]
    pub dry_run: Option<bool>,
    #[serde(default)]
    pub overwrite: Option<bool>,
}
#[derive(Debug, serde::Deserialize, JsonSchema)]
pub struct CompareArchivesParams {
    pub left_path: String,
    pub right_path: String,
}

#[derive(Debug, serde::Deserialize, JsonSchema)]
pub struct DirectoryTreeParams {
    pub directory: String,
    #[serde(default)]
    pub max_depth: Option<usize>,
    #[serde(default)]
    pub max_entries: Option<usize>,
}

/// `load_csv`.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct LoadCsvParams {
    /// CSV file path.
    pub file_path: String,
    /// File encoding. Defaults to utf-8.
    #[serde(default)]
    pub encoding: Option<String>,
    /// Delimiter. Defaults to comma.
    #[serde(default)]
    pub delimiter: Option<String>,
    /// Target session. Leave empty to create a new session.
    #[serde(default)]
    pub session_id: Option<String>,
}

/// `load_csv_from_content`.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct LoadContentParams {
    /// CSV content.
    pub content: String,
    /// Delimiter. Defaults to comma.
    #[serde(default)]
    pub delimiter: Option<String>,
    /// Target session.
    #[serde(default)]
    pub session_id: Option<String>,
    /// First row is the header. Defaults to true.
    #[serde(default = "default_true")]
    pub has_header: bool,
}

/// `load_csv_from_url`.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct LoadUrlParams {
    /// URL of the CSV to download.
    pub url: String,
    /// Delimiter. Defaults to comma.
    #[serde(default)]
    pub delimiter: Option<String>,
    /// Target session.
    #[serde(default)]
    pub session_id: Option<String>,
}

fn default_true() -> bool {
    true
}

/// `get_session_info`, `close_session`, `undo`, `redo`.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct SessionIdParams {
    pub session_id: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct PreviewDataParams {
    pub session_id: String,
    #[serde(default)]
    pub columns: Option<Vec<String>>,
    #[serde(default)]
    pub offset: Option<usize>,
    #[serde(default)]
    pub limit: Option<usize>,
    #[serde(default)]
    pub head_rows: Option<usize>,
    #[serde(default)]
    pub tail_rows: Option<usize>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct GetSchemaParams {
    pub session_id: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct DescribeDataParams {
    pub session_id: String,
    #[serde(default)]
    pub max_rows: Option<usize>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct GetUniqueValuesParams {
    pub session_id: String,
    pub column: String,
    #[serde(default)]
    pub max_values: Option<usize>,
    #[serde(default)]
    pub include_frequency: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ProfileDataParams {
    pub session_id: String,
    #[serde(default)]
    pub max_rows: Option<usize>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ValidateSchemaParams {
    pub session_id: String,
    /// Mapping from column name to validation rules.
    pub schema: serde_json::Value,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct CheckDataQualityParams {
    pub session_id: String,
    /// Optional subset of completeness, duplicates, uniqueness, data_types, outliers, consistency.
    #[serde(default)]
    pub rules: Option<Vec<String>>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct FindAnomaliesParams {
    pub session_id: String,
    #[serde(default)]
    pub columns: Option<Vec<String>>,
    /// Finite sensitivity in [0, 1]. Defaults to 0.95.
    #[serde(default)]
    pub sensitivity: Option<f64>,
    /// Optional subset of statistical, pattern, and missing.
    #[serde(default)]
    pub methods: Option<Vec<String>>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct GetStatisticsParams {
    pub session_id: String,
    #[serde(default)]
    pub columns: Option<Vec<String>>,
    #[serde(default = "default_true")]
    pub include_percentiles: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct GetColumnStatisticsParams {
    pub session_id: String,
    pub column: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct GetCorrelationMatrixParams {
    pub session_id: String,
    #[serde(default = "default_pearson")]
    pub method: String,
    #[serde(default)]
    pub columns: Option<Vec<String>>,
    #[serde(default)]
    pub min_correlation: Option<f64>,
}

fn default_pearson() -> String {
    "pearson".into()
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct GetValueCountsParams {
    pub session_id: String,
    pub column: String,
    #[serde(default)]
    pub normalize: bool,
    #[serde(default = "default_true")]
    pub sort: bool,
    #[serde(default)]
    pub ascending: bool,
    #[serde(default)]
    pub top_n: Option<usize>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct DetectOutliersParams {
    pub session_id: String,
    #[serde(default)]
    pub columns: Option<Vec<String>>,
    #[serde(default = "default_iqr")]
    pub method: String,
    #[serde(default = "default_outlier_threshold")]
    pub threshold: f64,
}

fn default_iqr() -> String {
    "iqr".into()
}
fn default_outlier_threshold() -> f64 {
    1.5
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct LoadExcelParams {
    pub file_path: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct CreateExcelParams {
    #[serde(default)]
    pub sheet_names: Vec<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct WorkbookIdParams {
    pub workbook_id: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SaveExcelParams {
    pub workbook_id: String,
    #[serde(default)]
    pub file_path: Option<String>,
    #[serde(default)]
    pub overwrite: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ExportExcelParams {
    pub workbook_id: String,
    pub file_path: String,
    #[serde(default)]
    pub sheet_name: Option<String>,
    #[serde(default)]
    pub overwrite: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct CloneWorkbookParams {
    pub workbook_id: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct CompareWorkbooksParams {
    pub left_workbook_id: String,
    pub right_workbook_id: String,
    #[serde(default)]
    pub max_cells: Option<usize>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SheetNameParams {
    pub workbook_id: String,
    pub sheet_name: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct CreateSheetParams {
    pub workbook_id: String,
    pub sheet_name: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct RenameSheetParams {
    pub workbook_id: String,
    pub old_name: String,
    pub new_name: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct CopySheetParams {
    pub workbook_id: String,
    pub source_name: String,
    pub new_name: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct MoveSheetParams {
    pub workbook_id: String,
    pub sheet_name: String,
    /// One-based target position in the workbook.
    pub position: usize,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SetSheetVisibilityParams {
    pub workbook_id: String,
    pub sheet_name: String,
    /// `visible`, `hidden`, or `very_hidden`.
    pub visibility: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SheetProtectionParams {
    pub workbook_id: String,
    pub sheet_name: String,
    #[serde(default)]
    pub password: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ReadCellParams {
    pub workbook_id: String,
    pub sheet_name: String,
    /// A1-style cell address.
    pub cell: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct WriteCellParams {
    pub workbook_id: String,
    pub sheet_name: String,
    pub cell: String,
    pub value: serde_json::Value,
    #[serde(default)]
    pub formula: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ReadRangeParams {
    pub workbook_id: String,
    pub sheet_name: String,
    /// A1-style range, for example `A1:F100`.
    pub range: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct WriteRangeParams {
    pub workbook_id: String,
    pub sheet_name: String,
    pub range: String,
    pub values: Vec<Vec<serde_json::Value>>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ClearRangeParams {
    pub workbook_id: String,
    pub sheet_name: String,
    pub range: String,
    #[serde(default)]
    pub clear_values: Option<bool>,
    #[serde(default)]
    pub clear_formulas: Option<bool>,
    #[serde(default)]
    pub clear_formatting: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct CopyRangeParams {
    pub workbook_id: String,
    pub sheet_name: String,
    pub range: String,
    pub destination_cell: String,
    #[serde(default)]
    pub shift_cells: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct MoveRangeParams {
    pub workbook_id: String,
    pub sheet_name: String,
    pub range: String,
    pub destination_cell: String,
    #[serde(default)]
    pub shift_cells: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct FindCellsParams {
    pub workbook_id: String,
    pub sheet_name: String,
    #[serde(default)]
    pub range: Option<String>,
    pub search: String,
    #[serde(default)]
    pub regex: Option<bool>,
    #[serde(default)]
    pub case_sensitive: Option<bool>,
    #[serde(default)]
    pub include_formulas: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ReplaceCellsParams {
    pub workbook_id: String,
    pub sheet_name: String,
    #[serde(default)]
    pub range: Option<String>,
    pub search: String,
    pub replacement: String,
    #[serde(default)]
    pub regex: Option<bool>,
    #[serde(default)]
    pub case_sensitive: Option<bool>,
    #[serde(default)]
    pub include_formulas: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct MergeCellsParams {
    pub workbook_id: String,
    pub sheet_name: String,
    pub range: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct UnmergeCellsParams {
    pub workbook_id: String,
    pub sheet_name: String,
    pub range: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct GetUsedRangeParams {
    pub workbook_id: String,
    pub sheet_name: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct EditExcelDimensionParams {
    pub workbook_id: String,
    pub sheet_name: String,
    /// One-based Excel row or column index.
    pub start: usize,
    pub count: usize,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SetRowHeightParams {
    pub workbook_id: String,
    pub sheet_name: String,
    pub row: usize,
    /// Height in points, from 0 to 409.
    pub height: f64,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SetColumnWidthParams {
    pub workbook_id: String,
    pub sheet_name: String,
    pub column: usize,
    /// Width in Excel character units, from 0 to 255.
    pub width: f64,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SetRowVisibilityParams {
    pub workbook_id: String,
    pub sheet_name: String,
    pub row: usize,
    pub hidden: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SetColumnVisibilityParams {
    pub workbook_id: String,
    pub sheet_name: String,
    /// One-based Excel column index.
    pub column: usize,
    pub hidden: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct FormatRangeParams {
    pub workbook_id: String,
    pub sheet_name: String,
    pub range: String,
    #[serde(default)]
    pub bold: Option<bool>,
    #[serde(default)]
    pub italic: Option<bool>,
    #[serde(default)]
    pub font_name: Option<String>,
    #[serde(default)]
    pub font_size: Option<f64>,
    #[serde(default)]
    pub font_color: Option<String>,
    #[serde(default)]
    pub background_color: Option<String>,
    #[serde(default)]
    pub border: Option<String>,
    #[serde(default)]
    pub border_color: Option<String>,
    #[serde(default)]
    pub alignment: Option<String>,
    #[serde(default)]
    pub wrap_text: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct GetCellFormatParams {
    pub workbook_id: String,
    pub sheet_name: String,
    pub cell: String,
}
#[derive(Debug, Deserialize, JsonSchema)]
pub struct SetNumberFormatParams {
    pub workbook_id: String,
    pub sheet_name: String,
    pub range: String,
    pub number_format: String,
}
#[derive(Debug, Deserialize, JsonSchema)]
pub struct AutoFitColumnsParams {
    pub workbook_id: String,
    pub sheet_name: String,
    #[serde(default)]
    pub range: Option<String>,
}
#[derive(Debug, Deserialize, JsonSchema)]
pub struct ConditionalFormattingParams {
    pub workbook_id: String,
    pub sheet_name: String,
    pub range: String,
    /// One of: equal, not_equal, greater_than, greater_or_equal, less_than, less_or_equal, between.
    pub operator: String,
    pub value: f64,
    #[serde(default)]
    pub second_value: Option<f64>,
    #[serde(default)]
    pub background_color: Option<String>,
    #[serde(default)]
    pub font_color: Option<String>,
    #[serde(default)]
    pub bold: Option<bool>,
}
#[derive(Debug, Deserialize, JsonSchema)]
pub struct FreezePanesParams {
    pub workbook_id: String,
    pub sheet_name: String,
    pub rows: usize,
    pub columns: usize,
}
#[derive(Debug, Deserialize, JsonSchema)]
pub struct PageLayoutParams {
    pub workbook_id: String,
    pub sheet_name: String,
    /// `letter`, `legal`, `a3`, `a4`, `a5`, `executive`, `tabloid`, or `b5`.
    pub paper_size: String,
    /// `portrait` or `landscape`.
    pub orientation: String,
    #[serde(default)]
    pub left_margin: Option<f64>,
    #[serde(default)]
    pub right_margin: Option<f64>,
    #[serde(default)]
    pub top_margin: Option<f64>,
    #[serde(default)]
    pub bottom_margin: Option<f64>,
}
#[derive(Debug, Deserialize, JsonSchema)]
pub struct SetPrintAreaParams {
    pub workbook_id: String,
    pub sheet_name: String,
    #[serde(default)]
    pub range: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SetFormulaParams {
    pub workbook_id: String,
    pub sheet_name: String,
    /// One cell or rectangular A1 range. Relative references fill from the first cell.
    pub range: String,
    pub formula: String,
}
#[derive(Debug, Deserialize, JsonSchema)]
pub struct GetFormulasParams {
    pub workbook_id: String,
    #[serde(default)]
    pub sheet_name: Option<String>,
    #[serde(default)]
    pub range: Option<String>,
}
#[derive(Debug, Deserialize, JsonSchema)]
pub struct ValidateFormulasParams {
    pub workbook_id: String,
    #[serde(default)]
    pub sheet_name: Option<String>,
}
#[derive(Debug, Deserialize, JsonSchema)]
pub struct CalculateWorkbookParams {
    pub workbook_id: String,
    #[serde(default)]
    pub sheet_name: Option<String>,
}
#[derive(Debug, Deserialize, JsonSchema)]
pub struct FormulaDependenciesParams {
    pub workbook_id: String,
    pub sheet_name: String,
    pub cell: String,
}
#[derive(Debug, Deserialize, JsonSchema)]
pub struct FillFormulaParams {
    pub workbook_id: String,
    pub sheet_name: String,
    pub source_cell: String,
    pub destination_range: String,
}

/// One filter condition.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct FilterCondition {
    pub column: String,
    /// `==`, `!=`, `>`, `<`, `>=`, `<=`, `contains`, `starts_with`,
    /// `ends_with`, `in`, `not_in`, `is_null`, `not_null`.
    pub operator: String,
    /// Comparison value. Leave empty for `is_null`/`not_null`.
    #[serde(default)]
    pub value: Option<serde_json::Value>,
}

/// `filter_rows`.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct FilterRowsParams {
    pub session_id: String,
    pub conditions: Vec<FilterCondition>,
    /// `and` or `or`. Defaults to `and`.
    #[serde(default = "default_and")]
    pub mode: String,
}

fn default_and() -> String {
    "and".to_string()
}

/// One sort column.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct SortSpec {
    pub column: String,
    #[serde(default = "default_true")]
    pub ascending: bool,
}

/// `sort_data`.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct SortDataParams {
    pub session_id: String,
    pub columns: Vec<SortSpec>,
}

/// `group_by_aggregate`.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct GroupByParams {
    pub session_id: String,
    pub group_by: Vec<String>,
    /// Column → aggregate function mapping (`count`, `sum`, `mean`, `min`, `max`).
    pub aggregations: std::collections::BTreeMap<String, String>,
}

/// `select_columns`, `remove_columns`.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct ColumnsParams {
    pub session_id: String,
    pub columns: Vec<String>,
}

/// `rename_columns`.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct RenameColumnsParams {
    pub session_id: String,
    /// Old name → new name mapping.
    pub mapping: std::collections::BTreeMap<String, String>,
}

/// `add_column`.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct AddColumnParams {
    pub session_id: String,
    pub name: String,
    /// Constant value for every row.
    #[serde(default)]
    pub value: Option<serde_json::Value>,
    /// Formula following the closed grammar.
    #[serde(default)]
    pub formula: Option<String>,
}

/// `save_csv`.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct SaveCsvParams {
    pub session_id: String,
    /// Write target. Leave empty to overwrite the session's source file.
    #[serde(default)]
    pub file_path: Option<String>,
}

/// `change_column_type`.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct ChangeColumnTypeParams {
    pub session_id: String,
    pub column: String,
    /// `int`, `float`, `str`, `bool`, `datetime`, `category`.
    pub dtype: String,
    /// `coerce` (default), `raise`, `ignore`.
    #[serde(default = "default_coerce")]
    pub errors: String,
}

fn default_coerce() -> String {
    "coerce".to_string()
}

/// `fill_missing_values`.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct FillMissingParams {
    pub session_id: String,
    /// `drop`, `fill`, `forward`, `backward`, `mean`, `median`, `mode`.
    #[serde(default = "default_drop")]
    pub strategy: String,
    /// Fill value for the `fill` strategy.
    #[serde(default)]
    pub value: Option<serde_json::Value>,
    /// Columns to apply to. Leave empty for all.
    #[serde(default)]
    pub columns: Option<Vec<String>>,
}

fn default_drop() -> String {
    "drop".to_string()
}

/// `remove_duplicates`.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct RemoveDuplicatesParams {
    pub session_id: String,
    /// Columns to consider. Leave empty for all.
    #[serde(default)]
    pub subset: Option<Vec<String>>,
    /// `first` (default), `last`, `none`.
    #[serde(default = "default_first")]
    pub keep: String,
}

fn default_first() -> String {
    "first".to_string()
}

/// `update_column`.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct UpdateColumnParams {
    pub session_id: String,
    pub column: String,
    /// `replace`, `extract`, `split`, `strip`, `upper`, `lower`, `fill`.
    pub operation: String,
    /// Value for `fill`/`split`.
    #[serde(default)]
    pub value: Option<serde_json::Value>,
    /// Pattern for `replace`/`extract`/`split`.
    #[serde(default)]
    pub pattern: Option<String>,
    /// Replacement for `replace`.
    #[serde(default)]
    pub replacement: Option<String>,
}

/// `restore_to_operation`.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct RestoreParams {
    pub session_id: String,
    /// Target revision ID.
    pub operation_id: String,
}

/// `export_history`.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct ExportHistoryParams {
    pub session_id: String,
    pub file_path: String,
    /// `json` (default) or `csv`.
    #[serde(default = "default_json")]
    pub format: String,
}

fn default_json() -> String {
    "json".to_string()
}

/// `export_csv`.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct ExportCsvParams {
    pub session_id: String,
    pub file_path: String,
    /// `csv` (default), `tsv`, `json`, `excel`, `html`, `markdown`, `parquet`.
    #[serde(default = "default_csv")]
    pub format: String,
    /// Text encoding. `utf-16`, `utf-16-le`, and `utf-16-be` apply to CSV/TSV;
    /// other formats accept `utf-8` only.
    #[serde(default = "default_utf8")]
    pub encoding: String,
}

fn default_csv() -> String {
    "csv".to_string()
}

fn default_utf8() -> String {
    "utf-8".to_string()
}

/// `configure_auto_save`.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct ConfigureAutoSaveParams {
    pub session_id: String,
    /// Enable or disable. Off by default for new sessions.
    pub enabled: bool,
    /// `disabled`, `after_operation`, `periodic`, `hybrid`.
    #[serde(default)]
    pub mode: Option<String>,
    /// `overwrite`, `backup`, `versioned`, `custom`.
    #[serde(default)]
    pub strategy: Option<String>,
    /// Interval for periodic/hybrid, in seconds.
    #[serde(default)]
    pub interval_seconds: Option<u64>,
    /// Number of backup/version files to keep.
    #[serde(default)]
    pub max_backups: Option<usize>,
    /// Directory for backup/versioned.
    #[serde(default)]
    pub backup_dir: Option<String>,
    /// Target for the custom strategy.
    #[serde(default)]
    pub custom_path: Option<String>,
}

/// Result of `configure_auto_save` and `get_auto_save_status`.
#[derive(Debug, Serialize, JsonSchema)]
pub struct AutoSaveStatusResult {
    pub success: bool,
    pub session_id: String,
    pub enabled: bool,
    pub mode: String,
    pub strategy: String,
    pub interval_seconds: u64,
    pub max_backups: usize,
    pub backup_dir: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub custom_path: Option<String>,
    pub timer_running: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dirty_revision: Option<u64>,
}

/// Common result for a mutation.
#[derive(Debug, Serialize, JsonSchema)]
pub struct MutationResult {
    pub success: bool,
    pub session_id: String,
    pub revision_id: String,
    pub rows: usize,
    pub columns: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub save: Option<SaveInfo>,
}

/// Save status after a mutation.
#[derive(Debug, Serialize, JsonSchema)]
pub struct SaveInfo {
    pub success: bool,
    pub dirty: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
}

/// Result of `load_csv`.
#[derive(Debug, Serialize, JsonSchema)]
pub struct LoadResult {
    pub success: bool,
    pub session_id: String,
    pub revision_id: String,
    pub rows: usize,
    pub columns: usize,
    pub column_names: Vec<String>,
    /// First 5 rows.
    pub preview: Vec<serde_json::Value>,
}

/// Session information.
#[derive(Debug, Serialize, JsonSchema)]
pub struct SessionInfoResult {
    pub success: bool,
    pub session_id: String,
    pub rows: usize,
    pub columns: usize,
    pub column_names: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file_path: Option<String>,
    pub revisions: usize,
    pub can_undo: bool,
    pub can_redo: bool,
}

/// Result of `filter_rows`.
#[derive(Debug, Serialize, JsonSchema)]
pub struct FilterResult {
    pub success: bool,
    pub session_id: String,
    pub revision_id: String,
    pub rows_before: usize,
    pub rows_after: usize,
    pub rows_filtered: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub save: Option<SaveInfo>,
}

/// Result of `group_by_aggregate`.
#[derive(Debug, Serialize, JsonSchema)]
pub struct GroupResult {
    pub success: bool,
    pub session_id: String,
    pub revision_id: String,
    pub rows: usize,
    pub columns: Vec<String>,
    pub data: Vec<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub save: Option<SaveInfo>,
}

/// Result of `save_csv`.
#[derive(Debug, Serialize, JsonSchema)]
pub struct SaveResult {
    pub success: bool,
    pub session_id: String,
    pub file_path: String,
    pub bytes: u64,
}

/// Result of `get_history`.
#[derive(Debug, Serialize, JsonSchema)]
pub struct HistoryResult {
    pub success: bool,
    pub session_id: String,
    pub revisions: Vec<crate::features::csv::history::RevisionView>,
}

/// Error returned to the client.
#[derive(Debug, Serialize, JsonSchema)]
pub struct ErrorResult {
    pub success: bool,
    pub error: String,
    pub code: String,
}
