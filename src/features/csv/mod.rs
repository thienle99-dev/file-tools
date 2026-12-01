//! Feature CSV: adapter, service, engine, session, history và auto-save.

pub mod autosave;
pub mod engine;
pub mod history;
pub mod service;
pub mod session;
pub mod tools;

use crate::server::ToolRegistration;

/// Đăng ký tool của feature CSV.
///
/// Phase 1 mới có `health_check` và `get_server_info`; các nhóm còn lại theo
/// compatibility matrix được thêm dần.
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
    ]
}
