//! #511 (spec #488): the Monitor and Fault layers of SEL-05 to SEL-09. A
//! packaged hub monitor holds links to a packaged relay and to link peer
//! stand-ins, and each link goes down for its own reason: the relay is
//! killed, a stand-in cuts the link, another shares no link revision, and
//! the hub monitor's user disconnects the last. The large sessions
//! drawer's rows say why (LNK-10), its status strip names the relay, the
//! reason and what happens next, and a selected down row's history opens read-only under the
//! overlay its relay's state calls for. Expectations come from the
//! selector resolution of #199, items 2 to 6.
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use climon2_link::{Advertisement, Link, Next, RelayClose, RelayEnd, RelayRecord, Session};
use climon2_test_term::{
    AnsiColor, Color, Mouse, MouseButton, Terminal,
    dialog::{LINKS, boxed},
    give_up::wait_for,
    look,
};
use std::{
    fs,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
use support::{
    Package, UNTIMED, kill_session,
    pair::{
        HUB_COLS, RelayHome, StillLinks, chip, disconnect, framed_monitor, framed_monitor_in,
        host_name, hub_monitor, hub_monitor_in, kept, leave, links, links_file, lists, pair,
        pair_piped, rename, strip,
    },
    proxy::Proxy,
    remote::{RELAYED, logged, shows},
    stand_in::StandInRelay,
};

/// A session a stand-in advertises, running `command`.
fn advertised(last: u8, command: &str) -> Advertisement {
    let mut id = [0x5e; 16];
    id[6] = 0x40;
    id[8] = 0x80;
    id[15] = last;
    Advertisement::Session(Session {
        id,
        encoding: 1,
        command: command.as_bytes().to_vec(),
        arguments: Vec::new(),
        working_directory: b"/".to_vec(),
        depth: 1,
        created_at: *b"2026-11-27T09:30:00.000Z",
        release: "0.0.0-stand-in".to_owned(),
    })
}

/// Pairs `hub` with the stand-in `relay`, as `c2 monitor pair` does.
fn paired(hub: &Package, relay: &StandInRelay) {
    let pin = format!("{}\n", relay.pin());
    let output = pair_piped(hub, &relay.address().to_string(), &pin, &[]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
}

/// A stand-in that advertises `advertised` on each link and closes the
/// link as its user's cut does once `cut` is raised. As a real relay is
/// once cut, it is on hold from then on: it refuses every link after its
/// pairing's first and one hub monitor's (#824). Were a later link
/// established, its fresh snapshot, with nothing advertised, would leave
/// the relay no rows.
fn cutting(advertised: Advertisement, cut: &Arc<AtomicBool>) -> StandInRelay {
    let cut = Arc::clone(cut);
    StandInRelay::refusing_after(2, RelayClose::OnHold, move || {
        let cut = Arc::clone(&cut);
        let mut unsaid = Some(advertised.clone());
        let mut closed = false;
        Box::new(move |end: &mut RelayEnd| {
            if closed || !matches!(end.link(), Link::Established(_)) {
                return Next::Wait;
            }
            if cut.load(Ordering::Relaxed) {
                closed = true;
                end.close(RelayClose::Cut).unwrap();
                return Next::Step;
            }
            let Some(advertisement) = unsaid.take() else {
                return Next::Wait;
            };
            end.send(&RelayRecord::Advertisement(advertisement))
                .unwrap();
            Next::Step
        })
    })
}

/// Searches the open large drawer for `text`, until it lists the one row
/// with `row`'s texts, and waits until the strip starts with one of
/// `said`; then clears the search.
fn explains(monitor: &mut Terminal, text: &str, row: &[&str], said: &[&str]) {
    monitor.send(text).unwrap();
    lists(monitor, &[row]);
    let starts = |strip: String| said.iter().any(|said| strip.starts_with(said));
    let explained = |screen: &str| strip(screen).is_some_and(starts);
    if monitor.wait_for_screen(explained).is_err() {
        panic!("{said:?} never in the strip:\n{}", monitor.screen());
    }
    monitor.send("\x7f".repeat(text.chars().count())).unwrap();
}

/// Waits until `relay` has taken a link connection past its first
/// `dials`.
fn redialled(relay: &StandInRelay, dials: usize) {
    let reached = climon2_test_term::give_up::poll_for(|| (relay.dials() > dials).then_some(()));
    assert!(reached.is_some(), "never dialled again");
}

/// Selects the one row `text` finds from a freshly opened large drawer, and waits until
/// its top row holds each of `top` and the screen `overlay`.
fn opened(monitor: &mut Terminal, text: &str, top: &[&str], overlay: &str) {
    monitor.send("\x07").unwrap();
    support::drawer::wait_open(monitor);
    monitor.send(text).unwrap();
    monitor.wait_for_text(text).unwrap();
    monitor.send("\r").unwrap();
    let shown = |screen: &str| {
        let first = screen.lines().next().unwrap_or_default();
        top.iter().all(|text| first.contains(text)) && screen.contains(overlay)
    };
    if monitor.wait_for_screen(shown).is_err() {
        panic!("{top:?} and {overlay:?} never shown:\n{}", monitor.screen());
    }
}

/// SEL-05, SEL-06 and SEL-07 at the Monitor and Fault layers (#199, items
/// 2 to 4) and LNK-10 (Monitor and Fault): four relays' links go down,
/// each for its own reason. In the large and the small sessions drawer a
/// killed relay's rows say `Link lost`, a cut stand-in's `On hold`, one sharing
/// no link revision `Upgrade`, and one its user disconnected
/// `Disconnected`. Over each row the strip names the relay, the reason and
/// what happens next; over a row whose link is up it marks each relay.
/// Selecting a down row opens its history read-only: under
/// `Reconnecting...` while its relay is redialled, otherwise under an
/// overlay naming the reason, the top row naming the relay and the reason
/// either way.
#[test]
fn sel_05_to_sel_07_each_down_relay_says_why_in_its_rows_strip_and_chrome() {
    let hub = Package::new();
    let still = StillLinks::new(&hub);
    let mut yak = still.relay();
    pair(&hub, &mut yak);
    let sleeping = kept(&yak.package, &UNTIMED[1].argv);
    let cut = Arc::new(AtomicBool::new(false));
    let held = cutting(advertised(1, "held-cmd"), &cut);
    paired(&hub, &held);
    let newer = StandInRelay::advertising(vec![advertised(2, "newer-cmd")]);
    paired(&hub, &newer);
    let gone = StandInRelay::advertising(vec![advertised(3, "gone-cmd")]);
    paired(&hub, &gone);
    rename(&hub, &["yak", "held", "newer", "gone"]);

    let mut monitor = hub_monitor_in(&hub, serde_json::json!({}), &still.monitor());
    lists(
        &mut monitor,
        &[
            &["yak", RELAYED],
            &["yak", UNTIMED[1].command],
            &["held", "held-cmd"],
            &["newer", "newer-cmd"],
            &["gone", "gone-cmd"],
        ],
    );
    let marks = "● yak  ● held  ● newer  ● gone";
    explains(
        &mut monitor,
        UNTIMED[1].search,
        &["yak", UNTIMED[1].command],
        &[marks],
    );

    yak.kill();
    cut.store(true, Ordering::Relaxed);
    newer.refuse();
    disconnect(&hub, 3, true);
    // Only a redial finds that a relay shares no link revision.
    still.redial_all(&hub, 3);
    let down = [
        &["Link lost", "yak", RELAYED][..],
        &["Link lost", "yak", UNTIMED[1].command],
        &["On hold", "held", "held-cmd"],
        &["Upgrade", "newer", "newer-cmd"],
        &["Disconnected", "gone", "gone-cmd"],
    ];
    lists(&mut monitor, &down);
    // LNK-10 and DRW-10: the small drawer's rows, beside the session, say
    // the same, each beside its machine, and it shows no links strip.
    monitor.send("\x1b\x1b[I\x13").unwrap();
    let said = [
        (RELAYED, "Link lost", "yak"),
        (UNTIMED[1].command, "Link lost", "yak"),
        ("held-cmd", "On hold", "held"),
        ("newer-cmd", "Upgrade", "newer"),
        ("gone-cmd", "Disconnected", "gone"),
    ];
    let small = |screen: &str| {
        let rows = look::small_rows(screen, usize::from(HUB_COLS) / 5);
        let whole = |(label, status, machine): &(&str, &str, &str)| {
            rows.iter().any(|row| {
                row.status == *status && row.third == *machine && row.label.contains(*label)
            })
        };
        !support::drawer::any(screen)
            && rows.len() == said.len()
            && said.iter().all(whole)
            && !screen.contains("; redialling")
    };
    if monitor.wait_for_screen(small).is_err() {
        panic!("the small drawer never said why:\n{}", monitor.screen());
    }
    monitor.send("\x13\x07").unwrap();
    support::drawer::wait_open(&mut monitor);
    // A minute after the cut the relay is dialled again and refuses the
    // link as on hold, which a slow runner may reach first against a
    // release archive, where time is real.
    let on_hold = "○ held: on hold; retrying every minute, next attempt in ";
    let cases: [(&str, &[&str], &[&str]); 4] = [
        (
            UNTIMED[1].search,
            &["Link lost", "yak", UNTIMED[1].command],
            &["○ yak: link lost; redialling, next attempt "],
        ),
        (
            "held-cmd",
            &["On hold", "held", "held-cmd"],
            &[
                "○ held: cut; retrying every minute, next attempt in ",
                on_hold,
            ],
        ),
        (
            "newer-cmd",
            &["Upgrade", "newer", "newer-cmd"],
            &["○ newer: incompatible; upgrade climon2 on this machine, next attempt in "],
        ),
        (
            "gone-cmd",
            &["Disconnected", "gone", "gone-cmd"],
            &["○ gone: disconnected; not dialling until you reconnect it"],
        ),
    ];
    for (text, row, said) in cases {
        explains(&mut monitor, text, row, said);
    }

    // A minute on, the cut relay is dialled again, and stays on hold:
    // its rows stay, saying so (#824). Only a test build can move the
    // hub monitor's links' clock on.
    if let Some(clock) = still.monitor_clock() {
        let dials = held.dials();
        clock.set(75_000);
        redialled(&held, dials);
        explains(&mut monitor, "held-cmd", down[2], &[on_hold]);
        lists(&mut monitor, &down);
    }

    opened(
        &mut monitor,
        UNTIMED[1].search,
        &[UNTIMED[1].command, "yak: link lost", "Link lost"],
        "Reconnecting...",
    );
    opened(
        &mut monitor,
        "gone-cmd",
        &["gone-cmd", "gone: disconnected", "Disconnected"],
        "Not reconnecting: gone: disconnected",
    );
    assert!(!monitor.screen().contains("Reconnecting..."));

    leave(monitor);
    held.finish();
    newer.finish();
    gone.finish();
    yak.start_again();
    kill_session(&yak.package, &sleeping);
    yak.stop();
    hub.assert_clean();
}

/// The colours of the marks `slot` starts with, while the band on
/// `monitor` ends with that links slot before the palette hint, and the
/// column of its first mark.
fn slot(monitor: &Terminal, slot: &str) -> Option<(usize, Vec<Color>)> {
    let row = monitor.cells(0);
    let text: Vec<&str> = row.iter().map(|cell| cell.text.as_str()).collect();
    let text = text.concat();
    let before = text
        .strip_suffix(&format!("{} ", support::PALETTE_HINT))?
        .trim_end()
        .strip_suffix(&format!("   {slot}"))?
        .chars()
        .count();
    let marks = row[before + 3..].iter();
    let colours = marks
        .take_while(|cell| ["●", "○"].contains(&cell.text.as_str()))
        .map(|cell| cell.foreground);
    Some((before + 3, colours.collect()))
}

/// Waits until the band on `monitor` ends with the links slot `wanted`
/// before the palette hint, its marks in `colours`; gives the column it starts at.
fn slotted(monitor: &Terminal, wanted: &str, colours: &[Color]) -> usize {
    wait_for(&format!("the links slot {wanted:?} in {colours:?}"), || {
        let (column, drawn) = slot(monitor, wanted)?;
        (drawn == colours).then_some(column)
    })
}

/// Selects the one row `text` finds from a freshly opened large drawer.
fn selects(monitor: &mut Terminal, text: &str) {
    monitor.send("\x07").unwrap();
    support::drawer::wait_open(monitor);
    monitor.send(text).unwrap();
    lists(monitor, &[&[text]]);
    monitor.send("\r").unwrap();
}

/// LNK-07 at the Monitor and Fault layers: the band has no links
/// slot while no relay is remembered. With three, a session of this
/// machine selected fills the first mark and shows `local`, and one of
/// each relay fills that relay's and shows its name. Once one relay cuts
/// its link its mark is in the Link lost colour, filled or not, and once
/// the user disconnects another that one's is not. While the pairing store
/// is damaged `changes not followed` follows the name. A click on the slot
/// opens the links dialog.
#[test]
fn lnk_07_the_links_slot_shows_where_the_selected_session_comes_from() {
    let hub = Package::new();
    let local = kept(&hub, &UNTIMED[2].argv);
    let mut monitor = framed_monitor(&hub);
    lists(&mut monitor, &[&[UNTIMED[2].command]]);
    selects(&mut monitor, UNTIMED[2].search);
    let closed = |screen: &str| !support::drawer::any(screen) && screen.contains("Direct");
    monitor.wait_for_screen(closed).unwrap();
    assert!(!monitor.row(0).contains(['●', '○']), "{}", monitor.screen());
    leave(monitor);

    let cut = Arc::new(AtomicBool::new(false));
    let held = cutting(advertised(1, "held-cmd"), &cut);
    paired(&hub, &held);
    let laptop = StandInRelay::advertising(vec![advertised(2, "laptop-cmd")]);
    paired(&hub, &laptop);
    let gone = StandInRelay::advertising(vec![advertised(3, "gone-cmd")]);
    paired(&hub, &gone);
    rename(&hub, &["held", "laptop", "gone"]);
    // The stand-ins' links stand still, so they send no keepalive: the
    // hub monitor's must stand still too, or once 15 seconds have passed
    // on it, as they do on a loaded machine, it finds each link silent
    // and drops it, and the relay's mark turns the Link lost colour.
    let still = StillLinks::new(&hub);
    let mut monitor = framed_monitor_in(&hub, serde_json::json!({}), &still.monitor());
    lists(
        &mut monitor,
        &[
            &[UNTIMED[2].command],
            &["held", "held-cmd"],
            &["laptop", "laptop-cmd"],
            &["gone", "gone-cmd"],
        ],
    );
    monitor.send("\x1b\x1b[I").unwrap();
    let plain = [Color::Default; 4];
    for (text, wanted) in [
        (UNTIMED[2].search, "●○○○ local"),
        ("laptop-cmd", "○○●○ laptop"),
        ("gone-cmd", "○○○● gone"),
        ("held-cmd", "○●○○ held"),
    ] {
        selects(&mut monitor, text);
        slotted(&monitor, wanted, &plain);
    }

    cut.store(true, Ordering::Relaxed);
    disconnect(&hub, 2, true);
    let lost = [
        Color::Default,
        Color::Ansi(AnsiColor::Red),
        Color::Default,
        Color::Default,
    ];
    slotted(&monitor, "○●○○ held", &lost);
    monitor.send("\x07").unwrap();
    support::drawer::wait_open(&mut monitor);
    lists(
        &mut monitor,
        &[
            &[UNTIMED[2].command],
            &["On hold", "held", "held-cmd"],
            &["laptop", "laptop-cmd"],
            &["Disconnected", "gone", "gone-cmd"],
        ],
    );
    monitor.send("\x1b\x1b[I").unwrap();
    selects(&mut monitor, "gone-cmd");
    slotted(&monitor, "○○○● gone", &lost);
    selects(&mut monitor, UNTIMED[2].search);
    let column = slotted(&monitor, "●○○○ local", &lost);

    let store = links(&hub).join("relays.json");
    let good = fs::read(&store).unwrap();
    fs::write(&store, "damaged").unwrap();
    slotted(&monitor, "●○○○ local changes not followed", &lost);
    fs::write(&store, good).unwrap();
    slotted(&monitor, "●○○○ local", &lost);

    for action in [Mouse::Press, Mouse::Release] {
        monitor.mouse(action(MouseButton::Left), 0, column).unwrap();
    }
    let dialog = |screen: &str| boxed(screen, LINKS).is_some();
    if monitor.wait_for_screen(dialog).is_err() {
        panic!("the click opened no dialog:\n{}", monitor.screen());
    }

    leave(monitor);
    held.finish();
    laptop.finish();
    gone.finish();
    kill_session(&hub, &local);
    hub.assert_clean();
}

/// SEL-08 at the Monitor layer (#199, item 5): a relay paired through a
/// faithful on-path proxy is named by the host name it suggested, which
/// crossed only inside the encrypted link. Once its user renames it, the
/// machine column shows the chosen name as its chip, which never crosses the link:
/// nothing the relay shows, logs or stores holds it, and no byte on the
/// wire does.
#[test]
fn sel_08_a_relay_keeps_its_suggested_name_until_renamed_and_never_hears_the_choice() {
    let chosen = "chosen-only-here";
    let hub = Package::new();
    let mut relay = RelayHome::start();
    let proxy = Proxy::faithful(relay.listen());
    let pin = relay.mint();
    let output = pair_piped(&hub, &proxy.address().to_string(), &format!("{pin}\n"), &[]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");

    let host = host_name();
    let mut monitor = hub_monitor(&hub);
    lists(&mut monitor, &[&[&chip(&host), RELAYED]]);
    leave(monitor);
    rename(&hub, &[chosen]);
    let mut monitor = hub_monitor(&hub);
    // The chosen name is over a chip's 14 cells, so the chip cuts it.
    lists(&mut monitor, &[&[&chip(chosen), RELAYED]]);
    leave(monitor);

    let screen = relay.screen();
    assert!(!screen.contains(chosen), "{screen}");
    let log = logged(&relay.package, "relay");
    assert!(!log.is_empty() && !log.contains(chosen), "{log}");
    let links = relay.package.isolation.climon2_home().join("links");
    for entry in fs::read_dir(links).unwrap() {
        let bytes = fs::read(entry.unwrap().path()).unwrap();
        assert!(!String::from_utf8_lossy(&bytes).contains(chosen));
    }
    let carried = proxy.carried();
    // A pairing, its first link, then a link from each monitor.
    assert!(carried.len() >= 4, "{}", carried.len());
    for connection in &carried {
        for sent in [&connection.to_relay, &connection.to_hub] {
            for name in [chosen, host.as_str()] {
                let clear = sent
                    .windows(name.len())
                    .any(|bytes| bytes == name.as_bytes());
                assert!(!clear, "{name:?} crossed in the clear");
            }
        }
    }
    drop(proxy);
    relay.stop();
    hub.assert_clean();
}

/// SEL-09 at the Monitor layer (#199, item 6): the large sessions drawer
/// gains no link action. The key bindings screen lists the command that
/// opens the links dialog, and the letters of the links dialog's actions
/// typed in the drawer only search: the relay stays linked and its record unchanged.
#[test]
fn sel_09_the_sessions_drawer_has_no_link_actions() {
    let hub = Package::new();
    let mut relay = RelayHome::start();
    pair(&hub, &mut relay);
    rename(&hub, &["yak"]);
    let before = links_file(&hub, "relays.json").unwrap();
    let mut monitor = hub_monitor(&hub);
    lists(&mut monitor, &[&["yak", RELAYED]]);

    // The key bindings screen opens only with no modal element open
    // (KEY-04, #851), and lists the command that opens the links dialog,
    // which is not the sessions drawer (#512, #853).
    // The screen replaces the large drawer: its title can show before its
    // lines do, so wait for the line.
    monitor.send("\x1b\x1b[I\x02").unwrap();
    shows(&mut monitor, " key bindings ");
    // The search brings the line into view.
    monitor.send("monitor links").unwrap();
    let listed = |screen: &str| {
        let links = screen.lines().find(|line| line.contains("Monitor links"));
        links.is_some_and(|line| line.contains(" Ctrl+L "))
    };
    if monitor.wait_for_screen(listed).is_err() {
        panic!("{}", monitor.screen());
    }
    monitor.send("\x1b\x1b[I\x07").unwrap();
    support::drawer::wait_open(&mut monitor);
    monitor.send("pdrfel").unwrap();
    lists(&mut monitor, &[]);
    monitor.send("\x7f".repeat(6)).unwrap();
    lists(&mut monitor, &[&["yak", RELAYED]]);
    let linked = |screen: &str| strip(screen).as_deref() == Some("● yak");
    assert!(
        monitor.wait_for_screen(linked).is_ok(),
        "{}",
        monitor.screen()
    );
    // A link moves each relay's last_linked_at (#512); every other field
    // of every pairing is as it was.
    assert_eq!(pairings(&hub), unlinked(before));

    leave(monitor);
    relay.stop();
    hub.assert_clean();
}

/// `relays`, a hub monitor's `relays.json`, without each relay's
/// `last_linked_at`, which a link moves.
fn unlinked(mut relays: serde_json::Value) -> serde_json::Value {
    for relay in relays["relays"].as_array_mut().unwrap() {
        relay.as_object_mut().unwrap().remove("last_linked_at");
    }
    relays
}

/// What `hub` remembers of its pairings, as [`unlinked`] gives it.
fn pairings(hub: &Package) -> serde_json::Value {
    unlinked(links_file(hub, "relays.json").unwrap())
}
