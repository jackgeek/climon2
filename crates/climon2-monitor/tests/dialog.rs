//! #512 (DLG-01, DLG-02, LOSS-08, REV-05, story 98): what the links dialog
//! asks of the monitor library, through its own interface. Relays made
//! from the link code take the hub monitor's dials; the test lists the
//! relays as the dialog does, then edits, disconnects, reconnects and
//! forgets them, and reads what each came to, the rows, and the store.
//! Expectations come from the links dialog resolution of #474.

mod common;

use climon2_link::{Ended, HubClose, Link};
use climon2_monitor::{
    Action, Change, Event, LinkNews, Linking, Monitor, Offers, RelayView, System as Clock, Verdict,
};
use climon2_test_net::Refusing;
use common::*;
use std::time::Duration;

/// Steps `monitor` until `done` holds of it, at most [`WAIT`], and gives
/// every event the steps brought.
fn until(monitor: &mut Monitor, done: impl Fn(&Monitor) -> bool) -> Vec<Event> {
    let mut events = Vec::new();
    let reached = give_up::poll_for(|| {
        if done(monitor) {
            return Some(());
        }
        events.extend(monitor.step(&Clock, &Fake));
        None
    });
    assert!(reached.is_some(), "relays {:?}", monitor.relays());
    events
}

/// The one relay `monitor` lists, once it is in `state`, its state value
/// checked against its state (#848): none only while it is `Linked`.
fn listed(monitor: &mut Monitor, state: &str) -> RelayView {
    until(monitor, |monitor| {
        monitor
            .relays()
            .first()
            .is_some_and(|relay| relay.state == state)
    });
    let relay = monitor.relays().remove(0);
    let valued = relay
        .value
        .map_or(relay.state == "Linked", |value| labels(value, relay.state));
    assert!(valued, "{relay:?}");
    relay
}

fn ask(monitor: &mut Monitor, linking: Linking) -> Vec<Event> {
    monitor.act(Action::Link(linking), now(), &Fake)
}

/// DLG-01 and REV-05 (#474, items 2 and 3): a linked relay is listed with
/// its name, state, the release its Hello named, its address, the day it
/// last linked, its fingerprint and pairing date, and no reason; a relay
/// the user disconnected is listed with why and what happens next, and a
/// relay that forgot this hub monitor as Pair again. Each offers only the
/// actions that apply.
#[test]
fn dlg_01_each_relay_is_listed_with_its_state_release_and_offers() {
    let (_directory, root) = home();
    let relay = TestRelay::answering(Streams::PLAY);
    let (stored, own) = record(&relay, "buildbox");
    remember(&root, std::slice::from_ref(&stored));
    // The links' clock stands still on a date of the test's own, so the
    // day the link is recorded on is known.
    let linked_at = 20_786 * 86_400 + 3_600;
    let dated = std::time::UNIX_EPOCH + Duration::from_secs(linked_at);
    let mut monitor = started_on(&root, CONFIG, std::sync::Arc::new(Manual::dated(dated)));
    let served = relay.serve_release("1.2.3-\u{1b}[31mred", own.public());

    let today = climon2_core::calendar::date(linked_at);
    // The link thread writes the last-linked time before it reports
    // Linked, and the dialog shows the store's value from the watcher's
    // next look after that write (#791), which may come a step later.
    until(&mut monitor, |monitor| {
        monitor
            .relays()
            .first()
            .is_some_and(|relay| relay.state == "Linked" && relay.last_linked == today)
    });
    let linked = monitor.relays().remove(0);
    assert_eq!(
        linked,
        RelayView {
            relay: relay.identity.public(),
            name: "buildbox".to_owned(),
            state: "Linked",
            value: None,
            release: Some("1.2.3-[31mred".to_owned()),
            address: relay.address.to_string(),
            last_linked: today.clone(),
            fingerprint: relay.identity.public().fingerprint(),
            paired: "1970-01-01".to_owned(),
            down: None,
            transport: None,
            offers: Offers {
                answer: false,
                disconnect: true,
                reconnect: false,
                pair_again: false,
            },
        }
    );
    let [stored] = records(&root).try_into().unwrap();
    assert_eq!(
        stored.last_linked_at.map(climon2_core::calendar::date),
        Some(today),
        "the link is recorded"
    );

    ask(
        &mut monitor,
        Linking::Relay(relay.identity.public(), Change::Disconnect),
    );
    // The dialog lists the store as the watcher's next look finds it,
    // which this monitor's own write asks for at once (#788).
    let disconnected = listed(&mut monitor, "Disconnected");
    assert_eq!(disconnected.state, "Disconnected");
    assert_eq!(
        disconnected.value,
        Some(climon2_monitor::SessionState::LinkDisconnected)
    );
    assert_eq!(
        disconnected.down.as_deref(),
        Some("disconnected; not dialling until you reconnect it")
    );
    assert_eq!(
        disconnected.offers,
        Offers {
            answer: false,
            disconnect: false,
            reconnect: true,
            pair_again: false,
        }
    );
    assert_eq!(
        disconnected.release.as_deref(),
        Some("1.2.3-[31mred"),
        "the release last named stays"
    );
    let Link::Ended(Ended::Closed(HubClose::Disconnected)) = served.ended() else {
        panic!("the link closes as disconnected");
    };
    leave(&mut monitor);

    let mut forgot = records(&root);
    forgot[0].forgotten_by_relay = true;
    forgot[0].disconnected = false;
    remember(&root, &forgot);
    let mut monitor = started(&root);
    let again = monitor.relays().remove(0);
    assert_eq!(again.state, "Pair again");
    assert_eq!(again.release, None, "nothing linked in this run");
    assert_eq!(
        again.down.as_deref(),
        Some("the relay no longer remembers this monitor; not dialling until you pair again")
    );
    assert_eq!(
        again.offers,
        Offers {
            answer: false,
            disconnect: false,
            reconnect: false,
            pair_again: true,
        }
    );
    let refused = ask(
        &mut monitor,
        Linking::Relay(relay.identity.public(), Change::Reconnect),
    );
    let why = "the relay no longer remembers this monitor: pair with it again";
    assert_eq!(refused, [Event::Link(LinkNews::Refused(why.to_owned()))]);
    assert_eq!(monitor.relays()[0].state, "Pair again");
    assert!(!relay.dialled_yet());
    leave(&mut monitor);
}

