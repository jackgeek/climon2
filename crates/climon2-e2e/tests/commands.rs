//! #513, #709 (spec #488, spec #705): the Pair layer of CMD-01, CMD-03,
//! CMD-04, DLG-03, STO-05, STO-06, the hub monitor's side of STO-07, the
//! command parts of PAIR-09, and LOSS-08's address edit by command.
//! Packaged hub monitors link to packaged relays over loopback, with real
//! session daemons behind them. Every change is made by `c2 monitor` and
//! its shortcut `c2 m`, or, in STO-05, from a monitor's links dialog.
//! Expectations come from the command surface resolution (#478, items 6-23),
//! the storage resolution (#407, items 7 and 13-15), the links dialog
//! resolution (#474, items 9 and 15) and the keepalive resolution (#477,
//! item 11).
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use climon2_test_term::{
    Terminal,
    dialog::{LINKED_BUTTONS, LINKS, boxed},
    give_up,
};
use serde_json::{Value, json};
use std::{fs, net::TcpListener, os::unix::fs::PermissionsExt, path::Path, process::Output};
use support::{
    Package, kill_session,
    pair::{
        RelayHome, chip, framed_monitor, framed_monitor_with, host_name, kept, leave,
        links as links_folder, links_file, lists, pair, pair_piped, piped, says, second_host_name,
        strip, times,
    },
    scripted,
};

/// The kept session every relay home starts with.
const RELAYED: &str = "/bin/bash -c until";

/// How the row of this machine's own session starts: its command, which no
/// relay's session shares. Its machine cell is blank (#1474).
const LOCAL: &str = "/bin/bash -c until false";
const LINKED: &str = " p Pair  c Cut the link  f Forget  s Stop";
/// What a hub monitor's strip said while another monitor held the links,
/// before no monitor held them (spec #705, M7).
const ELSEWHERE: &str = "another monitor holds this home's links";
/// The release every packaged program of this build names.
const RELEASE: &str = env!("CARGO_PKG_VERSION");
/// A bare Escape, which a modal takes once the next byte arrives: here a
/// focus report, which is never a key.
const ESCAPE: &str = "\x1b\x1b[I";

/// `c2 <args>` in `hub`'s home.
fn c2(hub: &Package, args: &[&str]) -> Output {
    scripted(hub, "c2", args)
}

/// Asserts that `output` succeeded and printed nothing (CM18).
fn silent(output: &Output) {
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert!(
        output.stdout.is_empty() && output.stderr.is_empty(),
        "{output:?}"
    );
}

/// Asserts that `output` failed with 125 and said `said` on stderr.
fn refused(output: &Output, said: &str) {
    assert_eq!(output.status.code(), Some(125), "{output:?}");
    assert!(output.stdout.is_empty(), "{output:?}");
    assert_eq!(String::from_utf8_lossy(&output.stderr), said);
}

/// The records `hub` keeps in `relays.json`.
fn records(hub: &Package) -> Vec<Value> {
    let relays = links_file(hub, "relays.json").expect("relays.json");
    relays["relays"].as_array().unwrap().clone()
}

