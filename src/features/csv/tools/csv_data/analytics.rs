//! csv_data analytics tool group.

use super::*;

#[tool_router(router = tool_router_csv_analytics, vis = "pub(crate)")]
impl FileToolsServer {
    #[tool(description = "Compute descriptive statistics for numeric columns.")]
    async fn get_statistics(
        &self,
        Parameters(p): Parameters<GetStatisticsParams>,
    ) -> Json<serde_json::Value> {
        let frame = match self.csv.service.frame(&p.session_id).await {
            Ok(frame) => frame,
            Err(error) => return Json(err(error)),
        };
        match crate::features::csv::analysis::analytics::get_statistics(
            &frame,
            p.columns.as_deref(),
            p.include_percentiles,
        ) {
            Ok(result) => {
                self.record_audit(&p.session_id, "ANALYZE", "get_statistics")
                    .await;
                Json(
                    serde_json::json!({"success": true, "session_id": p.session_id, "statistics": result["statistics"], "columns_analyzed": result["columns_analyzed"], "total_rows": result["total_rows"]}),
                )
            }
            Err(error) => Json(validation_error(error)),
        }
    }

    #[tool(description = "Compute descriptive statistics for one column.")]
    async fn get_column_statistics(
        &self,
        Parameters(p): Parameters<GetColumnStatisticsParams>,
    ) -> Json<serde_json::Value> {
        let frame = match self.csv.service.frame(&p.session_id).await {
            Ok(frame) => frame,
            Err(error) => return Json(err(error)),
        };
        match crate::features::csv::analysis::analytics::get_column_statistics(&frame, &p.column) {
            Ok(result) => {
                self.record_audit(&p.session_id, "ANALYZE", "get_column_statistics")
                    .await;
                Json(
                    serde_json::json!({"success": true, "session_id": p.session_id, "statistics": result["statistics"]}),
                )
            }
            Err(error) => Json(validation_error(error)),
        }
    }

    #[tool(
        description = "Compute Pearson, Spearman, or Kendall tau-b correlations for numeric columns."
    )]
    async fn get_correlation_matrix(
        &self,
        Parameters(p): Parameters<GetCorrelationMatrixParams>,
    ) -> Json<serde_json::Value> {
        let frame = match self.csv.service.frame(&p.session_id).await {
            Ok(frame) => frame,
            Err(error) => return Json(err(error)),
        };
        match crate::features::csv::analysis::analytics::get_correlation_matrix(
            &frame,
            &p.method,
            p.columns.as_deref(),
            p.min_correlation,
        ) {
            Ok(result) => {
                self.record_audit(&p.session_id, "ANALYZE", "get_correlation_matrix")
                    .await;
                Json(
                    serde_json::json!({"success": true, "session_id": p.session_id, "method": result["method"], "correlation_matrix": result["correlation_matrix"], "high_correlations": result["high_correlations"], "columns_analyzed": result["columns_analyzed"]}),
                )
            }
            Err(error) => Json(validation_error(error)),
        }
    }

    #[tool(description = "Count typed values and a distinct null bucket for one column.")]
    async fn get_value_counts(
        &self,
        Parameters(p): Parameters<GetValueCountsParams>,
    ) -> Json<serde_json::Value> {
        let frame = match self.csv.service.frame(&p.session_id).await {
            Ok(frame) => frame,
            Err(error) => return Json(err(error)),
        };
        match crate::features::csv::analysis::analytics::get_value_counts(
            &frame,
            &p.column,
            p.normalize,
            p.sort,
            p.ascending,
            p.top_n,
        ) {
            Ok(result) => {
                self.record_audit(&p.session_id, "ANALYZE", "get_value_counts")
                    .await;
                Json(
                    serde_json::json!({"success": true, "session_id": p.session_id, "column": result["column"], "value_counts": result["value_counts"], "unique_values": result["unique_values"], "null_count": result["null_count"], "total_count": result["total_count"], "normalized": result["normalized"]}),
                )
            }
            Err(error) => Json(validation_error(error)),
        }
    }

    #[tool(description = "Find numeric outliers using the IQR or z-score method.")]
    async fn detect_outliers(
        &self,
        Parameters(p): Parameters<DetectOutliersParams>,
    ) -> Json<serde_json::Value> {
        let frame = match self.csv.service.frame(&p.session_id).await {
            Ok(frame) => frame,
            Err(error) => return Json(err(error)),
        };
        match crate::features::csv::analysis::analytics::detect_outliers(
            &frame,
            p.columns.as_deref(),
            &p.method,
            p.threshold,
        ) {
            Ok(result) => {
                self.record_audit(&p.session_id, "ANALYZE", "detect_outliers")
                    .await;
                Json(
                    serde_json::json!({"success": true, "session_id": p.session_id, "method": result["method"], "threshold": result["threshold"], "outliers": result["outliers"], "total_outliers": result["total_outliers"], "columns_analyzed": result["columns_analyzed"]}),
                )
            }
            Err(error) => Json(validation_error(error)),
        }
    }

    #[tool(
        description = "Profile nulls, duplicate rows, distinct counts, and common values on a bounded sample."
    )]
    async fn profile_data(
        &self,
        Parameters(p): Parameters<ProfileDataParams>,
    ) -> Json<serde_json::Value> {
        let frame = match self.csv.service.frame(&p.session_id).await {
            Ok(frame) => frame,
            Err(error) => return Json(err(error)),
        };
        match crate::features::csv::analysis::inspection::profile_data(
            &frame,
            p.max_rows.unwrap_or(100_000),
            p.include_correlations,
            p.include_outliers,
        ) {
            Ok(profile) => {
                self.record_audit(&p.session_id, "PROFILE", "profile_data")
                    .await;
                Json(serde_json::json!({
                    "success": true,
                    "session_id": p.session_id,
                    "profile": profile,
                }))
            }
            Err(error) => Json(error_response(&error, "inspection_error")),
        }
    }
}
