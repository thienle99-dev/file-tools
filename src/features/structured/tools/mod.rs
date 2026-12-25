use crate::features::prelude::*;

pub mod dto;
mod json;
mod toml;
mod xml;
mod yaml;

use dto::*;

/// Coded error response shared by the structured tool groups.
pub(crate) fn structured_error(error: String) -> Json<serde_json::Value> {
    Json(error_response(&error, "structured_error"))
}

pub(crate) fn router() -> rmcp::handler::server::router::tool::ToolRouter<FileToolsServer> {
    FileToolsServer::tool_router_structured_json()
        + FileToolsServer::tool_router_structured_xml()
        + FileToolsServer::tool_router_structured_yaml()
        + FileToolsServer::tool_router_structured_toml()
}
