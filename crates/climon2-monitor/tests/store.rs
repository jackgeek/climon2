//! #788 (STO-08, HOME-12; spec #705 as amended on 2026-12-08; resolutions
//! #775, items 3 to 5, #778, items 3 to 5, and #785): a monitor reads the
//! pairing store in one place, and no link ends because of the store. A
//! store that is damaged, unreadable or missing for a look leaves every
//! link as it was, and the monitor follows the store again at its first
//! good look. The roster alone starts and ends link threads, from the
//! looks. Each monitor runs its links on a clock the test moves by hand,
//! and each store failure is made by the test.

mod common;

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
/// The warning when looks start failing, and the line when they recover.
const FAILING: &str = "relay store unreadable";
const RECOVERED: &str = "relay store read again";

/// The relays file of the home at `root`.
fn relays_file(root: &Path) -> PathBuf {
    root.join("links/relays.json")
}

/// Steps `monitor` until `done` holds of it.
fn steps_until(monitor: &mut Monitor, what: &str, done: impl Fn(&Monitor) -> bool) {
    let deadline = Instant::now() + GENEROUS;
    while !done(monitor) {
        assert!(Instant::now() < deadline, "{what}");
        monitor.step(&climon2_monitor::System, &Fake);
        thread::sleep(Duration::from_millis(5));
    }
}

