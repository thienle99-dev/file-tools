use crate::features::csv::tools::prelude::*;

mod archive_ops;
pub mod dto;
mod file_ops;
mod text_files;

pub(crate) fn router() -> rmcp::handler::server::router::tool::ToolRouter<CsvServer> {
    CsvServer::tool_router_text_files()
        + CsvServer::tool_router_file_ops()
        + CsvServer::tool_router_archive_ops()
}
