//! Clipboard copies (`clipboard-v1`, #476) through the packaged product: a
//! session's OSC 52 writes never reach a host by themselves. Under
//! `client.clipboard` `"offer"`, the default, direct attach (`c2 exec` and
//! `c2 attach`) keeps stripping them and has no way to accept one, and the
//! monitor toasts each copy and writes one to the host only on prefix+c.
//! Under `"passthrough"` they reach the host from direct attach and from the
//! session the monitor shows. The host is the test terminal, which records
//! each clipboard store it was asked for. Nothing here needs a test hook, so
//! every test also runs against a release archive.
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
/// beside patient deadlines.
fn configure(package: &Package, client: Value) {
    let home = package.isolation.climon2_home();
    fs::write(
        home.join("monitor-preferences.json"),
        "{\"version\":1,\"suppress_key_introduction\":true}\n",
    )
    .unwrap();
    let deadlines: serde_json::Map<String, Value> = PATIENT
        .iter()
        .map(|name| ((*name).to_owned(), json!(60_000)))
        .collect();
    let config = json!({ "client": client, "monitor": { "limits": { "deadlines": deadlines } } });
    fs::write(home.join("config.jsonc"), config.to_string()).unwrap();
}

/// A headless session titled `title`, holding its status at Running with a
/// root OSC 7501 report, that prints whatever `$HOME/<title>.copy` holds,
/// then removes it, until `$HOME/finish` exists.
fn copying(package: &Package, title: &str) {
    let script = format!(
        "printf '\\033]7501;state=working\\033\\\\'; printf '\\033]2;{title}\\007'; \
         until [ -e \"$HOME/finish\" ] || [ \"$SECONDS\" -ge 120 ]; do \
         if [ -e \"$HOME/{title}.copy\" ]; then cat \"$HOME/{title}.copy\"; rm \"$HOME/{title}.copy\"; fi; \
         sleep 0.05; done"
    );
    let args = ["exec", "--headless", "/bin/bash", "-c", &script];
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
    terminal.send("\x1ds").unwrap();
    terminal
        .wait_for_screen(TIMEOUT, |screen| {
            let running = |label| {
                screen
                    .lines()
                    .any(|line| line.contains("Running") && line.contains(label))
            };
            running("Alpha") && running("Beta")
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
        top.starts_with(label) && top.contains("Controlling") && !screen.contains('║')
    };
    terminal
        .wait_for_screen(TIMEOUT, |screen| {
            controlled(screen, "Alpha") || controlled(screen, "Beta")
        })
        .unwrap_or_else(|_| panic!("nothing on screen:\n{}", terminal.screen()));
    if controlled(&terminal.screen(), "Alpha") {
        ("Alpha", "Beta")
    } else {
        ("Beta", "Alpha")
    }
}

/// #476 acceptance (Monitor, against real daemons): a copy from a session
/// that is not selected raises a toast naming the session and the size,
/// never the text, and nothing reaches the host clipboard until prefix+c,
/// which does nothing while the session on screen holds no copy. Prefix+c
/// over the session list sends the highlighted session's copy, as one
/// OSC 52 write the host stores, and says so. A newer copy replaces the
/// session's own, another session's copy does not, a too-large report keeps
/// the previous copy and says so, and pressing prefix+c twice copies twice;
/// it copies over the key introduction and the Delete confirmation too, and
/// Enter on the confirmation's focused Cancel then deletes nothing.
#[test]
fn the_monitor_offers_each_copy_and_writes_one_only_on_prefix_c() {
    let package = Package::new();
    configure(&package, json!({}));
    let mut terminal = monitor_with_two(&package);
    let (shown, other) = on_screen(&mut terminal);
    print(&package, other, &osc52(b"Hello"));
    let copied = format!("{other}: copied 5 B");
    shows(
        &mut terminal,
        &[&copied, "select it and press Ctrl+] then c"],
    );
    terminal.send("\x1dc").unwrap();
    terminal.send(format!("\x1ds{other}")).unwrap();
    terminal.send("\x1dc").unwrap();
    stores_are(&terminal, &["Hello"]);
    shows(&mut terminal, &["Sent to your terminal's clipboard"]);
    chosen(&mut terminal, other);
    print(&package, shown, &osc52(b"World"));
    print(&package, other, &osc52(b"Newer"));
    shows(
        &mut terminal,
        &[&copied, "Ctrl+] then c sends it to your clipboard"],
    );
    print(&package, other, &osc52(&[b'x'; 65_537]));
    let too_large = format!("{other}: copy too large to offer (over 64 KiB)");
    shows(
        &mut terminal,
        &[&too_large, "the previous copy is still available"],
    );
    terminal.send("\x1dc").unwrap();
    terminal.send("\x1dc").unwrap();
    stores_are(&terminal, &["Hello", "Newer", "Newer"]);
    terminal.send("\x1d?").unwrap();
    shows(&mut terminal, &["Continue (Enter)"]);
    terminal.send("\x1dc").unwrap();
    stores_are(&terminal, &["Hello", "Newer", "Newer", "Newer"]);
    terminal.send("\r").unwrap();
    terminal.send(format!("\x1ds{other}\x1b[3~")).unwrap();
    shows(&mut terminal, &["Delete session", "[ Cancel ]"]);
    terminal.send("\x1dc").unwrap();
    stores_are(&terminal, &["Hello", "Newer", "Newer", "Newer", "Newer"]);
    terminal.send("\r").unwrap();
    terminal
        .wait_for_screen(TIMEOUT, |screen| !screen.contains("Delete session"))
        .unwrap();
    let screen = terminal.screen();
    for text in ["Hello", "World", "Newer"] {
        assert!(!screen.contains(text), "{text} drawn:\n{screen}");
    }
    terminal.send("\x1dx").unwrap();
    assert_eq!(terminal.wait_exit(TIMEOUT).unwrap(), 0);
    assert_eq!(stores(&terminal).len(), 5);
    finish(&package);
    package.assert_clean();
}

/// #476 (owner decision, 2026-11-29: `client.clipboard` "passthrough"):
/// `c2 exec` started under passthrough forwards a session's clipboard write
/// to the host exactly as it was made, and still strips a read.
#[test]
fn passthrough_lets_direct_attach_write_the_host_clipboard() {
    let Some(bash) = controlled_bash() else {
        return;
    };
    let package = Package::new();
    configure(&package, json!({ "clipboard": "passthrough" }));
    let mut exec = exec_bash(&package, &bash);
    let typed =
        "printf '\\033\\13552;c;?\\007\\033\\13552;c;SGk=\\007'; printf '%s-%s\\n' passed done\n";
    type_until(&mut exec, typed, "passed-done");
    stores_are(&exec, &["Hi"]);
    let requests = exec.host_requests();
    assert!(
        !requests
            .iter()
            .any(|request| request.starts_with("ClipboardLoad")),
        "{requests:?}"
    );
    exec.send("exit 4\n").unwrap();
    assert_eq!(exec.wait_exit(TIMEOUT).unwrap(), 4);
    drop(exec);
    package.assert_clean();
}

/// #476 (owner decision, 2026-11-29: the monitor under "passthrough"): a
/// copy from the session on screen reaches the host at once, with no toast
/// and nothing held; a copy from a session not on screen never reaches it,
/// and prefix+c does nothing.
#[test]
fn passthrough_monitor_writes_only_the_session_on_screen() {
    let package = Package::new();
    configure(&package, json!({ "clipboard": "passthrough" }));
    let mut terminal = monitor_with_two(&package);
    let (shown, other) = on_screen(&mut terminal);
    print(&package, other, &osc52(b"Hidden"));
    print(&package, other, b"");
    print(&package, shown, &osc52(b"Shown"));
    stores_are(&terminal, &["Shown"]);
    terminal.send("\x1dc").unwrap();
    print(&package, shown, &osc52(b"Again"));
    stores_are(&terminal, &["Shown", "Again"]);
    let screen = terminal.screen();
    assert!(!screen.contains("copied"), "{screen}");
    terminal.send("\x1dx").unwrap();
    assert_eq!(terminal.wait_exit(TIMEOUT).unwrap(), 0);
    assert_eq!(stores(&terminal).len(), 2);
    finish(&package);
    package.assert_clean();
}
