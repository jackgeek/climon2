//! The plugin's program over pipes, with no host's code: the Contract layer
//! of FP-01, FP-02 and FP-03, and the runs by hand of OUT-01. The Plugin
//! layer, with the host's real start code, is
//! `crates/climon2-plugin-host/tests/first_party`.
#[path = "../../climon2-plugin-base/tests/checks/mod.rs"]
mod checks;

use checks::Shipped;
use climon2_plugin_base::Kind;
use climon2_provider_stand_in::{Program, ProviderStandIn};
use climon2_transport_tailscale::PLUGIN;
use serde_json::{Value, json};
use std::process::Command;

/// Every option `tailscale` has ever shipped, as it first shipped. A line
/// is added for a new one, and none is ever changed or removed.
const SHIPPED: &[Shipped] = &[
    Shipped {
        key: "program",
        kind: Kind::Text,
        narrows: false,
    },
    Shipped {
        key: "https_port",
        kind: Kind::Port,
        narrows: false,
    },
    Shipped {
        key: "funnel",
        kind: Kind::Flag,
        narrows: false,
    },
];

fn program() -> Command {
    Command::new(env!("CARGO_BIN_EXE_climon2-transport-tailscale"))
}

#[test]
fn fp_01_hello_agrees_with_the_metadata_file() {
    let file = include_str!("../climon2-transport-tailscale.toml");
    checks::hello_agrees_with_the_file(&program, &PLUGIN, file);
    assert!(file.starts_with("web = true\nlink = [\"hub\", \"relay\"]\n"));
}

#[test]
fn fp_02_it_takes_every_declared_option_and_no_other() {
    checks::takes_its_options_and_no_other(&program, &PLUGIN);
}

#[test]
fn fp_03_every_option_ever_shipped_is_still_there() {
    checks::keeps_every_option_ever_shipped(&PLUGIN, SHIPPED);
}

/// With Tailscale's program on `PATH`, no run by hand starts it.
#[test]
fn out_01_run_by_hand_it_does_nothing() {
    let folder = tempfile::tempdir().unwrap();
    let provider = ProviderStandIn::install(Program::Tailscale, folder.path());
    let on_path = || {
        let mut command = program();
        command.env("PATH", folder.path());
        command
    };
    checks::does_nothing_by_hand(&on_path, "tailscale");
    assert!(provider.calls().is_empty());
}

/// Until #2417 to #2420 it says plainly that it sets up no path, and
/// answers every relay so.
#[test]
fn started_it_says_that_it_cannot_serve_yet() {
    let message = "this climon2 cannot set up a Tailscale path yet";
    let failed = json!({"jsonrpc": "2.0", "method": "state",
        "params": {"state": "failed", "code": "unsupported", "message": message}});
    for (hello, start) in checks::servings() {
        let said = checks::exchange(&program, &checks::opening(&hello, &start, json!({})));
        assert_eq!((said.len(), &said[2]), (3, &failed));
    }
    let [_, _, (hello, start)] = checks::servings();
    let [hello, start] = checks::opening(&hello, &start, json!({}));
    let relay = json!({"relay": "5f0c", "address": "my-pc:7222", "label": "my box"});
    let resolve = json!({"jsonrpc": "2.0", "id": 3, "method": "resolve", "params": relay});
    let said: Vec<Value> = checks::exchange(&program, &[hello, start, resolve]);
    let error = json!({"code": -32000, "message": message, "data": {"code": "unsupported"}});
    assert_eq!(
        said[3..],
        [json!({"jsonrpc": "2.0", "id": 3, "error": error})]
    );
}
