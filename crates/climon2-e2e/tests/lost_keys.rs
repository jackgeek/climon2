//! The toast that says typed keys may not have arrived (#2114;
//! docs/for-humans/behaviour/monitor/toasts.md, "Keys that may not have
//! arrived"), through the packaged monitor and real session daemons. A
//! session's daemon is stopped, so that it answers no key, and then killed.
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use climon2_test_term::{AnsiColor, Cell, Color, Terminal, give_up};
use nix::{
    sys::signal::{Signal, kill},
    unistd::Pid,
};
use serde_json::Value;
use std::fs;
use support::{
    Package,
    collapsed::ESCAPE,
    remote::{enter, finish, kept_with, past_restoration, received_by, shows},
};

/// A session titled `title` that writes what it receives to
/// `$HOME/<title>.got` and shows each text written to `$HOME/<title>.say`
/// ([`past_restoration`]), until `$HOME/finish` exists.
fn session(package: &Package, options: &[&str], title: &str) -> String {
    let script = format!(
        "printf '\\033]7501;state=working\\033\\\\'; printf '\\033]2;{title}\\007'; \
         stty raw -echo; cat </dev/tty >\"$HOME/{title}.got\" & \
         until [ -e \"$HOME/finish\" ]; do \
         if [ -e \"$HOME/{title}.say\" ]; then \
         printf '\\033[3;1H%s\\033[K' \"$(cat \"$HOME/{title}.say\")\"; \
         rm \"$HOME/{title}.say\"; fi; \
         sleep 0.05; done; kill $!"
    );
    kept_with(package, options, &script)
}

/// Selects the session titled `title` in `monitor`, and waits until it takes
/// keys: controlled, and past its restoration.
fn select(package: &Package, monitor: &mut Terminal, title: &str) {
    enter(monitor, title);
    give_up::wait_for("control of the session", || {
        let top = monitor
            .screen()
            .lines()
            .next()
            .unwrap_or_default()
            .to_owned();
        (top.contains(title) && top.contains("Controlling")).then_some(())
    });
    past_restoration(package, monitor, title, &format!("{title} listens"));
}

/// The process of session `id`'s daemon.
fn daemon(package: &Package, id: &str) -> Pid {
    let sessions = package.isolation.climon2_home().join("sessions");
    let file = fs::read(sessions.join(format!("{id}.pty"))).unwrap();
    let metadata: Value = serde_json::from_slice(&file).unwrap();
    Pid::from_raw(metadata["daemon_pid"].as_i64().unwrap().try_into().unwrap())
}

/// Stops the daemon `daemon`, and waits until it has: until then it may
/// still answer a key.
fn stop(daemon: Pid) {
    kill(daemon, Signal::SIGSTOP).unwrap();
    give_up::wait_for("the daemon to stop", || {
        let output = std::process::Command::new("/bin/ps")
            .args(["-p", &daemon.to_string(), "-o", "state="])
            .output()
            .unwrap();
        output.stdout.starts_with(b"T").then_some(())
    });
}

/// The packaged monitor with a toast's longest hold and no first-run toast
/// or tip.
fn monitor(package: &Package) -> Terminal {
    let home = package.isolation.climon2_home();
    let saved = "version = 1\nfirst_run_hint_shown = true\nchrome = false\n";
    fs::write(home.join("monitor-preferences.toml"), saved).unwrap();
    let config = "tui = { show_key_hints = false, show_tips = false, \
                  animation_ms = { toast_hold = 5000 } }\n";
    fs::write(home.join("config.toml"), config).unwrap();
    let mut command = package.command("c2");
    command.arg("monitor");
    Terminal::spawn(command, 28, 110).unwrap()
}

/// The words of the toast about lost keys that `terminal` shows, its lines
/// joined, and the cells of its sides.
fn doubt(terminal: &Terminal) -> Option<(String, Vec<Cell>)> {
    let text = |cells: &[Cell]| {
        cells
            .iter()
            .map(|cell| cell.text.as_str())
            .collect::<String>()
    };
    let lines: Vec<Vec<Cell>> = (0..28).map(|row| terminal.cells(row)).collect();
    let first = lines
        .iter()
        .position(|cells| text(cells).contains("│ Some keys"))?;
    let side = |cell: &Cell| cell.text == "│";
    let left = lines[first].iter().position(side)?;
    let right = lines[first].iter().rposition(side)?;
    let whole = |cells: &&Vec<Cell>| side(&cells[left]) && side(&cells[right]);
    let rows: Vec<_> = lines[first..].iter().take_while(whole).collect();
    let words: Vec<String> = rows
        .iter()
        .map(|cells| text(&cells[left + 1..right]).trim().to_owned())
        .collect();
    let sides = rows
        .iter()
        .flat_map(|cells| [cells[left].clone(), cells[right].clone()])
        .collect();
    Some((words.join(" "), sides))
}

/// TST-11 (Fault): a session lost with a typed key unanswered has a toast
/// that names it and says to check, in red. One lost with every key
/// answered, before it, has none: its toast would have shown first.
#[test]
fn tst_11_a_session_lost_with_a_key_unanswered_is_said_and_one_without_is_not() {
    let package = Package::new();
    let courier = session(&package, &[], "Courier");
    let builder = session(&package, &["--name", "build"], "Builder");
    let mut monitor = monitor(&package);
    select(&package, &mut monitor, "Courier");
    monitor.send("a").unwrap();
    received_by(&package, "Courier", b"a");
    select(&package, &mut monitor, "Builder");
    monitor.send("b").unwrap();
    received_by(&package, "Builder", b"b");
    kill(daemon(&package, &courier), Signal::SIGKILL).unwrap();
    monitor.send("\x07").unwrap();
    shows(&mut monitor, "Disconnected");
    monitor.send(ESCAPE).unwrap();
    support::drawer::wait_closed(&mut monitor);

    let daemon = daemon(&package, &builder);
    stop(daemon);
    monitor.send("c").unwrap();
    // The palette opens only once the monitor has taken the key before it.
    monitor.send("\x10").unwrap();
    shows(&mut monitor, "Type a command");
    kill(daemon, Signal::SIGKILL).unwrap();
    let said = "Some keys may not have reached build. Check before typing them again.";
    let red = |cell: &Cell| cell.foreground == Color::Ansi(AnsiColor::Red);
    give_up::wait_for("the whole toast, with red sides", || {
        let (words, sides) = doubt(&monitor)?;
        assert!(!words.contains("Courier"), "{words}");
        (words == said && sides.iter().all(red)).then_some(())
    });

    monitor.send(ESCAPE).unwrap();
    monitor.send("\x1dx").unwrap();
    assert_eq!(monitor.wait_exit().unwrap(), 0, "{}", monitor.screen());
    finish(&package);
}
