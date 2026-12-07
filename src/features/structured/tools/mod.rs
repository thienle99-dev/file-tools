use crate::features::csv::tools::prelude::*;

pub mod dto;
mod routes;

pub(crate) fn router() -> rmcp::handler::server::router::tool::ToolRouter<CsvServer> {
    CsvServer::tool_router_structured()
}
