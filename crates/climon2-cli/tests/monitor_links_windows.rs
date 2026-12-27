//! The hub monitor on Windows (#549; spec #488): its link commands and the
//! Monitor layer of its terminal-facing scenarios, SEL-04 to SEL-09,
//! DLG-01, DLG-02 and HOS-01, under both host models. The installed hub
//! monitor runs as `c2 m` from `pwsh`, paired by `c2 monitor pair` with
//! link peer stand-ins in the relays' role, as #549 asks; the scenarios
//! with a packaged relay on Windows are #550's. Expectations are the Unix
//! suites' (`climon2-e2e`'s `link_state`, `links_dialog` and `hostile`).
//!
//! cargo runs tests in a job that refuses breakaway, and so does the CI
//! runner, so each test that starts the monitor runs again outside every job
//! (`climon2_test_term::rerun_outside`).
#![cfg(windows)]
// Each test binary uses part of it.
#[allow(dead_code)]
mod support;

use climon2_link_peers::{
    Advertisement, Link, Next, RelayClose, RelayEnd, RelayRecord, Session,
    hostile::{HostileRelay, Plan},
    played::{
        ARGUMENTS, COMMAND, DIRECTORY, NAME, NAME_SHOWN, Played, TITLES, TITLES_SHOWN, answering,
        id,
    },
    proxy::Proxy,
    stand_in::{Defect, Script, StandInRelay, archive},
};
use climon2_test_term::{
    HostModel, HostSettings, JobShape, Options, Terminal,
    dialog::{LINKED_BUTTONS, WAITING_BUTTONS},
    rerun_outside,
};
use portable_pty::CommandBuilder;
use std::{
    collections::BTreeMap,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
use support::{
    Home, Package, drawer,
    hub::{
        Hub, LINKS, boxed, dialog_room, dialog_shown, escape, in_box, lists, rows, shows,
        strip_says, table_row,
    },
    requests::{Baseline, untouched},
    still::StillLinks,
    wait,
};

climon2_test_term::outside_relay!();

/// PAIR-09 at the Monitor layer on Windows: a Ctrl+C at the PIN prompt
/// ends `c2 monitor pair` with 130 before anything is dialled, under each
/// host model. The launcher is the console's first program, as a shell's
/// would be, so its own status is the pairing's.
fn a_ctrl_c_at_the_pin_prompt_ends_the_pairing_with_130(model: HostModel) {
    let (package, home) = (Package::new(), Home::new());
    let mut command = CommandBuilder::new(package.launcher());
    climon2_test_term::outside_any_session(&mut command);
    command.args(["monitor", "pair", "127.0.0.1:9"]);
    command.env("CLIMON2_HOME", home.home());
    command.env("LOCALAPPDATA", home.local());
    let settings = HostSettings {
        model,
        job: JobShape::None,
    };
    let mut terminal =
        Terminal::spawn_hosted(command, 24, 100, Options::default(), settings).unwrap();
    wait(&mut terminal, &home, "PIN: ");
    terminal.send([0x03]).unwrap();
    let status = terminal.wait_exit().unwrap();
    assert_eq!(status, 130, "{status:#x}: {}", terminal.screen());
}

/// Each scenario under both host models, each run outside every job.
macro_rules! under_both_models {
    ($scenario:ident, $windows_terminal:ident, $vs_code:ident) => {
        #[test]
        fn $windows_terminal() {
            if !rerun_outside() {
                $scenario(HostModel::WindowsTerminal);
            }
        }

        #[test]
        fn $vs_code() {
            if !rerun_outside() {
                $scenario(HostModel::VsCode);
            }
        }
    };
}

under_both_models!(
    a_ctrl_c_at_the_pin_prompt_ends_the_pairing_with_130,
    a_ctrl_c_at_the_pin_prompt_ends_the_pairing_with_130_under_windows_terminal,
    a_ctrl_c_at_the_pin_prompt_ends_the_pairing_with_130_under_vs_code
);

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
        working_directory: b"C:\\".to_vec(),
        depth: 1,
        created_at: *b"2026-11-27T09:30:00.000Z",
        release: "0.0.0-stand-in".to_owned(),
    })
}

/// Pairs `hub` with the stand-in `relay` and names it `name`.
fn paired(hub: &Hub, relay: &StandInRelay, name: &str) {
    hub.paired(&relay.address().to_string(), relay.pin(), name);
}

/// A script that advertises `advertised` once the link is established,
/// then does what `then` says on each later step.
fn advertising_then(
    advertised: Advertisement,
    mut then: impl FnMut(&mut RelayEnd) -> Next + Send + 'static,
) -> Script {
    let mut unsaid = Some(advertised);
    Box::new(move |end: &mut RelayEnd| {
        if !matches!(end.link(), Link::Established(_)) {
            return then(end);
        }
        match unsaid.take() {
            Some(advertisement) => {
                end.send(&RelayRecord::Advertisement(advertisement))
                    .unwrap();
                Next::Step
            }
            None => then(end),
        }
    })
}

/// A stand-in that advertises `advertised` on each link and, once `lost`
/// is raised, stops every connection with no Close, the link's and each
/// redial's alike, as a relay that went away does: the hub monitor's link
/// is lost, and it keeps redialling.
fn losing(advertised: Advertisement, lost: &Arc<AtomicBool>) -> StandInRelay {
    let lost = Arc::clone(lost);
    StandInRelay::serving(move || {
        let lost = Arc::clone(&lost);
        advertising_then(advertised.clone(), move |_| {
            if lost.load(Ordering::Relaxed) {
                Next::Stop
            } else {
                Next::Wait
            }
        })
    })
}

