//! The Unix form's facts, read from the file system (#2389).
use super::{Checked, Facts, Kind, Refusal, Source};
use std::{
    fs, io,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};

/// The file system and this process's own user.
#[derive(Debug)]
struct Real;

impl Source for Real {
    fn user(&self) -> u32 {
        crate::unix::effective_uid()
    }

    fn resolved(&self, path: &Path) -> io::Result<PathBuf> {
        fs::canonicalize(path)
    }

    fn link(&self, path: &Path) -> io::Result<Option<PathBuf>> {
        if !fs::symlink_metadata(path)?.is_symlink() {
            return Ok(None);
        }
        // A link's own words are read from the folder the link is in.
        Ok(Some(path.with_file_name(fs::read_link(path)?)))
    }

    fn facts(&self, path: &Path) -> io::Result<Facts> {
        let metadata = fs::metadata(path)?;
        let kind = if metadata.is_file() {
            Kind::File
        } else if metadata.is_dir() {
            Kind::Folder
        } else {
            Kind::Other
        };
        Ok(Facts {
            kind,
            owner: metadata.uid(),
            mode: metadata.mode(),
        })
    }
}

/// macOS ignores case too, but a plugin's name is written one way on every
/// Unix.
pub(super) const IGNORES_CASE: bool = false;

pub(super) fn check(executable: &Path, metadata: &Path) -> Result<Checked, Refusal> {
    super::unix_form(&Real, executable, metadata)
}
