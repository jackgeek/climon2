//! #513, #709 (STO-05, STO-06, STO-07, CMD-04, HOME-01; resolution #407,
//! items 7 and 13-15; resolution #478, items 16 and 22; spec #705, M1 and
//! M6-M8): no monitor holds a home's links, so every monitor of a home
//! dials its own, and each acts on what the link commands and the home's
//! other monitors change, through the monitor library's own interface.
//! Relays made from the link code listen on loopback; the commands'
//! changes are made through the library's own `remembered` and `links`
//! modules, as `c2 monitor` makes them, or written to the store as
//! `c2 monitor pair` leaves it.

mod common;

use climon2_core::{layout::HomeLayout, monitor::Edit};
use climon2_link::{Ended, HubClose, Link, PublicKey};
use climon2_monitor::{
    Action, Change, Event, LinkNews, Linking, Monitor, System as Clock, links, listing, remembered,
};
use common::*;
use std::{
    path::Path,
    thread,
    time::{Duration, Instant},
};

/// What the retired strip said on a monitor that did not hold the links.
const ELSEWHERE: &str = "another monitor holds this home's links";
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

/// Steps `first` and `second` until `done` holds of both.
fn both(first: &mut Monitor, second: &mut Monitor, done: impl Fn(&Monitor) -> bool) {
    let deadline = Instant::now() + GENEROUS;
    while !(done(first) && done(second)) {
        assert!(
            Instant::now() < deadline,
            "relays {:?} and {:?}",
            first.relays(),
            second.relays()
        );
        first.step(&Clock, &Fake);
        second.step(&Clock, &Fake);
        thread::sleep(Duration::from_millis(5));
    }
}

/// Whether `monitor` lists one relay, named `name`, in `state`.
fn lists(name: &'static str, state: &'static str) -> impl Fn(&Monitor) -> bool {
    move |monitor: &Monitor| {
        let listed = monitor.relays();
        listed.len() == 1 && listed[0].name == name && listed[0].state == state
    }
}

/// What a link action came to, as its monitor told its consumer.
fn news(events: Vec<Event>) -> Vec<LinkNews> {
    let told = |event| match event {
        Event::Link(news) => Some(news),
        _ => None,
    };
    events.into_iter().filter_map(told).collect()
}

fn ask(monitor: &mut Monitor, relay: PublicKey, change: Change) -> Vec<LinkNews> {
    let asked = Action::Link(Linking::Relay(relay, change));
    news(monitor.act(asked, Instant::now(), &Fake))
}

