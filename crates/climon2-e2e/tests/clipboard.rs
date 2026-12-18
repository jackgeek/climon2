//! Clipboard copies (`clipboard-v1`, #476, ADR 0023) through the packaged
//! product: a session's OSC 52 writes never reach a host by themselves.
//! Direct attach (`c2 exec` and `c2 attach`) strips them and has no way to
//! accept one. The session's daemon holds the last copy, the monitor toasts
//! each one, and only the copy command (Ctrl+Y) pulls the copy and writes
//! it to the host. No setting lets a copy through: pass-through
//! was removed. The host is the test terminal, which records each clipboard
//! store it was asked for. Nothing here needs a test hook, so every test also
//! runs against a release archive.
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use base64::Engine;
use climon2_test_term::{Terminal, controlled_bash};
use serde_json::{Value, json};
use std::{
    fs,
    path::Path,
    process::Stdio,
    thread,
    time::{Duration, Instant},
};
use support::{Package, TIMEOUT, detach, scripted_to, type_until};

const ROWS: u16 = 30;
const COLS: u16 = 120;

/// A shell command printing two clipboard writes, a short one ended by BEL
/// and one whose 6,000 base64 characters only the clipboard bound holds,
/// ended by ST, then `marker` once both were written. The typed command
/// spells `]` in octal, so its echo holds no OSC 52 introducer.
fn copies(marker: &str) -> String {
    format!(
        "printf '\\033\\13552;c;SGVsbG8=\\007'; \
         printf '\\033\\13552;c;%s\\033\\\\' \"$(printf '%6000s' '' | tr ' ' A)\"; \
         printf '%s-%s\\n' {marker} done\n"
    )
}

fn exec_bash(package: &Package, bash: &Path) -> Terminal {
    let mut command = package.command("c2");
    command.arg("exec");
    command.arg(bash);
    command.args(["--noprofile", "--norc", "-i"]);
    command.env("PS1", "COPY> ");
    let mut terminal = Terminal::spawn(command, ROWS, COLS).unwrap();
    terminal.wait_for_text("COPY> ", TIMEOUT).unwrap();
    terminal
}

/// The session prints both copies, and the host shows the marker after them
/// but was asked to store nothing and received no OSC 52.
fn assert_copies_stripped(terminal: &mut Terminal, marker: &str) {
    type_until(terminal, &copies(marker), &format!("{marker}-done"));
    let requests = terminal.host_requests();
    assert!(
        !requests.iter().any(|request| request.contains("Clipboard")),
        "{requests:?}"
    );
    let received = terminal.received();
    assert!(
        !received.windows(4).any(|window| window == b"]52;"),
        "{:?}",
        String::from_utf8_lossy(&received)
    );
}

/// #476 item 10 (Direct attach): `c2 exec` and a later `c2 attach` strip
/// every clipboard write, a long one included, from what reaches the host,
/// so the host is never asked to set its clipboard.
#[test]
fn direct_attach_strips_every_clipboard_write() {
    let Some(bash) = controlled_bash() else {
        return;
    };
    let package = Package::new();
    let mut exec = exec_bash(&package, &bash);
    assert_copies_stripped(&mut exec, "exec");
    let id = package.metadata().session_id.to_string();
    detach(&mut exec, &id);
    drop(exec);
    let mut command = package.command("c2");
    command.args(["attach", &id]);
    let mut attach = Terminal::spawn(command, ROWS, COLS).unwrap();
    attach.wait_for_text("exec-done", TIMEOUT).unwrap();
    assert_copies_stripped(&mut attach, "attach");
    attach.send("exit 3\n").unwrap();
    assert_eq!(attach.wait_exit(TIMEOUT).unwrap(), 3);
    drop(attach);
    assert!(package.list().is_empty());
    package.assert_clean();
}

/// Deadlines a loaded host meets, as the monitor suite sets them.
const PATIENT: [&str; 5] = [
    "load_ms",
    "start_ms",
    "operation_ms",
    "restoration_stall_ms",
    "delivery_stall_ms",
];

