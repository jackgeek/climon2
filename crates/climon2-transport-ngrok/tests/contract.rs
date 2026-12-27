//! The plugin's program over pipes, with no host's code: the Contract layer
//! of FP-01, FP-02 and FP-03, the runs by hand of OUT-01, and NG-03's
//! options. The Plugin layer, with the host's real start code, is
//! `crates/climon2-plugin-host/tests/plugin/ngrok.rs`.
#[path = "../../climon2-plugin-base/tests/checks/mod.rs"]
mod checks;

use checks::Shipped;
use climon2_plugin_base::Kind;
use climon2_provider_stand_in::{Program, ProviderStandIn};
use climon2_transport_ngrok::PLUGIN;
use serde_json::{Value, json};
use std::process::Command;

const fn shipped(key: &'static str, kind: Kind, narrows: bool) -> Shipped {
    Shipped { key, kind, narrows }
}

/// Every option `ngrok` has ever shipped, as it first shipped. A line is
/// added for a new one, and none is ever changed or removed.
const SHIPPED: &[Shipped] = &[
    shipped("program", Kind::Text, false),
    shipped("domain", Kind::Text, false),
    shipped("tcp_address", Kind::Text, false),
    shipped("allow_emails", Kind::Texts, true),
    shipped("public", Kind::Flag, false),
];

fn program() -> Command {
    Command::new(env!("CARGO_BIN_EXE_climon2-transport-ngrok"))
}

#[test]
fn fp_01_hello_agrees_with_the_metadata_file() {
    let file = include_str!("../climon2-transport-ngrok.toml");
    checks::hello_agrees_with_the_file(&program, &PLUGIN, file);
    assert!(file.starts_with("web = true\nlink = [\"relay\"]\n"));
}

#[test]
fn fp_02_it_takes_every_declared_option_and_no_other() {
    checks::takes_its_options_and_no_other(&program, &PLUGIN);
}

#[test]
fn fp_03_every_option_ever_shipped_is_still_there() {
    checks::keeps_every_option_ever_shipped(&PLUGIN, SHIPPED);
    let keys = PLUGIN.options.iter().map(|option| option.key);
    assert!(keys.eq(SHIPPED.iter().map(|option| option.key)));
}

/// With an `ngrok` on `PATH`, no run by hand starts it.
#[test]
fn out_01_run_by_hand_it_does_nothing() {
    let folder = tempfile::tempdir().unwrap();
    let provider = ProviderStandIn::install(Program::Ngrok, folder.path());
    let on_path = || {
        let mut command = program();
        command.env("PATH", folder.path());
        command
    };
    checks::does_nothing_by_hand(&on_path, "ngrok");
    assert!(provider.calls().is_empty());
}