/// STO-05 (spec #705, M1 and M6-M8) through the library: two monitors of
/// one home both link, each with the ordinary strip and the full dialog,
/// its state live from its own link. A rename by command, a disconnect
/// from one monitor's dialog, a reconnect from the other's and an edit of
/// the address each reach both, and each applies it to its own link. A
/// change to a relay forgotten meanwhile is refused as no longer
/// remembered, and forgetting it again is no error. No `links/monitor.lock`
/// and no `links/links-status.json` is made.
#[test]
fn sto_05_every_monitor_of_a_home_links_and_follows_the_store() {
    let (_directory, root) = home();
    let relay = TestRelay::answering(Streams::PLAY);
    let (stored, own) = record(&relay, "buildbox");
    let key = relay.identity.public();
    remember(&root, &[stored]);
    let mut first = started(&root);
    let mut second = started(&root);
    let served = [relay.serve(own.public()), relay.serve(own.public())];
    for served in &served {
        served.say(session(1, "vim"));
    }
    for monitor in [&mut first, &mut second] {
        until_rows(monitor, &[ROW]);
        assert_eq!(monitor.strip(None).as_deref(), Some("● buildbox"));
        let listed = monitor.relays().remove(0);
        assert_eq!((listed.state, listed.offers.disconnect), ("Linked", true));
    }
    assert_ne!(served[0].instance(), served[1].instance());

    // A rename by command shows in both.
    let home = layout(&root);
    let renamed = Edit::Name("yak".to_owned());
    remembered::edit(&home, "buildbox", &renamed).unwrap();
    both(&mut first, &mut second, lists("yak", "Linked"));

    // A disconnect from one dialog closes both monitors' links.
    assert_eq!(
        ask(&mut first, key, Change::Disconnect),
        [LinkNews::Changed]
    );
    both(&mut first, &mut second, lists("yak", "Disconnected"));
    for served in served {
        let Link::Ended(Ended::Closed(HubClose::Disconnected)) = served.ended() else {
            panic!("each link closes as disconnected");
        };
    }
    let strip = |monitor: &Monitor| monitor.strip(None);
    assert_eq!(strip(&first), strip(&second));
    assert!(!strip(&first).unwrap().contains(ELSEWHERE));

    // A reconnect from the other dialog dials from both.
    assert_eq!(
        ask(&mut second, key, Change::Reconnect),
        [LinkNews::Changed]
    );
    let served = [relay.serve(own.public()), relay.serve(own.public())];
    both(&mut first, &mut second, lists("yak", "Linked"));

    // A new address is known to both; a linked monitor keeps its link.
    let moved = Change::Edit {
        name: None,
        address: Some("127.0.0.1:9".to_owned()),
    };
    assert_eq!(ask(&mut second, key, moved), [LinkNews::Changed]);
    let moved = |monitor: &Monitor| monitor.relays()[0].address == "127.0.0.1:9";
    both(&mut first, &mut second, moved);
    both(&mut first, &mut second, lists("yak", "Linked"));
    assert_eq!(
        records(&root)[0].name,
        "yak",
        "only the address was written"
    );

    // The first monitor forgets the relay; the second, which has not
    // looked at the store since, acts on it.
    assert_eq!(ask(&mut first, key, Change::Forget), [LinkNews::Changed]);
    let forgotten = [LinkNews::Refused(
        "this relay is no longer remembered".to_owned(),
    )];
    let renamed = Change::Edit {
        name: Some("ox".to_owned()),
        address: None,
    };
    assert_eq!(ask(&mut second, key, renamed), forgotten);
    assert_eq!(ask(&mut second, key, Change::Disconnect), forgotten);
    assert_eq!(ask(&mut second, key, Change::Reconnect), forgotten);
    assert_eq!(ask(&mut second, key, Change::Forget), [LinkNews::Changed]);
    both(&mut first, &mut second, |monitor| {
        monitor.relays().is_empty() && monitor.rows().is_empty()
    });
    for served in served {
        let Link::Ended(Ended::Closed(HubClose::Forgotten)) = served.ended() else {
            panic!("each link closes as forgotten");
        };
    }
    assert!(records(&root).is_empty());
    let made = |name: &str| home.links().join(name).exists();
    assert!(!made("monitor.lock") && !made("links-status.json"));
    leave(&mut first);
    leave(&mut second);
}

/// STO-05 (M7): a `links/monitor.lock` an earlier build left behind, even
/// one such a build's monitor still holds, is ignored: a monitor links.
#[test]
fn sto_05_a_leftover_links_lock_is_ignored() {
    let (_directory, root) = home();
    let relay = TestRelay::answering(Streams::PLAY);
    let (stored, own) = record(&relay, "buildbox");
    remember(&root, &[stored]);
    let lock = layout(&root).links().join("monitor.lock");
    let climon2_platform::home_lock::Taken::Held(_held) =
        climon2_platform::home_lock::take(&lock).unwrap()
    else {
        panic!("nothing else holds the old lock");
    };
    let mut monitor = started(&root);
    let served = relay.serve(own.public());
    served.say(session(1, "vim"));
    until_rows(&mut monitor, &[ROW]);
    assert_eq!(monitor.strip(None).as_deref(), Some("● buildbox"));
    leave(&mut monitor);
}

