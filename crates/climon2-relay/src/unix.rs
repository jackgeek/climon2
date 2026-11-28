//! The relay on macOS and Linux: its start, its screen and how it stops.
use crate::{
    Error, authority,
    dashboard::{self, Act, Change, Context, Invite, Over},
    desk::Desk,
    host::{Ending, Event, Host},
    keys::{self, Key},
    links, screen, start,
};
use climon2_core::{cli::UsageError, pairing::HubMonitor, relay::RelayArgs};
use climon2_link::PublicKey;
use climon2_platform::{clock, home, logging::LogFile};
use std::{ffi::OsString, io, net::SocketAddr, path::Path};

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
/// it.
fn serve(startup: start::Startup) -> io::Result<Ending> {
    let serving = startup.serve();
    let (mut host, size) = Host::enter()?;
    let mut relay = Relay {
        address: serving.address,
        desk: Desk::new(serving.links.invitations().clone()),
        links: &serving.links,
        over: Over::Nothing,
    };
    let mut shown = relay.view();
    let mut screen = screen::Screen::drawn(size, &shown)?;
    until_ending(|| step(&mut host, &mut screen, &mut relay, &mut shown))
}

/// What the screen is drawn from, and what its keys act on.
struct Relay<'a> {
    address: SocketAddr,
    desk: Desk,
    links: &'a dyn Control,
    /// The box open over the panes, besides the pair box.
    over: Over,
}

/// What the relay's user does to its links, and what they show.
trait Control {
    fn shown(&self) -> authority::Shown;
    fn remembered(&self) -> Vec<HubMonitor>;
    fn cut(&self);
    fn accept(&self);
    fn forget(&self, hub: &PublicKey);
    fn minted(&self);
    fn note(&self, line: &str);
}

impl Control for links::Links {
    fn shown(&self) -> authority::Shown {
        links::Links::shown(self)
    }

    fn remembered(&self) -> Vec<HubMonitor> {
        links::Links::remembered(self)
    }

    fn cut(&self) {
        links::Links::cut(self);
    }

    fn accept(&self) {
        links::Links::accept(self);
    }

    fn forget(&self, hub: &PublicKey) {
        links::Links::forget(self, hub);
    }

    fn minted(&self) {
        links::Links::minted(self);
    }

    fn note(&self, line: &str) {
        links::Links::note(self, line);
    }
}

impl Relay<'_> {
    /// What the screen shows now, once how the invitation ended, if it
    /// just did, is an event line.
    fn view(&mut self) -> screen::View {
        self.tell_ending();
        screen::View {
            address: self.address,
            invitation: self.desk.shown(links::now()),
            links: self.links.shown(),
            remembered: self.links.remembered(),
            over: self.over.clone(),
            wall: clock::wall().as_secs(),
        }
    }
}

/// Takes `step` until one ends the relay.
fn until_ending(mut step: impl FnMut() -> io::Result<Option<Ending>>) -> io::Result<Ending> {
    loop {
        if let Some(ending) = step()? {
            return Ok(ending);
        }
    }
}

/// Acts on the terminal's next event, then draws the screen again if what
/// it shows has changed.
fn step(
    host: &mut Host,
    screen: &mut screen::Screen,
    relay: &mut Relay,
    shown: &mut screen::View,
) -> io::Result<Option<Ending>> {
    let event = host.next()?;
    let ending = act(event, screen, relay, shown)?;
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
        Event::Input(input) => Ok(pressed(keys::action(input), relay)),
        Event::Idle => Ok(None),
    }
}

/// What a key does on the dashboard, as [`dashboard::press`] decides it
/// from the box open and what the screen shows: the links ignore a cut or
/// an accept in a state that does not offer it. Stop ends the relay.
fn pressed(key: Option<Key>, relay: &mut Relay) -> Option<Ending> {
    let view = relay.view();
    let context = Context {
        pairing: view.invitation.is_some(),
        linked: matches!(view.links.state, authority::State::Linked(..)),
        remembered: &view.remembered,
    };
    let (over, act) = dashboard::press(&relay.over, key?, &context);
    relay.over = over;
    relay.act(act)
}

