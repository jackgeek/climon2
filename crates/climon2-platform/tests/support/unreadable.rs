// Makes a key file its user cannot read, as each platform allows. The key
// storage suites reach it through key_files.rs; a crate's unit tests
// `include!` it inside their `mod tests`, so it has no inner attributes or
// inner doc comments (#789).

#[cfg(unix)]
pub use unix::*;
#[cfg(windows)]
pub use windows::*;

#[cfg(unix)]
mod unix {
    use std::{fs, os::unix::fs::PermissionsExt, path::Path};

    /// A key file its user cannot read, for as long as this is kept.
    /// Dropped, it gives the file back its owner-only mode, so a test can
    /// read it again (#789).
    pub struct Unreadable(std::path::PathBuf);

    impl Drop for Unreadable {
        fn drop(&mut self) {
            let _ = fs::set_permissions(&self.0, fs::Permissions::from_mode(0o600));
        }
    }

    /// Makes a key file its user cannot read, or returns `None` where this
    /// process reads every file anyway.
    pub fn make_unreadable(path: &Path) -> Option<Unreadable> {
        // SAFETY: geteuid only reads the process's identity.
        if unsafe { libc::geteuid() } == 0 {
            return None;
        }
        fs::set_permissions(path, fs::Permissions::from_mode(0o000)).expect("no access");
        Some(Unreadable(path.to_owned()))
    }

    impl Unreadable {
        /// What a command that reads the file is told in its environment:
        /// nothing, as no read is tried again here.
        #[allow(dead_code)]
        pub fn told(&self) -> Option<(&'static str, std::path::PathBuf)> {
            None
        }
    }
}

#[cfg(windows)]
mod windows {
    use climon2_platform::key_storage::hook;
    use std::{
        fs::{File, OpenOptions},
        os::windows::{fs::OpenOptionsExt, io::AsRawHandle},
        path::{Path, PathBuf},
    };
    use windows_sys::Win32::Storage::FileSystem::{
        DELETE, FILE_DISPOSITION_INFO, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
        FileDispositionInfo, SetFileInformationByHandle,
    };

    /// A key file no open reaches, for as long as this is kept: the handle
    /// that marked it for deletion. Dropped, it takes the mark off, so the
    /// file stays and its test's folder can go. Until then this process's
    /// retries of the file last the user's one second, and not the minutes a
    /// test build gives a scanner (#1258).
    pub struct Unreadable {
        marked: File,
        path: PathBuf,
        _refusing: hook::Refusing,
    }

    impl Unreadable {
        /// What a command that reads the file is told in its environment,
        /// so that its retries last one second too.
        #[allow(dead_code)]
        pub fn told(&self) -> Option<(&'static str, PathBuf)> {
            Some((hook::REFUSED, self.path.clone()))
        }
    }

    impl Drop for Unreadable {
        fn drop(&mut self) {
            mark_for_deletion(&self.marked, false);
        }
    }

    /// Makes a key file nothing can open: marked for deletion on a handle
    /// that stays open, it refuses every new open with access denied,
    /// whatever the opener's privileges. Always possible.
    ///
    /// A deny entry in the file's access list does not do. The key store
    /// opens a key file with backup semantics, and Windows lets a process
    /// whose backup privilege is on open a file so past its access list: a
    /// service's is on, the quality gate's runner among them. There the
    /// store opens the file, finds the entry and calls the file damaged.
    pub fn make_unreadable(path: &Path) -> Option<Unreadable> {
        let file = OpenOptions::new()
            .access_mode(DELETE)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
            .open(path)
            .expect("the key file opens for deletion");
        let unreadable = Unreadable {
            marked: file,
            path: path.to_owned(),
            _refusing: hook::refusing(path),
        };
        mark_for_deletion(&unreadable.marked, true);
        Some(unreadable)
    }

    /// Marks the file `file` holds for deletion when its last handle
    /// closes, or takes that mark off.
    fn mark_for_deletion(file: &File, delete: bool) {
        let info = FILE_DISPOSITION_INFO { DeleteFile: delete };
        // SAFETY: the handle is open with DELETE access, and `info` is the
        // structure this information class takes and outlives the call.
        let marked = unsafe {
            SetFileInformationByHandle(
                file.as_raw_handle(),
                FileDispositionInfo,
                (&raw const info).cast(),
                size_of::<FILE_DISPOSITION_INFO>() as u32,
            )
        };
        assert!(marked != 0, "{}", std::io::Error::last_os_error());
    }
}
