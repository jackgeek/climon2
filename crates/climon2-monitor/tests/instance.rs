//! #707 (HOME-03 at the Contract layer; spec #705, R2 and G5): a monitor's
//! monitor instance ID, through the monitor library's own interface. Relays
//! made from the link code listen on loopback and say which instance each
//! Hello stated; the monitor's links run on a clock the test moves, so a
//! redial waits for no real time.

mod common;

use climon2_link::{MonitorInstance, PublicKey};
use climon2_monitor::{LinkState, Monitor};
use common::*;
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

/// A monitor in a home of its own, on a clock the test moves.
struct Started {
    _directory: tempfile::TempDir,
    root: PathBuf,
    monitor: Monitor,
    clock: Manual,
    /// Its key for each relay it remembers.
    own: Vec<PublicKey>,
}

/// A monitor started in a home that remembers `relays`.
fn remembering(relays: &[&TestRelay]) -> Started {
    let (directory, root) = home();
    let (stored, own): (Vec<_>, Vec<_>) = relays
        .iter()
        .enumerate()
        .map(|(at, relay)| record(relay, &format!("relay-{at}")))
        .map(|(stored, own)| (stored, own.public()))
        .unzip();
    remember(&root, &stored);
    let clock = Manual::new();
    let monitor = started_on(&root, CONFIG, Arc::new(clock.clone()));
    Started {
        _directory: directory,
        root,
        monitor,
        clock,
        own,
    }
}

/// The INFO records in which the monitors of `root` name their instance.
fn recorded(root: &Path) -> Vec<String> {
    monitor_log(root)
        .lines()
        .filter(|line| line.contains(" INFO ") && line.contains("monitor instance"))
        .map(str::to_owned)
        .collect()
}

/// HOME-03 (R2): a monitor draws its monitor instance ID once, when it
/// starts, and states that one value on every dial to every relay, a
/// redial included. It is random: never the relay's 16 zero bytes, and
/// another monitor's is another.
///
/// G5: each monitor writes one INFO record at its start with the first 8
/// hexadecimal digits of its instance, and none when it dials.
#[test]
fn home_03_a_monitor_states_one_instance_on_every_dial_to_every_relay() {
    let (first, second) = (TestRelay::new(), TestRelay::new());
    let mut started = remembering(&[&first, &second]);
    let served = first.serve(started.own[0]);
    let other = second.serve(started.own[1]);
    let stated = served.instance();
    assert_eq!(other.instance(), stated, "every relay");
    assert_ne!(stated, MonitorInstance::RELAY, "a random value");

    served.drop_link();
    let key = first.identity.public();
    let deadline = Instant::now() + GENEROUS;
    let redialling =
        |monitor: &Monitor| matches!(monitor.link_state(&key), Some(LinkState::Redialling { .. }));
    while !redialling(&started.monitor) {
        assert!(Instant::now() < deadline, "the link is not lost");
        started.monitor.step(&climon2_monitor::System, &Fake);
        thread::yield_now();
    }
    let again = first.serve(started.own[0]);
    started.clock.advance(Duration::from_secs(3_600));
    assert_eq!(again.instance(), stated, "every dial");

    let named = format!("monitor=\"{}\"", stated.short());
    let records = recorded(&started.root);
    assert_eq!(records.len(), 1, "once, at its start: {records:?}");
    assert!(records[0].contains(&named), "{records:?}");

    let third = TestRelay::new();
    let mut another = remembering(&[&third]);
    let elsewhere = third.serve(another.own[0]).instance();
    assert_ne!(elsewhere, stated, "another monitor, another instance");
    let named = format!("monitor=\"{}\"", elsewhere.short());
    let records = recorded(&another.root);
    assert!(records[0].contains(&named), "{records:?}");
    leave(&mut another.monitor);
    leave(&mut started.monitor);
}
