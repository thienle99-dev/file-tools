//! Adapter MCP cho feature CSV.
//!
//! Sở hữu schema, validate input, format output và mapping lỗi MCP.
//! Tên tool và schema giữ theo compatibility matrix.

pub mod dto;

use std::sync::Arc;

use rmcp::handler::server::wrapper::{Json, Parameters};
use rmcp::model::{Implementation, ServerCapabilities, ServerConfig};
use rmcp::{tool, tool_handler, tool_router, ServerHandler};
use schemars::JsonSchema;
use serde::Serialize;

use crate::config::Config;
use crate::features::csv::engine::transformations as tf;
use crate::features::csv::service::{CsvService, ServiceError};
use crate::features::csv::session::manager::SessionManager;
use crate::server::ServerInfo;
use crate::shared::file_io::write_coordinator::WriteCoordinator;

use dto::*;

/// Trạng thái dùng chung của server, truyền vào mọi tool.
#[derive(Clone)]
pub struct CsvServer {
    info: ServerInfo,
    service: Arc<CsvService>,
    sessions: Arc<SessionManager>,
    coordinator: Arc<WriteCoordinator>,
}

/// Kết quả `health_check`.
#[derive(Debug, Serialize, JsonSchema)]
pub struct HealthCheckResult {
    pub success: bool,
    pub status: String,
    pub version: String,
    pub active_sessions: usize,
    pub max_sessions: usize,
    pub session_ttl_minutes: u64,
}

/// Kết quả `get_server_info`.
#[derive(Debug, Serialize, JsonSchema)]
pub struct ServerInfoResult {
    pub name: String,
    pub version: String,
    pub description: String,
    pub max_file_size_mb: u64,
    pub session_timeout_minutes: u64,
    pub max_sessions: usize,
    pub supported_formats: Vec<String>,
}

/// Chuyển lỗi service thành phản hồi lỗi có mã.
fn err(e: ServiceError) -> serde_json::Value {
    serde_json::json!(ErrorResult {
        success: false,
        error: e.to_string(),
        code: e.code().to_string(),
    })
}

/// Đọc CSV từ đường dẫn thành DataFrame.
fn read_csv_file(path: &str, delimiter: &str) -> Result<polars::prelude::DataFrame, ServiceError> {
    use polars::prelude::*;

    let mut parse = CsvParseOptions::default();
    if let Some(b) = delimiter.as_bytes().first() {
        parse = parse.with_separator(*b);
    }
    CsvReadOptions::default()
        .with_parse_options(parse)
        .try_into_reader_with_file_path(Some(path.into()))
        .map_err(|e| ServiceError::Engine(e.to_string()))?
        .finish()
        .map_err(|e| ServiceError::Engine(e.to_string()))
}

/// Đọc CSV từ chuỗi.
fn read_csv_content(
    content: &str,
    delimiter: &str,
    has_header: bool,
) -> Result<polars::prelude::DataFrame, ServiceError> {
    use polars::prelude::*;

    let mut parse = CsvParseOptions::default();
    if let Some(b) = delimiter.as_bytes().first() {
        parse = parse.with_separator(*b);
    }
    CsvReadOptions::default()
        .with_parse_options(parse)
        .with_has_header(has_header)
        .into_reader_with_file_handle(std::io::Cursor::new(content.as_bytes().to_vec()))
        .finish()
        .map_err(|e| ServiceError::Engine(e.to_string()))
}

#[tool_router]
impl CsvServer {
    /// Tạo server với cấu hình hiệu lực và coordinator dùng chung.
    pub fn new(config: &Config, coordinator: Arc<WriteCoordinator>) -> Self {
        let sessions = Arc::new(SessionManager::new(
            config.max_sessions,
            config.session_timeout_minutes,
            100,
            coordinator.clone(),
        ));
        let service = Arc::new(CsvService::new(sessions.clone(), coordinator.clone()));
        Self {
            info: ServerInfo::from_config(config),
            service,
            sessions,
            coordinator,
        }
    }

