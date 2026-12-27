//! #1413 (spec #1300): `c2 web status`, and the exit code of every verb of
//! `c2 web`, at the Web layer: the packaged web monitor, the packaged
//! commands and browser stand-ins, with no browser. The scenarios are
//! WCMD-01 and WCMD-02 of the web monitor acceptance documents
//! (`docs/for-humans/behaviour/web-monitor/`); WLIM-08, which reads the
//! same counts, is in `web_visitors.rs`. Every expectation is written here
//! from those rows, from resolutions #1142 (items 1, 7, 11 and 13), #238
//! (item 5) and #1134 (item 40), and never taken from the code under test.
//! Nothing here needs time to pass.
//!
//! What `c2 web status` says of notifications and of a push host that was
//! refused is #1420's: it is here for a web monitor with nothing listed,
//! and in `web_notifications.rs` (WPUSH-03) with a listed host that is
//! removed and listed again. Turning a browser's notifications off is
//! held in `web_following.rs`.

#[cfg(unix)]
#[allow(dead_code)]
mod support;
#[cfg(windows)]
#[allow(dead_code)]
#[path = "windows/mod.rs"]
mod support;

use climon2_test_term::{
    browser_pairing::Browser,
    push_service::Subscription,
    web::{INTERRUPT, STOP, WebMonitor, state_file},
};
use serde_json::{Value, json};
use std::{fs, process::Output};
use support::{
    Package, scripted,
    web::{c2, listing, next, pair, pair_with, quiet, terminal, unhurried},
};

#[cfg(windows)]
climon2_test_term::console_interrupter!();

const LISTED: &str = "https://web.example.com";

/// `c2 <args>`, run as a script runs it: its exit code and what it printed
/// on stdout and on stderr.
fn ran(package: &Package, args: &[&str]) -> (Option<i32>, String, String) {
    let Output {
        status,
        stdout,
        stderr,
    } = scripted(package, "c2", args);
    let text = |bytes| String::from_utf8(bytes).expect("UTF-8");
    (status.code(), text(stdout), text(stderr))
}

/// What `c2 web status` printed, as text and as JSON, in each of its
/// written forms, all of which exit with `code` and print nothing on
/// stderr. The JSON is one line.
fn status(package: &Package, code: i32) -> (String, Value) {
    let said = |args: &[&str]| {
        let (ended, stdout, stderr) = ran(package, args);
        assert_eq!((ended, stderr.as_str()), (Some(code), ""), "{args:?}");
        stdout
    };
    let text = said(&["web", "status"]);
    assert_eq!(said(&["w", "s"]), text);
    let line = said(&["web", "status", "--json"]);
    assert_eq!(said(&["w", "s", "-j"]), line);
    assert_eq!(line.matches('\n').count(), 1, "{line}");
    assert!(line.ends_with('\n'), "{line}");
    (text, serde_json::from_str(&line).expect("JSON"))
}

/// Asserts that `c2 web status` finds no web monitor: both forms say so
/// and exit with 1.
fn assert_not_running(package: &Package) {
    let expected = ("not running\n".to_owned(), json!({ "running": false }));
    assert_eq!(status(package, 1), expected);
}

/// Asserts that `c2 web status` cannot tell whether a web monitor runs:
/// both forms exit with 125, print nothing on stdout and say `why`.
fn assert_cannot_tell(package: &Package, why: &str) {
    for args in [&["web", "status"][..], &["w", "s", "-j"]] {
        let (code, stdout, stderr) = ran(package, args);
        assert_eq!((code, stdout.as_str()), (Some(125), ""), "{args:?}");
        assert_eq!(stderr, format!("climon2: error: {why}\n"), "{args:?}");
    }
}

/// Whether `text` is a day and a minute, as `2026-12-17 09:12`.
fn is_minute(text: &str) -> bool {
    let shape = |c: char| if c.is_ascii_digit() { '0' } else { c };
    text.chars().map(shape).collect::<String>() == "0000-00-00 00:00"
}

/// The setting that lists more push hosts.
const PUSH_HOSTS: &str = "web.notifications.extra_push_hosts";

