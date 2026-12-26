//! The clock the CLI's own deadlines are set and checked on: a new
//! daemon's readiness, `c2 kill`'s wait for its client, and the hello of
//! each session that `list`, `attach` and `kill` probe. It is the
//! system's monotonic clock (`climon2_platform::clock::monotonic`), or in a
//! test build the hook clock that the file `CLIMON2_CLI_CLOCK` names says
//! (`climon2_platform::hook_clock`, ADR 0004). A scenario that stands it
//! still with `=0` sees each deadline pass only when it moves the file,
//! and while it stands still the general log says at each reading that a
//! deadline was checked there and kept: "test hook: daemon readiness kept
//! at 4999 ms on a clock standing still". The client that `c2 kill` starts
//! runs on that clock too, unless the CLI's environment names the client a
//! clock of its own (`CLIMON2_CLIENT_CLOCK`), so a test that stands the
//! CLI's clock still holds both of kill's deadlines.
use climon2_platform::daemon::{self, PendingDaemon};
use std::{io, process::Command};

/// Now, on the CLI's clock.
#[cfg(not(feature = "test-hooks"))]
pub(crate) fn now() -> std::time::Duration {
    climon2_platform::clock::monotonic()
}

/// A deadline of `what` had not passed at the reading this thread last
/// took: a test build's log says so while the clock stands still.
#[cfg(not(feature = "test-hooks"))]
pub(crate) fn kept(_what: &'static str) {}

/// Starts the daemon `command` names, its readiness deadline on the CLI's
/// clock (`daemon::spawn`).
#[cfg(not(feature = "test-hooks"))]
pub(crate) fn spawn(
    command: Command,
    configure: impl FnOnce(&mut Command, u32),
) -> io::Result<PendingDaemon> {
    daemon::spawn(command, configure)
}

/// Gives the client `_command` starts for `c2 kill` the CLI's clock: in a
/// test build only.
#[cfg(not(feature = "test-hooks"))]
pub(crate) fn lend(_command: &mut Command) {}

/// The clock a session probe's hello deadline is set and checked on.
#[cfg(not(feature = "test-hooks"))]
pub(crate) fn probes() -> climon2_discovery::System {
    climon2_discovery::System
}

#[cfg(feature = "test-hooks")]
pub(crate) use hooked::{kept, lend, now, probes};

/// Starts the daemon `command` names, its readiness deadline set and
/// checked on the CLI's clock (`daemon::spawn_paced`).
#[cfg(feature = "test-hooks")]
pub(crate) fn spawn(
    command: Command,
    configure: impl FnOnce(&mut Command, u32),
) -> io::Result<PendingDaemon> {
    daemon::spawn_paced(command, configure, Box::new(hooked::Readiness))
}

#[cfg(feature = "test-hooks")]
mod hooked {
    use climon2_platform::{
        clock::monotonic,
        daemon::Pace,
        hook_clock::{self, HookClock},
    };
    use std::{cell::Cell, io, sync::OnceLock, time::Duration};

    /// The variable that names the clock's file.
    const VARIABLE: &str = "CLIMON2_CLI_CLOCK";

    /// The variable that names the file of the client's clock.
    const CLIENT_VARIABLE: &str = "CLIMON2_CLIENT_CLOCK";

    /// The longest a wait lasts, while the clock stands still, before it
    /// reads the clock again.
    const LOOK: Duration = Duration::from_millis(20);

    thread_local! {
        /// How far past its origin the clock stood at this thread's last
        /// reading, if it stood still.
        static STILL: Cell<Option<Duration>> = const { Cell::new(None) };
    }

    /// The process's clock.
    fn clock() -> &'static HookClock {
        static CLOCK: OnceLock<HookClock> = OnceLock::new();
        CLOCK.get_or_init(|| HookClock::named_by(VARIABLE))
    }

    /// Now on `clock`, kept as this thread's last reading.
    fn read(clock: &HookClock) -> Duration {
        let reading = clock.read(monotonic());
        STILL.set(reading.still);
        reading.time
    }

    /// Now, on the clock the file `CLIMON2_CLI_CLOCK` names says; without
    /// the variable, the system's.
    pub(crate) fn now() -> Duration {
        read(clock())
    }

    /// Gives the client `command` starts for `c2 kill` the file of the
    /// CLI's clock as its own, unless the CLI's environment names the
    /// client's.
    pub(crate) fn lend(command: &mut std::process::Command) {
        let cli = std::env::var_os(VARIABLE);
        if let Some(file) = lent(cli, std::env::var_os(CLIENT_VARIABLE)) {
            command.env(CLIENT_VARIABLE, file);
        }
    }

    /// The clock file a kill client is lent: the CLI's `cli`, unless it has
    /// its own `client`.
    fn lent(
        cli: Option<std::ffi::OsString>,
        client: Option<std::ffi::OsString>,
    ) -> Option<std::ffi::OsString> {
        cli.filter(|_| client.is_none())
    }

    /// A deadline of `what` had not passed at this thread's last reading.
    /// While the clock stood still then, the log says so, once for each
    /// reading (`hook_clock::kept`).
    pub(crate) fn kept(what: &'static str) {
        hook_clock::kept(what, STILL.get());
    }

    /// How long a wait for something `left` away lasts: all of it on a
    /// clock that ran at this thread's last reading, at most [`LOOK`] on
    /// one that stood still, so a test that moves it sees the deadline pass.
    fn looked(left: Duration) -> Duration {
        match STILL.get() {
            Some(_) => left.min(LOOK),
            None => left,
        }
    }

    /// The CLI's clock for the probes of one discovery pass. Each probe
    /// runs on a thread of its own, which has no log of its own: what it
    /// keeps goes to the log of the thread that called [`probes`].
    pub(crate) struct Probes {
        log: tracing::Dispatch,
    }

    /// The clock a session probe's hello deadline is set and checked on.
    pub(crate) fn probes() -> Probes {
        Probes {
            log: tracing::dispatcher::get_default(Clone::clone),
        }
    }

    impl climon2_discovery::Clock for Probes {
        fn now(&self) -> Duration {
            now()
        }

        fn kept(&self, _now: Duration) {
            tracing::dispatcher::with_default(&self.log, || kept("session probe"));
        }

        fn look(&self, left: Duration) -> Duration {
            looked(left)
        }
    }

    /// A new daemon's readiness wait, on the CLI's clock.
    pub(super) struct Readiness;

    impl Pace for Readiness {
        fn now(&mut self) -> Duration {
            now()
        }

        /// A wait with time left says the deadline was kept at the reading
        /// that found it left.
        fn wait(
            &mut self,
            timeout: Duration,
            look: &mut dyn FnMut(Duration) -> io::Result<bool>,
        ) -> io::Result<bool> {
            if !timeout.is_zero() {
                kept("daemon readiness");
            }
            look(looked(timeout))
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use std::path::PathBuf;

        /// A clock whose file holds `text`, and the file's folder.
        fn holding(text: &str) -> (HookClock, PathBuf, tempfile::TempDir) {
            let folder = tempfile::tempdir().unwrap();
            let file = folder.path().join("clock");
            std::fs::write(&file, text).unwrap();
            (HookClock::of(Some(file.clone())), file, folder)
        }

        /// No unit test sets the variable, so the clock is the system's: it
        /// never goes back, and a wait on it lasts as long as asked.
        #[test]
        fn without_the_variable_the_clock_is_the_systems() {
            assert_eq!(std::env::var_os(VARIABLE), None);
            let first = now();
            assert!(now() >= first);
            assert_eq!(STILL.get(), None);
            assert_eq!(looked(LOOK * 100), LOOK * 100);
            kept("nothing");
        }

        /// A session probe reads the CLI's clock, and waits as long as that
        /// clock allows a look: all the time left while it runs.
        #[test]
        fn a_probe_runs_on_the_clis_clock() {
            use climon2_discovery::Clock;
            let clock = probes();
            let first = now();
            assert!(clock.now() >= first);
            clock.kept(first);
            assert_eq!(clock.look(LOOK * 100), LOOK * 100);
            STILL.set(Some(Duration::ZERO));
            assert_eq!(clock.look(LOOK * 100), LOOK);
        }

        /// A kill client runs on the CLI's clock unless it has its own; no
        /// unit test names either, so a kill client is lent none.
        #[test]
        fn a_kill_client_is_lent_the_clis_clock_unless_it_has_its_own() {
            let (cli, client) = (Some("cli".into()), Some("client".into()));
            assert_eq!(lent(cli.clone(), None), cli);
            assert_eq!(lent(cli, client.clone()), None);
            assert_eq!(lent(None, client), None);
            assert_eq!(std::env::var_os(CLIENT_VARIABLE), None);
            let mut command = std::process::Command::new("climon2-client");
            lend(&mut command);
            assert_eq!(command.get_envs().count(), 0);
        }

        /// A clock that stands still reads the same until the file moves
        /// it, and a wait on it reads it again within [`LOOK`].
        #[test]
        fn a_standstill_holds_the_reading_and_shortens_the_wait() {
            let (clock, file, _folder) = holding("=0");
            let origin = read(&clock);
            assert_eq!(read(&clock), origin);
            assert_eq!(STILL.get(), Some(Duration::ZERO));
            assert_eq!(looked(LOOK * 100), LOOK);
            assert_eq!(looked(LOOK / 2), LOOK / 2);
            std::fs::write(&file, "=4999").unwrap();
            assert_eq!(read(&clock) - origin, Duration::from_millis(4999));
            assert_eq!(STILL.get(), Some(Duration::from_millis(4999)));
        }

        /// The readiness wait looks for as long as its pace allows, and a
        /// look for nothing is made too.
        #[test]
        fn the_readiness_wait_looks_for_the_time_left() {
            let mut asked = Vec::new();
            let mut look = |timeout: Duration| {
                asked.push(timeout);
                Ok(asked.len() == 2)
            };
            let mut pace = Readiness;
            assert!(pace.now() >= Duration::ZERO);
            assert!(!pace.wait(LOOK * 3, &mut look).unwrap());
            assert!(pace.wait(Duration::ZERO, &mut look).unwrap());
            assert_eq!(asked, [LOOK * 3, Duration::ZERO]);
        }
    }
}
