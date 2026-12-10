//! The Pair layer of CMD-01, CMD-03, CMD-04, DLG-03, STO-05, STO-06 and the
//! command parts of PAIR-09 on Windows (#550, #709; spec #488, spec #705).
//! Packaged hub monitors link to packaged relays over loopback, with real
//! session daemons behind them, under the Windows Terminal model. Every
//! change is made by `c2 monitor` and its shortcut `c2 m`, or, in STO-05,
//! from a monitor's links dialog. Expectations are the Unix suite's
//! (`climon2-e2e`'s `commands`).
//!
//! cargo runs tests in a job that refuses breakaway, and so does the CI
//! runner, so each test runs again outside every job
//! (`climon2_test_term::rerun_outside`).
#![cfg(windows)]
// Each test binary uses part of it.
#[allow(dead_code)]
mod support;

use climon2_test_term::{HostModel, Terminal};
use serde_json::{Value, json};
use std::{
    fs,
    net::TcpListener,
    process::Output,
    thread,
    time::{Duration, Instant},
};
use support::{
    TIMEOUT,
    hub::{Hub, escape, in_box, lists, strip_says},
    pair::{RELAYED, RelayHome, fingerprint, host_name, links_file, outside, says, times},
    processes,
};

climon2_test_term::outside_relay!();

const MODEL: HostModel = HostModel::WindowsTerminal;
const LINKED: &str = " p Pair  c Cut the link  f Forget  s Stop";
/// What a hub monitor's strip said while another monitor held the links,
/// before no monitor held them (spec #705, M7).
const ELSEWHERE: &str = "another monitor holds this home's links";
/// The release every packaged program of this build names.
const RELEASE: &str = env!("CARGO_PKG_VERSION");

/// A hub, or `None` where `pwsh` is missing locally.
fn hub() -> Option<Hub> {
    Hub::new(json!({}))
}

