//! csv_data tool group: load, session, inspection, analytics, validation and compare.

mod analytics;
mod compare;
mod inspection;
mod load;
mod session;
mod validation;

use super::*;

pub(crate) fn router() -> rmcp::handler::server::router::tool::ToolRouter<FileToolsServer> {
    FileToolsServer::tool_router_csv_load()
        + FileToolsServer::tool_router_csv_session()
        + FileToolsServer::tool_router_csv_inspection()
        + FileToolsServer::tool_router_csv_analytics()
        + FileToolsServer::tool_router_csv_validation()
        + FileToolsServer::tool_router_csv_compare()
}
