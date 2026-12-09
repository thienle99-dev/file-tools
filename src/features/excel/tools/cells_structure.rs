//! excel_cells row and column structure tool group.

use super::*;

#[tool_router(router = tool_router_excel_cells_structure, vis = "pub(crate)")]
impl CsvServer {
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
