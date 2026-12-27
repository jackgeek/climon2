//! The web monitor's clock in a test build.
use portable_pty::CommandBuilder;
use std::{
    fs,
    path::{Path, PathBuf},
};

/// The web monitor's clock in a test build: the file that the test hook
/// `CLIMON2_WEB_CLOCK` names to it, which the test writes before the web
/// monitor starts. The clock stands still from the start, and reads the
/// milliseconds past the start that the file holds; its date moves on as
/// far from the system's date at the start. A release archive has no hook
/// and reads no such file.
///
/// The web monitor writes each time it read to the file's `.ack` sibling
/// once the turn that read it ends, which [`WebMonitor::move_clock`] waits
/// for.
pub struct WebClock {
    file: PathBuf,
}

impl WebClock {
    /// The clock of `file`, standing at the web monitor's start.
    pub fn stopped(file: PathBuf) -> Self {
        let clock = Self { file };
        clock.set(0);
        clock
    }

    /// The clock whose file `command` names, if it names one. The variable
    /// is known by the end of its name: a hook's whole name in a library
    /// is taken for a shipped one, which `xtask/tests/test_hooks.rs` would
    /// then guard no longer.
    pub(super) fn named_in(command: &CommandBuilder) -> Option<Self> {
        let mut set = command.iter_full_env_as_str();
        let (_, file) = set.find(|(name, _)| name.ends_with("_WEB_CLOCK"))?;
        let file = PathBuf::from(file);
        Some(Self { file })
    }

    /// The file, for the hook variable that names it.
    pub fn file(&self) -> &Path {
        &self.file
    }

    /// From now on the clock reads `millis` past the start. The file holds
    /// that all at once: no reading finds it half written.
    pub fn set(&self, millis: u64) {
        let written = self.file.with_extension("new");
        fs::write(&written, millis.to_string()).expect("write the web clock");
        fs::rename(&written, &self.file).expect("replace the web clock");
    }

    /// The clock reads `millis` more than it did.
    pub(super) fn move_on(&self, millis: u64) {
        let stood = fs::read_to_string(&self.file).ok();
        let stood = stood.and_then(|text| text.trim().parse::<u64>().ok());
        self.set(stood.unwrap_or_default().saturating_add(millis));
    }

    /// The last time a turn of the web monitor read and ended at, if any.
    pub(super) fn acknowledged(&self) -> Option<String> {
        let mut acknowledged = self.file.clone().into_os_string();
        acknowledged.push(".ack");
        fs::read_to_string(acknowledged).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A web clock's file holds the milliseconds it was last set to, all
    /// at once, and its acknowledgement is what the web monitor last wrote
    /// beside it.
    #[test]
    fn a_web_clocks_file_holds_the_time_it_was_set_to() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("clock");
        let clock = WebClock::stopped(file.clone());
        assert_eq!(clock.file(), file);
        assert_eq!(fs::read_to_string(&file).unwrap(), "0");
        clock.set(86_400_000);
        assert_eq!(fs::read_to_string(&file).unwrap(), "86400000");
        let mut command = CommandBuilder::new("web");
        assert!(WebClock::named_in(&command).is_none());
        command.env("A_WEB_CLOCK", &file);
        WebClock::named_in(&command).unwrap().move_on(1000);
        assert_eq!(fs::read_to_string(&file).unwrap(), "86401000");
        clock.set(86_400_000);
        let left: Vec<_> = fs::read_dir(folder.path()).unwrap().collect();
        assert_eq!(left.len(), 1, "{left:?}");
        assert_eq!(clock.acknowledged(), None);
        fs::write(folder.path().join("clock.ack"), "86400000").unwrap();
        assert_eq!(clock.acknowledged().as_deref(), Some("86400000"));
    }
}