/// `c2 monitor list --json` in `hub`'s home, parsed.
fn listed(hub: &Package) -> Vec<Value> {
    let output = c2(hub, &["monitor", "list", "--json"]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let parsed: Value = serde_json::from_slice(&output.stdout).unwrap();
    parsed.as_array().unwrap().clone()
}

/// Waits until `c2 m l --json` lists the first relay in state `state`, and
/// gives that relay as listed.
fn listed_as(hub: &Package, state: Value) -> Value {
    climon2_test_term::give_up::until(|gave_up| {
        let first = listed(hub).remove(0);
        if first["state"] == state {
            return Some(first);
        }
        assert!(!gave_up, "listed as {first}, not {state}");
        None
    })
}

/// How many links the relay has logged coming up. Its event line
/// `linked to ` counts no link here: it is written only for a hub home's
/// first linked monitor, and a second monitor's link is written as
/// `<name> linked from ...`.
fn links(relay: &RelayHome) -> usize {
    times(&relay.package, "relay", "relay link up")
}

/// Waits until `monitor`'s box titled `title` holds a line starting with
/// each of `wanted`.
fn in_box(monitor: &mut Terminal, title: &str, wanted: &[&str]) {
    let holds = |screen: &str| {
        boxed(screen, title).is_some_and(|lines| {
            wanted
                .iter()
                .all(|text| lines.iter().any(|line| line.starts_with(text)))
        })
    };
    if monitor.wait_for_screen(holds).is_err() {
        panic!("{wanted:?} never in {title:?}:\n{}", monitor.screen());
    }
}

/// Opens `monitor`'s links dialog with Ctrl+L.
fn open(monitor: &mut Terminal) {
    monitor.send("\x1b\x1b[I\x0c").unwrap();
    in_box(monitor, LINKS, &["[ P Pair ]"]);
}

/// Waits until `monitor` shows no box titled `title`, or for a form's
/// title, no form so headed.
fn closed(monitor: &mut Terminal, title: &str) {
    let top = match title {
        LINKS | " Forget the relay " => format!("╭─{title}"),
        form => form.trim().to_owned(),
    };
    let gone = |screen: &str| !screen.contains(&top);
    if monitor.wait_for_screen(gone).is_err() {
        panic!("{title:?} stayed:\n{}", monitor.screen());
    }
}

/// Closes `monitor`'s box titled `title` with Escape, and waits until it
/// has gone.
fn close(monitor: &mut Terminal, title: &str) {
    monitor.send(ESCAPE).unwrap();
    closed(monitor, title);
}

/// The table row whose cells are `cells`, padded as the dialog pads them,
/// and one too long for its column cut with `…` as the dialog cuts it
/// (LNK-02): a host name may be longer than the NAME column (#1038).
fn table_row(cells: &[&str]) -> String {
    // Every state but `Linked` is a status label, padded one space each
    // side (#1473).
    let shown = |cells: &[&str]| -> Vec<String> {
        let state = |(at, cell): (usize, &&str)| match (at, *cell) {
            (1, state) if state != "Linked" => format!(" {state} "),
            (_, cell) => cell.to_owned(),
        };
        cells.iter().enumerate().map(state).collect()
    };
    // STATE holds `Disconnected` and a space each side (#1473).
    let widths = [20, 14, 14, 21, 11];
    let cut = |cell: &str, width: usize| -> String {
        if cell.chars().count() > width {
            cell.chars().take(width - 1).chain(['…']).collect()
        } else {
            cell.to_owned()
        }
    };
    let padded: Vec<_> = shown(cells)
        .iter()
        .zip(widths)
        .map(|(cell, width)| format!("{:width$}", cut(cell, width)))
        .collect();
    padded.join("  ").trim_end().to_owned()
}

/// Waits until `monitor`'s links dialog lists a relay whose row reads
/// `cells`, with the buttons starting with `offered`.
fn row(monitor: &mut Terminal, cells: &[&str], offered: &str) {
    in_box(monitor, LINKS, &[&table_row(cells), offered]);
}

/// Waits until `monitor`'s links dialog says no relay is remembered.
fn none_listed(monitor: &mut Terminal) {
    in_box(monitor, LINKS, &["A relay is a program on another machine"]);
}

/// Waits until `monitor`'s status strip is `said`.
fn strip_says(monitor: &mut Terminal, said: &str) {
    let told = |screen: &str| strip(screen).as_deref() == Some(said);
    if monitor.wait_for_screen(told).is_err() {
        panic!("the strip: {:?}", strip(&monitor.screen()));
    }
}

/// Asserts that `hub`'s home holds neither the retired links lock nor the
/// retired status file (spec #705, M7).
fn no_retired_files(hub: &Package) {
    for retired in ["monitor.lock", "links-status.json"] {
        assert!(
            !links_folder(hub).join(retired).exists(),
            "{retired} was made"
        );
    }
}

/// A local session in `hub`'s home, which the sessions drawer lists with a
/// blank machine cell while the home remembers a relay, and with no machine
/// column while it remembers none. It runs until the test kills it at its
/// end. Its row is labelled by its command, which starts as [`LOCAL`] says.
fn local(hub: &Package) -> String {
    kept(
        hub,
        &["/bin/bash", "-c", r#"until false; do sleep 0.1; done"#],
    )
}

/// Writes `text` to `path`, for its owner alone, as a file an earlier
/// build left behind.
fn left_behind(path: &Path, text: &str) {
    fs::write(path, text).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o600)).unwrap();
}

