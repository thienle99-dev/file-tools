use schemars::JsonSchema;
use serde::Deserialize;

#[derive(Debug, Deserialize, JsonSchema)]
pub struct LoadExcelParams {
    pub file_path: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ValidateExcelParams {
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

/// `save_excel_preserving_format`.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct SavePreservingParams {
    pub workbook_id: String,
    #[serde(default)]
    pub file_path: Option<String>,
    #[serde(default)]
    pub overwrite: Option<bool>,
}

/// `combine_excel_sheets`.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct CombineExcelSheetsParams {
    pub workbook_id: String,
    /// Sheets to stack, in order. Each sheet's first row is its header.
    pub sheet_names: Vec<String>,
    /// Write into an existing session instead of creating one.
    #[serde(default)]
    pub session_id: Option<String>,
    /// Fail on a column whose dtype differs instead of casting with a warning.
    #[serde(default)]
    pub strict_types: Option<bool>,
}

/// `combine_excel_files`.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct CombineExcelFilesParams {
    /// Workbook files to stack, in order.
    pub file_paths: Vec<String>,
    /// Sheet to read from every file; defaults to the first sheet.
    #[serde(default)]
    pub sheet_name: Option<String>,
    #[serde(default)]
    pub session_id: Option<String>,
    #[serde(default)]
    pub strict_types: Option<bool>,
}

/// `split_excel_by_column`.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct SplitExcelByColumnParams {
    pub session_id: String,
    /// Column whose distinct values become separate workbooks.
    pub column: String,
    /// Directory that receives one `.xlsx` per group.
    pub output_dir: String,
    /// File name template; `{value}` is replaced by the group value.
    #[serde(default)]
    pub file_name_pattern: Option<String>,
    /// Preview the groups and destinations without writing. Defaults to true.
    #[serde(default)]
    pub dry_run: Option<bool>,
}

/// `excel_range_to_session`.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct ExcelRangeToSessionParams {
    pub workbook_id: String,
    pub sheet_name: String,
    /// A1 range to read, e.g. `A1:D50`.
    pub range: String,
    /// Use the first row of the range as the header. Defaults to true.
    #[serde(default)]
    pub header: Option<bool>,
    /// Write into an existing session instead of creating one.
    #[serde(default)]
    pub session_id: Option<String>,
}

/// `session_to_excel_range`.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct SessionToExcelRangeParams {
    pub session_id: String,
    pub workbook_id: String,
    pub sheet_name: String,
    /// Top-left cell of the destination block, e.g. `A1`.
    pub start_cell: String,
    /// Write the session column names above the data. Defaults to true.
    #[serde(default)]
    pub include_header: Option<bool>,
    /// Only write these columns, in this order.
    #[serde(default)]
    pub columns: Option<Vec<String>>,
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