/// FP-01: no host starts it at the hub end, which its metadata file does not
/// claim. One that did would hear so, for itself and for each relay.
#[test]
fn fp_01_it_has_no_hub_end() {
    let message = "a hub monitor dials an ngrok address without a plugin";
    let folder = tempfile::tempdir().unwrap();
    let provider = ProviderStandIn::install(Program::Ngrok, folder.path());
    let [_, _, (hello, start)] = checks::servings();
    let [hello, start] = checks::opening(&hello, &start, json!({"program": provider.path()}));
    let relay = json!({"relay": "r1", "address": "1.tcp.ngrok.io:12345", "label": "my box"});
    let resolve = json!({"jsonrpc": "2.0", "id": 3, "method": "resolve", "params": relay});
    let release = json!({"jsonrpc": "2.0", "method": "release", "params": {"relay": "r1"}});
    let said = checks::exchange(&program, &[hello, start, resolve, release]);
    let failed = json!({"jsonrpc": "2.0", "method": "state",
        "params": {"state": "failed", "code": "unsupported", "message": message}});
    let refused = json!({"jsonrpc": "2.0", "id": 3, "error":
        {"code": -32000, "message": message, "data": {"code": "unsupported"}}});
    assert_eq!(said[2..], [failed, refused]);
    assert!(provider.calls().is_empty());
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

fn long_name(length: usize) -> String {
    let labels = [&"a".repeat(63)[..]; 4].join(".");
    labels[labels.len() - length..].to_owned()
}

/// NG-03: a bad value and an unknown key are `bad-options` in every role,
/// naming the option, before any `state`.
#[test]
fn ng_03_an_option_that_is_unknown_mistyped_or_out_of_form_is_bad_options() {
    let refused = |options: Value, says: &str| {
        for said in started(&options) {
            let error = &said[0]["error"];
            assert_eq!(said.len(), 1, "{options}: {said:?}");
            assert_eq!(error["data"]["code"], "bad-options", "{options}");
            let message = error["message"].as_str().unwrap();
            assert!(message.starts_with(says), "{options}: {message}");
        }
    };
    for key in ["oauth_provider", "authtoken", "config"] {
        refused(json!({key: "google"}), &format!("unknown option {key}"));
    }
    refused(
        json!({"program": "bin/ngrok"}),
        "program must be a full path",
    );
    refused(json!({"public": "yes"}), "public must be true or false");
    for key in ["domain", "tcp_address"] {
        for value in [json!(""), json!(7), json!(["a.example"])] {
            refused(json!({key: value}), &format!("{key} must be text"));
        }
    }
    for value in [json!([]), json!("a@b.example"), json!(["a@b.example", ""])] {
        let says = "allow_emails must be a list of one text or more";
        refused(json!({"allow_emails": value}), says);
    }

    let long_label = format!("{}.example", "a".repeat(64));
    let too_long = format!("b{}", long_name(253));
    let not_names = [
        "example",
        "https://a.example",
        "a.example/",
        "a.example:443",
        "-a.example",
        "a-.example",
        "a..example",
        ".example",
        "a.example.",
        "*.a.example",
        "a_b.example",
        "a b.example",
        "caf\u{e9}.example",
        "a.example\n",
        "--url.example",
        &long_label,
        &too_long,
    ];
    let name = "domain must be a host name alone";
    let address = "tcp_address must be a host name and a port";
    let email = "allow_emails must be a list of plain email addresses";
    for not_a_name in not_names {
        refused(json!({"domain": not_a_name}), name);
        refused(json!({"tcp_address": format!("{not_a_name}:1")}), address);
        // The good one before it does not let it pass.
        let emails = json!(["ada@a.example", format!("ada@{not_a_name}")]);
        refused(json!({"allow_emails": emails}), email);
    }
    for port in [
        "", ":", ":0", ":01", ":+1", ":65536", ":1a", ":1:2", ":-1", ": 1",
    ] {
        let value = format!("a.example{port}");
        refused(json!({"tcp_address": value}), address);
    }
    let long_mailbox = format!("{}@a.example", "a".repeat(65));
    let long_email = format!("{}@{}", "a".repeat(64), long_name(190));
    for mailbox in [
        "@a.example",
        "a.example",
        "a@b@a.example",
        "a'b@a.example",
        "a\"b@a.example",
        "a\\b@a.example",
        "a b@a.example",
        "\u{e9}@a.example",
        "a\n@a.example",
        "a,b@a.example",
        &long_mailbox,
        &long_email,
    ] {
        refused(json!({"allow_emails": [mailbox]}), email);
    }
    refused(json!({"domain": "a.example", "tcp_address": "x"}), address);
}

/// NG-03: each option's good values are taken in every role.
#[test]
fn ng_03_every_good_value_is_taken() {
    let longest = long_name(253);
    let longest_email = format!("{}@{}", "a".repeat(64), long_name(189));
    for options in [
        json!({}),
        json!({"public": true}),
        json!({"public": false, "domain": "My-App1.ngrok.app"}),
        json!({"domain": longest}),
        json!({"tcp_address": "1.tcp.eu.ngrok.io:1"}),
        json!({"tcp_address": "a.example:65535", "public": true}),
        json!({"allow_emails": ["ada@a.example", "Bob.B_c%d+e-f1@b.c.example"]}),
        json!({"allow_emails": [longest_email]}),
    ] {
        for said in started(&options) {
            assert_eq!(said[0]["result"], json!({}), "{options}");
        }
    }
}