/// CMD-01, CMD-03, STO-06 and DLG-03 (CM6, CM16-19, ST14, D12, D15): with a
/// monitor running, `disconnect`, `reconnect` and `edit`, by full name and
/// by shortcut, each return at once, print nothing and change the store;
/// the running monitor closes the link, dials again and shows the new name.
/// Each succeeds again when nothing changes. A name another relay has is
/// refused, as the dialog refuses it.
#[test]
fn cmd_03_each_command_changes_the_store_and_the_running_monitor_acts() {
    let hub = Package::new();
    let mut relay = RelayHome::start();
    pair(&hub, &mut relay);
    let host = host_name();
    let mut monitor = framed_monitor(&hub);
    lists(&mut monitor, &[&[&chip(&host), RELAYED]]);
    relay.wait_for(LINKED);
    // The pairing command's first link, then the monitor's.
    says(&relay.package, "relay", "linked to ", 2);

    silent(&c2(&hub, &["m", "d", &host]));
    assert_eq!(records(&hub)[0]["disconnected"], true);
    // The pairing command's first link closed as disconnected too.
    says(&relay.package, "relay", "disconnected by its user", 2);
    relay.wait_for(" Listening");
    silent(&c2(&hub, &["monitor", "disconnect", &host]));

    silent(&c2(&hub, &["m", "r", &host]));
    assert_eq!(records(&hub)[0]["disconnected"], false);
    relay.wait_for(LINKED);
    says(&relay.package, "relay", "linked to ", 3);
    silent(&c2(&hub, &["monitor", "reconnect", &host]));

    silent(&c2(&hub, &["m", "e", &host, "--name", "yak"]));
    assert_eq!(records(&hub)[0]["name"], "yak");
    lists(&mut monitor, &[&["yak", RELAYED]]);
    silent(&c2(&hub, &["monitor", "edit", "yak", "--name", "yak"]));

    let mut other = RelayHome::start();
    pair(&hub, &mut other);
    lists(&mut monitor, &[&["yak", RELAYED], &[&chip(&host), RELAYED]]);
    refused(
        &c2(&hub, &["m", "e", "yak", "--name", &host]),
        &format!("climon2: error: another relay is already named {host}\n"),
    );
    refused(
        &c2(&hub, &["m", "e", "yak", "--name", "Local"]),
        "climon2: error: a relay cannot be named local: that name is this machine's\n",
    );
    assert_eq!(records(&hub)[0]["name"], "yak");
    let usage = c2(&hub, &["m", "e", "yak"]);
    assert_eq!(usage.status.code(), Some(2), "{usage:?}");
    leave(monitor);
    other.stop();
    relay.stop();
    hub.assert_clean();
}

/// STO-06 (ST14-15): a relay paired by command while a monitor runs, in a
/// home that had no `links/` folder when it started, is dialled at once,
/// after the pairing command's own first link, and listed.
#[test]
fn sto_06_a_relay_paired_while_a_monitor_runs_is_dialled() {
    let hub = Package::new();
    let mut relay = RelayHome::start();
    let mut monitor = framed_monitor(&hub);
    pair(&hub, &mut relay);
    lists(&mut monitor, &[&[&chip(&host_name()), RELAYED]]);
    relay.wait_for(LINKED);
    // The pairing command's first link, then the monitor's.
    says(&relay.package, "relay", "linked to ", 2);
    leave(monitor);
    relay.stop();
    hub.assert_clean();
}

/// STO-06 as amended (ST14-15; spec #705, M6): with two monitors of one
/// home running, a pairing, a disconnect, a reconnect, a rename and a
/// forget, each by command, reach every running monitor, and each applies
/// it to its own link: both dial the new relay, both close their link as
/// disconnected, both dial again, both show the new name, and both drop
/// the forgotten relay's rows. Neither retired file is made.
#[test]
fn sto_06_every_running_monitor_acts_on_each_command() {
    let hub = Package::new();
    let session = local(&hub);
    let mut relay = RelayHome::start();
    let host = host_name();
    let mut monitors = [framed_monitor(&hub), framed_monitor(&hub)];
    pair(&hub, &mut relay);
    for monitor in &mut monitors {
        lists(monitor, &[&[LOCAL], &[&chip(&host), RELAYED]]);
        strip_says(monitor, &format!("● {host}"));
    }
    relay.wait_for(LINKED);
    // The pairing command's first link, then each monitor's.
    says(&relay.package, "relay", "relay link up", 3);

    silent(&c2(&hub, &["m", "d", &host]));
    // The pairing command's link closed so too, then each monitor's.
    says(&relay.package, "relay", "disconnected by its user", 3);
    relay.wait_for(" Listening");
    for monitor in &mut monitors {
        lists(
            monitor,
            &[&[LOCAL], &["Disconnected", &chip(&host), RELAYED]],
        );
    }

    silent(&c2(&hub, &["m", "r", &host]));
    says(&relay.package, "relay", "relay link up", 5);
    relay.wait_for(LINKED);
    silent(&c2(&hub, &["m", "e", &host, "--name", "yak"]));
    for monitor in &mut monitors {
        lists(monitor, &[&[LOCAL], &["yak", RELAYED]]);
        strip_says(monitor, "● yak");
    }

    silent(&c2(&hub, &["monitor", "forget", "yak"]));
    for monitor in &mut monitors {
        // No relay is remembered, so there is no machine column.
        lists(monitor, &[&[LOCAL]]);
    }
    relay.wait_for(" Listening");
    assert!(records(&hub).is_empty());
    no_retired_files(&hub);
    for monitor in monitors {
        leave(monitor);
    }
    kill_session(&hub, &session);
    relay.stop();
    hub.assert_clean();
}

