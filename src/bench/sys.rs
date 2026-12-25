//! Process-level measurements for the bench command.
//!
//! Delegates to the shared helper so the bench command and the
//! `get_memory_usage` tool report the same number.

/// Peak RSS of the current process, in KB.
pub(super) fn peak_rss_kb() -> u64 {
    crate::shared::sys::peak_rss_kb()
}
