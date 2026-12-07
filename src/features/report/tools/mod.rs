use crate::features::csv::tools::prelude::*;

mod layout;

pub(crate) fn router() -> rmcp::handler::server::router::tool::ToolRouter<CsvServer> {
    CsvServer::tool_router_report()
}