/// STO-05 as rewritten (spec #705, M6 to M8): two monitors of one home
/// each have the ordinary status strip and the full links dialog, with
/// the state of its own link. A pairing made in one dialog, a disconnect
/// in the other, a reconnect and a forget each reach both dialogs, and
/// each monitor applies it to its own link: both dial, both close their
/// link, both dial again, both let the relay go. No `links/monitor.lock`
/// is made, and one left behind is ignored. Each running monitor keeps a
/// status file and a lock of its own in `links/status/`, and leaves
/// neither once it leaves (#792).
///
/// Each wait is for the effect, with no bound on real time: what holds
/// the change inside a second is the monitor library's quarter-second
/// re-read (`remote/watch.rs`, `remote/hold.rs`), shown there.
#[test]
fn sto_05_every_monitor_has_the_full_dialog_and_follows_each_change() {
    let hub = Package::new();
    let session = local(&hub);
    let mut relay = RelayHome::start();
    let host = host_name();
    let address = relay.listen().to_string();
    let mut first = framed_monitor(&hub);
    let mut second = framed_monitor(&hub);
    for monitor in [&mut first, &mut second] {
        // No relay is remembered yet, so there is no machine column.
        lists(monitor, &[&[LOCAL]]);
        open(monitor);
        none_listed(monitor);
    }

    // Paired in the first monitor's dialog, under the name the relay
    // suggests: both monitors dial it.
    let pin = relay.mint();
    first.send("p").unwrap();
    in_box(&mut first, LINKS, &["Pair with a relay", "Address", "PIN"]);
    first.send(format!("{address}\t\t{pin}\r")).unwrap();
    in_box(&mut first, LINKS, &["Name the relay", "Paired."]);
    first.send("\r").unwrap();
    closed(&mut first, " Name the relay ");
    // What an earlier build's monitor left behind.
    let lock = links_folder(&hub).join("monitor.lock");
    left_behind(&lock, "pid 1");
    let linked = [host.as_str(), "Linked", RELEASE, address.as_str()];
    let full = LINKED_BUTTONS;
    for monitor in [&mut first, &mut second] {
        row(monitor, &linked, full);
    }
    // The pairing's check link, then each monitor's own.
    says(&relay.package, "relay", "relay link up", 3);
    relay.wait_for(LINKED);

    // Disconnected in the second monitor's dialog: both links close,
    // after the pairing's check link closed so too.
    second.send("d").unwrap();
    let waiting = "[ P Pair ] [ E Edit ] [ R Reconnect ]";
    for monitor in [&mut first, &mut second] {
        row(monitor, &[&host, "Disconnected", RELEASE], waiting);
    }
    says(&relay.package, "relay", "disconnected by its user", 3);
    relay.wait_for(" Listening");
    assert_eq!(records(&hub)[0]["disconnected"], true);

    // Reconnected in the first monitor's dialog: both dial.
    first.send("r").unwrap();
    for monitor in [&mut first, &mut second] {
        row(monitor, &linked, full);
    }
    says(&relay.package, "relay", "relay link up", 5);
    let status = links_folder(&hub).join("status");
    let kept = |extension: &str| {
        let entries = fs::read_dir(&status).unwrap();
        let named = |entry: &fs::DirEntry| entry.file_name().to_string_lossy().ends_with(extension);
        entries.map(Result::unwrap).filter(named).count()
    };
    assert_eq!((kept(".json"), kept(".lock")), (2, 2), "one each");
    for monitor in [&mut first, &mut second] {
        close(monitor, LINKS);
        lists(monitor, &[&[LOCAL], &[&chip(&host), RELAYED]]);
        strip_says(monitor, &format!("● {host}"));
        assert!(!monitor.screen().contains(ELSEWHERE));
        open(monitor);
    }

    // Forgotten in the second monitor's dialog: both let it go.
    second.send("\x1b[3~").unwrap();
    let asked = format!("Forget {host}?");
    in_box(&mut second, " Forget the relay ", &[&asked]);
    second.send("\x1b[C\r").unwrap();
    for monitor in [&mut first, &mut second] {
        none_listed(monitor);
        close(monitor, LINKS);
        lists(monitor, &[&[LOCAL]]);
    }
    relay.wait_for(" Listening");
    assert!(records(&hub).is_empty());
    assert_eq!(fs::read_to_string(&lock).unwrap(), "pid 1");
    assert!(!links_folder(&hub).join("links-status.json").exists());
    fs::remove_file(&lock).unwrap();
    leave(first);
    leave(second);
    assert_eq!(fs::read_dir(&status).unwrap().count(), 0, "both left");
    kill_session(&hub, &session);
    relay.stop();
    hub.assert_clean();
}

