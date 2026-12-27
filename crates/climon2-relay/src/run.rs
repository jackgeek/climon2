//! The relay's run on every platform: its start, its screen, how it stops
//! and how it restarts for an upgrade. The restart itself is the hand-over
//! seam's (`climon2_platform::handover`): on macOS and Linux the new
//! version's relay replaces this process; on Windows this relay starts it,
//! waits for it and exits with its status.
use crate::{
    Error, authority,
    dashboard::{self, Act, Change, Context, Invite, Over},
    desk::Desk,
    host::{Ending, Event, Host},
    keys::{Key, Stroke, Typing},
    links,
    prompt::Opened,
    screen, start,
    transport::Transport,
    upgrade::{Restart, Upgrade},
};
use climon2_core::{
    cli::{Usage, UsageError},
    diagnostics::{Dated, subscriber_dated},
    pairing::HubMonitor,
    protocol::TerminalSize,
    relay::RelayArgs,
};
use climon2_link::{PublicKey, Revisions};
use climon2_platform::{
    clock, descriptor_limit, handover::Handover, home, link_socket, logging::LogFile,
};
use std::{ffi::OsString, io, net::SocketAddr, path::Path, process::Command, time::Duration};

/// Runs a relay until it is stopped. Arguments exclude argv[0]: the CLI
/// passes on what `c2 relay` was given. Returns the exit status of a clean
/// stop: 0 from the menu, 128 + signal for a termination signal, 129 for a
/// terminal that closed. On Windows a closed console, a sign-out or a
/// shutdown is 129 and a Ctrl+C or Ctrl+Break event 130. A usage error fails with 2, before the climon2 home
/// is touched; any other failure with the climon2 error code, naming the
/// relay's log.
pub fn run(arguments: impl IntoIterator<Item = OsString>) -> Result<u32, Error> {
    let arguments = RelayArgs::parse(arguments).map_err(usage)?;
    let home = home::canonical()?;
    let log = LogFile::relay(&home)?;
    let writer = log.writer();
    logged(&log, || relay(arguments, &home, &move || writer.capped()))
}

/// What `c2 relay` reports for the same arguments.
fn usage(_: UsageError) -> Error {
    Usage::wrong("relay").into()
}

/// Runs `work` with `log` as the subscriber of every thread, with the
/// `CLIMON2_LOG` filter: what each link's thread records reaches the log
/// too (#504). A failure names the log.
fn logged(log: &LogFile, work: impl FnOnce() -> io::Result<u32>) -> Result<u32, Error> {
    let failed = |error: io::Error| Error::from(error).logged(log.path());
    let filter = std::env::var("CLIMON2_LOG").ok();
    let dated = Dated(crate::wire::wall);
    let dispatch = subscriber_dated(log.writer(), filter.as_deref(), dated).map_err(failed)?;
    // One relay runs in a process, so nothing else has set it.
    let _ = tracing::dispatcher::set_global_default(dispatch.clone());
    tracing::dispatcher::with_default(&dispatch, work).map_err(failed)
}

/// Starts, serves until an ending, and records how the run went: the
/// terminal may be gone, so a failure is logged as well as returned for main
/// to print.
fn relay(arguments: RelayArgs, home: &Path, capped: &dyn Fn() -> bool) -> io::Result<u32> {
    let served = start::Startup::read(arguments, home).and_then(|startup| {
        tracing::info!(
            version = env!("CARGO_PKG_VERSION"),
            listen = %crate::start::listed(startup.addresses()),
            revisions = %Revisions::published(),
            advertised_sessions_most = crate::advertise::SESSIONS_MOST,
            pairings_most = climon2_core::pairing::MAX_PAIRINGS,
            control_queue_bytes = climon2_link::CONTROL_QUEUE_BYTES,
            control_queue_records = climon2_link::CONTROL_QUEUE_RECORDS,
            limits = %startup.limits(),
            unauthenticated_most = crate::door::UNAUTHENTICATED_MOST,
            "relay started"
        );
        descriptor_limit::raise(startup.descriptors_needed());
        serve(startup, capped)
    });
    let ending = served.inspect_err(|error| tracing::error!(%error, "relay failed"))?;
    let status = ending.status();
    tracing::info!(status, cause = ending.cause(), "relay stopped");
    Ok(status)
}

