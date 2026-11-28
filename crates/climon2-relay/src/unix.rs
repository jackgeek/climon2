//! The relay on macOS and Linux: its start, its screen, how it stops, and
//! how it restarts for an upgrade.
use crate::{
    Error,
    current::Current,
    desk::{self, Desk},
    host::{Ending, Event, Host},
    keys::{self, Key},
    links, screen, start,
    upgrade::{Restart, Upgrade},
};
use climon2_core::{cli::UsageError, relay::RelayArgs};
use climon2_platform::{clock, home, logging::LogFile};
use std::{
    ffi::OsString, io, net::SocketAddr, os::unix::process::CommandExt, path::Path, process::Command,
};

/// Runs a relay until it is stopped. Arguments exclude argv[0]: the CLI
/// passes on what `c2 relay` was given. Returns the exit status of a clean
/// stop: 0 from the menu, 128 + signal for a termination signal, 129 for a
/// terminal that closed. A usage error fails with 2, before the climon2 home
/// is touched; any other failure with the climon2 error code, naming the
/// relay's log.
pub fn run(arguments: impl IntoIterator<Item = OsString>) -> Result<u32, Error> {
    let arguments = RelayArgs::parse(arguments).map_err(usage)?;
    let home = home::canonical()?;
    logged(&LogFile::relay(&home)?, || relay(arguments, &home))
}

fn usage(error: UsageError) -> Error {
    Error::new(error.exit_code(), error)
}

/// Runs `work` with `log` as the subscriber of every thread, with the
/// `CLIMON2_LOG` filter: what each link's thread records reaches the log
/// too (#504). A failure names the log.
fn logged(log: &LogFile, work: impl FnOnce() -> io::Result<u32>) -> Result<u32, Error> {
    let failed = |error: io::Error| Error::from(error).logged(log.path());
    let filter = std::env::var("CLIMON2_LOG").ok();
    let dispatch = log.dispatch(filter.as_deref()).map_err(failed)?;
    // One relay runs in a process, so nothing else has set it.
    let _ = tracing::dispatcher::set_global_default(dispatch.clone());
    tracing::dispatcher::with_default(&dispatch, work).map_err(failed)
}

/// Starts, serves until an ending, and records how the run went: the
/// terminal may be gone, so a failure is logged as well as returned for main
/// to print.
fn relay(arguments: RelayArgs, home: &Path) -> io::Result<u32> {
    let served = start::Startup::read(arguments, home).and_then(|startup| {
        tracing::info!(
            version = env!("CARGO_PKG_VERSION"),
            listen = %startup.address(),
            "relay started"
        );
        serve(startup)
    });
    let status = served
        .inspect_err(|error| tracing::error!(%error, "relay failed"))?
        .status();
    tracing::info!(status, "relay stopped");
    Ok(status)
}

/// Owns the terminal until an ending, accepting connections meanwhile. The
/// terminal is released when this returns, before any diagnostic is
/// printed, and the listener and the home's lock go with the relay after
/// it. A restart for an upgrade returns only if it fails.
fn serve(startup: start::Startup) -> io::Result<Ending> {
    let serving = startup.serve();
    let (mut host, size) = Host::enter()?;
    let mut relay = Relay {
        address: serving.address,
        desk: Desk::new(serving.links.invitations().clone()),
        current: serving.links.current().clone(),
        refused: serving.links.refused().clone(),
        upgrade: Upgrade::watching(serving.executables.as_ref()),
    };
    let mut shown = relay.view();
    let mut screen = screen::Screen::drawn(size, &shown)?;
    let outcome = until_ending(|| step(&mut host, &mut screen, &mut relay, &mut shown))?;
    ended(outcome, serving, || drop((host, screen)))
}

/// What a run that came to `outcome` returns: its ending, or the error of a
/// restart that failed; a restart that succeeds never returns. `release`
/// gives the terminal back before the restart.
fn ended(outcome: Outcome, serving: start::Serving, release: impl FnOnce()) -> io::Result<Ending> {
    match outcome {
        Outcome::Ended(ending) => Ok(ending),
        Outcome::Restart(restart) => Err(restarted(serving, release, restart)),
    }
}

/// How a relay's run ends: with an ending, or with a restart for an
/// upgrade.
#[derive(Debug, PartialEq, Eq)]
enum Outcome {
    Ended(Ending),
    Restart(Restart),
}