/// STO-05 as rewritten (spec #705, M1): the store decides. An edit form
/// left open in one monitor while the relay is renamed in the other
/// writes only the address its user changed, so the rename stands, and
/// both monitors keep their links. An edit of a relay the other monitor
/// forgot meanwhile is refused as no longer remembered.
#[test]
fn sto_05_a_form_writes_only_what_changed_and_a_forgotten_relay_is_refused() {
    let hub = Package::new();
    let mut relay = RelayHome::start();
    pair(&hub, &mut relay);
    silent(&c2(&hub, &["m", "e", &host_name(), "--name", "yak"]));
    let address = relay.listen().to_string();
    let mut first = framed_monitor(&hub);
    let mut second = framed_monitor(&hub);
    for monitor in [&mut first, &mut second] {
        lists(monitor, &[&["yak", RELAYED]]);
        open(monitor);
        row(monitor, &["yak", "Linked", RELEASE, &address], "[ P Pair ]");
    }
    says(&relay.package, "relay", "relay link up", 3);

    // The second monitor's form opens on the name yak.
    second.send("e").unwrap();
    let opened = [
        "Name       [ yak".to_owned(),
        format!("Address    [ {address}"),
    ];
    let opened: Vec<_> = opened.iter().map(String::as_str).collect();
    in_box(
        &mut second,
        LINKS,
        &[&["Edit the relay"], &opened[..]].concat(),
    );
    // Meanwhile the first renames the relay.
    first.send("e").unwrap();
    in_box(
        &mut first,
        LINKS,
        &[&["Edit the relay"], &opened[..]].concat(),
    );
    first.send("\x7f\x7f\x7fox\r").unwrap();
    closed(&mut first, " Edit the relay ");
    row(&mut first, &["ox", "Linked"], "[ P Pair ]");
    assert_eq!(records(&hub)[0]["name"], "ox");

    // The second changes only the address, to another name of the same
    // loopback port.
    let moved = format!("localhost:{}", relay.listen().port());
    second.send("\t").unwrap();
    second.send("\x7f".repeat(address.chars().count())).unwrap();
    second.send(format!("{moved}\r")).unwrap();
    closed(&mut second, " Edit the relay ");
    for monitor in [&mut first, &mut second] {
        row(monitor, &["ox", "Linked", RELEASE, &moved], "[ P Pair ]");
    }
    let stored = records(&hub).remove(0);
    assert_eq!(
        (&stored["name"], &stored["address"]),
        (&json!("ox"), &json!(moved))
    );
    // Each monitor kept its link: nothing dialled the new address.
    assert_eq!(links(&relay), 3);

    // The second's form is open when the first forgets the relay.
    second.send("e").unwrap();
    in_box(&mut second, LINKS, &["Edit the relay", "Name       [ ox"]);
    first.send("\x1b[3~").unwrap();
    in_box(&mut first, " Forget the relay ", &["Forget ox?"]);
    first.send("\x1b[C\r").unwrap();
    none_listed(&mut first);
    second.send("en\r").unwrap();
    in_box(
        &mut second,
        LINKS,
        &["Edit the relay", "this relay is no longer remembered"],
    );
    assert!(records(&hub).is_empty());
    close(&mut second, " Edit the relay ");
    none_listed(&mut second);
    relay.wait_for(" Listening");
    no_retired_files(&hub);
    for mut monitor in [first, second] {
        close(&mut monitor, LINKS);
        leave(monitor);
    }
    relay.stop();
    hub.assert_clean();
}

/// Waits until `c2 m l --json` lists the first relay with running
/// monitors that satisfy `done`, and gives that relay as listed.
fn monitors_until(hub: &Package, done: impl Fn(&[Value]) -> bool) -> Value {
    climon2_test_term::give_up::until(|gave_up| {
        let first = listed(hub).remove(0);
        if done(first["monitors"].as_array().unwrap()) {
            return Some(first);
        }
        assert!(!gave_up, "listed as {first}");
        None
    })
}

/// The cells of each row of `table`, `c2 m l`'s table, its header first.
fn cells(table: &str) -> Vec<Vec<String>> {
    let row = |line: &str| {
        let cells = line.split("  ").map(str::trim);
        cells
            .filter(|cell| !cell.is_empty())
            .map(str::to_owned)
            .collect()
    };
    table.lines().map(row).collect()
}

/// Waits until `c2 m l` prints a table whose rows, each as its cells,
/// satisfy `done`, and gives that table.
fn table_until(hub: &Package, done: impl Fn(&[Vec<String>]) -> bool) -> String {
    climon2_test_term::give_up::until(|gave_up| {
        let output = c2(hub, &["m", "l"]);
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        let table = String::from_utf8(output.stdout).unwrap();
        if done(&cells(&table)[1..]) {
            return Some(table);
        }
        assert!(!gave_up, "listed as {table}");
        None
    })
}

/// Sends `signal` to the process `pid`.
fn signal(pid: i32, signal: nix::sys::signal::Signal) {
    nix::sys::signal::kill(nix::unistd::Pid::from_raw(pid), signal).unwrap();
}

/// The names of the files in `hub`'s status folder, sorted, but for a
/// write's temporary file.
fn status_files(hub: &Package) -> Vec<String> {
    let entries = fs::read_dir(links_folder(hub).join("status")).unwrap();
    let mut names: Vec<_> = entries
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| !name.starts_with('.'))
        .collect();
    names.sort();
    names
}

