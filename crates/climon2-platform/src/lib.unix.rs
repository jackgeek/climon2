//! The one Unix read every seam's Unix code shares: this process's
//! effective user ID (#1775). `private`, `key_storage`, `peer`, `pty` and
//! `runtime` read it from here as `crate::unix::effective_uid`; none calls
//! `geteuid` itself. It is no seam's interface, so it stays crate-private.

/// This process's effective user ID.
pub(crate) fn effective_uid() -> u32 {
    // SAFETY: geteuid only reads the process's identity and cannot fail.
    unsafe { libc::geteuid() }
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::MetadataExt;

    #[test]
    fn a_file_this_process_creates_is_owned_by_its_effective_user() {
        let file = tempfile::NamedTempFile::new().expect("a file");

        let owner = file.as_file().metadata().expect("its metadata").uid();

        assert_eq!(super::effective_uid(), owner);
    }
}
