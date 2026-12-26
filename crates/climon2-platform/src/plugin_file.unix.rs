//! The Unix form's facts, read from the file system (#2389).
use super::{Facts, Kind, Refusal, Source};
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

pub(super) fn check(executable: &Path, metadata: &Path) -> Result<(), Refusal> {
    super::unix_form(&Real, executable, metadata)
}