/// A stand-in that advertises `advertised` on each link and closes the
/// link as its user's cut does once `cut` is raised.
fn cutting(advertised: Advertisement, cut: &Arc<AtomicBool>) -> StandInRelay {
    let cut = Arc::clone(cut);
    StandInRelay::serving(move || {
        let cut = Arc::clone(&cut);
        let mut closed = false;
        advertising_then(advertised.clone(), move |end| {
            if closed || !matches!(end.link(), Link::Established(_)) {
                return Next::Wait;
            }
            if cut.load(Ordering::Relaxed) {
                closed = true;
                end.close(RelayClose::Cut).unwrap();
                return Next::Step;
            }
            Next::Wait
        })
    })
}

/// A stand-in that takes its pairing's first link, then refuses every
/// link with `reason`.
fn refusing(reason: RelayClose) -> StandInRelay {
    StandInRelay::refusing_after(1, reason, || Box::new(|_: &mut RelayEnd| Next::Wait))
}

/// Searches the open large drawer for `text`, until it lists the one row
/// with `row`'s texts, and waits until the strip starts with `said`; then
/// clears the search.
fn explains(monitor: &mut Terminal, text: &str, row: &[&str], said: &str) {
    monitor.send(text).unwrap();
    lists(monitor, &[row]);
    strip_says(monitor, said);
    monitor.send("\x7f".repeat(text.chars().count())).unwrap();
}

/// Selects the one row `text` finds from a freshly opened large drawer,
/// and waits until its top row holds each of `top` and the screen
/// `overlay`.
fn opened(monitor: &mut Terminal, text: &str, top: &[&str], overlay: &str) {
    drawer::open(monitor);
    monitor.send(text).unwrap();
    shows(monitor, text);
    monitor.send("\r").unwrap();
    let shown = |screen: &str| {
        let first = screen.lines().next().unwrap_or_default();
        top.iter().all(|text| first.contains(text)) && screen.contains(overlay)
    };
    if monitor.wait_for_screen(shown).is_err() {
        panic!("{top:?} and {overlay:?} never shown:\n{}", monitor.screen());
    }
}

/// SEL-04 at the Monitor layer: local sessions and the sessions of two
/// relays share one list, with a machine column between status and title:
/// blank, or the relay's name as a chip (#1474). Search covers a relay's name; a local
/// row's search string names no machine, so `local` finds nothing (DRW-06)
/// and the local session is found by its title.
fn sel_04_local_and_relayed_sessions_share_one_list(model: HostModel) {
    let Some(hub) = Hub::new(serde_json::json!({})) else {
        return;
    };
    hub.local("Alpha");
    let still = StillLinks::new(archive());
    let north = StandInRelay::advertising(vec![advertised(1, "north-cmd")]);
    paired(&hub, &north, "north");
    let south = StandInRelay::advertising(vec![advertised(2, "south-cmd")]);
    paired(&hub, &south, "south");

    let mut monitor = hub.monitor_with(model, &still.monitor());
    lists(
        &mut monitor,
        &[
            &["Running", "Alpha"],
            &["north", "north-cmd"],
            &["south", "south-cmd"],
        ],
    );
    monitor.send("north").unwrap();
    lists(&mut monitor, &[&["north", "north-cmd"]]);
    monitor.send("\x7f".repeat(5)).unwrap();
    monitor.send("Alpha").unwrap();
    lists(&mut monitor, &[&["Alpha"]]);

    hub.leave(monitor);
    north.finish();
    south.finish();
    hub.finish();
}

under_both_models!(
    sel_04_local_and_relayed_sessions_share_one_list,
    sel_04_local_and_relayed_sessions_share_one_list_under_windows_terminal,
    sel_04_local_and_relayed_sessions_share_one_list_under_vs_code
);

