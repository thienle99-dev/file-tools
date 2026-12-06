//! CSV feature: adapter, service, engine, session, history and auto-save.

pub mod autosave;
pub mod engine;
pub mod history;
pub mod service;
pub mod session;
pub mod tools;

use crate::server::ToolRegistration;

/// Register the CSV feature's tools.
///
/// Phase 1 only has `health_check` and `get_server_info`; the remaining groups
/// from the compatibility matrix are added incrementally.
pub fn registrations() -> Vec<ToolRegistration> {
    vec![
        ToolRegistration {
            name: "health_check".to_string(),
            feature: "csv".to_string(),
        },
        ToolRegistration {
            name: "get_server_info".to_string(),
            feature: "csv".to_string(),
        },
        ToolRegistration { name: "read_text_file".into(), feature: "text".into() },
        ToolRegistration { name: "write_text_file".into(), feature: "text".into() },
        ToolRegistration { name: "append_text_file".into(), feature: "text".into() },
    ]
}
