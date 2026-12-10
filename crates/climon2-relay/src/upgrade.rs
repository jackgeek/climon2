//! The relay's watch on the current version (#509; resolution #194, items
//! 15-17). A relay runs the version that was current when it started. When
//! `current` names another, the relay restarts into it at once, even with a
//! hub monitor linked, unless an invitation is live: then it waits until
//! none is, at most 5 minutes.

use climon2_core::{
    VersionName,
    layout::{ExecutableHome, parse_current},
};
use std::{
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

/// How often the relay reads `current`.
const LOOK: Duration = Duration::from_millis(500);
/// The longest a live invitation holds a restart back.
pub(crate) const WAIT: Duration = Duration::from_secs(300);

/// What the screen says of an upgrade.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Shown {
    /// The version the relay restarts into.
    pub(crate) into: String,
    /// Whether it waits for the live invitation to end first.
    pub(crate) waiting: bool,
}

/// A restart that is due: the version it is into, and the launcher that
/// starts the relay again, as `c2 relay` does.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Restart {
    pub(crate) into: VersionName,
    pub(crate) launcher: PathBuf,
}

/// The relay's watch on `current`.
pub(crate) struct Upgrade {
    /// The installation and the version its `current` named at the start;
    /// none for a relay that runs from no installation, or whose `current`
    /// could not be read then, which never restarts.
    watched: Option<(ExecutableHome, VersionName)>,
    /// When `current` was last read.
    looked: Option<Duration>,
    phase: Phase,
}

enum Phase {
    Watching,
    /// `current` named `into` from `since` on.
    Noticed {
        into: VersionName,
        since: Duration,
    },
    Restarting(VersionName),
}

impl Upgrade {
    /// Watches the `current` file of `executables`, the installation the
    /// relay runs from.
    pub(crate) fn watching(executables: Option<&ExecutableHome>) -> Self {
        let watched = executables.and_then(|home| {
            let started = read(&home.current())?;
            Some((home.clone(), started))
        });
        Self {
            watched,
            looked: None,
            phase: Phase::Watching,
        }
    }

    /// At `now`, while an invitation is `live` or not: the restart, once,
    /// when it is due.
    pub(crate) fn due(&mut self, now: Duration, live: bool) -> Option<Restart> {
        self.look(now);
        let (Some((home, _)), Phase::Noticed { into, since }) = (&self.watched, &self.phase) else {
            return None;
        };
        if !due(*since, now, live) {
            return None;
        }
        let restart = Restart {
            into: into.clone(),
            launcher: home.launcher(),
        };
        self.phase = Phase::Restarting(into.clone());
        Some(restart)
    }

    /// Reads `current` when it was last read [`LOOK`] or more before `now`.
    /// A version other than the start's is noticed, from the first time it
    /// was; the start's again forgets it; a `current` that cannot be read
    /// changes nothing.
    fn look(&mut self, now: Duration) {
        let Some((named, started)) = self.named(now) else {
            return;
        };
        let phase = std::mem::replace(&mut self.phase, Phase::Watching);
        self.phase = phase.seeing(named, &started, now);
    }

    /// What `current` names, and the start's version, when it is time to
    /// read it at `now` and it can be read.
    fn named(&mut self, now: Duration) -> Option<(VersionName, VersionName)> {
        let (home, started) = self.watched.as_ref()?;
        if self.looked.is_some_and(|looked| now < looked + LOOK) {
            return None;
        }
        self.looked = Some(now);
        Some((read(&home.current())?, started.clone()))
    }

    /// What the screen says of the upgrade, if one is coming.
    pub(crate) fn shown(&self) -> Option<Shown> {
        let (into, waiting) = match &self.phase {
            Phase::Watching => return None,
            Phase::Noticed { into, .. } => (into, true),
            Phase::Restarting(into) => (into, false),
        };
        Some(Shown {
            into: into.to_string(),
            waiting,
        })
    }
}

