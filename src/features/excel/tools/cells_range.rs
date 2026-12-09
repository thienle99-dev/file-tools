//! excel_cells range and cell tool group.

use super::*;

#[tool_router(router = tool_router_excel_cells_range, vis = "pub(crate)")]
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
}
