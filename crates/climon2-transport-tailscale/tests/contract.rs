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
use serde_json::json;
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

/// Until #2419 and #2420 it says plainly that it sets up no path in the web
/// role and at the relay end.
#[test]
fn started_in_a_role_that_is_not_built_it_says_so() {
    let message = "this climon2 cannot set up a Tailscale path yet";
    let failed = json!({"jsonrpc": "2.0", "method": "state",
        "params": {"state": "failed", "code": "unsupported", "message": message}});
    let [web, relay, _] = checks::servings();
    for (hello, start) in [web, relay] {
        let opening = checks::opening(&hello, &start, json!({"program": checks::nowhere()}));
        let said = checks::exchange(&program, &opening);
        assert_eq!((said.len(), &said[2]), (3, &failed));
    }
}

/// A program looked for from the working directory is refused in every
/// role.
#[test]
fn a_program_that_is_no_full_path_is_bad_options() {
    for (hello, start) in checks::servings() {
        let options = json!({"program": "bin/tailscale"});
        let said = checks::exchange(&program, &checks::opening(&hello, &start, options));
        let error = json!({"code": -32000, "message": "program must be a full path",
            "data": {"code": "bad-options"}});
        assert_eq!(
            said[1..],
            [json!({"jsonrpc": "2.0", "id": 2, "error": error})]
        );
    }
}