impl Relay<'_> {
    /// Records how the invitation ended unused, once, as an event line
    /// (RT10).
    fn tell_ending(&mut self) {
        if let Some(ending) = self.desk.ending(links::now()) {
            self.links.note(ending);
        }
    }

    /// Does what `act` asks of the relay, and stops it if it asks that.
    fn act(&mut self, act: Act) -> Option<Ending> {
        match act {
            Act::Invitation(invite) => self.invite(invite),
            Act::Links(change) => self.change(change),
            Act::Stop => return Some(Ending::Stopped),
            Act::Nothing => {}
        }
        None
    }

    /// Mints an invitation, which no attempt has failed yet, or cancels it.
    fn invite(&mut self, invite: Invite) {
        if invite == Invite::Cancel {
            return self.desk.cancel();
        }
        self.desk.mint(links::now());
        self.links.minted();
    }

    /// Cuts the link, accepts links or forgets a hub monitor.
    fn change(&self, change: Change) {
        match change {
            Change::Cut => self.links.cut(),
            Change::Accept => self.links.accept(),
            Change::Forget(hub) => self.links.forget(&hub),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::authority::{Linked, Sessions, State};
    use climon2_core::pairing::PublicKey as StoredKey;
    use climon2_link::{Introduction, Invitations};
    use std::{cell::RefCell, net::Ipv4Addr};

    /// Links that record what was asked of them, linked or listening.
    #[derive(Default)]
    struct Asked {
        linked: bool,
        asked: RefCell<Vec<String>>,
    }

    impl Asked {
        fn ask(&self, what: &str) {
            self.asked.borrow_mut().push(what.to_owned());
        }

        fn asked(&self) -> Vec<String> {
            self.asked.borrow().clone()
        }
    }

    impl Control for Asked {
        fn shown(&self) -> authority::Shown {
            let linked = Linked {
                name: "laptop".into(),
                fingerprint: String::new(),
                address: SocketAddr::from((Ipv4Addr::LOCALHOST, 9)),
                since: 0,
                release: "0.0.97".into(),
            };
            let states = [State::Listening, State::Linked(linked, Sessions::default())];
            authority::Shown {
                state: states[usize::from(self.linked)].clone(),
                events: vec!["held".into()],
                failed: None,
            }
        }

        fn remembered(&self) -> Vec<HubMonitor> {
            vec![HubMonitor {
                public_key: StoredKey::new([5; 32]),
                name: "desk".into(),
                paired_at: 0,
                last_linked_at: None,
            }]
        }

        fn cut(&self) {
            self.ask("cut");
        }

        fn accept(&self) {
            self.ask("accept");
        }

        fn forget(&self, hub: &PublicKey) {
            self.ask(&format!("forget {}", hub.fingerprint()));
        }

        fn minted(&self) {
            self.ask("minted");
        }

        fn note(&self, line: &str) {
            self.ask(line);
        }
    }

    fn relay(links: &Asked) -> Relay<'_> {
        let introduction = Introduction::new([7; 32], "buildbox").unwrap();
        Relay {
            address: SocketAddr::from((Ipv4Addr::LOCALHOST, 7222)),
            desk: Desk::new(Invitations::new(introduction)),
            links,
            over: Over::Nothing,
        }
    }

    #[test]
    fn the_view_shows_the_address_the_links_and_who_is_remembered() {
        let links = Asked::default();
        let mut relay = relay(&links);
        relay.over = Over::Forget { chosen: 0 };
        let view = relay.view();
        assert_eq!(view.address, relay.address);
        assert_eq!(view.invitation, None);
        assert_eq!(view.links, links.shown());
        assert_eq!(view.remembered, links.remembered());
        assert_eq!(view.over, Over::Forget { chosen: 0 });
        assert!(view.wall > 1_700_000_000, "the wall clock: {}", view.wall);
    }

    /// RLY-05, PAIR-02: the pair key mints, which clears the latest failed
    /// attempt; in the pair box Escape cancels and the cut key does
    /// nothing; with nobody linked the stop key stops at once.
    #[test]
    fn rly_05_the_pair_key_mints_escape_cancels_and_stop_stops() {
        let links = Asked::default();
        let mut relay = relay(&links);
        assert_eq!(pressed(None, &mut relay), None);
        assert_eq!(relay.view().invitation, None);
        assert_eq!(pressed(Some(Key::Pair), &mut relay), None);
        assert!(relay.view().invitation.is_some());
        assert_eq!(links.asked(), ["minted"]);
        assert_eq!(pressed(Some(Key::Cut), &mut relay), None, "the box is open");
        assert_eq!(pressed(Some(Key::Escape), &mut relay), None);
        assert_eq!(relay.view().invitation, None);
        assert_eq!(links.asked(), ["minted", "invitation cancelled"]);
        assert_eq!(pressed(Some(Key::Stop), &mut relay), Some(Ending::Stopped));
        assert_eq!(links.asked(), ["minted", "invitation cancelled"]);
    }

    /// RT10: how an invitation ended unused is told as an event line, once,
    /// when the screen is next drawn.
    #[test]
    fn an_invitation_that_ended_is_noted_once() {
        let links = Asked::default();
        let mut relay = relay(&links);
        relay.tell_ending();
        assert!(links.asked().is_empty());
        pressed(Some(Key::Pair), &mut relay);
        relay.tell_ending();
        pressed(Some(Key::Escape), &mut relay);
        relay.tell_ending();
        relay.tell_ending();
        assert_eq!(links.asked(), ["minted", "invitation cancelled"]);
    }

    /// AUTH-03, STO-03: the cut and accept keys act on the links, and the
    /// forget box forgets the hub monitor chosen once the user is sure.
    #[test]
    fn the_cut_accept_and_forget_keys_act_on_the_links() {
        let links = Asked::default();
        let mut relay = relay(&links);
        for key in [Key::Cut, Key::Accept, Key::Forget, Key::Enter, Key::Left] {
            assert_eq!(pressed(Some(key), &mut relay), None, "{key:?}");
        }
        assert_eq!(links.asked(), ["cut", "accept"]);
        assert_eq!(pressed(Some(Key::Enter), &mut relay), None);
        let desk = PublicKey::from_bytes([5; 32]).fingerprint();
        assert_eq!(links.asked(), ["cut", "accept", &format!("forget {desk}")]);
        assert_eq!(relay.over, Over::Nothing);
    }

    /// RLY-05 (RT13): while a hub monitor is linked the stop key asks,
    /// defaulting to Cancel, and stops only with Stop chosen.
    #[test]
    fn rly_05_while_linked_stop_asks_first() {
        let links = Asked {
            linked: true,
            ..Asked::default()
        };
        let mut relay = relay(&links);
        assert_eq!(pressed(Some(Key::Stop), &mut relay), None);
        assert_eq!(relay.over, Over::Stop { stop: false });
        assert_eq!(pressed(Some(Key::Enter), &mut relay), None);
        assert_eq!(relay.over, Over::Nothing);
        for key in [Key::Stop, Key::Right] {
            assert_eq!(pressed(Some(key), &mut relay), None);
        }
        assert_eq!(pressed(Some(Key::Enter), &mut relay), Some(Ending::Stopped));
    }
}
