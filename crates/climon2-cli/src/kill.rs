//! `c2 kill`: the target daemon owns shutdown; this only dispatches and waits.
use crate::deadlines;
use crate::{Error, client, list};
use climon2_core::{SessionId, selector::Selector, startup_envelope::StartupEnvelope};
use climon2_platform::{daemon, handoff};
use std::{
    io,
    process::{Child, Stdio},
    time::Duration,
};

/// The client's start-up, up to submitting its Kill: launch, library load and
/// instance creation, which a cold first launch under a virus scan slows (#470).
const STARTUP: Duration = Duration::from_secs(20);
/// The client's own `kill_ms`, which bounds everything from submitting the Kill.
const KILL: Duration = Duration::from_secs(10);
/// One monotonic backstop from selection to confirmation (plan 1.7): the CLI
/// cannot see when its client is up, so it allows both bounds in a row.
const DEADLINE: Duration = STARTUP.saturating_add(KILL);

/// Kill waits for its client as exec and attach do: through the console
/// events a hand-off waits through, which on Unix are none.
pub fn run(home: &std::path::Path, selector: &Selector) -> Result<u32, Error> {
    handoff::wait_through_console_events()?;
    let started = deadlines::now();
    let sessions = list::discover_live(home)?;
    let session = client::select(&sessions, selector)?;
    let child = start(home, session)?;
    let limit = daemon::cli_kill(DEADLINE);
    let id = &session.metadata.session_id;
    let waited = || deadlines::now().saturating_sub(started);
    let rest = || {
        deadlines::kept("kill");
        crate::pace::rest();
    };
    confirm(child, limit, (waited, rest), id)
}

fn start(home: &std::path::Path, session: &list::LiveSession) -> Result<Child, Error> {
    require_kill(session)?;
    let child = client::client(home, &session.metadata, StartupEnvelope::Kill)?
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .spawn()?;
    Ok(child)
}

fn require_kill(session: &list::LiveSession) -> Result<(), Error> {
    let capabilities = session.extensions.capabilities.valid();
    capabilities
        .is_some_and(|capabilities| capabilities.supports_kill())
        .then_some(())
        .ok_or_else(|| {
            Error::new(
                125,
                format!(
                    "session {} does not support kill",
                    session.metadata.session_id
                ),
            )
        })
}

/// The client `confirm` waits for: the one this CLI spawned to kill.
trait Helper {
    /// Its exit code once it has ended, `Some(None)` when a signal ended it.
    fn ended(&mut self) -> io::Result<Option<Option<i32>>>;
    /// Stops it and reaps it.
    fn stop(&mut self);
}

impl Helper for Child {
    fn ended(&mut self) -> io::Result<Option<Option<i32>>> {
        Ok(self.try_wait()?.map(|status| status.code()))
    }

    fn stop(&mut self) {
        let _ = self.kill();
        let _ = self.wait();
    }
}

/// The helper's status, if it ends before `waited`, the time since the selection, reaches
/// `limit`; `rest` paces the looks. Only the helper this CLI spawned is ever stopped; an
/// accepted shutdown continues.
fn confirm(
    mut helper: impl Helper,
    limit: Duration,
    (mut waited, mut rest): (impl FnMut() -> Duration, impl FnMut()),
    id: &SessionId,
) -> Result<u32, Error> {
    loop {
        if let Some(code) = helper.ended()? {
            return Ok(code_of(code));
        }
        if waited() >= limit {
            helper.stop();
            return Err(Error::new(
                125,
                format!("termination of session {id} was not confirmed"),
            ));
        }
        rest();
    }
}

/// The helper already reported its own failure; a signalled helper confirmed nothing.
fn code_of(code: Option<i32>) -> u32 {
    code.map_or(125, |code| code as u32)
}

// `confirm` reached through `c2 kill` races the helper's own deadline: the helper
// usually reports first, so its deadline branch ran only in some runs and its
// coverage, and so its CRAP score, changed from run to run. These drive it directly,
// with a helper that ends when the test says and a clock the test reads out.
#[cfg(test)]
mod tests {
    use super::*;

    fn id() -> SessionId {
        SessionId::from_bytes([0x11; 16])
    }

