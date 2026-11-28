//! #502 (ADV-01, ADV-04, ADV-05, SEL-01): the hub monitor's side of
//! advertisement, through the monitor library's own interface. Relays made
//! here from the link code listen on loopback and advertise what each test
//! scripts; the monitor dials the relays its home's `links/relays.json`
//! remembers and lists their sessions beside its local ones.
#![cfg(unix)]

mod common;

use climon2_link::{Advertisement, Ended, HubClose, Link};
use climon2_monitor::{Action, Canvas, Choice, Event, LOCAL, Offer, SessionAt};
use common::*;
use std::time::{Duration, Instant};

/// ADV-05 and SEL-01 through the library: a local session and sessions on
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
    assert_eq!(
        monitor.act(select, Instant::now(), &Fake),
        [Event::Selected]
    );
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
#[test]
fn adv_04_a_reconnect_discards_what_the_relay_held_and_follows_its_address() {
    let (_directory, root) = home();
    let relay = TestRelay::new();
    let (mut stored, own) = record(&relay, "buildbox");
    remember(&root, std::slice::from_ref(&stored));
    let served = relay.serve(own.public());
    let mut monitor = started(&root);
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
    again.drop_link();
    assert!(!moved.dialled_within(Duration::from_secs(1)));
    leave(&mut monitor);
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
    assert!(!relay.dialled_within(Duration::from_secs(1)));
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
    assert!(!relay.dialled_within(Duration::from_secs(1)));
    leave(&mut monitor);
    drop(monitor);

    let mut monitor = started(&root);
    assert!(!relay.dialled_within(Duration::from_secs(1)), "restarted");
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
