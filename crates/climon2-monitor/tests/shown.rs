//! #789 (spec #705 as amended on 2026-12-08; resolutions #775, items 1, 2
//! and 6, and #778, items 6 and 7): a relay's link thread is the only
//! writer of its live link state, and the status strip and the links
//! dialog show one function of the relay's record and the thread's last
//! report. A store that cannot be read is told in both, as a notice that
//! is no link state. A write a link thread makes never costs a link. Each
//! monitor runs its links on a clock the test moves by hand, and each
//! store failure is made by the test.

mod common;

#[path = "../../climon2-platform/tests/support/key_files.rs"]
mod key_files;

use climon2_link::{PublicKey, RelayClose};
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

/// The relays file of the home at `root`.
fn relays_file(root: &Path) -> PathBuf {
    root.join("links/relays.json")
}

/// Steps `monitor` until `done` holds of it.
fn steps_until(monitor: &mut Monitor, what: &str, done: impl Fn(&Monitor) -> bool) {
    let deadline = Instant::now() + GENEROUS;
    while !done(monitor) {
        let notice = monitor.store_notice();
        assert!(
            Instant::now() < deadline,
            "{what}: {notice:?} {:?}",
            monitor.relays()
        );
        monitor.step(&climon2_monitor::System, &Fake);
        thread::sleep(Duration::from_millis(5));
    }
}

/// Steps `monitor` until the one relay its links dialog lists is
/// `state`, and its status strip says `strip`.
fn shows(monitor: &mut Monitor, state: &str, strip: &str) {
    let what = format!("{state}, {strip}");
    steps_until(monitor, &what, |monitor| {
        let listed = monitor.relays().first().map(|relay| relay.state);
        listed == Some(state) && monitor.strip(None).as_deref() == Some(strip)
    });
}

/// Steps `monitor` until its link to `relay` is `state`.
fn until_state(monitor: &mut Monitor, relay: &PublicKey, state: LinkState) {
    steps_until(monitor, &format!("{state:?}"), |monitor| {
        monitor.link_state(relay) == Some(state)
    });
}

/// Steps `monitor` until the log of the home at `root` says `line`
/// `times` times.
fn until_logged(monitor: &mut Monitor, root: &Path, line: &str, times: usize) {
    let what = format!("{line} {times} times");
    steps_until(monitor, &what, |_| {
        monitor_log(root).matches(line).count() >= times
    });
}

/// #775, item 2: the strip and the dialog show the thread's report while
/// the record says neither disconnected nor forgotten by the relay, and
/// Dialling before it reports anything; and Disconnected whatever it
/// reports once the record says so, while its link still closes.
#[test]
fn the_strip_and_the_dialog_show_the_record_and_the_threads_last_report() {
    let (_directory, root) = home();
    let relay = TestRelay::new();
    let (stored, own) = record(&relay, "buildbox");
    remember(&root, std::slice::from_ref(&stored));
    let clock = Manual::new();
    let mut monitor = started_on(&root, STEADY, Arc::new(clock.clone()));
    // Nothing reported yet: the dial is under way, and the relay does
    // not answer it.
    shows(&mut monitor, "Dialling", "○ buildbox");
    let under_way = relay.unanswered();
    shows(&mut monitor, "Dialling", "○ buildbox");
    drop(under_way);
    shows(&mut monitor, "Link lost", "○ buildbox");

    let served = relay.serve(own.public());
    clock.advance(Duration::from_secs(1));
    shows(&mut monitor, "Linked", "● buildbox");
    served.drop_link();
    shows(&mut monitor, "Link lost", "○ buildbox");

    let served = relay.serve(own.public());
    clock.advance(Duration::from_secs(2));
    shows(&mut monitor, "Linked", "● buildbox");
    let mut disconnected = records(&root);
    disconnected[0].disconnected = true;
    remember(&root, &disconnected);
    shows(&mut monitor, "Disconnected", "○ buildbox");
    let closed = climon2_link::Ended::Closed(climon2_link::HubClose::Disconnected);
    assert_eq!(served.ended(), climon2_link::Link::Ended(closed));
    shows(&mut monitor, "Disconnected", "○ buildbox");
    leave(&mut monitor);
}