/// A retry backoff of a minute, so that a dial at once stands out.
const SLOW: &str = "monitor.limits.retry = { initial_ms = 60000, cap_ms = 60000 }";

/// DLG-02 and LOSS-08 (#474, items 9 and 11; #477, item 11): an edit
/// changes the name and the address with no PIN. The machine column takes
/// the new name at once, and a relay waiting to be dialled again is
/// dialled at once at its new address. A name another relay has, and this
/// machine's (#1199), is refused and nothing changes.
#[test]
fn dlg_02_an_edit_renames_and_moves_a_relay_and_refuses_a_taken_name() {
    let (_directory, root) = home();
    let first = TestRelay::answering(Streams::PLAY);
    let second = TestRelay::new();
    let (one, own) = record(&first, "buildbox");
    let (two, _) = record(&second, "yak");
    remember(&root, &[one, two]);
    let mut monitor = started_with(&root, SLOW);
    let served = first.serve(own.public());
    served.say(session(1, "vim"));
    until_rows(&mut monitor, &["Running|buildbox|remote-title"]);

    let key = first.identity.public();
    let rename = |name: &str| {
        Linking::Relay(
            key,
            Change::Edit(climon2_monitor::links::Edits {
                name: Some(name.to_owned()),
                ..Default::default()
            }),
        )
    };
    let taken = ask(&mut monitor, rename("yak"));
    let refused = LinkNews::Refused("another relay is already named yak".to_owned());
    assert_eq!(taken, [Event::Link(refused)]);
    let local = ask(&mut monitor, rename("Local"));
    let refused = "a relay cannot be named local: that name is this machine's";
    assert_eq!(local, [Event::Link(LinkNews::Refused(refused.to_owned()))]);
    assert_eq!(records(&root)[0].name, "buildbox", "nothing is written");

    let renamed = ask(&mut monitor, rename("  pi  "));
    assert_eq!(renamed, [Event::Link(LinkNews::Changed)]);
    until(&mut monitor, |monitor| monitor.relays()[0].name == "pi");
    assert_eq!(records(&root)[0].name, "pi");
    let rows: Vec<_> = monitor.rows().into_iter().map(shown).collect();
    assert_eq!(rows, ["Running|pi|remote-title"]);

    served.drop_link();
    listed(&mut monitor, "Link lost");
    let moved = first.moved();
    let address = moved.address.to_string();
    let edited = ask(
        &mut monitor,
        Linking::Relay(
            key,
            Change::Edit(climon2_monitor::links::Edits {
                address: Some(address.clone()),
                ..Default::default()
            }),
        ),
    );
    assert_eq!(edited, [Event::Link(LinkNews::Changed)]);
    until(&mut monitor, |monitor| {
        monitor.relays()[0].address == address
    });
    assert_eq!(records(&root)[0].address, address);
    moved.dialled();
    leave(&mut monitor);
}

