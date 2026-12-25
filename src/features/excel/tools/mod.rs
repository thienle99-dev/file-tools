use crate::features::prelude::*;

mod bridge;
mod cells_format;
mod cells_formula;
mod cells_range;
mod cells_structure;
pub mod dto;
mod workbook;

use dto::*;

/// Result envelope for the Excel cell tool groups.
pub(crate) fn cell_tool_response(
    result: Result<serde_json::Value, String>,
) -> Json<serde_json::Value> {
    result_response(result, "excel_cell_error")
}

pub(crate) fn router() -> rmcp::handler::server::router::tool::ToolRouter<FileToolsServer> {
    FileToolsServer::tool_router_excel_workbook()
        + FileToolsServer::tool_router_excel_bridge()
        + FileToolsServer::tool_router_excel_cells_range()
        + FileToolsServer::tool_router_excel_cells_format()
        + FileToolsServer::tool_router_excel_cells_formula()
        + FileToolsServer::tool_router_excel_cells_structure()
}
