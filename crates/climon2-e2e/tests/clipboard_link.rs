//! #517 (spec #488) and ADR 0023: the Pair and Fault layers of STR-07,
//! clipboard copies across a link, against real session daemons behind a
//! packaged relay and a packaged hub monitor. The notice of a copy made
//! inside a remote session crosses as an ordinary session-stream record;
//! the hub monitor toasts it naming the session and its machine, never the
//! text, and only the consent key (the copy command (Ctrl+Y)) pulls the
//! copy across the link and writes its user's clipboard. The hub monitor
//! applies its own limit. A copy made while the link is down is held by
//! its session's daemon and announced when the link returns.
//! The host is the test terminal, which records each clipboard store it was
//! asked for. Expectations come from the #476 owner decisions and the spec's
//! C11.
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use base64::Engine;
use climon2_test_term::Terminal;
use std::{
    fs, thread,
    time::{Duration, Instant},
};
use support::{
    Package, TIMEOUT,
    pair::{hub_monitor, leave, lists},
    remote::*,
};

/// A kept session titled `title`, reporting Running, that prints
/// whatever `$HOME/<title>.copy` holds, then removes it, until
/// `$HOME/finish` exists.
fn copying(package: &Package, title: &str) -> String {
    let script = format!(
        "printf '\\033]7501;state=working\\033\\\\'; printf '\\033]2;{title}\\007'; \
         until [ -e \"$HOME/finish\" ]; do \
         if [ -e \"$HOME/{title}.copy\" ]; then cat \"$HOME/{title}.copy\"; \
         rm \"$HOME/{title}.copy\"; fi; sleep 0.05; done"
    );
    kept(package, &script)
}

/// Has the [`copying`] session `title` print `bytes`, once it has printed
/// what it was given before.
fn print(package: &Package, title: &str, bytes: &[u8]) {
    let home = package.isolation.home();
    let pending = home.join(format!("{title}.copy"));
    let deadline = Instant::now() + TIMEOUT;
    while pending.exists() {
        assert!(Instant::now() < deadline, "{title} never printed");
        thread::sleep(Duration::from_millis(20));
    }
    let staged = home.join(format!("{title}.copy.new"));
    fs::write(&staged, bytes).unwrap();
    fs::rename(staged, pending).unwrap();
}

/// An OSC 52 write of `text` to the clipboard, ended by ST.
fn osc52(text: &[u8]) -> Vec<u8> {
    let encoded = base64::engine::general_purpose::STANDARD.encode(text);
    format!("\x1b]52;c;{encoded}\x1b\\").into_bytes()
}

/// The clipboard stores the host was asked for, in order.
fn stores(terminal: &Terminal) -> Vec<String> {
    let requests = terminal.host_requests();
    let stores = requests
        .into_iter()
        .filter(|request| request.starts_with("ClipboardStore"));
    stores.collect()
}

fn stored(text: &str) -> String {
    format!("ClipboardStore(Clipboard, {text})")
}

/// Waits until the host has been asked for exactly `expected` stores.
fn stores_are(terminal: &Terminal, expected: &[String]) {
    let deadline = Instant::now() + TIMEOUT;
    while stores(terminal) != expected {
        assert!(
            Instant::now() < deadline,
            "stores {:?}, not {expected:?}",
            stores(terminal).iter().map(|s| s.len()).collect::<Vec<_>>()
        );
        thread::sleep(Duration::from_millis(20));
    }
}

/// Waits until a toast saying `text` is gone from the screen, so the next
/// one can show.
fn gone(terminal: &mut Terminal, text: &str) {
    let hidden = |screen: &str| !screen.contains(text);
    terminal
        .wait_for_screen(TIMEOUT, hidden)
        .unwrap_or_else(|_| panic!("{text:?} stayed:\n{}", terminal.screen()));
}

/// The hub monitor with the [`copying`] session `title` selected and
/// controlled.
fn controlling(monitor: &mut Terminal, title: &str) {
    lists(monitor, &[&["Running", "yak", title], &["yak", RELAYED]]);
    monitor.send("\x1b\x1b[I").unwrap();
    enter(monitor, title);
    shows(monitor, "Controlling");
}

/// The hub monitor's own limit in these tests: 64 KiB, while the relay's
/// sessions keep the default of 1,024 KiB.
fn limited() -> serde_json::Value {
    serde_json::json!({ "limits": { "payload": { "clipboard_kib": 64 } } })
}