/// LOSS-08 (#477, item 11): a relay waiting to be dialled again after a
/// lost link is dialled at once on Reconnect; a disconnected one is
/// reconnected in the store and dialled at once, and says it is dialling.
#[test]
fn loss_08_reconnect_dials_a_waiting_or_disconnected_relay_at_once() {
    let (_directory, root) = home();
    let relay = TestRelay::new();
    let (mut stored, _) = record(&relay, "buildbox");
    stored.disconnected = true;
    remember(&root, std::slice::from_ref(&stored));
    let mut monitor = started_with(&root, SLOW);
    assert_eq!(monitor.relays()[0].state, "Disconnected");
    assert!(!relay.dialled_yet());

    let key = relay.identity.public();
    let news = ask(&mut monitor, Linking::Relay(key, Change::Reconnect));
    assert_eq!(news, [Event::Link(LinkNews::Changed)]);
    // Shown once the look and the link thread's report arrive (#789).
    listed(&mut monitor, "Dialling");
    assert!(!records(&root)[0].disconnected);
    relay.dialled();
    // That dial fails: the relay waits a minute to be dialled again.
    let lost = listed(&mut monitor, "Link lost");
    assert!(lost.offers.reconnect && lost.offers.disconnect);
    assert!(!relay.dialled_yet());
    ask(&mut monitor, Linking::Relay(key, Change::Reconnect));
    relay.dialled();
    leave(&mut monitor);
}

/// Story 98 (#474, item 13): forgetting a relay closes its link at once,
/// its sessions leave the list, and it leaves the dialog and the store;
/// what its link still hears reaches nothing.
#[test]
fn a_forgotten_relay_leaves_the_list_the_dialog_and_the_store() {
    let (_directory, root) = home();
    let relay = TestRelay::answering(Streams::PLAY);
    let (stored, own) = record(&relay, "buildbox");
    remember(&root, std::slice::from_ref(&stored));
    let mut monitor = started(&root);
    let served = relay.serve(own.public());
    served.say(session(1, "vim"));
    until_rows(&mut monitor, &["Running|buildbox|remote-title"]);
    let gone = monitor.rows()[0].id.clone();

    let mut events = ask(
        &mut monitor,
        Linking::Relay(relay.identity.public(), Change::Forget),
    );
    // The rows go with the watcher's next look, which this monitor's own
    // write asks for at once (#788).
    let reached = give_up::poll_for(|| {
        if events.len() >= 2 {
            return Some(());
        }
        events.extend(monitor.step(&Clock, &Fake));
        None
    });
    assert!(reached.is_some(), "{events:?}");
    let [
        Event::Link(LinkNews::Changed),
        Event::Removed { id, before, after },
    ] = events.as_slice()
    else {
        panic!("{events:?}");
    };
    assert_eq!(id, &gone);
    assert_eq!((before.len(), after.len()), (1, 0));
    assert!(monitor.rows().is_empty());
    assert!(monitor.relays().is_empty());
    assert!(monitor.strip(None).is_none(), "no relay is marked");
    assert!(records(&root).is_empty());
    let Link::Ended(Ended::Closed(HubClose::Forgotten)) = served.ended() else {
        panic!("the link closes as forgotten");
    };
    // Whatever the forget caused has been done, and nothing came back.
    quiet(&mut monitor, |monitor| drop(monitor.step(&Clock, &Fake)));
    assert!(monitor.rows().is_empty() && monitor.relays().is_empty());
    let again = ask(
        &mut monitor,
        Linking::Relay(relay.identity.public(), Change::Forget),
    );
    assert_eq!(again, [Event::Link(LinkNews::Changed)], "nothing to forget");
    leave(&mut monitor);
}

