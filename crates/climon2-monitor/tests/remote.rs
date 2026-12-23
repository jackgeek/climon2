//! #502 (ADV-01, ADV-04, ADV-05, SEL-04): the hub monitor's side of
//! advertisement, through the monitor library's own interface. Relays made
//! here from the link code listen on loopback and advertise what each test
//! scripts; the monitor dials the relays its home's `links/relays.json`
//! remembers and lists their sessions beside its local ones.

mod common;

use climon2_link::{Advertisement, Ended, HubClose, Link, Opening, Revisions};
use climon2_monitor::{
    Action, Canvas, Choice, Event, LOCAL, LinkState, Offer, SessionAt, System as Clock,
};
use common::*;
use std::{sync::Arc, time::Duration};

/// A redial wait long enough that a dial made without waiting is told
/// apart from one made after it, with no jitter, which would otherwise
/// shorten it by up to a fifth.
const SLOW_REDIAL: &str = "monitor.limits.retry = { initial_ms = 1000, jitter_percent = 0 }";

/// ADV-05 and SEL-04 through the library: a local session and sessions on
/// two relays share one session ID and are three rows, each with its
/// machine, `local` or the relay's name. A remote row whose relay
/// refuses its session stream is selected without acquiring and shows no
/// content, and offers Delete as a local row does (#503).
#[test]
fn adv_05_remote_sessions_are_listed_beside_local_ones_by_machine() {
    let (_directory, root) = home();
    uncertain(&root, &id(1), "top");
    let (first, second) = (TestRelay::new(), TestRelay::new());
    let (first_record, first_own) = record(&first, "buildbox");
    let (second_record, second_own) = record(&second, "laptop");
    remember(&root, &[first_record, second_record]);
    let on_first = first.serve(first_own.public());
    let on_second = second.serve(second_own.public());
    let mut monitor = started(&root);
    on_first.say(session(1, "vim"));
    on_first.say(Advertisement::SnapshotComplete);
    on_second.say(session(1, "htop"));
    until_rows(
        &mut monitor,
        &[
            "Unavailable|local|top",
            "Unavailable|laptop|htop",
            "Unavailable|buildbox|vim",
        ],
    );
    let mut ids: Vec<_> = monitor.rows().into_iter().map(|row| row.id).collect();
    ids.sort();
    let remote = SessionAt::remote(first.identity.public(), id(1));
    let mut expected = [
        SessionAt::local(id(1)),
        SessionAt::remote(second.identity.public(), id(1)),
        remote.clone(),
    ];
    expected.sort();
    assert_eq!(ids, expected);
    let select = Action::Choose(Choice::Select(remote.clone()));
    assert_eq!(monitor.act(select, now(), &Fake), [Event::Selected]);
    assert_eq!(monitor.selected(), Some(&remote));
    let rows = monitor.rows();
    let selected = monitor.session(&rows).unwrap();
    assert!(matches!(
        selected.canvas,
        Canvas::NoContent("Unavailable" | "Starting", _)
    ));
    assert_eq!(monitor.offer(&remote), Some(Offer::TerminateAndRemove));
    assert!(monitor.offer(&SessionAt::local(id(1))).is_some());
    assert_eq!(LOCAL, "local");

    leave(&mut monitor);
    let stopped = Link::Ended(Ended::Closed(HubClose::Stopped));
    assert_eq!(
        on_first.ended(),
        stopped,
        "a stopping monitor closes its links"
    );
    assert_eq!(on_second.ended(), stopped);
}

/// ADV-01 and ADV-04 through the library: a withdrawal drops a row that
/// was never connected; a reconnect, here to the address the store gives
/// now, discards what the relay advertised before and takes its fresh
/// snapshot, and a remote session keeps its identity across it (ADV-05).
/// A relay disconnected in the store meanwhile is not dialled again.
/// The links' clock stands still, so no redial comes due before the monitor
/// looks at the store: each look alone decides what is dialled.
#[test]
fn adv_04_a_reconnect_discards_what_the_relay_held_and_follows_its_address() {
    let (_directory, root) = home();
    let relay = TestRelay::new();
    let (mut stored, own) = record(&relay, "buildbox");
    remember(&root, std::slice::from_ref(&stored));
    let served = relay.serve(own.public());
    let clock = Manual::new();
    let mut monitor = started_on(&root, CONFIG, Arc::new(clock.clone()));
    served.say(session(1, "vim"));
    served.say(session(2, "top"));
    served.say(session(3, "htop"));
    served.say(Advertisement::SnapshotComplete);
    until_rows(
        &mut monitor,
        &[
            "Unavailable|buildbox|vim",
            "Unavailable|buildbox|top",
            "Unavailable|buildbox|htop",
        ],
    );
    served.say(Advertisement::Withdrawn(id(3).bytes()));
    until_rows(
        &mut monitor,
        &["Unavailable|buildbox|vim", "Unavailable|buildbox|top"],
    );
    let before = SessionAt::remote(relay.identity.public(), id(2));
    assert!(monitor.rows().iter().any(|row| row.id == before));

    let moved = relay.moved();
    stored.address = moved.address.to_string();
    remember(&root, std::slice::from_ref(&stored));
    let again = moved.serve(own.public());
    served.drop_link();
    again.say(session(2, "top"));
    again.say(Advertisement::SnapshotComplete);
    until_rows(&mut monitor, &["Unavailable|buildbox|top"]);
    assert_eq!(monitor.rows()[0].id, before, "the same remote session");

    stored.disconnected = true;
    remember(&root, std::slice::from_ref(&stored));
    again.drop_link_if_up();
    let key = relay.identity.public();
    until_link_state(&mut monitor, &key, LinkState::Over("disconnected"));
    clock.advance(Duration::from_secs(3_600));
    leave(&mut monitor);
    assert!(!moved.dialled_yet());
}

