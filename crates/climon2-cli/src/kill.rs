//! `c2 kill`: the target daemon owns shutdown; this only dispatches and waits.
use crate::{Error, client, list};
use climon2_core::{SessionId, selector::Selector, startup_envelope::StartupEnvelope};
use climon2_platform::daemon;
use std::{
    process::{Child, ExitStatus, Stdio},
    time::{Duration, Instant},
};

/// The client's start-up, up to submitting its Kill: launch, library load and
/// instance creation, which a cold first launch under a virus scan slows (#470).
const STARTUP: Duration = Duration::from_secs(20);
/// The client's own `kill_ms`, which bounds everything from submitting the Kill.
const KILL: Duration = Duration::from_secs(10);
/// One monotonic backstop from selection to confirmation (plan 1.7): the CLI
/// cannot see when its client is up, so it allows both bounds in a row.
const DEADLINE: Duration = STARTUP.saturating_add(KILL);
const POLL: Duration = Duration::from_millis(10);

pub fn run(home: &std::path::Path, selector: &Selector) -> Result<u32, Error> {
    let started = Instant::now();
    let sessions = list::discover_live(home)?;
    let session = client::select(&sessions, selector)?;
    let child = start(home, session)?;
    let limit = daemon::cli_kill(DEADLINE);
    let id = &session.metadata.session_id;
    confirm(child, limit, || started.elapsed(), id)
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

/// The helper's status, if it ends before `waited`, the time since the selection, reaches
/// `limit`. Only the helper this CLI spawned is ever stopped; an accepted shutdown continues.
fn confirm(
    mut child: Child,
    limit: Duration,
    mut waited: impl FnMut() -> Duration,
    id: &SessionId,
) -> Result<u32, Error> {
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(code(status));
        }
        if waited() >= limit {
            let _ = child.kill();
            let _ = child.wait();
            return Err(Error::new(
                125,
                format!("termination of session {id} was not confirmed"),
            ));
        }
        std::thread::sleep(POLL);
    }
}

/// The helper already reported its own failure; a signalled helper confirmed nothing.
fn code(status: ExitStatus) -> u32 {
    status.code().map_or(125, |code| code as u32)
}

// `confirm` reached through `c2 kill` races the helper's own deadline: the helper
// usually reports first, so its deadline branch ran only in some runs and its
// coverage, and so its CRAP score, changed from run to run. These drive it directly.
#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::{io::Write, process::Command};

    fn id() -> SessionId {
        SessionId::from_bytes([0x11; 16])
    }

    fn shell(script: &str) -> Child {
        Command::new("/bin/sh")
            .args(["-c", script])
            .spawn()
            .unwrap()
    }

    /// `confirm` with the product's limit, on a clock that stands still at 0.
    fn confirmed(child: Child) -> u32 {
        confirm(child, DEADLINE, || Duration::ZERO, &id()).unwrap()
    }

    #[test]
    fn a_helper_that_exits_gives_its_status() {
        assert_eq!(confirmed(shell("exit 3")), 3);
    }

    #[test]
    fn a_signalled_helper_confirmed_nothing() {
        assert_eq!(confirmed(shell("kill -9 $$")), 125);
    }

    /// #470: start-up has twenty seconds of its own, before the client's ten-second
    /// `kill_ms` runs. A helper that is up only as the twenty end, and answers only as
    /// its own ten do, still confirms the kill. The test moves the clock, and the helper
    /// ends only when the clock lets it, so no machine is too slow (#1260).
    #[test]
    fn a_helper_that_starts_late_still_has_all_of_its_own_ten_seconds() {
        let mut helper = Command::new("/bin/sh")
            .args(["-c", "read -r answer"])
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        let mut answer = helper.stdin.take();
        let last = Duration::from_secs(20 + 10) - Duration::from_nanos(1);
        let mut readings = [0, 10, 20].map(Duration::from_secs).into_iter();
        let clock = || {
            readings.next().unwrap_or_else(|| {
                if let Some(mut answer) = answer.take() {
                    answer.write_all(b"confirmed\n").unwrap();
                }
                last
            })
        };
        assert_eq!(confirm(helper, DEADLINE, clock, &id()).unwrap(), 0);
    }

    #[test]
    fn a_helper_still_running_at_thirty_seconds_is_stopped_and_reaped() {
        let child = shell("exec sleep 600");
        let pid = child.id() as libc::pid_t;
        let mut readings = [Duration::from_secs(30)].into_iter();
        let clock = || {
            readings
                .next()
                .expect("stopped at the first reading of thirty")
        };
        let error = confirm(child, DEADLINE, clock, &id()).unwrap_err();
        assert_eq!(error.code, 125);
        assert_eq!(
            error.message,
            format!("termination of session {} was not confirmed", id())
        );
        // Reaped: no process, not even a zombie, has its pid any more.
        assert_eq!(unsafe { libc::kill(pid, 0) }, -1);
    }
}
