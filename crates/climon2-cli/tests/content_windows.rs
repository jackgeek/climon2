//! WLNK-06 on Windows (#552; spec #488, Fixtures): hub-side replay of every
//! content fixture, from every platform it was recorded on, to a packaged
//! Windows hub monitor under the Windows Terminal model. A link peer
//! stand-in relay replays the fixture's records (`climon2-link-peers`'
//! `replay`), and the hub monitor's terminal is held to expectations written
//! by hand from what each script does on each platform, never derived from
//! a recording. `climon2-e2e`'s `content` does the same on macOS and Linux.
#![cfg(windows)]
// Each test binary uses part of it.
#[allow(dead_code)]
mod support;

use climon2_link_peers::{
    content::{self, Entry, Fixture},
    replay::{self, GoOn, Replay},
    stand_in::{StandInRelay, archive},
};
use climon2_test_term::{HostModel, HostSignal, Terminal, hook_clock::StillClock};
use std::sync::{Arc, Mutex};
use support::{
    hub::{Hub, escape},
    pair::outside,
};

climon2_test_term::outside_relay!();

const MODEL: HostModel = HostModel::WindowsTerminal;

/// Replays every recording of `script` to a packaged hub monitor, as wide
/// as [`Hub`] makes it, showing the session it controls, and holds its terminal to
/// `expected`.
fn replayed(script: &str, expected: impl Fn(&mut Shown)) {
    replays(script, |replay| (replay, GoOn::default()), expected);
}

/// [`replayed`], each replay stopping in front of the first output that
/// prints `before` until `expected` calls [`Shown::go_on`]. What the
/// recording shows only up to there then lasts until `expected` has seen it.
fn replayed_held(script: &str, before: &str, expected: impl Fn(&mut Shown)) {
    replays(script, |replay| replay.held(before), expected);
}

/// Runs `expected` on each recording of `script`, its replay held as `held`
/// says.
fn replays(script: &str, held: impl Fn(Replay) -> (Replay, GoOn), expected: impl Fn(&mut Shown)) {
    let fixtures: Vec<Fixture> = content::recorded()
        .into_iter()
        .filter(|fixture| fixture.script == script)
        .collect();
    assert!(!fixtures.is_empty(), "no recording of {script}");
    for fixture in fixtures {
        let (replay, go_on) = held(replay_of(&fixture));
        let heard = Arc::new(Mutex::new(Vec::new()));
        let log = Arc::clone(&heard);
        let stand_in =
            StandInRelay::serving(move || replay::script(replay.clone(), Arc::clone(&log)));
        let hub = Hub::new(serde_json::json!({})).unwrap();
        hub.pair(&stand_in.address().to_string(), stand_in.pin());
        hub.ran(&["monitor", "edit", "stand-in", "--name", "recorded"]);
        let mut terminal = watching(&hub);
        escape(&mut terminal);
        let mut shown = Shown {
            name: fixture.name(),
            platform: fixture.platform.clone(),
            terminal,
            heard,
            go_on,
        };
        expected(&mut shown);
        hub.leave(shown.terminal);
        stand_in.finish();
    }
}

/// `hub`'s monitor. The stand-in's link clock stands still in a test build,
/// so it sends no keepalive: the monitor's links stand still too, or once
/// 15 seconds have passed on it, as they do on a loaded machine, it finds
/// the stand-in's link silent and drops it. A release archive has no hook,
/// and there both keep real time.
fn watching(hub: &Hub) -> Terminal {
    if archive() {
        return hub.monitor(MODEL);
    }
    let still = StillClock::stopped(hub.home.0.path().join("monitor-link-clock"));
    let file = still.file().to_str().unwrap();
    hub.monitor_with(MODEL, &[("CLIMON2_MONITOR_LINK_CLOCK", file)])
}