/// Saves Don't show again, so the monitor opens without the key
/// introduction, and writes `client` as the config file's client section
/// beside patient deadlines and a largest copy of 64 KiB, which `c2 exec`
/// gives each session's daemon and the monitor applies itself.
fn configure(package: &Package, client: Value) {
    let home = package.isolation.climon2_home();
    fs::write(
        home.join("monitor-preferences.toml"),
        "version = 1\nfirst_run_hint_shown = true\nchrome = false\n",
    )
    .unwrap();
    let deadlines: serde_json::Map<String, Value> = PATIENT
        .iter()
        .map(|name| ((*name).to_owned(), json!(60_000)))
        .collect();
    let limits = json!({ "deadlines": deadlines, "payload": { "clipboard_kib": 64 } });
    let config = json!({ "client": client, "monitor": { "limits": limits } });
    fs::write(home.join("config.toml"), toml::to_string(&config).unwrap()).unwrap();
}

/// A kept session titled `title`, holding its status at Running with a
/// root OSC 7501 report, that prints whatever `$HOME/<title>.copy` holds,
/// then removes it, until `$HOME/finish` exists.
fn copying(package: &Package, title: &str) {
    let script = format!(
        "printf '\\033]7501;state=working\\033\\\\'; printf '\\033]2;{title}\\007'; \
         until [ -e \"$HOME/finish\" ]; do \
         if [ -e \"$HOME/{title}.copy\" ]; then cat \"$HOME/{title}.copy\"; rm \"$HOME/{title}.copy\"; fi; \
         sleep 0.05; done"
    );
    let args = ["exec", "--detached", "/bin/bash", "-c", &script];
    let output = scripted_to(package, "c2", &args, Stdio::piped());
    assert_eq!(output.status.code(), Some(0), "{output:?}");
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

/// The store the host records for `text` written to its clipboard.
fn stored(text: &str) -> String {
    format!("ClipboardStore(Clipboard, {text})")
}

/// Waits until the host has been asked for exactly `expected` stores.
fn stores_are(terminal: &Terminal, expected: &[&str]) {
    let expected: Vec<_> = expected.iter().map(|text| stored(text)).collect();
    let deadline = Instant::now() + TIMEOUT;
    while stores(terminal) != expected {
        assert!(
            Instant::now() < deadline,
            "stores {:?}, not {expected:?}",
            stores(terminal)
        );
        thread::sleep(Duration::from_millis(20));
    }
}

/// Waits until the host shows every one of `texts`.
fn shows(terminal: &mut Terminal, texts: &[&str]) {
    terminal
        .wait_for_screen(TIMEOUT, |screen| {
            texts.iter().all(|text| screen.contains(text))
        })
        .unwrap_or_else(|_| panic!("{texts:?} never shown:\n{}", terminal.screen()));
}

/// `c2 monitor` on its own host, once it lists Alpha and Beta, both
/// connected and Running, in its open session list.
fn monitor_with_two(package: &Package) -> Terminal {
    let mut command = package.command("c2");
    command.arg("monitor");
    let mut terminal = Terminal::spawn(command, ROWS, COLS).unwrap();
    copying(package, "Alpha");
    copying(package, "Beta");
    terminal.send("\x1dg").unwrap();
    terminal
        .wait_for_screen(TIMEOUT, |screen| {
            let listed = |label| {
                screen
                    .lines()
                    .any(|line| line.contains("Running") && line.contains(label))
            };
            listed("Alpha") && listed("Beta")
        })
        .unwrap_or_else(|_| panic!("never listed both:\n{}", terminal.screen()));
    terminal
}

/// Selects the open session list's highlighted row, `label`.
fn chosen(terminal: &mut Terminal, label: &str) {
    terminal.send("\r").unwrap();
    terminal
        .wait_for_screen(TIMEOUT, |screen| {
            screen
                .lines()
                .next()
                .is_some_and(|top| top.starts_with(label) && top.contains("Controlling"))
        })
        .unwrap_or_else(|_| panic!("{label} never selected:\n{}", terminal.screen()));
}

/// Ends the [`copying`] sessions and waits until their metadata is gone:
/// a listing could race a session as it ends.
fn finish(package: &Package) {
    fs::write(package.isolation.home().join("finish"), b"").unwrap();
    let sessions = package.isolation.climon2_home().join("sessions");
    let left = || {
        fs::read_dir(&sessions).map_or(0, |entries| {
            entries
                .filter(|entry| {
                    let path = entry.as_ref().unwrap().path();
                    path.extension().is_some_and(|extension| extension == "pty")
                })
                .count()
        })
    };
    let deadline = Instant::now() + TIMEOUT;
    while left() > 0 {
        assert!(Instant::now() < deadline, "sessions never ended");
        thread::sleep(Duration::from_millis(50));
    }
}

/// The session the monitor selected at startup, on screen once the
/// session list closes, and the other one.
fn on_screen(terminal: &mut Terminal) -> (&'static str, &'static str) {
    terminal.send("\x1b\x1b[I").unwrap();
    let controlled = |screen: &str, label: &str| {
        let top = screen.lines().next().unwrap_or_default();
        top.starts_with(label) && top.contains("Controlling") && !support::drawer::any(screen)
    };
    // Which one is read from the screen the wait ended on (#1170).
    let either = |screen: &str| {
        let alpha = controlled(screen, "Alpha");
        (alpha || controlled(screen, "Beta")).then_some(alpha)
    };
    let alpha = support::found(terminal, either)
        .unwrap_or_else(|_| panic!("nothing on screen:\n{}", terminal.screen()));
    if alpha {
        ("Alpha", "Beta")
    } else {
        ("Beta", "Alpha")
    }
}

/// CLP-01 (Monitor, against real daemons; #476, amended by #851 and ADR
/// 0023): a copy from a session that is not selected raises a toast naming
/// the session and the size, never the text, and nothing reaches the host
/// clipboard until the copy command, `Ctrl+Y`, which writes nothing while
/// the session on screen has no copy, saying so, and nothing over the
/// session list. Once the copying session is selected it pulls the copy
/// from the session's daemon and sends it, as one OSC 52 write the host
/// stores, and says so. A newer copy replaces the session's own, another
/// session's copy does not, a write past the session's limit keeps the
/// previous copy and says so, and each `Ctrl+Y` pulls and copies again;
/// over the key bindings screen and the Delete confirmation it does nothing
/// (KEY-04), and Enter on the confirmation's focused Cancel then deletes
/// nothing. Each write that did nothing would have come before the next
/// store.
#[test]
fn the_monitor_offers_each_copy_and_writes_one_only_on_the_copy_key() {
    let package = Package::new();
    configure(&package, json!({}));
    let mut terminal = monitor_with_two(&package);
    let (shown, other) = on_screen(&mut terminal);
    print(&package, other, &osc52(b"Hello"));
    let copied = format!("{other}: copied 5 B");
    shows(&mut terminal, &[&copied]);
    terminal.send("\x19").unwrap();
    shows(&mut terminal, &["This session has no copy"]);
    terminal.send(format!("\x1dg{other}")).unwrap();
    terminal.send("\x19").unwrap();
    chosen(&mut terminal, other);
    terminal.send("\x19").unwrap();
    stores_are(&terminal, &["Hello"]);
    shows(&mut terminal, &["Sent to your terminal's clipboard"]);
    print(&package, shown, &osc52(b"World"));
    print(&package, other, &osc52(b"Newer"));
    shows(&mut terminal, &[&copied]);
    print(&package, other, &osc52(&[b'x'; 65_537]));
    let too_large = format!("{other}: copy too large to offer (over 64 KiB)");
    shows(
        &mut terminal,
        &[&too_large, "the previous copy is still available"],
    );
    terminal.send("\x19").unwrap();
    stores_are(&terminal, &["Hello", "Newer"]);
    terminal.send("\x19").unwrap();
    stores_are(&terminal, &["Hello", "Newer", "Newer"]);
    terminal.send("\x1d?").unwrap();
    shows(&mut terminal, &[" key bindings "]);
    terminal.send("\x19").unwrap();
    terminal.send("\x1b\x1b[I").unwrap();
    terminal.send(format!("\x1dg{other}\x1b[3~")).unwrap();
    shows(&mut terminal, &["Delete session", "[ Cancel ]"]);
    terminal.send("\x19").unwrap();
    terminal.send("\r").unwrap();
    terminal
        .wait_for_screen(TIMEOUT, |screen| !screen.contains("Delete session"))
        .unwrap();
    terminal.send("\x1b\x1b[I\x19").unwrap();
    stores_are(&terminal, &["Hello", "Newer", "Newer", "Newer"]);
    let screen = terminal.screen();
    for text in ["Hello", "World", "Newer"] {
        assert!(!screen.contains(text), "{text} drawn:\n{screen}");
    }
    terminal.send("\x1dx").unwrap();
    assert_eq!(terminal.wait_exit(TIMEOUT).unwrap(), 0);
    assert_eq!(stores(&terminal).len(), 4);
    finish(&package);
    package.assert_clean();
}

/// The setting that once let copies through, which pass-through's removal
/// left unknown (#476, owner decision, 2026-11-30).
fn retired() -> Value {
    json!({ "clipboard": "passthrough" })
}

/// #476 (owner decision, 2026-11-30: pass-through is removed): a config
/// file still holding `client.clipboard` `"passthrough"` is accepted, and
/// `c2 exec` strips every clipboard write as it does without it.
#[test]
fn a_retired_passthrough_setting_leaves_direct_attach_stripping_copies() {
    let Some(bash) = controlled_bash() else {
        return;
    };
    let package = Package::new();
    configure(&package, retired());
    let mut exec = exec_bash(&package, &bash);
    assert_copies_stripped(&mut exec, "exec");
    exec.send("exit 4\n").unwrap();
    assert_eq!(exec.wait_exit(TIMEOUT).unwrap(), 4);
    drop(exec);
    package.assert_clean();
}

/// #476 (owner decision, 2026-11-30: pass-through is removed): under a
/// config file still holding `client.clipboard` `"passthrough"`, the
/// session on screen's copy is held and toasted like any other, and reaches
/// the host only on the copy command; another session's copy is offered
/// too.
#[test]
fn a_retired_passthrough_setting_still_offers_the_session_on_screen() {
    let package = Package::new();
    configure(&package, retired());
    let mut terminal = monitor_with_two(&package);
    let (shown, other) = on_screen(&mut terminal);
    print(&package, shown, &osc52(b"Shown"));
    let copied = format!("{shown}: copied 5 B");
    shows(&mut terminal, &[&copied]);
    assert_eq!(stores(&terminal), Vec::<String>::new());
    terminal.send("\x19").unwrap();
    stores_are(&terminal, &["Shown"]);
    print(&package, other, &osc52(b"Hidden"));
    let copied = format!("{other}: copied 6 B");
    shows(&mut terminal, &[&copied]);
    assert_eq!(stores(&terminal), [stored("Shown")]);
    terminal.send("\x1dx").unwrap();
    assert_eq!(terminal.wait_exit(TIMEOUT).unwrap(), 0);
    assert_eq!(stores(&terminal).len(), 1);
    finish(&package);
    package.assert_clean();
}

/// CLP-02 (Monitor, against a real daemon; ADR 0023): the session's daemon
/// holds the copy, so a monitor that starts after the copy was made can
/// still pull it. The copy already there raises no toast. A copy far
/// larger than a terminal read arrives whole and exact as one write, and
/// the next copy is announced and replaces it.
#[test]
fn a_monitor_that_starts_later_pulls_the_copy_the_daemon_holds() {
    let package = Package::new();
    configure(&package, json!({}));
    copying(&package, "Early");
    let large: Vec<u8> = (0..60_000_u32).map(|at| b'a' + (at % 23) as u8).collect();
    print(&package, "Early", &osc52(&large));
    print(&package, "Early", b"printed");
    let mut command = package.command("c2");
    command.arg("monitor");
    let mut terminal = Terminal::spawn(command, ROWS, COLS).unwrap();
    terminal
        .wait_for_screen(TIMEOUT, |screen| {
            let top = screen.lines().next().unwrap_or_default();
            top.starts_with("Early") && top.contains("Controlling")
        })
        .unwrap_or_else(|_| panic!("never controlled:\n{}", terminal.screen()));
    assert!(
        !terminal.screen().contains("copied"),
        "{}",
        terminal.screen()
    );
    terminal.send("\x19").unwrap();
    let large = String::from_utf8(large).unwrap();
    stores_are(&terminal, &[&large]);
    shows(&mut terminal, &["Sent to your terminal's clipboard"]);
    assert!(
        !terminal.screen().contains("copied"),
        "{}",
        terminal.screen()
    );
    print(&package, "Early", &osc52(b"Later!"));
    shows(&mut terminal, &["Early: copied 6 B"]);
    terminal.send("\x19").unwrap();
    stores_are(&terminal, &[&large, "Later!"]);
    terminal.send("\x1dx").unwrap();
    assert_eq!(terminal.wait_exit(TIMEOUT).unwrap(), 0);
    assert_eq!(stores(&terminal).len(), 2);
    finish(&package);
    package.assert_clean();
}
