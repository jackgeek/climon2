//! #1356 (spec #1300): the list of paired browsers and renaming one, at
//! the Web layer: the packaged web monitor, the packaged `c2 web list` and
//! `c2 web edit` and browser stand-ins, with no browser. The scenarios are
//! WCMD-04, without its notifications and its revoking, WREV-05 and
//! WREV-06 of the web monitor acceptance documents
//! (`docs/for-humans/behaviour/web-monitor/`). Every expectation is
//! written here from those rows, from resolutions #236 (item 15), #1132
//! (items 2, 14 to 17, 19 and 20) and #1142 (items 2, 3, 5, 11 and 13),
//! and from the protocol's pages of `browsers`, `browser_rename` and
//! `list`, never taken from the code under test. Nothing here needs time
//! to pass.
//!
//! What the page shows of the list is the Page layer's, with the Settings
//! panel. Whether a browser has notifications on is not listed yet.
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use climon2_test_term::{
    browser_pairing::Browser,
    browser_passkey::Device,
    browser_signin::{PONG_MESSAGE, Socket},
    web::{WebMonitor, lines},
};
use nix::sys::signal::Signal;
use serde_json::{Value, json};
use std::process::Output;
use support::{
    Package,
    library::archive,
    scripted,
    web::{c2, pair, paired, quiet, unhurried},
};

/// What a web view is told after its `hello`, in this order.
const FIRST: [&str; 7] = [
    "setup",
    "monitor",
    "sessions",
    "selection",
    "preferences",
    "browsers",
    "pairing",
];

/// The next message of `view`, whatever it is but the list of relays,
/// which is no part of these scenarios, and a `ping` on a release
/// archive's clock, which is answered as a page does.
fn told(view: &mut Socket) -> Value {
    loop {
        let message = view.message();
        if message["type"] == "relays" {
            continue;
        }
        if !archive() || message["type"] != "ping" {
            return message;
        }
        view.say(PONG_MESSAGE);
    }
}

/// A web view of `browser` that has read everything it is told at first:
/// the web view, and its `browsers` message.
fn opened(browser: &Browser) -> (Socket, Value) {
    let mut view = browser.view();
    let first = FIRST.map(|_| told(&mut view));
    assert_eq!(first.clone().map(|message| message["type"].clone()), FIRST);
    (view, first[5].clone())
}

/// The next `browsers` message of `view` in which `holds`: each one
/// before it is a `browsers` message too, since the list changes once
/// for each thing that happens and nothing else is due.
fn listed(view: &mut Socket, what: &str, holds: impl Fn(&Value) -> bool) -> Value {
    for _ in 0..8 {
        let message = told(view);
        assert_eq!(message["type"], "browsers", "{what}: {message}");
        if holds(&message) {
            return message;
        }
    }
    panic!("{what}: the list never said so");
}

/// The object of the browser called `name` in `list`, a `browsers` message
/// or what `c2 web list -j` printed.
fn row<'a>(list: &'a Value, name: &str) -> &'a Value {
    let rows = list["browsers"].as_array().expect("browsers");
    let mut named = rows.iter().filter(|row| row["name"] == name);
    let row = named
        .next()
        .unwrap_or_else(|| panic!("no {name} in {list}"));
    assert!(named.next().is_none(), "two {name} in {list}");
    row
}

/// How many web views `list` says the browser called `name` has.
fn views(list: &Value, name: &str) -> u64 {
    row(list, name)["views"].as_u64().expect("a count")
}

/// `c2 web <args>`, run as a script runs it.
fn web(package: &Package, args: &[&str]) -> Output {
    let args: Vec<&str> = ["web"].into_iter().chain(args.iter().copied()).collect();
    scripted(package, "c2", &args)
}

/// What a `done` command printed, which succeeded and said nothing on
/// stderr.
fn printed(done: &Output) -> String {
    assert_eq!(done.status.code(), Some(0), "{done:?}");
    assert!(done.stderr.is_empty(), "{done:?}");
    String::from_utf8(done.stdout.clone()).expect("UTF-8 on stdout")
}