/// REV-02 through the library: a relay that comes back sharing no link
/// revision refuses the link as incompatible. Its rows say `Upgrade`, in
/// place of the `Unavailable` or `Disconnected` a lost link leaves, and it
/// is not redialled at the ordinary pace, 200 ms here, but once a minute
/// (K8). The pairing is kept: the store still remembers the relay. The
/// monitor's log names both lists and the machine to upgrade, once.
#[test]
fn rev_02_an_incompatible_relay_says_upgrade_and_is_redialled_slowly() {
    let (_directory, root) = home();
    let relay = TestRelay::new();
    let (stored, own) = record(&relay, "buildbox");
    remember(&root, std::slice::from_ref(&stored));
    let served = relay.serve(own.public());
    let clock = Manual::new();
    let steady = "monitor.limits.retry = { initial_ms = 200, jitter_percent = 0 }";
    let mut monitor = started_on(&root, steady, Arc::new(clock.clone()));
    served.say(session(1, "vim"));
    served.say(Advertisement::SnapshotComplete);
    until_rows(&mut monitor, &["Unavailable|buildbox|vim"]);

    let refused = relay.refuse_opening(Revisions::new(&[2, 3]).unwrap());
    served.drop_link();
    let key = relay.identity.public();
    let pace = Duration::from_millis(200);
    let next = climon2_monitor::Clock::now(&clock) + pace;
    let why = "link lost";
    until_link_state(&mut monitor, &key, LinkState::Redialling { why, next });
    clock.advance(pace);
    let theirs = Revisions::published();
    assert_eq!(refused.join().unwrap(), Opening::Incompatible { theirs });
    until_rows(&mut monitor, &["Upgrade|buildbox|vim"]);
    let next = climon2_monitor::Clock::now(&clock) + Duration::from_secs(60);
    let why = "incompatible";
    until_link_state(&mut monitor, &key, LinkState::Redialling { why, next });
    clock.advance(pace);
    clock.waits("redial wait");
    assert!(!relay.dialled_yet(), "redialled at the ordinary pace");
    monitor.step(&Clock, &Fake);
    assert_eq!(shown(monitor.rows().remove(0)), "Upgrade|buildbox|vim");
    let kept = (stored.name, stored.address, relay.identity.public());
    assert_eq!(remembered(&root), [(kept.0, kept.1, *kept.2.as_bytes())]);
    leave(&mut monitor);
    let log = monitor_log(&root);
    let refused = "relay link refused: it shares no link revision with this monitor \
                   (relay 2, 3; monitor 1): upgrade climon2 on this machine";
    assert_eq!(log.matches(refused).count(), 1, "{log}");
}

/// REV-05 (V14) and R16 through the library: a relay's release version
/// changes nothing the monitor does, whether older, newer or malformed.
/// Each link's establishment is logged with the release the relay
/// stated, its control characters removed.
#[test]
fn rev_05_a_relays_release_is_logged_and_changes_nothing() {
    for release in ["0.0.1", "99.12.7", "not\u{1b}[2J-a-version"] {
        let (_directory, root) = home();
        let relay = TestRelay::new();
        let (stored, own) = record(&relay, "buildbox");
        remember(&root, &[stored]);
        let served = relay.serve_release(release, own.public());
        let mut monitor = started(&root);
        served.say(session(1, "vim"));
        served.say(Advertisement::SnapshotComplete);
        until_rows(&mut monitor, &["Unavailable|buildbox|vim"]);
        leave(&mut monitor);
        let stopped = Link::Ended(Ended::Closed(HubClose::Stopped));
        assert_eq!(served.ended(), stopped);
        let log = monitor_log(&root);
        let shown = release.replace('\u{1b}', "");
        let linked = format!("relay linked relay=\"buildbox\" release=\"{shown}\"");
        assert_eq!(log.matches(&linked).count(), 1, "{log}");
    }
}

/// A monitor whose home has no `links/` folder remembers no relay: it has
/// no machine column and makes no folder.
#[test]
fn no_store_means_no_machine_column_and_no_links_folder() {
    let (_directory, root) = home();
    uncertain(&root, &id(1), "top");
    let mut monitor = started(&root);
    until_rows(&mut monitor, &["Unavailable|-|top"]);
    assert!(!root.join("links").exists());
    leave(&mut monitor);
}

