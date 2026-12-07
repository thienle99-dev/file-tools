//! DTOs and schemas for CSV tools.
//!
//! Each tool group has its own parameter struct, generating JSON Schema via `schemars`.

mod autosave;
mod csv;
mod results;

pub use crate::features::excel::tools::dto::*;
pub use crate::features::structured::tools::dto::*;
pub use crate::features::text::tools::dto::*;

pub use autosave::*;
pub use csv::*;
pub use results::*;

use schemars::JsonSchema;
use serde::Deserialize;

/// Empty parameters.
#[derive(Debug, Default, Deserialize, JsonSchema)]
pub struct EmptyParams {}
