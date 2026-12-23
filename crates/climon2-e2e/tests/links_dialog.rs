//! #512 (spec #488): the Monitor and Pair layers of DLG-01, DLG-02, the
//! dialog's parts of PAIR-01, PAIR-04 and PAIR-09, REV-05's "shown", and
//! LOSS-08's Reconnect and address edit. A packaged hub monitor opens its
//! links dialog with Ctrl+L and lists, pairs, names, edits, disconnects,
//! reconnects and forgets a packaged relay and link peer stand-ins.
//! Expectations come from the links dialog resolution of #474. Every wait
//! is for what the dialog shows or the store holds, and lasts under 15
//! seconds of real time, so the release archive runs these too.
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use climon2_link::{Advertisement, Session};
use climon2_test_term::{
    Mouse, MouseButton, Terminal,
    dialog::{LINKED_BUTTONS, LINKS, WAITING_BUTTONS, boxed},
    give_up,
    refusing::Refusing,
};
use serde_json::Value;
use std::{fs, io::Read};
use support::{
    Package, UNTIMED, kill_session,
    pair::{
        StillLinks, disconnect, fingerprint, framed_monitor, framed_monitor_in, framed_monitor_on,
        host_name, hub_monitor, kept, leave, links, links_file, lists, pair, pair_piped, rename,
        second_host_name,
    },
    proxy::Proxy,
    remote::RELAYED,
    stand_in::StandInRelay,
};

/// The host width DLG-01's table layout is written for: the dialog's
/// columns grow with the host.
const DIALOG_COLS: u16 = 160;

/// What the hub's local session runs: it has no time limit, so however
/// long a loaded machine takes over the test, the session is still live
/// when the test kills it. A `/bin/sleep 123` here could run out first,
/// and the kill then exited 125, no live session matching (#1745).
const LOCAL: &[&str] = &UNTIMED[0].argv;

/// The command the sessions drawer shows for [`LOCAL`].
const LOCAL_COMMAND: &str = UNTIMED[0].command;

/// The release every packaged program of this build names.
const RELEASE: &str = env!("CARGO_PKG_VERSION");

