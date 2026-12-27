//! TS-02 and TS-03 joined (spec #2370): a packaged relay and a packaged hub
//! monitor, each with climon2's own `tailscale` plugin, meet at the address
//! the relay's plugin reports. Only the `tailscale` program is a stand-in,
//! one for each machine: it forwards nothing, so the hub's machine sees the
//! relay's at a loopback address, where the relay listens.
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use climon2_provider_stand_in::{Call, Program, ProviderStandIn, Script};
use serde_json::json;
use std::{
    fs,
    path::{Path, PathBuf},
};
use support::{
    Package,
    pair::{RelayHome, StillLinks, hub_monitor_in, leave, links_file, lists, piped, rename},
    remote::RELAYED,
};

/// The relay's machine in the scripted tailnet.
const MACHINE: &str = "my-laptop.tail0a1b2.ts.net";

/// The text of a script of the plugin's own tests.
fn scripted(name: &str) -> String {
    let packages = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let scripts = packages.join("climon2-transport-tailscale/tests/scripts");
    fs::read_to_string(scripts.join(format!("{name}.json"))).unwrap()
}

/// A `tailscale` in `folder`, signed in and running, that says `status`.
fn tailscale(folder: &Path, status: &str) -> ProviderStandIn {
    fs::create_dir(folder).unwrap();
    let provider = ProviderStandIn::install(Program::Tailscale, folder);
    let answers = [
        (&["version"][..], scripted("version")),
        (&["status", "--json"], status.to_owned()),
        (&["serve"], scripted("serve")),
    ];
    for (words, script) in answers {
        provider.answer(words, Script::parse(&script).unwrap());
    }
    provider
}

/// Has the plugin in `package`'s climon2 home drive `provider`.
fn drives(package: &Package, provider: &ProviderStandIn) -> PathBuf {
    let home = package.isolation.climon2_home();
    fs::create_dir_all(&home).unwrap();
    let options = format!("program = \"{}\"\n", provider.path().display());
    fs::write(home.join("transport-tailscale.toml"), options).unwrap();
    home
}

/// Every run of `provider` that was asked to serve, the oldest first.
fn serves(provider: &ProviderStandIn) -> Vec<Call> {
    let mut calls = provider.calls();
    calls.retain(|call| call.arguments()[0] == "serve");
    calls
}

/// TS-02 and TS-03 (Pair): a relay on loopback has Tailscale forward its
/// port and shows its machine's tailnet name. A hub monitor pairs with that
/// address, which only its own plugin can turn into one to dial, and lists
/// the relay's session. The forward ends with the relay.
#[test]
fn ts_03_a_hub_monitor_links_at_the_address_the_relays_tailscale_reports() {
    let folder = tempfile::tempdir().unwrap();
    let folder = fs::canonicalize(folder.path()).unwrap();
    let running = scripted("status-running");
    let relays = tailscale(&folder.join("relay"), &running);
    let near = running.replace("100.64.0.5", "127.0.0.1");
    assert_ne!(near, running);
    let hubs = tailscale(&folder.join("hub"), &near);

    let hub = Package::new();
    drives(&hub, &hubs);
    let links = StillLinks::new(&hub);
    let mut relay = RelayHome::start_private_after_with(
        |package| {
            let home = drives(package, &relays);
            fs::write(
                home.join("config.toml"),
                "relay.transport = \"tailscale\"\n",
            )
            .unwrap();
        },
        &links.relay_hook(),
    );
    let port = relay.listen().port();
    let address = format!("{MACHINE}:{port}");
    relay.wait_for(&format!(" transport tailscale: up at {address}"));
    // The last one is what serves: the plugin runs on the system's clock, and
    // on a slow machine it may have given up on one before it.
    let serve = serves(&relays).pop().unwrap();
    let forward = [
        "serve".to_owned(),
        format!("--tcp={port}"),
        format!("tcp://127.0.0.1:{port}"),
    ];
    assert_eq!(serve.arguments(), forward);

    let pin = relay.mint();
    relay.wait_for(&format!("│ Address {address} (a hint)"));
    let args = ["monitor", "pair", &address, "--transport", "tailscale"];
    let paired = piped(&hub, &args, &format!("{pin}\n"), &[]);
    assert_eq!(paired.status.code(), Some(0), "{paired:?}");
    let record = &links_file(&hub, "relays.json").unwrap()["relays"][0];
    assert_eq!(record["address"], address);
    assert_eq!(record["transport"], "tailscale");

    rename(&hub, &["yak"]);
    let mut monitor = hub_monitor_in(&hub, json!({}), &links.monitor());
    lists(&mut monitor, &[&["yak", RELAYED]]);
    relay.wait_for(" Linked with ");
    assert_eq!(serve.end(), None);

    leave(monitor);
    relay.press_stop();
    assert_eq!(relay.exited().0, 0);
    for serve in serves(&relays) {
        serve.wait_for_end();
        assert_eq!(serve.arguments(), forward);
    }
    assert!(serves(&hubs).is_empty());
    relay.finish();
    hub.assert_clean();
}
