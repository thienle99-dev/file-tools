//! CSV editing feature: engine, sessions, history, autosave and MCP routes.

pub mod analysis;
pub mod autosave;
pub mod engine;
pub mod history;
pub mod service;
pub mod session;
pub mod tools;

pub fn registrations() -> Vec<crate::server::ToolRegistration> {
    crate::server::registrations_for(
        crate::features::server_state::FileToolsServer::csv_tool_names(),
        "csv",
    )
}
