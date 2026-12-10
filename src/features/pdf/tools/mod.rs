use crate::features::prelude::*;

pub mod dto;
mod pdf_ops;

use dto::*;

pub(crate) fn router() -> rmcp::handler::server::router::tool::ToolRouter<FileToolsServer> {
    FileToolsServer::tool_router_pdf()
}