    /// Kiểm tra trạng thái server.
    #[tool(description = "Check the health status of the CSV Editor.")]
    async fn health_check(
        &self,
        Parameters(_): Parameters<EmptyParams>,
    ) -> Json<HealthCheckResult> {
        Json(HealthCheckResult {
            success: true,
            status: "healthy".to_string(),
            version: self.info.version.to_string(),
            active_sessions: self.sessions.len().await,
            max_sessions: self.info.max_sessions,
            session_ttl_minutes: self.info.session_timeout_minutes,
        })
    }

    /// Thông tin khả năng của server.
    #[tool(description = "Get information about the CSV Editor capabilities.")]
    fn get_server_info(&self, Parameters(_): Parameters<EmptyParams>) -> Json<ServerInfoResult> {
        Json(ServerInfoResult {
            name: self.info.name.to_string(),
            version: self.info.version.to_string(),
            description: "A comprehensive MCP server for CSV file operations and data analysis"
                .to_string(),
            max_file_size_mb: self.info.max_file_size_mb,
            session_timeout_minutes: self.info.session_timeout_minutes,
            max_sessions: self.info.max_sessions,
            supported_formats: ["csv", "tsv", "json", "excel", "parquet", "html", "markdown"]
                .iter()
                .map(|s| s.to_string())
                .collect(),
        })
    }

    /// Nạp CSV từ file vào session.
    #[tool(description = "Load a CSV file into a session.")]
    async fn load_csv(&self, Parameters(p): Parameters<LoadCsvParams>) -> Json<serde_json::Value> {
        let delimiter = p.delimiter.unwrap_or_else(|| ",".to_string());

        // Kiểm tra trần kích thước trước khi parse.
        match std::fs::metadata(&p.file_path) {
            Ok(m) if m.len() > self.info.max_file_size_bytes => {
                return Json(serde_json::json!(ErrorResult {
                    success: false,
                    error: format!("file vượt trần {} byte", self.info.max_file_size_bytes),
                    code: "file_too_large".to_string(),
                }))
            }
            Ok(_) => {}
            Err(e) => {
                return Json(serde_json::json!(ErrorResult {
                    success: false,
                    error: e.to_string(),
                    code: "io_error".to_string(),
                }))
            }
        }

        // Session ID có nhưng không tồn tại phải trả lỗi, không tạo mới.
        let session_id = match p.session_id {
            Some(id) => match self.sessions.get(&id).await {
                Ok(_) => id,
                Err(e) => return Json(err(ServiceError::Session(e))),
            },
            None => match self.sessions.create().await {
                Ok(id) => id,
                Err(e) => return Json(err(ServiceError::Session(e))),
            },
        };

        // Parse trước; chỉ ghi vào session sau khi thành công.
        let frame = match read_csv_file(&p.file_path, &delimiter) {
            Ok(f) => f,
            Err(e) => return Json(err(e)),
        };
        let column_names: Vec<String> = frame
            .get_column_names()
            .iter()
            .map(|c| c.to_string())
            .collect();
        let preview = tf::preview(&frame, 5);

        match self
            .service
            .load(&session_id, frame, Some(p.file_path.into()))
            .await
        {
            Ok(r) => Json(serde_json::json!(LoadResult {
                success: true,
                session_id,
                revision_id: r.revision_id,
                rows: r.rows,
                columns: r.columns,
                column_names,
                preview,
            })),
            Err(e) => Json(err(e)),
        }
    }

    /// Nạp CSV từ chuỗi nội dung.
    #[tool(description = "Load CSV data from string content.")]
    async fn load_csv_from_content(
        &self,
        Parameters(p): Parameters<LoadContentParams>,
    ) -> Json<serde_json::Value> {
        let delimiter = p.delimiter.unwrap_or_else(|| ",".to_string());

        if p.content.len() as u64 > self.info.max_file_size_bytes {
            return Json(serde_json::json!(ErrorResult {
                success: false,
                error: format!("content vượt trần {} byte", self.info.max_file_size_bytes),
                code: "file_too_large".to_string(),
            }));
        }

        let session_id = match p.session_id {
            Some(id) => match self.sessions.get(&id).await {
                Ok(_) => id,
                Err(e) => return Json(err(ServiceError::Session(e))),
            },
            None => match self.sessions.create().await {
                Ok(id) => id,
                Err(e) => return Json(err(ServiceError::Session(e))),
            },
        };

        let frame = match read_csv_content(&p.content, &delimiter, p.has_header) {
            Ok(f) => f,
            Err(e) => return Json(err(e)),
        };
        let column_names: Vec<String> = frame
            .get_column_names()
            .iter()
            .map(|c| c.to_string())
            .collect();
        let preview = tf::preview(&frame, 5);

        match self.service.load(&session_id, frame, None).await {
            Ok(r) => Json(serde_json::json!(LoadResult {
                success: true,
                session_id,
                revision_id: r.revision_id,
                rows: r.rows,
                columns: r.columns,
                column_names,
                preview,
            })),
            Err(e) => Json(err(e)),
        }
    }

