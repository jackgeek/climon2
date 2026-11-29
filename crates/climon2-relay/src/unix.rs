//! The relay on macOS and Linux: its start, its screen, how it stops, and
//! how it restarts for an upgrade.
use crate::{
    Error, authority,
    desk::{self, Desk},
    forget::{self, Chosen, Forget},
    host::{Ending, Event, Host},
    keys::{self, Key},
    links, screen, start,
    upgrade::{Restart, Upgrade},
};
use climon2_core::{cli::UsageError, pairing::HubMonitor, relay::RelayArgs};
use climon2_link::PublicKey;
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
/// it. A restart for an upgrade returns only if it fails, or if a
/// termination signal came while it closed the links.
fn serve(startup: start::Startup) -> io::Result<Ending> {
    let serving = startup.serve();
    let (mut host, size) = Host::enter()?;
    let mut relay = Relay {
        address: serving.address,
        desk: Desk::new(serving.links.invitations().clone()),
        links: &serving.links,
        upgrade: Upgrade::watching(serving.executables.as_ref()),
        forgetting: None,
    };
    let mut shown = relay.view();
    let mut screen = screen::Screen::drawn(size, &shown)?;
    let outcome = until_ending(|| step(&mut host, &mut screen, &mut relay, &mut shown))?;
    drop(screen);
    ended(outcome, serving, || host.release())
}

/// How a relay's run ends: with an ending, or with a restart for an
/// upgrade.
#[derive(Debug, PartialEq, Eq)]
enum Outcome {
    Ended(Ending),
    Restart(Restart),
}

/// What a run that came to `outcome` returns: its ending, or how a restart
/// ended when it did not replace the relay. `release` gives the terminal
/// back before the restart, and says whether a termination signal came.
fn ended(
    outcome: Outcome,
    serving: start::Serving,
    release: impl FnOnce() -> Option<Ending>,
) -> io::Result<Ending> {
    match outcome {
        Outcome::Ended(ending) => Ok(ending),
        Outcome::Restart(restart) => restarted(serving, release, restart),
    }
}

/// Restarts the relay into the version `restart` names, in the same
/// terminal (#509; resolution #194, items 16-19): every link closes as
/// "restarting for an upgrade" and every client is left, `release` gives
/// the terminal back to the shell, and the launcher replaces this process
/// with the new version's relay, started with the same arguments and handed
/// the listener and the home's lock. A termination signal that came
/// meanwhile stops the relay instead, with that signal's ending. Returns
/// otherwise only when the restart fails; nothing falls back to this
/// version.
fn restarted(
    serving: start::Serving,
    release: impl FnOnce() -> Option<Ending>,
    restart: Restart,
) -> io::Result<Ending> {
    let Restart { into, launcher } = restart;
    tracing::info!(%into, "relay restarting for an upgrade");
    let mut command = Command::new(launcher);
    command.arg("relay").args(serving.arguments.arguments());
    let handover = serving.restart();
    if let Some(ending) = release() {
        tracing::info!(
            status = ending.status(),
            "relay stopped during its upgrade restart"
        );
        return Ok(ending);
    }
    let handed = handover.and_then(|handover| handover.pass(&mut command));
    eprintln!("climon2: relay restarting into climon2 {into} for an upgrade");
    Err(exec(command, handed, &into))
}

/// The error of a restart into `into` whose hand-over went as `handed`:
/// its own, or that of running `command` in this process's place.
fn exec(
    mut command: Command,
    handed: io::Result<()>,
    into: &climon2_core::VersionName,
) -> io::Error {
    let error = handed.err().unwrap_or_else(|| command.exec());
    io::Error::new(
        error.kind(),
        format!("cannot restart the relay into climon2 {into}: {error}"),
    )
}

/// What the screen is drawn from, what its keys act on, and what decides
/// when the relay restarts.
struct Relay<'a> {
    address: SocketAddr,
    desk: Desk,
    links: &'a dyn Control,
    upgrade: Upgrade,
    /// The forget box, while it is open.
    forgetting: Option<Forget>,
}

/// What the relay's user does to its links, and what they show.
trait Control {
    fn shown(&self) -> authority::Shown;
    fn cut(&self);
    fn accept(&self);
    fn hub_monitors(&self) -> Vec<HubMonitor>;
    fn forget(&self, key: &PublicKey);
}

impl Control for links::Links {
    fn shown(&self) -> authority::Shown {
        links::Links::shown(self)
    }

    fn cut(&self) {
        links::Links::cut(self);
    }

    fn accept(&self) {
        links::Links::accept(self);
    }

    fn hub_monitors(&self) -> Vec<HubMonitor> {
        links::Links::hub_monitors(self)
    }

    fn forget(&self, key: &PublicKey) {
        links::Links::forget(self, key);
    }
}

