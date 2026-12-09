use crate::features::csv::tools::prelude::*;

mod cells_format;
mod cells_formula;
mod cells_range;
mod cells_structure;
pub mod dto;
mod workbook;

pub(crate) fn router() -> rmcp::handler::server::router::tool::ToolRouter<CsvServer> {
    CsvServer::tool_router_excel_workbook()
        + CsvServer::tool_router_excel_cells_range()
        + CsvServer::tool_router_excel_cells_format()
        + CsvServer::tool_router_excel_cells_formula()
        + CsvServer::tool_router_excel_cells_structure()
}