/// What both forms say of `web`, which serves [`LISTED`] and has `views`
/// web views and `browsers` paired browsers, none of which has
/// notifications on. `refused` are the browser IDs and the push hosts
/// that it refused.
fn assert_running(
    package: &Package,
    web: &WebMonitor,
    (views, browsers): (u64, u64),
    refused: &[(&str, &str)],
) {
    let (text, json) = status(package, 0);
    let (pid, port) = (web.pid(), web.port());
    let named: Vec<Value> = refused
        .iter()
        .map(|(browser, host)| json!({ "browser": browser, "host": host }))
        .collect();
    let address = |address: &str| json!({ "address": address, "transport": null, "reads": null, "reach": null });
    let expected = json!({
        "running": true,
        "pid": pid,
        "since": web.state().since,
        "port": port,
        "addresses": [address(&format!("http://localhost:{port}")), address(LISTED)],
        "transport": "none",
        "notifications": {
            "offered": true, "why": null, "on": 0, "not_working": [], "refused": named,
            "setting": PUSH_HOSTS,
        },
        "web_views": views,
        "web_views_most": 16,
        "paired_browsers": browsers,
        "paired_browsers_most": 32,
    });
    assert_eq!(json, expected);

    let (first, rest) = text.split_once('\n').expect("more than one line");
    let since = first.strip_prefix(&format!("running: process {pid}, since "));
    assert!(since.is_some_and(is_minute), "{text}");
    let mut hosts: String = refused
        .iter()
        .map(|(browser, host)| {
            format!("  browser {browser}: not turned on, its push host {host} is not known\n")
        })
        .collect();
    if !refused.is_empty() {
        hosts +=
            &format!("  To allow a push host, add it to {PUSH_HOSTS} and start c2 web again.\n");
    }
    let expected = format!(
        "port: {port}\n  \
           http://localhost:{port}\n  \
           {LISTED}\n      \
               treat as readable by a third party · not known who can reach it\n\
         transport: none\n\
         notifications: on in 0 browsers\n\
         {hosts}\
         {views} of 16 web views · {browsers} of 32 paired browsers\n"
    );
    assert_eq!(rest, expected);
}

/// WCMD-02 (PS5, C7, C11-13, K13, M40): `c2 web status` exits 0 for a web
/// monitor that runs, 1 where none does and where one was killed outright
/// and left its state file behind, and 125 for a state file that cannot be
/// read. Both forms give the same facts, how notifications stand among
/// them. A web view counts from its `hello` until it is gone. A push host
/// that was refused when a browser tried to turn notifications on is
/// named with that browser and with the setting that would allow it,
/// though the web view was told no reason, and nothing else of the address
/// is said; an address that names no host to list is not named. The next
/// web monitor remembers none of it. A process that has the killed one's
/// process ID is not taken for a web monitor.
#[test]
fn wcmd_02_status_tells_a_web_monitor_that_runs_from_one_that_does_not() {
    let package = Package::new();
    let home = package.isolation.climon2_home();
    assert_not_running(&package);
    assert!(!home.join("web").exists(), "it makes nothing");

    let web = unhurried(&package, &listing(&[LISTED.to_owned()]));
    assert_running(&package, &web, (0, 0), &[]);
    let phone = pair(&package, &web, "Phone");
    assert_running(&package, &web, (0, 1), &[]);
    let mut view = phone.view();
    while next(&mut view)["type"] != "pairing" {}
    assert!(quiet(&mut view));
    let mut silent = phone.sign_in();
    assert!(silent.is_open_and_quiet(), "it said no hello");
    assert_running(&package, &web, (1, 1), &[]);

    // The browser tries to turn notifications on at push hosts that are
    // not known, and at addresses that name no host. The web view learns
    // only that it did not work; the status names each host.
    let at = Subscription::new("phone");
    let addresses = [
        "https://unlisted.example.org/secret-path",
        "https://127.0.0.1/secret-path",
        "https://fcm.googleapis.com:8443/secret-path",
        "http://fcm.googleapis.com/secret-path",
        "https://webpush.apple.com/secret-path",
    ];
    for (id, endpoint) in (1..).zip(addresses) {
        let request = json!({
            "type": "notifications_on", "id": id, "endpoint": endpoint,
            "key": at.p256dh(), "secret": at.auth(),
            "renewal": false,
        });
        view.say(&request.to_string());
        let error = json!({ "code": "push_host", "text": null });
        let refused = json!({ "type": "result", "id": id, "error": error });
        let result = loop {
            let message = next(&mut view);
            if message["type"] == "result" {
                break message;
            }
        };
        assert_eq!(result, refused, "{endpoint}");
    }
    let id = phone.browser_id();
    let refused = [
        (id.as_str(), "unlisted.example.org"),
        (id.as_str(), "webpush.apple.com"),
    ];
    assert_running(&package, &web, (1, 1), &refused);
    let (text, json) = status(&package, 0);
    assert!(!text.contains("secret-path") && !json.to_string().contains("secret-path"));

    // It needs no config.toml, so a mistake there hides nothing.
    let config = home.join("config.toml");
    let good = fs::read_to_string(&config).expect("config.toml");
    fs::write(&config, "web.port = 0\n").expect("write config.toml");
    assert_running(&package, &web, (1, 1), &refused);
    fs::write(&config, good).expect("write config.toml");

    // A state file that cannot be read says nothing, whoever runs.
    let file = state_file(&home);
    // Windows gives the test's folder a short name too.
    let named = file.canonicalize().expect("the state file");
    let damaged = format!(
        "cannot tell whether a web monitor runs: {}: the state file is damaged",
        named.display()
    );
    let kept = fs::read_to_string(&file).expect("the state file");
    fs::write(&file, "{").expect("write the state file");
    assert_cannot_tell(&package, &damaged);
    fs::write(&file, &kept).expect("write the state file");
    assert_running(&package, &web, (1, 1), &refused);

    // Killed outright, it leaves its state file.
    web.kill();
    assert_eq!(fs::read_to_string(&file).expect("left behind"), kept);
    assert_not_running(&package);
    let mut reused: Value = serde_json::from_str(&kept).expect("JSON");
    reused["pid"] = json!(std::process::id());
    fs::write(&file, reused.to_string()).expect("write the state file");
    assert_not_running(&package);
    fs::write(&file, "{").expect("write the state file");
    assert_cannot_tell(&package, &damaged);

    // The next one takes its place, and is gone when it is stopped.
    let web = unhurried(&package, &listing(&[LISTED.to_owned()]));
    assert_running(&package, &web, (0, 1), &[]);
    web.stopped();
    assert_not_running(&package);
    package.isolation.assert_clean();
}