    /// Thông tin một session.
    #[tool(description = "Get information about a specific session.")]
    async fn get_session_info(
        &self,
        Parameters(p): Parameters<SessionIdParams>,
    ) -> Json<serde_json::Value> {
        let handle = match self.sessions.get(&p.session_id).await {
            Ok(h) => h,
            Err(e) => return Json(err(ServiceError::Session(e))),
        };
        let s = handle.read().await;
        let frame = match s.frame() {
            Some(f) => f,
            None => {
                return Json(serde_json::json!(ErrorResult {
                    success: false,
                    error: "no data loaded".to_string(),
                    code: "empty_dataframe".to_string(),
                }))
            }
        };
        let (rows, columns) = frame.shape();
        Json(serde_json::json!(SessionInfoResult {
            success: true,
            session_id: p.session_id,
            rows,
            columns,
            column_names: frame
                .get_column_names()
                .iter()
                .map(|c| c.to_string())
                .collect(),
            file_path: s.state.file_path.clone(),
            revisions: s.history.len(),
            can_undo: s.history.can_undo(),
            can_redo: s.history.can_redo(),
        }))
    }

    /// Liệt kê session đang mở.
    #[tool(description = "List all active sessions.")]
    async fn list_sessions(
        &self,
        Parameters(_): Parameters<EmptyParams>,
    ) -> Json<serde_json::Value> {
        let ids = self.sessions.ids().await;
        Json(serde_json::json!({
            "success": true,
            "sessions": ids,
            "count": ids.len(),
        }))
    }

    /// Đóng session.
    #[tool(description = "Close and clean up a session.")]
    async fn close_session(
        &self,
        Parameters(p): Parameters<SessionIdParams>,
    ) -> Json<serde_json::Value> {
        let closed = self.sessions.close(&p.session_id).await;
        Json(serde_json::json!({
            "success": closed,
            "session_id": p.session_id,
            "message": if closed { "session closed" } else { "session not found" },
        }))
    }

    /// Lọc dòng theo điều kiện.
    #[tool(description = "Filter rows based on conditions.")]
    async fn filter_rows(
        &self,
        Parameters(p): Parameters<FilterRowsParams>,
    ) -> Json<serde_json::Value> {
        let before = match self.service.frame(&p.session_id).await {
            Ok(f) => f.height(),
            Err(e) => return Json(err(e)),
        };
        let conditions: Vec<(String, String, Option<serde_json::Value>)> = p
            .conditions
            .iter()
            .map(|c| (c.column.clone(), c.operator.clone(), c.value.clone()))
            .collect();
        let mode = p.mode.clone();

        match self
            .service
            .commit(&p.session_id, "filter", move |df| {
                tf::filter_rows(df, &conditions, &mode)
            })
            .await
        {
            Ok(r) => Json(serde_json::json!(FilterResult {
                success: true,
                session_id: p.session_id,
                revision_id: r.revision_id,
                rows_before: before,
                rows_after: r.rows,
                rows_filtered: before.saturating_sub(r.rows),
            })),
            Err(e) => Json(err(e)),
        }
    }

    /// Sort nhiều cột.
    #[tool(description = "Sort data by columns.")]
    async fn sort_data(
        &self,
        Parameters(p): Parameters<SortDataParams>,
    ) -> Json<serde_json::Value> {
        let specs: Vec<(String, bool)> = p
            .columns
            .iter()
            .map(|s| (s.column.clone(), s.ascending))
            .collect();
        match self
            .service
            .commit(&p.session_id, "sort", move |df| tf::sort_data(df, &specs))
            .await
        {
            Ok(r) => Json(serde_json::json!(MutationResult {
                success: true,
                session_id: p.session_id,
                revision_id: r.revision_id,
                rows: r.rows,
                columns: r.columns,
                save: None,
            })),
            Err(e) => Json(err(e)),
        }
    }

