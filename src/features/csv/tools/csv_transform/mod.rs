//! csv_transform tool group: columns, rows, aggregate and SQL.

mod csv_aggregate;
mod csv_columns;
mod csv_rows;
mod csv_sql;
mod csv_table;

use super::*;

pub(crate) fn router() -> rmcp::handler::server::router::tool::ToolRouter<FileToolsServer> {
    FileToolsServer::tool_router_csv_columns()
        + FileToolsServer::tool_router_csv_rows()
        + FileToolsServer::tool_router_csv_aggregate()
        + FileToolsServer::tool_router_csv_sql()
        + FileToolsServer::tool_router_csv_table()
}
