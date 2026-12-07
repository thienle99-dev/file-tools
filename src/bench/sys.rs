//! Process-level measurements for the bench command.

/// Peak RSS of the current process, in KB.
///
/// On macOS `ru_maxrss` is in bytes; on Linux it is in KB.
pub(super) fn peak_rss_kb() -> u64 {
    #[cfg(target_os = "macos")]
    {
        use std::mem::MaybeUninit;
        let mut usage = MaybeUninit::<libc::rusage>::uninit();
        // SAFETY: getrusage writes into a valid pointer; RUSAGE_SELF is always valid.
        let rc = unsafe { libc::getrusage(libc::RUSAGE_SELF, usage.as_mut_ptr()) };
        if rc != 0 {
            return 0;
        }
        // SAFETY: rc == 0 means getrusage fully initialized the struct.
        let usage = unsafe { usage.assume_init() };
        (usage.ru_maxrss as u64) / 1024
    }
    #[cfg(not(target_os = "macos"))]
    {
        use std::mem::MaybeUninit;
        let mut usage = MaybeUninit::<libc::rusage>::uninit();
        // SAFETY: as above.
        let rc = unsafe { libc::getrusage(libc::RUSAGE_SELF, usage.as_mut_ptr()) };
        if rc != 0 {
            return 0;
        }
        // SAFETY: as above.
        let usage = unsafe { usage.assume_init() };
        usage.ru_maxrss as u64
    }
}