/// SEL-05, SEL-06 and SEL-07 at the Monitor layer (#199, items 2 to 4):
/// four relays' links go down, each for its own reason. A relay that went
/// away says `Link lost`, a cut one `On hold`, one sharing no link revision
/// `Upgrade`, and one its user disconnected `Disconnected`. Over each row
/// the strip names the relay, the reason and what happens next; over a row
/// whose link is up it marks each relay. A selected down row opens read-only:
/// under `Reconnecting...` while its relay is redialled, otherwise under an
/// overlay naming the reason, the top row naming the relay and the reason
/// either way.
fn sel_05_to_sel_07_each_down_relay_says_why(model: HostModel) {
    let Some(hub) = Hub::new(serde_json::json!({})) else {
        return;
    };
    let still = StillLinks::new(archive());
    let (lost, cut) = (Arc::default(), Arc::default());
    let yak = losing(advertised(1, "lost-cmd"), &lost);
    paired(&hub, &yak, "yak");
    let held = cutting(advertised(2, "held-cmd"), &cut);
    paired(&hub, &held, "held");
    let newer = StandInRelay::advertising(vec![advertised(3, "newer-cmd")]);
    paired(&hub, &newer, "newer");
    let gone = StandInRelay::advertising(vec![advertised(4, "gone-cmd")]);
    paired(&hub, &gone, "gone");

    let mut monitor = hub.monitor_with(model, &still.monitor());
    lists(
        &mut monitor,
        &[
            &["yak", "lost-cmd"],
            &["held", "held-cmd"],
            &["newer", "newer-cmd"],
            &["gone", "gone-cmd"],
        ],
    );
    let marks = "● yak  ● held  ● newer  ● gone";
    explains(&mut monitor, "lost-cmd", &["yak", "lost-cmd"], marks);

    lost.store(true, Ordering::Relaxed);
    cut.store(true, Ordering::Relaxed);
    newer.refuse();
    hub.ran(&["monitor", "disconnect", "gone"]);
    // Only a redial finds that a relay shares no link revision.
    still.redial(&hub, 3);
    lists(
        &mut monitor,
        &[
            &["Link lost", "yak", "lost-cmd"],
            &["On hold", "held", "held-cmd"],
            &["Upgrade", "newer", "newer-cmd"],
            &["Disconnected", "gone", "gone-cmd"],
        ],
    );
    let cases: [(&str, &[&str], &str); 4] = [
        (
            "lost-cmd",
            &["Link lost", "yak", "lost-cmd"],
            "○ yak: link lost; redialling, next attempt ",
        ),
        (
            "held-cmd",
            &["On hold", "held", "held-cmd"],
            "○ held: cut; retrying every minute, next attempt in ",
        ),
        (
            "newer-cmd",
            &["Upgrade", "newer", "newer-cmd"],
            "○ newer: incompatible; upgrade climon2 on this machine, next attempt in ",
        ),
        (
            "gone-cmd",
            &["Disconnected", "gone", "gone-cmd"],
            "○ gone: disconnected; not dialling until you reconnect it",
        ),
    ];
    for (text, row, said) in cases {
        explains(&mut monitor, text, row, said);
    }

    opened(
        &mut monitor,
        "lost-cmd",
        &["lost-cmd", "yak: link lost", "Link lost"],
        "Reconnecting...",
    );
    opened(
        &mut monitor,
        "gone-cmd",
        &["gone-cmd", "gone: disconnected", "Disconnected"],
        "Not reconnecting: gone: disconnected",
    );
    let calm = |screen: &str| !screen.contains("Reconnecting...");
    assert!(
        monitor.wait_for_screen(calm).is_ok(),
        "{}",
        monitor.screen()
    );

    hub.leave(monitor);
    for stand_in in [yak, held, newer, gone] {
        stand_in.finish();
    }
}

under_both_models!(
    sel_05_to_sel_07_each_down_relay_says_why,
    sel_05_to_sel_07_each_down_relay_says_why_under_windows_terminal,
    sel_05_to_sel_07_each_down_relay_says_why_under_vs_code
);

/// SEL-08 at the Monitor layer (#199, item 5): a relay paired through a
/// faithful on-path proxy is named by the name it suggested, which crossed
/// only inside the encrypted link. Once its user renames it, the machine
/// column shows the chosen name, which never crosses the link: no byte on
/// the wire holds either name in the clear.
fn sel_08_a_relay_keeps_its_suggested_name_until_renamed(model: HostModel) {
    let chosen = "chosen-only-here";
    let Some(hub) = Hub::new(serde_json::json!({})) else {
        return;
    };
    let still = StillLinks::new(archive());
    let relay = StandInRelay::advertising(vec![advertised(5, "named-cmd")]);
    let proxy = Proxy::faithful(relay.address());
    hub.pair(&proxy.address().to_string(), relay.pin());

    let mut monitor = hub.monitor_with(model, &still.monitor());
    lists(&mut monitor, &[&["stand-in", "named-cmd"]]);
    hub.leave(monitor);
    hub.ran(&["monitor", "edit", "stand-in", "--name", chosen]);
    let mut monitor = hub.monitor_with(model, &still.monitor());
    // The chosen name is over a chip's 14 cells, so the chip cuts it.
    lists(
        &mut monitor,
        &[&[&support::pair::chip(chosen), "named-cmd"]],
    );
    hub.leave(monitor);

    let carried = proxy.carried();
    // A pairing, its first link, then a link from each monitor.
    assert!(carried.len() >= 4, "{}", carried.len());
    for connection in &carried {
        for sent in [&connection.to_relay, &connection.to_hub] {
            for name in [chosen, "stand-in"] {
                let clear = sent
                    .windows(name.len())
                    .any(|bytes| bytes == name.as_bytes());
                assert!(!clear, "{name:?} crossed in the clear");
            }
        }
    }
    drop(proxy);
    relay.finish();
}

under_both_models!(
    sel_08_a_relay_keeps_its_suggested_name_until_renamed,
    sel_08_a_relay_keeps_its_suggested_name_until_renamed_under_windows_terminal,
    sel_08_a_relay_keeps_its_suggested_name_until_renamed_under_vs_code
);

/// `relays`, a hub monitor's `relays.json`, without each relay's
/// `last_linked_at`, which a link moves.
fn unlinked(mut relays: serde_json::Value) -> serde_json::Value {
    for relay in relays["relays"].as_array_mut().unwrap() {
        relay.as_object_mut().unwrap().remove("last_linked_at");
    }
    relays
}

/// Closes whatever modal element is open with a bare Escape, then sends
/// `keys`: a command such as the links dialog or the key bindings screen
/// opens only with no modal element open (KEY-04, #851).
fn unmodal_then(monitor: &mut Terminal, keys: &str) {
    escape(monitor);
    monitor.send(keys).unwrap();
}

/// Waits until the key bindings screen lists the command that opens the
/// links dialog with its prefixed key (#853).
fn lists_monitor_links(monitor: &mut Terminal) {
    shows(monitor, " key bindings ");
    // The search brings the line into view.
    monitor.send("monitor links").unwrap();
    // The screen replaces the large drawer: its title can show before its
    // lines do, so wait for the line.
    let listed = |screen: &str| {
        let links = screen.lines().find(|line| line.contains("Monitor links"));
        links.is_some_and(|line| line.contains(" Ctrl+L "))
    };
    if monitor.wait_for_screen(listed).is_err() {
        panic!("no Monitor links binding:\n{}", monitor.screen());
    }
}

