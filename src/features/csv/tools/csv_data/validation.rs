//! csv_data validation tool group.

use super::*;

#[tool_router(router = tool_router_csv_validation, vis = "pub(crate)")]
impl FileToolsServer {
    #[tool(description = "Validate a session against per-column schema rules.")]
    async fn validate_schema(
        &self,
        Parameters(p): Parameters<ValidateSchemaParams>,
    ) -> Json<serde_json::Value> {
        let frame = match self.csv.service.frame(&p.session_id).await {
            Ok(frame) => frame,
            Err(error) => return Json(err(error)),
        };
        match crate::features::csv::analysis::validation::validate_schema(&frame, &p.schema) {
            Ok(result) => {
                self.record_audit(&p.session_id, "VALIDATE", "validate_schema")
                    .await;
                Json(
                    serde_json::json!({"success": true, "session_id": p.session_id, "is_valid": result["is_valid"], "summary": result["summary"], "validation_errors": result["validation_errors"]}),
                )
            }
            Err(error) => Json(validation_error(error)),
        }
    }

    #[tool(description = "Check data quality using the selected validation rules.")]
    async fn check_data_quality(
        &self,
        Parameters(p): Parameters<CheckDataQualityParams>,
    ) -> Json<serde_json::Value> {
        let frame = match self.csv.service.frame(&p.session_id).await {
            Ok(frame) => frame,
            Err(error) => return Json(err(error)),
        };
        match crate::features::csv::analysis::validation::check_data_quality(
            &frame,
            p.rules.as_deref(),
        ) {
            Ok(result) => {
                self.record_audit(&p.session_id, "QUALITY_CHECK", "check_data_quality")
                    .await;
                Json(
                    serde_json::json!({"success": true, "session_id": p.session_id, "quality_results": result["quality_results"]}),
                )
            }
            Err(error) => Json(validation_error(error)),
        }
    }

    #[tool(
        description = "Find missing, statistical, and unusual-pattern anomalies in selected columns."
    )]
    async fn find_anomalies(
        &self,
        Parameters(p): Parameters<FindAnomaliesParams>,
    ) -> Json<serde_json::Value> {
        let frame = match self.csv.service.frame(&p.session_id).await {
            Ok(frame) => frame,
            Err(error) => return Json(err(error)),
        };
        match crate::features::csv::analysis::validation::find_anomalies(
            &frame,
            p.columns.as_deref(),
            p.sensitivity.unwrap_or(0.95),
            p.methods.as_deref(),
        ) {
            Ok(result) => {
                self.record_audit(&p.session_id, "ANOMALY_DETECTION", "find_anomalies")
                    .await;
                Json(
                    serde_json::json!({"success": true, "session_id": p.session_id, "anomalies": result["anomalies"], "columns_analyzed": result["columns_analyzed"], "methods_used": result["methods_used"], "sensitivity": result["sensitivity"]}),
                )
            }
            Err(error) => Json(validation_error(error)),
        }
    }
}