/// #778, item 6: a damaged store is told at once in the strip and the
/// dialog, naming the file and the error, and the first good look clears
/// it. An unreadable one is told only once looks have failed for five
/// seconds on the links' clock. Neither changes how the relay is shown.
#[test]
fn a_store_that_cannot_be_read_is_told_at_once_when_damaged_and_after_five_seconds_when_unreadable()
{
    let (_directory, root) = home();
    let relay = TestRelay::new();
    let (stored, own) = record(&relay, "buildbox");
    remember(&root, std::slice::from_ref(&stored));
    let clock = Manual::new();
    let mut monitor = started_on(&root, STEADY, Arc::new(clock.clone()));
    let served = relay.serve(own.public());
    shows(&mut monitor, "Linked", "● buildbox");

    let file = relays_file(&root);
    let contents = std::fs::read(&file).unwrap();
    std::fs::write(&file, "{").unwrap();
    let told = |monitor: &Monitor| monitor.store_notice();
    steps_until(&mut monitor, "damage told", |monitor| {
        told(monitor).is_some()
    });
    let notice = told(&monitor).unwrap();
    assert!(notice.contains("relays.json"), "{notice}");
    assert!(notice.contains("damaged"), "{notice}");
    assert_eq!(monitor.strip(None), Some(notice));
    assert_eq!(monitor.relays()[0].state, "Linked", "no link state");

    std::fs::write(&file, &contents).unwrap();
    steps_until(&mut monitor, "damage cleared", |monitor| {
        told(monitor).is_none()
    });
    assert_eq!(monitor.strip(None).as_deref(), Some("● buildbox"));

    if let Some(unreadable) = key_files::make_unreadable(&file) {
        until_logged(&mut monitor, &root, "relay store unreadable", 2);
        for _ in 0..20 {
            monitor.step(&climon2_monitor::System, &Fake);
        }
        assert_eq!(told(&monitor), None, "not before five seconds");
        clock.advance(Duration::from_millis(4999));
        monitor.step(&climon2_monitor::System, &Fake);
        assert_eq!(told(&monitor), None, "not before five seconds");
        clock.advance(Duration::from_millis(1));
        monitor.step(&climon2_monitor::System, &Fake);
        let notice = told(&monitor).expect("told after five seconds");
        assert!(notice.contains(&file.display().to_string()), "{notice}");
        assert!(!notice.contains("damaged"), "{notice}");
        assert_eq!(monitor.strip(None), Some(notice));
        assert_eq!(monitor.relays()[0].state, "Linked", "no link state");
        drop(unreadable);
        steps_until(&mut monitor, "unreadable cleared", |monitor| {
            told(monitor).is_none()
        });
        assert_eq!(monitor.strip(None).as_deref(), Some("● buildbox"));
    }
    leave(&mut monitor);
    drop(served);
}

/// From now on every write the monitors of the home at `root` make to
/// their relays is refused, and nothing they read changes: a folder that
/// is not empty stands where the store's lock belongs, which no platform
/// opens as a file.
fn refuse_writes(root: &Path) {
    let lock = root.join("links/relays.lock");
    let _ = std::fs::remove_file(&lock);
    std::fs::create_dir(&lock).unwrap();
    std::fs::write(lock.join("held"), b"x").unwrap();
}

/// STO-09, the hub's half (#778, item 7): a link thread whose write of
/// the last-linked time is refused logs it and keeps its link. One whose
/// forgotten-by-relay mark is refused logs it and carries on: the relay
/// is shown as `Pair again` from the refusal itself, and dialled again a
/// minute later on the links' clock, when the mark is tried again.
#[test]
fn sto_09_a_refused_write_of_a_link_thread_is_logged_and_costs_no_link() {
    let (_directory, root) = home();
    let relay = TestRelay::new();
    let (stored, own) = record(&relay, "buildbox");
    remember(&root, std::slice::from_ref(&stored));
    refuse_writes(&root);
    let clock = Manual::new();
    let mut monitor = started_on(&root, STEADY, Arc::new(clock.clone()));
    let key = relay.identity.public();
    let served = relay.serve(own.public());
    until_state(&mut monitor, &key, LinkState::Linked);
    let unrecorded = "relay's link not recorded";
    until_logged(&mut monitor, &root, unrecorded, 1);
    assert_eq!(records(&root)[0].last_linked_at, stored.last_linked_at);
    // The link is kept: the relay's own Close still reaches the monitor.
    served.close(RelayClose::Stopping);
    let lost = |monitor: &Monitor| {
        let state = monitor.link_state(&key);
        matches!(state, Some(LinkState::Redialling { .. }))
    };
    steps_until(&mut monitor, "redialling", lost);

    clock.advance(Duration::from_secs(1));
    relay.refuse(own.public(), RelayClose::NotPaired);
    let pairs_again = |monitor: &Monitor| monitor.relays()[0].state == "Pair again";
    steps_until(&mut monitor, "Pair again", pairs_again);
    let unmarked = "relay's forgetting not recorded";
    until_logged(&mut monitor, &root, unmarked, 1);
    assert!(!records(&root)[0].forgotten_by_relay);
    let log = monitor_log(&root);
    let warned = |line: &str| {
        log.lines()
            .any(|each| each.contains(line) && each.contains("WARN"))
    };
    assert!(warned(unrecorded) && warned(unmarked), "{log}");

    clock.advance(Duration::from_secs(59));
    assert!(
        !relay.dialled_within(Duration::from_millis(600)),
        "too soon"
    );
    clock.advance(Duration::from_secs(1));
    relay.refuse(own.public(), RelayClose::NotPaired);
    until_logged(&mut monitor, &root, unmarked, 2);
    assert!(pairs_again(&monitor));
    leave(&mut monitor);
}
