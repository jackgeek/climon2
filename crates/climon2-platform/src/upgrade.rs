//! The upgrade restart (#509, #551; spec #1300, PS9), for every program that
//! restarts in place when a new version is installed: the relay, and the web
//! monitor. A program runs the version that was current when it started.
//!
//! - [`Watch`] reads its installation's `current` and says when a restart
//!   into another version is due: at once, unless the program holds it back,
//!   and then for at most the longest hold it set.
//! - [`in_place`] runs the new version's program in this one's place,
//!   handed its listeners and its home's lock
//!   ([`Handover`](crate::handover::Handover)), so the port
//!   never closes and no second program can start in the home in between.
//!   On macOS and Linux the new program replaces this process by exec; on
//!   Windows this process starts it with a handle list, waits for it and
//!   exits with its status.
//! - [`handed`] finds that hand-over in the new program's environment.

use climon2_core::{
    VersionName,
    layout::{ExecutableHome, parse_current},
};
use std::{
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

#[cfg(unix)]
#[path = "upgrade/unix.rs"]
mod native;
#[cfg(windows)]
#[path = "upgrade/windows.rs"]
mod native;

pub use native::in_place;

/// How often `current` is read.
const LOOK: Duration = Duration::from_millis(500);

/// What a program can say of an upgrade that is coming.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Coming {
    /// The version the program restarts into.
    pub into: String,
    /// Whether it waits for what holds the restart back to end first.
    pub waiting: bool,
}

/// A restart that is due: the version it is into, and the launcher that
/// starts the program again.
#[derive(Debug, PartialEq, Eq)]
pub struct Restart {
    pub into: VersionName,
    pub launcher: PathBuf,
}

/// A program's watch on its installation's `current`.
pub struct Watch {
    /// The installation and the version its `current` named at the start;
    /// none for a program that runs from no installation, or whose
    /// `current` could not be read then, which never restarts.
    watched: Option<(ExecutableHome, VersionName)>,
    /// The longest a hold keeps a restart back.
    longest_hold: Duration,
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

impl Watch {
    /// Watches the `current` file of `executables`, the installation the
    /// program runs from. A hold keeps a restart back for at most
    /// `longest_hold` from when the new version was noticed.
    pub fn watching(executables: Option<&ExecutableHome>, longest_hold: Duration) -> Self {
        let watched = executables.and_then(|home| {
            let started = read(&home.current())?;
            Some((home.clone(), started))
        });
        Self {
            watched,
            longest_hold,
            looked: None,
            phase: Phase::Watching,
        }
    }

