//! The last keys typed in a session before its user goes to another one
//! (#2251), through the packaged web monitor and the packaged terminal
//! monitor, each beside real session daemons. The session's program reads
//! nothing until its user has left, and more was typed than its terminal
//! holds, so its daemon still has keys to write when the monitor leaves:
//! one that dropped them would lose them every time. Nothing here needs time
//! to pass.
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use climon2_test_term::{Terminal, blanket};
use nix::sys::signal::Signal;
use serde_json::Value;
use std::fs;
use support::{
    Package,
    remote::{enter, finish, kept, past_restoration, received_by, shows, watched},
    view::Page,
    web::{pair, unhurried},
};

/// A session titled `Late` that says it waits, reads nothing until
/// `$HOME/reads` exists, and then writes what it receives to
/// `$HOME/Late.got`, until `$HOME/finish` exists. Until it reads it shows
/// each text written to `$HOME/Late.say` ([`past_restoration`]).
fn reads_late(package: &Package) -> String {
    blanket::web::session_text("Late");
    kept(
        package,
        "printf '\\033]7501;state=working\\033\\\\'; printf '\\033]2;Late\\007'; \
         stty raw -echo; printf 'LATE WAITS'; \
         until [ -e \"$HOME/reads\" ]; do \
         if [ -e \"$HOME/Late.say\" ]; then cat \"$HOME/Late.say\"; \
         rm \"$HOME/Late.say\"; fi; sleep 0.05; done; \
         cat </dev/tty >\"$HOME/Late.got\" & \
         until [ -e \"$HOME/finish\" ]; do sleep 0.05; done; kill $!",
    )
}

/// Lets the program of [`reads_late`] read.
fn reads(package: &Package) {
    fs::write(package.isolation.home().join("reads"), b"").unwrap();
}

/// Room for everything typed here while the session's daemon answers none of
/// it. A monitor submits what it reads as it comes, about 1 KiB at a time on
/// macOS and 4 KiB on Linux, and at the default limits a client has 16
/// requests unanswered at most: past those the monitor says on its top row
/// that input was not sent, and drops it (#1266, #2550). These tests are not
/// about that.
const ROOM: &str = "[monitor.limits.queues]\n\
     operations = 1024\n\
     request_records = 1024\n\
     event_records = 4096\n\
     event_bytes = 33554432\n";

/// Numbered words, so that one lost or out of its place shows, 64 KiB in
/// all: several times what a terminal holds, and less than [`ROOM`] holds.
fn words() -> Vec<String> {
    (0..8 * 1024).map(|word| format!("{word:07} ")).collect()
}

/// A web view types in a session and at once chooses another: the program of
/// the first gets every key in order.
#[test]
fn keys_typed_in_a_web_view_before_it_goes_to_another_session_all_arrive() {
    const SIZE: (u16, u16) = (120, 40);
    let package = Package::new();
    let late = reads_late(&package);
    let other = watched(&package, "Other");
    let web = unhurried(&package, ROOM);
    let mut page = Page::open(&pair(&package, &web, "Phone"), SIZE.0, SIZE.1);
    assert_eq!(page.selects(1, &late), Value::Null);
    page.shown(1, &late, SIZE, "LATE WAITS");
    page.acks();
    page.controls();
    let words = words();
    for typed in words.chunks(512) {
        page.types(1, &typed.concat());
    }
    assert_eq!(page.selects(2, &other), Value::Null);
    page.shown(2, &other, SIZE, "SIZE 40 120");
    page.acks();
    page.controls();
    reads(&package);
    received_by(&package, "Late", words.concat().as_bytes());
    finish(&package);
    web.stop(Signal::SIGTERM);
}

/// The terminal monitor's user does the same.
#[test]
fn keys_typed_in_the_monitor_before_it_goes_to_another_session_all_arrive() {
    let package = Package::new();
    let config = package.isolation.climon2_home().join("config.toml");
    fs::write(config, ROOM).unwrap();
    reads_late(&package);
    watched(&package, "Other");
    let mut command = package.command("c2");
    command.arg("monitor");
    let mut monitor = Terminal::spawn(command, 28, 110).unwrap();
    enter(&mut monitor, "Late");
    shows(&mut monitor, "LATE WAITS");
    shows(&mut monitor, "Controlling");
    past_restoration(&package, &mut monitor, "Late", "LATE LISTENS");
    let words = words();
    monitor.send(words.concat()).unwrap();
    enter(&mut monitor, "Other");
    shows(&mut monitor, "SIZE ");
    reads(&package);
    received_by(&package, "Late", words.concat().as_bytes());
    monitor.send("\x1dx").unwrap();
    assert_eq!(monitor.wait_exit().unwrap(), 0, "{}", monitor.screen());
    finish(&package);
}