/// Restarts the relay into the version `restart` names, in the same
/// terminal (#509; resolution #194, items 16-19): every link closes as
/// "restarting for an upgrade" and every client is left, `release` gives
/// the terminal back to the shell, and the launcher replaces this process
/// with the new version's relay, started with the same arguments and handed
/// the listener and the home's lock. Returns only when that fails; nothing
/// falls back to this version.
fn restarted(serving: start::Serving, release: impl FnOnce(), restart: Restart) -> io::Error {
    let Restart { into, launcher } = restart;
    tracing::info!(%into, "relay restarting for an upgrade");
    let mut command = Command::new(launcher);
    command.arg("relay").args(serving.arguments.arguments());
    let handed = serving
        .restart()
        .and_then(|handover| handover.pass(&mut command));
    release();
    eprintln!("climon2: relay restarting into climon2 {into} for an upgrade");
    let error = handed.err().unwrap_or_else(|| command.exec());
    io::Error::new(
        error.kind(),
        format!("cannot restart the relay into climon2 {into}: {error}"),
    )
}

/// What the screen is drawn from, and what decides when the relay
/// restarts.
struct Relay {
    address: SocketAddr,
    desk: Desk,
    current: Current,
    refused: links::Refused,
    upgrade: Upgrade,
}

impl Relay {
    fn view(&self) -> screen::View {
        screen::View {
            address: self.address,
            invitation: self.desk.shown(links::now()),
            link: self.current.shown(),
            incompatible: self.refused.latest(),
            upgrade: self.upgrade.shown(),
        }
    }

    /// The restart for an upgrade, once it is due: it waits while the
    /// invitation is live.
    fn due(&mut self) -> Option<Restart> {
        let live = matches!(self.desk.shown(links::now()), desk::Shown::Live { .. });
        self.upgrade.due(clock::monotonic(), live)
    }
}

/// Takes `step` until one ends the relay.
fn until_ending(mut step: impl FnMut() -> io::Result<Option<Outcome>>) -> io::Result<Outcome> {
    loop {
        if let Some(outcome) = step()? {
            return Ok(outcome);
        }
    }
}

/// Acts on the terminal's next event, and restarts once an upgrade is due
/// otherwise, then draws the screen again if what it shows has changed.
fn step(
    host: &mut Host,
    screen: &mut screen::Screen,
    relay: &mut Relay,
    shown: &mut screen::View,
) -> io::Result<Option<Outcome>> {
    let event = host.next()?;
    let ended = act(event, screen, relay, shown)?.map(Outcome::Ended);
    let ending = ended.or_else(|| relay.due().map(Outcome::Restart));
    let view = relay.view();
    if view != *shown {
        screen.draw(&view)?;
        *shown = view;
    }
    Ok(ending)
}

/// An ending ends the relay, a resize draws the screen again, the pair key
/// mints an invitation and the stop key stops.
fn act(
    event: Event<'_>,
    screen: &mut screen::Screen,
    relay: &mut Relay,
    shown: &screen::View,
) -> io::Result<Option<Ending>> {
    match event {
        Event::End(ending) => Ok(Some(ending)),
        Event::Resize(size) => screen.redraw(size, shown).map(|()| None),
        Event::Input(input) => Ok(pressed(keys::action(input), relay)),
        Event::Idle => Ok(None),
    }
}

