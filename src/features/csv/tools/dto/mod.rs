//! DTOs and schemas for CSV tools.
//!
//! Each tool group has its own parameter struct, generating JSON Schema via `schemars`.

mod autosave;
mod csv;
mod results;

pub use autosave::*;
pub use csv::*;
pub use results::*;

use schemars::JsonSchema;
use serde::Deserialize;

/// Empty parameters.
#[derive(Debug, Default, Deserialize, JsonSchema)]
pub struct EmptyParams {}

/// `get_session_resources`.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct SessionResourcesParams {
    /// Session to inspect.
    pub session_id: String,
}

/// `get_server_metrics`.
#[derive(Debug, Default, Deserialize, JsonSchema)]
pub struct ServerMetricsParams {
    /// Maximum number of tools to report, highest call count first. Defaults to 50.
    #[serde(default)]
    pub limit: Option<usize>,
}
