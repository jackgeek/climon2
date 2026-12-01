//! What the Windows Pair suites that drive remote sessions share (#550),
//! as `climon2-e2e`'s `support/remote.rs` is on Unix: sessions on a
//! relay's machine that a test watches and steers through files in the
//! relay home's work folder, and the local clients on that machine.
use super::{TIMEOUT, hub::lists, pair::RelayHome, wait};
use climon2_test_term::{HostSettings, JobShape, Options, Terminal};
use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
    thread,
    time::{Duration, Instant},
};

pub const VIEWED_ELSEWHERE: &str = "This session is being viewed elsewhere.";
/// The take-control key, Ctrl+T.
pub const TAKE_CONTROL: &str = "\x14";

/// A session on `relay`'s machine titled `title` that reports `working`,
/// writes each key it receives to `<title>.got` in the work folder, shows
/// its size on its second row as `SIZE <rows> <cols>`, reports the state
/// written to `<title>.state`, and shows on its third row, once, each text
/// written to `<title>.say`, until the work folder holds `finish`. Its id.
pub fn watched(relay: &RelayHome, title: &str) -> String {
    relay.headless(&watching(title))
}

/// What a [`watched`] session titled `title` runs.
fn watching(title: &str) -> String {
    let script = r#"param($Dir)
$Title = 'TITLE'
$e = [char]27; $b = [char]7
[Console]::TreatControlCAsInput = $true
[Console]::Write("$e]7501;state=working$e\")
[Console]::Write("$e]2;$Title$b")
$got = Join-Path $Dir "$Title.got"
[IO.File]::WriteAllText($got, '')
$p = ''; $w = ''
while (-not (Test-Path "$Dir\finish")) {
    $s = "$([Console]::WindowHeight) $([Console]::WindowWidth)"
    if ($s -ne $p) { [Console]::Write("$e[2;1HSIZE $s$e[K"); $p = $s }
    $state = Join-Path $Dir "$Title.state"
    $r = if (Test-Path $state) { [IO.File]::ReadAllText($state) } else { '' }
    if ($r -and $r -ne $w) { [Console]::Write("$e]7501;state=$r$e\"); $w = $r }
    $say = Join-Path $Dir "$Title.say"
    if (Test-Path $say) {
        [Console]::Write("$e[3;1H$([IO.File]::ReadAllText($say))$e[K")
        Remove-Item $say
    }
    while ([Console]::KeyAvailable) {
        [IO.File]::AppendAllText($got, [string][Console]::ReadKey($true).KeyChar)
    }
    Start-Sleep -Milliseconds 50
}
"#;
    script.replace("TITLE", title)
}

/// As [`watched`], but an ordinary session: started attached in a console
/// of its own by `c2 exec`, which then detaches, so it runs with no client
/// and would end if a client that was its last participant went without
/// leaving. Its id.
pub fn ordinary(relay: &RelayHome, title: &str) -> String {
    let before = listed(relay);
    let script = relay.work().join(format!("{title}.ps1"));
    fs::write(&script, watching(title)).unwrap();
    let pwsh = climon2_test_term::controlled_pwsh().expect("the relay has pwsh");
    let line = format!(
        "c2 exec {} -NoLogo -NoProfile -ExecutionPolicy Bypass -File {} {}",
        super::quoted(&pwsh.display().to_string()),
        super::quoted(&script.display().to_string()),
        super::quoted(&relay.work().display().to_string()),
    );
    let mut terminal = run(relay, &line, 24, 80);
    shows(&mut terminal, "SIZE 24 80");
    let id = listed(relay)
        .into_iter()
        .find(|id| !before.contains(id))
        .expect("the new session is listed");
    // Keys typed while a client restores are dropped: it detaches only
    // once its restoration is over, which a live line shows.
    past_restoration(relay, &mut terminal, title, "LIVE-ordinary");
    terminal.send("\x1dd").unwrap();
    shows(
        &mut terminal,
        &format!("climon2: detached from session {id}"),
    );
    id
}

/// `c2 list --json` on `relay`'s machine, parsed.
pub fn list(relay: &RelayHome) -> Vec<serde_json::Value> {
    let output = c2(relay, &["list", "--json"]);
    assert!(output.status.success(), "{output:?}");
    serde_json::from_slice(&output.stdout).unwrap()
}

/// The ids of the sessions `c2 list` shows on `relay`'s machine.
pub fn listed(relay: &RelayHome) -> Vec<String> {
    list(relay)
        .iter()
        .map(|session| session["session_id"].as_str().unwrap().to_owned())
        .collect()
}

/// Whether `c2 list` on `relay`'s machine says session `id` has a
/// controller.
pub fn controlled(relay: &RelayHome, id: &str) -> bool {
    let sessions = list(relay);
    let session = sessions
        .iter()
        .find(|session| session["session_id"] == id)
        .unwrap_or_else(|| panic!("{id} is listed: {sessions:?}"));
    session["state"]["controlled"] == true
}

/// Waits until session `id` on `relay`'s machine has a controller, or has
/// none, as `wanted` says.
pub fn controlled_until(relay: &RelayHome, id: &str, wanted: bool) {
    let deadline = Instant::now() + TIMEOUT;
    while controlled(relay, id) != wanted {
        assert!(
            Instant::now() < deadline,
            "{id} controlled is not {wanted}\nLOGS:\n{}",
            super::evidence()
        );
        thread::sleep(Duration::from_millis(50));
    }
}

/// A session titled `title`, reporting `working`, that writes whatever
/// `<title>.copy` in the work folder holds, then removes it, until the work
/// folder holds `finish`. Its id.
pub fn copying(relay: &RelayHome, title: &str) -> String {
    let script = r#"param($Dir)
$Title = 'TITLE'
$e = [char]27; $b = [char]7
[Console]::Write("$e]7501;state=working$e\")
[Console]::Write("$e]2;$Title$b")
$copy = Join-Path $Dir "$Title.copy"
while (-not (Test-Path "$Dir\finish")) {
    if (Test-Path $copy) {
        [Console]::Write([IO.File]::ReadAllText($copy))
        Remove-Item $copy
    }
    Start-Sleep -Milliseconds 50
}
"#;
    relay.headless(&script.replace("TITLE", title))
}

/// Writes `text` to `name` in `relay`'s work folder in one rename, once the
/// session has taken what was there before.
fn hand(relay: &RelayHome, name: &str, text: &[u8]) {
    let pending = relay.work().join(name);
    let deadline = Instant::now() + TIMEOUT;
    while pending.exists() {
        assert!(
            Instant::now() < deadline,
            "{name} was never taken\nLOGS:\n{}",
            super::evidence()
        );
        thread::sleep(Duration::from_millis(20));
    }
    let staged = relay.work().join(format!("{name}.new"));
    fs::write(&staged, text).unwrap();
    fs::rename(staged, pending).unwrap();
}

/// Has the [`watched`] session `title` report `state`.
pub fn report_state(relay: &RelayHome, title: &str, state: &str) {
    let staged = relay.work().join(format!("{title}.state.new"));
    fs::write(&staged, state).unwrap();
    fs::rename(staged, relay.work().join(format!("{title}.state"))).unwrap();
}

/// Has the [`watched`] session `title` show `text` as live output, and
/// waits until `terminal` shows it: proof that a client just granted
/// control is past its restoration, as keys typed during one are dropped.
pub fn past_restoration(relay: &RelayHome, terminal: &mut Terminal, title: &str, text: &str) {
    hand(relay, &format!("{title}.say"), text.as_bytes());
    shows(terminal, text);
}

/// Has the [`copying`] session `title` write `bytes`.
pub fn print(relay: &RelayHome, title: &str, bytes: &[u8]) {
    hand(relay, &format!("{title}.copy"), bytes);
}

/// Forgets what the [`watched`] session `title` has received so far.
pub fn forget_received(relay: &RelayHome, title: &str) {
    fs::write(relay.work().join(format!("{title}.got")), "").unwrap();
}

/// Waits until the [`watched`] session `title` has received exactly
/// `expected`.
pub fn received_by(relay: &RelayHome, title: &str, expected: &str) {
    let path = relay.work().join(format!("{title}.got"));
    let deadline = Instant::now() + TIMEOUT;
    loop {
        let got = fs::read_to_string(&path).unwrap_or_default();
        if got == expected {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "received {got:?}\nLOGS:\n{}",
            super::evidence()
        );
        thread::sleep(Duration::from_millis(20));
    }
}

/// The session metadata files in `relay`'s home, sorted.
pub fn sessions(relay: &RelayHome) -> Vec<String> {
    let folder = relay.home.home().join("sessions");
    let mut names: Vec<_> = fs::read_dir(folder)
        .into_iter()
        .flatten()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name.ends_with(".pty"))
        .collect();
    names.sort();
    names
}

/// Waits until `done` holds of `relay`'s session metadata.
pub fn sessions_until(relay: &RelayHome, done: impl Fn(&[String]) -> bool) {
    let deadline = Instant::now() + TIMEOUT;
    while !done(&sessions(relay)) {
        assert!(
            Instant::now() < deadline,
            "{:?}\nLOGS:\n{}",
            sessions(relay),
            super::evidence()
        );
        thread::sleep(Duration::from_millis(20));
    }
}

/// The library logs a client of session `id` created in `relay`'s home, by
/// name: one per client instance, each ending in its generation.
pub fn library_logs(relay: &RelayHome, id: &str) -> Vec<String> {
    let folder = relay.home.home().join("logs").join(id);
    let mut logs: Vec<_> = fs::read_dir(folder)
        .into_iter()
        .flatten()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with("library-"))
        .collect();
    logs.sort();
    logs
}

/// Opens the selector, searches for `text` and selects its one row once
/// it is Running: Enter acquires only a row whose client is connected.
///
/// A search highlights the first row it matches when typed, and a row that
/// comes to match later is not highlighted: in a monitor still starting, a
/// row's title can arrive after the search, and Enter would then choose
/// nothing. Down highlights the one match when nothing is, and moves no
/// highlight that is on it, so Enter waits for the row to be highlighted.
pub fn enter(monitor: &mut Terminal, text: &str) {
    monitor.send("\x1ds").unwrap();
    monitor.wait_for_text("╟", TIMEOUT).unwrap();
    monitor.send(text).unwrap();
    lists(monitor, &[&["Running", text]]);
    monitor.send("\x1b[B").unwrap();
    let deadline = Instant::now() + TIMEOUT;
    while !highlighted(monitor, text) {
        assert!(
            Instant::now() < deadline,
            "{text} never highlighted:\n{}",
            monitor.screen()
        );
        thread::sleep(Duration::from_millis(50));
    }
    monitor.send("\r").unwrap();
}

/// Whether the open selector's row naming `text` is highlighted: its cells
/// are reversed.
fn highlighted(monitor: &Terminal, text: &str) -> bool {
    monitor.screen().lines().enumerate().any(|(row, line)| {
        line.contains('║')
            && line.find(text).is_some_and(|at| {
                let column = line[..at].chars().count();
                monitor
                    .cells(row)
                    .get(column)
                    .is_some_and(|cell| cell.rendition.inverse)
            })
    })
}

/// Waits until `terminal` shows `text`.
pub fn shows(terminal: &mut Terminal, text: &str) {
    if terminal.wait_for_text(text, TIMEOUT).is_err() {
        panic!(
            "{text:?} never shown:\n{}\nLOGS:\n{}",
            terminal.screen(),
            super::evidence()
        );
    }
}

/// `c2 <args>` in `relay`'s home, outside any session.
pub fn c2(relay: &RelayHome, args: &[&str]) -> Output {
    let mut command = Command::new(relay.package.launcher());
    climon2_test_term::process_outside_any_session(&mut command)
        .args(args)
        .env("CLIMON2_HOME", relay.home.home())
        .env("LOCALAPPDATA", relay.home.local())
        .output()
        .unwrap()
}

/// Kills the session `id` on `relay`'s machine with `c2 kill`.
pub fn kill_session(relay: &RelayHome, id: &str) {
    let output = c2(relay, &["kill", id]);
    assert!(output.status.success(), "{output:?}");
}

/// `line`, run by a `pwsh` in `relay`'s home under its host model, in a
/// terminal of `rows` by `cols`.
fn run(relay: &RelayHome, line: &str, rows: u16, cols: u16) -> Terminal {
    let settings = HostSettings {
        model: relay.model(),
        job: JobShape::None,
    };
    let shell = relay.shell("LOCAL");
    let mut terminal =
        Terminal::spawn_hosted(shell, rows, cols, Options::default(), settings).unwrap();
    wait(&mut terminal, &relay.home, "LOCAL> ");
    super::enter(&mut terminal, line);
    terminal
}

/// `c2 attach <id>` on `relay`'s machine, in a terminal of 24 by 80.
pub fn attach(relay: &RelayHome, id: &str) -> Terminal {
    run(relay, &format!("c2 attach {id}"), 24, 80)
}

/// The packaged monitor on `relay`'s machine, in a terminal of 28 by 110,
/// without its key introduction or key hints, with its selector open.
pub fn local_monitor(relay: &RelayHome) -> Terminal {
    let home = relay.home.home();
    let suppressed = "{\"version\":1,\"suppress_key_introduction\":true}\n";
    fs::write(home.join("monitor-preferences.json"), suppressed).unwrap();
    fs::write(
        home.join("config.jsonc"),
        "{\"monitor\":{\"show_key_hints\":false}}",
    )
    .unwrap();
    let mut terminal = run(relay, "c2 m", 28, 110);
    let opened = terminal.wait_for_screen(TIMEOUT, |screen| {
        screen.lines().next().is_some_and(|row| {
            row.starts_with("No session selected") || row.trim_end().ends_with("s: sessions")
        })
    });
    if let Err(error) = opened {
        panic!("{error}\nLOGS:\n{}", relay.home.logs());
    }
    terminal.send("\x1ds").unwrap();
    wait(&mut terminal, &relay.home, "╟");
    terminal
}

/// The client library of the release `relay` runs.
pub fn client_library(relay: &RelayHome) -> PathBuf {
    relay.package.version().join("climon2_client.dll")
}