impl Phase {
    /// The phase once `current` is seen to name `named` at `now`, the
    /// start's version being `started`. A restart under way stays.
    fn seeing(self, named: VersionName, started: &VersionName, now: Duration) -> Self {
        match self {
            Self::Restarting(into) => Self::Restarting(into),
            _ if named == *started => Self::Watching,
            Self::Noticed { since, .. } => Self::Noticed { into: named, since },
            Self::Watching => Self::Noticed {
                into: named,
                since: now,
            },
        }
    }
}

/// Whether a restart noticed at `since` is due at `now`: at once unless an
/// invitation is `live`, and once it has waited [`WAIT`] whatever.
fn due(since: Duration, now: Duration, live: bool) -> bool {
    !live || now.saturating_sub(since) >= WAIT
}

/// The version `current` names, if it can be read as one.
fn read(current: &Path) -> Option<VersionName> {
    let contents = fs::read_to_string(current).ok()?;
    parse_current(&contents).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seconds(seconds: u64) -> Duration {
        Duration::from_secs(seconds)
    }

    struct Installed {
        folder: tempfile::TempDir,
    }

    impl Installed {
        fn new(current: &str) -> Self {
            let installed = Self {
                folder: tempfile::tempdir().unwrap(),
            };
            installed.make_current(current);
            installed
        }

        fn home(&self) -> ExecutableHome {
            ExecutableHome::new(&self.folder.path().canonicalize().unwrap()).unwrap()
        }

        fn make_current(&self, version: &str) {
            fs::write(self.folder.path().join("current"), format!("{version}\n")).unwrap();
        }

        fn watching(&self) -> Upgrade {
            Upgrade::watching(Some(&self.home()))
        }
    }

    /// What `upgrade` says is due at `now`, with the invitation `live`: the
    /// version it restarts into, after checking it restarts through
    /// `installed`'s launcher.
    fn due_into(
        installed: &Installed,
        upgrade: &mut Upgrade,
        now: Duration,
        live: bool,
    ) -> Option<String> {
        let restart = upgrade.due(now, live)?;
        let launcher = format!("c2{}", std::env::consts::EXE_SUFFIX);
        assert_eq!(restart.launcher, installed.home().path().join(launcher));
        Some(restart.into.to_string())
    }

    fn version(text: &str) -> Option<String> {
        Some(text.to_owned())
    }

    fn shown(into: &str, waiting: bool) -> Option<Shown> {
        Some(Shown {
            into: into.to_owned(),
            waiting,
        })
    }

    /// REV-08 (X16-17): a new current version restarts the relay at once,
    /// even with a hub monitor linked, and only once.
    #[test]
    fn rev_08_a_new_current_version_is_due_at_once() {
        let installed = Installed::new("1.0.0");
        let mut upgrade = installed.watching();
        assert_eq!(due_into(&installed, &mut upgrade, seconds(0), false), None);
        assert_eq!(upgrade.shown(), None);
        installed.make_current("1.1.0");
        assert_eq!(
            due_into(&installed, &mut upgrade, seconds(1), false),
            version("1.1.0")
        );
        assert_eq!(upgrade.shown(), shown("1.1.0", false));
        assert_eq!(
            due_into(&installed, &mut upgrade, seconds(2), false),
            None,
            "once"
        );
        installed.make_current("1.0.0");
        assert_eq!(due_into(&installed, &mut upgrade, seconds(3), false), None);
        assert_eq!(upgrade.shown(), shown("1.1.0", false));
    }

    /// REV-08 (X17): with an invitation live the restart waits until none
    /// is, and at most 5 minutes from when the new version was noticed.
    #[test]
    fn rev_08_a_live_invitation_holds_the_restart_at_most_5_minutes() {
        let installed = Installed::new("1.0.0");
        let mut upgrade = installed.watching();
        installed.make_current("1.1.0");
        assert_eq!(due_into(&installed, &mut upgrade, seconds(10), true), None);
        assert_eq!(upgrade.shown(), shown("1.1.0", true));
        assert_eq!(due_into(&installed, &mut upgrade, seconds(20), true), None);
        assert_eq!(
            due_into(&installed, &mut upgrade, seconds(21), false),
            version("1.1.0")
        );

        let mut upgrade = installed.watching();
        installed.make_current("1.2.0");
        assert_eq!(due_into(&installed, &mut upgrade, seconds(10), true), None);
        assert_eq!(due_into(&installed, &mut upgrade, seconds(309), true), None);
        assert_eq!(
            due_into(&installed, &mut upgrade, seconds(310), true),
            version("1.2.0")
        );
    }

    /// The wait is counted from the first version noticed: a later one only
    /// changes where the relay restarts to. `current` naming the start's
    /// version again forgets the restart.
    #[test]
    fn the_wait_counts_from_the_first_version_noticed() {
        let installed = Installed::new("1.0.0");
        let mut upgrade = installed.watching();
        installed.make_current("1.1.0");
        assert_eq!(due_into(&installed, &mut upgrade, seconds(0), true), None);
        installed.make_current("1.2.0");
        assert_eq!(due_into(&installed, &mut upgrade, seconds(200), true), None);
        assert_eq!(upgrade.shown(), shown("1.2.0", true));
        assert_eq!(
            due_into(&installed, &mut upgrade, seconds(300), true),
            version("1.2.0")
        );

        let mut upgrade = installed.watching();
        installed.make_current("1.3.0");
        assert_eq!(due_into(&installed, &mut upgrade, seconds(0), true), None);
        installed.make_current("1.2.0");
        assert_eq!(due_into(&installed, &mut upgrade, seconds(1), true), None);
        assert_eq!(upgrade.shown(), None);
        assert_eq!(
            due_into(&installed, &mut upgrade, seconds(400), false),
            None
        );
    }

    /// `current` is read at most every half second, and again as soon as
    /// half a second has passed; one that cannot be read, or names no
    /// version, changes nothing.
    #[test]
    fn current_is_read_every_half_second_and_an_unreadable_one_changes_nothing() {
        let installed = Installed::new("1.0.0");
        let mut upgrade = installed.watching();
        assert_eq!(
            due_into(&installed, &mut upgrade, Duration::ZERO, true),
            None
        );
        installed.make_current("1.1.0");
        assert_eq!(
            due_into(&installed, &mut upgrade, Duration::from_millis(499), true),
            None
        );
        assert_eq!(upgrade.shown(), None);
        assert_eq!(
            due_into(&installed, &mut upgrade, Duration::from_millis(500), true),
            None
        );
        assert_eq!(
            upgrade.shown(),
            shown("1.1.0", true),
            "read at half a second"
        );

        installed.make_current("1.0.0");
        let mut upgrade = installed.watching();
        installed.make_current("not a version");
        assert_eq!(
            due_into(&installed, &mut upgrade, Duration::from_millis(500), false),
            None
        );
        assert_eq!(upgrade.shown(), None);
        installed.make_current("1.1.0");
        assert_eq!(due_into(&installed, &mut upgrade, seconds(1), true), None);
        fs::remove_file(installed.folder.path().join("current")).unwrap();
        assert_eq!(due_into(&installed, &mut upgrade, seconds(2), true), None);
        assert_eq!(upgrade.shown(), shown("1.1.0", true));
    }

    /// X15: a relay that runs from no installation, or whose `current`
    /// could not be read at its start, never restarts.
    #[test]
    fn a_relay_with_no_current_to_watch_never_restarts() {
        let mut upgrade = Upgrade::watching(None);
        assert_eq!(upgrade.due(seconds(1), false), None);
        assert_eq!(upgrade.shown(), None);

        let installed = Installed::new("1.0.0");
        fs::remove_file(installed.folder.path().join("current")).unwrap();
        let mut upgrade = installed.watching();
        installed.make_current("1.1.0");
        assert_eq!(due_into(&installed, &mut upgrade, seconds(1), false), None);
    }

    #[test]
    fn a_restart_is_due_unless_an_invitation_is_live_for_less_than_5_minutes() {
        assert!(due(seconds(10), seconds(10), false));
        assert!(!due(seconds(10), seconds(10), true));
        assert!(!due(seconds(10), seconds(309), true));
        assert!(due(seconds(10), seconds(310), true));
        assert!(
            due(seconds(10), seconds(5), false),
            "a clock behind is no wait"
        );
        assert!(!due(seconds(10), seconds(5), true));
    }
}
