//! #513 (STO-05, STO-06, STO-07, CMD-04; resolution #407, items 7 and
//! 13-15; resolution #478, items 16 and 22): which monitor holds a home's
//! links, and how a running one acts on what the link commands change,
//! through the monitor library's own interface. Relays made from the link
//! code listen on loopback; the commands' changes are made through the
//! library's own `remembered` and `links` modules, as `c2 monitor` makes
//! them, or written to the store as `c2 monitor pair` leaves it.

mod common;

use climon2_core::{layout::HomeLayout, monitor::Edit};
use climon2_monitor::{Monitor, System as Clock, links, listing, remembered};
use common::*;
use std::{
    path::Path,
    thread,
    time::{Duration, Instant},
};

/// What the strip says on a monitor that does not hold the links.
const ELSEWHERE: &str = "○ another monitor holds this home's links: local sessions only";
const ROW: &str = "Running|buildbox|remote-title";

/// Steps `monitor` until `done` holds of it.
fn until(monitor: &mut Monitor, done: impl Fn(&Monitor) -> bool) {
    let deadline = Instant::now() + WAIT;
    while !done(monitor) {
        assert!(
            Instant::now() < deadline,
            "rows {:?}, strip {:?}",
            monitor.rows(),
            monitor.strip(None)
        );
        monitor.step(&Clock, &Fake);
        thread::sleep(Duration::from_millis(5));
    }
}

fn layout(root: &Path) -> HomeLayout {
    HomeLayout::at(root).unwrap()
}

/// STO-06 (ST14-15): a relay paired while the monitor runs, in a home that
/// had no `links/` folder when it started, is dialled, and its rows name
/// it; renamed, its rows take the new name.
#[test]
fn sto_06_a_relay_paired_while_the_monitor_runs_is_dialled() {
    let (_directory, root) = home();
    let mut monitor = started(&root);
    assert_eq!(monitor.strip(None), None);
    let relay = TestRelay::answering(Streams::PLAY);
    let (stored, own) = record(&relay, "buildbox");
    let served = relay.serve(own.public());
    remember(&root, &[stored]);
    served.say(session(1, "vim"));
    until_rows(&mut monitor, &[ROW]);
    assert_eq!(monitor.strip(None).as_deref(), Some("● buildbox"));

    let renamed = Edit::Name("yak".to_owned());
    remembered::edit(&layout(&root), "buildbox", &renamed).unwrap();
    until_rows(&mut monitor, &["Running|yak|remote-title"]);
    until(&mut monitor, |monitor| {
        monitor.strip(None).as_deref() == Some("● yak")
    });
    leave(&mut monitor);
}

/// STO-04, STO-06: a relay forgotten while the monitor runs, then paired
/// again, is dialled again with its new pairing's key.
#[test]
fn sto_06_a_relay_forgotten_and_paired_again_is_dialled_again() {
    let (_directory, root) = home();
    let relay = TestRelay::answering(Streams::PLAY);
    let (stored, own) = record(&relay, "buildbox");
    remember(&root, &[stored]);
    let mut monitor = started(&root);
    let served = relay.serve(own.public());
    served.say(session(1, "vim"));
    until_rows(&mut monitor, &[ROW]);

    links::forget(&layout(&root), "buildbox").unwrap();
    served.ended();
    let (again, own) = record(&relay, "buildbox");
    let served = relay.serve(own.public());
    remember(&root, &[again]);
    served.say(session(1, "vim"));
    until(&mut monitor, |monitor| {
        monitor.strip(None).as_deref() == Some("● buildbox")
    });
    leave(&mut monitor);
}

/// STO-05 (ST13): a second monitor in the same home holds no link: it says
/// another monitor holds them and dials nothing. Once the first exits, it
/// takes the links over and dials.
#[test]
fn sto_05_a_second_monitor_takes_the_links_over_once_the_first_exits() {
    let (_directory, root) = home();
    let relay = TestRelay::answering(Streams::PLAY);
    let (stored, own) = record(&relay, "buildbox");
    remember(&root, &[stored]);
    let mut first = started(&root);
    let served = relay.serve(own.public());
    served.say(session(1, "vim"));
    until_rows(&mut first, &[ROW]);

    assert!(!first.links_held_elsewhere());
    let mut second = started(&root);
    until(&mut second, |monitor| {
        monitor.strip(None).as_deref() == Some(ELSEWHERE)
    });
    assert!(second.links_held_elsewhere());
    for _ in 0..40 {
        second.step(&Clock, &Fake);
        thread::sleep(Duration::from_millis(10));
    }
    assert!(second.rows().is_empty(), "{:?}", second.rows());

    leave(&mut first);
    served.ended();
    let served = relay.serve(own.public());
    drop(first);
    served.say(session(1, "vim"));
    until_rows(&mut second, &[ROW]);
    assert_eq!(second.strip(None).as_deref(), Some("● buildbox"));
    assert!(!second.links_held_elsewhere());
    leave(&mut second);
}