/// What a failed command said on stderr, after the climon2 error code. It
/// printed nothing else.
fn refusal(failed: &Output) -> String {
    assert_eq!(failed.status.code(), Some(125), "{failed:?}");
    assert!(failed.stdout.is_empty(), "{failed:?}");
    String::from_utf8(failed.stderr.clone()).expect("UTF-8 on stderr")
}

/// What `c2 web list -j` printed: one line of JSON.
fn json_list(package: &Package) -> Value {
    let printed = printed(&web(package, &["list", "-j"]));
    assert_eq!(printed.lines().count(), 1, "{printed}");
    serde_json::from_str(&printed).expect("JSON")
}

/// The object that a list holds for `browser`, which the file of paired
/// browsers has as `entry`, called `name` at `address`, with `views` web
/// views since `since`: exactly the fields of the protocol's page.
fn entry(browser: &Browser, [name, address]: [&str; 2], file: &Value, live: (u64, Value)) -> Value {
    assert_eq!(file["name"], name);
    let paired = file["paired"].as_u64().expect("a pairing date");
    assert!(paired > 0);
    json!({
        "id": browser.browser_id(),
        "name": name,
        "address": address,
        "paired": paired,
        "last_used": file.get("used").unwrap_or(&file["paired"]),
        "views": live.0,
        "since": live.1,
    })
}

/// `entry` as a web view is told it: with what the web monitor holds of
/// the browser's notifications, which nobody turned on here. The command
/// socket's list does not say it (#1423).
fn in_view(mut entry: Value) -> Value {
    entry["notifications"] = json!(false);
    entry["hide_names"] = json!(false);
    entry
}

/// The rows of the table that `c2 web list` printed under the header
/// `header`, each as its cells, which two or more spaces part.
fn table(printed: &str, header: &[&str]) -> Vec<Vec<String>> {
    let cells = |line: &str| -> Vec<String> {
        let cells = line.split("  ").map(str::trim);
        cells
            .filter(|cell| !cell.is_empty())
            .map(str::to_owned)
            .collect()
    };
    let mut lines = printed.lines().skip_while(|line| cells(line) != header);
    assert!(lines.next().is_some(), "no {header:?} in {printed}");
    lines
        .take_while(|line| !line.is_empty())
        .map(cells)
        .collect()
}

/// When the file's `entry` says its browser was paired.
fn file_entry_date(entry: &Value) -> u64 {
    entry["paired"].as_u64().expect("a pairing date")
}

const BROWSERS: [&str; 6] = ["BROWSER", "ID", "STATE", "LAST USED", "PAIRED", "ADDRESS"];
const PASSKEYS: [&str; 4] = ["PASSKEY", "ID", "ADDED", "LAST USED"];

/// Whether `cell` is a day, as `2026-12-22`.
fn is_day(cell: &str) -> bool {
    let shape: String = cell
        .chars()
        .map(|c| if c.is_ascii_digit() { '0' } else { c })
        .collect();
    shape == "0000-00-00"
}

