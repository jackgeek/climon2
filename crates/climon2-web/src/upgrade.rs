//! When the web monitor restarts into a version that was installed (#1416;
//! resolution #1142, items 26 and 27). The watch on `current` is shared
//! code (`climon2_platform::upgrade`). Nothing holds a restart back but
//! settings that the next start would refuse: while `config.toml` is
//! invalid the web monitor goes on as it is, says once what is wrong, and
//! reads the file again at each look, so an edit that is not finished
//! locks nobody out.
//!
//! The settings are judged by the rules of the version that runs, by the
//! same code that its own start uses (`start::Given::ready`): the new
//! version's rules are not known here. ADR 0022 keeps the two alike but
//! for what it names: a rule between limits that the new version adds or
//! tightens, which this web monitor does not find, and a range that it
//! widens, which holds the restart back.
use climon2_core::config::web::Origin;
use climon2_platform::upgrade::{LOOK, Restart, Watch};
use std::{io, time::Duration};

/// A restart that is due.
#[derive(Debug, Eq, PartialEq)]
pub(crate) struct Due {
    pub(crate) restart: Restart,
    /// The public addresses that the web monitor will be served at, as far
    /// as this one can tell.
    pub(crate) serves: Vec<Origin>,
}

/// What there is to do about a version that was installed.
#[derive(Debug, Eq, PartialEq)]
pub(crate) enum Upgrading {
    /// The web monitor restarts into it.
    Due(Due),
    /// The web monitor cannot restart into it yet.
    Waits(Waits),
}

/// A restart that cannot be made yet.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Waits {
    /// The version it would be into.
    pub(crate) into: String,
    /// Why a start would be refused.
    pub(crate) why: String,
}

/// Judges when the web monitor restarts.
pub(crate) struct Upgrade<R> {
    watch: Watch,
    /// The public addresses that a start with the settings as they are now
    /// would serve, or why it would be refused.
    ready: R,
    /// When `ready` was last asked, since a new version was noticed.
    asked: Option<Duration>,
    /// What was said last of why it waits, since then.
    said: Option<Waits>,
}

impl<R: FnMut() -> io::Result<Vec<Origin>>> Upgrade<R> {
    /// Judges by `watch`, which must let a hold last for as long as it is
    /// held, and by `ready`.
    pub(crate) fn new(watch: Watch, ready: R) -> Self {
        Self {
            watch,
            ready,
            asked: None,
            said: None,
        }
    }

    /// What there is to do at `now`: the restart, once it is due, or why it
    /// is not yet, when that was not said already. The settings are read
    /// as seldom as `current` is, and only while another version is
    /// installed.
    pub(crate) fn turn(&mut self, now: Duration) -> Option<Upgrading> {
        // Held back, the watch only looks.
        self.watch.due(now, true);
        let Some(coming) = self.watch.coming() else {
            (self.asked, self.said) = (None, None);
            return None;
        };
        if self.asked.is_some_and(|asked| now < asked + LOOK) {
            return None;
        }
        self.asked = Some(now);
        match (self.ready)() {
            Ok(serves) => {
                let restart = self.watch.due(now, false);
                restart.map(|restart| Upgrading::Due(Due { restart, serves }))
            }
            Err(error) => self.waits(coming.into, error.to_string()),
        }
    }

    /// That the restart into `into` waits because of `why`, unless that was
    /// the last thing said.
    fn waits(&mut self, into: String, why: String) -> Option<Upgrading> {
        let waits = Waits { into, why };
        if self.said.as_ref() == Some(&waits) {
            return None;
        }
        self.said = Some(waits.clone());
        Some(Upgrading::Waits(waits))
    }
}

#[cfg(test)]
mod tests {
    // WLIFE-05 of the web monitor acceptance documents, in the crate: when
    // a restart is made and when it waits, on times that the test gives.
    use super::*;
    use climon2_core::layout::ExecutableHome;
    use std::{cell::RefCell, fs, path::Path};

    fn at(millis: u64) -> Duration {
        Duration::from_millis(millis)
    }

    /// An installation in `folder` whose current version is `version`.
    fn installed(folder: &Path, version: &str) -> ExecutableHome {
        fs::write(folder.join("current"), format!("{version}\n")).unwrap();
        ExecutableHome::new(folder).unwrap()
    }

    /// The settings as the test has them, and how often they were read.
    struct Settings {
        now: Result<Vec<Origin>, &'static str>,
        read: usize,
    }

