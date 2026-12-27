//! The link toasts (LNK-08, #2068;
//! docs/for-humans/behaviour/monitor/toasts.md, "Link toasts") through the
//! packaged monitor, linked to stand-ins that end their links for each
//! reason a relay can give. With no animation and no hold a toast shows
//! whole in one frame and is gone, and every frame the host received is
//! looked at ([`support::toasts`]): what each test holds is the whole list
//! of the toasts that showed, in turn, however slow the machine is.
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use climon2_link::RelayClose;
use climon2_test_term::{
    AnsiColor, Color, HostSignal, Terminal,
    dialog::{LINKS, boxed},
    give_up,
};
use std::{
    fs,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
use support::{
    Package, UNTIMED, kill_session,
    links_dialog::{advertised, ending, open, paired, row, shows},
    pair::{StillLinks, framed_themed_monitor, kept, leave, links, lists, pair, rename},
    stand_in::StandInRelay,
    toasts::{bordered, one_frame, said, toasted, toasts},
};

/// The foreground of each label's colour, as the monitor writes it: red,
/// bright black and white.
const RED: u8 = 31;
const GRAY: u8 = 90;
const WHITE: u8 = 37;

/// Each way a link that is up can end at the relay's side, none being a
/// connection that just goes; the label the relay's rows then show; and
/// that label's colour.
const ENDINGS: [(&str, Option<RelayClose>, &str, u8); 11] = [
    ("dropped", None, "Link lost", RED),
    ("cut", Some(RelayClose::Cut), "On hold", GRAY),
    ("stopping", Some(RelayClose::Stopping), "Link lost", RED),
    ("restart", Some(RelayClose::Restarting), "Link lost", RED),
    ("holding", Some(RelayClose::OnHold), "On hold", GRAY),
    ("busy", Some(RelayClose::Busy), "On hold", GRAY),
    ("replaced", Some(RelayClose::Replaced), "On hold", GRAY),
    (
        "broke",
        Some(RelayClose::ProtocolViolation),
        "Link lost",
        RED,
    ),
    ("newer", Some(RelayClose::Superseded), "Link lost", RED),
    ("full", Some(RelayClose::Full), "Relay full", GRAY),
    ("forgot", Some(RelayClose::NotPaired), "Pair again", WHITE),
];

/// Holds that `monitor`'s host heard no bell.
fn silent(monitor: &Terminal) {
    let signals = monitor.host_signals();
    assert!(!signals.contains(&HostSignal::Bell), "a bell rang");
}

/// LNK-08 (Monitor, Fault): a link that ends for each reason a relay gives,
/// or with none, raises one toast: the relay's chip, then the label its rows
/// now show, in a rounded line of that label's colour alone. A disconnect, a
/// forget, a failed redial, a link coming back and a pairing, each made
/// before the losses and shown in the links dialog, raise none, as every
/// toast that showed is listed; and none rings the bell.
#[test]
fn lnk_08_each_loss_raises_one_toast_and_nothing_else_does() {
    let hub = Package::new();
    let still = StillLinks::new(&hub);
    let mut yak = still.relay();
    pair(&hub, &mut yak);
    let quiet: Vec<_> = [(1, "older"), (2, "gone"), (3, "left")]
        .map(|(id, command)| StandInRelay::advertising(vec![advertised(id, command)]))
        .into();
    for relay in &quiet {
        paired(&hub, relay);
    }
    let losing: Vec<_> = (10..)
        .zip(ENDINGS)
        .map(|(id, (name, reason, ..))| {
            let ended = Arc::new(AtomicBool::new(false));
            let relay = ending(advertised(id, name), reason, &ended);
            paired(&hub, &relay);
            (relay, ended)
        })
        .collect();
    let named = ["yak", "older", "gone", "left"].into_iter();
    let named: Vec<_> = named.chain(ENDINGS.map(|(name, ..)| name)).collect();
    rename(&hub, &named);
    let fresh = StandInRelay::advertising(vec![advertised(4, "fresh")]);

    let look = one_frame("bottom-right");
    let mut monitor = framed_themed_monitor(&hub, look, &still.monitor());
    open(&mut monitor);
    for name in &named {
        row(&mut monitor, &[name, "Linked"]);
    }
    // Two losses: one relay comes back, and the other's redial is refused.
    yak.kill();
    toasted(&monitor, &said("yak", "Link lost"));
    quiet[0].refuse();
    toasted(&monitor, &said("older", "Link lost"));
    yak.start_again();
    still.redial_all(&hub, 2);
    row(&mut monitor, &["yak", "Linked"]);
    row(&mut monitor, &["older", "Upgrade"]);

    monitor.send("\x1b[B\x1b[Bd").unwrap();
    row(&mut monitor, &["gone", "Disconnected"]);
    monitor.send("\x1b[B\x1b[3~").unwrap();
    shows(
        &mut monitor,
        " Forget the relay ",
        &["Forget left?", "[ Cancel ]"],
    );
    monitor.send("\x1b[C\r").unwrap();
    let forgotten = |screen: &str| {
        boxed(screen, LINKS).is_some_and(|lines| {
            let named = |name: &str| lines.iter().any(|line| line.starts_with(name));
            named("gone") && !named("left")
        })
    };
    if monitor.wait_for_screen(forgotten).is_err() {
        panic!("left is still listed:\n{}", monitor.screen());
    }
    monitor.send("p").unwrap();
    shows(&mut monitor, LINKS, &["Pair with a relay"]);
    let (address, pin) = (fresh.address(), fresh.pin());
    monitor.send(format!("{address}\t\t{pin}\r")).unwrap();
    shows(
        &mut monitor,
        LINKS,
        &["Name the relay", "Name       [ stand-in"],
    );
    monitor.send("\r").unwrap();
    row(&mut monitor, &["stand-in", "Linked"]);

    let mut wanted = vec![said("yak", "Link lost"), said("older", "Link lost")];
    for ((_, ended), (name, _, label, colour)) in losing.iter().zip(ENDINGS) {
        ended.store(true, Ordering::Relaxed);
        let text = said(name, label);
        toasted(&monitor, &text);
        assert!(
            bordered(&monitor, &text, colour),
            "{text:?} not in {colour}"
        );
        wanted.push(text);
    }
    assert_eq!(toasts(&monitor), wanted);
    silent(&monitor);

    leave(monitor);
    for relay in quiet.into_iter().chain([fresh]) {
        relay.finish();
    }
    for (relay, _) in losing {
        relay.finish();
    }
    yak.stop();
    hub.assert_clean();
}

/// How many relays' marks on `monitor`'s band are in the colour of a lost
/// link.
fn lost(monitor: &Terminal) -> usize {
    let red = |cell: &&climon2_test_term::Cell| {
        ["●", "○"].contains(&cell.text.as_str()) && cell.foreground == Color::Ansi(AnsiColor::Red)
    };
    monitor.cells(0).iter().filter(red).count()
}

/// Puts `bytes` in the file `store` at once, so that a monitor reads what it
/// held before or all of them, and never the empty file of a write under
/// way: that is another error, and so another notice.
fn written(store: &Path, bytes: &[u8]) {
    let staged = store.parent().unwrap().with_file_name("staged");
    fs::copy(store, &staged).unwrap();
    fs::write(&staged, bytes).unwrap();
    fs::rename(staged, store).unwrap();
}

/// LNK-08 (Monitor, Fault): a pairing store that cannot be read raises the
/// store notice, bordered as a notice is, and one that starts again while
/// the first still waits in the queue is not queued again. The toasts wait
/// while a confirmation leaves a host of ten rows no room for one; the band
/// says meanwhile what the monitor has heard.
#[test]
fn lnk_08_the_store_notice_is_a_toast_and_is_not_queued_twice() {
    let hub = Package::new();
    let local = kept(&hub, &UNTIMED[2].argv);
    let still = StillLinks::new(&hub);
    let ended = [(); 2].map(|()| Arc::new(AtomicBool::new(false)));
    let relays = [0, 1].map(|at| {
        let relay = ending(advertised(at + 1, "cmd"), None, &ended[usize::from(at)]);
        paired(&hub, &relay);
        relay
    });
    rename(&hub, &["ox", "yak"]);
    let look = one_frame("center-middle");
    let mut monitor = framed_themed_monitor(&hub, look, &still.monitor());
    lists(
        &mut monitor,
        &[&[UNTIMED[2].command], &["ox", "cmd"], &["yak", "cmd"]],
    );
    monitor.send(UNTIMED[2].search).unwrap();
    lists(&mut monitor, &[&[UNTIMED[2].command]]);
    monitor.send("\x1b[B\r").unwrap();
    let band = |monitor: &mut Terminal, text: &str, followed: bool| {
        let says = |screen: &str| {
            let band = screen.lines().next().unwrap_or_default();
            band.contains(text) && band.contains("changes not followed") != followed
        };
        if monitor.wait_for_screen(says).is_err() {
            panic!("{text:?}, followed {followed}:\n{}", monitor.screen());
        }
    };
    band(&mut monitor, "●○○ local", true);

    monitor.send("\x0b").unwrap();
    monitor.wait_for_text("Delete session").unwrap();
    monitor.resize(10, support::pair::HUB_COLS).unwrap();
    let asks = |screen: &str| screen.lines().count() == 10 && screen.contains("Delete session");
    monitor.wait_for_screen(asks).unwrap();
    let store = links(&hub).join("relays.json");
    let good = fs::read(&store).unwrap();
    let damage = |monitor: &mut Terminal| {
        written(&store, b"damaged");
        band(monitor, "●○○ local", false);
    };
    let repair = |monitor: &mut Terminal| {
        written(&store, &good);
        band(monitor, "●○○ local", true);
    };
    let lose = |monitor: &Terminal, at: usize| {
        ended[at].store(true, Ordering::Relaxed);
        give_up::wait_for("the lost link's mark", || {
            (lost(monitor) > at).then_some(())
        });
    };
    damage(&mut monitor);
    repair(&mut monitor);
    lose(&monitor, 0);
    damage(&mut monitor);
    repair(&mut monitor);
    assert_eq!(toasts(&monitor), Vec::<String>::new(), "none has room");
    monitor.send(support::links_dialog::ESCAPE).unwrap();
    toasted(&monitor, &said("ox", "Link lost"));
    // Had the second notice been queued it would show before this.
    lose(&monitor, 1);
    toasted(&monitor, &said("yak", "Link lost"));
    let shown = toasts(&monitor);
    let notice = &shown[0];
    assert!(
        notice.starts_with("relay changes not followed: ") && notice.contains("relays.json"),
        "{notice}"
    );
    let losses = ["ox", "yak"].map(|name| said(name, "Link lost"));
    assert_eq!(shown[1..], losses);
    assert!(bordered(&monitor, notice, GRAY), "not bright black");
    silent(&monitor);

    leave(monitor);
    for relay in relays {
        relay.finish();
    }
    kill_session(&hub, &local);
    hub.assert_clean();
}
