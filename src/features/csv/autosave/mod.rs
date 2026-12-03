//! Auto-save: configuration, target selection and scheduling.
//!
//! Per contract: new sessions are **off by default**. Auto-save runs **after**
//! the revision is committed, tied to a specific `revision_id`. A save failure
//! must not hide the committed mutation.

pub mod config;
pub mod scheduler;

pub use config::{AutoSaveConfig, AutoSaveMode, AutoSaveStrategy};
