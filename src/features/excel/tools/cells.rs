//! excel_cells tool group.

use super::*;

#[tool_router(router = tool_router_excel_cells, vis = "pub(crate)")]
impl CsvServer {
    #[tool(description = "Read a cell value and its formula and format metadata.")]
    async fn read_cell(
        &self,
        Parameters(p): Parameters<ReadCellParams>,
    ) -> Json<serde_json::Value> {
        cell_tool_response(
            self.workbooks
                .read_cell(&p.workbook_id, &p.sheet_name, &p.cell)
                .await,
        )
    }
    #[tool(description = "Write a value or formula to a worksheet cell.")]
    async fn write_cell(
        &self,
        Parameters(p): Parameters<WriteCellParams>,
    ) -> Json<serde_json::Value> {
        cell_tool_response(
            self.workbooks
                .write_cell(&p.workbook_id, &p.sheet_name, &p.cell, p.value, p.formula)
                .await,
        )
    }
    #[tool(description = "Read a bounded A1-style worksheet range.")]
    async fn read_range(
        &self,
        Parameters(p): Parameters<ReadRangeParams>,
    ) -> Json<serde_json::Value> {
        cell_tool_response(
            self.workbooks
                .read_range(&p.workbook_id, &p.sheet_name, &p.range)
                .await,
        )
    }
    #[tool(
        description = "Write a rectangular matrix beginning at the supplied A1-style range start."
    )]
    async fn write_range(
        &self,
        Parameters(p): Parameters<WriteRangeParams>,
    ) -> Json<serde_json::Value> {
        cell_tool_response(
            self.workbooks
                .write_range(&p.workbook_id, &p.sheet_name, &p.range, p.values)
                .await,
        )
    }
    #[tool(
        description = "Clear cell values and formulas in a bounded worksheet range; optionally clear format metadata."
    )]
    async fn clear_range(
        &self,
        Parameters(p): Parameters<ClearRangeParams>,
    ) -> Json<serde_json::Value> {
        cell_tool_response(
            self.workbooks
                .clear_range(
                    &p.workbook_id,
                    &p.sheet_name,
                    &p.range,
                    p.clear_values.unwrap_or(true),
                    p.clear_formulas.unwrap_or(true),
                    p.clear_formatting.unwrap_or(false),
                )
                .await,
        )
    }
    #[tool(description = "Copy a worksheet range to another A1-style cell.")]
    async fn copy_range(
        &self,
        Parameters(p): Parameters<CopyRangeParams>,
    ) -> Json<serde_json::Value> {
        cell_tool_response(
            self.workbooks
                .copy_range(&p.workbook_id, &p.sheet_name, &p.range, &p.destination_cell)
                .await,
        )
    }
    #[tool(description = "Move a worksheet range to another A1-style cell.")]
    async fn move_range(
        &self,
        Parameters(p): Parameters<MoveRangeParams>,
    ) -> Json<serde_json::Value> {
        cell_tool_response(
            self.workbooks
                .move_range(&p.workbook_id, &p.sheet_name, &p.range, &p.destination_cell)
                .await,
        )
    }
    #[tool(
        description = "Find values or formulas in a worksheet; regex search is optional and results are capped."
    )]
    async fn find_cells(
        &self,
        Parameters(p): Parameters<FindCellsParams>,
    ) -> Json<serde_json::Value> {
        cell_tool_response(
            self.workbooks
                .find_cells(
                    &p.workbook_id,
                    &p.sheet_name,
                    p.range.as_deref(),
                    &p.search,
                    p.regex.unwrap_or(false),
                    p.case_sensitive.unwrap_or(false),
                    p.include_formulas.unwrap_or(false),
                )
                .await,
        )
    }
    #[tool(description = "Replace matching values in a worksheet, optionally using regex.")]
    async fn replace_cells(
        &self,
        Parameters(p): Parameters<ReplaceCellsParams>,
    ) -> Json<serde_json::Value> {
        cell_tool_response(
            self.workbooks
                .replace_cells(
                    &p.workbook_id,
                    &p.sheet_name,
                    p.range.as_deref(),
                    &p.search,
                    &p.replacement,
                    p.regex.unwrap_or(false),
                    p.case_sensitive.unwrap_or(false),
                    p.include_formulas.unwrap_or(false),
                )
                .await,
        )
    }
    #[tool(description = "Merge a worksheet range.")]
    async fn merge_cells(
        &self,
        Parameters(p): Parameters<MergeCellsParams>,
    ) -> Json<serde_json::Value> {
        cell_tool_response(
            self.workbooks
                .merge_cells(&p.workbook_id, &p.sheet_name, &p.range)
                .await,
        )
    }
    #[tool(description = "Unmerge a worksheet range.")]
    async fn unmerge_cells(
        &self,
        Parameters(p): Parameters<UnmergeCellsParams>,
    ) -> Json<serde_json::Value> {
        cell_tool_response(
            self.workbooks
                .unmerge_cells(&p.workbook_id, &p.sheet_name, &p.range)
                .await,
        )
    }
    #[tool(description = "Get the worksheet's used cell range.")]
    async fn get_used_range(
        &self,
        Parameters(p): Parameters<GetUsedRangeParams>,
    ) -> Json<serde_json::Value> {
        cell_tool_response(
            self.workbooks
                .get_used_range(&p.workbook_id, &p.sheet_name)
                .await,
        )
    }
    #[tool(
        description = "Apply font, fill, border, alignment, and wrapping options to a bounded A1 range."
    )]
    async fn format_range(
        &self,
        Parameters(p): Parameters<FormatRangeParams>,
    ) -> Json<serde_json::Value> {
        let patch = crate::features::excel::CellFormatPatch {
            bold: p.bold,
            italic: p.italic,
            font_name: p.font_name,
            font_size: p.font_size,
            font_color: p.font_color,
            background_color: p.background_color,
            border: p.border,
            border_color: p.border_color,
            alignment: p.alignment,
            wrap_text: p.wrap_text,
        };
        cell_tool_response(
            self.workbooks
                .format_range(&p.workbook_id, &p.sheet_name, &p.range, patch)
                .await,
        )
    }
    #[tool(description = "Read the stored formatting metadata for a worksheet cell.")]
    async fn get_cell_format(
        &self,
        Parameters(p): Parameters<GetCellFormatParams>,
    ) -> Json<serde_json::Value> {
        cell_tool_response(
            self.workbooks
                .get_cell_format(&p.workbook_id, &p.sheet_name, &p.cell)
                .await,
        )
    }
    #[tool(
        description = "Set an Excel custom number format on an A1 range, such as currency, percentage, or date."
    )]
    async fn set_number_format(
        &self,
        Parameters(p): Parameters<SetNumberFormatParams>,
    ) -> Json<serde_json::Value> {
        cell_tool_response(
            self.workbooks
                .set_number_format(&p.workbook_id, &p.sheet_name, &p.range, p.number_format)
                .await,
        )
    }
    #[tool(
        description = "Estimate and persist widths for columns in the used sheet or an optional A1 range."
    )]
    async fn auto_fit_columns(
        &self,
        Parameters(p): Parameters<AutoFitColumnsParams>,
    ) -> Json<serde_json::Value> {
        cell_tool_response(
            self.workbooks
                .auto_fit_columns(&p.workbook_id, &p.sheet_name, p.range.as_deref())
                .await,
        )
    }
    #[tool(description = "Add a numeric conditional formatting rule to an A1 range.")]
    async fn set_conditional_formatting(
        &self,
        Parameters(p): Parameters<ConditionalFormattingParams>,
    ) -> Json<serde_json::Value> {
        let format = crate::features::excel::CellFormat {
            bold: p.bold.unwrap_or(false),
            font_color: p.font_color,
            background_color: p.background_color,
            ..Default::default()
        };
        cell_tool_response(
            self.workbooks
                .set_conditional_formatting(
                    &p.workbook_id,
                    &p.sheet_name,
                    &p.range,
                    &p.operator,
                    p.value,
                    p.second_value,
                    format,
                )
                .await,
        )
    }
    #[tool(
        description = "Freeze the specified number of leading rows and columns; use zero for either axis to leave it unfrozen."
    )]
    async fn set_freeze_panes(
        &self,
        Parameters(p): Parameters<FreezePanesParams>,
    ) -> Json<serde_json::Value> {
        cell_tool_response(
            self.workbooks
                .set_freeze_panes(&p.workbook_id, &p.sheet_name, p.rows, p.columns)
                .await,
        )
    }
    #[tool(description = "Set paper size, page orientation, and page margins in inches.")]
    async fn set_page_layout(
        &self,
        Parameters(p): Parameters<PageLayoutParams>,
    ) -> Json<serde_json::Value> {
        cell_tool_response(
            self.workbooks
                .set_page_layout(
                    &p.workbook_id,
                    &p.sheet_name,
                    &p.paper_size,
                    &p.orientation,
                    [
                        p.left_margin.unwrap_or(0.7),
                        p.right_margin.unwrap_or(0.7),
                        p.top_margin.unwrap_or(0.75),
                        p.bottom_margin.unwrap_or(0.75),
                    ],
                )
                .await,
        )
    }
    #[tool(description = "Set or clear the worksheet print area using an A1 range.")]
    async fn set_print_area(
        &self,
        Parameters(p): Parameters<SetPrintAreaParams>,
    ) -> Json<serde_json::Value> {
        cell_tool_response(
            self.workbooks
                .set_print_area(&p.workbook_id, &p.sheet_name, p.range.as_deref())
                .await,
        )
    }
    #[tool(
        description = "Write a formula into a cell or range, translating relative references across the range."
    )]
    async fn set_formula(
        &self,
        Parameters(p): Parameters<SetFormulaParams>,
    ) -> Json<serde_json::Value> {
        cell_tool_response(
            self.workbooks
                .set_formula(&p.workbook_id, &p.sheet_name, &p.range, &p.formula)
                .await,
        )
    }
    #[tool(description = "List formulas, optionally filtered by worksheet and A1 range.")]
    async fn get_formulas(
        &self,
        Parameters(p): Parameters<GetFormulasParams>,
    ) -> Json<serde_json::Value> {
        cell_tool_response(
            self.workbooks
                .get_formulas(&p.workbook_id, p.sheet_name.as_deref(), p.range.as_deref())
                .await,
        )
    }
    #[tool(description = "Validate stored formula syntax and identify circular references.")]
    async fn validate_formulas(
        &self,
        Parameters(p): Parameters<ValidateFormulasParams>,
    ) -> Json<serde_json::Value> {
        cell_tool_response(
            self.workbooks
                .validate_formulas(&p.workbook_id, p.sheet_name.as_deref())
                .await,
        )
    }
    #[tool(
        description = "Calculate formulas using arithmetic and the supported SUM, AVERAGE, MIN, MAX, COUNT, ABS, and ROUND functions."
    )]
    async fn calculate_workbook(
        &self,
        Parameters(p): Parameters<CalculateWorkbookParams>,
    ) -> Json<serde_json::Value> {
        cell_tool_response(
            self.workbooks
                .calculate_workbook(&p.workbook_id, p.sheet_name.as_deref())
                .await,
        )
    }
    #[tool(
        description = "Show direct cell references and formulas that depend on the selected cell."
    )]
    async fn get_formula_dependencies(
        &self,
        Parameters(p): Parameters<FormulaDependenciesParams>,
    ) -> Json<serde_json::Value> {
        cell_tool_response(
            self.workbooks
                .get_formula_dependencies(&p.workbook_id, &p.sheet_name, &p.cell)
                .await,
        )
    }
    #[tool(
        description = "Fill a formula from a source cell into an A1 range, adjusting relative references."
    )]
    async fn fill_formula(
        &self,
        Parameters(p): Parameters<FillFormulaParams>,
    ) -> Json<serde_json::Value> {
        cell_tool_response(
            self.workbooks
                .fill_formula(
                    &p.workbook_id,
                    &p.sheet_name,
                    &p.source_cell,
                    &p.destination_range,
                )
                .await,
        )
    }
    #[tool(
        description = "Insert one or more rows at a one-based worksheet row index; shifts cells and metadata down."
    )]
    async fn insert_excel_rows(
        &self,
        Parameters(p): Parameters<EditExcelDimensionParams>,
    ) -> Json<serde_json::Value> {
        cell_tool_response(
            self.workbooks
                .edit_excel_rows(&p.workbook_id, &p.sheet_name, p.start, p.count, true)
                .await,
        )
    }
    #[tool(
        description = "Delete rows at a one-based worksheet row index; shifts following cells and metadata up."
    )]
    async fn delete_excel_rows(
        &self,
        Parameters(p): Parameters<EditExcelDimensionParams>,
    ) -> Json<serde_json::Value> {
        cell_tool_response(
            self.workbooks
                .edit_excel_rows(&p.workbook_id, &p.sheet_name, p.start, p.count, false)
                .await,
        )
    }
    #[tool(
        description = "Insert one or more columns at a one-based worksheet column index; shifts cells and metadata right."
    )]
    async fn insert_excel_columns(
        &self,
        Parameters(p): Parameters<EditExcelDimensionParams>,
    ) -> Json<serde_json::Value> {
        cell_tool_response(
            self.workbooks
                .edit_excel_columns(&p.workbook_id, &p.sheet_name, p.start, p.count, true)
                .await,
        )
    }
    #[tool(
        description = "Delete columns at a one-based worksheet column index; shifts following cells and metadata left."
    )]
    async fn delete_excel_columns(
        &self,
        Parameters(p): Parameters<EditExcelDimensionParams>,
    ) -> Json<serde_json::Value> {
        cell_tool_response(
            self.workbooks
                .edit_excel_columns(&p.workbook_id, &p.sheet_name, p.start, p.count, false)
                .await,
        )
    }
    #[tool(description = "Set a worksheet row height in points (0 to 409).")]
    async fn set_row_height(
        &self,
        Parameters(p): Parameters<SetRowHeightParams>,
    ) -> Json<serde_json::Value> {
        cell_tool_response(
            self.workbooks
                .set_row_height(&p.workbook_id, &p.sheet_name, p.row, p.height)
                .await,
        )
    }
    #[tool(description = "Set a worksheet column width in Excel character units (0 to 255).")]
    async fn set_column_width(
        &self,
        Parameters(p): Parameters<SetColumnWidthParams>,
    ) -> Json<serde_json::Value> {
        cell_tool_response(
            self.workbooks
                .set_column_width(&p.workbook_id, &p.sheet_name, p.column, p.width)
                .await,
        )
    }
    #[tool(description = "Hide or show a one-based worksheet row.")]
    async fn set_row_visibility(
        &self,
        Parameters(p): Parameters<SetRowVisibilityParams>,
    ) -> Json<serde_json::Value> {
        cell_tool_response(
            self.workbooks
                .set_row_visibility(&p.workbook_id, &p.sheet_name, p.row, p.hidden)
                .await,
        )
    }
    #[tool(description = "Hide or show a one-based worksheet column.")]
    async fn set_column_visibility(
        &self,
        Parameters(p): Parameters<SetColumnVisibilityParams>,
    ) -> Json<serde_json::Value> {
        cell_tool_response(
            self.workbooks
                .set_column_visibility(&p.workbook_id, &p.sheet_name, p.column, p.hidden)
                .await,
        )
    }
}
