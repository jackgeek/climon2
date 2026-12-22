//! The file a test build's hook clock reads, as a scenario writes it to
//! make a process's clock stand still. The product's side is
//! `climon2_platform::hook_clock`: a file that holds `=` and a number
//! makes the clock read that many milliseconds past its origin, which is
//! what it read when the process first found that form. A file written
//! before the process starts therefore stops its clock from its first
//! reading, and each time the scenario sets is exact: no real time passes
//! on that clock.
//!
//! The hub monitor's links' clock reads the file `CLIMON2_MONITOR_LINK_CLOCK`
//! names, and the relay's links and long timers the one `CLIMON2_RELAY_CLOCK`
//! names. A release archive has no hooks and reads neither.
use std::{
    fs, io,
    path::{Path, PathBuf},
};

/// A hook clock's file, saying that the clock stands still.
pub struct StillClock {
    file: PathBuf,
}

impl StillClock {
    /// The clock of `file`, which says that it stands still at its origin.
    /// Made before its process starts, it stops that process's clock from
    /// the first reading.
    pub fn stopped(file: PathBuf) -> Self {
        let clock = Self { file };
        clock.set(0);
        clock
    }

    /// The file, for the hook variable that names it.
    pub fn file(&self) -> &Path {
        &self.file
    }

    /// From now on the clock reads `millis` milliseconds past its origin.
    /// The file holds that all at once: no reading finds it half written.
    /// A write that fails, as a rename does on Windows while a scanner holds
    /// the file open a moment, is tried again as give-up code polls.
    pub fn set(&self, millis: u64) {
        let written = self.file.with_extension("new");
        let write = || {
            fs::write(&written, format!("={millis}"))?;
            fs::rename(&written, &self.file)
        };
        let mut failed = None;
        let written = crate::give_up::poll_for(|| match write() {
            Ok(()) => Some(()),
            Err(error) => {
                failed = Some(error);
                None
            }
        });
        if written.is_none() {
            panic!("hook clock not written: {failed:?}");
        }
    }

    /// What the file holds.
    pub fn held(&self) -> io::Result<String> {
        fs::read_to_string(&self.file)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_still_clocks_file_names_each_time_it_is_set_to() {
        let folder = tempfile::tempdir().unwrap();
        let clock = StillClock::stopped(folder.path().join("clock"));
        assert_eq!(clock.file(), folder.path().join("clock"));
        assert_eq!(clock.held().unwrap(), "=0");
        clock.set(14_999);
        assert_eq!(clock.held().unwrap(), "=14999");
        let left: Vec<_> = fs::read_dir(folder.path()).unwrap().collect();
        assert_eq!(left.len(), 1, "{left:?}");
    }
}
