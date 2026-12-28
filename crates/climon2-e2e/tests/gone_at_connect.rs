//! A session that ends while the monitor is still connecting to it (#1095;
//! docs/for-humans/behaviour/monitor/lifecycle.md, "Recovery"): its daemon
//! has removed its metadata by the time the client's Open reads it, so the
//! client library ends the client with `metadata_gone`, and the monitor
//! shows the session as no longer existing, never with an outcome it made
//! up. The hooked library's `CLIMON2_LIBRARY_FAULT=hold-open:<path>` holds
//! the Open until the test has seen the session end, so no timing decides
//! the order. Release archives have no test hooks, so this runs only on the
//! workspace's hooked build.
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use climon2_test_term::{Terminal, give_up};
use std::{fs, process::Stdio};
use support::{NO_TIPS, Package, library::archive, scripted_to};

const ROWS: u16 = 30;
/// Wide enough for the band to hold the session's long label and the
/// error after its slots (#1475).
const COLS: u16 = 160;

/// Saves Don't show again and gives a loaded host patient deadlines.
fn configure(package: &Package) {
    let home = package.isolation.climon2_home();
    fs::write(
        home.join("monitor-preferences.toml"),
        "version = 1\nfirst_run_hint_shown = true\n",
    )
    .unwrap();
    let deadlines = ["load_ms", "start_ms", "operation_ms"]
        .map(|name| format!("{name} = 60000"))
        .join("\n");
    let config = format!("{NO_TIPS}[monitor.limits.deadlines]\n{deadlines}\n");
    fs::write(home.join("config.toml"), config).unwrap();
}

/// Waits until the screen satisfies `shown`. Each screen seen on the way
/// is told, for a failure to show.
fn shows(terminal: &Terminal, what: &str, shown: impl Fn(&str) -> bool) {
    let mut last = String::new();
    give_up::wait_for(what, || {
        let screen = terminal.screen();
        if screen != last {
            eprintln!("{screen}");
            last.clone_from(&screen);
        }
        shown(&screen).then_some(())
    });
}

/// Whether `screen` shows no outcome: neither Succeeded nor Failed.
fn no_outcome(screen: &str) -> bool {
    !screen.contains("Succeeded") && !screen.contains("Failed")
}

/// REC-01 (Monitor, Fault: missing metadata stops retry, #293, #985): a
/// session ends while the monitor's client is held before its Open; once
/// the session's metadata is gone the Open goes on, and the monitor leaves
/// `Connecting` with nothing selected, lists the session Unavailable, and,
/// selected, its top row says `Session no longer exists`. No screen shows
/// an outcome, which the monitor never heard.
#[test]
fn a_session_that_ends_while_the_monitor_connects_shows_as_gone() {
    if archive() {
        return;
    }
    let package = Package::new();
    configure(&package);
    let home = package.isolation.home();
    let script = "until [ -e \"$HOME/finish\" ]; do sleep 0.05; done";
    let args = ["exec", "--detached", "/bin/bash", "-c", script];
    let output = scripted_to(&package, "c2", &args, Stdio::piped());
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let id = String::from_utf8(output.stdout).unwrap().trim().to_owned();
    let release = home.join("release");
    let mut command = package.command("c2");
    command.arg("monitor");
    let fault = format!("hold-open:{}", release.display());
    command.env("CLIMON2_LIBRARY_FAULT", fault);
    let mut terminal = Terminal::spawn(command, ROWS, COLS).unwrap();
    shows(&terminal, "the monitor connecting", |screen| {
        screen.contains("Connecting to 1 session (0 ready)")
    });
    fs::write(home.join("finish"), b"").unwrap();
    let metadata = package
        .isolation
        .climon2_home()
        .join("sessions")
        .join(format!("{id}.pty"));
    give_up::wait_for("the session's metadata gone", || {
        (!metadata.exists()).then_some(())
    });
    fs::write(&release, b"").unwrap();
    shows(&terminal, "the monitor done connecting", |screen| {
        screen.contains("No session selected.") && !screen.contains("Connecting")
    });
    terminal.send("\x07").unwrap();
    shows(&terminal, "the session listed Unavailable", |screen| {
        support::drawer::large(screen).is_some_and(|large| {
            let mut rows = large.rows.iter();
            rows.any(|row| row.status == "Unavailable" && row.label.starts_with("/bin/bash"))
        }) && no_outcome(screen)
    });
    terminal.send("\r").unwrap();
    shows(&terminal, "the session selected, gone", |screen| {
        let band = screen.lines().next().unwrap_or_default();
        band.contains("    Unavailable  ")
            && band.contains("Session no longer exists")
            && no_outcome(screen)
    });
    terminal.send("\x1dx").unwrap();
    assert_eq!(terminal.wait_exit().unwrap(), 0);
    package.assert_clean();
}
