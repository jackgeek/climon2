//! #2408 (spec #2370): a packaged relay with a transport plugin, the plugin
//! stand-in, and a packaged hub monitor linked to it: the relay end of
//! TLK-13 at the Pair layer, and TLK-12 over an upgrade. Expectations come
//! from the spec's Link role and the relay's lifetime resolution (#194).
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use climon2_plugin_stand_in::{EVERYTHING, PluginStandIn, Run};
use serde_json::json;
use std::{fs, os::unix::fs::PermissionsExt};
use support::{
    Package,
    forker::Forker,
    library::install_second_release,
    pair::{RelayHome, StillLinks, hub_monitor_in, leave, lists, pair, rename, times},
    remote::{RELAYED, logged},
};

/// Turns the plugin `foo` on in `package`'s climon2 home.
fn with_transport(package: &Package, stand_in: &PluginStandIn) {
    let home = package.isolation.climon2_home();
    let plugins = home.join("plugins");
    fs::create_dir_all(&plugins).unwrap();
    fs::set_permissions(&plugins, fs::Permissions::from_mode(0o755)).unwrap();
    stand_in.install(&plugins, "foo", EVERYTHING);
    fs::write(home.join("config.toml"), "[relay]\ntransport = \"foo\"\n").unwrap();
}

/// The plugin's run `nth`, told the port of `relay`.
fn run_for(stand_in: &PluginStandIn, nth: usize, relay: &RelayHome) -> Run {
    let run = stand_in.wait_for_run(nth);
    let start = run.wait_for_message("start");
    let params = json!({"port": relay.listen().port(), "options": {}});
    assert_eq!(start["params"], params);
    run
}

/// TLK-13 (Pair, the relay end): the pair box gives the transport address
/// the plugin reported beside the listen address, and a hub monitor pairs
/// and links by the listen address as ever. The plugin's crash costs the
/// link nothing.
/// TLK-12 (Pair): an upgrade ends the plugin with the old relay and starts
/// it with the new one, on the port the relay kept.
#[test]
fn tlk_13_a_link_outlives_the_relays_transport_and_an_upgrade_starts_it_again() {
    let hub = Package::new();
    let stand_in = PluginStandIn::new();
    let links = StillLinks::new(&hub);
    let mut relay = RelayHome::start_private_after_with(
        |package| with_transport(package, &stand_in),
        &links.relay_hook(),
    );
    let run = run_for(&stand_in, 1, &relay);
    let addresses = json!([{"transport": "abc123.euw"}]);
    run.notify("state", &json!({"state": "up", "addresses": addresses}));
    relay.wait_for(" · foo abc123.euw · ");
    relay.wait_for(" transport foo: up at abc123.euw");
    relay.mint();
    relay.wait_for("│ Address abc123.euw (a hint)");
    relay.wait_for("│ Transport foo ");
    pair(&hub, &mut relay);
    rename(&hub, &["yak"]);
    let mut monitor = hub_monitor_in(&hub, json!({}), &links.monitor());
    lists(&mut monitor, &[&["yak", RELAYED]]);
    relay.wait_for(" Linked with ");

    // Pairing itself makes a link and ends it.
    let ended = times(&relay.package, "relay-", "relay link ended");
    run.crash();
    relay.wait_for(" · transport foo: restarting");
    lists(&mut monitor, &[&["yak", RELAYED]]);
    assert!(
        relay.row(0).starts_with(" Linked with "),
        "{}",
        relay.screen()
    );
    assert_eq!(times(&relay.package, "relay-", "relay link ended"), ended);

    // Until the release has run, a write of its executables in this
    // process fails fast (#1594).
    let mut forker = Forker::start();
    install_second_release(&relay.package);
    let again = run_for(&stand_in, 2, &relay);
    forker.stop();
    relay.wait_for(" transport foo: starting");
    links.redial(&hub);
    lists(&mut monitor, &[&["yak", RELAYED]]);
    let log = logged(&relay.package, "relay-");
    assert_eq!(log.matches("relay started").count(), 2, "{log}");

    leave(monitor);
    relay.press_stop();
    assert_eq!(relay.exited().0, 0);
    assert!(again.gone());
    let home = relay.package.isolation.climon2_home();
    stand_in.check(&[&home], &[], &[]);
    relay.finish();
    hub.assert_clean();
}
