use crate::features::csv::tools::prelude::*;

pub mod dto;
mod json;
mod xml;

/// Coded error response shared by the JSON and XML tool groups.
pub(crate) fn structured_error(error: String) -> Json<serde_json::Value> {
    let code = error
        .split(':')
        .next()
        .unwrap_or("structured_error")
        .to_string();
    Json(serde_json::json!({
        "success": false,
        "error": error,
        "code": code,
    }))
}

pub(crate) fn router() -> rmcp::handler::server::router::tool::ToolRouter<CsvServer> {
    CsvServer::tool_router_structured_json() + CsvServer::tool_router_structured_xml()
}