/// CMD-04 (#793; spec #705 as amended on 2026-12-08; resolutions #779 and
/// #780) and STO-07 (ST7): with no monitor running, `list` gives the
/// store's one row for the relay, with `-` under MONITOR. Two monitors in
/// different states give two rows, by process ID, each with its own
/// state, release and why: after the relay restarts, one dials again at
/// once and links, the other waits out an hour's backoff. Each list is
/// checked against itself, never against an earlier one. A monitor
/// killed outright gives no row, and its files stay, `list` deleting
/// nothing. A relay its user disconnects is the store's one row, whatever
/// runs. A suspended monitor shows `Not responding` once its file is
/// more than 15 seconds old, and its state again once it runs: its link
/// lost, for the relay heard nothing from it for 15 seconds. With every
/// monitor gone the store's row is left. A `links/links-status.json` and a
/// `links/monitor.lock` left by an earlier build are ignored.
#[test]
fn cmd_04_list_gives_a_row_for_each_running_monitor() {
    let hub = Package::new();
    let mut relay = RelayHome::start();
    pair(&hub, &mut relay);
    let record = records(&hub).remove(0);
    let stored = json!({
        "name": host_name(),
        "state": null,
        "version": null,
        "address": relay.listen().to_string(),
        "transport": null,
        "last_linked_at": record["last_linked_at"],
        "fingerprint": support::pair::fingerprint(record["relay_public_key"].as_str().unwrap()),
        "paired_at": record["paired_at"],
        "why": null,
        "monitors": [],
    });
    assert_eq!(listed(&hub).remove(0), stored);

    // What an earlier build's monitor, killed outright, left.
    let stale = json!({"version": 1, "relays": [{
        "relay_public_key": record["relay_public_key"],
        "state": "Linked",
        "release": "0.0.1",
    }]});
    let leftover = ["links-status.json", "monitor.lock"].map(|name| links_folder(&hub).join(name));
    left_behind(&leftover[0], &stale.to_string());
    left_behind(&leftover[1], "pid 1");
    assert_eq!(listed(&hub).remove(0), stored);

    let mut quick = framed_monitor(&hub);
    lists(&mut quick, &[&[RELAYED]]);
    let quick_pid = hub.pid_of("climon2-monitor");
    // It waits an hour to dial again, so no slow machine sees it link
    // before the test is done with it.
    let slow = json!({"limits": {"retry":
        {"initial_ms": 3_600_000, "cap_ms": 3_600_000, "jitter_percent": 0}}});
    let mut patient = framed_monitor_with(&hub, slow);
    lists(&mut patient, &[&[RELAYED]]);
    let linked = |monitor: &Value| monitor["state"] == "Linked" && monitor["version"] == RELEASE;
    let both = monitors_until(&hub, |monitors| {
        monitors.len() == 2 && monitors.iter().all(linked)
    });
    let pids: Vec<_> = both["monitors"]
        .as_array()
        .unwrap()
        .iter()
        .map(|monitor| monitor["pid"].as_i64().unwrap())
        .collect();
    assert!(pids[0] < pids[1], "by process ID: {both}");
    assert!(pids.contains(&i64::from(quick_pid)), "{both}");
    let other = pids.iter().find(|pid| **pid != i64::from(quick_pid));
    let patient_pid = i32::try_from(*other.unwrap()).unwrap();
    assert_eq!((&both["state"], &both["why"]), (&Value::Null, &Value::Null));
    for monitor in both["monitors"].as_array().unwrap() {
        assert_eq!(
            monitor["instance"].as_str().map(str::len),
            Some(32),
            "{both}"
        );
        assert_eq!(monitor["why"], Value::Null, "{both}");
    }

    let before = times(&relay.package, "relay", "relay link up");
    relay.restart(|_| ());
    // The quick monitor links again; the patient one waits.
    says(&relay.package, "relay", "relay link up", before + 1);
    let mine = |monitors: &[Value], pid: i32| {
        monitors
            .iter()
            .find(|monitor| monitor["pid"] == i64::from(pid))
            .cloned()
            .unwrap_or_default()
    };
    let apart = monitors_until(&hub, |monitors| {
        let waiting = mine(monitors, patient_pid);
        monitors.len() == 2
            && linked(&mine(monitors, quick_pid))
            && waiting["state"] == "Link lost"
            && waiting["version"] == Value::Null
            && waiting["why"] == "relay stopping"
    });
    let order: Vec<_> = apart["monitors"]
        .as_array()
        .unwrap()
        .iter()
        .map(|monitor| monitor["pid"].clone())
        .collect();
    assert_eq!(order, pids, "by process ID: {apart}");
    let host = host_name();
    let row = |pid: i32, state: &str, version: &str| {
        [
            host.clone(),
            pid.to_string(),
            state.to_owned(),
            version.to_owned(),
        ]
    };
    let rows = [
        row(quick_pid, "Linked", RELEASE),
        row(patient_pid, "Link lost", "-"),
    ];
    let table = table_until(&hub, |cells| {
        let mut shown: Vec<_> = cells.iter().map(|cells| cells[..4].to_vec()).collect();
        shown.sort();
        let mut wanted: Vec<_> = rows.iter().map(|row| row.to_vec()).collect();
        wanted.sort();
        shown == wanted
    });
    let lines: Vec<_> = table.lines().collect();
    assert!(
        lines[0].starts_with("NAME") && lines[0].contains("  MONITOR  STATE  "),
        "{table}"
    );
    let listed_pids: Vec<_> = cells(&table)[1..]
        .iter()
        .map(|cells| cells[1].clone())
        .collect();
    let pids_text: Vec<_> = pids.iter().map(i64::to_string).collect();
    assert_eq!(listed_pids, pids_text, "by process ID: {table}");
    for line in &lines[1..] {
        assert!(line.contains(&relay.listen().to_string()), "{table}");
    }

    signal(quick_pid, nix::sys::signal::Signal::SIGKILL);
    quick.wait_exit().unwrap();
    let kept = status_files(&hub);
    let one = monitors_until(&hub, |monitors| monitors.len() == 1);
    assert_eq!(one["monitors"][0]["pid"], i64::from(patient_pid), "{one}");
    assert_eq!(status_files(&hub), kept, "list deleted a file");
    assert_eq!(kept.len(), 4, "{kept:?}");

    silent(&c2(&hub, &["m", "d", &host_name()]));
    let marked = listed_as(&hub, json!("Disconnected"));
    assert_eq!(marked["why"], "disconnected", "{marked}");
    assert_eq!(marked["monitors"], json!([]), "{marked}");
    silent(&c2(&hub, &["m", "r", &host_name()]));
    // The reconnect ends the hour's wait: the patient monitor links.
    let relinked = monitors_until(&hub, |monitors| monitors.len() == 1 && linked(&monitors[0]));
    let instance = relinked["monitors"][0]["instance"].as_str().unwrap();
    // What the relay logs when this monitor's link ends (relay/src/logs.rs).
    let relay_ended = format!("monitor=\"{}\" why=", &instance[..8]);
    let relay_before = times(&relay.package, "relay", &relay_ended);

    signal(patient_pid, nix::sys::signal::Signal::SIGSTOP);
    let silent = monitors_until(&hub, |monitors| {
        monitors.len() == 1 && monitors[0]["state"] == "Not responding"
    });
    assert_eq!(silent["monitors"][0]["version"], Value::Null, "{silent}");
    assert_eq!(
        silent["monitors"][0]["pid"],
        i64::from(patient_pid),
        "{silent}"
    );
    // The stopped monitor sends nothing, so the relay ends its link once
    // it has heard nothing for 15 seconds. The monitor is left only once it
    // shows that link lost, which it says after it has ended the session
    // streams the link carried: a link whose end it heard only during its
    // shutdown would leave a session's Leave unconfirmed, and the exit
    // would fail (#1736).
    give_up::wait_for("the relay to end the silent link", || {
        (times(&relay.package, "relay", &relay_ended) > relay_before).then_some(())
    });
    signal(patient_pid, nix::sys::signal::Signal::SIGCONT);
    monitors_until(&hub, |monitors| {
        monitors.len() == 1 && monitors[0]["state"] == "Link lost"
    });

    leave(patient);
    monitors_until(&hub, <[Value]>::is_empty);
    let gone = listed(&hub).remove(0);
    assert_eq!(
        (&gone["state"], &gone["version"]),
        (&Value::Null, &Value::Null)
    );
    assert_eq!(
        fs::read_to_string(&leftover[0]).unwrap(),
        stale.to_string(),
        "the leftover status was written"
    );
    assert_eq!(fs::read_to_string(&leftover[1]).unwrap(), "pid 1");
    // The test's own files are not written as the product writes its
    // own, which the home's check at its end asks of every file.
    for file in leftover {
        fs::remove_file(file).unwrap();
    }
    relay.stop();
    hub.assert_clean();
}

