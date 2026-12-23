//! #1418 (spec #1300): what the web monitor's executable does about
//! notifications when it starts in a home that holds a subscription. The
//! scenario with real sessions is WPUSH-02 (`climon2-e2e`,
//! `tests/web_notifications.rs`); these tests hold which build can reach
//! a push service at all.
#![cfg(unix)]

mod installed;

use climon2_test_term::{
    Isolation, give_up,
    push_service::{Subscription, VARIABLE},
    web::WebMonitor,
};
use installed::WEB;
use nix::sys::signal::Signal;
use serde_json::json;
use std::{
    fs::{self, DirBuilder, OpenOptions},
    io::Write as _,
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::Path,
};

/// Writes `text` to a new owner-only file at `path`.
fn owner_only(path: &Path, text: &str) {
    let mut options = OpenOptions::new();
    let mut file = options.write(true).create_new(true).mode(0o600).open(path);
    file.as_mut().unwrap().write_all(text.as_bytes()).unwrap();
}

/// A home with one paired browser that subscribed, and the log of a web
/// monitor that ran in it with `stand_in` as the stand-in's address, if
/// any.
fn log_of_a_start(stand_in: Option<&str>) -> String {
    log_of_a_start_with(stand_in, "")
}

/// As [`log_of_a_start`], with `settings` after `[web]` in `config.toml`.
/// The log is read once it says what became of notifications, or, with
/// `settings`, once the web monitor has stopped.
fn log_of_a_start_with(stand_in: Option<&str>, settings: &str) -> String {
    let home = Isolation::new();
    let web = home.climon2_home().join("web");
    DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&web)
        .unwrap();
    let browser = Subscription::new("phone");
    let address = "http://localhost:7280";
    let paired = json!({
        "version": 1,
        "browsers": [{ "key": browser.p256dh(), "name": "phone", "address": address, "paired": 5 }],
    });
    owner_only(&web.join("browsers.json"), &paired.to_string());
    let subscribed = json!({
        "version": 1,
        "subscriptions": [{
            "browser": browser.p256dh(),
            "address": address,
            "endpoint": browser.endpoint(),
            "key": browser.p256dh(),
            "secret": browser.auth(),
            "hide_names": false,
        }],
    });
    owner_only(&web.join("subscriptions.json"), &subscribed.to_string());
    let mut command = home.command(&*WEB);
    if let Some(address) = stand_in {
        command.env(VARIABLE, address);
    }
    let port = |port: u16| format!("[web]\nport = {port}\n{settings}");
    let web = WebMonitor::start_on_free_port(&home, &command, port)
        .unwrap_or_else(|refused| panic!("the web monitor did not start: {refused:?}"));
    // The monitor library's thread, and with it the notifications, starts
    // once the web monitor serves.
    if settings.is_empty() {
        give_up::wait_for("the log to say what became of notifications", || {
            let log = web.log();
            let said =
                log.contains("notifications offered") || log.contains("notifications not sent");
            said.then_some(())
        });
    }
    let file = web.log_file();
    web.stop(Signal::SIGTERM);
    let log = fs::read_to_string(file).unwrap();
    assert!(!fs::exists(home.climon2_home().join("web/notification.key")).unwrap());
    log
}

const NOT_SENT: &str = "notifications not sent: this build cannot reach a push service yet";

/// A test build that is told of the push service stand-in sends through
/// it, and its log says so. Told of nothing, it sends nothing and says
/// that, once: it has no other way to a push service.
#[test]
fn a_test_build_sends_through_the_stand_in_it_is_told_of_and_nothing_else() {
    let log = log_of_a_start(Some("127.0.0.1:9"));
    assert!(log.contains("notifications offered"), "{log}");
    assert!(log.contains("the push service stand-in"), "{log}");
    assert!(!log.contains(NOT_SENT), "{log}");

    let log = log_of_a_start(None);
    assert_eq!(log.matches(NOT_SENT).count(), 1, "{log}");
    assert!(!log.contains("notifications offered"), "{log}");
}

/// The stand-in is at a loopback address or nowhere: a test build that is
/// told any other address sends nothing.
#[test]
fn an_address_that_is_not_loopback_is_no_stand_in() {
    for address in ["192.0.2.7:443", "push.example.net:443", "0.0.0.0:80"] {
        let log = log_of_a_start(Some(address));
        assert_eq!(log.matches(NOT_SENT).count(), 1, "{address}: {log}");
        assert!(!log.contains("notifications offered"), "{address}: {log}");
    }
}

/// C19: with `web.notifications.enabled` off the web monitor does not
/// look at the subscriptions: its log says nothing of notifications,
/// whatever it is told of a stand-in.
#[test]
fn with_the_setting_off_nothing_is_said_or_sent() {
    let off = "[web.notifications]\nenabled = false\n";
    let log = log_of_a_start_with(Some("127.0.0.1:9"), off);
    assert!(log.contains("web monitor stopped"), "{log}");
    assert!(!log.contains("notifications offered"), "{log}");
    assert!(!log.contains(NOT_SENT), "{log}");
}