/// A relay the user disconnected is never dialled, though the monitor
/// still remembers it and so shows a machine column.
#[test]
fn a_disconnected_relay_is_remembered_but_not_dialled() {
    let (_directory, root) = home();
    uncertain(&root, &id(1), "top");
    let relay = TestRelay::new();
    let (mut stored, _) = record(&relay, "buildbox");
    stored.disconnected = true;
    remember(&root, &[stored]);
    let mut monitor = started(&root);
    until_rows(&mut monitor, &["Unavailable|local|top"]);
    until_link_state(
        &mut monitor,
        &relay.identity.public(),
        LinkState::Over("disconnected"),
    );
    assert!(!relay.dialled_yet());
    leave(&mut monitor);
}

/// A dial meant for another relay is not a dial of this one: a test's
/// monitor redialling a port the system has since given another test's
/// relay reaches that relay, whose "not dialled" would fail (#821).
#[test]
fn a_dial_meant_for_another_relay_is_not_counted() {
    let (_directory, root) = home();
    let (relay, elsewhere) = (TestRelay::new(), TestRelay::new());
    let (mut stored, _) = record(&elsewhere, "elsewhere");
    stored.address = relay.address.to_string();
    remember(&root, &[stored]);
    let mut monitor = started(&root);
    assert!(!relay.next_dial_meant());
    leave(&mut monitor);
}

/// AUTH-05 through the library (U17, ST10): disconnecting a relay in the
/// store closes its live link at once as "hub monitor disconnected", and
/// nothing dials it, across a restart of the monitor, until it is
/// reconnected; then it is dialled at once, with no wait for a backoff.
#[test]
fn auth_05_a_disconnect_closes_the_link_and_lasts_until_reconnected() {
    let (_directory, root) = home();
    let relay = TestRelay::new();
    let (mut stored, own) = record(&relay, "buildbox");
    remember(&root, std::slice::from_ref(&stored));
    let served = relay.serve(own.public());
    let mut monitor = started(&root);
    served.say(session(1, "vim"));
    until_rows(&mut monitor, &["Unavailable|buildbox|vim"]);

    stored.disconnected = true;
    remember(&root, std::slice::from_ref(&stored));
    let disconnected = Link::Ended(Ended::Closed(HubClose::Disconnected));
    assert_eq!(served.ended(), disconnected);
    let key = relay.identity.public();
    until_link_state(&mut monitor, &key, LinkState::Over("disconnected"));
    assert!(!relay.dialled_yet());
    leave(&mut monitor);
    drop(monitor);

    let mut monitor = started(&root);
    until_link_state(&mut monitor, &key, LinkState::Over("disconnected"));
    assert!(!relay.dialled_yet(), "restarted");
    stored.disconnected = false;
    remember(&root, std::slice::from_ref(&stored));
    let again = relay.serve(own.public());
    again.say(session(2, "top"));
    until_rows(&mut monitor, &["Unavailable|buildbox|top"]);
    leave(&mut monitor);
    let stopped = Link::Ended(Ended::Closed(HubClose::Stopped));
    assert_eq!(again.ended(), stopped);
}

/// A monitor that is dropped without leaving still closes its links as
/// "hub monitor stopped" before it is gone.
#[test]
fn a_dropped_monitor_closes_its_links_as_stopped() {
    let (_directory, root) = home();
    let relay = TestRelay::new();
    let (stored, own) = record(&relay, "buildbox");
    remember(&root, &[stored]);
    let served = relay.serve(own.public());
    let mut monitor = started(&root);
    served.say(session(1, "vim"));
    until_rows(&mut monitor, &["Unavailable|buildbox|vim"]);
    drop(monitor);
    let stopped = Link::Ended(Ended::Closed(HubClose::Stopped));
    assert_eq!(served.ended(), stopped);
}

/// A link that ends is dialled again only once the redial wait,
/// `monitor.limits.retry.initial_ms`, has passed.
#[test]
fn a_link_that_ended_is_dialled_again_after_the_redial_wait() {
    let (_directory, root) = home();
    let relay = TestRelay::new();
    let (stored, own) = record(&relay, "buildbox");
    remember(&root, &[stored]);
    let served = relay.serve(own.public());
    let clock = Manual::new();
    let mut monitor = started_on(&root, SLOW_REDIAL, Arc::new(clock.clone()));
    let key = relay.identity.public();
    until_link_state(&mut monitor, &key, LinkState::Linked);
    served.drop_link();
    let next = climon2_monitor::Clock::now(&clock) + Duration::from_secs(1);
    let why = "link lost";
    until_link_state(&mut monitor, &key, LinkState::Redialling { why, next });
    clock.advance(Duration::from_millis(999));
    clock.waits("redial wait");
    assert!(!relay.dialled_yet(), "dialled before the redial wait");
    clock.advance(Duration::from_millis(1));
    relay.dialled();
    monitor.shut_down();
}
