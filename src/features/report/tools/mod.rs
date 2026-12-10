use crate::features::prelude::*;

mod analysis_tools;
mod assistant;
mod common;
mod filter_tools;
mod format_tools;
mod generation_tools;
mod page_tools;
mod theme_tools;
mod visual_tools;

pub(crate) fn router() -> rmcp::handler::server::router::tool::ToolRouter<FileToolsServer> {
    FileToolsServer::tool_router_report_format()
        + FileToolsServer::tool_router_report_pages()
        + FileToolsServer::tool_router_report_visuals()
        + FileToolsServer::tool_router_report_filters()
        + FileToolsServer::tool_router_report_theme()
        + FileToolsServer::tool_router_report_analysis()
        + FileToolsServer::tool_router_report_generation()
        + assistant::router()
}