/// Story 98 and EXT-01 (#118): a forgotten relay's sessions are the
/// monitor's no longer, so an exit asked for at once judges none of them,
/// however slowly the relay would answer their Close stream and whenever
/// its link closes. Their streams end as the relay is forgotten.
#[test]
fn an_exit_right_after_a_forget_judges_none_of_its_sessions() {
    let (_directory, root) = home();
    let relay = TestRelay::answering(Streams::Withhold);
    let (stored, own) = record(&relay, "buildbox");
    remember(&root, std::slice::from_ref(&stored));
    let mut monitor = started(&root);
    let served = relay.serve(own.public());
    served.say(session(1, "vim"));
    until_rows(&mut monitor, &["Running|buildbox|remote-title"]);

    ask(
        &mut monitor,
        Linking::Relay(relay.identity.public(), Change::Forget),
    );
    assert_eq!(leave(&mut monitor), Verdict::Clean);
}

/// A monitor holding one session of a relay that never answers Close
/// stream, so an exit that waits for the session never ends; the relay,
/// and the link it serves.
fn holding_one(root: &std::path::Path) -> (Monitor, TestRelay, Served) {
    let relay = TestRelay::answering(Streams::Withhold);
    let (stored, own) = record(&relay, "buildbox");
    remember(root, std::slice::from_ref(&stored));
    let mut monitor = started(root);
    let served = relay.serve(own.public());
    served.say(session(1, "vim"));
    until_rows(&mut monitor, &["Running|buildbox|remote-title"]);
    (monitor, relay, served)
}

/// Story 98 and EXT-01, as amended for a forget from any source (#1113):
/// a relay `c2 monitor forget` forgot is given up at exit as one this
/// monitor forgot itself, though no look at the store has told the
/// monitor yet, so an exit asked for at once judges none of its sessions.
#[test]
fn an_exit_right_after_a_command_forgets_a_relay_judges_none_of_its_sessions() {
    let (_directory, root) = home();
    let (mut monitor, _relay, _served) = holding_one(&root);

    let home = climon2_core::layout::HomeLayout::at(&root).unwrap();
    climon2_monitor::links::forget(&home, "buildbox").unwrap();
    assert_eq!(leave(&mut monitor), Verdict::Clean);
}

/// Story 98 and EXT-01, as amended for a forget from any source (#1113):
/// a relay another monitor of the home forgot is given up at exit as one
/// this monitor forgot itself, so an exit asked for at once judges none
/// of its sessions.
#[test]
fn an_exit_right_after_another_monitor_forgets_a_relay_judges_none_of_its_sessions() {
    let (_directory, root) = home();
    let (mut monitor, relay, _served) = holding_one(&root);
    let mut other = started(&root);

    ask(
        &mut other,
        Linking::Relay(relay.identity.public(), Change::Forget),
    );
    assert!(records(&root).is_empty());
    assert_eq!(leave(&mut monitor), Verdict::Clean);
    leave(&mut other);
}

/// PAIR-04 for the dialog (#474, item 7): a pairing with an address that
/// reaches nothing says so in a later step, and a second pairing asked for
/// while one runs is refused.
#[test]
fn pair_04_a_dialog_pairing_reports_an_unreachable_relay() {
    let (_directory, root) = home();
    let mut monitor = started(&root);
    // Held to the end: a port let go could be given to a parallel test's
    // relay, which would answer the dial (#1180).
    let nothing = Refusing::bind();
    let address = nothing.address().to_string();
    let pin = climon2_monitor::Pin::parse("1234-5678").unwrap();
    let pair = || Linking::Pair {
        address: address.clone(),
        pin: pin.clone(),
        transport: None,
    };
    assert!(
        ask(&mut monitor, pair()).is_empty(),
        "it runs off the thread"
    );
    let busy = ask(&mut monitor, pair());
    let refused = LinkNews::Unpaired("a pairing is already under way".to_owned());
    assert_eq!(busy, [Event::Link(refused)]);
    let mut events = Vec::new();
    let reached = give_up::poll_for(|| {
        if !events.is_empty() {
            return Some(());
        }
        events.extend(monitor.step(&Clock, &Fake));
        None
    });
    assert!(reached.is_some());
    let [Event::Link(LinkNews::Unpaired(why))] = events.as_slice() else {
        panic!("{events:?}");
    };
    assert!(
        why.starts_with(&format!("cannot reach the relay at {address}: ")),
        "{why}"
    );
    assert!(monitor.relays().is_empty());
    leave(&mut monitor);
}

