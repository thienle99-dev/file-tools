//! CSV engine: Polars and data rules.
//!
//! Does not update the registry, history or auto-save itself. Only takes a
//! frame and returns a new frame, or an error.

pub mod expressions;
pub mod sql;
pub mod transformations;
