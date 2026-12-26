//! #507 (STO-03, STO-04; resolution #407, items 8 and 9): forgetting from
//! either side, through the monitor library's own interface. A relay that
//! answers "not paired" has forgotten this hub monitor: the monitor keeps
//! its record, marks it as needing a new pairing, and never dials it
//! again, across restarts, until a new pairing replaces the record. A
//! relay whose record the hub monitor's own user deletes is never dialled
//! again, and a live link to it closes as "forgotten by the hub monitor".
//! Each monitor runs its links on a clock the test moves by hand.
//!
//! #710, #762 (spec #705, M3 to M5; HOME-08, HOME-09): a pairing belongs
//! to the home, so every monitor of it follows what the first learns. A
//! mark that the relay forgot the home, a forget and a disconnect each end
//! a link and a dial under way, and a new pairing is dialled at once.

mod common;

use climon2_core::pairing::Relay;
use climon2_link::{Ended, HubClose, Link, PublicKey, RelayClose};
use climon2_monitor::{LinkState, Monitor};
use common::*;
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

/// No jitter, a first delay of 1 second.
const STEADY: &str =
    "monitor.limits.retry = { initial_ms = 1000, cap_ms = 8000, jitter_percent = 0 }";
const HOUR: Duration = Duration::from_secs(3600);
/// Why a relay that forgot this hub monitor is never dialled.
const NOT_PAIRED: LinkState = LinkState::Over("the relay no longer remembers this monitor");

/// A monitor that remembers one relay, on a clock the test moves.
struct Remembering {
    _directory: climon2_test_home::TempHome,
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