/// SEL-09 at the Monitor layer (#199, item 6): the large sessions drawer
/// gains no link action. The key bindings screen lists the command that
/// opens the links dialog, and the letters of the links dialog's actions
/// typed in the drawer only search: the relay stays linked and its record
/// unchanged.
fn sel_09_the_sessions_drawer_has_no_link_actions(model: HostModel) {
    let Some(hub) = Hub::new(serde_json::json!({})) else {
        return;
    };
    let still = StillLinks::new(archive());
    let relay = StandInRelay::advertising(vec![advertised(6, "yak-cmd")]);
    paired(&hub, &relay, "yak");
    let before = unlinked(hub.relays());
    let mut monitor = hub.monitor_with(model, &still.monitor());
    lists(&mut monitor, &[&["yak", "yak-cmd"]]);

    // The links dialog is not the sessions drawer (#512, #853).
    unmodal_then(&mut monitor, "\x02");
    lists_monitor_links(&mut monitor);
    unmodal_then(&mut monitor, "\x07");
    drawer::wait_open(&mut monitor);
    monitor.send("pdrfel").unwrap();
    lists(&mut monitor, &[]);
    monitor.send("\x7f".repeat(6)).unwrap();
    lists(&mut monitor, &[&["yak", "yak-cmd"]]);
    strip_says(&mut monitor, "● yak");
    // A link moves each relay's last_linked_at (#512); every other field
    // of every pairing is as it was.
    assert_eq!(unlinked(hub.relays()), before);

    hub.leave(monitor);
    relay.finish();
}

under_both_models!(
    sel_09_the_sessions_drawer_has_no_link_actions,
    sel_09_the_sessions_drawer_has_no_link_actions_under_windows_terminal,
    sel_09_the_sessions_drawer_has_no_link_actions_under_vs_code
);

/// The links dialog's lines on `screen`.
fn dialog(screen: &str) -> Option<Vec<String>> {
    boxed(screen, LINKS)
}

/// Opens the links dialog with Ctrl+L, once Escape has closed the large
/// drawer, which the dialog does not open over (KEY-04, #851).
fn open(monitor: &mut Terminal) -> Vec<String> {
    unmodal_then(monitor, "\x0c");
    in_box(monitor, LINKS, &["[ P Pair ]"])
}

/// Closes the links dialog with Escape, and waits until it has gone.
fn close(monitor: &mut Terminal) {
    escape(monitor);
    let gone = |screen: &str| !dialog_shown(screen);
    if monitor.wait_for_screen(gone).is_err() {
        panic!("the dialog stayed:\n{}", monitor.screen());
    }
}

/// Waits until the links dialog's table row reads `cells`.
fn row(monitor: &mut Terminal, cells: &[&str]) {
    in_box(monitor, LINKS, &[&table_row(cells)]);
}

/// The key fingerprint of the relay the hub remembers at `index`, as the
/// pairing resolution's display needs it: the first 16 bytes of its key's
/// SHA-256, as colon-joined groups of four lowercase hexadecimal digits,
/// worked out independently of the link code.
fn relay_print(hub: &Hub, index: usize) -> String {
    let relays = hub.relays();
    let key = relays["relays"][index]["relay_public_key"]
        .as_str()
        .unwrap()
        .to_owned();
    let bytes: Vec<u8> = (0..key.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&key[at..at + 2], 16).unwrap())
        .collect();
    let digest = <sha2::Sha256 as sha2::Digest>::digest(&bytes);
    let hex: String = digest[..16]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let groups: Vec<_> = hex
        .as_bytes()
        .chunks(4)
        .map(|group| std::str::from_utf8(group).unwrap())
        .collect();
    groups.join(":")
}

