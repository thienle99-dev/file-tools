//! csv_persistence tool group.

use super::*;

#[tool_router(router = tool_router_csv_persistence, vis = "pub(crate)")]
impl FileToolsServer {
    /// Writes the frame to CSV.
    #[tool(description = "Save session data to a CSV file.")]
    async fn save_csv(&self, Parameters(p): Parameters<SaveCsvParams>) -> Json<serde_json::Value> {
        let _permit = match self.heavy_permit().await {
            Ok(permit) => permit,
            Err(e) => return Json(err(e)),
        };
        let path = match p.file_path {
            Some(f) => std::path::PathBuf::from(f),
            None => {
                let handle = match self.csv.sessions.get(&p.session_id).await {
                    Ok(h) => h,
                    Err(e) => return Json(err(ServiceError::Session(e))),
                };
                let s = handle.read().await;
                match &s.state.file_path {
                    Some(f) => std::path::PathBuf::from(f),
                    None => {
                        return Json(serde_json::json!(ErrorResult {
                            success: false,
                            error: "session không có file nguồn; cần file_path".to_string(),
                            code: "no_target".to_string(),
                        }));
                    }
                }
            }
        };

        match self.csv.service.save(&p.session_id, &path).await {
            Ok(key) => {
                let bytes = std::fs::metadata(&key).map(|m| m.len()).unwrap_or(0);
                Json(serde_json::json!(SaveResult {
                    success: true,
                    session_id: p.session_id,
                    file_path: key.to_string_lossy().to_string(),
                    bytes,
                }))
            }
            Err(e) => Json(err(e)),
        }
    }

    /// Exports the session data to CSV, TSV, JSON, Excel, HTML, Markdown or Parquet.
    #[tool(
        description = "Export session data to CSV, TSV, JSON, Excel, HTML, Markdown or Parquet. CSV/TSV support utf-8, utf-16, utf-16-le and utf-16-be encoding."
    )]
    async fn export_csv(
        &self,
        Parameters(p): Parameters<ExportCsvParams>,
    ) -> Json<serde_json::Value> {
        let _permit = match self.heavy_permit().await {
            Ok(permit) => permit,
            Err(e) => return Json(err(e)),
        };
        let path = std::path::PathBuf::from(&p.file_path);
        match self
            .csv
            .service
            .export_with_encoding(&p.session_id, &path, &p.format, &p.encoding)
            .await
        {
            Ok(key) => {
                let bytes = std::fs::metadata(&key).map(|m| m.len()).unwrap_or(0);
                self.record_audit(&p.session_id, "EXPORT", "export_csv")
                    .await;
                Json(serde_json::json!({
                    "success": true,
                    "session_id": p.session_id,
                    "file_path": key.to_string_lossy(),
                    "format": p.format,
                    "encoding": p.encoding,
                    "bytes": bytes,
                }))
            }
            Err(e) => Json(err(e)),
        }
    }
}
