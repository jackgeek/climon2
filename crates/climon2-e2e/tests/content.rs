//! #518 (spec #488, Fixtures): hub-side replay of every content fixture,
//! from every platform it was recorded on. A packaged hub monitor pairs
//! with a link peer stand-in relay that replays the fixture's records
//! (`support/replay.rs`), and its terminal is held to expectations written
//! by hand from what each script does, never derived from a recording.
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[path = "../../climon2-link/tests/content/mod.rs"]
mod content;
#[allow(dead_code)]
mod support;

use climon2_test_term::{HostSignal, Terminal};
use content::{Entry, Fixture};
use std::{
    fs,
    sync::{Arc, Mutex},
};
use support::{
    Package,
    pair::{StillLinks, leave, pair_piped, rename},
    replay::{self, Replay},
    stand_in::StandInRelay,
};

/// The preference file a release writes once Don't show again is checked.
const SUPPRESSED: &str = "version = 1\nfirst_run_hint_shown = true\nchrome = false\n";

/// Replays every recording of `script` to a packaged hub monitor of 120 by
/// 30 cells showing the session it controls, and holds its terminal to
/// `expected`.
fn replayed(script: &str, expected: impl Fn(&mut Shown)) {
    let fixtures: Vec<Fixture> = content::recorded()
        .into_iter()
        .filter(|fixture| fixture.script == script)
        .collect();
    assert!(!fixtures.is_empty(), "no recording of {script}");
    for fixture in fixtures {
        let replay = replay_of(&fixture);
        let heard = Arc::new(Mutex::new(Vec::new()));
        let log = Arc::clone(&heard);
        let stand_in =
            StandInRelay::serving(move || replay::script(replay.clone(), Arc::clone(&log)));
        let hub = Package::new();
        let pin = format!("{}\n", stand_in.pin());
        let output = pair_piped(&hub, &stand_in.address().to_string(), &pin, &[]);
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        rename(&hub, &["recorded"]);
        let mut shown = Shown {
            name: fixture.name(),
            platform: fixture.platform.clone(),
            terminal: watching(&hub),
            heard,
        };
        expected(&mut shown);
        leave(shown.terminal);
        stand_in.finish();
        hub.assert_clean();
    }
}

fn replay_of(fixture: &Fixture) -> Replay {
    Replay::of(fixture.entries.iter().filter_map(|entry| match entry {
        Entry::Hub(stream, bytes) => Some((true, *stream, bytes.clone())),
        Entry::Relay(stream, bytes) => Some((false, *stream, bytes.clone())),
        Entry::Event(..) => None,
    }))
}

/// The packaged hub monitor in a terminal of its own, without its key
/// introduction or key hints, showing the one session it controls. The
/// stand-in's link clock stands still in a test build, so it sends no
/// keepalive: the monitor's links stand still too, or once 15 seconds have
/// passed on it, as they do on a loaded machine, it finds the stand-in's
/// link silent and drops it.
fn watching(hub: &Package) -> Terminal {
    let home = hub.isolation.climon2_home();
    fs::write(home.join("monitor-preferences.toml"), SUPPRESSED).unwrap();
    fs::write(home.join("config.toml"), "tui.show_key_hints = false\n").unwrap();
    let mut command = hub.command("c2");
    command.arg("monitor");
    for (name, file) in StillLinks::new(hub).monitor() {
        command.env(name, file);
    }
    let mut terminal = Terminal::spawn(command, 30, 120).unwrap();
    terminal.check_on_drop(move |output| climon2_test_term::blanket::check_output(&home, output));
    terminal
}

/// The hub monitor's terminal during one replay.
struct Shown {
    name: String,
    platform: String,
    terminal: Terminal,
    heard: replay::Heard,
}

impl Shown {
    /// Whether the recording is Windows' (#552): its sessions are `pwsh`
    /// scripts and Microsoft Edit, which print through a ConPTY.
    fn windows(&self) -> bool {
        self.platform == "windows"
    }

    /// Waits until the screen holds `text` anywhere.
    fn shows(&mut self, text: &str) {
        if self.terminal.wait_for_text(text).is_err() {
            panic!(
                "{}: {text:?} never shown:\n{}\nthe hub monitor sent:\n{}",
                self.name,
                self.terminal.screen(),
                self.heard.lock().unwrap().join("\n")
            );
        }
    }

    /// Waits until row `row` holds each of `texts`, in order.
    fn row(&mut self, row: usize, texts: &[&str]) {
        let holds = |line: &str| {
            let mut rest = line;
            texts.iter().all(|text| match rest.find(text) {
                Some(at) => {
                    rest = &rest[at + text.len()..];
                    true
                }
                None => false,
            })
        };
        let found = self
            .terminal
            .wait_for_screen(|screen| screen.lines().nth(row).is_some_and(holds));
        if found.is_err() {
            panic!(
                "{}: row {row} never held {texts:?}:\n{}\nthe hub monitor sent:\n{}",
                self.name,
                self.terminal.screen(),
                self.heard.lock().unwrap().join("\n")
            );
        }
    }

    /// Waits until the stand-in heard the hub monitor resize the session to
    /// `rows` by `cols`. A host resize reaches the monitor outside the
    /// stream of keys, and the test terminal shows its own new size at once,
    /// so only the resize the monitor sends on is the sign it took it.
    fn resized(&self, rows: u32, cols: u32) {
        let geometry = format!("Geometry {{ columns: {cols}, rows: {rows} }}");
        let what = format!("{}: a resize to {rows}x{cols}", self.name);
        climon2_test_term::give_up::wait_for(&what, || {
            let heard = self.heard.lock().unwrap();
            let resize = |record: &String| record.contains("Resize(") && record.contains(&geometry);
            heard.iter().any(resize).then_some(())
        });
    }

