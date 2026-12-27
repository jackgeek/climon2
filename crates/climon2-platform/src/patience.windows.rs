//! Windows waits as its key store does (`key_storage.retry.rs`).

pub(super) use crate::key_storage::retry::shared as patiently;

#[cfg(test)]
mod tests {
    use super::super::*;
    use crate::key_storage::hook;
    use std::{
        fs::{self, File, OpenOptions},
        os::windows::fs::OpenOptionsExt,
    };

    const MILLISECOND: Duration = Duration::from_millis(1);

    /// The file at `path`, held by a program that shares nothing.
    fn held(path: &Path) -> File {
        let mut options = OpenOptions::new();
        options.read(true).share_mode(0).open(path).unwrap()
    }

    /// A folder with two files, `one` and `two`.
    fn files() -> (tempfile::TempDir, [std::path::PathBuf; 2]) {
        let folder = tempfile::tempdir().unwrap();
        let files = ["one", "two"].map(|name| folder.path().join(name));
        for file in &files {
            fs::write(file, "old").unwrap();
        }
        (folder, files)
    }

    /// #1259: a holder that lets go within the second fails neither a read,
    /// a replace nor a removal. Here it lets go at the first rest.
    #[test]
    fn a_holder_that_lets_go_is_waited_out() {
        let (_folder, [one, two]) = files();
        let mut holder = Some(held(&one));
        hook::stand_still(move |_| {
            drop(holder.take());
            MILLISECOND
        });
        let read = Patience::default().attempt(&one, || fs::read(&one));
        assert_eq!(read.unwrap(), b"old");
        assert_eq!(hook::now(), Some(MILLISECOND));

        fs::write(&two, "new").unwrap();
        let mut holder = Some(held(&one));
        hook::stand_still(move |_| {
            drop(holder.take());
            MILLISECOND
        });
        let replaced = Patience::default().attempt(&one, || fs::rename(&two, &one));
        replaced.unwrap();
        assert_eq!(hook::now(), Some(MILLISECOND));
        assert_eq!(fs::read(&one).unwrap(), b"new");

        // Nor a removal (#1439).
        let mut holder = Some(held(&one));
        hook::stand_still(move |_| {
            drop(holder.take());
            MILLISECOND
        });
        let removed = Patience::default().attempt(&one, || fs::remove_file(&one));
        removed.unwrap();
        assert_eq!(hook::now(), Some(MILLISECOND));
        assert!(!one.exists());
    }

    /// #1259: two files held for good cost one second between them, and
    /// each fails with the holder's own error.
    #[test]
    fn two_held_files_share_one_second() {
        let (_folder, files) = files();
        let _holders = files.each_ref().map(|file| held(file));
        hook::stand_still(|_| 100 * MILLISECOND);
        let mut patience = Patience::default();
        for file in &files {
            let refused = patience.attempt(file, || fs::read(file)).unwrap_err();
            assert_eq!(refused.raw_os_error(), Some(32), "{refused}");
            assert_eq!(hook::now(), Some(1000 * MILLISECOND));
        }
    }
}
