//! The Pair layer of CMD-01, CMD-03, CMD-04, DLG-03, STO-05, STO-06 and the
//! command parts of PAIR-09 on Windows (#550; spec #488). Packaged hub
//! monitors link to packaged relays over loopback, with real session
//! daemons behind them, under the Windows Terminal model, and every change
//! is made by `c2 monitor` and its shortcut `c2 m`. Expectations are the
//! Unix suite's (`climon2-e2e`'s `commands`).
//!
//! cargo runs tests in a job that refuses breakaway, and so does the CI
//! runner, so each test runs again outside every job
//! (`climon2_test_term::rerun_outside`).
#![cfg(windows)]
// Each test binary uses part of it.
#[allow(dead_code)]
mod support;

use climon2_test_term::HostModel;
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
    hub::{Hub, lists, strip},
    pair::{RELAYED, RelayHome, fingerprint, host_name, links_file, outside, says, times},
    processes,
};

climon2_test_term::outside_relay!();

const MODEL: HostModel = HostModel::WindowsTerminal;
const LINKED: &str = " p Pair  c Cut the link  f Forget  s Stop";
/// What a hub monitor's strip says while another monitor holds the links.
const ELSEWHERE: &str = "○ another monitor holds this home's links: local sessions only";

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

/// How many links the relay has recorded.
fn links(relay: &RelayHome) -> usize {
    times(&relay.home, "relay", "linked to ")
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

/// STO-05 (ST13, D14): a second monitor in the same home shows local
/// sessions only and says that another monitor holds the links; once the
/// first exits, it takes them over and lists the relay's sessions too.
#[test]
fn sto_05_a_second_monitor_takes_the_links_over_once_the_first_exits() {
    outside(
        "sto_05_a_second_monitor_takes_the_links_over_once_the_first_exits",
        || {
            let Some(mut relay) = RelayHome::start(MODEL) else {
                return;
            };
            let hub = hub().unwrap();
            hub.local("local");
            pair(&hub, &mut relay);
            let mut first = hub.monitor(MODEL);
            lists(&mut first, &[&["local"], &[&host_name(), RELAYED]]);
            relay.wait_for(LINKED);
            // The pairing command's first link, then the first monitor's.
            let linked = 2;
            says(&relay.home, "relay", "linked to ", linked);

            let mut second = hub.monitor(MODEL);
            let told = |screen: &str| strip(screen).as_deref() == Some(ELSEWHERE);
            if second.wait_for_screen(TIMEOUT, told).is_err() {
                panic!("the second monitor's strip: {:?}", strip(&second.screen()));
            }
            lists(&mut second, &[&["local"]]);
            assert_eq!(links(&relay), linked, "the second monitor dialled");

            hub.leave(first);
            lists(&mut second, &[&["local"], &[&host_name(), RELAYED]]);
            says(&relay.home, "relay", "linked to ", linked + 1);
            assert_ne!(strip(&second.screen()).as_deref(), Some(ELSEWHERE));
            hub.leave(second);
            hub.finish();
            relay.stop();
        },
    );
}

/// CMD-04 (CM21-23) and STO-07 (ST7): `list` shows each relay's name,
/// state, release, address, last link and fingerprint, and `--json` adds
/// the pairing date and why a link is down. While a monitor holds the
/// links its state is live; with none, or with only a status file left by
/// a monitor killed outright, STATE and VERSION are `-`.
#[test]
fn cmd_04_list_trusts_live_state_only_while_a_monitor_holds_the_links() {
    outside(
        "cmd_04_list_trusts_live_state_only_while_a_monitor_holds_the_links",
        || {
            let Some(mut relay) = RelayHome::start(MODEL) else {
                return;
            };
            let hub = hub().unwrap();
            pair(&hub, &mut relay);
            let record = records(&hub).remove(0);
            let none = listed(&hub).remove(0);
            assert_eq!(
                none,
                json!({
                    "name": host_name(),
                    "state": null,
                    "version": null,
                    "address": relay.listen().to_string(),
                    "last_linked_at": record["last_linked_at"],
                    "fingerprint": fingerprint(record["relay_public_key"].as_str().unwrap()),
                    "paired_at": record["paired_at"],
                    "why": null,
                })
            );

            let mut monitor = hub.monitor(MODEL);
            lists(&mut monitor, &[&[RELAYED]]);
            let linked = listed_as(&hub, json!("Linked"));
            assert_eq!(linked["version"], env!("CARGO_PKG_VERSION"));
            assert_eq!(linked["why"], Value::Null);
            let table = hub.ran(&["m", "l"]);
            let lines: Vec<_> = table.lines().collect();
            assert!(
                lines[0].starts_with("NAME") && lines[0].ends_with("LAST LINKED  FINGERPRINT"),
                "{table}"
            );
            assert!(lines[1].contains("  Linked  "), "{table}");
            assert!(lines[1].contains(env!("CARGO_PKG_VERSION")), "{table}");

            silent(&hub.c2(&["m", "d", &host_name()], ""));
            let down = listed_as(&hub, json!("Disconnected"));
            assert_eq!(down["why"], "disconnected");
            silent(&hub.c2(&["m", "r", &host_name()], ""));
            relay.wait_for(LINKED);
            listed_as(&hub, json!("Linked"));

            let pid = processes::one(&hub.package.folder, "climon2-monitor.exe");
            climon2_test_term::end_process(pid);
            drop(monitor);
            assert!(
                links_file(&hub.home, "links-status.json").is_some(),
                "left behind"
            );
            let stale = listed(&hub).remove(0);
            assert_eq!(
                (&stale["state"], &stale["version"]),
                (&Value::Null, &Value::Null)
            );
            assert!(stale["last_linked_at"].as_u64() >= record["last_linked_at"].as_u64());
            relay.stop();
        },
    );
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
