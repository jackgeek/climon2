//! #513, #709, #712 (STO-05, STO-06, STO-07, CMD-04, HOME-01; resolution #407,
//! items 7 and 13-15; resolution #478, items 16 and 22; spec #705, M1 and
//! M6-M8): no monitor holds a home's links, so every monitor of a home
//! dials its own, and each acts on what the link commands and the home's
//! other monitors change, through the monitor library's own interface.
//! Relays made from the link code listen on loopback; the commands'
//! changes are made through the library's own `remembered` and `links`
//! modules, as `c2 monitor` makes them, or written to the store as
//! `c2 monitor pair` leaves it.

mod common;
#[path = "../../climon2-platform/tests/support/key_files.rs"]
mod key_files;

use climon2_core::{layout::HomeLayout, monitor::Edit};
use climon2_link::{Ended, HubClose, Link, PublicKey, RelayClose};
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

/// Steps each of `monitors` until `c2 monitor list` gives the first relay
/// as `done` wants it, and gives it; with no time bound.
fn listed_until(
    monitors: &mut [&mut Monitor],
    home: &HomeLayout,
    done: impl Fn(&listing::Listed) -> bool,
) -> listing::Listed {
    let deadline = Instant::now() + GENEROUS;
    loop {
        for monitor in monitors.iter_mut() {
            monitor.step(&Clock, &Fake);
        }
        let first = listing::list(home).unwrap().remove(0);
        if done(&first) {
            return first;
        }
        assert!(Instant::now() < deadline, "listed {first:?}");
        thread::sleep(Duration::from_millis(5));
    }
}

/// The files in `home`'s status folder.
fn status_files(home: &HomeLayout) -> Vec<std::path::PathBuf> {
    let entries = std::fs::read_dir(home.links().join("status")).unwrap();
    let mut files: Vec<_> = entries.map(|entry| entry.unwrap().path()).collect();
    files.sort();
    files
}

/// Seconds since the Unix epoch, now.
fn wall() -> u64 {
    let now = std::time::SystemTime::now();
    now.duration_since(std::time::UNIX_EPOCH).unwrap().as_secs()
}

/// CMD-04 (spec #705, S1-S4, S6) and STO-07 (ST7, M4): two monitors of one
/// home, one linked with a relay and one it refuses as full, each write
/// their live states to an owner-only status file of their own, under a
/// lock each holds. `list` gives the relay once, as `Linked`, with the
/// release the linked monitor heard. Once the linked monitor ends without
/// leaving, its states are ignored and its files deleted, and `list` gives
/// the other's `Relay full` and its reason. With none running it gives
/// what the store knows. The leftover `links/links-status.json` and
/// `links/monitor.lock` of an earlier build are neither read nor changed.
/// Every wait is for the effect, with no time bound.
///
/// STO-07 (Monitor, the hub monitor's side): when each relay last linked.
#[test]
fn cmd_04_each_running_monitor_writes_its_live_state_and_the_best_wins() {
    let (_directory, root) = home();
    let relay = TestRelay::answering(Streams::PLAY);
    let (stored, own) = record(&relay, "buildbox");
    remember(&root, &[stored]);
    let home = layout(&root);
    let leftover = [
        (home.links().join("monitor.lock"), "pid 1"),
        (
            home.links().join("links-status.json"),
            r#"{"version":1,"relays":[]}"#,
        ),
    ];
    for (path, contents) in &leftover {
        std::fs::write(path, contents).unwrap();
    }
    let before = wall();
    let mut monitors = [started(&root), started(&root)];
    let hub = own.public();
    let served = thread::scope(|scope| {
        let refused = scope.spawn(|| relay.refuse(hub, RelayClose::Full));
        let served = relay.serve_release("9.8.7", hub);
        let [first, second] = &mut monitors;
        let linked = listed_until(&mut [first, second], &home, |listed| {
            listed.state.as_deref() == Some("Linked")
        });
        assert_eq!(
            (linked.version.as_deref(), &linked.why),
            (Some("9.8.7"), &None)
        );
        let last = linked.last_linked_at.unwrap();
        assert!((before..=wall()).contains(&last), "{last} from {before}");
        assert_eq!(records(&root)[0].last_linked_at, Some(last));
        refused.join().unwrap();
        let full = |monitor: &Monitor| monitor.relays()[0].state == "Relay full";
        let deadline = Instant::now() + GENEROUS;
        while !(full(first) || full(second)) {
            assert!(Instant::now() < deadline, "no monitor was refused as full");
            first.step(&Clock, &Fake);
            second.step(&Clock, &Fake);
            thread::sleep(Duration::from_millis(5));
        }
        served
    });

    let files = status_files(&home);
    assert_eq!(files.len(), 4, "{files:?}");
    key_files::assert_owner_only_folder(&home.links().join("status"));
    for file in &files {
        key_files::assert_owner_only_file(file);
    }

    // The linked monitor ends without leaving: its lock goes, its files
    // stay until `list` finds them.
    let linked = monitors
        .iter()
        .position(|monitor| monitor.relays()[0].state == "Linked")
        .unwrap();
    let [first, second] = monitors;
    let (gone, mut left) = if linked == 0 {
        (first, second)
    } else {
        (second, first)
    };
    drop(gone);
    served.ended();
    let full = listed_until(&mut [&mut left], &home, |listed| {
        listed.state.as_deref() == Some("Relay full")
    });
    assert_eq!(
        (full.version, full.why.as_deref()),
        (None, Some("relay full"))
    );
    assert_eq!(status_files(&home).len(), 2);

    leave(&mut left);
    drop(left);
    let none = listing::list(&home).unwrap().remove(0);
    assert_eq!((none.state, none.version, none.why), (None, None, None));
    assert_eq!(status_files(&home), Vec::<std::path::PathBuf>::new());
    for (path, contents) in &leftover {
        assert_eq!(std::fs::read_to_string(path).unwrap(), *contents);
    }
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
