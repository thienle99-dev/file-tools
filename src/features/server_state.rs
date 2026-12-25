//! Neutral MCP server state shared by every feature tool group.
//!
//! The server owns one write coordinator, one [`ServerInfo`] and the state of
//! each feature: the CSV service and session manager, the Excel workbook
//! manager, the PBIX manager and the filesystem allowlist guard. Feature tool
//! modules only borrow this state; they never own it and never import another
//! feature's adapter.

use std::sync::Arc;

use rmcp::handler::server::tool::ToolCallContext;
use rmcp::model::{
    CallToolRequestParams, CallToolResponse, Implementation, ListToolsResult,
    PaginatedRequestParams, ServerCapabilities, ServerConfig, Tool,
};
use rmcp::service::RequestContext;
use rmcp::RoleServer;
use rmcp::ServerHandler;

use crate::config::Config;
use crate::features::csv::service::CsvService;
use crate::features::csv::session::manager::SessionManager;
use crate::features::discovery::{ToolMode, ToolRegistry};
use crate::features::excel::WorkbookManager;
use crate::features::pbix::PbixManager;
use crate::server::ServerInfo;
use crate::shared::file_io::write_coordinator::WriteCoordinator;

/// State owned by the CSV feature.
#[derive(Clone)]
pub(crate) struct CsvState {
    pub(crate) service: Arc<CsvService>,
    pub(crate) sessions: Arc<SessionManager>,
}

/// Shared server state, passed into every tool.
#[derive(Clone)]
pub struct FileToolsServer {
    pub(crate) info: ServerInfo,
    pub(crate) coordinator: Arc<WriteCoordinator>,
    /// CSV service and session manager.
    pub(crate) csv: CsvState,
    /// Excel workbook manager.
    pub(crate) excel: Arc<WorkbookManager>,
    /// PBIX package manager.
    pub(crate) pbix: Arc<PbixManager>,
    /// Allowlist for the filesystem tools.
    pub(crate) fs_guard: Arc<crate::features::filesystem::paths::PathGuard>,
    pub(crate) mode: ToolMode,
    pub(crate) registry: Arc<ToolRegistry>,
    /// Shared limiter for heavy operations (`FILE_MAX_CONCURRENT_OPERATIONS`).
    /// `None` means no limit.
    pub(crate) heavy: Option<Arc<tokio::sync::Semaphore>>,
}

impl FileToolsServer {
    /// Creates a server with the effective config and a shared coordinator.
    pub fn new(config: &Config, coordinator: Arc<WriteCoordinator>) -> Self {
        Self::new_with_mode(config, coordinator, ToolMode::Discovery)
    }

    pub fn new_with_mode(
        config: &Config,
        coordinator: Arc<WriteCoordinator>,
        mode: ToolMode,
    ) -> Self {
        let sessions = Arc::new(SessionManager::new(
            config.max_sessions,
            config.session_timeout_minutes,
            100,
            coordinator.clone(),
        ));
        let service = Arc::new(CsvService::new(sessions.clone(), coordinator.clone()));
        let workbooks = Arc::new(WorkbookManager::new(
            config.max_sessions,
            coordinator.clone(),
        ));
        let pbix = Arc::new(PbixManager::new(config.max_sessions));
        let fs_guard = Arc::new(
            crate::features::filesystem::paths::PathGuard::new(config.allowed_roots.clone())
                .expect("config đã kiểm tra thư mục gốc"),
        );
        let registry = Arc::new(ToolRegistry::new(Self::tool_router()));
        let heavy = config
            .max_concurrent_operations
            .map(|permits| Arc::new(tokio::sync::Semaphore::new(permits)));
        Self {
            info: ServerInfo::from_config(config),
            coordinator,
            csv: CsvState { service, sessions },
            excel: workbooks,
            pbix,
            fs_guard,
            mode,
            registry,
            heavy,
        }
    }