/// STR-07 at the Pair layer (C11, ADR 0023): a copy made in a remote
/// session raises a toast that names the session, its machine and the
/// size, never the text; nothing reaches the host clipboard until the copy
/// command (Ctrl+Y), which pulls the copy across the link and sends it
/// exactly. The hub monitor's limit is its own: a copy of its 65,536 bytes
/// is pulled, in more than one chunk, and one of 65,537, which the session
/// holds, is refused by this monitor in its toast and by its command, and
/// nothing is written.
#[test]
fn str_07_a_remote_copy_is_announced_and_pulled_only_on_the_copy_key() {
    let (hub, relay) = linked(&["yak"]);
    copying(&relay.package, "Alpha");
    let mut monitor = support::pair::hub_monitor_with(&hub, limited());
    controlling(&mut monitor, "Alpha");

    print(&relay.package, "Alpha", &osc52(b"Hello"));
    shows(&mut monitor, "Alpha on yak: copied 5 B");
    assert_eq!(stores(&monitor), Vec::<String>::new(), "nothing unasked");
    assert!(!monitor.screen().contains("Hello"), "{}", monitor.screen());
    monitor.send("\x19").unwrap();
    stores_are(&monitor, &[stored("Hello")]);
    shows(&mut monitor, "Sent to your terminal's clipboard");
    gone(&mut monitor, "Alpha on yak: copied 5 B");

    let largest = "x".repeat(65_536);
    print(&relay.package, "Alpha", &osc52(largest.as_bytes()));
    shows(&mut monitor, "Alpha on yak: copied 64 KiB");
    monitor.send("\x19").unwrap();
    stores_are(&monitor, &[stored("Hello"), stored(&largest)]);
    gone(&mut monitor, "Alpha on yak: copied 64 KiB");
    print(&relay.package, "Alpha", &osc52(&[b'y'; 65_537]));
    // The toast clips its long first line, so the text it shows is its
    // start.
    shows(&mut monitor, "Alpha on yak: copy too large for");
    monitor.send("\x19").unwrap();
    shows(&mut monitor, "Copy too large for this monitor");
    assert_eq!(stores(&monitor).len(), 2, "nothing more is written");
    assert!(!monitor.screen().contains("xxxxxxxx"));
    assert!(!monitor.screen().contains("yyyyyyyy"));

    leave(monitor);
    finish(&relay.package);
    let relay = relay.stopped();
    // The relay's log holds no copied text, and the hub monitor's log only
    // sizes, never content.
    let logged = [logged(&relay, "relay"), logged(&hub, "monitor-")].concat();
    assert!(!logged.contains("Hello"), "{logged}");
    assert!(!logged.contains("xxxxxxxx"), "{logged}");
    hub.assert_clean();
}

/// STR-07 at the Fault layer (ADR 0023): a copy made while the link is
/// down, its relay killed outright, is held by the session's daemon. When
/// the link returns the hub monitor announces it, the copy command
/// (Ctrl+Y) pulls it, and the next copy made crosses as usual.
#[test]
fn str_07_a_copy_made_during_a_link_gap_is_announced_when_the_link_returns() {
    let (hub, mut relay) = linked(&["yak"]);
    copying(&relay.package, "Alpha");
    let mut monitor = hub_monitor(&hub);
    controlling(&mut monitor, "Alpha");

    relay.kill();
    shows(&mut monitor, "Link lost");
    print(&relay.package, "Alpha", &osc52(b"During"));
    let home = relay.package.isolation.home().join("Alpha.copy");
    let deadline = Instant::now() + TIMEOUT;
    while home.exists() {
        assert!(Instant::now() < deadline, "the session never printed");
        thread::sleep(Duration::from_millis(20));
    }
    monitor.send("\x19").unwrap();
    shows(&mut monitor, "Cannot reach the session");
    relay.start_again();
    monitor.send("\x1dg").unwrap();
    lists(
        &mut monitor,
        &[&["Running", "yak", "Alpha"], &["yak", RELAYED]],
    );
    monitor.send("\x1b\x1b[I").unwrap();
    shows(&mut monitor, "Alpha on yak: copied 6 B");
    assert_eq!(stores(&monitor), Vec::<String>::new(), "nothing unasked");
    monitor.send("\x19").unwrap();
    stores_are(&monitor, &[stored("During")]);
    gone(&mut monitor, "Alpha on yak: copied 6 B");

    print(&relay.package, "Alpha", &osc52(b"After"));
    shows(&mut monitor, "Alpha on yak: copied 5 B");
    monitor.send("\x19").unwrap();
    stores_are(&monitor, &[stored("During"), stored("After")]);

    leave(monitor);
    finish(&relay.package);
    relay.stop();
    hub.assert_clean();
}
