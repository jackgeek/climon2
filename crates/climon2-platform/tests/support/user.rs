// The user a Unix test runs as, for tests that name it in a path or compare
// a file's owner with it.

/// This process's effective user ID.
pub fn effective_uid() -> u32 {
    // SAFETY: geteuid only reads the process's identity and cannot fail.
    unsafe { libc::geteuid() }
}