/// Owns the terminal until an ending, accepting connections meanwhile. The
/// terminal is released when this returns, before any diagnostic is
/// printed, and the listener and the home's lock go with the relay after
/// it. A restart for an upgrade returns only if it fails, or if a
/// termination signal came while it closed the links.
fn serve(startup: start::Startup, capped: &dyn Fn() -> bool) -> io::Result<Ending> {
    let mut serving = startup.serve();
    let (mut host, size) = Host::enter()?;
    let mut relay = Relay {
        addresses: serving.addresses.clone(),
        desk: Desk::new(serving.links.invitations().clone()),
        links: &serving.links,
        transport: &mut serving.transport,
        opened: None,
        typing: Typing::default(),
        size,
        over: Over::Nothing,
        upgrade: Upgrade::watching(serving.executables.as_ref()),
        log: Log::new(capped),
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
        Outcome::Ended(ending) => {
            serving.stop();
            Ok(ending)
        }
        Outcome::Restart(restart) => restarted(serving, release, restart),
    }
}

/// Restarts the relay into the version `restart` names, in the same
/// terminal (#509, #551; resolution #194, items 16-19): every link closes as
/// "restarting for an upgrade" and every client is left, `release` gives
/// the terminal back to the shell, and the launcher starts the new
/// version's relay with the same arguments, handed the listener and the
/// home's lock, in this relay's place ([`Handover::restart`]). A
/// termination that came meanwhile stops the relay instead, with its
/// ending. Returns otherwise only when the restart fails; nothing falls
/// back to this version.
fn restarted(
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

/// What the screen is drawn from, what its keys act on, and what decides
/// when the relay restarts.
struct Relay<'a> {
    /// The addresses the relay listens on, in the order given.
    addresses: Vec<SocketAddr>,
    desk: Desk,
    links: &'a dyn Control,
    /// The plugin that makes the relay reachable from elsewhere (#2408).
    transport: &'a mut Transport,
    /// The box of the plugin's prompt, once its user has opened it (#2409).
    /// While it is open it takes every key.
    opened: Option<Opened>,
    /// What the terminal's reads make of the user's typing.
    typing: Typing,
    /// The terminal's size, which the prompt's box is laid out for.
    size: TerminalSize,
    /// The box open over the panes, besides the pair box.
    over: Over,
    upgrade: Upgrade,
    log: Log<'a>,
}

/// Whether the relay's log has reached its cap, and whether the events
/// pane has said so (R13).
struct Log<'a> {
    capped: &'a dyn Fn() -> bool,
    told: bool,
}

impl<'a> Log<'a> {
    fn new(capped: &'a dyn Fn() -> bool) -> Self {
        Self {
            capped,
            told: false,
        }
    }

    /// What the events pane says the first time the log is found capped.
    fn capped(&mut self) -> Option<&'static str> {
        if self.told || !(self.capped)() {
            return None;
        }
        self.told = true;
        Some("the relay's log reached its 8 MiB cap: nothing more is written to it")
    }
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
        if let Some(line) = self.log.capped() {
            self.links.note(line);
        }
        screen::View {
            addresses: self.addresses.clone(),
            invitation: self.desk.shown(links::now()),
            links: self.links.shown(),
            remembered: self.links.remembered(),
            transport: self.transport.shown(),
            prompt: self.opened.as_ref().map(|open| open.shown(self.size)),
            over: self.over.clone(),
            wall: crate::wire::wall().as_secs(),
            upgrade: self.upgrade.shown(),
            firewall: self
                .addresses
                .iter()
                .any(|address| link_socket::firewall_may_block(*address)),
        }
    }

    /// Gives the plugin its turn at the time `now`, and tells a change of
    /// it as an event line.
    fn turn_transport(&mut self, now: Duration) {
        if let Some(line) = self.transport.turn(now) {
            self.links.note(&line);
        }
        self.settle();
    }

    /// Closes the prompt's box, or empties it, when its plugin no longer
    /// has that prompt open.
    fn settle(&mut self) {
        if let Some(open) = self.opened.take() {
            let waiting = self.transport.prompt().map(|prompt| prompt.number());
            self.opened = open.still(waiting);
        }
    }

    /// The restart for an upgrade, once it is due: it waits while the
    /// invitation is live.
    fn due(&mut self) -> Option<Restart> {
        let live = self.desk.shown(links::now()).is_some();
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
    relay.turn_transport(links::long());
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
        Event::Resize(size) => {
            relay.size = size;
            screen.redraw(size, shown).map(|()| None)
        }
        Event::Input(input) => Ok(typed(input, relay)),
        Event::Idle => Ok(None),
    }
}

/// Acts on every key in `input`, one read from the terminal, in turn, each
/// against what the ones before it left, until one ends the relay (#1825).
/// One that opens the box of the plugin's prompt, or closes it, is the last
/// of its read to act: what was typed before the box could be read is no
/// answer to it, and what was meant for it is no key of the dashboard's.
fn typed(input: &[u8], relay: &mut Relay) -> Option<Ending> {
    let strokes = relay.typing.read(input);
    let open = relay.opened.is_some();
    for stroke in &strokes {
        let ending = struck(stroke, relay);
        if ending.is_some() || relay.opened.is_some() != open {
            return ending;
        }
    }
    None
}