/// LOSS-08 (K11) and CMD-02 (CM9) by command: while a relay waits to be
/// dialled again, an edit of its address dials at once, a host name
/// resolved at that dial.
#[test]
fn loss_08_an_address_edit_by_command_dials_at_once() {
    let hub = Package::new();
    let mut relay = RelayHome::start();
    pair(&hub, &mut relay);
    // It waits an hour to dial again, so no slow machine sees it link
    // before the test is done with it: linking again proves the dial.
    let slow = json!({"limits": {"retry":
        {"initial_ms": 3_600_000, "cap_ms": 3_600_000, "jitter_percent": 0}}});
    let mut monitor = framed_monitor_with(&hub, slow);
    lists(&mut monitor, &[&[RELAYED]]);
    relay.wait_for(LINKED);
    // The pairing command's first link, then the monitor's.
    let linked = 2;
    says(&relay.package, "relay", "linked to ", linked);
    relay.restart(|_| ());
    says(&hub, "monitor", "why=\"relay stopping\"", 1);

    let named = format!("localhost:{}", relay.listen().port());
    silent(&c2(&hub, &["m", "e", &host_name(), "--address", &named]));
    relay.wait_for(LINKED);
    says(&relay.package, "relay", "linked to ", linked + 1);
    assert_eq!(records(&hub)[0]["address"], named);
    leave(monitor);
    relay.stop();
    hub.assert_clean();
}

