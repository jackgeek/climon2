//! A temporary folder for files a plugin writes for its provider's program
//! to read, such as settings.
use std::{io, path::Path};
use tempfile::TempDir;

/// A temporary folder that no other user of the machine can read, gone with
/// everything in it when this is dropped. A plugin that is killed leaves it
/// behind, so nothing secret goes in it.
pub struct Folder(TempDir);

impl Folder {
    /// # Errors
    ///
    /// When the system's place for temporary files takes none.
    pub fn new() -> io::Result<Self> {
        let mut builder = tempfile::Builder::new();
        builder.prefix("climon2-transport-");
        os::private(&mut builder);
        builder.tempdir().map(Self)
    }

    pub fn path(&self) -> &Path {
        self.0.path()
    }
}

#[cfg(unix)]
#[path = "folder.unix.rs"]
mod unix;
#[cfg(unix)]
use unix as os;
#[cfg(windows)]
#[path = "folder.windows.rs"]
mod windows;
#[cfg(windows)]
use windows as os;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_is_there_until_it_is_dropped() {
        let folder = Folder::new().unwrap();
        let path = folder.path().to_owned();
        let name = path.file_name().unwrap().to_str().unwrap();
        assert!(name.starts_with("climon2-transport-"), "{name}");
        std::fs::write(path.join("settings"), "").unwrap();
        drop(folder);
        assert!(!path.exists());
    }
}