/// The requests in `heard` that carry input.
fn typed(heard: &[climon2_link::HubRecord]) -> Vec<Vec<u8>> {
    use climon2_link::HubStream;
    use climon2_link::client;
    let input = |record: &climon2_link::HubRecord| match &record.record {
        HubStream::Request(client::Request {
            arguments: client::Arguments::Input(input),
            ..
        }) => Some(input.bytes.clone()),
        _ => None,
    };
    heard.iter().filter_map(input).collect()
}

/// HOME-01 (spec #705, A11 and parity) through the library: two monitors
/// of one home each list a relay's session over a link of their own, told
/// apart by the monitor instance each states, and each opens its own
/// stream to it. Each takes control and types, and what it types crosses
/// its own link only. One exiting leaves the other linked and typing;
/// delete from that one crosses as a Kill on its own link.
#[test]
fn home_01_each_monitor_of_a_home_drives_a_remote_session_over_its_own_link() {
    use climon2_link::HubStream;
    use climon2_link::client;
    use climon2_monitor::{Choice, Drive, SessionAt};
    let (_directory, root) = home();
    let relay = TestRelay::answering(Streams::PLAY);
    let (stored, own) = record(&relay, "buildbox");
    remember(&root, &[stored]);
    let mut first = started(&root);
    let mut second = started(&root);
    let mut served = vec![relay.serve(own.public()), relay.serve(own.public())];
    for served in &served {
        served.say(session(1, "vim"));
    }
    let remote = SessionAt::remote(relay.identity.public(), id(1));
    let round = |monitor: &mut Monitor| {
        monitor.step(&Clock, &Fake);
        monitor.frame(Instant::now(), &Fake);
        monitor.painted(&Fake);
    };
    let taking = |monitor: &Monitor| monitor.taking(&Fake).is_some();
    let deadline = Instant::now() + GENEROUS;
    while !(taking(&first) && taking(&second)) {
        assert!(Instant::now() < deadline, "{:?}", first.rows());
        round(&mut first);
        round(&mut second);
        thread::sleep(Duration::from_millis(5));
    }
    assert_ne!(served[0].instance(), served[1].instance());
    for monitor in [&first, &second] {
        assert_eq!(monitor.selected(), Some(&remote));
    }
    for served in &served {
        let opened =
            |record: &&climon2_link::HubRecord| matches!(record.record, HubStream::Open(_));
        assert_eq!(served.heard().iter().filter(opened).count(), 1);
    }

    // What each types crosses its own link, and no other.
    let type_in = |monitor: &mut Monitor, text: &[u8]| {
        let typed = Action::Drive(Drive::Input(text.to_vec()));
        monitor.act(typed, Instant::now(), &Fake);
    };
    type_in(&mut first, b"one\r");
    type_in(&mut second, b"two\r");
    let deadline = Instant::now() + GENEROUS;
    let heard = || -> Vec<_> { served.iter().map(|served| typed(&served.heard())).collect() };
    while heard().iter().any(Vec::is_empty) {
        assert!(Instant::now() < deadline, "typed {:?}", heard());
        thread::sleep(Duration::from_millis(5));
    }
    let mut crossed = heard();
    crossed.sort();
    assert_eq!(crossed, [[b"one\r".to_vec()], [b"two\r".to_vec()]]);

    // The first exits: the second's link and its control are untouched.
    let own_link = |served: &Served| typed(&served.heard()) == [b"one\r".to_vec()];
    let firsts = served.iter().position(own_link).unwrap();
    leave(&mut first);
    drop(first);
    served.remove(firsts).ended();
    let served = served.remove(0);
    round(&mut second);
    assert!(taking(&second));
    type_in(&mut second, b"more\r");
    served.heard_until(|heard| typed(heard).len() == 2);

    let delete = Action::Choose(Choice::Delete(remote.clone()));
    second.act(delete, Instant::now(), &Fake);
    let deadline = Instant::now() + GENEROUS;
    while second.listed(&remote) {
        assert!(Instant::now() < deadline, "{:?}", second.rows());
        round(&mut second);
        thread::sleep(Duration::from_millis(5));
    }
    let killed = |record: &climon2_link::HubRecord| {
        matches!(
            &record.record,
            HubStream::Request(client::Request {
                arguments: client::Arguments::Kill(_),
                ..
            })
        )
    };
    assert!(served.heard().iter().any(killed));
    leave(&mut second);
}