/// DLG-01 (#474, items 1 to 5): Ctrl+L opens the dialog over a session;
/// with no relays it says how to get a PIN.
/// It lists each relay with its name, state, release, address and the day
/// it last linked, in each of the six states; the detail strip gives the
/// highlighted relay's fingerprint and pairing date, and why its link is
/// down and what happens next; the buttons are for what applies. The key
/// bindings screen lists its command (#853), and Escape closes the
/// dialog, back to what it covered.
fn dlg_01_the_dialog_lists_every_relay_in_its_state(model: HostModel) {
    let Some(hub) = Hub::new(serde_json::json!({})) else {
        return;
    };
    hub.local("Alpha");
    let mut monitor = hub.framed(model);
    // With no relay remembered, the drawer has no machine column.
    lists(&mut monitor, &[&["Running", "Alpha"]]);
    let empty = open(&mut monitor);
    let separator = "─".repeat(dialog_room() + 2);
    assert_eq!(
        empty,
        [
            "A relay is a program on another machine that offers that machine's sessions to this",
            "monitor. Run c2 relay on the other machine and press p there to get a PIN.",
            separator.as_str(),
            "[ P Pair ] [ Esc Close ]",
        ]
    );
    close(&mut monitor);
    lists(&mut monitor, &[&["Running", "Alpha"]]);
    unmodal_then(&mut monitor, "\x02");
    lists_monitor_links(&mut monitor);
    hub.leave(monitor);

    let still = StillLinks::new(archive());
    let lost = Arc::default();
    let yak = losing(advertised(1, "yak-cmd"), &lost);
    paired(&hub, &yak, "yak");
    let held = refusing(RelayClose::OnHold);
    paired(&hub, &held, "held");
    let newer = StandInRelay::advertising(vec![advertised(2, "newer-cmd")]);
    paired(&hub, &newer, "newer");
    newer.refuse();
    let gone = StandInRelay::advertising(vec![advertised(3, "gone-cmd")]);
    paired(&hub, &gone, "gone");
    hub.ran(&["monitor", "disconnect", "gone"]);
    let forgot = refusing(RelayClose::NotPaired);
    paired(&hub, &forgot, "forgot");
    let addresses: Vec<String> = [&yak, &held, &newer, &gone, &forgot]
        .iter()
        .map(|relay| relay.address().to_string())
        .collect();

    let mut monitor = hub.framed_with(model, &still.monitor());
    lists(&mut monitor, &[&["Alpha"], &["yak", "yak-cmd"]]);
    open(&mut monitor);
    let lines = in_box(&mut monitor, LINKS, &["yak                   Linked"]);
    let linked_on = lines[1].rsplit(' ').next().unwrap().to_owned();
    assert_eq!(linked_on.len(), 10, "a day: {linked_on}");
    let release = "0.0.0-stand-in";
    row(
        &mut monitor,
        &["NAME", "STATE", "VERSION", "ADDRESS", "LAST LINKED"],
    );
    row(
        &mut monitor,
        &["yak", "Linked", release, &addresses[0], &linked_on],
    );
    row(
        &mut monitor,
        &["held", "On hold", "-", &addresses[1], &linked_on],
    );
    row(
        &mut monitor,
        &["newer", "Upgrade", "-", &addresses[2], &linked_on],
    );
    row(
        &mut monitor,
        &["gone", "Disconnected", "-", &addresses[3], &linked_on],
    );
    row(
        &mut monitor,
        &["forgot", "Pair again", "-", &addresses[4], &linked_on],
    );
    let print = |index| {
        format!(
            "Fingerprint {} · paired {linked_on}",
            relay_print(&hub, index)
        )
    };
    in_box(&mut monitor, LINKS, &[&print(0), LINKED_BUTTONS]);
    let cases: [(usize, &str, &str); 4] = [
        (
            1,
            "on hold; retrying every minute, next attempt in ",
            WAITING_BUTTONS,
        ),
        (
            2,
            "incompatible; upgrade climon2 on this machine, next attempt in ",
            WAITING_BUTTONS,
        ),
        (
            3,
            "disconnected; not dialling until you reconnect it",
            "[ P Pair ] [ E Edit ] [ R Reconnect ]",
        ),
        (
            4,
            "the relay no longer remembers this monitor; not dialling until you pair again",
            "[ P Pair again ] [ E Edit ]",
        ),
    ];
    for (index, why, keys) in cases {
        monitor.send("\x1b[B").unwrap();
        in_box(&mut monitor, LINKS, &[&print(index), why, keys]);
    }

    lost.store(true, Ordering::Relaxed);
    for _ in 0..4 {
        monitor.send("\x1b[A").unwrap();
    }
    row(
        &mut monitor,
        &["yak", "Link lost", release, &addresses[0], &linked_on],
    );
    in_box(
        &mut monitor,
        LINKS,
        &[&print(0), "link lost; redialling, next attempt "],
    );
    // The dialog opened with the large drawer closed (KEY-04, #851), so
    // closing it goes back to the local session, and it opens over that.
    close(&mut monitor);
    drawer::wait_closed(&mut monitor);
    open(&mut monitor);
    row(
        &mut monitor,
        &["held", "On hold", "-", &addresses[1], &linked_on],
    );
    close(&mut monitor);
    let bare = |screen: &str| !drawer::any(screen) && !dialog_shown(screen);
    assert!(
        monitor.wait_for_screen(bare).is_ok(),
        "{}",
        monitor.screen()
    );

    hub.leave(monitor);
    for stand_in in [yak, held, newer, gone, forgot] {
        stand_in.finish();
    }
    hub.finish();
}

under_both_models!(
    dlg_01_the_dialog_lists_every_relay_in_its_state,
    dlg_01_the_dialog_lists_every_relay_in_its_state_under_windows_terminal,
    dlg_01_the_dialog_lists_every_relay_in_its_state_under_vs_code
);

/// The names the hub remembers, in order.
fn names(hub: &Hub) -> Vec<String> {
    let relays = hub.relays();
    let relays = relays["relays"].as_array().unwrap().iter();
    relays
        .map(|relay| relay["name"].as_str().unwrap().to_owned())
        .collect()
}

