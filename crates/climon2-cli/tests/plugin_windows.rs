//! WPLG-05 at the Monitor layer (#2441; spec #2370 "Windows"): the installed
//! hub monitor, run as `c2 m` from `pwsh`, starts a transport plugin that
//! reads its console's keyboard and writes to its console's screen, and so
//! does the plugin's child. Neither console is the monitor's. And TLK-12
//! beside the installed relay, which `climon2-relay/tests/transport.rs`
//! covers on Unix: a relay shows where its plugin says it is reached.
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
use climon2_test_term::{
    HostModel, HostSettings, JobShape, Options, Terminal, controlled_pwsh, rerun_outside,
};
use serde_json::{Value, json};
use std::fs;
use support::{
    Home, Package, enter,
    hub::{Hub, lists, shows},
    still::StillLinks,
    wait,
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

/// TLK-12: `c2 relay` starts the plugin its settings name, tells it the
/// port, shows its state and then the address it reports, and stops it with
/// itself.
fn tlk_12_a_relay_is_reached_through_its_plugin(model: HostModel) {
    let Some(pwsh) = controlled_pwsh() else {
        return;
    };
    let (package, home) = (Package::new(), Home::new());
    let plugins = home.home().join("plugins");
    fs::create_dir_all(&plugins).unwrap();
    let config = "[relay]\ntransport = \"foo\"\n";
    fs::write(home.home().join("config.toml"), config).unwrap();
    let stand_in = PluginStandIn::new();
    stand_in.install(&plugins, "foo", "link = [\"relay\"]\n");
    stand_in.next(Behaviour::exact().supporting(false, &["relay"]));

    let hosted = HostSettings {
        model,
        job: JobShape::None,
    };
    let shell = home.pwsh(&package, &pwsh, "OUTER");
    let mut terminal = Terminal::spawn_hosted(shell, 12, 100, Options::default(), hosted).unwrap();
    wait(&mut terminal, &home, "OUTER> ");
    enter(
        &mut terminal,
        "c2 relay --listen 127.0.0.1:0; \"OUTER-STATUS=$LASTEXITCODE\"",
    );
    wait(&mut terminal, &home, "remembered · transport foo: starting");
    let run = stand_in.wait_for_run(1);
    let port = &run.wait_for_message("start")["params"]["port"];
    wait(&mut terminal, &home, &format!("127.0.0.1:{port} · "));

    let addresses = json!([{"host": "relay.example", "port": 7222}]);
    run.notify("state", &json!({"state": "up", "addresses": addresses}));
    wait(&mut terminal, &home, " · foo relay.example:7222 · ");

    terminal.send("s").unwrap();
    wait(&mut terminal, &home, "OUTER-STATUS=0");
    assert!(run.gone(), "the plugin goes before the relay does");
    stand_in.check(&[], &[], &[]);
}

#[test]
fn tlk_12_a_relay_is_reached_through_its_plugin_under_windows_terminal() {
    if !rerun_outside() {
        tlk_12_a_relay_is_reached_through_its_plugin(HostModel::WindowsTerminal);
    }
}

#[test]
fn tlk_12_a_relay_is_reached_through_its_plugin_under_vs_code() {
    if !rerun_outside() {
        tlk_12_a_relay_is_reached_through_its_plugin(HostModel::VsCode);
    }
}
