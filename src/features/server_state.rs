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
        Self {
            info: ServerInfo::from_config(config),
            coordinator,
            csv: CsvState { service, sessions },
            excel: workbooks,
            pbix,
            fs_guard,
            mode,
            registry,
        }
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
        if self.mode == ToolMode::Full {
            // Expose the request's cancellation token to the CSV service so a
            // mutation can stop before it commits when the client cancels.
            let ct = context.ct.clone();
            return crate::features::csv::service::REQUEST_CANCELLATION
                .scope(
                    ct,
                    self.registry
                        .router
                        .call(ToolCallContext::new(self, request, context)),
                )
                .await;
        }
        self.call_discovery_tool(request, context).await
    }
}