/// PAIR-09 (CM11-12): with no `--name`, a relay whose suggested name
/// another relay has is paired under the first free suffix, and the
/// command says so. A `--name` already in use, and a full store, fail with
/// 125 before anything is dialled.
#[test]
fn pair_09_the_command_takes_a_free_suffix_and_checks_before_dialling() {
    let hub = Package::new();
    let (host, second_name) = (host_name(), second_host_name());
    let (mut first, mut second) = (RelayHome::start(), RelayHome::start());
    pair(&hub, &mut first);
    let pin = second.mint();
    let output = pair_piped(&hub, &second.listen().to_string(), &format!("{pin}\n"), &[]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let said = String::from_utf8(output.stdout).unwrap();
    assert!(
        said.starts_with(&format!("paired with {second_name} (key fingerprint ")),
        "{said}"
    );
    assert!(
        said.ends_with(&format!("): another relay is named {host}\n")),
        "{said}"
    );
    assert_eq!(records(&hub)[1]["name"], second_name);

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let named = piped(
        &hub,
        &["m", "p", &address, "--name", &host],
        "12345678\n",
        &[],
    );
    refused(
        &named,
        &format!("climon2: error: another relay is already named {host}\n"),
    );
    let local = piped(
        &hub,
        &["m", "p", &address, "--name", "Local"],
        "12345678\n",
        &[],
    );
    refused(
        &local,
        "climon2: error: a relay cannot be named local: that name is this machine's\n",
    );
    let mut file = links_file(&hub, "relays.json").unwrap();
    let template = file["relays"][0].clone();
    let relays = file["relays"].as_array_mut().unwrap();
    for byte in 0..62_u8 {
        let mut filler = template.clone();
        filler["name"] = json!(format!("filler {byte}"));
        filler["relay_public_key"] = json!(format!("{byte:02x}").repeat(32));
        relays.push(filler);
    }
    std::fs::write(
        support::pair::links(&hub).join("relays.json"),
        file.to_string(),
    )
    .unwrap();
    let full = pair_piped(&hub, &address, "12345678\n", &[]);
    refused(
        &full,
        "climon2: error: this monitor already remembers 64 relays\n",
    );
    assert!(listener.accept().is_err(), "nothing dialled the address");
    first.stop();
    second.stop();
    hub.assert_clean();
}

/// PAIR-09 (owner decision, 2026-11-29): a relay that already remembers 64
/// hub monitors refuses a 65th that typed the right PIN with its own
/// reason, which `c2 monitor pair` gives with 125; nothing is remembered on
/// either side and the relay says so in its events.
#[test]
fn pair_09_a_full_relay_refuses_with_a_reason_the_command_gives() {
    let hub = Package::new();
    let mut relay = RelayHome::start_private_after(|package| {
        use std::os::unix::fs::PermissionsExt;
        let links = support::pair::links(package);
        std::fs::create_dir_all(&links).unwrap();
        std::fs::set_permissions(&links, PermissionsExt::from_mode(0o700)).unwrap();
        let remembered: Vec<_> = (0..64_u8)
            .map(|byte| {
                json!({
                    "public_key": format!("{byte:02x}").repeat(32),
                    "name": format!("hub {byte}"),
                    "paired_at": 1,
                    "last_linked_at": null,
                })
            })
            .collect();
        let file = links.join("hub-monitors.json");
        let stored = json!({"version": 1, "hold": false, "hub_monitors": remembered});
        std::fs::write(&file, format!("{stored}\n")).unwrap();
        std::fs::set_permissions(&file, PermissionsExt::from_mode(0o600)).unwrap();
    });
    let pin = relay.mint();
    let address = relay.listen().to_string();
    let output = pair_piped(&hub, &address, &format!("{pin}\n"), &[]);
    refused(
        &output,
        &format!(
            "climon2: error: the relay at {address} remembers too many hub monitors: \
             forget one there\n"
        ),
    );
    assert!(links_file(&hub, "relays.json").is_none_or(|file| file["relays"] == json!([])));
    relay.wait_for("refused a pairing: this relay remembers 64 hub monitors; forget one first");
    let remembered = links_file(&relay.package, "hub-monitors.json").unwrap();
    assert_eq!(remembered["hub_monitors"].as_array().unwrap().len(), 64);
    relay.stop();
    hub.assert_clean();
}