    /// Leaves the monitor and starts another in the same home. A log named
    /// by the same second and process as the last one's takes the next
    /// free number (`LogFile::monitor`), so it may start at once.
    fn restart(&mut self) {
        leave(&mut self.monitor);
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
    let gone = give_up::poll_for(|| {
        if monitor.link_state(relay).is_none() && monitor.relays().is_empty() {
            return Some(());
        }
        monitor.step(&climon2_monitor::System, &Fake);
        None
    });
    assert!(gone.is_some(), "{:?}", monitor.link_state(relay));
}

/// Steps `monitor` until its link to `relay` is `state`.
fn steps_until(monitor: &mut Monitor, relay: &PublicKey, state: LinkState) {
    let reached = give_up::poll_for(|| {
        if monitor.link_state(relay) == Some(state) {
            return Some(());
        }
        monitor.step(&climon2_monitor::System, &Fake);
        None
    });
    assert!(reached.is_some(), "{:?}", monitor.link_state(relay));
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
    assert!(!remembering.relay.dialled_yet(), "redialled");

    remembering.restart();
    remembering.until(NOT_PAIRED);
    remembering.clock.advance(HOUR);
    assert!(!remembering.relay.dialled_yet(), "dialled at start");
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
    assert!(!remembering.relay.dialled_yet(), "redialled");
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
    let rows = |monitor: &Monitor| monitor.rows().into_iter().map(shown).collect::<Vec<_>>();
    let reached = give_up::poll_for(|| {
        if rows(&remembering.monitor) == ["Dialling|buildbox|vim"] {
            return Some(());
        }
        remembering.monitor.step(&climon2_monitor::System, &Fake);
        None
    });
    let shown = rows(&remembering.monitor);
    assert!(reached.is_some(), "the rows stayed {shown:?}");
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
    assert!(!remembering.relay.dialled_yet(), "redialled");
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
    assert!(!remembering.relay.dialled_yet(), "redialled");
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
    // The monitor's next look finds the store unreadable, and says so.
    let told = give_up::poll_for(|| {
        remembering.monitor.step(&climon2_monitor::System, &Fake);
        assert_eq!(
            remembering.monitor.link_state(&key),
            Some(LinkState::Linked)
        );
        remembering.monitor.store_notice()
    });
    assert!(told.is_some(), "the unreadable store was never told");
    remembering.monitor.step(&climon2_monitor::System, &Fake);
    assert_eq!(
        remembering.monitor.link_state(&key),
        Some(LinkState::Linked)
    );
    remember(&remembering.root, std::slice::from_ref(&remembering.stored));
    served.close(RelayClose::Stopping);
    remembering.leave();
}

/// The record `stored` as the store holds it once `change` is made to it.
fn changed(stored: &Relay, change: impl FnOnce(&mut Relay)) -> Relay {
    let mut record = stored.clone();
    change(&mut record);
    record
}

/// #762 (spec #705, M5 and M6): a dial under way to a relay that does not
/// answer is abandoned once the store forgets the relay, disconnects it,
/// or says the relay forgot the home; the monitor shows why, and dials no
/// more. The links' clock stands still from the dial on, so the dial
/// would never give up by itself: only the store ends it.
#[test]
fn a_dial_under_way_is_abandoned_on_a_forget_a_disconnect_and_a_mark() {
    let disconnected = LinkState::Over("disconnected");
    type Withdraw = fn(&Relay) -> Vec<Relay>;
    let withdrawals: [(Withdraw, _); 3] = [
        (|_| Vec::new(), None),
        (
            |stored| vec![changed(stored, |record| record.disconnected = true)],
            Some(disconnected),
        ),
        (
            |stored| vec![changed(stored, |record| record.forgotten_by_relay = true)],
            Some(NOT_PAIRED),
        ),
    ];
    for (withdraw, shown) in withdrawals {
        let mut remembering = Remembering::new();
        let key = remembering.key();
        let unanswered = remembering.relay.unanswered();
        remembering.until(LinkState::Dialling);

        remember(&remembering.root, &withdraw(&remembering.stored));
        unanswered.left();
        match shown {
            Some(state) => remembering.until(state),
            None => forgotten(&mut remembering.monitor, &key),
        }
        remembering.clock.advance(HOUR);
        assert!(!remembering.relay.dialled_yet(), "{shown:?}");
        // The dial is logged as abandoned, never as failed.
        let log = monitor_log(&remembering.root);
        assert!(log.contains("relay dial abandoned"), "{log}");
        assert!(!log.contains("relay dial failed"), "{log}");
        remembering.leave();
    }
}

/// HOME-09 (spec #705, M5, as amended by #782): the first monitor of a
/// home answered "not paired" marks the record, and every other monitor
/// follows it without its clock moving: one waiting out a refusal stops
/// redialling, one linked keeps its link until the relay's own Close,
/// and one started later never dials. Each shows that the relay no
/// longer remembers the home. One new pairing then has every monitor dial
/// at once.
#[test]
fn home_09_every_monitor_follows_the_mark_of_the_first_told_not_paired() {
    let mut remembering = Remembering::new();
    let key = remembering.key();
    let served = remembering.relay.serve(remembering.own);
    remembering.until(LinkState::Linked);
    let config = STEADY;
    let clock = remembering.clock.clone();
    let mut waiting = started_on(&remembering.root, config, Arc::new(clock.clone()));
    remembering.relay.refuse(remembering.own, RelayClose::Busy);
    let next = climon2_monitor::Clock::now(&clock) + Duration::from_secs(60);
    steps_until(
        &mut waiting,
        &key,
        LinkState::Redialling { why: "busy", next },
    );

    // A third monitor of the home is the first to be told.
    let mut told = started_on(&remembering.root, config, Arc::new(clock.clone()));
    remembering
        .relay
        .refuse(remembering.own, RelayClose::NotPaired);
    steps_until(&mut told, &key, NOT_PAIRED);
    unchanged_but_forgotten(&remembering.stored, &kept(&remembering.root));
    steps_until(&mut waiting, &key, NOT_PAIRED);
    remembering.until(NOT_PAIRED);
    // The linked monitor keeps its link: the relay's Close reaches it.
    served.close(RelayClose::NotPaired);

    let mut later = started_on(&remembering.root, config, Arc::new(clock.clone()));
    steps_until(&mut later, &key, NOT_PAIRED);
    clock.advance(HOUR);
    assert!(!remembering.relay.dialled_yet(), "redialled");

    let (again, own) = record(&remembering.relay, "buildbox");
    remember(&remembering.root, std::slice::from_ref(&again));
    let links: Vec<_> = (0..4)
        .map(|_| remembering.relay.serve(own.public()))
        .collect();
    for monitor in [&mut waiting, &mut told, &mut later] {
        steps_until(monitor, &key, LinkState::Linked);
    }
    remembering.until(LinkState::Linked);
    for mut monitor in [waiting, told, later] {
        leave(&mut monitor);
    }
    remembering.leave();
    drop(links);
}

/// HOME-08 (spec #705, M3): a relay closes a home's link as replaced when
/// the home pairs with it again, which otherwise means a redial after 60
/// seconds. A monitor of the home that sees the new pairing in the store
/// dials at once with the new key, without its clock moving.
#[test]
fn home_08_a_monitor_replaced_by_its_own_homes_new_pairing_redials_at_once() {
    let mut remembering = Remembering::new();
    let served = remembering.relay.serve(remembering.own);
    remembering.until(LinkState::Linked);
    served.close(RelayClose::Replaced);
    let next = climon2_monitor::Clock::now(&remembering.clock) + Duration::from_secs(60);
    let why = "replaced";
    remembering.until(LinkState::Redialling { why, next });

    let (mut again, own) = record(&remembering.relay, "buildbox");
    again.last_linked_at = kept(&remembering.root).last_linked_at;
    remember(&remembering.root, std::slice::from_ref(&again));
    let served = remembering.relay.serve(own.public());
    remembering.until(LinkState::Linked);
    drop(served);
    remembering.leave();
}

/// HOME-08 (spec #705, M4): when the home last linked never moves
/// backwards. A monitor that links writes the time of its link, unless
/// the record already holds a later one, which it keeps.
#[test]
fn home_08_when_the_home_last_linked_never_moves_backwards() {
    let mut remembering = Remembering::new();
    let served = remembering.relay.serve(remembering.own);
    remembering.until(LinkState::Linked);
    let linked = kept(&remembering.root).last_linked_at.unwrap();
    assert!(linked > 1, "the link was not recorded: {linked}");
    served.drop_link();
    let next = climon2_monitor::Clock::now(&remembering.clock) + Duration::from_secs(1);
    let why = "link lost";
    remembering.until(LinkState::Redialling { why, next });

    // Another monitor of the home linked later than this one's clock says.
    let later = changed(&remembering.stored, |record| {
        record.last_linked_at = Some(linked + 86_400);
    });
    remember(&remembering.root, std::slice::from_ref(&later));
    remembering.clock.advance(Duration::from_secs(1));
    let served = remembering.relay.serve(remembering.own);
    remembering.until(LinkState::Linked);
    assert_eq!(
        kept(&remembering.root).last_linked_at,
        Some(linked + 86_400)
    );
    drop(served);
    remembering.leave();
}
