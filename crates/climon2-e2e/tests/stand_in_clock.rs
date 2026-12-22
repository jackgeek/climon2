//! A link peer stand-in on the hub monitor's links' clock (#1798): the test
//! moves one clock file, which the packaged hub monitor reads through its
//! `CLIMON2_MONITOR_LINK_CLOCK` hook and the stand-in follows, so both ends
//! of the link keep the same time and no real time passes on either.
//! Against a release archive, whose hub monitor reads no hook and keeps
//! real time, the stand-in keeps real time too (owner, Q15).
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use climon2_link::{Advertisement, Session};
use climon2_test_term::{give_up, hook_clock::StillClock};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use support::{
    Package,
    library::archive,
    pair::{hub_monitor_in, leave, lists, logged, pair_piped},
    proxy::{Direction, Proxy},
    stand_in::StandInRelay,
};

/// How long an established end hears nothing before it loses the link.
const SILENCE: u64 = 15_000;

/// A session the stand-in advertises.
fn advertised() -> Advertisement {
    let mut id = [0x5e; 16];
    id[6] = 0x40;
    id[8] = 0x80;
    Advertisement::Session(Session {
        id,
        encoding: 1,
        command: b"quiet-cmd".to_vec(),
        arguments: Vec::new(),
        working_directory: b"/".to_vec(),
        depth: 1,
        created_at: *b"2026-11-27T09:30:00.000Z",
        release: "0.0.0-stand-in".to_owned(),
    })
}

/// What a test build's log says once a link's thread, with its clock
/// standing still `at` milliseconds past its origin, has evaluated the
/// link's silence and kept it, having last heard a unit at `heard`.
fn kept_link(at: u64, heard: u64) -> String {
    format!("test hook: link kept at {at} ms, last heard at {heard} ms, on a clock standing still")
}

/// LOSS-01 against a stand-in, on one clock (#1798): the proxy stops
/// carrying the stand-in's bytes once the link is up, and the hub monitor,
/// hearing nothing, keeps the link at 14.999 seconds on its links' clock
/// and loses it at 15 seconds exactly. The stand-in follows the same clock
/// file, so its keepalives fall due as the monitor's do; the proxy drops
/// them. A release archive reads no hook, so there is nothing to hold
/// there.
#[test]
fn a_hub_monitor_loses_a_silent_stand_in_15_seconds_after_it_last_heard_it() {
    if archive() {
        return;
    }
    let hub = Package::new();
    let clock = StillClock::stopped(hub.isolation.home().join("monitor-link-clock"));
    let stand_in = StandInRelay::advertising(vec![advertised()]);
    stand_in.clock().follow(clock.file());
    let cut = Arc::new(AtomicBool::new(false));
    let cutting = Arc::clone(&cut);
    let proxy = Proxy::tampering(stand_in.address(), move |chunk, bytes| {
        let dropped = chunk.direction == Direction::ToHub && cutting.load(Ordering::SeqCst);
        if dropped { Vec::new() } else { bytes.to_vec() }
    });
    let pin = format!("{}\n", stand_in.pin());
    let output = pair_piped(&hub, &proxy.address().to_string(), &pin, &[]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let hook = [("CLIMON2_MONITOR_LINK_CLOCK", clock.file().to_str().unwrap())];
    let mut monitor = hub_monitor_in(&hub, serde_json::json!({}), &hook);
    lists(&mut monitor, &[&["stand-in", "quiet-cmd"]]);
    cut.store(true, Ordering::SeqCst);

    clock.set(SILENCE - 1);
    let short = kept_link(SILENCE - 1, 0);
    give_up::wait_for("the link kept at 14.999 s", || {
        logged(&hub, "monitor").contains(&short).then_some(())
    });
    assert!(
        !monitor.screen().contains("Link lost"),
        "lost before 15 seconds:\n{}",
        monitor.screen()
    );
    clock.set(SILENCE);
    lists(&mut monitor, &[&["Link lost", "stand-in", "quiet-cmd"]]);

    leave(monitor);
    drop(proxy);
    stand_in.finish();
}

/// Against a release archive (owner, Q15): a hub monitor that keeps real
/// time keeps its link to an idle stand-in past the 15 seconds it allows a
/// silent link, for the stand-in keeps real time too and sends its
/// keepalives as they fall due. The test waits, through give-up code, until
/// the stand-in's own link clock is past the silence limit; the link it
/// first made is the one still up. A test build's run holds the same
/// limit on one still clock in the test above.
#[test]
fn a_release_hub_monitor_keeps_its_link_to_an_idle_stand_in_past_15_seconds() {
    if !archive() {
        return;
    }
    let hub = Package::new();
    let stand_in = StandInRelay::advertising(vec![advertised()]);
    let pin = format!("{}\n", stand_in.pin());
    let output = pair_piped(&hub, &stand_in.address().to_string(), &pin, &[]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let mut monitor = hub_monitor_in(&hub, serde_json::json!({}), &[]);
    lists(&mut monitor, &[&["stand-in", "quiet-cmd"]]);
    let dials = stand_in.dials();

    let past = Duration::from_millis(SILENCE * 3 / 2);
    give_up::wait_for("the stand-in's clock past the silence limit", || {
        (stand_in.clock().running() > past).then_some(())
    });
    lists(&mut monitor, &[&["stand-in", "quiet-cmd"]]);
    assert!(
        !monitor.screen().contains("Link lost"),
        "lost the idle stand-in:\n{}",
        monitor.screen()
    );
    assert!(
        !logged(&hub, "monitor").contains("link lost"),
        "lost the idle stand-in:\n{}",
        logged(&hub, "monitor")
    );
    assert_eq!(stand_in.dials(), dials, "relinked to the idle stand-in");

    leave(monitor);
    stand_in.finish();
}