/// What one stroke does: it is the open prompt's, or a key of the
/// dashboard's.
fn struck(stroke: &Stroke, relay: &mut Relay) -> Option<Ending> {
    let Some(open) = &mut relay.opened else {
        return pressed(stroke.key()?, relay);
    };
    if let Some(replied) = open.take(stroke, relay.size) {
        relay.opened = None;
        if let Some((prompt, reply)) = replied {
            relay.transport.answer(prompt, reply);
        }
    }
    None
}

/// What a key does on the dashboard, as [`dashboard::press`] decides it
/// from the box open and what the screen shows: the links ignore a cut or
/// an accept in a state that does not offer it. Stop ends the relay.
fn pressed(key: Key, relay: &mut Relay) -> Option<Ending> {
    let view = relay.view();
    let context = Context {
        pairing: view.invitation.is_some(),
        linked: matches!(view.links.state, authority::State::Linked(..)),
        remembered: &view.remembered,
    };
    let (over, act) = dashboard::press(&relay.over, key, &context);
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
            act => self.open(&act),
        }
        None
    }

    /// Opens the prompt that waits, if one does and `act` asks for it.
    fn open(&mut self, act: &Act) {
        if *act == Act::SignIn {
            self.opened = self.transport.prompt().map(Opened::new);
        }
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
    use climon2_test_home::{TempHome, temp_home};
    use climon2_test_term::give_up::wait_for;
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
            let states = [
                State::Listening,
                State::Linked(linked.into(), Sessions::default()),
            ];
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
            addresses: vec![SocketAddr::from((Ipv4Addr::LOCALHOST, 7222))],
            desk: Desk::new(Invitations::new(introduction)),
            links,
            transport: Box::leak(Box::new(Transport::None)),
            opened: None,
            typing: Typing::default(),
            size: TerminalSize { cols: 80, rows: 24 },
            over: Over::Nothing,
            upgrade: Upgrade::watching(None),
            log: Log::new(&|| false),
        }
    }

    /// LOG-05 (R13): a log that reaches its cap is said once in the events
    /// pane, and not before.
    #[test]
    fn log_05_a_capped_log_is_said_once_in_the_events_pane() {
        let links = Asked::default();
        let capped = std::cell::Cell::new(false);
        let reached = || capped.get();
        let mut relay = relay(&links);
        relay.log = Log::new(&reached);
        relay.view();
        assert_eq!(links.asked(), Vec::<String>::new());
        capped.set(true);
        relay.view();
        relay.view();
        assert_eq!(
            links.asked(),
            ["the relay's log reached its 8 MiB cap: nothing more is written to it"]
        );
    }

    /// PLG-02 (Relay): a word that names no plugin is a warning on the
    /// dashboard, told once, and the relay goes on. Without a transport
    /// nothing is told or shown.
    #[test]
    fn plg_02_a_transport_that_names_no_plugin_is_warned_of_once() {
        let links = Asked::default();
        let mut relay = relay(&links);
        relay.turn_transport(Duration::ZERO);
        assert_eq!(links.asked(), Vec::<String>::new());
        assert_eq!(relay.view().transport, None);
        *relay.transport = Transport::start(
            climon2_core::plugin::TransportChoice::parse("My Tunnel"),
            Path::new("."),
            &climon2_core::layout::HomeLayout::at(temp_home().path()).unwrap(),
            &relay.addresses,
            Duration::ZERO,
        );
        relay.turn_transport(Duration::ZERO);
        relay.turn_transport(Duration::ZERO);
        assert_eq!(
            links.asked(),
            ["warning: transport \"My Tunnel\" not loaded: not a plugin name"]
        );
        let shown = relay.view().transport.unwrap();
        assert_eq!(
            shown.waiting().unwrap(),
            "transport \"My Tunnel\": not loaded"
        );
    }

    #[test]
    fn the_view_shows_the_address_the_links_and_who_is_remembered() {
        let links = Asked::default();
        let mut relay = relay(&links);
        relay.over = Over::Forget { chosen: 0 };
        let view = relay.view();
        assert_eq!(view.addresses, relay.addresses);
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
        assert_eq!(typed(b"x", &mut relay), None);
        assert_eq!(relay.view().invitation, None);
        assert_eq!(pressed(Key::Pair, &mut relay), None);
        assert!(relay.view().invitation.is_some());
        assert_eq!(links.asked(), ["minted"]);
        assert_eq!(pressed(Key::Cut, &mut relay), None, "the box is open");
        assert_eq!(pressed(Key::Escape, &mut relay), None);
        assert_eq!(relay.view().invitation, None);
        assert_eq!(links.asked(), ["minted", "invitation cancelled"]);
        assert_eq!(pressed(Key::Stop, &mut relay), Some(Ending::Stopped));
        assert_eq!(links.asked(), ["minted", "invitation cancelled"]);
    }

    /// #1825: every key in one read acts in turn, each against what the
    /// ones before it left, and none after the one that ends the relay.
    #[test]
    fn every_key_in_a_read_acts_until_one_ends_the_relay() {
        let links = Asked::default();
        let mut relay = relay(&links);
        assert_eq!(typed(b"\x1bsp", &mut relay), None);
        assert!(relay.view().invitation.is_some(), "the pair box opens");
        assert_eq!(typed(b"\x1b\rca", &mut relay), None);
        assert_eq!(relay.view().invitation, None);
        assert_eq!(
            links.asked(),
            ["minted", "invitation cancelled", "cut", "accept"]
        );
        assert_eq!(typed(b"sp", &mut relay), Some(Ending::Stopped));
        assert_eq!(relay.view().invitation, None, "nothing acts after stop");
    }

    /// RT10: how an invitation ended unused is told as an event line, once,
    /// when the screen is next drawn.
    #[test]
    fn an_invitation_that_ended_is_noted_once() {
        let links = Asked::default();
        let mut relay = relay(&links);
        relay.tell_ending();
        assert!(links.asked().is_empty());
        pressed(Key::Pair, &mut relay);
        relay.tell_ending();
        pressed(Key::Escape, &mut relay);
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
            assert_eq!(pressed(key, &mut relay), None, "{key:?}");
        }
        assert_eq!(links.asked(), ["cut", "accept"]);
        assert_eq!(pressed(Key::Enter, &mut relay), None);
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
        assert_eq!(pressed(Key::Stop, &mut relay), None);
        assert_eq!(relay.over, Over::Stop { stop: false });
        assert_eq!(pressed(Key::Enter, &mut relay), None);
        assert_eq!(relay.over, Over::Nothing);
        for key in [Key::Stop, Key::Right] {
            assert_eq!(pressed(key, &mut relay), None);
        }
        assert_eq!(pressed(Key::Enter, &mut relay), Some(Ending::Stopped));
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
        assert_eq!(pressed(Key::Pair, &mut relay), None);
        let waiting = wait_for("the relay to notice the new version", || {
            assert_eq!(relay.due(), None, "a live invitation holds the restart");
            relay.view().upgrade
        });
        assert_eq!((waiting.into.as_str(), waiting.waiting), ("1.1.0", true));

        let introduction = Introduction::new([7; 32], "buildbox").unwrap();
        relay.desk = Desk::new(Invitations::new(introduction));
        let restart = relay.due().expect("no invitation is live");
        assert_eq!(restart.into.as_str(), "1.1.0");
        assert_eq!(restart.launcher, home.launcher());
        assert!(!relay.view().upgrade.unwrap().waiting);
    }

    /// A relay's links serving from a fresh home, on any loopback port.
    fn serving(climon2_home: &TempHome) -> start::Serving {
        let arguments = RelayArgs {
            listen: vec![SocketAddr::from((Ipv4Addr::LOCALHOST, 0))],
            transport: None,
        };
        let startup = start::Startup::in_home(arguments, climon2_home.path(), &[]).unwrap();
        startup.serve()
    }

    fn restart(climon2_home: &TempHome) -> Outcome {
        Outcome::Restart(Restart {
            into: "0.0.97".parse().unwrap(),
            launcher: climon2_home.path().join("missing/c2"),
        })
    }

    /// REV-08 (X19): a restart whose launcher cannot run fails with that
    /// error, once the links are closed and the terminal is given back;
    /// nothing falls back to the version that was running (REV-08-W on
    /// Windows, where the launcher is started rather than run in place).
    #[test]
    fn rev_08_a_restart_that_cannot_run_the_launcher_fails_with_its_error() {
        let climon2_home = temp_home();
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
    /// nothing, and its listener and its home's lock go with it. Each
    /// platform names the signals it sends.
    #[test]
    fn a_signal_during_a_restart_stops_the_relay_instead() {
        let climon2_home = temp_home();
        for &signal in climon2_platform::terminal::STOPPING_SIGNALS {
            let serving = serving(&climon2_home);
            let address = serving.addresses[0];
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
        let climon2_home = temp_home();
        let release = || panic!("nothing restarts");
        let ending = ended(
            Outcome::Ended(Ending::Signal(15)),
            serving(&climon2_home),
            release,
        );
        assert_eq!(ending.unwrap(), Ending::Signal(15));
    }
}
