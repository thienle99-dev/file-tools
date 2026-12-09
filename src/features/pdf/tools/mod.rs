use crate::features::csv::tools::prelude::*;

pub mod dto;
mod pdf_ops;

use dto::*;

pub(crate) fn router() -> rmcp::handler::server::router::tool::ToolRouter<CsvServer> {
    CsvServer::tool_router_pdf()
}