/// Owner decision on #512 (2026-11-29; SEL-05 to SEL-07, LOSS-08): while a
/// dial its user asked for is under way, a relay's rows say `Dialling`,
/// recover as retried, and the strip over them says so, where they said
/// Disconnected before; once it links they are live again.
#[test]
fn a_reconnected_relays_rows_and_strip_say_dialling_until_it_links() {
    let (_directory, root) = home();
    let relay = TestRelay::answering(Streams::PLAY);
    let (stored, own) = record(&relay, "buildbox");
    remember(&root, std::slice::from_ref(&stored));
    let mut monitor = started_with(&root, SLOW);
    let served = relay.serve(own.public());
    served.say(session(1, "vim"));
    until_rows(&mut monitor, &["Running|buildbox|remote-title"]);
    let row = monitor.rows()[0].id.clone();
    let key = relay.identity.public();

    ask(&mut monitor, Linking::Relay(key, Change::Disconnect));
    served.ended();
    until_rows(&mut monitor, &["Disconnected|buildbox|remote-title"]);
    assert_eq!(
        monitor.strip(Some(&row)).as_deref(),
        Some("○ buildbox: disconnected; not dialling until you reconnect it")
    );

    ask(&mut monitor, Linking::Relay(key, Change::Reconnect));
    // Shown once the look and the link thread's report arrive (#789).
    until_rows(&mut monitor, &["Dialling|buildbox|remote-title"]);
    assert_eq!(
        monitor.strip(Some(&row)).as_deref(),
        Some("○ buildbox: dialling")
    );
    let rows = monitor.rows();
    let error = monitor.session(&rows).and_then(|session| session.error);
    assert_eq!(
        error,
        Some("buildbox: dialling"),
        "the selected row's top row"
    );
    let served = relay.serve(own.public());
    served.say(session(1, "vim"));
    until_rows(&mut monitor, &["Running|buildbox|remote-title"]);
    assert_eq!(monitor.strip(Some(&row)).as_deref(), Some("● buildbox"));
    drop(served);
    leave(&mut monitor);
}

/// Keeps tracing from deciding a callsite's interest by one thread's
/// dispatcher alone: while only one is registered, a callsite another
/// test's thread meets first would take that thread's interest, none.
fn apart() {
    static SECOND: std::sync::OnceLock<tracing::Dispatch> = std::sync::OnceLock::new();
    SECOND.get_or_init(|| tracing::Dispatch::new(tracing::subscriber::NoSubscriber::default()));
    tracing::callsite::rebuild_interest_cache();
}