/// DLG-02 (#474, items 9, 11 and 13): one form edits a relay's name and
/// address with no PIN, refusing a name another relay has; the machine
/// column and the store take the new name. Forget asks first, Cancel
/// focused, saying what it does; confirmed, the relay leaves the dialog,
/// its sessions the list, and its record the store.
fn dlg_02_one_form_edits_a_relay_and_forget_asks_first(model: HostModel) {
    let Some(hub) = Hub::new(serde_json::json!({})) else {
        return;
    };
    let still = StillLinks::new(archive());
    let yak = StandInRelay::advertising(vec![advertised(1, "yak-cmd")]);
    paired(&hub, &yak, "yak");
    let pi = StandInRelay::advertising(vec![advertised(2, "pi-cmd")]);
    paired(&hub, &pi, "pi");
    let address = yak.address().to_string();
    let mut monitor = hub.framed_with(model, &still.monitor());
    lists(&mut monitor, &[&["yak", "yak-cmd"], &["pi", "pi-cmd"]]);
    open(&mut monitor);

    monitor.send("e").unwrap();
    in_box(
        &mut monitor,
        LINKS,
        &[
            "Edit the relay",
            "Name       [ yak",
            &format!("Address    [ {address}"),
        ],
    );
    monitor.send("\x7f\x7f\x7fpi\r").unwrap();
    in_box(
        &mut monitor,
        LINKS,
        &[
            "Edit the relay",
            "another relay is already named pi",
            "[ Cancel ] [ Save ]",
        ],
    );
    assert_eq!(names(&hub), ["yak", "pi"], "nothing is written");
    monitor.send("\x7f\x7fbox\r").unwrap();
    row(&mut monitor, &["box", "Linked"]);
    let saved = |screen: &str| !screen.contains("Edit the relay");
    assert!(monitor.wait_for_screen(saved).is_ok());
    assert_eq!(names(&hub), ["box", "pi"]);
    close(&mut monitor);
    lists(&mut monitor, &[&["box", "yak-cmd"], &["pi", "pi-cmd"]]);

    open(&mut monitor);
    monitor.send("\x1b[3~").unwrap();
    let asked = in_box(
        &mut monitor,
        " Forget the relay ",
        &["Forget box?", "[ Cancel ]"],
    );
    assert_eq!(
        asked,
        [
            "Forget box?",
            "Its link closes now if one is up, its sessions leave the list,",
            "and linking with it again needs a new PIN.",
            "",
            "[ Cancel ] [ Forget ]",
        ]
    );
    monitor.send("\r").unwrap();
    let cancelled = |screen: &str| !screen.contains("╭─ Forget the relay ");
    assert!(monitor.wait_for_screen(cancelled).is_ok());
    assert_eq!(names(&hub), ["box", "pi"], "Cancel forgets nothing");
    monitor.send("\x1b[3~").unwrap();
    in_box(&mut monitor, " Forget the relay ", &["Forget box?"]);
    monitor.send("\x1b[C\r").unwrap();
    let forgotten = |screen: &str| {
        dialog(screen).is_some_and(|lines| {
            lines.iter().any(|line| line.starts_with("pi"))
                && !lines.iter().any(|line| line.starts_with("box"))
        })
    };
    if monitor.wait_for_screen(forgotten).is_err() {
        panic!("{}", monitor.screen());
    }
    assert_eq!(names(&hub), ["pi"]);
    close(&mut monitor);
    lists(&mut monitor, &[&["pi", "pi-cmd"]]);

    hub.leave(monitor);
    pi.finish();
    yak.finish();
}

under_both_models!(
    dlg_02_one_form_edits_a_relay_and_forget_asks_first,
    dlg_02_one_form_edits_a_relay_and_forget_asks_first_under_windows_terminal,
    dlg_02_one_form_edits_a_relay_and_forget_asks_first_under_vs_code
);

/// Whether `text` holds a character that a terminal interprets.
fn controls(text: &str) -> Vec<char> {
    text.chars()
        .filter(|character| character.is_control() && !matches!(character, '\n' | '\r'))
        .collect()
}

/// Waits until `hub`'s monitor log records a toast shown about one of
/// the hostile relay's two sessions that need attention, `first` or
/// `second`. Whichever session initial selection takes, the local one or
/// either of the two, one of the two is not viewed and is toasted (spec
/// #73, "Initial selection"; #1090). A toast is on screen for under three
/// seconds, which a slow runner can miss; the log's record of it lasts
/// (#1173).
fn toasted(hub: &Hub, sessions: [[u8; 16]; 2]) {
    let lines = sessions.map(|id| {
        let id = climon2_core::SessionId::from_bytes(id);
        format!("toast shown kind=Attention session={id} on ")
    });
    let general = hub.home.home().join(r"logs\general");
    climon2_test_term::give_up::wait_for("a toast about a relay's session logged", || {
        // Read as the monitor writes, a record may be cut mid-character.
        let logs = std::fs::read_dir(&general).into_iter().flatten().flatten();
        let read = logs.flat_map(|log| std::fs::read(log.path()));
        let logged: Vec<_> = read
            .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
            .collect();
        let logged = logged.concat();
        lines.iter().any(|line| logged.contains(line)).then_some(())
    });
}

