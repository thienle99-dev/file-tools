//! csv_transform tool group: columns, rows and aggregate.

mod csv_aggregate;
mod csv_columns;
mod csv_rows;

use super::*;

pub(crate) fn router() -> rmcp::handler::server::router::tool::ToolRouter<FileToolsServer> {
    FileToolsServer::tool_router_csv_columns()
        + FileToolsServer::tool_router_csv_rows()
        + FileToolsServer::tool_router_csv_aggregate()
}