    /// Chọn cột.
    #[tool(description = "Select specific columns from the dataframe.")]
    async fn select_columns(
        &self,
        Parameters(p): Parameters<ColumnsParams>,
    ) -> Json<serde_json::Value> {
        let cols = p.columns.clone();
        match self
            .service
            .commit(&p.session_id, "select", move |df| {
                tf::select_columns(df, &cols)
            })
            .await
        {
            Ok(r) => Json(serde_json::json!(MutationResult {
                success: true,
                session_id: p.session_id,
                revision_id: r.revision_id,
                rows: r.rows,
                columns: r.columns,
                save: None,
            })),
            Err(e) => Json(err(e)),
        }
    }

    /// Đổi tên cột.
    #[tool(description = "Rename columns in the dataframe.")]
    async fn rename_columns(
        &self,
        Parameters(p): Parameters<RenameColumnsParams>,
    ) -> Json<serde_json::Value> {
        let mapping = p.mapping.clone();
        match self
            .service
            .commit(&p.session_id, "rename", move |df| {
                tf::rename_columns(df, &mapping)
            })
            .await
        {
            Ok(r) => Json(serde_json::json!(MutationResult {
                success: true,
                session_id: p.session_id,
                revision_id: r.revision_id,
                rows: r.rows,
                columns: r.columns,
                save: None,
            })),
            Err(e) => Json(err(e)),
        }
    }

    /// Bỏ cột.
    #[tool(description = "Remove columns from the dataframe.")]
    async fn remove_columns(
        &self,
        Parameters(p): Parameters<ColumnsParams>,
    ) -> Json<serde_json::Value> {
        let cols = p.columns.clone();
        match self
            .service
            .commit(&p.session_id, "remove_column", move |df| {
                tf::remove_columns(df, &cols)
            })
            .await
        {
            Ok(r) => Json(serde_json::json!(MutationResult {
                success: true,
                session_id: p.session_id,
                revision_id: r.revision_id,
                rows: r.rows,
                columns: r.columns,
                save: None,
            })),
            Err(e) => Json(err(e)),
        }
    }

    /// Thêm cột hằng hoặc theo công thức.
    #[tool(description = "Add a new column to the dataframe.")]
    async fn add_column(
        &self,
        Parameters(p): Parameters<AddColumnParams>,
    ) -> Json<serde_json::Value> {
        // Công thức phải qua validator grammar trước khi chạy.
        if let Some(formula) = &p.formula {
            let frame = match self.service.frame(&p.session_id).await {
                Ok(f) => f,
                Err(e) => return Json(err(e)),
            };
            let columns: Vec<String> = frame
                .get_column_names()
                .iter()
                .map(|c| c.to_string())
                .collect();
            if let Err(e) = crate::features::csv::engine::expressions::validate(formula, &columns) {
                return Json(serde_json::json!(ErrorResult {
                    success: false,
                    error: e.to_string(),
                    code: crate::error::codes::UNSUPPORTED_EXPRESSION.to_string(),
                }));
            }
            // Parser đầy đủ thuộc Phase 2; Phase 1 chỉ chấp nhận cột hằng.
            return Json(serde_json::json!(ErrorResult {
                success: false,
                error: "formula chưa được hỗ trợ ở Phase 1; dùng value".to_string(),
                code: "not_implemented".to_string(),
            }));
        }

        let name = p.name.clone();
        let value = p.value.clone().unwrap_or(serde_json::Value::Null);
        match self
            .service
            .commit(&p.session_id, "add_column", move |df| {
                tf::add_constant_column(df, &name, &value)
            })
            .await
        {
            Ok(r) => Json(serde_json::json!(MutationResult {
                success: true,
                session_id: p.session_id,
                revision_id: r.revision_id,
                rows: r.rows,
                columns: r.columns,
                save: None,
            })),
            Err(e) => Json(err(e)),
        }
    }

