use crate::features::csv::tools::prelude::*;

pub mod dto;
mod json;
mod xml;

/// Coded error response shared by the JSON and XML tool groups.
pub(crate) fn structured_error(error: String) -> Json<serde_json::Value> {
    Json(error_response(&error, "structured_error"))
}

pub(crate) fn router() -> rmcp::handler::server::router::tool::ToolRouter<CsvServer> {
    CsvServer::tool_router_structured_json() + CsvServer::tool_router_structured_xml()
}
