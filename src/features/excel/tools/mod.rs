use crate::features::csv::tools::prelude::*;

mod cells;
pub mod dto;
mod workbook;

pub(crate) fn router() -> rmcp::handler::server::router::tool::ToolRouter<CsvServer> {
    CsvServer::tool_router_excel_workbook() + CsvServer::tool_router_excel_cells()
}
