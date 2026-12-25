//! #1391 (spec #1300): the keys of the commands and what can run, at the
//! Web layer: the packaged web monitor and browser stand-ins, with no
//! browser. The scenario is WKEY-04 of the web monitor acceptance documents
//! (`docs/for-humans/behaviour/web-monitor/`), as far as it is built, and
//! what a web view is told for WKEY-06, whose layer is Page. Every
//! expectation is written here from those rows, the keyboard design and the
//! web view protocol.
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use climon2_test_term::{browser_signin::Socket, give_up, web::lines};
use nix::sys::signal::Signal;
use serde_json::{Value, json};
use std::fs;
use support::{
    Package,
    remote::{VIEWED_ELSEWHERE, finish, watched},
    view::Page,
    web::{pair, unhurried},
};

/// The most messages that `view` is told before the one that a test is for.
const PASSED: usize = 60;

/// The next message of the type `kind` that `view` is told.
fn told(view: &mut Socket, kind: &str) -> Value {
    let mut messages = std::iter::repeat_with(|| view.message()).take(PASSED);
    let found = messages.find(|message| message["type"] == kind);
    found.unwrap_or_else(|| panic!("no {kind} came"))
}

/// The keys of the command `id` in a `bindings` message, by their names.
fn keys<'a>(bindings: &'a Value, id: &str) -> Vec<&'a Value> {
    let mut commands = bindings["commands"].as_array().unwrap().iter();
    let command = commands.find(|command| command["id"] == id).unwrap();
    let keys = command["keys"].as_array().unwrap().iter();
    keys.map(|key| &key["key"]).collect()
}

/// Why the command `id` cannot run, in an `availability` message. Null
/// when it can.
fn why<'a>(availability: &'a Value, id: &str) -> &'a Value {
    let mut commands = availability["commands"].as_array().unwrap().iter();
    let command = commands.find(|command| command["id"] == id);
    command.map_or(&Value::Null, |command| &command["reason"])
}

/// #1396 (WKEY-06): a web view is told each command by the name that the
/// monitor library gives it, with the session that it acts on. The two that
/// move between the areas of the page are among them, with fixed keys.
#[test]
fn a_web_view_is_told_the_commands_by_their_names() {
    let package = Package::new();
    let web = unhurried(&package, "");
    let browser = pair(&package, &web, "Phone");
    let bindings = told(&mut browser.view(), "bindings");
    let commands = bindings["commands"].as_array().unwrap();
    for (id, name, session) in [
        ("focus.next", "Focus next area", Value::Null),
        ("focus.previous", "Focus previous area", Value::Null),
        ("session.delete", "Delete session", json!("target")),
        ("session.take_control", "Take control", json!("target")),
        (
            "session.send_prefix",
            "Send prefix to session",
            json!("selected"),
        ),
        ("exit", "Exit the monitor", Value::Null),
        ("chrome.toggle", "Toggle chrome", Value::Null),
    ] {
        let command = commands.iter().find(|command| command["id"] == id);
        let command = command.unwrap_or_else(|| panic!("no {id}"));
        assert_eq!(command["name"], name);
        assert_eq!(command["session"], session, "{id}");
        if id.starts_with("focus.") {
            assert_eq!(command["keys"][0]["source"], "fixed", "{id}");
        }
    }
}

/// WKEY-04: with a damaged entry in the saved key bindings file the web
/// monitor starts, says so once on its terminal, records it once, and tells
/// its web views. The entry is ignored and the others hold.
#[test]
fn wkey_04_a_damaged_entry_is_said_and_refuses_no_start() {
    let package = Package::new();
    let saved = "version = 1\n[bindings]\nexit = \"Hyper+X\"\npalette = \"Ctrl+Y\"\n";
    let home = package.isolation.climon2_home();
    fs::write(home.join("keybindings.toml"), saved).unwrap();
    let web = unhurried(&package, "");
    let browser = pair(&package, &web, "Phone");
    let bindings = told(&mut browser.view(), "bindings");
    let notice =
        "Saved key bindings: exit: invalid key string \"Hyper+X\"; using defaults for exit";
    assert_eq!(bindings["notice"], notice);
    assert_eq!(bindings["prefix"], "Ctrl+5");
    assert_eq!(keys(&bindings, "exit"), ["X"]);
    assert_eq!(keys(&bindings, "palette"), ["Ctrl+Y"]);
    // The key that the user gave to another command.
    assert_eq!(keys(&bindings, "clipboard.copy"), [""; 0]);
    let log = web.log_file();
    let printed = web.stop(Signal::SIGTERM);
    let printed = lines(&[printed.stdout, printed.stderr].concat());
    let said = printed.iter().filter(|line| line.ends_with(notice));
    assert_eq!(said.count(), 1, "{printed:?}");
    let log = fs::read_to_string(log).unwrap();
    assert_eq!(log.matches("saved key bindings not used").count(), 1);
}

/// The latest `availability` that `page` was told, once it was told one: a
/// ping can be answered before a new web view is told its state.
fn latest(page: &mut Page) -> Value {
    give_up::wait_for("the page to be told what can run", || {
        page.caught_up();
        let told = page.texts.iter().rev();
        let mut told = told.map(|text| serde_json::from_str::<Value>(text).unwrap());
        told.find(|message| message["type"] == "availability")
    })
}

/// Waits until `page` is told that Take control cannot run for `reason`:
/// null when it can. Gives all that it was told then.
fn takes_control(page: &mut Page, reason: &Value) -> Value {
    give_up::wait_for("the page to be told whether it can take control", || {
        let told = latest(page);
        (why(&told, "session.take_control") == reason).then_some(told)
    })
}

/// #1391 (WKEY-06, WSEL-09): what can run is each web view's own. With no session
/// selected no command about one can. The web view whose session another
/// one took can take control, and the one that holds it cannot.
#[test]
fn each_web_view_is_told_what_can_run_there() {
    let package = Package::new();
    let alpha = watched(&package, "Alpha");
    let web = unhurried(&package, "");
    let browser = pair(&package, &web, "Phone");
    let mut first = Page::open(&browser, 120, 40);
    let mut second = Page::open(&browser, 90, 20);
    for page in [&mut first, &mut second] {
        let none = latest(page);
        assert_eq!(why(&none, "session.delete"), "No session selected");
        assert_eq!(why(&none, "session.take_control"), "No session selected");
        assert_eq!(why(&none, "sessions.next"), &Value::Null);
        for never in ["exit", "chrome.toggle"] {
            assert!(why(&none, never).is_string(), "{none}");
        }
    }
    let shown = json!("Only on the take control screen");
    for page in [&mut first, &mut second] {
        assert_eq!(page.selects(1, &alpha), Value::Null);
        let holds = takes_control(page, &shown);
        assert_eq!(why(&holds, "session.delete"), &Value::Null);
    }
    assert_eq!(first.loses(&alpha), VIEWED_ELSEWHERE);
    let lost = takes_control(&mut first, &Value::Null);
    assert_eq!(why(&lost, "session.delete"), &Value::Null);
    assert!(why(&lost, "exit").is_string());
    assert_eq!(web.stop(Signal::SIGTERM).status.code(), Some(143));
    finish(&package);
    package.assert_clean();
}
