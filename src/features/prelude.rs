//! Neutral prelude for feature-owned tool modules.
//!
//! Brings in the MCP plumbing, the shared adapter helpers and the server type,
//! so a tool group never imports from another feature's adapter.

pub(crate) use crate::features::adapter::{
    archive_result, coded_error, error_response, result_response,
};
pub(crate) use crate::features::server_state::FileToolsServer;
pub(crate) use rmcp::handler::server::wrapper::{Json, Parameters};
pub(crate) use rmcp::{tool, tool_router};
pub(crate) use serde::Serialize;
pub(crate) use serde_json;