    /// Acquires a permit for a heavy operation.
    ///
    /// Returns `None` when no limit is configured. The permit is released when
    /// dropped, so an error or a cancelled request always returns its slot.
    pub(crate) async fn heavy_permit(
        &self,
    ) -> Result<
        Option<tokio::sync::OwnedSemaphorePermit>,
        crate::features::csv::service::ServiceError,
    > {
        let Some(semaphore) = &self.heavy else {
            return Ok(None);
        };
        semaphore
            .clone()
            .acquire_owned()
            .await
            .map(Some)
            .map_err(|_| {
                crate::features::csv::service::ServiceError::Engine(
                    "concurrency limiter closed".to_string(),
                )
            })
    }

    /// Router combining every tool group into one dispatch table.
    pub fn tool_router() -> rmcp::handler::server::router::tool::ToolRouter<Self> {
        Self::csv_tool_router()
            + crate::features::excel::tools::router()
            + crate::features::filesystem::tools::router()
            + crate::features::pdf::tools::router()
            + crate::features::text::tools::router()
            + crate::features::structured::tools::router()
            + crate::features::pbix::tools::router()
            + crate::features::powerbi_model::tools::router()
            + crate::features::report::tools::router()
    }
}

impl ServerHandler for FileToolsServer {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("CSV Editor", crate::VERSION))
    }

    fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> impl std::future::Future<Output = Result<ListToolsResult, rmcp::ErrorData>> + Send + '_
    {
        std::future::ready(Ok(ListToolsResult {
            tools: self.list_tools_for_mode(),
            ..Default::default()
        }))
    }

    fn get_tool(&self, name: &str) -> Option<Tool> {
        self.find_tool(name)
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, rmcp::ErrorData> {
        let name = request.name.to_string();
        let started = std::time::Instant::now();
        let outcome = if self.mode == ToolMode::Full {
            // Expose the request's cancellation token to the CSV service so a
            // mutation can stop before it commits when the client cancels.
            let ct = context.ct.clone();
            crate::features::csv::service::REQUEST_CANCELLATION
                .scope(
                    ct,
                    self.registry
                        .router
                        .call(ToolCallContext::new(self, request, context)),
                )
                .await
        } else {
            self.call_discovery_tool(request, context).await
        };
        let failed = match &outcome {
            Err(_) => true,
            Ok(response) => response_failed(response),
        };
        self.registry.record(&name, started.elapsed(), failed);
        outcome
    }
}

/// True when a tool response reports `success: false` in its structured body.
fn response_failed(response: &CallToolResponse) -> bool {
    let CallToolResponse::Complete(result) = response else {
        return false;
    };
    result
        .structured_content
        .as_ref()
        .and_then(|body| body.get("success"))
        .and_then(|success| success.as_bool())
        == Some(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn server_with(concurrent: Option<usize>, session_budget: Option<u64>) -> FileToolsServer {
        let mut config = Config::from_lookup(|_| None).unwrap();
        config.max_concurrent_operations = concurrent;
        config.max_session_memory_bytes = session_budget;
        FileToolsServer::new(&config, Arc::new(WriteCoordinator::new()))
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn heavy_permit_is_none_without_a_limit() {
        let server = server_with(None, None);
        assert!(server.heavy_permit().await.unwrap().is_none());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn heavy_permit_limits_concurrency_and_releases_on_drop() {
        let server = server_with(Some(1), None);
        let first = server.heavy_permit().await.unwrap();
        assert!(first.is_some());
        // The only slot is taken, so a second acquire cannot complete.
        assert!(server.heavy.clone().unwrap().try_acquire().is_err());
        drop(first);
        // Dropping the permit returns the slot.
        assert!(server.heavy.clone().unwrap().try_acquire().is_ok());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn session_memory_budget_rejects_oversized_frames() {
        use polars::prelude::*;

        let server = server_with(None, Some(1));
        let frame = df!["a" => [1i64, 2, 3]].unwrap();
        let error = server.check_session_memory(&frame).unwrap_err();
        assert_eq!(error.code(), "memory_budget_exceeded");

        let generous = server_with(None, Some(64 * 1024 * 1024));
        assert!(generous.check_session_memory(&frame).is_ok());

        let unlimited = server_with(None, None);
        assert!(unlimited.check_session_memory(&frame).is_ok());
    }
}
