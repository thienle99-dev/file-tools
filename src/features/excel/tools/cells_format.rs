//! excel_cells formatting and layout tool group.

use super::*;

#[tool_router(router = tool_router_excel_cells_format, vis = "pub(crate)")]
impl CsvServer {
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
}