/// HOS-01 (T9, R18): a hostile relay puts escape sequences and control
/// characters in its name, its sessions' titles, commands, arguments and
/// working directories, the release its Hello states, a refusal and a
/// diagnostic. `c2 monitor pair` reports its name without them. The
/// sessions drawer lists its sessions with each control character shown as text,
/// and a toast announces one, as the monitor's log records. The host acts
/// on none of them: no title of theirs is set, it stays on its alternate screen, and it is
/// asked for nothing more. The hub monitor's log, at trace level, holds the
/// refusal and the diagnostic as text, no control character but its line
/// breaks, no forged line, and no argument or working directory: LOG-07's
/// Monitor layer for a relay's sessions (R16, R18).
fn hos_01_a_hostile_relays_text_reaches_the_hub_monitor_as_inert_text(model: HostModel) {
    let Some(hub) = Hub::new(serde_json::json!({"limits": {"retry": {"initial_ms": 200}}})) else {
        return;
    };
    hub.local("Alpha");
    let [first, second, refused] = [id(1), id(2), id(3)];
    let played = BTreeMap::from([
        (first, Played::Titled(TITLES[0])),
        (second, Played::Titled(TITLES[1])),
        (refused, Played::Refused),
    ]);
    let advertised = |id, command: &[u8]| {
        climon2_link_peers::played::advertised(id, command, &ARGUMENTS, DIRECTORY)
    };
    let relay = HostileRelay::start(
        NAME,
        vec![Plan::Held {
            advertised: vec![
                advertised(first, COMMAND),
                advertised(second, COMMAND),
                advertised(refused, b"refused-cmd"),
            ],
            answer: answering(played),
        }],
    );
    let reported = hub.pair(&relay.address().to_string(), relay.pin());
    assert!(
        reported.starts_with(&format!("paired with {NAME_SHOWN} (key fingerprint ")),
        "{reported:?}"
    );
    assert_eq!(controls(&reported), Vec::<char>::new(), "{reported:?}");

    let still = StillLinks::new(archive());
    let mut env = still.monitor();
    env.push(("CLIMON2_LOG", "trace"));
    let mut monitor = hub.framed_with(model, &env);
    let baseline = Baseline::of(&monitor);
    toasted(&hub, [first, second]);
    let all = |screen: &str| {
        let rows = rows(screen).unwrap_or_default();
        rows.len() == 4 && rows.iter().any(|row| row.contains("Alpha"))
    };
    if monitor.wait_for_screen(all).is_err() {
        panic!("not the four sessions:\n{}", monitor.screen());
    }
    // The list cuts a long title (#1484): a search finds each row, and the
    // band names it whole once it is selected.
    // The machine's chip is at most 16 cells, so it cuts the long name.
    let chip = "evil]2;PWNED-…";
    for (search, status, whole) in [
        ("1049lA", "Needs attention", TITLES_SHOWN[0]),
        ("1049lB", "Needs attention", TITLES_SHOWN[1]),
        (
            "refused",
            "Unavailable",
            "refused-cmd \\u{1b}[6nARG-SECRET \\u{9b}14tmore",
        ),
    ] {
        drawer::wait_open(&mut monitor);
        monitor.send(search).unwrap();
        lists(&mut monitor, &[&[status, chip]]);
        monitor.send("\r").unwrap();
        drawer::wait_closed(&mut monitor);
        let named = |screen: &str| screen.lines().next().is_some_and(|top| top.contains(whole));
        if monitor.wait_for_screen(named).is_err() {
            panic!("{whole:?} not in the band:\n{}", monitor.screen());
        }
        monitor.send("\x07").unwrap();
    }
    drawer::wait_open(&mut monitor);
    escape(&mut monitor);
    untouched(&monitor, &baseline, &hub.home);

    // The links dialog (#512) lists the relay by its name and the release
    // its Hello stated, each clipped to its column, as text; the forget
    // confirmation names it whole.
    unmodal_then(&mut monitor, "\x0c");
    shows(
        &mut monitor,
        "evil]2;PWNED-NAME[2…  Linked          ]2;PWNED-RELE…",
    );
    monitor.send("\x1b[3~").unwrap();
    shows(&mut monitor, &format!("Forget {NAME_SHOWN}?"));
    escape(&mut monitor);
    escape(&mut monitor);
    let closed = |screen: &str| !dialog_shown(screen);
    assert!(monitor.wait_for_screen(closed).is_ok());
    untouched(&monitor, &baseline, &hub.home);
    hub.leave(monitor);

    let logged = hub.general_logs();
    for inert in [
        "\\u{1b}]2;PWNED-REFUSAL\\u{7}\\r\\nforged refusal line",
        "\\u{1b}]2;PWNED-DIAGNOSTIC\\u{7}\\r\\nforged diagnostic line",
        "release=\"]2;PWNED-RELEASE0.0.0\"",
    ] {
        assert!(logged.contains(inert), "{inert} not logged:\n{logged}");
    }
    assert_eq!(controls(&logged), Vec::<char>::new(), "{logged}");
    assert!(!logged.contains("\nforged"), "{logged}");
    for secret in ["ARG-SECRET", "CWD-SECRET"] {
        assert!(!logged.contains(secret), "{secret}:\n{logged}");
    }
    relay.finish();
    hub.finish();
}

under_both_models!(
    hos_01_a_hostile_relays_text_reaches_the_hub_monitor_as_inert_text,
    hos_01_a_hostile_relays_text_reaches_the_hub_monitor_as_inert_text_under_windows_terminal,
    hos_01_a_hostile_relays_text_reaches_the_hub_monitor_as_inert_text_under_vs_code
);

/// A `c2 monitor pair` that failed before pairing: status 125, nothing on
/// stdout, and `reason` on stderr.
fn assert_unpaired(output: &std::process::Output, reason: &str) {
    assert_eq!(output.status.code(), Some(125), "{output:?}");
    assert!(output.stdout.is_empty(), "{output:?}");
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        format!("climon2: error: {reason}\n")
    );
}

/// PAIR-10 at the Contract layer on Windows (P13-14, CM10): with stdin a
/// pipe there is no prompt and one line is read. No flag, environment
/// variable or setting carries a PIN. The address is used and remembered
/// as typed, a host name here, never checked against the invitation's
/// hint, which is the stand-in's numeric address.
fn pair_10_the_pin_comes_only_from_the_prompt_or_stdin() {
    let Some(hub) = Hub::new(serde_json::json!({})) else {
        return;
    };
    let relay = StandInRelay::start(Defect::Exact);
    let pin = relay.pin().to_owned();
    let typed = format!("localhost:{}", relay.address().port());

    let flagged = hub.c2(&["monitor", "pair", &typed, "--pin", &pin], "");
    assert_eq!(flagged.status.code(), Some(2), "{flagged:?}");
    let from_env = hub.c2_with(
        &["monitor", "pair", &typed],
        "",
        &[("CLIMON2_PIN", &pin), ("PIN", &pin)],
    );
    assert_unpaired(
        &from_env,
        "a PIN is 8 digits; hyphens and spaces are ignored",
    );
    let config = hub.home.home().join("config.toml");
    let kept = std::fs::read_to_string(&config).unwrap();
    std::fs::write(&config, format!("monitor.pin = \"{pin}\"\n")).unwrap();
    let configured = hub.c2(&["monitor", "pair", &typed], "");
    assert_eq!(configured.status.code(), Some(125), "{configured:?}");
    assert!(configured.stdout.is_empty(), "{configured:?}");
    std::fs::write(&config, kept).unwrap();

    let output = hub.c2(&["monitor", "pair", &typed], &format!("{pin}\nignored\n"));
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert!(output.stderr.is_empty(), "no prompt on a pipe: {output:?}");
    assert_eq!(hub.relays()["relays"][0]["address"], typed.as_str());
    relay.finish();
}

