//! #507 (STO-03, STO-04; resolution #407, items 8 and 9): forgetting from
//! either side, through the monitor library's own interface. A relay that
//! answers "not paired" has forgotten this hub monitor: the monitor keeps
//! its record, marks it as needing a new pairing, and never dials it
//! again, across restarts, until a new pairing replaces the record. A
//! relay whose record the hub monitor's own user deletes is never dialled
//! again, and a live link to it closes as "forgotten by the hub monitor".
//! Each monitor runs its links on a clock the test moves by hand.

mod common;

use climon2_core::pairing::Relay;
use climon2_link::{Ended, HubClose, Link, PublicKey, RelayClose};
use climon2_monitor::{LinkState, Monitor};
use common::*;
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

/// No jitter, a first delay of 1 second.
const STEADY: &str = r#"{"monitor": {"limits": {"retry":
    {"initial_ms": 1000, "cap_ms": 8000, "jitter_percent": 0}}}}"#;
/// How long a test waits to be sure no dial comes.
const QUIET: Duration = Duration::from_millis(600);
const HOUR: Duration = Duration::from_secs(3600);
/// Why a relay that forgot this hub monitor is never dialled.
const NOT_PAIRED: LinkState = LinkState::Over("the relay no longer remembers this monitor");

/// A monitor that remembers one relay, on a clock the test moves.
struct Remembering {
    _directory: tempfile::TempDir,
    root: PathBuf,
    monitor: Monitor,
    clock: Manual,
    relay: TestRelay,
    stored: Relay,
    /// The monitor's key for the relay.
    own: PublicKey,
}

impl Remembering {
    fn new() -> Self {
        let (directory, root) = home();
        let relay = TestRelay::new();
        let (stored, own) = record(&relay, "buildbox");
        remember(&root, std::slice::from_ref(&stored));
        let clock = Manual::new();
        let monitor = started_on(&root, STEADY, Arc::new(clock.clone()));
        Self {
            _directory: directory,
            root,
            monitor,
            clock,
            relay,
            stored,
            own: own.public(),
        }
    }

    fn key(&self) -> PublicKey {
        self.relay.identity.public()
    }

    /// Steps the monitor until its link to the relay is `state`.
    fn until(&mut self, state: LinkState) {
        let key = self.key();
        steps_until(&mut self.monitor, &key, state);
    }

    /// Leaves the monitor and starts another in the same home, a second
    /// later, as each process's log is named by the second it starts in.
    fn restart(&mut self) {
        leave(&mut self.monitor);
        thread::sleep(Duration::from_millis(1100));
        self.monitor = started_on(&self.root, STEADY, Arc::new(self.clock.clone()));
    }

    fn leave(mut self) {
        leave(&mut self.monitor);
    }
}

/// Steps `monitor` until the relay with key `relay`, forgotten in the
/// store as `c2 monitor forget` forgets it, is no longer listed or marked
/// (#513, ST14), as one the links dialog forgets is not.
fn forgotten(monitor: &mut Monitor, relay: &PublicKey) {
    let deadline = Instant::now() + WAIT;
    while monitor.link_state(relay).is_some() || !monitor.relays().is_empty() {
        assert!(Instant::now() < deadline, "{:?}", monitor.link_state(relay));
        monitor.step(&climon2_monitor::System, &Fake);
        thread::sleep(Duration::from_millis(5));
    }
}

/// Steps `monitor` until its link to `relay` is `state`.
fn steps_until(monitor: &mut Monitor, relay: &PublicKey, state: LinkState) {
    let deadline = Instant::now() + WAIT;
    while monitor.link_state(relay) != Some(state) {
        assert!(Instant::now() < deadline, "{:?}", monitor.link_state(relay));
        monitor.step(&climon2_monitor::System, &Fake);
        thread::sleep(Duration::from_millis(5));
    }
}

/// The one record `root` keeps.
fn kept(root: &Path) -> Relay {
    let [relay] = records(root).try_into().unwrap();
    relay
}

/// The record `stored` with the hub monitor's fields as they are: whether
/// it is marked as forgotten by the relay aside, nothing else changed.
fn unchanged_but_forgotten(stored: &Relay, kept: &Relay) {
    assert!(kept.forgotten_by_relay, "{kept:?}");
    assert_eq!(kept.name, stored.name);
    assert_eq!(kept.address, stored.address);
    assert_eq!(kept.relay_public_key, stored.relay_public_key);
    assert_eq!(kept.public_key, stored.public_key);
    assert_eq!(
        kept.private_key.expose(),
        stored.private_key.expose(),
        "its keypair is kept"
    );
    assert_eq!(kept.paired_at, stored.paired_at);
    assert_eq!(kept.disconnected, stored.disconnected);
}

/// STO-03 (ST8, W11): a relay that forgot this hub monitor while it was
/// offline answers its next dial with "not paired". The monitor stops
/// redialling and keeps its record, marked as needing a new pairing, and
/// a monitor started later in the same home does not dial it either.
#[test]
fn sto_03_a_relay_that_forgot_the_monitor_offline_is_never_dialled_again() {
    let mut remembering = Remembering::new();
    let refused = remembering
        .relay
        .refuse(remembering.own, RelayClose::NotPaired);
    assert_eq!(refused, Link::Ended(Ended::Left(RelayClose::NotPaired)));
    remembering.until(NOT_PAIRED);
    unchanged_but_forgotten(&remembering.stored, &kept(&remembering.root));
    remembering.clock.advance(HOUR);
    assert!(!remembering.relay.dialled_within(QUIET), "redialled");

    remembering.restart();
    remembering.until(NOT_PAIRED);
    remembering.clock.advance(HOUR);
    assert!(!remembering.relay.dialled_within(QUIET), "dialled at start");
    remembering.leave();
}