/// Whether `screen` shows the links dialog of a hub monitor with chrome
/// off, as [`Hub::monitor`] starts it: a dialog with no frame, so no title,
/// whose table's headings are its sign. No recording prints them.
fn dialog_shown(screen: &str) -> bool {
    const HEADINGS: [&str; 6] = ["NAME", "STATE", "VERSION", "ADDRESS", "LAST", "LINKED"];
    screen.lines().any(|line| {
        let words: Vec<&str> = line.split_whitespace().collect();
        words.windows(HEADINGS.len()).any(|run| run == HEADINGS)
    })
}

fn replay_of(fixture: &Fixture) -> Replay {
    Replay::of(fixture.entries.iter().filter_map(|entry| match entry {
        Entry::Hub(stream, bytes) => Some((true, *stream, bytes.clone())),
        Entry::Relay(stream, bytes) => Some((false, *stream, bytes.clone())),
        Entry::Event(..) => None,
    }))
}

/// The hub monitor's terminal during one replay.
struct Shown {
    name: String,
    platform: String,
    terminal: Terminal,
    heard: replay::Heard,
    go_on: GoOn,
}

impl Shown {
    fn windows(&self) -> bool {
        self.platform == "windows"
    }

    /// Lets a held replay go on.
    fn go_on(&self) {
        self.go_on.go_on();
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

    /// Waits until the hub monitor has acted on everything it was sent so
    /// far: it opens its links dialog and closes it again, keys it reads
    /// after all of that, so whatever it was to write to its terminal for
    /// what came before is written by the time the dialog has gone.
    fn settle(&mut self) {
        self.terminal.send("\x1dl").unwrap();
        self.dialog(true);
        escape(&mut self.terminal);
        self.dialog(false);
    }

    /// Waits until the links dialog is shown, or has gone.
    fn dialog(&mut self, shown: bool) {
        let found = self
            .terminal
            .wait_for_screen(|screen| dialog_shown(screen) == shown);
        if found.is_err() {
            panic!(
                "{}: the links dialog never {}:\n{}",
                self.name,
                ["went", "opened"][usize::from(shown)],
                self.terminal.screen()
            );
        }
    }
}

/// Paths and titles: the non-ASCII title is the session's label, the
/// non-ASCII text and the argument that is not valid text show as the
/// session printed them, with U+FFFD for what is not, and no title of the
/// session's ever becomes the hub monitor's terminal's own.
///
/// The recorded session sets a second title right before it prints
/// `second`, which on Windows replaces the first on the screen, so the
/// replay is held there until the first has been seen (#1860).
#[test]
fn wlnk_06_a_recorded_sessions_paths_and_titles_are_shown_as_inert_text() {
    outside(|| {
        replayed_held("paths-and-titles", "second", |shown| {
            shown.row(0, &["t\u{ef}tle-one \u{2713}", "Controlling"]);
            let printed = if shown.windows() {
                "na\u{ef}ve \u{2713} caf\u{e9}-\u{fffd}"
            } else {
                "na\u{ef}ve \u{2713} caf\u{fffd}"
            };
            shown.row(1, &[printed]);
            shown.go_on();
            shown.row(2, &["second"]);
            if shown.windows() {
                // The unpaired surrogate in the second title shows as U+FFFD.
                // The status is the recording's last record, after that title.
                shown.row(0, &["t\u{ef}tle-\u{fffd}-two", "Running", "Controlling"]);
            }
            shown.settle();
            let title = shown.terminal.title().unwrap_or_default();
            assert!(!title.contains("tle-"), "{}: titled {title:?}", shown.name);
        });
    });
}

/// The full-screen program: on macOS and Linux the TUI fixture's status line
/// shows the size, a click and a paste arriving, then its redraw at the new
/// size; on Windows Microsoft Edit shows its file, takes the paste, and
/// shows it again once redrawn at the new size.
#[test]
fn wlnk_06_a_recorded_full_screen_program_takes_clicks_pastes_and_redraws() {
    outside(|| {
        replayed("full-screen", |shown| {
            if shown.windows() {
                // Edit's title comes before it has drawn its screen and
                // turned its mouse on: its menu bar comes after.
                shown.row(0, &["tui.txt", "Controlling"]);
                shown.row(1, &["File  Edit  View  Help"]);
                shown.settle();
                shown.terminal.send("\x1b[<0;10;5M\x1b[<0;10;5m").unwrap();
                shown.terminal.paste("pasted").unwrap();
                shown.shows("pasted");
                shown.terminal.resize(31, 100).unwrap();
                // `pasted` is on the screen already: the sign of the redraw
                // is the monitor's resize to 30 by 100, then Edit's status
                // bar on the new last row, whole only at the new width.
                shown.resized(30, 100);
                shown.row(30, &["[Plain Text]", "[tui.txt]"]);
                shown.row(2, &["pasted"]);
                return;
            }
            shown.row(0, &["climon2-tui-fixture", "Controlling"]);
            // What the recorded session printed: the replay plays it as
            // recorded, whatever size the hub monitor asks for.
            shown.row(1, &["size=29x120 cursor-ok mouse-wait paste-wait"]);
            shown.terminal.send("\x1b[<0;10;5M\x1b[<0;10;5m").unwrap();
            shown.row(1, &["mouse-ok"]);
            shown.terminal.paste("pasted").unwrap();
            shown.row(1, &["paste-ok"]);
            shown.terminal.resize(31, 100).unwrap();
            shown.row(1, &["size=30x100 cursor-ok mouse-ok paste-ok"]);
        });
    });
}

/// Reports: the blocked status makes the session Needs attention, which the
/// hub monitor reports to its own terminal as attention.
#[test]
fn wlnk_06_a_recorded_sessions_reports_raise_attention() {
    outside(|| {
        replayed("reports", |shown| {
            shown.shows("reporting");
            shown.shows("reported");
            // As in `climon2-e2e`'s `content`: the status bar may not show
            // the status beside this recording's long label (#855, too
            // narrow); the attention report below is what Needs attention
            // makes the hub monitor send.
            let what = format!("{}: the attention report", shown.name);
            climon2_test_term::give_up::wait_for(&what, || {
                let signals = shown.terminal.host_signals();
                signals
                    .iter()
                    .any(|signal| {
                        matches!(signal, HostSignal::Osc7501(report)
                            if report.windows(13).any(|window| window == b"state=blocked"))
                    })
                    .then_some(())
            });
        });
    });
}

/// A clipboard copy: the session's copy never reaches the hub monitor's
/// terminal's clipboard, and the session's output around it shows.
#[test]
fn wlnk_06_a_recorded_clipboard_copy_never_writes_the_hub_monitors_clipboard() {
    outside(|| {
        replayed("clipboard", |shown| {
            shown.shows("copying");
            shown.shows("copied");
            shown.settle();
            let stores: Vec<_> = shown
                .terminal
                .host_requests()
                .into_iter()
                .filter(|request| request.starts_with("ClipboardStore"))
                .collect();
            assert!(stores.is_empty(), "{}: {stores:?}", shown.name);
        });
    });
}

/// Ending: the session's last output stays shown, and it is listed as failed
/// with its status, 3 on macOS and Linux and `0xC000013A` (3221225786) on
/// Windows; its control slot reads `Read-only` (#1483).
#[test]
fn wlnk_06_a_recorded_sessions_end_shows_its_status() {
    outside(|| {
        replayed("ending", |shown| {
            shown.shows("ending");
            shown.shows("bye");
            // An NTSTATUS shows in hexadecimal, and its status slot widens
            // to show it whole (#658).
            let failed = if shown.windows() {
                "Failed (0xC000013A)"
            } else {
                "Failed (exit 3)"
            };
            shown.row(0, &[failed]);
        });
    });
}