    /// Group by và aggregate.
    #[tool(description = "Group data and apply aggregation functions.")]
    async fn group_by_aggregate(
        &self,
        Parameters(p): Parameters<GroupByParams>,
    ) -> Json<serde_json::Value> {
        let group_by = p.group_by.clone();
        let aggs = p.aggregations.clone();
        match self
            .service
            .commit(&p.session_id, "group_by", move |df| {
                tf::group_by_aggregate(df, &group_by, &aggs)
            })
            .await
        {
            Ok(r) => {
                let frame = match self.service.frame(&p.session_id).await {
                    Ok(f) => f,
                    Err(e) => return Json(err(e)),
                };
                Json(serde_json::json!(GroupResult {
                    success: true,
                    session_id: p.session_id,
                    revision_id: r.revision_id,
                    rows: r.rows,
                    columns: frame
                        .get_column_names()
                        .iter()
                        .map(|c| c.to_string())
                        .collect(),
                    data: tf::preview(&frame, 100),
                }))
            }
            Err(e) => Json(err(e)),
        }
    }

    /// Undo một thao tác.
    #[tool(description = "Undo the last operation in a session.")]
    async fn undo(&self, Parameters(p): Parameters<SessionIdParams>) -> Json<serde_json::Value> {
        match self.service.undo(&p.session_id).await {
            Ok(r) => Json(serde_json::json!(MutationResult {
                success: true,
                session_id: p.session_id,
                revision_id: r.revision_id,
                rows: r.rows,
                columns: r.columns,
                save: None,
            })),
            Err(e) => Json(err(e)),
        }
    }

    /// Redo một thao tác.
    #[tool(description = "Redo a previously undone operation.")]
    async fn redo(&self, Parameters(p): Parameters<SessionIdParams>) -> Json<serde_json::Value> {
        match self.service.redo(&p.session_id).await {
            Ok(r) => Json(serde_json::json!(MutationResult {
                success: true,
                session_id: p.session_id,
                revision_id: r.revision_id,
                rows: r.rows,
                columns: r.columns,
                save: None,
            })),
            Err(e) => Json(err(e)),
        }
    }

    /// Lịch sử revision của session.
    #[tool(description = "Get operation history for a session.")]
    async fn get_history(
        &self,
        Parameters(p): Parameters<SessionIdParams>,
    ) -> Json<serde_json::Value> {
        let handle = match self.sessions.get(&p.session_id).await {
            Ok(h) => h,
            Err(e) => return Json(err(ServiceError::Session(e))),
        };
        let s = handle.read().await;
        Json(serde_json::json!(HistoryResult {
            success: true,
            session_id: p.session_id,
            revisions: s.history.list(None),
        }))
    }

    /// Ghi bảng ra CSV.
    #[tool(description = "Save session data to a CSV file.")]
    async fn save_csv(&self, Parameters(p): Parameters<SaveCsvParams>) -> Json<serde_json::Value> {
        let path = match p.file_path {
            Some(f) => std::path::PathBuf::from(f),
            None => {
                let handle = match self.sessions.get(&p.session_id).await {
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
                        }))
                    }
                }
            }
        };

        match self.service.save(&p.session_id, &path).await {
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

    /// Truy cập coordinator để feature khác dùng chung instance.
    pub fn coordinator(&self) -> &Arc<WriteCoordinator> {
        &self.coordinator
    }
}

#[tool_handler]
impl ServerHandler for CsvServer {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("CSV Editor", crate::VERSION))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn server() -> CsvServer {
        let cfg = Config::from_lookup(|_| None).expect("mặc định hợp lệ");
        CsvServer::new(&cfg, Arc::new(WriteCoordinator::new()))
    }

    #[test]
    fn get_info_uses_our_server_identity() {
        let s = server();
        let info = s.get_info();
        assert_eq!(info.server_info.name, "CSV Editor");
        assert_eq!(info.server_info.version, crate::VERSION);
    }

    #[test]
    fn tool_router_lists_csv_tools() {
        let names: Vec<String> = CsvServer::tool_router()
            .list_all()
            .into_iter()
            .map(|t| t.name.to_string())
            .collect();
        for expected in [
            "load_csv",
            "load_csv_from_content",
            "filter_rows",
            "sort_data",
            "group_by_aggregate",
            "undo",
            "redo",
            "save_csv",
            "close_session",
        ] {
            assert!(
                names.contains(&expected.to_string()),
                "thiếu {expected}, có {names:?}"
            );
        }
    }
}