/// Pairs `hub` with `relay`, as `c2 monitor pair` does.
fn pair(hub: &Hub, relay: &mut RelayHome) {
    let pin = relay.mint();
    hub.pair(&relay.listen().to_string(), &pin);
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
fn records(hub: &Hub) -> Vec<Value> {
    let relays = links_file(&hub.home, "relays.json").expect("relays.json");
    relays["relays"].as_array().unwrap().clone()
}

/// `c2 monitor list --json` in `hub`'s home, parsed.
fn listed(hub: &Hub) -> Vec<Value> {
    let output = hub.c2(&["monitor", "list", "--json"], "");
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let parsed: Value = serde_json::from_slice(&output.stdout).unwrap();
    parsed.as_array().unwrap().clone()
}

/// Waits until `c2 m l --json` lists the first relay in state `state`, and
/// gives that relay as listed.
fn listed_as(hub: &Hub, state: Value) -> Value {
    let deadline = Instant::now() + TIMEOUT;
    loop {
        let first = listed(hub).remove(0);
        if first["state"] == state {
            return first;
        }
        assert!(Instant::now() < deadline, "listed as {first}, not {state}");
        thread::sleep(Duration::from_millis(50));
    }
}

/// Opens `monitor`'s links dialog with prefix+l.
fn open(monitor: &mut Terminal) {
    monitor.send("\x1dl").unwrap();
    in_box(monitor, " Links ", &["p Pair"]);
}

/// Waits until `monitor` shows no box titled `title`.
fn closed(monitor: &mut Terminal, title: &str) {
    let top = format!("┌{title}");
    let gone = |screen: &str| !screen.contains(&top);
    if monitor.wait_for_screen(TIMEOUT, gone).is_err() {
        panic!("{title:?} stayed:\n{}", monitor.screen());
    }
}

/// Closes `monitor`'s box titled `title` with Escape, and waits until it
/// has gone: a letter typed right behind an Escape reads as Alt+letter.
fn close(monitor: &mut Terminal, title: &str) {
    escape(monitor);
    closed(monitor, title);
}

/// The table row whose cells are `cells`, padded as the dialog pads them.
fn table_row(cells: &[&str]) -> String {
    let widths = [20, 12, 16, 28, 11];
    let padded: Vec<_> = cells
        .iter()
        .zip(widths)
        .map(|(cell, width)| format!("{cell:width$}"))
        .collect();
    padded.join("  ").trim_end().to_owned()
}

/// Waits until `monitor`'s links dialog lists a relay whose row reads
/// `cells`, with the keys in `offered` in its key bar.
fn row(monitor: &mut Terminal, cells: &[&str], offered: &str) {
    in_box(monitor, " Links ", &[&table_row(cells), offered]);
}

/// Waits until `monitor`'s links dialog says no relay is remembered.
fn none_listed(monitor: &mut Terminal) {
    in_box(monitor, " Links ", &["No relays are remembered."]);
}

/// Asserts that `hub`'s home holds neither the retired links lock nor the
/// retired status file (spec #705, M7).
fn no_retired_files(hub: &Hub) {
    let links = hub.home.home().join("links");
    for retired in ["monitor.lock", "links-status.json"] {
        assert!(!links.join(retired).exists(), "{retired} was made");
    }
}

/// CMD-01, CMD-03, STO-06 and DLG-03 (CM6, CM16-19, ST14, D12, D15): with a
/// monitor running, `disconnect`, `reconnect` and `edit`, by full name and
/// by shortcut, each return at once, print nothing and change the store;
/// the running monitor closes the link, dials again and shows the new name.
/// Each succeeds again when nothing changes. A name another relay has is
/// refused, as the dialog refuses it.
#[test]
fn cmd_03_each_command_changes_the_store_and_the_running_monitor_acts() {
    outside(
        "cmd_03_each_command_changes_the_store_and_the_running_monitor_acts",
        || {
            let Some(mut relay) = RelayHome::start(MODEL) else {
                return;
            };
            let hub = hub().unwrap();
            pair(&hub, &mut relay);
            let host = host_name();
            let mut monitor = hub.monitor(MODEL);
            lists(&mut monitor, &[&[&host, RELAYED]]);
            relay.wait_for(LINKED);
            // The pairing command's first link, then the monitor's.
            says(&relay.home, "relay", "linked to ", 2);

            silent(&hub.c2(&["m", "d", &host], ""));
            assert_eq!(records(&hub)[0]["disconnected"], true);
            // The pairing command's first link closed as disconnected too.
            says(&relay.home, "relay", "disconnected by its user", 2);
            relay.wait_for(" Listening");
            silent(&hub.c2(&["monitor", "disconnect", &host], ""));

            silent(&hub.c2(&["m", "r", &host], ""));
            assert_eq!(records(&hub)[0]["disconnected"], false);
            relay.wait_for(LINKED);
            says(&relay.home, "relay", "linked to ", 3);
            silent(&hub.c2(&["monitor", "reconnect", &host], ""));

            silent(&hub.c2(&["m", "e", &host, "--name", "yak"], ""));
            assert_eq!(records(&hub)[0]["name"], "yak");
            lists(&mut monitor, &[&["yak", RELAYED]]);
            silent(&hub.c2(&["monitor", "edit", "yak", "--name", "yak"], ""));

            let mut other = RelayHome::start(MODEL).unwrap();
            pair(&hub, &mut other);
            lists(&mut monitor, &[&["yak", RELAYED], &[&host, RELAYED]]);
            refused(
                &hub.c2(&["m", "e", "yak", "--name", &host], ""),
                &format!("climon2: error: another relay is already named {host}\n"),
            );
            assert_eq!(records(&hub)[0]["name"], "yak");
            let usage = hub.c2(&["m", "e", "yak"], "");
            assert_eq!(usage.status.code(), Some(2), "{usage:?}");
            hub.leave(monitor);
            other.stop();
            relay.stop();
        },
    );
}

/// STO-06 (ST14-15): a relay paired by command while a monitor runs, in a
/// home that had no `links\` folder when it started, is dialled at once,
/// after the pairing command's own first link, and listed.
#[test]
fn sto_06_a_relay_paired_while_a_monitor_runs_is_dialled() {
    outside(
        "sto_06_a_relay_paired_while_a_monitor_runs_is_dialled",
        || {
            let Some(mut relay) = RelayHome::start(MODEL) else {
                return;
            };
            let hub = hub().unwrap();
            let mut monitor = hub.monitor(MODEL);
            pair(&hub, &mut relay);
            lists(&mut monitor, &[&[&host_name(), RELAYED]]);
            relay.wait_for(LINKED);
            // The pairing command's first link, then the monitor's.
            says(&relay.home, "relay", "linked to ", 2);
            hub.leave(monitor);
            relay.stop();
        },
    );
}

/// STO-06 as amended (ST14-15; spec #705, M6): with two monitors of one
/// home running, a pairing, a disconnect, a reconnect, a rename and a
/// forget, each by command, reach every running monitor, and each applies
/// it to its own link: both dial the new relay, both close their link as
/// disconnected, both dial again, both show the new name, and both drop
/// the forgotten relay's rows. Neither retired file is made.
#[test]
fn sto_06_every_running_monitor_acts_on_each_command() {
    outside("sto_06_every_running_monitor_acts_on_each_command", || {
        let Some(mut relay) = RelayHome::start(MODEL) else {
            return;
        };
        let hub = hub().unwrap();
        hub.local("local");
        let host = host_name();
        let mut monitors = [hub.monitor(MODEL), hub.monitor(MODEL)];
        pair(&hub, &mut relay);
        for monitor in &mut monitors {
            lists(monitor, &[&["local"], &[&host, RELAYED]]);
            strip_says(monitor, &format!("● {host}"));
        }
        relay.wait_for(LINKED);
        // The pairing command's first link, then each monitor's.
        says(&relay.home, "relay", "relay link up", 3);

        silent(&hub.c2(&["m", "d", &host], ""));
        // The pairing command's link closed so too, then each monitor's.
        says(&relay.home, "relay", "disconnected by its user", 3);
        relay.wait_for(" Listening");
        for monitor in &mut monitors {
            lists(monitor, &[&["local"], &["Disconnected", &host, RELAYED]]);
        }

        silent(&hub.c2(&["m", "r", &host], ""));
        says(&relay.home, "relay", "relay link up", 5);
        relay.wait_for(LINKED);
        silent(&hub.c2(&["m", "e", &host, "--name", "yak"], ""));
        for monitor in &mut monitors {
            lists(monitor, &[&["local"], &["yak", RELAYED]]);
            strip_says(monitor, "● yak");
        }

        silent(&hub.c2(&["monitor", "forget", "yak"], ""));
        for monitor in &mut monitors {
            lists(monitor, &[&["local"]]);
        }
        relay.wait_for(" Listening");
        assert!(records(&hub).is_empty());
        no_retired_files(&hub);
        for monitor in monitors {
            hub.leave(monitor);
        }
        hub.finish();
        relay.stop();
    });
}

/// STO-05 as rewritten (spec #705, M6 to M8): two monitors of one home
/// each have the ordinary status strip and the full links dialog, with
/// the state of its own link. A pairing made in one dialog, a disconnect
/// in the other, a reconnect and a forget each reach both dialogs, and
/// each monitor applies it to its own link: both dial, both close their
/// link, both dial again, both let the relay go. No `links\monitor.lock`
/// is made, and one left behind is ignored. Each running monitor keeps a
/// status file and a lock of its own in `links\status\`, and leaves
/// neither once it leaves (#792).
///
/// Each wait is for the effect, with no bound on real time: what holds
/// the change inside a second is the monitor library's quarter-second
/// re-read (`remote/watch.rs`, `remote/hold.rs`), shown there.
#[test]
fn sto_05_every_monitor_has_the_full_dialog_and_follows_each_change() {
    outside(
        "sto_05_every_monitor_has_the_full_dialog_and_follows_each_change",
        || {
            let Some(mut relay) = RelayHome::start(MODEL) else {
                return;
            };
            let hub = hub().unwrap();
            hub.local("local");
            let host = host_name();
            let address = relay.listen().to_string();
            let mut first = hub.monitor(MODEL);
            let mut second = hub.monitor(MODEL);
            for monitor in [&mut first, &mut second] {
                lists(monitor, &[&["local"]]);
                open(monitor);
                none_listed(monitor);
            }

            // Paired in the first monitor's dialog, under the name the
            // relay suggests: both monitors dial it.
            let pin = relay.mint();
            first.send("p").unwrap();
            in_box(&mut first, " Pair with a relay ", &["Address", "PIN"]);
            first.send(format!("{address}\t{pin}\r")).unwrap();
            in_box(&mut first, " Name the relay ", &["Paired."]);
            first.send("\r").unwrap();
            closed(&mut first, " Name the relay ");
            // What an earlier build's monitor left behind.
            let links = hub.home.home().join("links");
            fs::write(links.join("monitor.lock"), "pid 1").unwrap();
            let linked = [host.as_str(), "Linked", RELEASE, address.as_str()];
            let full = "p Pair  d Disconnect  e Edit";
            for monitor in [&mut first, &mut second] {
                row(monitor, &linked, full);
            }
            // The pairing's check link, then each monitor's own.
            says(&relay.home, "relay", "relay link up", 3);
            relay.wait_for(LINKED);

            // Disconnected in the second monitor's dialog: both links
            // close, after the pairing's check link closed so too.
            second.send("d").unwrap();
            let waiting = "p Pair  r Reconnect  e Edit";
            for monitor in [&mut first, &mut second] {
                row(monitor, &[&host, "Disconnected", RELEASE], waiting);
            }
            says(&relay.home, "relay", "disconnected by its user", 3);
            relay.wait_for(" Listening");
            assert_eq!(records(&hub)[0]["disconnected"], true);

            // Reconnected in the first monitor's dialog: both dial.
            first.send("r").unwrap();
            for monitor in [&mut first, &mut second] {
                row(monitor, &linked, full);
            }
            says(&relay.home, "relay", "relay link up", 5);
            let status = links.join("status");
            let kept = |extension: &str| {
                let entries = fs::read_dir(&status).unwrap();
                let named =
                    |entry: &fs::DirEntry| entry.file_name().to_string_lossy().ends_with(extension);
                entries.map(Result::unwrap).filter(named).count()
            };
            assert_eq!((kept(".json"), kept(".lock")), (2, 2), "one each");
            for monitor in [&mut first, &mut second] {
                close(monitor, " Links ");
                lists(monitor, &[&["local"], &[&host, RELAYED]]);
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
                close(monitor, " Links ");
                lists(monitor, &[&["local"]]);
            }
            relay.wait_for(" Listening");
            assert!(records(&hub).is_empty());
            let lock = fs::read_to_string(links.join("monitor.lock")).unwrap();
            assert_eq!(lock, "pid 1", "the leftover lock was written");
            assert!(!links.join("links-status.json").exists());
            // The test's own file has no private descriptor, which the
            // home's check at its end asks of every file.
            fs::remove_file(links.join("monitor.lock")).unwrap();
            hub.leave(first);
            hub.leave(second);
            assert_eq!(fs::read_dir(&status).unwrap().count(), 0, "both left");
            hub.finish();
            relay.stop();
        },
    );
}

/// STO-05 as rewritten (spec #705, M1): the store decides. An edit form
/// left open in one monitor while the relay is renamed in the other
/// writes only the address its user changed, so the rename stands, and
/// both monitors keep their links. An edit of a relay the other monitor
/// forgot meanwhile is refused as no longer remembered.
#[test]
fn sto_05_a_form_writes_only_what_changed_and_a_forgotten_relay_is_refused() {
    outside(
        "sto_05_a_form_writes_only_what_changed_and_a_forgotten_relay_is_refused",
        || {
            let Some(mut relay) = RelayHome::start(MODEL) else {
                return;
            };
            let hub = hub().unwrap();
            pair(&hub, &mut relay);
            silent(&hub.c2(&["m", "e", &host_name(), "--name", "yak"], ""));
            let address = relay.listen().to_string();
            let mut first = hub.monitor(MODEL);
            let mut second = hub.monitor(MODEL);
            for monitor in [&mut first, &mut second] {
                lists(monitor, &[&["yak", RELAYED]]);
                open(monitor);
                row(monitor, &["yak", "Linked", RELEASE, &address], "p Pair");
            }
            says(&relay.home, "relay", "relay link up", 3);

            // The second monitor's form opens on the name yak.
            second.send("e").unwrap();
            let opened = ["Name     yak".to_owned(), format!("Address  {address}")];
            let opened: Vec<_> = opened.iter().map(String::as_str).collect();
            in_box(&mut second, " Edit the relay ", &opened);
            // Meanwhile the first renames the relay.
            first.send("e").unwrap();
            in_box(&mut first, " Edit the relay ", &opened);
            first.send("\x7f\x7f\x7fox\r").unwrap();
            closed(&mut first, " Edit the relay ");
            row(&mut first, &["ox", "Linked"], "p Pair");
            assert_eq!(records(&hub)[0]["name"], "ox");

            // The second changes only the address, to another name of
            // the same loopback port.
            let port = relay.listen().port();
            let moved = format!("localhost:{port}");
            second.send("\t").unwrap();
            second.send("\x7f".repeat(address.chars().count())).unwrap();
            second.send(format!("{moved}\r")).unwrap();
            closed(&mut second, " Edit the relay ");
            for monitor in [&mut first, &mut second] {
                row(monitor, &["ox", "Linked", RELEASE, &moved], "p Pair");
            }
            let stored = records(&hub).remove(0);
            assert_eq!(
                (&stored["name"], &stored["address"]),
                (&json!("ox"), &json!(moved))
            );
            // Each monitor kept its link: nothing dialled the new address.
            assert_eq!(times(&relay.home, "relay", "relay link up"), 3);

            // The second's form is open when the first forgets the relay.
            second.send("e").unwrap();
            in_box(&mut second, " Edit the relay ", &["Name     ox"]);
            first.send("\x1b[3~").unwrap();
            in_box(&mut first, " Forget the relay ", &["Forget ox?"]);
            first.send("\x1b[C\r").unwrap();
            none_listed(&mut first);
            second.send("en\r").unwrap();
            in_box(
                &mut second,
                " Edit the relay ",
                &["this relay is no longer remembered"],
            );
            assert!(records(&hub).is_empty());
            close(&mut second, " Edit the relay ");
            none_listed(&mut second);
            relay.wait_for(" Listening");
            no_retired_files(&hub);
            for mut monitor in [first, second] {
                close(&mut monitor, " Links ");
                hub.leave(monitor);
            }
            relay.stop();
        },
    );
}

/// Waits until `c2 m l --json` lists the first relay with running
/// monitors that satisfy `done`, and gives that relay as listed.
fn monitors_until(hub: &Hub, done: impl Fn(&[Value]) -> bool) -> Value {
    let deadline = Instant::now() + TIMEOUT;
    loop {
        let first = listed(hub).remove(0);
        if done(first["monitors"].as_array().unwrap()) {
            return first;
        }
        assert!(Instant::now() < deadline, "listed as {first}");
        thread::sleep(Duration::from_millis(50));
    }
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
fn table_until(hub: &Hub, done: impl Fn(&[Vec<String>]) -> bool) -> String {
    let deadline = Instant::now() + TIMEOUT;
    loop {
        let table = hub.ran(&["m", "l"]);
        if done(&cells(&table)[1..]) {
            return table;
        }
        assert!(Instant::now() < deadline, "listed as {table}");
        thread::sleep(Duration::from_millis(50));
    }
}

/// The names of the files in `links`' status folder, sorted, but for a
/// write's temporary file.
fn status_files(links: &std::path::Path) -> Vec<String> {
    let entries = fs::read_dir(links.join("status")).unwrap();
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
/// checked against itself, never against an earlier one. A monitor killed
/// outright gives no row, and its files stay, `list` deleting nothing. A
/// relay its user disconnects is the store's one row, whatever runs. A
/// suspended monitor shows `Not responding` once its file is more
/// than 15 seconds old, and its state again once it runs. With every
/// monitor gone the store's row is left. A `links\links-status.json` and a
/// `links\monitor.lock` left by an earlier build are ignored.
#[test]
fn cmd_04_list_gives_a_row_for_each_running_monitor() {
    outside("cmd_04_list_gives_a_row_for_each_running_monitor", || {
        let Some(mut relay) = RelayHome::start(MODEL) else {
            return;
        };
        let hub = hub().unwrap();
        pair(&hub, &mut relay);
        let record = records(&hub).remove(0);
        let stored = json!({
            "name": host_name(),
            "state": null,
            "version": null,
            "address": relay.listen().to_string(),
            "last_linked_at": record["last_linked_at"],
            "fingerprint": fingerprint(record["relay_public_key"].as_str().unwrap()),
            "paired_at": record["paired_at"],
            "why": null,
            "monitors": [],
        });
        assert_eq!(listed(&hub).remove(0), stored);

        // What an earlier build's monitor, killed outright, left.
        let links = hub.home.home().join("links");
        let stale = json!({"version": 1, "relays": [{
            "relay_public_key": record["relay_public_key"],
            "state": "Linked",
            "release": "0.0.1",
        }]});
        fs::write(links.join("links-status.json"), stale.to_string()).unwrap();
        fs::write(links.join("monitor.lock"), "pid 1").unwrap();
        assert_eq!(listed(&hub).remove(0), stored);

        let mut quick = hub.monitor(MODEL);
        lists(&mut quick, &[&[RELAYED]]);
        let quick_pid = processes::one(&hub.package.folder, "climon2-monitor.exe");
        let slow = json!({"monitor": {
            "show_key_hints": false,
            // It waits an hour to dial again, so no slow machine sees it link
            // before the test is done with it.
            "limits": {"retry":
                {"initial_ms": 3_600_000, "cap_ms": 3_600_000, "jitter_percent": 0}},
        }});
        fs::write(hub.home.home().join("config.jsonc"), slow.to_string()).unwrap();
        let mut patient = hub.monitor(MODEL);
        lists(&mut patient, &[&[RELAYED]]);
        let linked =
            |monitor: &Value| monitor["state"] == "Linked" && monitor["version"] == RELEASE;
        let both = monitors_until(&hub, |monitors| {
            monitors.len() == 2 && monitors.iter().all(linked)
        });
        let pids: Vec<_> = both["monitors"]
            .as_array()
            .unwrap()
            .iter()
            .map(|monitor| monitor["pid"].as_u64().unwrap())
            .collect();
        assert!(pids[0] < pids[1], "by process ID: {both}");
        assert!(pids.contains(&u64::from(quick_pid)), "{both}");
        let other = pids.iter().find(|pid| **pid != u64::from(quick_pid));
        let patient_pid = u32::try_from(*other.unwrap()).unwrap();
        assert_eq!((&both["state"], &both["why"]), (&Value::Null, &Value::Null));
        for monitor in both["monitors"].as_array().unwrap() {
            assert_eq!(
                monitor["instance"].as_str().map(str::len),
                Some(32),
                "{both}"
            );
            assert_eq!(monitor["why"], Value::Null, "{both}");
        }

        let before = times(&relay.home, "relay", "relay link up");
        relay.restart(|| ());
        // The quick monitor links again; the patient one waits.
        says(&relay.home, "relay", "relay link up", before + 1);
        let mine = |monitors: &[Value], pid: u32| {
            monitors
                .iter()
                .find(|monitor| monitor["pid"] == u64::from(pid))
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
        let row = |pid: u32, state: &str, version: &str| {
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
        let pids_text: Vec<_> = pids.iter().map(u64::to_string).collect();
        assert_eq!(listed_pids, pids_text, "by process ID: {table}");
        for line in &lines[1..] {
            assert!(line.contains(&relay.listen().to_string()), "{table}");
        }

        climon2_test_term::end_process(quick_pid);
        drop(quick);
        let kept = status_files(&links);
        let one = monitors_until(&hub, |monitors| monitors.len() == 1);
        assert_eq!(one["monitors"][0]["pid"], u64::from(patient_pid), "{one}");
        assert_eq!(status_files(&links), kept, "list deleted a file");

        silent(&hub.c2(&["m", "d", &host_name()], ""));
        let marked = listed_as(&hub, json!("Disconnected"));
        assert_eq!(marked["why"], "disconnected", "{marked}");
        assert_eq!(marked["monitors"], json!([]), "{marked}");
        silent(&hub.c2(&["m", "r", &host_name()], ""));
        monitors_until(&hub, |monitors| monitors.len() == 1);

        processes::suspend(patient_pid);
        let silent_one = monitors_until(&hub, |monitors| {
            monitors.len() == 1 && monitors[0]["state"] == "Not responding"
        });
        assert_eq!(
            silent_one["monitors"][0]["version"],
            Value::Null,
            "{silent_one}"
        );
        processes::resume(patient_pid);
        monitors_until(&hub, |monitors| {
            monitors.len() == 1 && monitors[0]["state"] != "Not responding"
        });

        hub.leave(patient);
        monitors_until(&hub, <[Value]>::is_empty);
        let lock = fs::read_to_string(links.join("monitor.lock")).unwrap();
        assert_eq!(lock, "pid 1", "the leftover lock was written");
        let status = fs::read_to_string(links.join("links-status.json")).unwrap();
        assert_eq!(status, stale.to_string(), "the leftover status was written");
        // The test's own files have no private descriptor, which the
        // home's check at its end asks of every file.
        for leftover in ["monitor.lock", "links-status.json"] {
            fs::remove_file(links.join(leftover)).unwrap();
        }
        relay.stop();
    });
}

/// PAIR-09 (CM11-12): with no `--name`, a relay whose suggested name
/// another relay has is paired under the first free suffix, and the
/// command says so. A `--name` already in use, and a full store, fail with
/// 125 before anything is dialled.
#[test]
fn pair_09_the_command_takes_a_free_suffix_and_checks_before_dialling() {
    outside(
        "pair_09_the_command_takes_a_free_suffix_and_checks_before_dialling",
        || {
            let Some(mut first) = RelayHome::start(MODEL) else {
                return;
            };
            let mut second = RelayHome::start(MODEL).unwrap();
            let hub = hub().unwrap();
            let host = host_name();
            pair(&hub, &mut first);
            let pin = second.mint();
            let output = hub.c2(
                &["monitor", "pair", &second.listen().to_string()],
                &format!("{pin}\n"),
            );
            assert_eq!(output.status.code(), Some(0), "{output:?}");
            let said = String::from_utf8(output.stdout).unwrap();
            assert!(
                said.starts_with(&format!("paired with {host}-2 (key fingerprint ")),
                "{said}"
            );
            assert!(
                said.ends_with(&format!("): another relay is named {host}\n")),
                "{said}"
            );
            assert_eq!(records(&hub)[1]["name"], format!("{host}-2"));

            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            listener.set_nonblocking(true).unwrap();
            let address = listener.local_addr().unwrap().to_string();
            let named = hub.c2(&["m", "p", &address, "--name", &host], "12345678\n");
            refused(
                &named,
                &format!("climon2: error: another relay is already named {host}\n"),
            );
            let mut file = links_file(&hub.home, "relays.json").unwrap();
            let template = file["relays"][0].clone();
            let relays = file["relays"].as_array_mut().unwrap();
            for byte in 0..62_u8 {
                let mut filler = template.clone();
                filler["name"] = json!(format!("filler {byte}"));
                filler["relay_public_key"] = json!(format!("{byte:02x}").repeat(32));
                relays.push(filler);
            }
            // Written in place, so the file keeps its private descriptor.
            fs::write(
                hub.home.home().join("links").join("relays.json"),
                file.to_string(),
            )
            .unwrap();
            let full = hub.c2(&["monitor", "pair", &address], "12345678\n");
            refused(
                &full,
                "climon2: error: this monitor already remembers 64 relays\n",
            );
            assert!(listener.accept().is_err(), "nothing dialled the address");
            first.stop();
            second.stop();
        },
    );
}

/// PAIR-09 (owner decision, 2026-11-29): a relay that already remembers 64
/// hub monitors refuses a 65th that typed the right PIN with its own
/// reason, which `c2 monitor pair` gives with 125; nothing is remembered on
/// either side and the relay says so in its events. The relay's store is
/// filled in place while it is stopped, once a first pairing has made it,
/// so it keeps the private descriptor the relay gave it.
#[test]
fn pair_09_a_full_relay_refuses_with_a_reason_the_command_gives() {
    outside(
        "pair_09_a_full_relay_refuses_with_a_reason_the_command_gives",
        || {
            let Some(mut relay) = RelayHome::start(MODEL) else {
                return;
            };
            let (filler, hub) = (self::hub().unwrap(), self::hub().unwrap());
            pair(&filler, &mut relay);
            let store = relay.home.home().join("links").join("hub-monitors.json");
            relay.restart(|| {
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
                let stored = json!({"version": 1, "hold": false, "hub_monitors": remembered});
                fs::write(&store, format!("{stored}\n")).unwrap();
            });
            let pin = relay.mint();
            let address = relay.listen().to_string();
            let output = hub.c2(&["monitor", "pair", &address], &format!("{pin}\n"));
            refused(
                &output,
                &format!(
                    "climon2: error: the relay at {address} remembers too many hub monitors: \
                     forget one there\n"
                ),
            );
            assert!(
                links_file(&hub.home, "relays.json").is_none_or(|file| file["relays"] == json!([]))
            );
            relay.wait_for(
                "refused a pairing: this relay remembers 64 hub monitors; forget one first",
            );
            let remembered = links_file(&relay.home, "hub-monitors.json").unwrap();
            assert_eq!(remembered["hub_monitors"].as_array().unwrap().len(), 64);
            relay.stop();
        },
    );
}
