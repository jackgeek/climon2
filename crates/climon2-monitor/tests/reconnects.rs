//! #790 (STO-05 as amended on 2026-12-08; resolution #776): a reconnect
//! reaches every running monitor of a home through the store alone, as a
//! raised reconnects counter in the relay's record. A monitor that waits
//! to dial the relay again dials at once, without its backoff starting
//! afresh; one that is linked uses the reconnect up; one started later
//! takes the counter as it finds it. The links dialog's Reconnect does
//! what `c2 monitor reconnect` does. An address edit abandons a dial
//! under way to the old address, and leaves a link that is up alone.
//!
//! Every monitor here runs its links on a clock the test moves by hand,
//! and the test never moves it while a dial at once is awaited: the 60
//! seconds and the backoff never pass, and a dial that nobody answers
//! never gives up, so only the store can move a monitor.

mod common;

use climon2_core::layout::HomeLayout;
use climon2_link::{PublicKey, RelayClose};
use climon2_monitor::{Action, Change, LinkState, Linking, Monitor, remembered};
use common::*;
use std::{
    path::Path,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

/// No jitter, a first delay of 1 second and a cap of 8.
const STEADY: &str = r#"{"monitor": {"limits": {"retry":
    {"initial_ms": 1000, "cap_ms": 8000, "jitter_percent": 0}}}}"#;
/// How long a test waits to be sure no dial comes.
const QUIET: Duration = Duration::from_millis(300);
const SECOND: Duration = Duration::from_secs(1);

/// Steps every one of `monitors` until `done` holds of each, saying
/// `what` if it never does.
fn step_until(monitors: &mut [&mut Monitor], what: &str, done: impl Fn(&Monitor) -> bool) {
    let deadline = Instant::now() + GENEROUS;
    while !monitors.iter().all(|monitor| done(monitor)) {
        assert!(Instant::now() < deadline, "{what}");
        for monitor in monitors.iter_mut() {
            monitor.step(&climon2_monitor::System, &Fake);
        }
        thread::sleep(Duration::from_millis(5));
    }
}

/// Steps `monitors` until each one's link to `relay` is `state`.
fn until_state(monitors: &mut [&mut Monitor], relay: &PublicKey, state: LinkState) {
    let what = format!("{state:?}");
    step_until(monitors, &what, |monitor| {
        monitor.link_state(relay) == Some(state)
    });
}

/// Steps `monitors` until each one's link to `relay` was lost and waits
/// `wait` on `clock` to be dialled again.
fn redial_in(monitors: &mut [&mut Monitor], relay: &PublicKey, clock: &Manual, wait: Duration) {
    let next = climon2_monitor::Clock::now(clock) + wait;
    let lost = LinkState::Redialling {
        why: "link lost",
        next,
    };
    until_state(monitors, relay, lost);
}

/// `c2 monitor reconnect <name>` in the home at `root`.
fn reconnect(root: &Path, name: &str) {
    let home = HomeLayout::at(root).unwrap();
    remembered::reconnect(&home, name).unwrap();
}

/// STO-05 as amended (#776, items 1, 3 and 5): two monitors of one home
/// wait to dial a relay again after a lost link. `c2 monitor reconnect`
/// has both dial at once, and so does the links dialog's Reconnect in one
/// of them: the other learns of it from the store alone. Neither reconnect
/// starts the backoff afresh: the next loss waits 2 seconds, not 1.
#[test]
fn sto_05_a_reconnect_has_every_waiting_monitor_dial_at_once() {
    let (_directory, root) = home();
    let relay = TestRelay::new();
    let (stored, own) = record(&relay, "buildbox");
    remember(&root, &[stored]);
    let clock = Manual::new();
    let mut first = started_on(&root, STEADY, Arc::new(clock.clone()));
    let mut second = started_on(&root, STEADY, Arc::new(clock.clone()));
    let key = relay.identity.public();
    let own = own.public();
    let served = [relay.serve(own), relay.serve(own)];
    until_state(&mut [&mut first, &mut second], &key, LinkState::Linked);
    for served in served {
        served.drop_link();
    }
    redial_in(&mut [&mut first, &mut second], &key, &clock, SECOND);

    reconnect(&root, "buildbox");
    let served = [relay.serve(own), relay.serve(own)];
    until_state(&mut [&mut first, &mut second], &key, LinkState::Linked);
    for served in served {
        served.drop_link();
    }
    redial_in(&mut [&mut first, &mut second], &key, &clock, 2 * SECOND);

    let reconnect = Action::Link(Linking::Relay(key, Change::Reconnect));
    first.act(reconnect, Instant::now(), &Fake);
    let served = [relay.serve(own), relay.serve(own)];
    until_state(&mut [&mut first, &mut second], &key, LinkState::Linked);
    assert_eq!(records(&root)[0].reconnects, 2);
    drop(served);
    leave(&mut first);
    leave(&mut second);
}

