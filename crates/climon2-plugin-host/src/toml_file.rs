//! A small TOML file a user or an author wrote: a plugin's metadata file
//! (#938, items 9 to 13) or its options file (#977). Each is read whole, in
//! one go, and never past its cap.
use std::{
    fs::{self, File},
    io::{self, Read},
    path::Path,
};

/// The most bytes such a file may hold (#977, items 13 and 22).
pub(crate) const LARGEST: usize = 16_384;

/// The file is there and its text cannot be had: it is no regular file,
/// cannot be opened or read, is over the cap or is not UTF-8.
#[derive(Debug)]
pub(crate) struct Unreadable;

/// The text of the file at `path`, or `None` when there is no such file.
/// Only a regular file, or a link to one, is opened: another kind could
/// keep the host waiting.
pub(crate) fn text(path: &Path) -> Result<Option<String>, Unreadable> {
    match fs::metadata(path) {
        Ok(file) if file.is_file() => whole(path).map(Some).ok_or(Unreadable),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        _ => Err(Unreadable),
    }
}

/// The whole text of the regular file at `path`, if it is within the cap.
fn whole(path: &Path) -> Option<String> {
    let bytes = capped(path).ok()?;
    let text = String::from_utf8(bytes).ok()?;
    (text.len() <= LARGEST).then_some(text)
}

/// The file's bytes, up to one more than the cap.
fn capped(path: &Path) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    File::open(path)?
        .take(LARGEST as u64 + 1)
        .read_to_end(&mut bytes)?;
    Ok(bytes)
}