    /// At `now`, while the program holds a restart back or not: the
    /// restart, once, when it is due.
    pub fn due(&mut self, now: Duration, held: bool) -> Option<Restart> {
        self.look(now);
        let (Some((home, _)), Phase::Noticed { into, since }) = (&self.watched, &self.phase) else {
            return None;
        };
        if !due(*since, now, held, self.longest_hold) {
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

    /// What the program can say of the upgrade, if one is coming.
    pub fn coming(&self) -> Option<Coming> {
        let (into, waiting) = match &self.phase {
            Phase::Watching => return None,
            Phase::Noticed { into, .. } => (into, true),
            Phase::Restarting(into) => (into, false),
        };
        Some(Coming {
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

/// Whether a restart noticed at `since` is due at `now`: at once unless it
/// is `held`, and once it has waited `longest_hold` whatever.
fn due(since: Duration, now: Duration, held: bool, longest_hold: Duration) -> bool {
    !held || now.saturating_sub(since) >= longest_hold
}

/// The version `current` names, if it can be read as one.
fn read(current: &Path) -> Option<VersionName> {
    let contents = fs::read_to_string(current).ok()?;
    parse_current(&contents).ok()
}

/// What `environment` hands over from a program that restarted for an
/// upgrade, if one started this one: the value of the last variable named
/// as the hand-over is, by this platform's rule for names.
pub fn handed(environment: &[(OsString, OsString)]) -> Option<&OsString> {
    let (_, value) = environment
        .iter()
        .rev()
        .find(|(name, _)| native::names_handover(name))?;
    Some(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        handover::Handover,
        home_lock::{self, Taken},
        link_socket,
    };
    use std::{io, net::Ipv4Addr, process::Command};

    /// The relay's longest hold: 5 minutes while an invitation is live.
    const HOLD: Duration = Duration::from_secs(300);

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

        fn watching(&self) -> Watch {
            Watch::watching(Some(&self.home()), HOLD)
        }
    }

    /// What `upgrade` says is due at `now`, with the invitation `live`: the
    /// version it restarts into, after checking it restarts through
    /// `installed`'s launcher.
    fn due_into(
        installed: &Installed,
        upgrade: &mut Watch,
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

    fn shown(into: &str, waiting: bool) -> Option<Coming> {
        Some(Coming {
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
        assert_eq!(upgrade.coming(), None);
        installed.make_current("1.1.0");
        assert_eq!(
            due_into(&installed, &mut upgrade, seconds(1), false),
            version("1.1.0")
        );
        assert_eq!(upgrade.coming(), shown("1.1.0", false));
        assert_eq!(
            due_into(&installed, &mut upgrade, seconds(2), false),
            None,
            "once"
        );
        installed.make_current("1.0.0");
        assert_eq!(due_into(&installed, &mut upgrade, seconds(3), false), None);
        assert_eq!(upgrade.coming(), shown("1.1.0", false));
    }

    /// REV-08 (X17): with an invitation live the restart waits until none
    /// is, and at most 5 minutes from when the new version was noticed.
    #[test]
    fn rev_08_a_live_invitation_holds_the_restart_at_most_5_minutes() {
        let installed = Installed::new("1.0.0");
        let mut upgrade = installed.watching();
        installed.make_current("1.1.0");
        assert_eq!(due_into(&installed, &mut upgrade, seconds(10), true), None);
        assert_eq!(upgrade.coming(), shown("1.1.0", true));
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
        assert_eq!(upgrade.coming(), shown("1.2.0", true));
        assert_eq!(
            due_into(&installed, &mut upgrade, seconds(300), true),
            version("1.2.0")
        );

        let mut upgrade = installed.watching();
        installed.make_current("1.3.0");
        assert_eq!(due_into(&installed, &mut upgrade, seconds(0), true), None);
        installed.make_current("1.2.0");
        assert_eq!(due_into(&installed, &mut upgrade, seconds(1), true), None);
        assert_eq!(upgrade.coming(), None);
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
        assert_eq!(upgrade.coming(), None);
        assert_eq!(
            due_into(&installed, &mut upgrade, Duration::from_millis(500), true),
            None
        );
        assert_eq!(
            upgrade.coming(),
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
        assert_eq!(upgrade.coming(), None);
        installed.make_current("1.1.0");
        assert_eq!(due_into(&installed, &mut upgrade, seconds(1), true), None);
        fs::remove_file(installed.folder.path().join("current")).unwrap();
        assert_eq!(due_into(&installed, &mut upgrade, seconds(2), true), None);
        assert_eq!(upgrade.coming(), shown("1.1.0", true));
    }

    /// X15: a relay that runs from no installation, or whose `current`
    /// could not be read at its start, never restarts.
    #[test]
    fn a_relay_with_no_current_to_watch_never_restarts() {
        let mut upgrade = Watch::watching(None, HOLD);
        assert_eq!(upgrade.due(seconds(1), false), None);
        assert_eq!(upgrade.coming(), None);

        let installed = Installed::new("1.0.0");
        fs::remove_file(installed.folder.path().join("current")).unwrap();
        let mut upgrade = installed.watching();
        installed.make_current("1.1.0");
        assert_eq!(due_into(&installed, &mut upgrade, seconds(1), false), None);
    }

    #[test]
    fn a_restart_is_due_unless_held_for_less_than_the_longest_hold() {
        assert!(due(seconds(10), seconds(10), false, HOLD));
        assert!(!due(seconds(10), seconds(10), true, HOLD));
        assert!(!due(seconds(10), seconds(309), true, HOLD));
        assert!(due(seconds(10), seconds(310), true, HOLD));
        assert!(
            due(seconds(10), seconds(5), false, HOLD),
            "a clock behind is no wait"
        );
        assert!(!due(seconds(10), seconds(5), true, HOLD));
        assert!(due(seconds(10), seconds(11), true, seconds(1)));
        assert!(!due(seconds(10), seconds(11), true, seconds(2)));
    }

    /// Each program sets its own longest hold.
    #[test]
    fn a_hold_lasts_at_most_the_longest_hold_the_watch_was_given() {
        let installed = Installed::new("1.0.0");
        let mut upgrade = Watch::watching(Some(&installed.home()), seconds(30));
        installed.make_current("1.1.0");
        assert_eq!(due_into(&installed, &mut upgrade, seconds(10), true), None);
        assert_eq!(due_into(&installed, &mut upgrade, seconds(39), true), None);
        assert_eq!(
            due_into(&installed, &mut upgrade, seconds(40), true),
            version("1.1.0")
        );
    }

    /// A program's listener on any loopback port and the lock of a home
    /// in `folder`, as a restart hands them over.
    fn handover(folder: &Path) -> Handover {
        let listener = link_socket::listen((Ipv4Addr::LOCALHOST, 0).into()).unwrap();
        let Taken::Held(lock) = home_lock::take(&folder.join("lock")).unwrap() else {
            panic!("the lock is busy");
        };
        Handover::new(vec![listener], lock)
    }

    /// X19: a restart whose hand-over failed returns that failure, and
    /// runs nothing.
    #[test]
    fn a_restart_whose_hand_over_failed_returns_its_error() {
        let folder = tempfile::tempdir().unwrap();
        let refused = io::Error::new(io::ErrorKind::AddrInUse, "not handed");
        let error = in_place(Command::new(folder.path().join("c2")), Err(refused));
        assert_eq!(error.kind(), io::ErrorKind::AddrInUse);
        assert_eq!(error.to_string(), "not handed");
    }

    /// X19: a restart whose program cannot run returns that error; nothing
    /// falls back.
    #[test]
    fn a_restart_whose_program_cannot_run_returns_its_error() {
        let folder = tempfile::tempdir().unwrap();
        let launcher = folder.path().join("missing").join("c2");
        let error = in_place(Command::new(launcher), Ok(handover(folder.path())));
        assert_eq!(error.kind(), io::ErrorKind::NotFound, "{error}");
    }
}
