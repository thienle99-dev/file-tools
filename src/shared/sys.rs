//! Process-level resource measurements shared by the bench command and the
//! `get_memory_usage` tool.

/// Peak resident set size of the current process, in KB.
///
/// On macOS `ru_maxrss` is in bytes; on Linux it is in KB.
pub fn peak_rss_kb() -> u64 {
    #[cfg(target_os = "macos")]
    {
        rusage_maxrss_bytes().map(|bytes| bytes / 1024).unwrap_or(0)
    }
    #[cfg(not(target_os = "macos"))]
    {
        rusage_maxrss_bytes().unwrap_or(0)
    }
}

/// Peak resident set size of the current process, in bytes.
pub fn peak_rss_bytes() -> u64 {
    #[cfg(target_os = "macos")]
    {
        rusage_maxrss_bytes().unwrap_or(0)
    }
    #[cfg(not(target_os = "macos"))]
    {
        rusage_maxrss_bytes()
            .map(|kb| kb.saturating_mul(1024))
            .unwrap_or(0)
    }
}

/// Current resident set size, in bytes. On macOS and Linux this is the peak
/// (`ru_maxrss`) because neither platform exposes the current RSS through
/// `getrusage`; callers must treat it as an upper bound.
pub fn current_rss_bytes() -> u64 {
    peak_rss_bytes()
}

/// Reads `ru_maxrss`, whose unit differs per platform.
fn rusage_maxrss_bytes() -> Option<u64> {
    use std::mem::MaybeUninit;

    let mut usage = MaybeUninit::<libc::rusage>::uninit();
    // SAFETY: getrusage writes into a valid pointer; RUSAGE_SELF is always valid.
    let rc = unsafe { libc::getrusage(libc::RUSAGE_SELF, usage.as_mut_ptr()) };
    if rc != 0 {
        return None;
    }
    // SAFETY: rc == 0 means getrusage fully initialized the struct.
    let usage = unsafe { usage.assume_init() };
    Some(usage.ru_maxrss as u64)
}
