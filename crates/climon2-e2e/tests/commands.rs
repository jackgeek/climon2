//! #513 (spec #488): the Pair layer of CMD-01, CMD-03, CMD-04, DLG-03,
//! STO-05, STO-06, the hub monitor's side of STO-07, the command parts of
//! PAIR-09, and LOSS-08's address edit by command. Packaged hub monitors
//! link to packaged relays over loopback, with real session daemons behind
//! them, and every change is made by `c2 monitor` and its shortcut `c2 m`.
//! Expectations come from the command surface resolution (#478, items 6-23),
//! the storage resolution (#407, items 7 and 13-15), the links dialog
//! resolution (#474, items 9 and 15) and the keepalive resolution (#477,
//! item 11).
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use serde_json::{Value, json};
use std::{
    net::TcpListener,
    process::Output,
    thread,
    time::{Duration, Instant},
};
use support::{
    Package, TIMEOUT, kill_session,
    pair::{
        RelayHome, headless, host_name, hub_monitor, hub_monitor_with, leave, links_file, lists,
        pair, pair_piped, piped, says, strip, times,
    },
    scripted,
};

/// The headless session every relay home starts with.
const RELAYED: &str = "/bin/bash -c until";
const LINKED: &str = " p Pair  c Cut the link  f Forget  s Stop";
/// What a hub monitor's strip says while another monitor holds the links.
const ELSEWHERE: &str = "○ another monitor holds this home's links: local sessions only";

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
    times(&relay.package, "relay", "linked to ")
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
    let mut monitor = hub_monitor(&hub);
    lists(&mut monitor, &[&[&host, RELAYED]]);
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
    lists(&mut monitor, &[&["yak", RELAYED], &[&host, RELAYED]]);
    refused(
        &c2(&hub, &["m", "e", "yak", "--name", &host]),
        &format!("climon2: error: another relay is already named {host}\n"),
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
    let mut monitor = hub_monitor(&hub);
    pair(&hub, &mut relay);
    lists(&mut monitor, &[&[&host_name(), RELAYED]]);
    relay.wait_for(LINKED);
    // The pairing command's first link, then the monitor's.
    says(&relay.package, "relay", "linked to ", 2);
    leave(monitor);
    relay.stop();
    hub.assert_clean();
}

/// STO-05 (ST13, D14): a second monitor in the same home shows local
/// sessions only and says that another monitor holds the links; once the
/// first exits, it takes them over and lists the relay's sessions too.
#[test]
fn sto_05_a_second_monitor_takes_the_links_over_once_the_first_exits() {
    let hub = Package::new();
    let local = headless(
        &hub,
        &[
            "/bin/bash",
            "-c",
            r#"until [ "$SECONDS" -ge 120 ]; do sleep 0.1; done"#,
        ],
    );
    let mut relay = RelayHome::start();
    pair(&hub, &mut relay);
    let mut first = hub_monitor(&hub);
    lists(&mut first, &[&["local", RELAYED], &[&host_name(), RELAYED]]);
    relay.wait_for(LINKED);
    // The pairing command's first link, then the first monitor's.
    let linked = 2;
    says(&relay.package, "relay", "linked to ", linked);

    let mut second = hub_monitor(&hub);
    let told = |screen: &str| strip(screen).as_deref() == Some(ELSEWHERE);
    if second.wait_for_screen(TIMEOUT, told).is_err() {
        panic!("the second monitor's strip: {:?}", strip(&second.screen()));
    }
    lists(&mut second, &[&[RELAYED]]);
    assert_eq!(links(&relay), linked, "the second monitor dialled");

    leave(first);
    lists(
        &mut second,
        &[&["local", RELAYED], &[&host_name(), RELAYED]],
    );
    says(&relay.package, "relay", "linked to ", linked + 1);
    assert_ne!(strip(&second.screen()).as_deref(), Some(ELSEWHERE));
    leave(second);
    kill_session(&hub, &local);
    relay.stop();
    hub.assert_clean();
}

/// CMD-04 (CM21-23) and STO-07 (ST7): `list` shows each relay's name,
/// state, release, address, last link and fingerprint, and `--json` adds
/// the pairing date and why a link is down. While a monitor holds the
/// links its state is live; with none, or with only a status file left by
/// a monitor that was killed, STATE and VERSION are `-`.
#[test]
fn cmd_04_list_trusts_live_state_only_while_a_monitor_holds_the_links() {
    let hub = Package::new();
    let mut relay = RelayHome::start();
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
            "fingerprint": support::pair::fingerprint(record["relay_public_key"].as_str().unwrap()),
            "paired_at": record["paired_at"],
            "why": null,
        })
    );

    let mut monitor = hub_monitor(&hub);
    lists(&mut monitor, &[&[RELAYED]]);
    let linked = listed_as(&hub, json!("Linked"));
    assert_eq!(linked["version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(linked["why"], Value::Null);
    let output = c2(&hub, &["m", "l"]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let table = String::from_utf8(output.stdout).unwrap();
    let lines: Vec<_> = table.lines().collect();
    assert!(
        lines[0].starts_with("NAME") && lines[0].ends_with("LAST LINKED  FINGERPRINT"),
        "{table}"
    );
    assert!(lines[1].contains("  Linked  "), "{table}");
    assert!(lines[1].contains(env!("CARGO_PKG_VERSION")), "{table}");

    silent(&c2(&hub, &["m", "d", &host_name()]));
    let down = listed_as(&hub, json!("Disconnected"));
    assert_eq!(down["why"], "disconnected");
    silent(&c2(&hub, &["m", "r", &host_name()]));
    relay.wait_for(LINKED);
    listed_as(&hub, json!("Linked"));

    let pid = hub.pid_of("climon2-monitor");
    nix::sys::signal::kill(
        nix::unistd::Pid::from_raw(pid),
        nix::sys::signal::Signal::SIGKILL,
    )
    .unwrap();
    monitor.wait_exit(TIMEOUT).unwrap();
    assert!(
        links_file(&hub, "links-status.json").is_some(),
        "left behind"
    );
    let stale = listed(&hub).remove(0);
    assert_eq!(
        (&stale["state"], &stale["version"]),
        (&Value::Null, &Value::Null)
    );
    assert!(stale["last_linked_at"].as_u64() >= record["last_linked_at"].as_u64());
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
    let slow = json!({"limits": {"retry":
        {"initial_ms": 30000, "cap_ms": 30000, "jitter_percent": 0}}});
    let mut monitor = hub_monitor_with(&hub, slow);
    lists(&mut monitor, &[&[RELAYED]]);
    relay.wait_for(LINKED);
    // The pairing command's first link, then the monitor's.
    let linked = 2;
    says(&relay.package, "relay", "linked to ", linked);
    relay.restart(|_| ());
    says(&hub, "monitor", "why=\"relay stopping\"", 1);

    let edited = Instant::now();
    let named = format!("localhost:{}", relay.listen().port());
    silent(&c2(&hub, &["m", "e", &host_name(), "--address", &named]));
    relay.wait_for(LINKED);
    says(&relay.package, "relay", "linked to ", linked + 1);
    let waited = edited.elapsed();
    assert!(waited < Duration::from_secs(15), "{waited:?}");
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
    let host = host_name();
    let (mut first, mut second) = (RelayHome::start(), RelayHome::start());
    pair(&hub, &mut first);
    let pin = second.mint();
    let output = pair_piped(&hub, &second.listen().to_string(), &format!("{pin}\n"), &[]);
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