    /// A helper that answers `answers` in turn, one per look, and then runs on.
    #[derive(Default)]
    struct Scripted {
        answers: Vec<Option<Option<i32>>>,
        looks: usize,
        stopped: bool,
    }

    impl Scripted {
        fn ending_after(looks: usize, code: Option<i32>) -> Self {
            let mut answers = vec![None; looks];
            answers.push(Some(code));
            Self {
                answers,
                ..Self::default()
            }
        }
    }

    impl Helper for &mut Scripted {
        fn ended(&mut self) -> io::Result<Option<Option<i32>>> {
            let answer = self.answers.get(self.looks).copied().flatten();
            self.looks += 1;
            Ok(answer)
        }

        fn stop(&mut self) {
            self.stopped = true;
        }
    }

    /// `confirm` with the product's limit, on a clock that stands still at 0.
    fn confirmed(helper: &mut Scripted) -> u32 {
        confirm(helper, DEADLINE, (|| Duration::ZERO, || ()), &id()).unwrap()
    }

    #[test]
    fn a_helper_that_exits_gives_its_status() {
        let mut helper = Scripted::ending_after(2, Some(3));
        assert_eq!(confirmed(&mut helper), 3);
        assert_eq!(helper.looks, 3);
        assert!(!helper.stopped);
    }

    #[test]
    fn a_signalled_helper_confirmed_nothing() {
        assert_eq!(confirmed(&mut Scripted::ending_after(0, None)), 125);
    }

    #[test]
    fn a_helper_whose_status_cannot_be_read_is_an_error() {
        struct Unreadable;
        impl Helper for Unreadable {
            fn ended(&mut self) -> io::Result<Option<Option<i32>>> {
                Err(io::Error::other("unreadable"))
            }
            fn stop(&mut self) {}
        }
        let rests = std::cell::Cell::new(0);
        let clock = (|| Duration::ZERO, || rests.set(rests.get() + 1));
        let error = confirm(Unreadable, DEADLINE, clock, &id()).unwrap_err();
        assert_eq!(error.code, 125);
        assert_eq!(rests.get(), 0);
    }

    /// Between two looks the loop rests once.
    #[test]
    fn the_loop_rests_between_looks() {
        let mut helper = Scripted::ending_after(3, Some(0));
        let mut rests = 0;
        let clock = (|| Duration::ZERO, || rests += 1);
        assert_eq!(confirm(&mut helper, DEADLINE, clock, &id()).unwrap(), 0);
        assert_eq!(rests, 3);
    }

    /// #470: start-up has twenty seconds of its own, before the client's ten-second
    /// `kill_ms` runs. A helper that is up only as the twenty end, and answers only as
    /// its own ten do, still confirms the kill. The test moves the clock, and the helper
    /// ends only when the clock lets it, so no machine is too slow (#1260).
    #[test]
    fn a_helper_that_starts_late_still_has_all_of_its_own_ten_seconds() {
        let last = Duration::from_secs(20 + 10) - Duration::from_nanos(1);
        let mut readings = [0, 10, 20]
            .map(Duration::from_secs)
            .into_iter()
            .chain([last]);
        let mut helper = Scripted::ending_after(4, Some(0));
        let clock = (|| readings.next().unwrap(), || ());
        assert_eq!(confirm(&mut helper, DEADLINE, clock, &id()).unwrap(), 0);
        assert!(!helper.stopped);
    }

    #[test]
    fn a_helper_still_running_at_thirty_seconds_is_stopped_and_reaped() {
        let mut helper = Scripted::default();
        let mut readings = [Duration::from_secs(30)].into_iter();
        let clock = (
            || {
                readings
                    .next()
                    .expect("stopped at the first reading of thirty")
            },
            || (),
        );
        let error = confirm(&mut helper, DEADLINE, clock, &id()).unwrap_err();
        assert_eq!(error.code, 125);
        assert_eq!(
            error.message,
            format!("termination of session {id} was not confirmed", id = id())
        );
        assert!(helper.stopped);
        assert_eq!(helper.looks, 1);
    }

    /// A Windows status is all 32 bits of an unsigned code; it passes on unchanged.
    #[test]
    fn a_status_keeps_all_of_its_bits() {
        assert_eq!(code_of(Some(-1)), u32::MAX);
    }
}
