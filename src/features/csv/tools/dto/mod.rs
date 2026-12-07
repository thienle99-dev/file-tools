//! DTOs and schemas for CSV tools.
//!
//! Each tool group has its own parameter struct, generating JSON Schema via `schemars`.

mod autosave;
mod csv;
mod excel;
mod results;
mod structured;
mod text;

pub use autosave::*;
pub use csv::*;
pub use excel::*;
pub use results::*;
pub use structured::*;
pub use text::*;

use schemars::JsonSchema;
use serde::Deserialize;

/// Empty parameters.
#[derive(Debug, Default, Deserialize, JsonSchema)]
pub struct EmptyParams {}