/// What an action key does.
fn pressed(key: Option<Key>, relay: &mut Relay) -> Option<Ending> {
    match key {
        Some(Key::Stop) => Some(Ending::Stopped),
        Some(Key::Pair) => {
            relay.desk.mint(links::now());
            None
        }
        None => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::desk::Shown;
    use climon2_link::{Introduction, Invitations};
    use std::net::Ipv4Addr;

    fn relay() -> Relay {
        let introduction = Introduction::new([7; 32], "buildbox").unwrap();
        Relay {
            address: SocketAddr::from((Ipv4Addr::LOCALHOST, 7222)),
            desk: Desk::new(Invitations::new(introduction)),
            current: Current::default(),
            refused: links::Refused::default(),
            upgrade: Upgrade::watching(None),
        }
    }

    #[test]
    fn the_view_shows_the_address_the_invitation_and_the_link() {
        let relay = relay();
        let view = relay.view();
        assert_eq!(view.address, relay.address);
        assert_eq!(view.invitation, Shown::Nothing);
        assert_eq!(view.link, crate::current::Shown::Nothing);
        let _seat = relay
            .current
            .linked(climon2_link::PublicKey::from_bytes([1; 32]), "laptop");
        assert_eq!(
            relay.view().link,
            crate::current::Shown::Linked("laptop".into())
        );
        assert_eq!(view.incompatible, None);
    }

    #[test]
    fn the_pair_key_mints_and_the_stop_key_stops() {
        let mut relay = relay();
        assert_eq!(pressed(None, &mut relay), None);
        assert_eq!(relay.view().invitation, Shown::Nothing);
        assert_eq!(pressed(Some(Key::Pair), &mut relay), None);
        assert!(matches!(relay.view().invitation, Shown::Live { .. }));
        assert_eq!(pressed(Some(Key::Stop), &mut relay), Some(Ending::Stopped));
    }

    /// An installation whose `current` names `version`.
    fn installed(version: &str) -> (tempfile::TempDir, climon2_core::layout::ExecutableHome) {
        let folder = tempfile::tempdir().unwrap();
        let home =
            climon2_core::layout::ExecutableHome::new(&folder.path().canonicalize().unwrap())
                .unwrap();
        std::fs::write(home.current(), format!("{version}\n")).unwrap();
        (folder, home)
    }

    /// REV-08 (X17): the relay restarts once `current` names a new
    /// version, through the installation's launcher; while an invitation is
    /// live it waits, and the screen says what it waits to restart into.
    #[test]
    fn rev_08_a_new_current_version_restarts_the_relay_unless_an_invitation_is_live() {
        let (_folder, home) = installed("1.0.0");
        let mut relay = Relay {
            upgrade: Upgrade::watching(Some(&home)),
            ..relay()
        };
        assert_eq!(relay.due(), None);
        std::fs::write(home.current(), "1.1.0\n").unwrap();
        assert_eq!(pressed(Some(Key::Pair), &mut relay), None);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while relay.view().upgrade.is_none() {
            assert_eq!(relay.due(), None, "a live invitation holds the restart");
            assert!(std::time::Instant::now() < deadline, "never noticed");
        }
        let waiting = relay.view().upgrade.unwrap();
        assert_eq!((waiting.into.as_str(), waiting.waiting), ("1.1.0", true));

        relay.desk = Desk::new(Invitations::new(
            Introduction::new([7; 32], "buildbox").unwrap(),
        ));
        let restart = relay.due().expect("no invitation is live");
        assert_eq!(restart.into.as_str(), "1.1.0");
        assert_eq!(restart.launcher, home.launcher());
        assert!(!relay.view().upgrade.unwrap().waiting);
    }

    /// REV-08 (X19): a restart whose launcher cannot run fails with that
    /// error, once the links are closed and the terminal is given back;
    /// nothing falls back to the version that was running.
    #[test]
    fn rev_08_a_restart_that_cannot_run_the_launcher_fails_with_its_error() {
        let climon2_home = tempfile::tempdir().unwrap();
        let arguments = RelayArgs {
            listen: Some(SocketAddr::from((Ipv4Addr::LOCALHOST, 0))),
        };
        let startup = start::Startup::in_home(arguments, climon2_home.path(), &[]).unwrap();
        let serving = startup.serve();
        let mut released = false;
        let restart = Restart {
            into: "0.0.97".parse().unwrap(),
            launcher: climon2_home.path().join("missing/c2"),
        };
        let error = ended(Outcome::Restart(restart), serving, || released = true).unwrap_err();
        assert!(released);
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
        assert!(
            error
                .to_string()
                .starts_with("cannot restart the relay into climon2 0.0.97: "),
            "{error}"
        );
    }

    /// An ending is returned as it is, with the terminal left to the
    /// caller.
    #[test]
    fn a_run_that_ends_returns_its_ending() {
        let climon2_home = tempfile::tempdir().unwrap();
        let arguments = RelayArgs {
            listen: Some(SocketAddr::from((Ipv4Addr::LOCALHOST, 0))),
        };
        let startup = start::Startup::in_home(arguments, climon2_home.path(), &[]).unwrap();
        let ending = ended(Outcome::Ended(Ending::Signal(15)), startup.serve(), || {
            panic!("nothing restarts")
        });
        assert_eq!(ending.unwrap(), Ending::Signal(15));
    }
}
