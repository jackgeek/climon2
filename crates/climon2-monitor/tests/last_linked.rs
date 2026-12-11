//! #791 (spec #705 as amended on 2026-12-08; resolution #786; STO-07,
//! HOME-08): when the home last linked with a relay means when a monitor
//! of the home last established a link, to within a minute. A link
//! thread writes it on link-up only when the value its snapshot holds is
//! more than a minute old, or absent, and every display shows the
//! store's value only. The monitor's links run on a clock the test moves
//! by hand, its date with it.

mod common;

use climon2_core::{layout::HomeLayout, pairing::Relay};
use climon2_monitor::{LinkState, Monitor, listing};
use common::*;
use std::{
    path::Path,
    sync::Arc,
    thread,
    time::{Duration, Instant, UNIX_EPOCH},
};

/// No jitter, a first delay of 1 second.
const STEADY: &str = r#"{"monitor": {"limits": {"retry":
    {"initial_ms": 1000, "cap_ms": 8000, "jitter_percent": 0}}}}"#;
/// 2026-11-30 00:00:00 UTC.
const MIDNIGHT: u64 = 20_787 * 86_400;

/// The one record `root` keeps.
fn kept(root: &Path) -> Relay {
    let [relay] = records(root).try_into().unwrap();
    relay
}

/// Steps `monitor` until `done`.
fn until(monitor: &mut Monitor, mut done: impl FnMut(&Monitor) -> bool) {
    let deadline = Instant::now() + WAIT;
    while !done(monitor) {
        assert!(Instant::now() < deadline, "{:?}", monitor.relays());
        monitor.step(&climon2_monitor::System, &Fake);
        thread::sleep(Duration::from_millis(5));
    }
}

/// Steps `monitor` until its link to `relay` waits to redial, then moves
/// `clock` on to the redial.
fn redials(monitor: &mut Monitor, relay: &climon2_link::PublicKey, clock: &Manual) {
    let mut next = None;
    until(monitor, |monitor| match monitor.link_state(relay) {
        Some(LinkState::Redialling { next: at, .. }) => {
            next = Some(at);
            true
        }
        _ => false,
    });
    let next = next.unwrap();
    clock.advance(next - climon2_monitor::Clock::now(clock));
}

/// STO-07 and HOME-08 (#786): a link-up with no last-linked time stored
/// writes its own; one with a stored time a minute old writes nothing;
/// one with a stored time more than a minute old writes its own. The
/// monitor's dialog and `list` show what the store holds, never a later
/// time of the monitor's own.
#[test]
fn home_08_a_link_up_writes_the_last_linked_time_only_when_it_is_over_a_minute_old() {
    let (_directory, root) = home();
    let relay = TestRelay::new();
    let (mut stored, own) = record(&relay, "buildbox");
    stored.last_linked_at = None;
    remember(&root, std::slice::from_ref(&stored));
    let clock = Manual::dated(UNIX_EPOCH + Duration::from_secs(MIDNIGHT + 30));
    let mut monitor = started_on(&root, STEADY, Arc::new(clock.clone()));
    let key = relay.identity.public();
    let linked = |monitor: &Monitor| monitor.link_state(&key) == Some(LinkState::Linked);
    let day = |day: &'static str| move |monitor: &Monitor| monitor.relays()[0].last_linked == day;

    // Absent: written.
    let served = relay.serve(own.public());
    until(&mut monitor, linked);
    assert_eq!(kept(&root).last_linked_at, Some(MIDNIGHT + 30));
    until(&mut monitor, day("2026-11-30"));

    // Another monitor of the home linked the day before, a minute before
    // this one's next link-up: nothing is written.
    let mut earlier = kept(&root);
    earlier.last_linked_at = Some(MIDNIGHT - 29);
    remember(&root, std::slice::from_ref(&earlier));
    until(&mut monitor, day("2026-11-29"));
    served.drop_link();
    redials(&mut monitor, &key, &clock);
    let wall = |clock: &Manual| {
        let wall = climon2_monitor::Clock::wall(clock);
        wall.duration_since(UNIX_EPOCH).unwrap().as_secs()
    };
    assert_eq!(wall(&clock), MIDNIGHT + 31);
    let served = relay.serve(own.public());
    until(&mut monitor, linked);
    assert_eq!(kept(&root).last_linked_at, Some(MIDNIGHT - 29));
    let home = HomeLayout::at(&root).unwrap();
    let listed = listing::list(&home).unwrap();
    assert_eq!(listed[0].last_linked_at, Some(MIDNIGHT - 29));
    assert_eq!(monitor.relays()[0].last_linked, "2026-11-29");

    // More than a minute old: written.
    served.drop_link();
    redials(&mut monitor, &key, &clock);
    let now = wall(&clock);
    assert!(now > MIDNIGHT + 31, "{now}");
    let served = relay.serve(own.public());
    until(&mut monitor, linked);
    assert_eq!(kept(&root).last_linked_at, Some(now));
    until(&mut monitor, day("2026-11-30"));
    drop(served);
    leave(&mut monitor);
}
