//! #1392 (spec #1300): the settings that the web monitor shares with the
//! TUI monitor, at the Web layer: the packaged web monitor and a browser
//! stand-in, with no browser. The scenario is WCMD-10 of the web monitor
//! acceptance documents (`docs/for-humans/behaviour/web-monitor/`). Every
//! expectation is written here from that row, the web view preferences page
//! and the web view protocol. What a session's copy is held to is
//! WCLIP-05's (`web_clipboard.rs`).

#[cfg(unix)]
#[allow(dead_code)]
mod support;
#[cfg(windows)]
#[allow(dead_code)]
#[path = "windows/mod.rs"]
mod support;

use climon2_test_term::browser_signin::Socket;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use support::{
    Package,
    web::{next, pair, unhurried},
};

#[cfg(windows)]
climon2_test_term::console_interrupter!();

/// Every shared setting, with another value than its default.
const SHARED: &str = "client.escape_prefix = \"Ctrl+G\"\n\
     client.take_control_key = \"Y\"\n\
     tui.keys.mode = \"prefixed\"\n\
     tui.show_key_hints = false\n\
     monitor.limits.payload.clipboard_kib = 64\n";

/// Settings of `tui` that are the TUI's alone, of each of its tables. That
/// the web monitor is given none of them, nor a later one, is held for the
/// whole registry in `climon2-core/tests/config_registry.rs`.
const OTHERS: &str = "tui.show_tips = false\n\
     tui.animations = false\n\
     tui.color = \"never\"\n\
     tui.chrome_dimensions.session_drawer.small.width = 40\n\
     tui.animation_ms.toast_hold = 4000\n\
     tui.toast.position = \"top-left\"\n\
     tui.status_bar.items = [{ item = \"error\" }]\n\
     tui.theme.status.idle = { color = \"#123456\" }\n";

/// The messages of a web view that hold what the settings decide.
const SETTLED: [&str; 3] = ["setup", "bindings", "preferences"];

/// What `view` is told of the settings as it connects, by the messages'
/// types. Who the web view is, which is another at each pairing, is left
/// out.
fn told(view: &mut Socket) -> BTreeMap<String, Value> {
    let mut told = BTreeMap::new();
    while told.len() < SETTLED.len() {
        let message = view.message();
        let kind = message["type"].as_str().unwrap().to_owned();
        if SETTLED.contains(&kind.as_str()) {
            told.insert(kind, message);
        }
    }
    let setup = told.get_mut("setup").unwrap().as_object_mut().unwrap();
    for who in ["browser", "address"] {
        assert!(setup.remove(who).is_some(), "{who}");
    }
    told
}

/// What a web view is told of the settings when `config` is the web
/// monitor's `config.toml`.
fn told_with(package: &Package, config: &str) -> BTreeMap<String, Value> {
    let web = unhurried(package, config);
    let told = told(&mut pair(package, &web, "Phone").view());
    web.stopped();
    told
}

/// The keys of Take control in a `bindings` message.
fn take_control(bindings: &Value) -> &Value {
    let mut commands = bindings["commands"].as_array().unwrap().iter();
    let found = commands.find(|command| command["id"] == "session.take_control");
    &found.expect("Take control")["keys"]
}

/// WCMD-10 (C23-24, CL19): each shared setting reaches a web view, and with
/// other settings of `tui` set it is told what it is told with none.
#[test]
fn wcmd_10_a_web_view_follows_the_shared_settings_and_no_other_of_the_tui() {
    let package = Package::new();
    let plain = told_with(&package, "");
    assert_eq!(plain["bindings"]["prefix"], "Ctrl+5");
    assert_eq!(plain["bindings"]["take_control"], "T");
    assert_eq!(plain["preferences"]["key_mode"], "direct");
    assert_eq!(plain["setup"]["show_key_hints"], true);
    let megabyte = json!({ "clipboard_bytes": 1_048_576 });
    assert_eq!(plain["setup"]["limits"], megabyte);

    let shared = told_with(&package, SHARED);
    assert_eq!(shared["bindings"]["prefix"], "Ctrl+G");
    assert_eq!(shared["bindings"]["take_control"], "Y");
    let key = json!([{ "key": "Y", "source": "settings", "warnings": [] }]);
    assert_eq!(take_control(&shared["bindings"]), &key);
    assert_eq!(shared["preferences"]["key_mode"], "prefixed");
    assert_eq!(shared["setup"]["show_key_hints"], false);
    let limits = json!({ "clipboard_bytes": 65_536 });
    assert_eq!(shared["setup"]["limits"], limits);

    assert_eq!(told_with(&package, OTHERS), plain);
    package.isolation.assert_clean();
}

/// WCMD-10 (C23): the key mode setting is the one that web views start in.
/// Once the user chose one, that holds, whatever the setting says later.
#[test]
fn wcmd_10_a_chosen_key_mode_outlives_the_setting() {
    const PREFIXED: &str = "tui.keys.mode = \"prefixed\"";
    let package = Package::new();
    let web = unhurried(&package, PREFIXED);
    let mut view = pair(&package, &web, "Phone").view();
    assert_eq!(told(&mut view)["preferences"]["key_mode"], "prefixed");
    let set = r#"{"type":"preference_set","id":1,"name":"key_mode","value":"direct"}"#;
    view.say(set);
    let result = std::iter::repeat_with(|| next(&mut view))
        .take(60)
        .find(|message| message["type"] == "result");
    assert_eq!(result.expect("a result")["error"], Value::Null);
    web.stopped();
    let again = told_with(&package, PREFIXED);
    assert_eq!(again["preferences"]["key_mode"], "direct");
    package.isolation.assert_clean();
}