/// WCMD-04 (C2-5, C11, C13), without notifications and revoking: `c2 web
/// list` and `c2 web edit` work with the web monitor running and stopped.
/// A browser is named by its name or its browser ID, a name that two
/// share is refused with their IDs, `edit` needs its option, nothing is
/// asked, and a running web monitor has acted on a rename when the command
/// returns: its web views are told the new name next. A release archive
/// runs all of it on the system's clock.
#[test]
fn wcmd_04_list_and_edit_work_with_the_web_monitor_running_and_stopped() {
    let package = Package::new();
    let monitor = unhurried(&package, "");
    let here = format!("http://localhost:{}", monitor.port());
    let phone = pair(&package, &monitor, "Phone");
    let laptop = pair(&package, &monitor, "Laptop");

    // Running, with nobody connected.
    let list = printed(&web(&package, &["list"]));
    let rows = table(&list, &BROWSERS);
    let quoted = format!("\"{here}\"");
    for (row, (name, browser)) in rows
        .iter()
        .zip([("\"Phone\"", &phone), ("\"Laptop\"", &laptop)])
    {
        assert_eq!(
            row[..3],
            [name.to_owned(), browser.browser_id(), "-".to_owned()],
            "{list}"
        );
        assert!(is_day(&row[3]) && is_day(&row[4]), "{list}");
        assert_eq!(row[5], quoted, "{list}");
    }
    assert_eq!(rows.len(), 2, "{list}");
    assert!(list.ends_with("\nNo passkey was added.\n"), "{list}");
    assert_eq!(printed(&web(&package, &["l"])), list, "l is list");

    // Running, with a web view: the command says who is connected.
    let (mut view, _) = opened(&phone);
    let file = paired(&package);
    let list = json_list(&package);
    let since = row(&list, "Phone")["since"].clone();
    assert!(since.as_u64().is_some_and(|since| since > 0), "{list}");
    let expected = json!({
        "browsers": [
            entry(&phone, ["Phone", &here], &file[0], (1, since)),
            entry(&laptop, ["Laptop", &here], &file[1], (0, Value::Null)),
        ],
        "passkeys": [],
    });
    assert_eq!(list, expected);
    let rows = table(&printed(&web(&package, &["list"])), &BROWSERS);
    assert!(
        rows[0][2].starts_with("connected, 1 web view since "),
        "{rows:?}"
    );
    assert_eq!(rows[0][3], "now");
    assert_eq!(rows[1][2], "-");

    // Renamed by its name: the web view is told next, and stays.
    let renamed = printed(&web(&package, &["edit", "--name", "Pocket", "Phone"]));
    let id = phone.browser_id();
    assert_eq!(
        renamed,
        format!("Renamed \"Phone\" to \"Pocket\" (browser ID {id}).\n")
    );
    let after = told(&mut view);
    assert_eq!(
        after["type"], "browsers",
        "the web monitor acted before the command returned"
    );
    assert_eq!(views(&after, "Pocket"), 1);
    assert_eq!(paired(&package)[0]["name"], "Pocket");
    // By its browser ID, with the short forms.
    let renamed = printed(&web(&package, &["e", "-n", "Desk", &laptop.browser_id()]));
    let id = laptop.browser_id();
    assert_eq!(
        renamed,
        format!("Renamed \"Laptop\" to \"Desk\" (browser ID {id}).\n")
    );
    assert_eq!(views(&told(&mut view), "Desk"), 0);
    assert!(quiet(&mut view), "nobody is disconnected");

    // A name that two share names neither.
    printed(&web(
        &package,
        &["edit", "-n", "Pocket", &laptop.browser_id()],
    ));
    assert_eq!(told(&mut view)["type"], "browsers");
    let mut ids = [phone.browser_id(), laptop.browser_id()];
    ids.sort();
    let shared = format!(
        "climon2: error: the name \"Pocket\" is shared by the paired browsers with the browser \
         IDs {} and {}; name one by its browser ID\n",
        ids[0], ids[1]
    );
    assert_eq!(
        refusal(&web(&package, &["edit", "-n", "Mine", "Pocket"])),
        shared
    );
    let nobody = "climon2: error: no paired browser has the name or the browser ID \"Tablet\"\n";
    assert_eq!(
        refusal(&web(&package, &["edit", "-n", "Mine", "Tablet"])),
        nobody
    );
    let no_name = "climon2: error: a name needs at least one character that can be shown\n";
    assert_eq!(refusal(&web(&package, &["edit", "-n", " ", &id])), no_name);
    // `edit` needs its option.
    let bare = web(&package, &["edit", &id]);
    assert_eq!(bare.status.code(), Some(2), "{bare:?}");
    assert!(bare.stdout.is_empty(), "{bare:?}");
    let usage = String::from_utf8_lossy(&bare.stderr);
    assert!(
        usage.starts_with("climon2: error: wrong arguments for 'web'\n"),
        "{usage}"
    );
    let names = |package: &Package| -> Vec<Value> {
        paired(package)
            .iter()
            .map(|entry| entry["name"].clone())
            .collect()
    };
    assert_eq!(names(&package), ["Pocket", "Pocket"]);
    assert!(quiet(&mut view), "nothing was changed");

    // Stopped: both work, and nobody is connected.
    drop(view);
    monitor.stop(Signal::SIGTERM);
    let renamed = printed(&web(&package, &["edit", "-n", "Laptop", &id]));
    assert_eq!(
        renamed,
        format!("Renamed \"Pocket\" to \"Laptop\" (browser ID {id}).\n")
    );
    let file = paired(&package);
    let stopped = json!({
        "browsers": [
            entry(&phone, ["Pocket", &here], &file[0], (0, Value::Null)),
            entry(&laptop, ["Laptop", &here], &file[1], (0, Value::Null)),
        ],
        "passkeys": [],
    });
    assert_eq!(json_list(&package), stopped);
    let rows = table(&printed(&web(&package, &["list"])), &BROWSERS);
    let shown: Vec<&[String]> = rows.iter().map(|row| &row[..3]).collect();
    let (pocket, laptop_row) = (
        ["\"Pocket\"".to_owned(), phone.browser_id(), "-".to_owned()],
        ["\"Laptop\"".to_owned(), id.clone(), "-".to_owned()],
    );
    assert_eq!(shown, [&pocket[..], &laptop_row[..]]);

    // Stopped, a pairing whose days without use are over is not listed,
    // though nothing has removed it from the file. The days are a setting,
    // so a config.toml that cannot be used fails the command.
    let file = package.isolation.climon2_home().join("web/browsers.json");
    let kept = std::fs::read_to_string(&file).expect("the file of paired browsers");
    let mut old: Value = serde_json::from_str(&kept).expect("JSON");
    let long_ago = file_entry_date(&old["browsers"][0]) - 31 * 86_400;
    old["browsers"][0]["paired"] = json!(long_ago);
    old["browsers"][0]["used"] = json!(long_ago);
    std::fs::write(&file, old.to_string()).expect("write the file");
    let listed = json_list(&package);
    let rows = listed["browsers"].as_array().expect("browsers");
    assert_eq!(rows.len(), 1, "{listed}");
    assert_eq!(rows[0]["name"], "Laptop");
    assert_eq!(paired(&package).len(), 2, "the command removes nothing");
    let config = package.isolation.climon2_home().join("config.toml");
    let good = std::fs::read_to_string(&config).expect("config.toml");
    std::fs::write(&config, "web.pairing_days = 0\n").expect("write config.toml");
    let unusable = web(&package, &["list"]);
    assert_eq!(unusable.status.code(), Some(125), "{unusable:?}");
    assert!(unusable.stdout.is_empty(), "{unusable:?}");
    std::fs::write(&config, good).expect("write config.toml");
    std::fs::write(&file, kept).expect("write the file");

    // The web monitor that starts again has the names.
    let monitor = WebMonitor::start(&package.isolation, &c2(&package, &["web"]))
        .unwrap_or_else(|refused| panic!("c2 web did not start again: {refused:?}"));
    let (_view, first) = opened(&laptop);
    assert_eq!((views(&first, "Laptop"), views(&first, "Pocket")), (1, 0));
    monitor.stop(Signal::SIGTERM);
    package.isolation.assert_clean();
}