/// LOG-06 (R14, #515): an edit, a disconnect, a reconnect and a forget are
/// each recorded with the relay's name and fingerprint, or why it was
/// refused; a pairing from the dialog with where it was dialled, or why it
/// failed. No key and no PIN is recorded.
#[test]
fn log_06_each_change_the_dialog_makes_is_recorded() {
    use climon2_core::layout::HomeLayout;
    use climon2_monitor::links;
    let (_directory, root) = home();
    let relay = TestRelay::new();
    let other = TestRelay::new();
    let (one, _) = record(&relay, "buildbox");
    let (two, _) = record(&other, "yak");
    remember(&root, &[one.clone(), two]);
    let home = HomeLayout::at(&root).unwrap();
    let key = relay.identity.public();
    let print = key.fingerprint();
    let log = climon2_platform::logging::LogFile::general(&root).unwrap();
    let dispatch = log.dispatch(Some("trace")).unwrap();
    let mut monitor = started(&root);
    tracing::dispatcher::with_default(&dispatch, || {
        apart();
        let edit = |name: &str, address: Option<&str>| links::Edits {
            name: Some(name.to_owned()),
            address: address.map(str::to_owned),
            transport: None,
        };
        links::edit(&home, &key, &edit("yak", None)).unwrap_err();
        links::edit(&home, &key, &edit("pi", Some("10.0.0.5:7222"))).unwrap();
        links::disconnect(&home, &key, true).unwrap();
        links::disconnect(&home, &key, false).unwrap();
        links::forget_relay(&home, &key).unwrap();
        links::disconnect(&home, &key, true).unwrap_err();
        links::forget_relay(&home, &key).unwrap();
        let nothing = Refusing::bind();
        let address = nothing.address().to_string();
        let pin = climon2_monitor::Pin::parse("1357-2468").unwrap();
        ask(
            &mut monitor,
            Linking::Pair {
                address,
                pin,
                transport: None,
            },
        );
        give_up::wait_for("link news", || {
            let events = monitor.step(&Clock, &Fake);
            events
                .iter()
                .any(|event| matches!(event, Event::Link(_)))
                .then_some(())
        });
    });
    // The pairing ran on a thread of the monitor's, which logs to its own
    // log beside the test's.
    leave(&mut monitor);
    let logged = monitor_log(&root);
    for line in [
        format!(
            "relay not edited fingerprint=\"{print}\" unchanged=another relay is already named yak"
        ),
        format!("relay edited relay=\"pi\" address=\"10.0.0.5:7222\" fingerprint=\"{print}\""),
        format!(
            "relay disconnected relay=\"pi\" address=\"10.0.0.5:7222\" fingerprint=\"{print}\""
        ),
        format!("relay reconnected relay=\"pi\" address=\"10.0.0.5:7222\" fingerprint=\"{print}\""),
        format!("relay forgotten relay=\"pi\" fingerprint=\"{print}\""),
        format!(
            "relay not disconnected fingerprint=\"{print}\" unchanged=this relay is no longer remembered"
        ),
        "relay not paired named=\"127.0.0.1:".to_owned(),
    ] {
        assert!(logged.contains(&line), "{line} not in:\n{logged}");
    }
    assert_eq!(logged.matches("relay forgotten").count(), 1, "{logged}");
    for secret in ["13572468", "1357-2468"] {
        assert!(!logged.contains(secret), "{logged}");
    }
    let private = one
        .private_key
        .expose()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    assert!(!logged.contains(&private));
}

/// Owner decision on #512 (2026-11-29): a starting monitor shows each
/// relay it dials as `Dialling` until that first dial links or fails; a
/// disconnected relay and one that forgot this monitor are not dialled,
/// and say so from the start.
#[test]
fn a_starting_monitor_shows_each_relay_it_dials_as_dialling() {
    let (_directory, root) = home();
    let dialled = TestRelay::answering(Streams::PLAY);
    let (first, own) = record(&dialled, "buildbox");
    let (mut second, _) = record(&TestRelay::new(), "yak");
    second.disconnected = true;
    let (mut third, _) = record(&TestRelay::new(), "pi");
    third.forgotten_by_relay = true;
    remember(&root, &[first, second, third]);
    // The links' clock stands still, so the first dial's opening waits for
    // the relay however long the test takes.
    let clock = Manual::new();
    let mut monitor = started_on(&root, CONFIG, std::sync::Arc::new(clock));
    let states = |monitor: &Monitor| -> Vec<(String, &'static str, Option<String>)> {
        let listed = monitor.relays().into_iter();
        listed
            .map(|relay| (relay.name, relay.state, relay.down))
            .collect()
    };
    let expected = [
        ("buildbox".to_owned(), "Dialling", None),
        (
            "yak".to_owned(),
            "Disconnected",
            Some("disconnected; not dialling until you reconnect it".to_owned()),
        ),
        (
            "pi".to_owned(),
            "Pair again",
            Some(
                "the relay no longer remembers this monitor; not dialling until you pair again"
                    .to_owned(),
            ),
        ),
    ];
    until(&mut monitor, |monitor| states(monitor) == expected);
    assert_eq!(states(&monitor), expected);
    assert_eq!(
        monitor.strip(None).as_deref(),
        Some("○ buildbox  ○ yak  ○ pi")
    );
    let served = dialled.serve(own.public());
    let linked = listed(&mut monitor, "Linked");
    assert_eq!(linked.name, "buildbox");
    drop(served);
    leave(&mut monitor);
}