/// STO-03 (ST8, W11): a relay that forgets this hub monitor while it is
/// linked closes the link at once with "not paired", and the monitor does
/// as it does for a refusal: no redial, and its record kept and marked.
#[test]
fn sto_03_a_relay_that_forgets_the_linked_monitor_is_never_dialled_again() {
    let mut remembering = Remembering::new();
    let served = remembering.relay.serve(remembering.own);
    remembering.until(LinkState::Linked);
    served.close(RelayClose::NotPaired);
    remembering.until(NOT_PAIRED);
    unchanged_but_forgotten(&remembering.stored, &kept(&remembering.root));
    remembering.clock.advance(HOUR);
    assert!(!remembering.relay.dialled_within(QUIET), "redialled");
    remembering.leave();
}

/// ST8, CM13: pairing again replaces the record with a fresh keypair and
/// no mark, and a running monitor that waited on the forgotten record
/// dials the relay at once with its new key.
#[test]
fn a_relay_paired_again_is_dialled_with_the_new_key() {
    let mut remembering = Remembering::new();
    remembering
        .relay
        .refuse(remembering.own, RelayClose::NotPaired);
    remembering.until(NOT_PAIRED);
    let (again, own) = record(&remembering.relay, "buildbox");
    remember(&remembering.root, std::slice::from_ref(&again));
    let served = remembering.relay.serve(own.public());
    remembering.until(LinkState::Linked);
    drop(served);
    remembering.leave();
}

/// #733 (owner decision on #512, 2026-11-29): a relay paired again while
/// the monitor runs shows as Dialling, in its link's state and on its
/// rows, while its link dials it; this relay takes the connection but has
/// not answered yet. Its link's thread tells so itself: the store's
/// watcher never shows a relay that forgot this monitor as dialled.
#[test]
fn a_relay_paired_again_shows_dialling_while_its_link_dials() {
    let mut remembering = Remembering::new();
    let served = remembering.relay.serve(remembering.own);
    served.say(session(1, "vim"));
    remembering.until(LinkState::Linked);
    served.close(RelayClose::NotPaired);
    remembering.until(NOT_PAIRED);

    let (again, own) = record(&remembering.relay, "buildbox");
    remember(&remembering.root, std::slice::from_ref(&again));
    let deadline = Instant::now() + GENEROUS;
    let rows = |monitor: &Monitor| monitor.rows().into_iter().map(shown).collect::<Vec<_>>();
    while rows(&remembering.monitor) != ["Dialling|buildbox|vim"] {
        let shown = rows(&remembering.monitor);
        assert!(Instant::now() < deadline, "the rows stayed {shown:?}");
        remembering.monitor.step(&climon2_monitor::System, &Fake);
        thread::sleep(Duration::from_millis(5));
    }
    let key = remembering.key();
    let state = remembering.monitor.link_state(&key);
    assert_eq!(state, Some(LinkState::Dialling));
    let served = remembering.relay.serve(own.public());
    remembering.until(LinkState::Linked);
    drop(served);
    remembering.leave();
}

/// STO-04 (ST9, P18): the hub monitor's user forgets a linked relay: its
/// record, with the keypair for that pairing, leaves the store, and the
/// link closes at once with "forgotten by the hub monitor". Nothing dials
/// the relay again.
#[test]
fn sto_04_forgetting_a_linked_relay_closes_its_link_as_forgotten() {
    let mut remembering = Remembering::new();
    let served = remembering.relay.serve(remembering.own);
    remembering.until(LinkState::Linked);
    remember(&remembering.root, &[]);
    assert_eq!(
        served.ended(),
        Link::Ended(Ended::Closed(HubClose::Forgotten))
    );
    let key = remembering.key();
    forgotten(&mut remembering.monitor, &key);
    remembering.clock.advance(HOUR);
    assert!(!remembering.relay.dialled_within(QUIET), "redialled");
    remembering.leave();
}

/// STO-04 (ST9): a relay forgotten while it waits to be dialled again, as
/// an unreachable or refusing one does, is never dialled, and its link
/// says it was forgotten.
#[test]
fn sto_04_a_relay_forgotten_while_it_waits_is_never_dialled() {
    let mut remembering = Remembering::new();
    let key = remembering.key();
    remembering.relay.refuse(remembering.own, RelayClose::Busy);
    let next = climon2_monitor::Clock::now(&remembering.clock) + Duration::from_secs(60);
    remembering.until(LinkState::Redialling { why: "busy", next });
    remember(&remembering.root, &[]);
    forgotten(&mut remembering.monitor, &key);
    remembering.clock.advance(HOUR);
    assert!(!remembering.relay.dialled_within(QUIET), "redialled");
    remembering.leave();
}

/// A store that cannot be read is no forget: the link stays, and nothing
/// is told it was forgotten.
#[test]
fn an_unreadable_store_closes_no_link() {
    let mut remembering = Remembering::new();
    let key = remembering.key();
    let served = remembering.relay.serve(remembering.own);
    remembering.until(LinkState::Linked);
    let file = remembering.root.join("links/relays.json");
    std::fs::write(&file, "damaged").unwrap();
    let deadline = Instant::now() + QUIET;
    while Instant::now() < deadline {
        remembering.monitor.step(&climon2_monitor::System, &Fake);
        assert_eq!(
            remembering.monitor.link_state(&key),
            Some(LinkState::Linked)
        );
        thread::sleep(Duration::from_millis(5));
    }
    remember(&remembering.root, std::slice::from_ref(&remembering.stored));
    served.close(RelayClose::Stopping);
    remembering.leave();
}