#[test]
fn pair_10_the_pin_comes_only_from_the_prompt_or_stdin_on_windows() {
    if !rerun_outside() {
        pair_10_the_pin_comes_only_from_the_prompt_or_stdin();
    }
}

/// PAIR-10 at the Contract layer on Windows: with stdin a console,
/// `c2 monitor pair` prompts `PIN: ` and the console echoes the typing,
/// hyphen and all; Enter pairs.
fn pair_10_a_console_is_prompted_and_echoes_the_typing() {
    let (package, home) = (Package::new(), Home::new());
    let relay = StandInRelay::start(Defect::Exact);
    let mut command = CommandBuilder::new(package.launcher());
    climon2_test_term::outside_any_session(&mut command);
    command.args(["monitor", "pair", &relay.address().to_string()]);
    command.env("CLIMON2_HOME", home.home());
    command.env("LOCALAPPDATA", home.local());
    let settings = HostSettings {
        model: HostModel::WindowsTerminal,
        job: JobShape::None,
    };
    let mut terminal =
        Terminal::spawn_hosted(command, 24, 100, Options::default(), settings).unwrap();
    wait(&mut terminal, &home, "PIN: ");
    let pin = relay.pin().to_owned();
    terminal.send(&pin).unwrap();
    wait(&mut terminal, &home, &format!("PIN: {pin}"));
    terminal.send("\r").unwrap();
    let status = terminal.wait_exit().unwrap();
    assert_eq!(status, 0, "{status:#x}: {}", terminal.screen());
    assert!(terminal.screen().contains("paired with stand-in"));
    relay.finish();
}

#[test]
fn pair_10_a_console_is_prompted_and_echoes_the_typing_under_windows_terminal() {
    if !rerun_outside() {
        pair_10_a_console_is_prompted_and_echoes_the_typing();
    }
}

/// CMD-01 at the Contract layer on Windows (CM6): each `c2 monitor` verb
/// works by its full name and by its one-letter shortcut, under `monitor`
/// and `m`; an unknown verb is a usage error with status 2. Bare
/// `c2 monitor` starting the monitor is `monitor_windows.rs`'.
fn cmd_01_each_verb_works_by_name_and_by_shortcut() {
    let Some(hub) = Hub::new(serde_json::json!({})) else {
        return;
    };
    let named = StandInRelay::advertising(Vec::new());
    let output = hub.c2(
        &["monitor", "pair", &named.address().to_string()],
        &format!("{}\n", named.pin()),
    );
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let short = StandInRelay::advertising(Vec::new());
    let output = hub.c2(
        &["m", "p", &short.address().to_string()],
        &format!("{}\n", short.pin()),
    );
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let names = |hub: &Hub| -> Vec<String> {
        let relays = hub.relays();
        let relays = relays["relays"].as_array().unwrap().iter();
        relays
            .map(|relay| relay["name"].as_str().unwrap().to_owned())
            .collect()
    };
    // The second suggested `stand-in` while the first had it.
    assert_eq!(names(&hub), ["stand-in", "stand-in-2"]);

    hub.ran(&["monitor", "edit", "stand-in", "--name", "named"]);
    hub.ran(&["m", "e", "stand-in-2", "--name", "short"]);
    assert_eq!(names(&hub), ["named", "short"]);
    assert_eq!(hub.ran(&["monitor", "list"]), hub.ran(&["m", "l"]));

    let disconnected = |hub: &Hub| -> Vec<bool> {
        let relays = hub.relays();
        let relays = relays["relays"].as_array().unwrap().iter();
        relays
            .map(|relay| relay["disconnected"].as_bool().unwrap())
            .collect()
    };
    hub.ran(&["monitor", "disconnect", "named"]);
    hub.ran(&["m", "d", "short"]);
    assert_eq!(disconnected(&hub), [true, true]);
    hub.ran(&["monitor", "reconnect", "named"]);
    hub.ran(&["m", "r", "short"]);
    assert_eq!(disconnected(&hub), [false, false]);
    hub.ran(&["monitor", "forget", "named"]);
    hub.ran(&["m", "f", "short"]);
    assert_eq!(names(&hub), Vec::<String>::new());

    for unknown in [&["monitor", "bogus"][..], &["m", "x"], &["m", "P"]] {
        let output = hub.c2(unknown, "");
        assert_eq!(output.status.code(), Some(2), "{unknown:?}: {output:?}");
    }
    named.finish();
    short.finish();
}

#[test]
fn cmd_01_each_verb_works_by_name_and_by_shortcut_on_windows() {
    if !rerun_outside() {
        cmd_01_each_verb_works_by_name_and_by_shortcut();
    }
}
