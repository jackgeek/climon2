//! WPLG-05 at the Monitor layer (#2441; spec #2370 "Windows"): the installed
//! hub monitor, run as `c2 m` from `pwsh`, starts a transport plugin that
//! reads its console's keyboard and writes to its console's screen, and so
//! does the plugin's child. Neither console is the monitor's.
//!
//! cargo runs tests in a job that refuses breakaway, so each test runs again
//! outside every job (`climon2_test_term::rerun_outside`).
#![cfg(windows)]
// Each test binary uses part of it.
#[allow(dead_code)]
mod support;

use climon2_link_peers::{
    Advertisement, Session,
    stand_in::{StandInRelay, archive},
};
use climon2_plugin_stand_in::{Behaviour, EVERYTHING, PRIED, PluginStandIn, Resolve};
use climon2_test_term::{HostModel, rerun_outside};
use serde_json::{Value, json};
use std::fs;
use support::{
    hub::{Hub, lists, shows},
    still::StillLinks,
};

climon2_test_term::outside_relay!();

fn session() -> Advertisement {
    let mut id = [0x5e; 16];
    id[6] = 0x40;
    id[8] = 0x80;
    Advertisement::Session(Session {
        id,
        encoding: 1,
        command: b"yak-cmd".to_vec(),
        arguments: Vec::new(),
        working_directory: b"C:\\".to_vec(),
        depth: 1,
        created_at: *b"2026-12-27T09:30:00.000Z",
        release: "0.0.0-stand-in".to_owned(),
    })
}

/// Writes into the hub's one relay record that it is reached through the
/// plugin `foo`.
fn through_foo(hub: &Hub) {
    let mut file = hub.relays();
    file["relays"][0]["transport"] = Value::from("foo");
    let store = hub.home.home().join(r"links\relays.json");
    fs::write(store, file.to_string()).unwrap();
}

fn wplg_05_a_plugin_has_neither_the_users_keys_nor_the_monitors_screen(model: HostModel) {
    let Some(hub) = Hub::new(json!({})) else {
        return;
    };
    let still = StillLinks::new(archive());
    let relay = StandInRelay::advertising(vec![session()]);
    let address = relay.address();
    hub.paired(&address.to_string(), relay.pin(), "yak");
    through_foo(&hub);
    let stand_in = PluginStandIn::new();
    let plugins = hub.home.home().join("plugins");
    fs::create_dir(&plugins).unwrap();
    stand_in.install(&plugins, "foo", EVERYTHING);
    let offers = json!([{"host": address.ip().to_string(), "port": address.port()}]);
    let offers = Resolve::Candidates(offers);
    stand_in.next(Behaviour::exact().prying().with_child().resolving(offers));

    let mut monitor = hub.monitor_with(model, &still.monitor());
    lists(&mut monitor, &[&["yak", "yak-cmd"]]);
    let run = stand_in.wait_for_run(1);
    // The child says it runs once both have written to their screen and
    // read their keyboard.
    let child = run.wait_for_child();

    // The monitor takes every key: the search it is typed into finds the
    // session, and the line's end opens it.
    monitor.send("yak-cmd").unwrap();
    shows(&mut monitor, "yak-cmd");
    monitor.send("\r").unwrap();
    let opened = monitor.wait_for_screen(|screen| {
        let first = screen.lines().next().unwrap_or_default();
        first.contains("yak-cmd")
    });
    opened.unwrap();

    let pid = run.started().pid;
    let mut both = [pid, child.pid()];
    both.sort_unstable();
    assert_eq!(run.started().console.shared_with, [pid]);
    assert_eq!(child.console().shared_with, both);
    assert_eq!(
        [run.typed(), child.typed()],
        [const { Vec::<String>::new() }; 2]
    );
    let received = monitor.received();
    let written = received.windows(PRIED.len());
    assert_eq!(
        written.filter(|bytes| *bytes == PRIED.as_bytes()).count(),
        0
    );

    hub.leave(monitor);
    run.wait_until_gone();
    child.wait_until_gone();
    relay.finish();
    hub.finish();
    // No console of theirs had a window, and nothing of them is left.
    stand_in.check(&[], &[], &[]);
}

#[test]
fn wplg_05_a_plugin_has_neither_the_users_keys_nor_the_monitors_screen_under_windows_terminal() {
    if !rerun_outside() {
        wplg_05_a_plugin_has_neither_the_users_keys_nor_the_monitors_screen(
            HostModel::WindowsTerminal,
        );
    }
}

#[test]
fn wplg_05_a_plugin_has_neither_the_users_keys_nor_the_monitors_screen_under_vs_code() {
    if !rerun_outside() {
        wplg_05_a_plugin_has_neither_the_users_keys_nor_the_monitors_screen(HostModel::VsCode);
    }
}
