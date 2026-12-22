//! The relay's upgrade restart (#509, #551; resolution #194, items 15-19).
//! A relay runs the version that was current when it started. When
//! `current` names another, the relay restarts into it at once, even with a
//! hub monitor linked, unless an invitation is live: then it waits until
//! none is, at most 5 minutes. The watch on `current` is shared code
//! (`climon2_platform::upgrade`), and the restart itself is the hand-over
//! seam's (`climon2_platform::handover`): on macOS and Linux the new
//! version's relay replaces this process; on Windows this relay starts it,
//! waits for it and exits with its status. What holds a restart back, and
//! what the relay closes first, are the relay's.

use crate::{host::Ending, start};
use climon2_platform::handover::Handover;
use std::{io, process::Command, time::Duration};

pub(crate) use climon2_platform::upgrade::{Coming as Shown, Restart, Watch as Upgrade};

/// The longest a live invitation holds a restart back.
pub(crate) const WAIT: Duration = Duration::from_secs(300);

/// Restarts the relay into the version `restart` names, in the same
/// terminal (#509, #551; resolution #194, items 16-19): every link closes
/// as "restarting for an upgrade" and every client is left, `release` gives
/// the terminal back to the shell, and the launcher runs the new version's
/// relay in this one's place, started with the same arguments and handed
/// the listener and the home's lock ([`Handover::restart`]).
/// A termination signal or console event that came meanwhile stops the
/// relay instead, with its ending. Returns otherwise only when the restart
/// fails; nothing falls back to this version.
pub(crate) fn restarted(
    serving: start::Serving,
    release: impl FnOnce() -> Option<Ending>,
    restart: Restart,
) -> io::Result<Ending> {
    let Restart { into, launcher } = restart;
    tracing::info!(%into, "relay restarting for an upgrade");
    let mut command = Command::new(launcher);
    command.arg("relay").args(serving.arguments.arguments());
    let handover = serving
        .restart()
        .map(|(listeners, lock)| Handover::new(listeners, lock));
    if let Some(ending) = release() {
        tracing::info!(
            status = ending.status(),
            "relay stopped during its upgrade restart"
        );
        return Ok(ending);
    }
    eprintln!("climon2: relay restarting into climon2 {into} for an upgrade");
    // On macOS and Linux the new relay raises the user's own limit, not
    // this one's (#1256): the restart puts it back first.
    let error = match handover {
        Ok(handover) => handover.restart(command),
        Err(error) => error,
    };
    Err(io::Error::new(
        error.kind(),
        format!("cannot restart the relay into climon2 {into}: {error}"),
    ))
}