/// CMD-04 (CM22), STO-07 (ST7): the monitor holding the links records in
/// the store when each relay last linked, and writes each one's live state
/// for `list`: its state, the release it stated, and why its link is down,
/// as the store's own decisions override.
///
/// STO-07 (Monitor, the hub monitor's side): when each relay last linked.
#[test]
fn cmd_04_the_monitor_holding_the_links_writes_their_live_state() {
    let (_directory, root) = home();
    let relay = TestRelay::answering(Streams::PLAY);
    let (stored, own) = record(&relay, "buildbox");
    remember(&root, &[stored]);
    let mut monitor = started(&root);
    let served = relay.serve_release("9.8.7", own.public());
    served.say(session(1, "vim"));
    until_rows(&mut monitor, &[ROW]);
    let home = layout(&root);
    let listed = |monitor: &mut Monitor, state: &str| {
        until(monitor, |_| {
            let listed = listing::list(&home).unwrap();
            listed[0].state.as_deref() == Some(state)
        });
        listing::list(&home).unwrap().remove(0)
    };
    let linked = listed(&mut monitor, "Linked");
    assert_eq!(
        (linked.version.as_deref(), linked.why),
        (Some("9.8.7"), None)
    );
    let wall = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let last = linked.last_linked_at.unwrap();
    assert!(last.abs_diff(wall) < 60, "{last} against {wall}");
    assert_eq!(records(&root)[0].last_linked_at, Some(last));

    served.close(climon2_link::RelayClose::Cut);
    let cut = listed(&mut monitor, "On hold");
    assert_eq!(
        (cut.version.as_deref(), cut.why.as_deref()),
        (Some("9.8.7"), Some("cut"))
    );
    remembered::disconnect(&home, "buildbox").unwrap();
    let disconnected = listed(&mut monitor, "Disconnected");
    assert_eq!(disconnected.why.as_deref(), Some("disconnected"));

    // Owner decision, 2026-11-29: a dial the user asked for shows as
    // Dialling until it ends; this relay takes the connection but has not
    // answered yet. The monitor heard of the disconnect first.
    let key = relay.identity.public();
    let over = Some(climon2_monitor::LinkState::Over("disconnected"));
    until(&mut monitor, |monitor| monitor.link_state(&key) == over);
    remembered::reconnect(&home, "buildbox").unwrap();
    let dialling = listed(&mut monitor, "Dialling");
    assert_eq!(dialling.why, None);
    let served = relay.serve_release("9.8.7", own.public());
    listed(&mut monitor, "Linked");
    served.say(session(1, "vim"));
    leave(&mut monitor);
}

/// Owner decision, 2026-11-29: a Reconnect while the relay waits to be
/// dialled again shows it as Dialling until that dial ends; this relay
/// takes the connection but has not answered yet.
#[test]
fn a_reconnect_while_a_relay_waits_shows_it_dialling() {
    use climon2_monitor::{Action, Change, Linking};
    let (_directory, root) = home();
    let relay = TestRelay::answering(Streams::PLAY);
    let (stored, own) = record(&relay, "buildbox");
    remember(&root, &[stored]);
    let slow = r#"{"monitor": {"limits": {"retry":
        {"initial_ms": 30000, "cap_ms": 30000, "jitter_percent": 0}}}}"#;
    let mut monitor = started_with(&root, slow);
    let served = relay.serve(own.public());
    served.say(session(1, "vim"));
    until_rows(&mut monitor, &[ROW]);
    served.drop_link();
    let home = layout(&root);
    let state = |state: &'static str| {
        let home = home.clone();
        move |_: &Monitor| listing::list(&home).unwrap()[0].state.as_deref() == Some(state)
    };
    until(&mut monitor, state("Link lost"));
    let key = relay.identity.public();
    let reconnect = Action::Link(Linking::Relay(key, Change::Reconnect));
    monitor.act(reconnect, Instant::now(), &Fake);
    until(&mut monitor, state("Dialling"));
    let served = relay.serve(own.public());
    until(&mut monitor, state("Linked"));
    served.say(session(1, "vim"));
    leave(&mut monitor);
}