/// Asserts that `c2 <args>` exits with `code`. A command that failed says
/// why on stderr and prints nothing else; one that did what it was asked
/// says nothing on stderr.
fn assert_exits(package: &Package, args: &[&str], code: i32) {
    let (ended, stdout, stderr) = ran(package, args);
    assert_eq!(ended, Some(code), "{args:?}: {stdout}{stderr}");
    let failed = stderr.starts_with("climon2: error: ");
    assert_eq!(failed, code != 0, "{args:?}: {stderr}");
    assert_eq!(stdout.is_empty(), code != 0, "{args:?}: {stdout}");
}

/// WCMD-01 (C1, C7): every verb of `c2 web`, by its name and by its
/// shortcut, does what the command table says. Each exits with 0 when it
/// has done it, with 2 for bad usage and with 125 for a climon2 error.
/// `c2 web status` alone has 1, for no web monitor (WCMD-02). `c2 web`
/// itself runs until a signal stops it, and then exits as that signal has
/// it. `c2 web edit` turns a browser's notifications off and has no way
/// to say on.
#[test]
fn wcmd_01_every_verb_and_its_shortcut_exits_0_2_or_125() {
    let package = Package::new();
    for verb in [
        &["-x"][..],
        &["--port", "0"],
        &["-t", "None"],
        &["-a", "http://web.example.com"],
        &["unknown"],
        &["pair", "extra"],
        &["p", "-a", "http://web.example.com"],
        &["status", "extra"],
        &["s", "-a"],
        &["list", "extra"],
        &["l", "-j", "-j"],
        &["edit", "Phone"],
        &["e", "-n", "Pocket"],
        &["edit", "--notifications", "on", "Phone"],
        &["e", "-N", "Phone"],
        &["revoke"],
        &["r", "-a", "Phone"],
    ] {
        for name in ["web", "w"] {
            assert_exits(&package, &[&[name][..], verb].concat(), 2);
        }
    }
    assert!(!package.isolation.climon2_home().join("web").exists());

    // With no web monitor there is none to pair with, and nobody to name.
    for args in [
        &["web", "pair"][..],
        &["w", "p"],
        &["web", "edit", "--name", "Pocket", "Phone"],
        &["w", "e", "-n", "Pocket", "Phone"],
        &["web", "edit", "--notifications", "off", "Phone"],
        &["w", "e", "-N", "off", "Phone"],
        &["web", "revoke", "Phone"],
        &["w", "r", "Phone"],
    ] {
        assert_exits(&package, args, 125);
    }

    let web = unhurried(&package, "");
    // A second one in the home is refused.
    for name in ["web", "w"] {
        assert_exits(&package, &[name], 125);
    }
    let paired = |args: &[&str], name: &str| {
        let browser = Browser::open(web.addresses()[0]);
        let used = browser.origin();
        pair_with(terminal(&package, args), &browser, name, &used);
        browser.browser_id()
    };
    // `pair` exits with 0, which `pair_with` holds.
    let phone = paired(&["web", "pair"], "Phone");
    let laptop = paired(&["w", "p"], "Laptop");
    paired(&["w", "p"], "Tablet");
    for args in [
        &["web", "status"][..],
        &["w", "s"],
        &["web", "list"],
        &["w", "l", "-j"],
        &["web", "edit", "--name", "Pocket", "Phone"],
        &["w", "e", "-n", "Desk", &laptop],
        &["web", "revoke", "Pocket"],
        &["w", "r", &laptop],
        &["web", "revoke", "--all"],
        &["w", "r", "-a"],
    ] {
        assert_exits(&package, args, 0);
    }
    for args in [
        &["web", "edit", "-n", "Pocket", &phone][..],
        &["w", "r", &phone],
    ] {
        assert_exits(&package, args, 125);
    }
    assert_eq!(web.stop(INTERRUPT).status.code(), Some(130));

    // The shortcut runs a web monitor too.
    let web = WebMonitor::start(&package.isolation, &c2(&package, &["w"]))
        .unwrap_or_else(|refused| panic!("c2 w did not start: {refused:?}"));
    assert_exits(&package, &["w", "s"], 0);
    assert_eq!(web.stopped().status.code(), Some(STOP.1));
    package.isolation.assert_clean();
}
