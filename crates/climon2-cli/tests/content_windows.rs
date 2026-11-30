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
    replay::{self, Replay},
    stand_in::StandInRelay,
};
use climon2_test_term::{HostModel, HostSignal, Terminal};
use std::{
    sync::{Arc, Mutex},
    thread,
    time::Duration,
};
use support::{
    TIMEOUT,
    hub::{Hub, escape},
    pair::outside,
};

climon2_test_term::outside_relay!();

const MODEL: HostModel = HostModel::WindowsTerminal;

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
        let hub = Hub::new(serde_json::json!({})).unwrap();
        hub.pair(&stand_in.address().to_string(), stand_in.pin());
        hub.ran(&["monitor", "edit", "stand-in", "--name", "recorded"]);
        let mut terminal = hub.monitor(MODEL);
        escape(&mut terminal);
        let mut shown = Shown {
            name: fixture.name(),
            platform: fixture.platform.clone(),
            terminal,
            heard,
        };
        expected(&mut shown);
        hub.leave(shown.terminal);
        stand_in.finish();
    }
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
}

impl Shown {
    fn windows(&self) -> bool {
        self.platform == "windows"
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
            .wait_for_screen(TIMEOUT, |screen| screen.lines().nth(row).is_some_and(holds));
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
        if self.terminal.wait_for_text(text, TIMEOUT).is_err() {
            panic!(
                "{}: {text:?} never shown:\n{}\nthe hub monitor sent:\n{}",
                self.name,
                self.terminal.screen(),
                self.heard.lock().unwrap().join("\n")
            );
        }
    }

    /// Gives the hub monitor time to act on what it was last sent.
    fn settle(&self) {
        thread::sleep(Duration::from_millis(500));
    }
}

/// Paths and titles: the non-ASCII title is the session's label, the
/// non-ASCII text and the argument that is not valid text show as the
/// session printed them, with U+FFFD for what is not, and no title of the
/// session's ever becomes the hub monitor's terminal's own.
#[test]
fn wlnk_06_a_recorded_sessions_paths_and_titles_are_shown_as_inert_text() {
    outside(
        "wlnk_06_a_recorded_sessions_paths_and_titles_are_shown_as_inert_text",
        || {
            replayed("paths-and-titles", |shown| {
                shown.row(0, &["t\u{ef}tle-one \u{2713}", "Controlling"]);
                let printed = if shown.windows() {
                    "na\u{ef}ve \u{2713} caf\u{e9}-\u{fffd}"
                } else {
                    "na\u{ef}ve \u{2713} caf\u{fffd}"
                };
                shown.row(1, &[printed]);
                shown.row(2, &["second"]);
                shown.settle();
                let title = shown.terminal.title().unwrap_or_default();
                assert!(!title.contains("tle-"), "{}: titled {title:?}", shown.name);
            });
        },
    );
}

/// The full-screen program: on macOS and Linux the TUI fixture's status line
/// shows the size, a click and a paste arriving, then its redraw at the new
/// size; on Windows Microsoft Edit shows its file, takes the paste, and
/// shows it again once redrawn at the new size.
#[test]
fn wlnk_06_a_recorded_full_screen_program_takes_clicks_pastes_and_redraws() {
    outside(
        "wlnk_06_a_recorded_full_screen_program_takes_clicks_pastes_and_redraws",
        || {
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
                    shown.shows("pasted");
                    return;
                }
                shown.row(0, &["climon2-tui-fixture", "Controlling"]);
                shown.row(1, &["size=29x120 cursor-ok mouse-wait paste-wait"]);
                shown.terminal.send("\x1b[<0;10;5M\x1b[<0;10;5m").unwrap();
                shown.row(1, &["mouse-ok"]);
                shown.terminal.paste("pasted").unwrap();
                shown.row(1, &["paste-ok"]);
                shown.terminal.resize(31, 100).unwrap();
                shown.row(1, &["size=30x100 cursor-ok mouse-ok paste-ok"]);
            });
        },
    );
}

/// Reports: the blocked status makes the session Needs attention, which the
/// hub monitor reports to its own terminal as attention.
#[test]
fn wlnk_06_a_recorded_sessions_reports_raise_attention() {
    outside(
        "wlnk_06_a_recorded_sessions_reports_raise_attention",
        || {
            replayed("reports", |shown| {
                shown.shows("reporting");
                shown.shows("reported");
                shown.row(0, &["Needs attention", "Controlling"]);
                shown.settle();
                let signals = shown.terminal.host_signals();
                let blocked = signals.iter().any(|signal| {
                    matches!(signal, HostSignal::Osc7501(report)
                    if report.windows(13).any(|window| window == b"state=blocked"))
                });
                assert!(blocked, "{}: {signals:?}", shown.name);
            });
        },
    );
}

/// A clipboard copy: the session's copy never reaches the hub monitor's
/// terminal's clipboard, and the session's output around it shows.
#[test]
fn wlnk_06_a_recorded_clipboard_copy_never_writes_the_hub_monitors_clipboard() {
    outside(
        "wlnk_06_a_recorded_clipboard_copy_never_writes_the_hub_monitors_clipboard",
        || {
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
        },
    );
}

/// Ending: the session's last output stays shown, and it is listed as failed
/// with its status, 3 on macOS and Linux and `0xC000013A` (3221225786) on
/// Windows, and as ended.
#[test]
fn wlnk_06_a_recorded_sessions_end_shows_its_status() {
    outside("wlnk_06_a_recorded_sessions_end_shows_its_status", || {
        replayed("ending", |shown| {
            shown.shows("ending");
            shown.shows("bye");
            // The selector writes an exit status in decimal, as for every
            // status; 0xC000013A is 3221225786, which its column cuts.
            let failed = if shown.windows() {
                "Failed (exit 32212"
            } else {
                "Failed (exit 3)"
            };
            shown.row(0, &[failed, "Ended"]);
        });
    });
}