/// Steps `monitor` until its link to `relay` is `state`.
fn until_state(monitor: &mut Monitor, relay: &PublicKey, state: LinkState) {
    let what = format!("{state:?}");
    steps_until(monitor, &what, |monitor| {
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

/// Makes the file at `path` unreadable until the guard is dropped: its
/// open fails with the operating system's error. None where nothing
/// can, as for root on Unix, which reads any file.
fn unreadable(path: &Path) -> Option<Unreadable> {
    Unreadable::new(path)
}

#[cfg(unix)]
struct Unreadable(PathBuf);

#[cfg(unix)]
impl Unreadable {
    fn new(path: &Path) -> Option<Self> {
        use std::os::unix::fs::PermissionsExt;
        let refused = std::fs::Permissions::from_mode(0o000);
        std::fs::set_permissions(path, refused).unwrap();
        let guard = Self(path.to_owned());
        std::fs::read(path).is_err().then_some(guard)
    }
}

#[cfg(unix)]
impl Drop for Unreadable {
    fn drop(&mut self) {
        use std::os::unix::fs::PermissionsExt;
        let owner = std::fs::Permissions::from_mode(0o600);
        std::fs::set_permissions(&self.0, owner).unwrap();
    }
}

/// On Windows the file is held open with no sharing: every other open
/// fails with a sharing violation.
#[cfg(windows)]
struct Unreadable(#[allow(dead_code)] std::fs::File);

#[cfg(windows)]
impl Unreadable {
    fn new(path: &Path) -> Option<Self> {
        use std::os::windows::fs::OpenOptionsExt;
        let held = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(path)
            .unwrap();
        Some(Self(held))
    }
}

/// STO-08 (#778, items 3 and 5): with the store damaged, then
/// unreadable, under a running monitor, its linked relay stays linked and
/// its waiting relay keeps dialling. At the first good look a change
/// stored meanwhile is followed. The log has one warning for each run of
/// failed looks and one line for each recovery, however many looks fail.
#[test]
fn sto_08_a_store_that_cannot_be_read_costs_no_link() {
    let (_directory, root) = home();
    let (linked, waiting) = (TestRelay::new(), TestRelay::new());
    let (linked_record, linked_own) = record(&linked, "linked");
    let (waiting_record, waiting_own) = record(&waiting, "waiting");
    remember(&root, &[linked_record, waiting_record]);
    let clock = Manual::new();
    let mut monitor = started_on(&root, STEADY, Arc::new(clock.clone()));
    let served = linked.serve(linked_own.public());
    let up = linked.identity.public();
    until_state(&mut monitor, &up, LinkState::Linked);
    let down = waiting.identity.public();
    waiting.serve(waiting_own.public()).drop_link();
    let lost = |monitor: &Monitor| {
        let state = monitor.link_state(&down);
        matches!(
            state,
            Some(LinkState::Redialling {
                why: "link lost",
                ..
            })
        )
    };
    steps_until(&mut monitor, "lost", lost);

    let file = relays_file(&root);
    let mut relays = records(&root);
    std::fs::write(&file, "{").unwrap();
    until_logged(&mut monitor, &root, FAILING, 1);
    // Each failed look keeps the last good snapshot: the waiting relay
    // is still dialled when its second is up.
    clock.advance(Duration::from_secs(1));
    waiting.serve(waiting_own.public()).drop_link();
    steps_until(&mut monitor, "lost again", lost);
    assert_eq!(monitor.link_state(&up), Some(LinkState::Linked));

    relays[0].name = "renamed".to_owned();
    remember(&root, &relays);
    let named = |monitor: &Monitor| monitor.relays().iter().any(|relay| relay.name == "renamed");
    steps_until(&mut monitor, "renamed", named);
    until_logged(&mut monitor, &root, RECOVERED, 1);
    assert_eq!(monitor.link_state(&up), Some(LinkState::Linked));

    if let Some(guard) = unreadable(&file) {
        until_logged(&mut monitor, &root, FAILING, 2);
        assert_eq!(monitor.link_state(&up), Some(LinkState::Linked));
        drop(guard);
        relays[0].name = "again".to_owned();
        remember(&root, &relays);
        let again = |monitor: &Monitor| monitor.relays().iter().any(|relay| relay.name == "again");
        steps_until(&mut monitor, "renamed again", again);
        until_logged(&mut monitor, &root, RECOVERED, 2);
    }
    let log = monitor_log(&root);
    assert_eq!(log.matches(RECOVERED).count(), log.matches(FAILING).count());
    assert_eq!(monitor.link_state(&up), Some(LinkState::Linked));
    leave(&mut monitor);
    drop(served);
}

/// STO-08 (#778, item 3): a monitor started on a store it can't read
/// starts, holds no relay, and picks its relays up at the first good
/// look.
#[test]
fn sto_08_a_monitor_started_on_an_unreadable_store_picks_up_its_relays_later() {
    let (_directory, root) = home();
    let relay = TestRelay::new();
    let (stored, own) = record(&relay, "buildbox");
    remember(&root, std::slice::from_ref(&stored));
    let file = relays_file(&root);
    let contents = std::fs::read(&file).unwrap();
    std::fs::write(&file, "{").unwrap();
    let clock = Manual::new();
    let mut monitor = started_on(&root, STEADY, Arc::new(clock.clone()));
    assert!(monitor.relays().is_empty());
    until_logged(&mut monitor, &root, FAILING, 1);

    std::fs::write(&file, &contents).unwrap();
    let served = relay.serve(own.public());
    until_state(&mut monitor, &relay.identity.public(), LinkState::Linked);
    assert_eq!(monitor.relays().len(), 1);
    leave(&mut monitor);
    drop(served);
}

/// STO-08 (#778, item 4): a store missing at two looks ends the links of
/// the relays it held: they close as forgotten by the hub monitor, and
/// the relays are no longer listed. (One missing for a single look ends
/// nothing: the watcher's own tests show it, as no test here can make a
/// file missing for exactly one look.)
#[test]
fn sto_08_a_store_missing_for_two_looks_ends_its_links() {
    let (_directory, root) = home();
    let relay = TestRelay::new();
    let (stored, own) = record(&relay, "buildbox");
    remember(&root, std::slice::from_ref(&stored));
    let clock = Manual::new();
    let mut monitor = started_on(&root, STEADY, Arc::new(clock.clone()));
    let served = relay.serve(own.public());
    let key = relay.identity.public();
    until_state(&mut monitor, &key, LinkState::Linked);

    std::fs::remove_file(relays_file(&root)).unwrap();
    steps_until(&mut monitor, "forgotten", |monitor| {
        monitor.relays().is_empty()
    });
    let ended = served.ended();
    let forgotten = climon2_link::Ended::Closed(climon2_link::HubClose::Forgotten);
    assert_eq!(ended, climon2_link::Link::Ended(forgotten));
    leave(&mut monitor);
}

/// HOME-12, second half (#785, item 2): a relay forgotten and paired
/// again within one look keeps its link thread, which dials at once with
/// the new keypair, though it was waiting a minute to redial.
#[test]
fn home_12_a_relay_forgotten_and_paired_again_within_one_look_is_dialled_at_once() {
    let (_directory, root) = home();
    let relay = TestRelay::new();
    let (stored, own) = record(&relay, "buildbox");
    remember(&root, std::slice::from_ref(&stored));
    let clock = Manual::new();
    let mut monitor = started_on(&root, STEADY, Arc::new(clock.clone()));
    let key = relay.identity.public();
    relay.refuse(own.public(), RelayClose::Busy);
    let next = climon2_monitor::Clock::now(&clock) + Duration::from_secs(60);
    until_state(
        &mut monitor,
        &key,
        LinkState::Redialling { why: "busy", next },
    );

    let (again, new_own) = record(&relay, "buildbox");
    remember(&root, &[again]);
    let served = relay.serve(new_own.public());
    until_state(&mut monitor, &key, LinkState::Linked);
    leave(&mut monitor);
    drop(served);
}

/// HOME-12, second half (#785, item 1): a relay forgotten in one look and
/// paired again in a later one is dialled by a new link thread, with the
/// new keypair, while the old one closes its link as forgotten.
#[test]
fn home_12_a_relay_paired_again_after_a_forget_is_dialled_by_a_new_thread() {
    let (_directory, root) = home();
    let relay = TestRelay::new();
    let (stored, own) = record(&relay, "buildbox");
    remember(&root, std::slice::from_ref(&stored));
    let clock = Manual::new();
    let mut monitor = started_on(&root, STEADY, Arc::new(clock.clone()));
    let served = relay.serve(own.public());
    let key = relay.identity.public();
    until_state(&mut monitor, &key, LinkState::Linked);

    remember(&root, &[]);
    steps_until(&mut monitor, "forgotten", |monitor| {
        monitor.relays().is_empty()
    });
    let (again, new_own) = record(&relay, "buildbox");
    remember(&root, &[again]);
    let again = relay.serve(new_own.public());
    until_state(&mut monitor, &key, LinkState::Linked);
    let forgotten = climon2_link::Ended::Closed(climon2_link::HubClose::Forgotten);
    assert_eq!(served.ended(), climon2_link::Link::Ended(forgotten));
    leave(&mut monitor);
    drop(again);
}

/// #785, item 4: a stopping monitor with one link up and one dial under
/// way waits for the link to send its Close, never for the dial. The
/// links' clock stands still, so the stop, which gives up only after two
/// seconds on it, ends because every thread ended.
#[test]
fn a_stopping_monitor_waits_for_its_links_and_never_for_a_dial() {
    let (_directory, root) = home();
    let (linked, unanswering) = (TestRelay::new(), TestRelay::new());
    let (linked_record, linked_own) = record(&linked, "linked");
    let (dialled_record, _) = record(&unanswering, "dialled");
    remember(&root, &[linked_record, dialled_record]);
    let clock = Manual::new();
    let mut monitor = started_on(&root, STEADY, Arc::new(clock.clone()));
    let served = linked.serve(linked_own.public());
    until_state(&mut monitor, &linked.identity.public(), LinkState::Linked);
    let under_way = unanswering.unanswered();

    leave(&mut monitor);
    drop(monitor);
    let stopped = climon2_link::Ended::Closed(climon2_link::HubClose::Stopped);
    assert_eq!(served.ended(), climon2_link::Link::Ended(stopped));
    under_way.left();
}

/// #762 (M5), as the snapshot tells it (#788): a link established when
/// the store marks the relay as having forgotten the home is left with no
/// Close. Its end is logged with why the store withdrew it, not as a lost
/// link, with a line of counters that counts no violation of its own; and
/// the relay is then not dialled.
#[test]
fn a_link_the_store_withdraws_is_left_and_logged_for_why() {
    let (_directory, root) = home();
    let relay = TestRelay::new();
    let (stored, own) = record(&relay, "buildbox");
    remember(&root, std::slice::from_ref(&stored));
    let clock = Manual::new();
    let mut monitor = started_on(&root, STEADY, Arc::new(clock.clone()));
    let served = relay.serve(own.public());
    let key = relay.identity.public();
    until_state(&mut monitor, &key, LinkState::Linked);

    let mut marked = records(&root);
    marked[0].forgotten_by_relay = true;
    remember(&root, &marked);
    assert_eq!(
        served.ended(),
        climon2_link::Link::Ended(climon2_link::Ended::Lost)
    );
    let why = "why=\"the relay no longer remembers this monitor\"";
    until_logged(&mut monitor, &root, "relay link counters", 1);
    let log = monitor_log(&root);
    let ended: Vec<_> = log
        .lines()
        .filter(|line| line.contains("relay link ended"))
        .collect();
    assert!(matches!(ended[..], [line] if line.contains(why)), "{log}");
    let counters = log
        .lines()
        .find(|line| line.contains("relay link counters"));
    assert!(counters.unwrap().ends_with("violations=0"), "{log}");
    assert!(!log.contains("why=\"link lost\""), "{log}");
    leave(&mut monitor);
}