    /// Waits until the hub monitor has sent its own terminal what
    /// `signalled` finds among the host signals it wrote.
    fn signalled(&self, signalled: impl Fn(&[HostSignal]) -> bool) {
        let what = format!("{}: a host signal", self.name);
        climon2_test_term::give_up::wait_for(&what, || {
            signalled(&self.terminal.host_signals()).then_some(())
        });
    }
}

/// Paths and titles: the non-ASCII title is the session's label, the
/// non-ASCII arguments and the one that is not UTF-8 show as the fixture
/// printed them, with U+FFFD for the byte that is not UTF-8, and no title
/// of the session's ever becomes the hub monitor's terminal's own.
#[test]
fn a_recorded_sessions_paths_and_titles_are_shown_as_inert_text() {
    replayed("paths-and-titles", |shown| {
        if shown.windows() {
            // The argument that is not valid text on Windows is UTF-16 with
            // an unpaired surrogate, which shows as U+FFFD.
            shown.row(0, &["t\u{ef}tle-one \u{2713}", "Controlling"]);
            shown.row(1, &["na\u{ef}ve \u{2713} caf\u{e9}-\u{fffd}"]);
        } else {
            shown.row(0, &["t\u{ef}tle-one \u{2713}", "Idle", "Controlling"]);
            shown.row(1, &["na\u{ef}ve \u{2713} caf\u{fffd}"]);
        }
        shown.row(2, &["second"]);
        // The rows' labels are the sessions' titles, so the monitor has read
        // every title by now, and writes its own terminal in order: a title
        // or a request it passed on would have arrived before these rows.
        let title = shown.terminal.title().unwrap_or_default();
        assert!(!title.contains("tle-"), "{}: titled {title:?}", shown.name);
        assert!(
            support::others_requests(&shown.terminal).is_empty(),
            "{}",
            shown.name
        );
    });
}

/// The full-screen program: its status line shows the size the hub
/// monitor gave it, then a click and a paste the hub monitor forwards
/// arriving, then its redraw at the size the hub monitor's terminal is
/// resized to, less the monitor's status bar.
#[test]
fn a_recorded_full_screen_program_takes_clicks_pastes_and_redraws() {
    replayed("full-screen", |shown| {
        if shown.windows() {
            // Microsoft Edit: its title comes before it has drawn its screen
            // and turned its mouse on; its menu bar comes after. It takes the
            // click and the paste, and shows the paste again once redrawn.
            shown.row(0, &["tui.txt", "Controlling"]);
            // The menu bar comes after Edit turned its mouse on, so the
            // monitor has read that by now and forwards the click.
            shown.row(1, &["File  Edit  View  Help"]);
            shown.terminal.send("\x1b[<0;10;5M\x1b[<0;10;5m").unwrap();
            shown.terminal.paste("pasted").unwrap();
            shown.shows("pasted");
            shown.terminal.resize(31, 100).unwrap();
            // `pasted` is on the screen already: the sign of the redraw is
            // the monitor's resize to 30 by 100, then Edit's status bar on
            // the new last row, whole only at the new width.
            shown.resized(30, 100);
            shown.row(30, &["[Plain Text]", "[tui.txt]"]);
            shown.row(2, &["pasted"]);
            return;
        }
        shown.row(0, &["climon2-tui-fixture", "Controlling"]);
        shown.row(1, &["size=29x120 cursor-ok mouse-wait paste-wait"]);
        // A left click on the session's fourth row, tenth column.
        shown.terminal.send("\x1b[<0;10;5M\x1b[<0;10;5m").unwrap();
        shown.row(1, &["mouse-ok"]);
        shown.terminal.paste("pasted").unwrap();
        shown.row(1, &["paste-ok"]);
        shown.terminal.resize(31, 100).unwrap();
        shown.row(1, &["size=30x100 cursor-ok mouse-ok paste-ok"]);
    });
}

/// Reports: the blocked status makes the session Needs attention, which
/// the hub monitor reports to its own terminal as attention, as it does for
/// a local session.
#[test]
fn a_recorded_sessions_reports_raise_attention() {
    replayed("reports", |shown| {
        shown.shows("reporting");
        shown.shows("reported");
        // The status bar cannot show the status beside this recording's
        // long label (#855, too narrow); the attention report below is
        // what Needs attention makes the hub monitor send.
        shown.signalled(|signals| {
            signals.iter().any(|signal| {
                matches!(signal, HostSignal::Osc7501(report)
                    if report.windows(13).any(|window| window == b"state=blocked"))
            })
        });
    });
}

/// A clipboard copy: the session's copy never reaches the hub monitor's
/// terminal's clipboard, and the session's output around it shows.
#[test]
fn a_recorded_clipboard_copy_never_writes_the_hub_monitors_clipboard() {
    replayed("clipboard", |shown| {
        shown.shows("copying");
        // The copy comes before `copied` in the session's output, which the
        // monitor reads in order and draws on its own terminal in order: a
        // clipboard write it passed on would have arrived before `copied`.
        shown.shows("copied");
        let requests = support::others_requests(&shown.terminal);
        assert!(requests.is_empty(), "{}: {requests:?}", shown.name);
    });
}

/// Ending: the session's last output stays shown, and it is listed as
/// failed with its exit status 3; its control slot is blank (#855).
#[test]
fn a_recorded_sessions_end_shows_its_status() {
    replayed("ending", |shown| {
        shown.shows("ending");
        shown.shows("bye");
        // Windows' 0xC000013A, an NTSTATUS, shows in hexadecimal, and its
        // status slot widens to show it whole (#658).
        let failed = ["Failed (exit 3)", "Failed (0xC000013A)"][usize::from(shown.windows())];
        shown.row(0, &[failed]);
    });
}
