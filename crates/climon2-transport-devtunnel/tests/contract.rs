//! The plugin's program over pipes, with no host's code: the Contract layer
//! of FP-01, FP-02 and FP-03, the runs by hand of OUT-01, and DT-09's
//! options. The Plugin layer, with the host's real start code, is
//! `crates/climon2-plugin-host/tests/plugin/devtunnel.rs`.
#[path = "../../climon2-plugin-base/tests/checks/mod.rs"]
mod checks;

use checks::Shipped;
use climon2_plugin_base::Kind;
use climon2_provider_stand_in::{Program, ProviderStandIn};
use climon2_transport_devtunnel::PLUGIN;
use serde_json::{Value, json};
use std::process::Command;

/// Every option `devtunnel` has ever shipped, as it first shipped. A line
/// is added for a new one, and none is ever changed or removed.
const SHIPPED: &[Shipped] = &[
    Shipped {
        key: "program",
        kind: Kind::Text,
        narrows: false,
    },
    Shipped {
        key: "account",
        kind: Kind::Text,
        narrows: false,
    },
    Shipped {
        key: "allow_anonymous",
        kind: Kind::Flag,
        narrows: false,
    },
    Shipped {
        key: "label",
        kind: Kind::Text,
        narrows: false,
    },
];

fn program() -> Command {
    Command::new(env!("CARGO_BIN_EXE_climon2-transport-devtunnel"))
}

#[test]
fn fp_01_hello_agrees_with_the_metadata_file() {
    let file = include_str!("../climon2-transport-devtunnel.toml");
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
    let keys: Vec<_> = PLUGIN.options.iter().map(|option| option.key).collect();
    assert_eq!(keys, ["program", "account", "allow_anonymous", "label"]);
}

/// With Microsoft's program on `PATH`, no run by hand starts it.
#[test]
fn out_01_run_by_hand_it_does_nothing() {
    let folder = tempfile::tempdir().unwrap();
    let provider = ProviderStandIn::install(Program::Devtunnel, folder.path());
    let on_path = || {
        let mut command = program();
        command.env("PATH", folder.path());
        command
    };
    checks::does_nothing_by_hand(&on_path, "devtunnel");
    assert!(provider.calls().is_empty());
}

/// Until #2422 and #2423 it says plainly that it sets up no tunnel in the
/// web role and at the relay end.
#[test]
fn started_in_a_role_that_is_not_built_it_says_so() {
    let message = "this climon2 cannot set up a dev tunnel yet";
    let failed = json!({"jsonrpc": "2.0", "method": "state",
        "params": {"state": "failed", "code": "unsupported", "message": message}});
    let [web, relay, _] = checks::servings();
    for (hello, start) in [web, relay] {
        let opening = checks::opening(&hello, &start, json!({"program": checks::nowhere()}));
        let said = checks::exchange(&program, &opening);
        assert_eq!((said.len(), &said[2]), (3, &failed));
    }
}

/// What the plugin answers a `start` with `options`, in each role.
fn started(options: &Value) -> [Vec<Value>; 3] {
    checks::servings().map(|(hello, start)| {
        let mut options = options.clone();
        if options.get("program").is_none() {
            options["program"] = checks::nowhere();
        }
        let mut said = checks::exchange(&program, &checks::opening(&hello, &start, options));
        said.remove(0);
        said
    })
}

/// DT-09: an unknown option, a wrong type and a bad value are
/// `bad-options` in every role, naming the option, before any `state`.
#[test]
fn dt_09_an_option_that_is_unknown_mistyped_or_out_of_form_is_bad_options() {
    let long = "a".repeat(40);
    let label = "label must be 1 to 39 letters, digits, hyphens or underscores";
    for (options, says) in [
        (json!({"anonymous": true}), "unknown option anonymous"),
        (json!({"name": "work"}), "unknown option name"),
        (
            json!({"program": "bin/devtunnel"}),
            "program must be a full path",
        ),
        (
            json!({"program": ""}),
            "program must be text that is not empty",
        ),
        (
            json!({"account": true}),
            "account must be text that is not empty",
        ),
        (
            json!({"account": "gitlab"}),
            "account must be microsoft or github",
        ),
        (
            json!({"account": "GitHub"}),
            "account must be microsoft or github",
        ),
        (
            json!({"account": "-g"}),
            "account must be microsoft or github",
        ),
        (
            json!({"allow_anonymous": "yes"}),
            "allow_anonymous must be true or false",
        ),
        (json!({"label": 7}), "label must be text that is not empty"),
        (json!({"label": "work laptop"}), label),
        (json!({"label": "work.laptop"}), label),
        (json!({"label": "--all-labels"}), "unknown"),
        (json!({"label": "caf\u{e9}"}), label),
        (json!({"label": "a b"}), label),
        (json!({"label": long}), label),
        (
            json!({"label": "work-laptop", "account": "none"}),
            "account must be",
        ),
    ] {
        for said in started(&options) {
            if says == "unknown" {
                // Hyphens are a label's own: it never stands alone on a
                // command line.
                assert_eq!(said[0]["result"], json!({}), "{options}");
                continue;
            }
            let error = &said[0]["error"];
            assert_eq!(said.len(), 1, "{options}: {said:?}");
            assert_eq!(error["data"]["code"], "bad-options", "{options}");
            let message = error["message"].as_str().unwrap();
            assert!(message.starts_with(says), "{options}: {message}");
        }
    }
}

/// DT-09: each option's good values are taken in every role.
#[test]
fn dt_09_every_good_value_is_taken() {
    let longest = "a".repeat(39);
    for options in [
        json!({}),
        json!({"account": "microsoft"}),
        json!({"account": "github", "allow_anonymous": true}),
        json!({"allow_anonymous": false, "label": "Work_Laptop-2"}),
        json!({"label": "a"}),
        json!({"label": longest}),
    ] {
        for said in started(&options) {
            assert_eq!(said[0]["result"], json!({}), "{options}");
        }
    }
}