/// A session a stand-in advertises, running `command`.
fn advertised(last: u8, command: &str) -> Advertisement {
    let mut id = [0x5d; 16];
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

/// Changes the relay `hub` remembers at `index` as `change` says.
fn changed(hub: &Package, index: usize, change: impl FnOnce(&mut Value)) {
    let mut file = links_file(hub, "relays.json").unwrap();
    change(&mut file["relays"][index]);
    fs::write(links(hub).join("relays.json"), file.to_string()).unwrap();
}

/// The links dialog's lines on `screen`.
fn dialog(screen: &str) -> Option<Vec<String>> {
    boxed(screen, LINKS)
}

/// Waits until the box titled `title` holds a line starting with each of
/// `wanted`, and gives its lines on the screen that held them (#1170).
fn shows(monitor: &mut Terminal, title: &str, wanted: &[&str]) -> Vec<String> {
    let holding = |screen: &str| {
        boxed(screen, title).filter(|lines| {
            wanted
                .iter()
                .all(|text| lines.iter().any(|line| line.starts_with(text)))
        })
    };
    support::found(monitor, holding)
        .unwrap_or_else(|_| panic!("{wanted:?} never in {title:?}:\n{}", monitor.screen()))
}

/// Waits until the links dialog's table row for `name` reads `cells`,
/// each cell in order, padded as its column is.
fn row(monitor: &mut Terminal, cells: &[&str]) {
    let line = table_row(cells);
    shows(monitor, LINKS, &[&line]);
}

/// The table row whose cells are `cells`, padded as the dialog pads them.
fn table_row(cells: &[&str]) -> String {
    // Every state but `Linked` is a status label, padded one space each
    // side (#1473); the heading is not.
    let shown = |cells: &[&str]| -> Vec<String> {
        let state = |(at, cell): (usize, &&str)| match (at, *cell) {
            (1, state) if !["Linked", "STATE"].contains(&state) => format!(" {state} "),
            (_, cell) => cell.to_owned(),
        };
        cells.iter().enumerate().map(state).collect()
    };
    // STATE holds `Disconnected` and a space each side (#1473).
    let widths = [20, 14, 14, 21, 11];
    let padded: Vec<_> = shown(cells)
        .iter()
        .zip(widths)
        .map(|(cell, width)| format!("{cell:width$}"))
        .collect();
    padded.join("  ").trim_end().to_owned()
}

/// Opens the links dialog with Ctrl+L.
fn open(monitor: &mut Terminal) -> Vec<String> {
    monitor.send("\x1b\x1b[I\x0c").unwrap();
    shows(monitor, LINKS, &["[ P Pair ]"])
}

/// A bare Escape, which a modal takes once the next byte arrives: here a
/// focus report, which is never a key.
const ESCAPE: &str = "\x1b\x1b[I";

/// Closes the links dialog with Escape, and waits until it has gone.
fn close(monitor: &mut Terminal) {
    monitor.send(ESCAPE).unwrap();
    let gone = |screen: &str| !screen.contains("╭─ links ");
    if monitor.wait_for_screen(gone).is_err() {
        panic!("the dialog stayed:\n{}", monitor.screen());
    }
}

/// Types `text` into the open form, one key at a time.
fn types(monitor: &mut Terminal, text: &str) {
    monitor.send(text).unwrap();
}

/// The key fingerprint of the relay `hub` remembers at `index`.
fn relay_print(hub: &Package, index: usize) -> String {
    let relays = links_file(hub, "relays.json").unwrap();
    fingerprint(
        relays["relays"][index]["relay_public_key"]
            .as_str()
            .unwrap(),
    )
}

/// The names `hub` remembers, in order.
fn names(hub: &Package) -> Vec<String> {
    let relays = links_file(hub, "relays.json").unwrap();
    let relays = relays["relays"].as_array().unwrap().iter();
    relays
        .map(|relay| relay["name"].as_str().unwrap().to_owned())
        .collect()
}

/// DLG-01 (#474, items 1 to 5): Ctrl+L opens the dialog over a session;
/// with no relays it says how to get a PIN.
/// It lists each relay with its name, state, release, address and the day
/// it last linked, in each of the six states; the detail strip gives the
/// highlighted relay's fingerprint and pairing date, and why its link is
/// down and what happens next; the buttons are for what applies. The key
/// bindings screen lists its command (#853), and Escape closes the dialog, back to what it
/// covered.
#[test]
fn dlg_01_the_dialog_lists_every_relay_in_its_state() {
    let hub = Package::new();
    let local = kept(&hub, LOCAL);
    let mut monitor = framed_monitor_on(&hub, DIALOG_COLS, &[]);
    lists(&mut monitor, &[&[LOCAL_COMMAND]]);
    let empty = open(&mut monitor);
    assert_eq!(
        empty,
        [
            "A relay is a program on another machine that offers that machine's sessions to this",
            "monitor. Run c2 relay on the other machine and press p there to get a PIN.",
            &"─".repeat(90),
            "[ P Pair ] [ Esc Close ]",
        ]
    );
    close(&mut monitor);
    lists(&mut monitor, &[&[LOCAL_COMMAND]]);
    // The search brings the line into view.
    monitor.send(format!("{ESCAPE}\x02monitor links")).unwrap();
    let listed = |screen: &str| {
        let links = screen
            .lines()
            .find(|line| line.contains("│ Monitor links "));
        links.is_some_and(|line| line.contains(" Ctrl+L "))
    };
    monitor
        .wait_for_screen(listed)
        .unwrap_or_else(|_| panic!("{}", monitor.screen()));
    leave(monitor);

    let still = StillLinks::new(&hub);
    let mut yak = still.relay();
    pair(&hub, &mut yak);
    let held = StandInRelay::refusing_after(1, climon2_link::RelayClose::OnHold, || {
        Box::new(|_: &mut climon2_link::RelayEnd| climon2_link::Next::Wait)
    });
    paired(&hub, &held);
    let newer = StandInRelay::advertising(vec![advertised(2, "newer-cmd")]);
    paired(&hub, &newer);
    newer.refuse();
    let gone = StandInRelay::advertising(vec![advertised(3, "gone-cmd")]);
    paired(&hub, &gone);
    disconnect(&hub, 3, true);
    let forgot = StandInRelay::advertising(vec![advertised(4, "forgot-cmd")]);
    paired(&hub, &forgot);
    changed(&hub, 4, |relay| {
        relay["forgotten_by_relay"] = Value::from(true)
    });
    rename(&hub, &["yak", "held", "newer", "gone", "forgot"]);
    let address = |index: usize| {
        let relays = links_file(&hub, "relays.json").unwrap();
        relays["relays"][index]["address"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let addresses: Vec<_> = (0..5).map(address).collect();

    let mut monitor = framed_monitor_on(&hub, DIALOG_COLS, &still.monitor());
    lists(&mut monitor, &[&[LOCAL_COMMAND], &["yak", RELAYED]]);
    let today = |screen: &str| {
        dialog(screen).is_some_and(|lines| {
            lines
                .iter()
                .any(|line| line.starts_with("yak") && line.contains("Linked"))
        })
    };
    open(&mut monitor);
    // The lines come from the very screen the wait matched.
    let matched = std::cell::RefCell::new(Vec::new());
    let shown = |screen: &str| {
        let whole = today(screen);
        if whole {
            *matched.borrow_mut() = dialog(screen).unwrap();
        }
        whole
    };
    if monitor.wait_for_screen(shown).is_err() {
        panic!("{}", monitor.screen());
    }
    let lines = matched.into_inner();
    let last = |line: &str| line.rsplit(' ').next().unwrap().to_owned();
    let linked_on = last(&lines[1]);
    assert_eq!(linked_on.len(), 10, "a day: {linked_on}");
    row(
        &mut monitor,
        &["NAME", "STATE", "VERSION", "ADDRESS", "LAST LINKED"],
    );
    row(
        &mut monitor,
        &["yak", "Linked", RELEASE, &addresses[0], &linked_on],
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
    shows(&mut monitor, LINKS, &[&print(0), LINKED_BUTTONS]);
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
        shows(&mut monitor, LINKS, &[&print(index), why, keys]);
    }

    yak.kill();
    // LNK-08: the link's loss raises a notice toast naming the relay and
    // the label its rows now show.
    let toasted = |screen: &str| screen.contains(" yak  Link lost");
    if monitor.wait_for_screen(toasted).is_err() {
        panic!("no toast:\n{}", monitor.screen());
    }
    for _ in 0..4 {
        monitor.send("\x1b[A").unwrap();
    }
    row(
        &mut monitor,
        &["yak", "Link lost", RELEASE, &addresses[0], &linked_on],
    );
    shows(
        &mut monitor,
        LINKS,
        &[&print(0), "link lost; redialling, next attempt "],
    );
    // The dialog opened with the large drawer closed (KEY-04, #851), so
    // closing it goes back to the local session, and it opens over that.
    close(&mut monitor);
    let uncovered = |screen: &str| !support::drawer::any(screen);
    monitor.wait_for_screen(uncovered).unwrap();
    open(&mut monitor);
    row(
        &mut monitor,
        &["held", "On hold", "-", &addresses[1], &linked_on],
    );
    close(&mut monitor);
    let screen = monitor.screen();
    assert!(!support::drawer::any(&screen), "{screen}");

    leave(monitor);
    for stand_in in [held, newer, gone, forgot] {
        stand_in.finish();
    }
    yak.start_again();
    yak.stop();
    kill_session(&hub, &local);
    hub.assert_clean();
}

/// Clicks the left button on the backdrop, at the host's bottom left.
fn click_outside(monitor: &mut Terminal) {
    let left = MouseButton::Left;
    monitor.mouse(Mouse::Press(left), 25, 0).unwrap();
    monitor.mouse(Mouse::Release(left), 25, 0).unwrap();
}

/// LNK-05 and LNK-06 (Monitor, #1485): a click outside the dialog leaves an
/// open form as it is, what was typed included; outside the Forget
/// confirmation it is Cancel, back to the table, forgetting nothing; and
/// outside the table it closes the dialog.
#[test]
fn lnk_06_a_click_outside_closes_the_dialog_but_not_a_form() {
    let hub = Package::new();
    let pi = StandInRelay::advertising(vec![advertised(1, "pi-cmd")]);
    paired(&hub, &pi);
    rename(&hub, &["pi"]);
    let mut monitor = framed_monitor(&hub);
    lists(&mut monitor, &[&["pi", "pi-cmd"]]);
    open(&mut monitor);
    monitor.send("e").unwrap();
    shows(&mut monitor, LINKS, &["Edit the relay", "Name    [ pi"]);
    click_outside(&mut monitor);
    // What is typed after the click still goes to the form.
    types(&mut monitor, "lot");
    shows(&mut monitor, LINKS, &["Edit the relay", "Name    [ pilot"]);
    monitor.send(ESCAPE).unwrap();
    row(&mut monitor, &["pi", "Linked"]);

    monitor.send("\x1b[3~").unwrap();
    let title = " Forget the relay ";
    shows(&mut monitor, title, &["[ Cancel ] [ Forget ]"]);
    click_outside(&mut monitor);
    let cancelled = |screen: &str| !screen.contains("╭─ Forget the relay ");
    monitor.wait_for_screen(cancelled).unwrap();
    row(&mut monitor, &["pi", "Linked"]);
    assert_eq!(names(&hub), ["pi"], "forgets nothing");
    click_outside(&mut monitor);
    let gone = |screen: &str| !screen.contains("╭─ links ");
    monitor.wait_for_screen(gone).unwrap();
    leave(monitor);
}

/// The host's row and column where `text` starts on `screen`.
fn cell_of(screen: &str, text: &str) -> (usize, usize) {
    let mut lines = screen.lines().enumerate();
    let found = lines.find_map(|(row, line)| {
        let at = line.find(text)?;
        Some((row, line[..at].chars().count()))
    });
    found.unwrap_or_else(|| panic!("no {text:?}:\n{screen}"))
}

/// The Forget confirmation's title.
const FORGET: &str = " Forget the relay ";

/// Waits until `button` alone is focused in the box titled `title`: bold,
/// and reversed on this host, which reports no colours.
fn focused(monitor: &mut Terminal, title: &str, button: &str) {
    shows(monitor, title, &["[ "]);
    give_up::wait_for(&format!("{button:?} focused"), || {
        let screen = monitor.screen();
        let row = screen.lines().position(|line| line.contains(button))?;
        let cells = monitor.cells(row).into_iter();
        let look = cells.filter(|cell| cell.rendition.bold && cell.rendition.inverse);
        (look.map(|cell| cell.text).collect::<String>() == button).then_some(())
    });
}

/// Clicks the left button on the first cell of `text`.
fn click_on(monitor: &mut Terminal, text: &str) {
    let (row, column) = cell_of(&monitor.screen(), text);
    let left = MouseButton::Left;
    monitor.mouse(Mouse::Press(left), row, column).unwrap();
    monitor.mouse(Mouse::Release(left), row, column).unwrap();
}

/// Waits until the Forget confirmation has gone, back to `pi`'s row.
fn kept_relay(monitor: &mut Terminal, hub: &Package) {
    let gone = |screen: &str| !screen.contains("╭─ Forget the relay ");
    monitor.wait_for_screen(gone).unwrap();
    row(monitor, &["pi", "Linked"]);
    assert_eq!(names(hub), ["pi"]);
}

/// LNK-05 (Monitor, #1486): the Forget confirmation opens on Cancel; Tab,
/// Shift+Tab, Left and Right move the focus, whose button is bold on the
/// highlight; Space and Enter press the focused button. Cancel by Space,
/// by Enter or by a click and Escape with Forget focused leave the relay,
/// and a pasted space presses nothing; Space on Forget removes it.
#[test]
fn lnk_05_the_forget_confirmations_buttons_take_the_focus() {
    let hub = Package::new();
    let pi = StandInRelay::advertising(vec![advertised(1, "pi-cmd")]);
    paired(&hub, &pi);
    rename(&hub, &["pi"]);
    let mut monitor = framed_monitor(&hub);
    lists(&mut monitor, &[&["pi", "pi-cmd"]]);
    open(&mut monitor);
    row(&mut monitor, &["pi", "Linked"]);
    let (cancel, forget) = ("[ Cancel ]", "[ Forget ]");
    for press in [" ", "\r"] {
        monitor.send("\x1b[3~").unwrap();
        focused(&mut monitor, FORGET, cancel);
        for (key, button) in [
            ("\t", forget),
            ("\x1b[Z", cancel),
            ("\x1b[C", forget),
            ("\x1b[D", cancel),
        ] {
            monitor.send(key).unwrap();
            focused(&mut monitor, FORGET, button);
        }
        monitor.send(press).unwrap();
        kept_relay(&mut monitor, &hub);
    }
    monitor.send("\x1b[3~").unwrap();
    focused(&mut monitor, FORGET, cancel);
    click_on(&mut monitor, cancel);
    kept_relay(&mut monitor, &hub);
    monitor.send("\x1b[3~\t\x1b[200~ \x1b[201~").unwrap();
    focused(&mut monitor, FORGET, forget);
    monitor.send(ESCAPE).unwrap();
    kept_relay(&mut monitor, &hub);
    monitor.send("\x1b[3~\t").unwrap();
    focused(&mut monitor, FORGET, forget);
    monitor.send(" ").unwrap();
    shows(
        &mut monitor,
        LINKS,
        &["A relay is a program on another machine"],
    );
    assert!(names(&hub).is_empty());
    close(&mut monitor);
    leave(monitor);
    pi.finish();
    hub.assert_clean();
}

/// LNK-06 and LNK-04 (Monitor, #1486): a form ends in its buttons, with key
/// hints on too, after its fields in Tab's round; a click presses one:
/// Cancel leaves the relay as it was, and Save keeps the name typed.
/// Forget's button, clicked, forgets the relay.
#[test]
fn lnk_06_a_click_presses_a_forms_buttons() {
    let hub = Package::new();
    let pi = StandInRelay::advertising(vec![advertised(1, "pi-cmd")]);
    paired(&hub, &pi);
    rename(&hub, &["pi"]);
    let mut monitor = framed_monitor(&hub);
    lists(&mut monitor, &[&["pi", "pi-cmd"]]);
    open(&mut monitor);
    row(&mut monitor, &["pi", "Linked"]);
    let form = ["Edit the relay", "Name    [ pilot", "[ Cancel ] [ Save ]"];
    monitor.send("elot").unwrap();
    shows(&mut monitor, LINKS, &form);
    click_on(&mut monitor, "[ Cancel ]");
    row(&mut monitor, &["pi", "Linked"]);
    monitor.send("elot\t\t").unwrap();
    focused(&mut monitor, LINKS, "[ Cancel ]");
    monitor.send("\t").unwrap();
    focused(&mut monitor, LINKS, "[ Save ]");
    // Round to the name again.
    monitor.send("\t2").unwrap();
    shows(&mut monitor, LINKS, &["Name    [ pilot2"]);
    assert_eq!(names(&hub), ["pi"], "nothing is written yet");
    click_on(&mut monitor, "[ Save ]");
    row(&mut monitor, &["pilot2", "Linked"]);
    assert_eq!(names(&hub), ["pilot2"]);

    monitor.send("p").unwrap();
    let form = ["Pair with a relay", "[ Cancel ] [ Pair ]"];
    shows(&mut monitor, LINKS, &form);
    click_on(&mut monitor, "[ Pair ]");
    let refused = "type the address that reaches the relay";
    shows(&mut monitor, LINKS, &[refused]);
    click_on(&mut monitor, "[ Cancel ]");
    row(&mut monitor, &["pilot2", "Linked"]);
    monitor.send("\x1b[3~").unwrap();
    focused(&mut monitor, FORGET, "[ Cancel ]");
    click_on(&mut monitor, "[ Forget ]");
    shows(
        &mut monitor,
        LINKS,
        &["A relay is a program on another machine"],
    );
    assert!(names(&hub).is_empty());
    close(&mut monitor);
    leave(monitor);
    pi.finish();
    hub.assert_clean();
}

/// LNK-02, LNK-03 and LNK-06 (Monitor, #1487): Tab goes from the table to
/// the buttons, Left and Right between them, and the focused one is bold on
/// the highlight. Space, Enter or a click presses one, on the highlighted
/// relay: Disconnect and Reconnect act at once, Forget asks first, on
/// Cancel, and Close closes. The focus stays on its command as Down changes
/// the relay, and moves to Close when its button goes.
#[test]
fn lnk_03_the_dialogs_buttons_run_the_relay_commands() {
    let hub = Package::new();
    let relays: Vec<_> = [(1, "pi-cmd"), (2, "yak-cmd")]
        .map(|(id, command)| StandInRelay::advertising(vec![advertised(id, command)]))
        .into();
    for relay in &relays {
        paired(&hub, relay);
    }
    rename(&hub, &["pi", "yak"]);
    let mut monitor = framed_monitor(&hub);
    lists(&mut monitor, &[&["pi", "pi-cmd"], &["yak", "yak-cmd"]]);
    open(&mut monitor);
    row(&mut monitor, &["pi", "Linked"]);
    row(&mut monitor, &["yak", "Linked"]);
    for (key, button) in [
        ("\t", "[ P Pair ]"),
        ("\x1b[C", "[ E Edit ]"),
        ("\t", "[ D Disconnect ]"),
        ("\x1b[Z", "[ E Edit ]"),
        ("\x1b[D", "[ P Pair ]"),
        ("\x1b[D", "[ P Pair ]"),
    ] {
        monitor.send(key).unwrap();
        focused(&mut monitor, LINKS, button);
    }
    monitor.send(" ").unwrap();
    shows(&mut monitor, LINKS, &["Pair with a relay"]);
    monitor.send(ESCAPE).unwrap();
    focused(&mut monitor, LINKS, "[ P Pair ]");
    monitor.send("\x1b[C\x1b[C").unwrap();
    focused(&mut monitor, LINKS, "[ D Disconnect ]");
    monitor.send(" ").unwrap();
    row(&mut monitor, &["pi", "Disconnected"]);
    focused(&mut monitor, LINKS, "[ Esc Close ]");
    let offered = "[ P Pair ] [ E Edit ] [ R Reconnect ] [ Del";
    shows(&mut monitor, LINKS, &[offered]);
    click_on(&mut monitor, "[ R Reconnect ]");
    row(&mut monitor, &["pi", "Linked"]);
    shows(&mut monitor, LINKS, &[LINKED_BUTTONS]);

    // Forget keeps the focus as the relay changes, and asks of yak.
    monitor.send("\x1b[D\x1b[B").unwrap();
    let print = format!("Fingerprint {}", relay_print(&hub, 1));
    shows(&mut monitor, LINKS, &[&print]);
    monitor.send("\r").unwrap();
    shows(&mut monitor, FORGET, &["Forget yak?"]);
    focused(&mut monitor, FORGET, "[ Cancel ]");
    monitor.send("\r").unwrap();
    let cancelled = |screen: &str| !screen.contains("╭─ Forget the relay ");
    monitor.wait_for_screen(cancelled).unwrap();
    assert_eq!(names(&hub), ["pi", "yak"]);
    monitor.send("\x1b[C").unwrap();
    focused(&mut monitor, LINKS, "[ Esc Close ]");
    monitor.send("\r").unwrap();
    let gone = |screen: &str| !screen.contains("╭─ links ");
    monitor.wait_for_screen(gone).unwrap();
    open(&mut monitor);
    click_on(&mut monitor, "[ Esc Close ]");
    monitor.wait_for_screen(gone).unwrap();
    leave(monitor);
    for relay in relays {
        relay.finish();
    }
    hub.assert_clean();
}

/// Opens the palette, types `query` and waits until an entry shows each
/// of `entries`, a command's name and what is at the end of its row.
fn palette(monitor: &mut Terminal, query: &str, entries: &[(&str, &str)]) {
    monitor.send(format!("{ESCAPE}\x10{query}")).unwrap();
    let listed = |screen: &str| {
        let shown = |(name, right): &(&str, &str)| {
            // The palette's line is each side of an entry, and the last
            // cell inside it is the list's scroll bar's (#1497), no part
            // of the entry.
            let entry = |text: &str| {
                let mut cells = text.chars();
                cells.next_back();
                let text = cells.as_str().trim();
                text.starts_with(name) && text.ends_with(right)
            };
            screen.lines().any(|line| line.split('│').any(entry))
        };
        entries.iter().all(shown)
    };
    if monitor.wait_for_screen(listed).is_err() {
        panic!("{entries:?} never listed:\n{}", monitor.screen());
    }
}

/// LNK-03 and KEY-07 (Monitor, #1502): with the links dialog closed the
/// palette lists each relay command with its key in the dialog, none as
/// unavailable. Chosen there, Forget, Disconnect and Reconnect open the
/// dialog with the focus on their button: Down chooses the relay with the
/// focus kept, Forget asks first, on Cancel, and the focus moves to Close
/// when the button goes. Pair opens the dialog on its form. With no relay
/// remembered, Edit opens the dialog with the focus on Close.
#[test]
fn lnk_03_a_relay_command_chosen_in_the_palette_opens_the_dialog() {
    let hub = Package::new();
    let mut monitor = framed_monitor(&hub);
    palette(
        &mut monitor,
        "edit relay",
        &[("Edit relay", "E in the dialog")],
    );
    monitor.send("\r").unwrap();
    shows(&mut monitor, LINKS, &["[ P Pair ] [ Esc Close ]"]);
    focused(&mut monitor, LINKS, "[ Esc Close ]");
    leave(monitor);

    let relays: Vec<_> = [(1, "pi-cmd"), (2, "yak-cmd")]
        .map(|(id, command)| StandInRelay::advertising(vec![advertised(id, command)]))
        .into();
    for relay in &relays {
        paired(&hub, relay);
    }
    rename(&hub, &["pi", "yak"]);
    let mut monitor = framed_monitor(&hub);
    lists(&mut monitor, &[&["pi", "pi-cmd"], &["yak", "yak-cmd"]]);
    let listed = [
        ("Pair relay", "P in the dialog"),
        ("Edit relay", "E in the dialog"),
        ("Disconnect relay", "D in the dialog"),
        ("Reconnect relay", "R in the dialog"),
        ("Forget relay", "Delete in the dialog"),
    ];
    palette(&mut monitor, " relay", &listed);
    assert!(!monitor.screen().contains("Open the links dialog first"));

    monitor.send(ESCAPE).unwrap();
    palette(&mut monitor, "forget relay", &listed[4..]);
    monitor.send("\r").unwrap();
    row(&mut monitor, &["pi", "Linked"]);
    focused(&mut monitor, LINKS, "[ Del Forget ]");
    monitor.send("\x1b[B").unwrap();
    let print = format!("Fingerprint {}", relay_print(&hub, 1));
    shows(&mut monitor, LINKS, &[&print]);
    focused(&mut monitor, LINKS, "[ Del Forget ]");
    monitor.send("\r").unwrap();
    shows(&mut monitor, FORGET, &["Forget yak?"]);
    focused(&mut monitor, FORGET, "[ Cancel ]");
    monitor.send("\r").unwrap();
    let cancelled = |screen: &str| !screen.contains("╭─ Forget the relay ");
    monitor.wait_for_screen(cancelled).unwrap();
    assert_eq!(names(&hub), ["pi", "yak"]);
    close(&mut monitor);

    // The dialog still highlights yak.
    palette(&mut monitor, "disconnect relay", &listed[2..3]);
    monitor.send("\r").unwrap();
    shows(&mut monitor, LINKS, &[&print]);
    focused(&mut monitor, LINKS, "[ D Disconnect ]");
    monitor.send(" ").unwrap();
    row(&mut monitor, &["yak", "Disconnected"]);
    focused(&mut monitor, LINKS, "[ Esc Close ]");
    close(&mut monitor);
    palette(&mut monitor, "reconnect relay", &listed[3..4]);
    monitor.send("\r").unwrap();
    focused(&mut monitor, LINKS, "[ R Reconnect ]");
    monitor.send("\x1b[A").unwrap();
    focused(&mut monitor, LINKS, "[ Esc Close ]");
    monitor.send("\x1b[B\x1b[D\x1b[D").unwrap();
    focused(&mut monitor, LINKS, "[ R Reconnect ]");
    monitor.send("\r").unwrap();
    row(&mut monitor, &["yak", "Linked"]);
    close(&mut monitor);

    palette(&mut monitor, "pair relay", &listed[..1]);
    monitor.send("\r").unwrap();
    shows(&mut monitor, LINKS, &["Pair with a relay", "Address ["]);
    monitor.send(ESCAPE).unwrap();
    shows(&mut monitor, LINKS, &[LINKED_BUTTONS]);
    leave(monitor);
    for relay in relays {
        relay.finish();
    }
    hub.assert_clean();
}

/// LNK-02 and LNK-03 (Monitor, #1487): with key hints off the buttons show
/// without their keys. On a narrow host the row drops the keys, then whole
/// buttons from its end, but never the focused one. The relay commands' keys
/// work all the same, a dropped button's too.
#[test]
fn lnk_03_a_relay_commands_key_works_without_its_button() {
    let hub = Package::new();
    let pi = StandInRelay::advertising(vec![advertised(1, "pi-cmd")]);
    paired(&hub, &pi);
    rename(&hub, &["pi"]);
    let shown = |monitor: &mut Terminal, wanted: &str| {
        let holds = |screen: &str| screen.contains(wanted);
        if monitor.wait_for_screen(holds).is_err() {
            panic!("{wanted:?} never shown:\n{}", monitor.screen());
        }
    };
    let mut monitor = hub_monitor(&hub);
    lists(&mut monitor, &[&["pi", "pi-cmd"]]);
    monitor.send(format!("{ESCAPE}\x0c")).unwrap();
    let plain = "[ Pair ] [ Edit ] [ Disconnect ] [ Forget ] [ Close ]";
    shown(&mut monitor, plain);
    monitor.send("e").unwrap();
    shown(&mut monitor, "Edit the relay");
    leave(monitor);

    let mut monitor = framed_monitor_on(&hub, 40, &[]);
    monitor.send(format!("{ESCAPE}\x0c")).unwrap();
    // The dialog has 36 cells inside.
    let row = |monitor: &mut Terminal, wanted: &str| {
        shows(monitor, LINKS, &["Fingerprint ", wanted]);
        assert!(!monitor.screen().contains("Forget"), "dropped");
    };
    row(&mut monitor, "[ Pair ] [ Edit ] [ Disconnect ]");
    monitor.send("\x1b[Z").unwrap();
    row(&mut monitor, "[ Pair ] [ Edit ] [ Close ]");
    focused(&mut monitor, LINKS, "[ Close ]");
    monitor.send("\x1b[3~").unwrap();
    focused(&mut monitor, FORGET, "[ Cancel ]");
    leave(monitor);
    pi.finish();
    hub.assert_clean();
}

/// LNK-02 and LNK-04 (Monitor, #1489): with no relays the dialog says what
/// a relay is over its Pair and Close buttons, and Pair's form shows what
/// each empty field takes, until a character is typed there and again once
/// it is deleted; with key hints off too.
#[test]
fn lnk_04_the_pair_form_shows_its_placeholders() {
    let hub = Package::new();
    for (hints, buttons) in [
        (true, "[ P Pair ] [ Esc Close ]"),
        (false, "[ Pair ] [ Close ]"),
    ] {
        let mut monitor = if hints {
            framed_monitor(&hub)
        } else {
            hub_monitor(&hub)
        };
        // Without chrome the dialog has no line, so its text is found
        // anywhere on the screen.
        let shown = |monitor: &mut Terminal, wanted: &[&str]| {
            let holds = |screen: &str| wanted.iter().all(|text| screen.contains(text));
            if monitor.wait_for_screen(holds).is_err() {
                panic!("{wanted:?} never shown:\n{}", monitor.screen());
            }
        };
        monitor.send(format!("{ESCAPE}\x0c")).unwrap();
        shown(&mut monitor, &["A relay is a program on another", buttons]);
        monitor.send("p").unwrap();
        let (address, pin) = ("Address [  host:port ", "PIN     [  8 digits ");
        shown(&mut monitor, &[address, pin]);
        types(&mut monitor, "h");
        shown(&mut monitor, &["Address [ h  ", pin]);
        types(&mut monitor, "\t1");
        shown(&mut monitor, &["Address [ h  ", "PIN     [ •  "]);
        types(&mut monitor, "\x7f");
        shown(&mut monitor, &["Address [ h  ", pin]);
        leave(monitor);
    }
    hub.assert_clean();
}

/// LNK-06 (Monitor, #1488): each wheel notch over the dialog moves the
/// highlight one relay, stopping at the ends, and the detail strip and the
/// commands follow it; over an open form, over the Forget confirmation and
/// outside the dialog the wheel does nothing. It asks nothing of a relay.
#[test]
fn lnk_06_the_wheel_moves_the_highlight_on_the_table_alone() {
    let hub = Package::new();
    let relays: Vec<_> = [(1, "pi-cmd"), (2, "yak-cmd")]
        .map(|(id, command)| StandInRelay::advertising(vec![advertised(id, command)]))
        .into();
    for relay in &relays {
        paired(&hub, relay);
    }
    rename(&hub, &["pi", "yak"]);
    let mut monitor = framed_monitor(&hub);
    lists(&mut monitor, &[&["pi", "pi-cmd"], &["yak", "yak-cmd"]]);
    let prints = [0, 1].map(|index| format!("Fingerprint {}", relay_print(&hub, index)));
    let turn = |monitor: &mut Terminal, notch: Mouse, (row, column): (usize, usize)| {
        monitor.mouse(notch, row, column).unwrap();
    };
    open(&mut monitor);
    shows(&mut monitor, LINKS, &[&prints[0]]);
    let over = cell_of(&monitor.screen(), &prints[0]);
    turn(&mut monitor, Mouse::WheelUp, over);
    turn(&mut monitor, Mouse::WheelDown, over);
    shows(&mut monitor, LINKS, &[&prints[1], LINKED_BUTTONS]);
    turn(&mut monitor, Mouse::WheelDown, over);
    turn(&mut monitor, Mouse::WheelUp, (25, 0));

    // Edit opens on yak: nothing since moved the highlight off it.
    monitor.send("e").unwrap();
    shows(&mut monitor, LINKS, &["Edit the relay", "Name    [ yak"]);
    let form = cell_of(&monitor.screen(), "Name    [ yak");
    turn(&mut monitor, Mouse::WheelUp, form);
    monitor.send(ESCAPE).unwrap();
    shows(&mut monitor, LINKS, &[&prints[1]]);
    monitor.send("\x1b[3~").unwrap();
    let title = " Forget the relay ";
    shows(&mut monitor, title, &["[ Cancel ] [ Forget ]"]);
    let asking = cell_of(&monitor.screen(), "[ Cancel ]");
    turn(&mut monitor, Mouse::WheelUp, asking);
    monitor.send(ESCAPE).unwrap();
    let cancelled = |screen: &str| !screen.contains("╭─ Forget the relay ");
    monitor.wait_for_screen(cancelled).unwrap();
    shows(&mut monitor, LINKS, &[&prints[1]]);
    turn(&mut monitor, Mouse::WheelUp, over);
    shows(&mut monitor, LINKS, &[&prints[0]]);
    row(&mut monitor, &["pi", "Linked"]);
    row(&mut monitor, &["yak", "Linked"]);
    assert_eq!(names(&hub), ["pi", "yak"]);
    close(&mut monitor);
    leave(monitor);
}

/// DLG-02 (#474, items 9, 11 and 13): one form edits a relay's name and
/// address with no PIN, refusing a name another relay has; the machine
/// column and the store take the new name. Forget asks first, Cancel
/// focused, saying what it does; confirmed, the relay leaves the dialog,
/// its sessions the list, and its record the store.
#[test]
fn dlg_02_one_form_edits_a_relay_and_forget_asks_first() {
    let hub = Package::new();
    let still = StillLinks::new(&hub);
    let mut yak = still.relay();
    pair(&hub, &mut yak);
    let pi = StandInRelay::advertising(vec![advertised(1, "pi-cmd")]);
    paired(&hub, &pi);
    rename(&hub, &["yak", "pi"]);
    let address = yak.listen().to_string();
    let mut monitor = framed_monitor_in(&hub, serde_json::json!({}), &still.monitor());
    lists(&mut monitor, &[&["yak", RELAYED], &["pi", "pi-cmd"]]);
    open(&mut monitor);

    monitor.send("e").unwrap();
    shows(
        &mut monitor,
        LINKS,
        &[
            "Edit the relay",
            "Name    [ yak",
            &format!("Address [ {address}"),
        ],
    );
    types(&mut monitor, "\x7f\x7f\x7fpi\r");
    shows(
        &mut monitor,
        LINKS,
        &[
            "Edit the relay",
            "another relay is already named pi",
            "[ Cancel ] [ Save ]",
        ],
    );
    assert_eq!(names(&hub), ["yak", "pi"], "nothing is written");
    types(&mut monitor, "\x7f\x7fLocal\r");
    shows(
        &mut monitor,
        LINKS,
        &[
            "Edit the relay",
            "a relay cannot be named local: that name is this machine's",
        ],
    );
    assert_eq!(names(&hub), ["yak", "pi"], "nothing is written");
    types(&mut monitor, "\x7f\x7f\x7f\x7f\x7fbox\r");
    row(&mut monitor, &["box", "Linked"]);
    assert!(!monitor.screen().contains("Edit the relay"));
    assert_eq!(names(&hub), ["box", "pi"]);
    close(&mut monitor);
    lists(&mut monitor, &[&["box", RELAYED], &["pi", "pi-cmd"]]);

    open(&mut monitor);
    monitor.send("\x1b[3~").unwrap();
    // Waits for its last line too: a frame paints its rows top down.
    let asked = shows(
        &mut monitor,
        " Forget the relay ",
        &["Forget box?", "[ Cancel ] [ Forget ]"],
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
    monitor.wait_for_screen(cancelled).unwrap();
    assert_eq!(names(&hub), ["box", "pi"], "Cancel forgets nothing");
    monitor.send("\x1b[3~").unwrap();
    shows(&mut monitor, " Forget the relay ", &["Forget box?"]);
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

    leave(monitor);
    pi.finish();
    yak.stop();
    hub.assert_clean();
}

/// PAIR-01, PAIR-04 and PAIR-09 from the links dialog (#474, items 6 to
/// 10): the form names each of the three failures, an unreachable
/// address, a relay with no invitation open and a wrong PIN, and is tried
/// again from. A pairing with a PIN typed with spaces then asks for a name
/// beside the relay's suggested one and its fingerprint; the suggested
/// name, which another relay has, is refused and another asked for. The
/// PIN never reaches the hub monitor's terminal. Once the relay forgets
/// this hub monitor, the dialog says Pair again and asks only for a PIN.
#[test]
fn pair_09_the_dialog_pairs_names_and_pairs_again() {
    use climon2_test_term::{AnsiColor, Color};
    let hub = Package::new();
    let taken = StandInRelay::advertising(vec![advertised(1, "taken-cmd")]);
    paired(&hub, &taken);
    let host = host_name();
    rename(&hub, &[&host]);
    let still = StillLinks::new(&hub);
    let mut relay = still.relay();
    let address = relay.listen().to_string();
    // Held to the end: a port let go can become a parallel test's (#1178).
    let nothing = Refusing::bind();
    let unreachable = nothing.address().to_string();
    let mut monitor = framed_monitor_in(&hub, serde_json::json!({}), &still.monitor());
    open(&mut monitor);
    let failures = [
        (
            unreachable.as_str(),
            "12345678",
            format!("cannot reach the relay at {unreachable}: "),
        ),
        (
            address.as_str(),
            "12345678",
            format!("the relay at {address} has no link invitation open"),
        ),
    ];
    for (typed, pin, said) in &failures {
        monitor.send("p").unwrap();
        shows(
            &mut monitor,
            LINKS,
            &["Pair with a relay", "Address", "PIN"],
        );
        types(&mut monitor, &format!("{typed}\t{pin}\r"));
        shows(&mut monitor, LINKS, &["Pair with a relay", said]);
        monitor.send(ESCAPE).unwrap();
        shows(&mut monitor, LINKS, &["[ P Pair ]"]);
    }
    let pin = relay.mint();
    let digits: String = pin.chars().filter(char::is_ascii_digit).collect();
    let wrong = format!("{}{}", &digits[..7], (digits.as_bytes()[7] - b'0' + 1) % 10);
    monitor.send("p").unwrap();
    types(&mut monitor, &format!("{address}\t{wrong}\r"));
    let failed = format!("pairing with the relay at {address} failed: wrong PIN or interference");
    shows(&mut monitor, LINKS, &["Pair with a relay", &failed]);
    // Tried again from the same form.
    types(&mut monitor, &"\x7f".repeat(8));
    types(
        &mut monitor,
        &format!("{} {}\r", &digits[..4], &digits[4..]),
    );
    let suggests = format!("Paired. Suggested name: {host}.");
    shows(&mut monitor, LINKS, &["Name the relay", &suggests]);
    let print = relay_print(&hub, 1);
    let print_line = format!("Its key fingerprint is {print}:");
    let name_row = format!("Name    [ {host}");
    // Waits for the whole form: its message can be painted before its field.
    let named = shows(
        &mut monitor,
        LINKS,
        &["Name the relay", &suggests, &print_line, &name_row],
    );
    assert!(named.contains(&print_line), "{named:?}");
    let held = named.iter().any(|line| line.starts_with(&name_row));
    assert!(held, "{named:?}");
    assert_eq!(names(&hub), [host.clone(), second_host_name()]);
    monitor.send("\r").unwrap();
    let refused = format!("another relay is already named {host}");
    shows(&mut monitor, LINKS, &["Name the relay", &refused]);
    types(&mut monitor, &"\x7f".repeat(host.chars().count()));
    types(&mut monitor, "yak\r");
    row(&mut monitor, &["yak", "Linked", RELEASE, &address]);
    assert_eq!(names(&hub), [host.clone(), "yak".to_owned()]);
    let received = String::from_utf8_lossy(&monitor.received()).into_owned();
    assert_eq!(
        climon2_test_term::shown::pin(&received, &pin, &digits),
        None
    );

    let own = links_file(&hub, "relays.json").unwrap();
    let own = fingerprint(own["relays"][1]["public_key"].as_str().unwrap());
    relay.forget(&own[..9]);
    // LNK-08 (#1492): the mark's toast says so after the relay's chip, its
    // border in that label's colour.
    give_up::wait_for("the Pair again toast in its label's colour", || {
        let screen = monitor.screen();
        let found = screen.lines().enumerate().find_map(|(row, line)| {
            let at = line.find("│  yak  Pair again │")?;
            Some((row, line[..at].chars().count()))
        });
        let (row, left) = found?;
        let side = monitor.cells(row)[left].foreground;
        (side == Color::Ansi(AnsiColor::White)).then_some(())
    });
    row(&mut monitor, &["yak", "Pair again", RELEASE, &address]);
    monitor.send("\x1b[B").unwrap();
    shows(&mut monitor, LINKS, &["[ P Pair again ] [ E Edit ]"]);
    monitor.send("p").unwrap();
    let again = format!("Pair again with yak at {address}");
    shows(
        &mut monitor,
        LINKS,
        &["Pair again", &again, "PIN", "[ Cancel ] [ Pair ]"],
    );
    let pin = relay.mint();
    types(&mut monitor, &format!("{pin}\r"));
    let print = relay_print(&hub, 1);
    shows(
        &mut monitor,
        LINKS,
        &[&format!("paired with yak (key fingerprint {print})")],
    );
    row(&mut monitor, &["yak", "Linked", RELEASE, &address]);
    assert_eq!(names(&hub), [host, "yak".to_owned()]);

    leave(monitor);
    taken.finish();
    relay.stop();
    hub.assert_clean();
}

/// LOSS-08 at the Monitor and Pair layers (#477, item 11): with a minute's
/// backoff, a relay waiting to be dialled again links at once when its
/// address is edited to one that reaches it, and again when Reconnect is
/// pressed after it comes back. A starting monitor dials every relay it
/// was not told to disconnect at once, and a refusing one only once in
/// the minute after. In a test build the links' clocks stand still
/// ([`StillLinks`]), so that minute never runs out however long a loaded
/// machine takes over the scenario (#1746).
#[test]
fn loss_08_an_address_edit_and_reconnect_dial_at_once() {
    let hub = Package::new();
    let clocks = StillLinks::new(&hub);
    let mut relay = clocks.relay();
    let proxy = Proxy::faithful(relay.listen());
    let pin = relay.mint();
    let output = pair_piped(&hub, &proxy.address().to_string(), &format!("{pin}\n"), &[]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let held = StandInRelay::refusing_after(1, climon2_link::RelayClose::OnHold, || {
        Box::new(|_: &mut climon2_link::RelayEnd| climon2_link::Next::Wait)
    });
    paired(&hub, &held);
    rename(&hub, &["yak", "held"]);
    let slow = serde_json::json!({"limits": {"retry":
        {"initial_ms": 60000, "cap_ms": 60000, "jitter_percent": 0}}});
    let mut monitor = framed_monitor_in(&hub, slow, &clocks.monitor());
    open(&mut monitor);
    let proxied = proxy.address().to_string();
    row(&mut monitor, &["yak", "Linked", RELEASE, &proxied]);
    row(&mut monitor, &["held", "On hold"]);
    // Its pairing's first link, then the starting monitor's dial.
    let reached = climon2_test_term::give_up::poll_for(|| (held.dials() >= 2).then_some(()));
    assert!(reached.is_some(), "{}", held.dials());

    // The proxy takes no more dials, and the relay's link is lost; the
    // relay comes back where the proxy never reaches.
    drop(proxy);
    relay.kill();
    row(&mut monitor, &["yak", "Link lost", RELEASE, &proxied]);
    relay.start_again();
    shows(
        &mut monitor,
        LINKS,
        &["link lost; redialling, next attempt in "],
    );
    monitor.send("e\t").unwrap();
    shows(
        &mut monitor,
        LINKS,
        &["Edit the relay", &format!("Address [ {proxied}")],
    );
    types(&mut monitor, &"\x7f".repeat(proxied.len()));
    let address = relay.listen().to_string();
    types(&mut monitor, &format!("{address}\r"));
    row(&mut monitor, &["yak", "Linked", RELEASE, &address]);

    relay.kill();
    row(&mut monitor, &["yak", "Link lost", RELEASE, &address]);
    relay.start_again();
    monitor.send("r").unwrap();
    row(&mut monitor, &["yak", "Linked", RELEASE, &address]);
    assert_eq!(held.dials(), 2, "the refusing relay waits its minute");

    leave(monitor);
    held.finish();
    relay.stop();
    hub.assert_clean();
}

/// REV-05 at the Monitor and Pair layers (V14): stand-ins that state an
/// older, a newer and a malformed release in their Hello link alike, and
/// the dialog shows each release as it was stated, as inert text.
#[test]
fn rev_05_each_relays_release_is_shown_as_it_was_stated() {
    let hub = Package::new();
    let releases = ["0.0.1", "99.0.0", "v\x1b[31m!"];
    let relays: Vec<_> = releases
        .iter()
        .zip(1..)
        .map(|(release, last)| {
            let relay = StandInRelay::advertising_as(release, vec![advertised(last, "cmd")]);
            paired(&hub, &relay);
            relay
        })
        .collect();
    rename(&hub, &["older", "newer", "malformed"]);
    let still = StillLinks::new(&hub);
    let mut monitor = framed_monitor_in(&hub, serde_json::json!({}), &still.monitor());
    open(&mut monitor);
    for (name, shown) in [
        ("older", "0.0.1"),
        ("newer", "99.0.0"),
        ("malformed", "v[31m!"),
    ] {
        row(&mut monitor, &[name, "Linked", shown]);
    }
    leave(monitor);
    for relay in relays {
        relay.finish();
    }
    hub.assert_clean();
}

/// Owner decision on #512 (2026-11-29; SEL-05, SEL-06): after a Reconnect,
/// while its dial is under way, a relay's rows say `Dialling` and the
/// strip over them `○ <relay>: dialling`, where they said Disconnected;
/// once the dial fails they say `Link lost`. The relay's new address
/// takes the connection and never answers, so the dial lasts its opening's
/// 10 seconds, which in a test build pass on the links' still clock
/// ([`StillLinks`]).
#[test]
fn a_reconnected_relays_rows_say_dialling_until_the_dial_ends() {
    let hub = Package::new();
    let relay = StandInRelay::advertising(vec![advertised(1, "slow-cmd")]);
    paired(&hub, &relay);
    rename(&hub, &["slow"]);
    let silent = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = silent.local_addr().unwrap().to_string();
    let still = StillLinks::new(&hub);
    let mut monitor = framed_monitor_in(&hub, serde_json::json!({}), &still.monitor());
    lists(&mut monitor, &[&["slow", "slow-cmd"]]);
    open(&mut monitor);
    monitor.send("d").unwrap();
    row(&mut monitor, &["slow", "Disconnected"]);
    monitor.send("e\t").unwrap();
    let old = relay.address().to_string();
    shows(
        &mut monitor,
        LINKS,
        &["Edit the relay", &format!("Address [ {old}")],
    );
    types(&mut monitor, &"\x7f".repeat(old.len()));
    types(&mut monitor, &format!("{address}\r"));
    row(
        &mut monitor,
        &["slow", "Disconnected", "0.0.0-stand-in", &address],
    );
    close(&mut monitor);
    lists(&mut monitor, &[&["Disconnected", "slow", "slow-cmd"]]);
    // A search highlights the row, so that the strip speaks of it.
    monitor.send("slow-cmd").unwrap();
    let explained = |screen: &str| {
        support::pair::strip(screen).is_some_and(|strip| strip.starts_with("○ slow: disconnected"))
    };
    if monitor.wait_for_screen(explained).is_err() {
        panic!("{}", monitor.screen());
    }

    open(&mut monitor);
    monitor.send("r").unwrap();
    row(
        &mut monitor,
        &["slow", "Dialling", "0.0.0-stand-in", &address],
    );
    close(&mut monitor);
    lists(&mut monitor, &[&["Dialling", "slow", "slow-cmd"]]);
    let dialling =
        |screen: &str| support::pair::strip(screen).as_deref() == Some("○ slow: dialling");
    if monitor.wait_for_screen(dialling).is_err() {
        panic!("{}", monitor.screen());
    }
    // The wait for an answer runs from the opening's first bytes: once
    // they have come, it ends 10 seconds on.
    silent.set_nonblocking(true).unwrap();
    let accepted = || silent.accept().ok().map(|(stream, _)| stream);
    let mut dialled = give_up::wait_for("the reconnect's dial", accepted);
    dialled.set_nonblocking(false).unwrap();
    give_up::limit_tcp_reads(&dialled);
    dialled.read_exact(&mut [0; 26]).unwrap();
    if let Some(clock) = still.monitor_clock() {
        clock.set(10_000);
    }
    lists(&mut monitor, &[&["Link lost", "slow", "slow-cmd"]]);

    leave(monitor);
    drop((dialled, silent));
    relay.finish();
    hub.assert_clean();
}