    /// Runs `test` with an installation of 1.0.0, its web monitor's
    /// judgement at a time, and its settings, which list no address.
    fn judged(
        test: impl FnOnce(&Path, &mut dyn FnMut(u64) -> Option<Upgrading>, &RefCell<Settings>),
    ) {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().canonicalize().unwrap();
        let settings = RefCell::new(Settings {
            now: Ok(Vec::new()),
            read: 0,
        });
        let ready = || {
            let mut settings = settings.borrow_mut();
            settings.read += 1;
            settings.now.clone().map_err(io::Error::other)
        };
        let watch = Watch::watching(Some(&installed(&root, "1.0.0")), Duration::MAX);
        let mut upgrade = Upgrade::new(watch, ready);
        test(&root, &mut |now| upgrade.turn(at(now)), &settings);
    }

    fn waits(into: &str, why: &str) -> Option<Upgrading> {
        Some(Upgrading::Waits(Waits {
            into: into.to_owned(),
            why: why.to_owned(),
        }))
    }

    /// The version of a restart that is due, and the addresses served.
    fn due(judged: Option<Upgrading>) -> (String, Vec<Origin>) {
        match judged {
            Some(Upgrading::Due(due)) => (due.restart.into.to_string(), due.serves),
            other => panic!("no restart is due: {other:?}"),
        }
    }

    /// WLIFE-05 (C27): with valid settings a new version is restarted into
    /// at the look that finds it, with the addresses they list. The
    /// settings are not read before that.
    #[test]
    fn wlife_05_valid_settings_hold_nothing_back() {
        judged(|root, turn, settings| {
            let listed = vec![Origin::parse("https://a.example").unwrap()];
            settings.borrow_mut().now = Ok(listed.clone());
            assert_eq!(turn(0), None);
            assert_eq!(turn(500), None);
            assert_eq!(settings.borrow().read, 0);
            installed(root, "1.1.0");
            assert_eq!(turn(999), None, "between two looks");
            assert_eq!(due(turn(1000)), ("1.1.0".to_owned(), listed));
            assert_eq!(settings.borrow().read, 1);
        });
    }

    /// WLIFE-05 (C27): settings that a start would refuse hold the restart
    /// back for as long as they do, an hour here. What is wrong is said
    /// once, and again when it is something else or another version is
    /// installed. The file is read every 500 milliseconds and no more
    /// often, and the restart is made at the first look that finds it
    /// valid.
    #[test]
    fn wlife_05_settings_that_a_start_refuses_hold_the_restart_back() {
        judged(|root, turn, settings| {
            assert_eq!(turn(0), None);
            installed(root, "1.1.0");
            settings.borrow_mut().now = Err("wrong");
            assert_eq!(turn(500), waits("1.1.0", "wrong"));
            for now in [500, 501, 999] {
                assert_eq!(turn(now), None);
                assert_eq!(settings.borrow().read, 1, "{now}");
            }
            assert_eq!(turn(1000), None, "said already");
            assert_eq!(settings.borrow().read, 2);
            settings.borrow_mut().now = Err("malformed");
            assert_eq!(turn(1499), None);
            assert_eq!(turn(1500), waits("1.1.0", "malformed"));
            installed(root, "1.2.0");
            assert_eq!(turn(2000), waits("1.2.0", "malformed"));
            assert_eq!(turn(3_600_000), None);
            settings.borrow_mut().now = Ok(Vec::new());
            assert_eq!(turn(3_600_499), None);
            assert_eq!(due(turn(3_600_500)), ("1.2.0".to_owned(), Vec::new()));
        });
    }

    /// The version that runs is current again: nothing waits any more, and
    /// the settings are not read. A version installed after that is judged
    /// anew, and what is wrong is said again.
    #[test]
    fn wlife_05_a_version_that_was_taken_back_is_forgotten() {
        judged(|root, turn, settings| {
            assert_eq!(turn(0), None);
            installed(root, "1.1.0");
            settings.borrow_mut().now = Err("wrong");
            assert_eq!(turn(500), waits("1.1.0", "wrong"));
            installed(root, "1.0.0");
            assert_eq!(turn(1000), None);
            assert_eq!(settings.borrow().read, 1);
            installed(root, "1.1.0");
            assert_eq!(turn(1500), waits("1.1.0", "wrong"));
        });
    }
}
