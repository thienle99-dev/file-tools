use crate::features::prelude::*;

mod archive_ops;
pub mod dto;
mod file_ops;
mod text_files;

use dto::*;

pub(crate) fn router() -> rmcp::handler::server::router::tool::ToolRouter<FileToolsServer> {
    FileToolsServer::tool_router_text_files()
        + FileToolsServer::tool_router_file_ops()
        + FileToolsServer::tool_router_archive_ops()
}