impl Relay<'_> {
    fn view(&self) -> screen::View {
        screen::View {
            address: self.address,
            invitation: self.desk.shown(links::now()),
            links: self.links.shown(),
            upgrade: self.upgrade.shown(),
            forgetting: self.forgetting.as_ref().map(Forget::shown),
        }
    }

    /// One read of the terminal's input: a box key while the forget box is
    /// open, otherwise an action key.
    fn input(&mut self, input: &[u8]) -> Option<Ending> {
        let Some(forgetting) = self.forgetting.take() else {
            return pressed(keys::action(input), self);
        };
        self.forgetting = match forget::key(input) {
            Some(key) => self.chose(forgetting.press(key)),
            None => Some(forgetting),
        };
        None
    }

    /// What the forget box led to: it stays open, it closes, or it closes
    /// and the hub monitor chosen is forgotten.
    fn chose(&self, chosen: Chosen) -> Option<Forget> {
        match chosen {
            Chosen::Open(forgetting) => Some(forgetting),
            Chosen::Closed => None,
            Chosen::Forgotten(key) => {
                self.links.forget(&key);
                None
            }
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

/// An ending ends the relay, a resize draws the screen again, and an action
/// key acts.
fn act(
    event: Event<'_>,
    screen: &mut screen::Screen,
    relay: &mut Relay,
    shown: &screen::View,
) -> io::Result<Option<Ending>> {
    match event {
        Event::End(ending) => Ok(Some(ending)),
        Event::Resize(size) => screen.redraw(size, shown).map(|()| None),
        Event::Input(input) => Ok(relay.input(input)),
        Event::Idle => Ok(None),
    }
}

/// What an action key does: the pair key mints an invitation, the cut and
/// accept keys act on the links, which ignore them in a state that does
/// not offer them, and the stop key stops.
fn pressed(key: Option<Key>, relay: &mut Relay) -> Option<Ending> {
    match key? {
        Key::Stop => Some(Ending::Stopped),
        key => {
            relay.act(key);
            None
        }
    }
}

impl Relay<'_> {
    /// What a key other than stop does: pair, cut the link, accept links
    /// or open the forget box on the hub monitors remembered now.
    fn act(&mut self, key: Key) {
        match key {
            Key::Pair => self.desk.mint(links::now()),
            Key::Cut => self.links.cut(),
            Key::Forget => self.forgetting = Some(Forget::open(self.links.hub_monitors())),
            _ => self.links.accept(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{authority::State, desk::Shown};
    use climon2_link::{Introduction, Invitations};
    use std::{cell::RefCell, net::Ipv4Addr};

    /// Links that record what was asked of them.
    #[derive(Default)]
    struct Asked(RefCell<Vec<&'static str>>);

    impl Control for Asked {
        fn shown(&self) -> authority::Shown {
            authority::Shown {
                state: State::OnHold,
                events: vec!["held".into()],
            }
        }

        fn cut(&self) {
            self.0.borrow_mut().push("cut");
        }

        fn accept(&self) {
            self.0.borrow_mut().push("accept");
        }

        fn hub_monitors(&self) -> Vec<HubMonitor> {
            vec![HubMonitor {
                public_key: climon2_core::pairing::PublicKey::new([5; 32]),
                name: "laptop".into(),
                paired_at: 1,
                last_linked_at: None,
            }]
        }

        fn forget(&self, key: &PublicKey) {
            assert_eq!(*key, PublicKey::from_bytes([5; 32]));
            self.0.borrow_mut().push("forget");
        }
    }

    fn relay(links: &Asked) -> Relay<'_> {
        let introduction = Introduction::new([7; 32], "buildbox").unwrap();
        Relay {
            address: SocketAddr::from((Ipv4Addr::LOCALHOST, 7222)),
            desk: Desk::new(Invitations::new(introduction)),
            links,
            upgrade: Upgrade::watching(None),
            forgetting: None,
        }
    }

    #[test]
    fn the_view_shows_the_address_the_invitation_and_the_links() {
        let links = Asked::default();
        let relay = relay(&links);
        let view = relay.view();
        assert_eq!(view.address, relay.address);
        assert_eq!(view.invitation, Shown::Nothing);
        assert_eq!(view.links, links.shown());
    }

    #[test]
    fn the_pair_key_mints_and_the_stop_key_stops() {
        let links = Asked::default();
        let mut relay = relay(&links);
        assert_eq!(pressed(None, &mut relay), None);
        assert_eq!(relay.view().invitation, Shown::Nothing);
        assert_eq!(pressed(Some(Key::Pair), &mut relay), None);
        assert!(matches!(relay.view().invitation, Shown::Live { .. }));
        assert_eq!(pressed(Some(Key::Stop), &mut relay), Some(Ending::Stopped));
        assert!(links.0.borrow().is_empty());
    }

    /// AUTH-03: the cut and accept keys act on the links.
    #[test]
    fn the_cut_and_accept_keys_act_on_the_links() {
        let links = Asked::default();
        let mut relay = relay(&links);
        assert_eq!(pressed(Some(Key::Cut), &mut relay), None);
        assert_eq!(pressed(Some(Key::Accept), &mut relay), None);
        assert_eq!(*links.0.borrow(), ["cut", "accept"]);
        assert_eq!(relay.view().invitation, Shown::Nothing);
    }

    /// RT12 (STO-03): the forget key opens the box on the hub monitors
    /// remembered now; while it is open, input goes to it and no action
    /// key acts. Choosing and confirming forgets the hub monitor chosen
    /// and closes the box.
    #[test]
    fn the_forget_key_opens_the_box_that_forgets() {
        let links = Asked::default();
        let mut relay = relay(&links);
        assert_eq!(relay.view().forgetting, None);
        assert_eq!(relay.input(b"f"), None);
        let opened = relay.view().forgetting.expect("the box is open");
        assert_eq!(opened.highlighted, Some(0));
        assert_eq!(relay.input(b"s"), None, "stop does not act in the box");
        assert_eq!(relay.input(b"\r"), None);
        let asked = relay.view().forgetting.unwrap();
        assert!(asked.header[0].starts_with(" Forget laptop "), "{asked:?}");
        assert!(links.0.borrow().is_empty());
        assert_eq!(relay.input(b"y"), None);
        assert_eq!(*links.0.borrow(), ["forget"]);
        assert_eq!(relay.view().forgetting, None);
        assert_eq!(relay.input(b"s"), Some(Ending::Stopped));
    }

    /// Escape closes the box, forgetting nobody.
    #[test]
    fn escape_closes_the_forget_box() {
        let links = Asked::default();
        let mut relay = relay(&links);
        relay.input(b"f");
        relay.input(b"\x1b");
        assert_eq!(relay.view().forgetting, None);
        assert!(links.0.borrow().is_empty());
    }

    /// An installation whose `current` names `version`.
    fn installed(version: &str) -> (tempfile::TempDir, climon2_core::layout::ExecutableHome) {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().canonicalize().unwrap();
        let home = climon2_core::layout::ExecutableHome::new(&path).unwrap();
        std::fs::write(home.current(), format!("{version}\n")).unwrap();
        (folder, home)
    }

    /// REV-08 (X17): the relay restarts once `current` names a new
    /// version, through the installation's launcher; while an invitation is
    /// live it waits, and the screen says what it waits to restart into.
    #[test]
    fn rev_08_a_new_current_version_restarts_the_relay_unless_an_invitation_is_live() {
        let (_folder, home) = installed("1.0.0");
        let links = Asked::default();
        let mut relay = Relay {
            upgrade: Upgrade::watching(Some(&home)),
            ..relay(&links)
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

        let introduction = Introduction::new([7; 32], "buildbox").unwrap();
        relay.desk = Desk::new(Invitations::new(introduction));
        let restart = relay.due().expect("no invitation is live");
        assert_eq!(restart.into.as_str(), "1.1.0");
        assert_eq!(restart.launcher, home.launcher());
        assert!(!relay.view().upgrade.unwrap().waiting);
    }

    /// A relay's links serving from a fresh home, on any loopback port.
    fn serving(climon2_home: &tempfile::TempDir) -> start::Serving {
        let arguments = RelayArgs {
            listen: Some(SocketAddr::from((Ipv4Addr::LOCALHOST, 0))),
        };
        let startup = start::Startup::in_home(arguments, climon2_home.path(), &[]).unwrap();
        startup.serve()
    }

    fn restart(climon2_home: &tempfile::TempDir) -> Outcome {
        Outcome::Restart(Restart {
            into: "0.0.97".parse().unwrap(),
            launcher: climon2_home.path().join("missing/c2"),
        })
    }

    /// REV-08 (X19): a restart whose launcher cannot run fails with that
    /// error, once the links are closed and the terminal is given back;
    /// nothing falls back to the version that was running.
    #[test]
    fn rev_08_a_restart_that_cannot_run_the_launcher_fails_with_its_error() {
        let climon2_home = tempfile::tempdir().unwrap();
        let mut released = false;
        let release = || {
            released = true;
            None
        };
        let error = ended(restart(&climon2_home), serving(&climon2_home), release).unwrap_err();
        assert!(released);
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
        assert!(
            error
                .to_string()
                .starts_with("cannot restart the relay into climon2 0.0.97: "),
            "{error}"
        );
    }

    /// A termination signal that comes while the relay closes its links
    /// for a restart stops it with that signal's ending: it restarts into
    /// nothing, and its listener and its home's lock go with it.
    #[test]
    fn a_signal_during_a_restart_stops_the_relay_instead() {
        let climon2_home = tempfile::tempdir().unwrap();
        for signal in [15, 1] {
            let serving = serving(&climon2_home);
            let address = serving.address;
            let ending = ended(restart(&climon2_home), serving, || {
                Some(Ending::Signal(signal))
            });
            assert_eq!(ending.unwrap(), Ending::Signal(signal));
            assert!(
                std::net::TcpStream::connect(address).is_err(),
                "nothing listens"
            );
        }
        drop(serving(&climon2_home));
    }

    /// An ending is returned as it is, with the terminal left to the
    /// caller.
    #[test]
    fn a_run_that_ends_returns_its_ending() {
        let climon2_home = tempfile::tempdir().unwrap();
        let release = || panic!("nothing restarts");
        let ending = ended(
            Outcome::Ended(Ending::Signal(15)),
            serving(&climon2_home),
            release,
        );
        assert_eq!(ending.unwrap(), Ending::Signal(15));
    }
}
