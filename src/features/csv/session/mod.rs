//! CSV session: registry, TTL, quota and per-session lock.

pub mod manager;
pub mod state;

pub use manager::{SessionError, SessionManager};
pub use state::{Revision, SessionState};
