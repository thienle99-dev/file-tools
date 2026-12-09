//! excel_cells formula tool group.

use super::*;

#[tool_router(router = tool_router_excel_cells_formula, vis = "pub(crate)")]
impl CsvServer {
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
}