/// STO-07 (ST7; spec #705, M4): a monitor records in the store when each
/// relay last linked, and `list` gives it with what the store knows of the
/// relay. CMD-04 (#793; resolution #779): `list` gives the running
/// monitor's own view of the relay, by its process ID and instance ID, its
/// state, release and why; a relay its user disconnected is the store's
/// one row, with no monitor.
///
/// STO-07 (Monitor, the hub monitor's side): when each relay last linked.
#[test]
fn cmd_04_list_gives_the_running_monitors_view_of_each_relay() {
    let (_directory, root) = home();
    let relay = TestRelay::answering(Streams::PLAY);
    let (stored, own) = record(&relay, "buildbox");
    remember(&root, &[stored]);
    let mut monitor = started(&root);
    let served = relay.serve_release("9.8.7", own.public());
    served.say(session(1, "vim"));
    until_rows(&mut monitor, &[ROW]);
    let home = layout(&root);
    let listed = |monitor: &mut Monitor, state: Option<&str>| {
        until(monitor, |_| {
            let listed = listing::list(&home).unwrap();
            let shown = match &listed[0].monitors[..] {
                [] => listed[0].state.as_deref(),
                [one] => one.state.as_deref(),
                _ => None,
            };
            shown == state && listed[0].last_linked_at.is_some()
        });
        listing::list(&home).unwrap().remove(0)
    };
    let linked = listed(&mut monitor, Some("Linked"));
    let [shown] = &linked.monitors[..] else {
        panic!("{linked:?}");
    };
    assert_eq!(shown.process, Some(std::process::id()));
    assert_eq!(shown.instance.as_ref().map(String::len), Some(32));
    assert_eq!(
        (shown.version.as_deref(), shown.why.as_deref()),
        (Some("9.8.7"), None)
    );
    assert_eq!(
        (linked.state.as_deref(), linked.why.as_deref()),
        (None, None)
    );
    let wall = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let last = linked.last_linked_at.unwrap();
    assert!(last.abs_diff(wall) < 60, "{last} against {wall}");
    assert_eq!(records(&root)[0].last_linked_at, Some(last));
    assert!(!home.links().join("links-status.json").exists());

    remembered::disconnect(&home, "buildbox").unwrap();
    let disconnected = listed(&mut monitor, Some("Disconnected"));
    assert_eq!(disconnected.why.as_deref(), Some("disconnected"));
    assert_eq!(disconnected.monitors, []);
    let key = relay.identity.public();
    let over = Some(climon2_monitor::LinkState::Over("disconnected"));
    until(&mut monitor, |monitor| monitor.link_state(&key) == over);
    served.ended();
    leave(&mut monitor);
}

/// Owner decision, 2026-11-29: a Reconnect while the relay waits to be
/// dialled again shows it as Dialling until that dial ends; this relay
/// takes the connection but has not answered yet.
#[test]
fn a_reconnect_while_a_relay_waits_shows_it_dialling() {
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
    let key = relay.identity.public();
    let state = |state: &'static str| move |monitor: &Monitor| monitor.relays()[0].state == state;
    until(&mut monitor, state("Link lost"));
    let reconnect = Action::Link(Linking::Relay(key, Change::Reconnect));
    monitor.act(reconnect, Instant::now(), &Fake);
    until(&mut monitor, state("Dialling"));
    let served = relay.serve(own.public());
    until(&mut monitor, state("Linked"));
    served.say(session(1, "vim"));
    leave(&mut monitor);
}