/// WREV-05 (P15, D4, D15), without notifications: a web view and `c2 web
/// list` give the same list, each browser with its name, browser ID,
/// pairing date, last use, address, and how many web views it has and
/// since when, and the passkeys beside them. The list in a web view
/// follows what happens: a browser that connects and leaves, one that
/// renames itself, and two that share a name. It says nothing of which
/// session a web view shows.
#[test]
fn wrev_05_a_web_view_and_the_command_list_the_same_browsers_live() {
    let package = Package::new();
    let monitor = unhurried(&package, "");
    let here = format!("http://localhost:{}", monitor.port());
    let phone = pair(&package, &monitor, "Phone");
    let laptop = pair(&package, &monitor, "Laptop");

    let (mut view, first) = opened(&phone);
    let file = paired(&package);
    let since = row(&first, "Phone")["since"].clone();
    assert!(since.as_u64().is_some_and(|since| since > 0), "{first}");
    let rows = [
        entry(&phone, ["Phone", &here], &file[0], (1, since)),
        entry(&laptop, ["Laptop", &here], &file[1], (0, Value::Null)),
    ];
    let alone = json!({
        "type": "browsers",
        "browsers": rows.clone().map(in_view),
        "passkeys": [],
    });
    assert_eq!(first, alone);
    let by_command = json_list(&package);
    assert_eq!(by_command["browsers"], json!(rows), "one list for both");
    assert_eq!(by_command["passkeys"], first["passkeys"]);

    // Another browser connects, with two web views, and leaves.
    let (other, _) = opened(&laptop);
    let one = listed(&mut view, "Laptop connected", |list| {
        views(list, "Laptop") == 1
    });
    assert!(row(&one, "Laptop")["since"].as_u64().is_some(), "{one}");
    assert_eq!(views(&one, "Phone"), 1);
    let (second, _) = opened(&laptop);
    listed(&mut view, "Laptop's second web view", |list| {
        views(list, "Laptop") == 2
    });
    assert_eq!(views(&json_list(&package), "Laptop"), 2);
    drop(other);
    listed(&mut view, "one web view left", |list| {
        views(list, "Laptop") == 1
    });
    drop(second);
    let left = listed(&mut view, "Laptop left", |list| views(list, "Laptop") == 0);
    assert_eq!(row(&left, "Laptop")["since"], Value::Null);
    assert_eq!(views(&json_list(&package), "Laptop"), 0);

    // It renames itself, and then shares the other's name.
    let rename = |id: u64, browser: &Browser, name: &str| {
        let browser = browser.browser_id();
        json!({ "type": "browser_rename", "id": id, "browser": browser, "name": name }).to_string()
    };
    view.say(&rename(1, &phone, "Pocket"));
    assert_eq!(
        told(&mut view),
        json!({ "type": "result", "id": 1, "error": null })
    );
    let renamed = told(&mut view);
    assert_eq!(renamed["type"], "browsers");
    assert_eq!(row(&renamed, "Pocket")["id"], phone.browser_id());
    assert_eq!(views(&renamed, "Pocket"), 1);
    view.say(&rename(2, &phone, "Laptop"));
    assert_eq!(
        told(&mut view),
        json!({ "type": "result", "id": 2, "error": null })
    );
    let shared = told(&mut view);
    let rows = shared["browsers"].as_array().expect("browsers");
    let named: Vec<_> = rows.iter().map(|row| (&row["name"], &row["id"])).collect();
    let (name, ids) = (
        json!("Laptop"),
        [json!(phone.browser_id()), json!(laptop.browser_id())],
    );
    assert_eq!(
        named,
        [(&name, &ids[0]), (&name, &ids[1])],
        "told apart by their IDs"
    );
    let list = printed(&web(&package, &["list"]));
    let ids: Vec<String> = table(&list, &BROWSERS)
        .iter()
        .map(|row| row[1].clone())
        .collect();
    assert_eq!(ids, [phone.browser_id(), laptop.browser_id()], "{list}");
    // A name of which nothing is left, and a browser that is not paired.
    view.say(&rename(3, &phone, "\n"));
    assert_eq!(told(&mut view)["error"]["code"], "invalid");
    view.say(
        &json!({ "type": "browser_rename", "id": 4, "browser": "00000000", "name": "x" })
            .to_string(),
    );
    assert_eq!(
        told(&mut view)["error"],
        json!({ "code": "gone", "text": null })
    );
    assert!(quiet(&mut view), "nothing changed, so nothing is told");

    // A passkey is listed beside them, by both.
    view.say("{\"type\":\"passkey_begin\",\"id\":5}");
    let begun = told(&mut view);
    let challenge = begun["challenge"].as_str().expect("a challenge");
    let challenge =
        base64::Engine::decode(&base64::engine::general_purpose::URL_SAFE_NO_PAD, challenge)
            .expect("base64url");
    climon2_test_term::blanket::key(&challenge);
    let device = Device {
        verifies_user: true,
    };
    let made = device.create(&challenge, &here);
    view.say(&made.request(6, "Key").to_string());
    assert_eq!(
        told(&mut view),
        json!({ "type": "result", "id": 6, "error": null })
    );
    let keyed = told(&mut view);
    assert_eq!(keyed["type"], "browsers");
    let passkeys = keyed["passkeys"].as_array().expect("passkeys");
    assert_eq!(passkeys.len(), 1, "{keyed}");
    let added = passkeys[0]["added"].clone();
    assert!(added.as_u64().is_some_and(|added| added > 0), "{keyed}");
    let passkey =
        json!({ "id": made.passkey_id(), "name": "Key", "added": added, "last_used": null });
    assert_eq!(passkeys[0], passkey);
    assert_eq!(json_list(&package)["passkeys"], json!([passkey]));
    let list = printed(&web(&package, &["list"]));
    let rows = table(&list, &PASSKEYS);
    assert_eq!(rows.len(), 1, "{list}");
    assert_eq!(
        rows[0][..2],
        ["\"Key\"".to_owned(), made.passkey_id()],
        "{list}"
    );
    assert!(is_day(&rows[0][2]), "{list}");
    assert_eq!(rows[0][3], "-", "{list}");

    drop(view);
    monitor.stop(Signal::SIGTERM);
    package.isolation.assert_clean();
}

