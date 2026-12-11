//! csv_data inspection tool group.

use super::*;

#[tool_router(router = tool_router_csv_inspection, vis = "pub(crate)")]
impl FileToolsServer {
    #[tool(
        description = "Preview CSV rows with head, tail, pagination, and optional column selection."
    )]
    async fn preview_data(
        &self,
        Parameters(p): Parameters<PreviewDataParams>,
    ) -> Json<serde_json::Value> {
        let frame = match self.csv.service.frame(&p.session_id).await {
            Ok(frame) => frame,
            Err(error) => return Json(err(error)),
        };
        match crate::features::csv::analysis::inspection::preview_data(
            &frame,
            p.columns.as_deref(),
            p.offset.unwrap_or(0),
            p.limit.unwrap_or(20),
            p.head_rows.unwrap_or(5),
            p.tail_rows.unwrap_or(5),
        ) {
            Ok(data) => {
                Json(serde_json::json!({"success": true, "session_id": p.session_id, "data": data}))
            }
            Err(error) => Json(error_response(&error, "inspection_error")),
        }
    }

    #[tool(
        description = "Return column names, Polars dtypes, and observed nullability for a session."
    )]
    async fn get_schema(
        &self,
        Parameters(p): Parameters<GetSchemaParams>,
    ) -> Json<serde_json::Value> {
        match self.csv.service.frame(&p.session_id).await {
            Ok(frame) => Json(serde_json::json!({
                "success": true,
                "session_id": p.session_id,
                "schema": crate::features::csv::analysis::inspection::get_schema(&frame),
            })),
            Err(error) => Json(err(error)),
        }
    }

    #[tool(
        description = "Compute per-column descriptive statistics on the first bounded number of rows."
    )]
    async fn describe_data(
        &self,
        Parameters(p): Parameters<DescribeDataParams>,
    ) -> Json<serde_json::Value> {
        let frame = match self.csv.service.frame(&p.session_id).await {
            Ok(frame) => frame,
            Err(error) => return Json(err(error)),
        };
        match crate::features::csv::analysis::inspection::describe_data(
            &frame,
            p.max_rows.unwrap_or(100_000),
        ) {
            Ok(description) => Json(serde_json::json!({
                "success": true,
                "session_id": p.session_id,
                "description": description,
            })),
            Err(error) => Json(error_response(&error, "inspection_error")),
        }
    }

    #[tool(description = "List distinct values and occurrence counts for one column.")]
    async fn get_unique_values(
        &self,
        Parameters(p): Parameters<GetUniqueValuesParams>,
    ) -> Json<serde_json::Value> {
        let frame = match self.csv.service.frame(&p.session_id).await {
            Ok(frame) => frame,
            Err(error) => return Json(err(error)),
        };
        match crate::features::csv::analysis::inspection::get_unique_values(
            &frame,
            &p.column,
            p.max_values.unwrap_or(100),
            p.include_frequency.unwrap_or(true),
        ) {
            Ok(values) => Json(serde_json::json!({
                "success": true,
                "session_id": p.session_id,
                "result": values,
            })),
            Err(error) => Json(error_response(&error, "inspection_error")),
        }
    }
}
