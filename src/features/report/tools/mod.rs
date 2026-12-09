use crate::features::csv::tools::prelude::*;

mod analysis_tools;
mod assistant;
mod common;
mod filter_tools;
mod format_tools;
mod generation_tools;
mod page_tools;
mod theme_tools;
mod visual_tools;

pub(crate) fn router() -> rmcp::handler::server::router::tool::ToolRouter<CsvServer> {
    CsvServer::tool_router_report_format()
        + CsvServer::tool_router_report_pages()
        + CsvServer::tool_router_report_visuals()
        + CsvServer::tool_router_report_filters()
        + CsvServer::tool_router_report_theme()
        + CsvServer::tool_router_report_analysis()
        + CsvServer::tool_router_report_generation()
        + assistant::router()
}