/// #776, item 4: a monitor started after a reconnect takes the counter as
/// it finds it, and does not dial because of it: the relay, which refused
/// its first dial as busy, waits its 60 seconds. A reconnect stored after
/// it started dials at once.
#[test]
fn sto_05_a_monitor_started_after_a_reconnect_does_not_dial_because_of_it() {
    let (_directory, root) = home();
    let relay = TestRelay::new();
    let (mut stored, own) = record(&relay, "buildbox");
    stored.reconnects = 3;
    remember(&root, &[stored]);
    let clock = Manual::new();
    let mut monitor = started_on(&root, STEADY, Arc::new(clock.clone()));
    let key = relay.identity.public();
    relay.refuse(own.public(), RelayClose::Busy);
    let next = climon2_monitor::Clock::now(&clock) + 60 * SECOND;
    let busy = LinkState::Redialling { why: "busy", next };
    until_state(&mut [&mut monitor], &key, busy);
    assert!(!relay.dialled_within(QUIET), "dialled for an old reconnect");

    reconnect(&root, "buildbox");
    let served = relay.serve(own.public());
    until_state(&mut [&mut monitor], &key, LinkState::Linked);
    drop(served);
    leave(&mut monitor);
}

/// STO-05 as amended (#776, item 7): an address edit abandons a dial under
/// way to the old address, which nobody answers, and the new address is
/// dialled at once. An edit while the link is up leaves the link alone;
/// once it is lost, the address it gave is dialled at once.
#[test]
fn sto_05_an_address_edit_abandons_a_dial_under_way_and_keeps_a_link() {
    let (_directory, root) = home();
    let relay = TestRelay::new();
    let (stored, own) = record(&relay, "buildbox");
    remember(&root, &[stored]);
    let clock = Manual::new();
    let mut monitor = started_on(&root, STEADY, Arc::new(clock.clone()));
    let key = relay.identity.public();
    let own = own.public();
    let unanswered = relay.unanswered();

    let moved = relay.moved();
    let edit = |address: &str| {
        let home = HomeLayout::at(&root).unwrap();
        let edit = climon2_core::monitor::Edit::Address(address.to_owned());
        remembered::edit(&home, "buildbox", &edit).unwrap();
    };
    edit(&moved.address.to_string());
    unanswered.left();
    let served = moved.serve(own);
    until_state(&mut [&mut monitor], &key, LinkState::Linked);

    edit(&relay.address.to_string());
    let address = relay.address.to_string();
    step_until(&mut [&mut monitor], "the edit followed", |monitor| {
        monitor.relays()[0].address == address
    });
    assert!(!relay.dialled_within(QUIET), "a linked monitor dialled");
    assert_eq!(monitor.link_state(&key), Some(LinkState::Linked));
    served.drop_link();
    let again = relay.serve(own);
    until_state(&mut [&mut monitor], &key, LinkState::Linked);
    drop(again);
    leave(&mut monitor);
}

/// STO-05 as amended (#790; spec #705, Testing Decisions): a reconnect of
/// a relay a monitor waits to dial again has it start its dial within one
/// second of the store write, on clocks the test moves. The monitor's
/// links and its looks at the store run on clocks that stand still: the
/// backoff never ends, and no look comes while the looks' clock stands.
/// Once the test moves that clock on by one second the dial comes: a look
/// ends within it, and the link thread dials on that look's news with no
/// wait of its own.
#[test]
fn sto_05_a_reconnect_starts_a_waiting_monitors_dial_within_one_second() {
    let (_directory, root) = home();
    let relay = TestRelay::new();
    let (stored, own) = record(&relay, "buildbox");
    remember(&root, &[stored]);
    let (links, looks) = (Manual::new(), Manual::new());
    let clocks = (
        Arc::new(links.clone()) as Arc<dyn climon2_monitor::Clock + Send + Sync>,
        Arc::new(looks.clone()) as Arc<dyn climon2_monitor::Clock + Send + Sync>,
    );
    let mut monitor = started_looking(&root, STEADY, clocks, "info");
    let key = relay.identity.public();
    let own = own.public();
    let served = relay.serve(own);
    until_state(&mut [&mut monitor], &key, LinkState::Linked);
    served.drop_link();
    redial_in(&mut [&mut monitor], &key, &links, SECOND);

    reconnect(&root, "buildbox");
    assert!(!relay.dialled_within(QUIET), "dialled with no look");
    looks.advance(SECOND);
    let served = relay.serve(own);
    until_state(&mut [&mut monitor], &key, LinkState::Linked);
    drop(served);
    leave(&mut monitor);
}