/// WREV-06 (D2, D14, D17, D19-20): when a second paired browser connects
/// while a web view is open, the list changes, the terminal prints one
/// line and the log has a record. The web view is told of it by the list
/// alone: no toast. A second web view of that browser is a record and no
/// line. A web view is offered no history of connections, and nothing
/// that disconnects a browser but revoking it.
#[test]
fn wrev_06_a_browser_that_connects_is_a_line_a_record_and_no_toast() {
    let package = Package::new();
    let monitor = unhurried(&package, "");
    let here = format!("http://localhost:{}", monitor.port());
    let phone = pair(&package, &monitor, "Phone");
    let laptop = pair(&package, &monitor, "Laptop");
    let (mut view, first) = opened(&phone);
    assert_eq!(views(&first, "Laptop"), 0);

    let (_one, _) = opened(&laptop);
    let changed = told(&mut view);
    assert_eq!(changed["type"], "browsers", "the list, and no toast");
    assert_eq!(views(&changed, "Laptop"), 1);
    let (_two, _) = opened(&laptop);
    assert_eq!(views(&told(&mut view), "Laptop"), 2);
    assert!(quiet(&mut view), "nothing else is told");

    // The list is all a web view has of it: who is connected now.
    let mut fields: Vec<&String> = changed["browsers"][1]
        .as_object()
        .expect("a row")
        .keys()
        .collect();
    fields.sort();
    assert_eq!(
        fields,
        [
            "address",
            "hide_names",
            "id",
            "last_used",
            "name",
            "notifications",
            "paired",
            "since",
            "views"
        ]
    );
    assert_eq!(changed.as_object().expect("a message").len(), 3);
    // What is no request of the protocol closes the socket, and nobody
    // is disconnected by it.
    for kind in ["browser_disconnect", "browser_history"] {
        let (mut asking, _) = opened(&phone);
        let id = laptop.browser_id();
        asking.say(&json!({ "type": kind, "id": 1, "browser": id }).to_string());
        assert_eq!(asking.closed().close_code(), Some(4007), "{kind}");
    }
    let now = json_list(&package);
    assert_eq!((views(&now, "Laptop"), views(&now, "Phone")), (2, 1));

    let log = monitor.log();
    let records: Vec<&str> = log
        .lines()
        .filter(|line| line.contains("web view connected"))
        .collect();
    let of = |name: &str| {
        records
            .iter()
            .filter(|line| line.contains(&format!("browser=\"{name}\"")))
            .count()
    };
    assert_eq!((of("Phone"), of("Laptop")), (3, 2), "{log}");
    drop(view);
    let stopped = monitor.stop(Signal::SIGTERM);
    let printed = lines(&stopped.stdout);
    let connected: Vec<&String> = printed
        .iter()
        .filter(|line| line.contains(" connected at "))
        .collect();
    let line = |name: &str, browser: &Browser| {
        format!(
            "c2 web: \"{name}\" ({}) connected at {here}",
            browser.browser_id()
        )
    };
    // A browser whose every web view left connects anew.
    assert_eq!(
        connected,
        [&line("Phone", &phone), &line("Laptop", &laptop)],
        "{printed:?}"
    );
    package.isolation.assert_clean();
}
