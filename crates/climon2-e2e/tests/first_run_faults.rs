//! The first-run toast cut short (KEY-10, #2070;
//! docs/for-humans/behaviour/monitor/keys.md) through the packaged monitor,
//! whose interface clock (`CLIMON2_MONITOR_INTERFACE_CLOCK`) stands still
//! where the test puts it: before the toast's title is drawn, or during its
//! hold, however slow the machine is. A release archive has no such clock,
//! so there these tests return early.
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use climon2_test_term::{Terminal, give_up, hook_clock::StillClock};
use std::{fs, path::PathBuf};
use support::{Package, collapsed};

const ROWS: u16 = 30;
const COLS: u16 = 120;
const TITLE: &str = "Press Ctrl+P for commands";
/// A cell of the toast: it is 29 across, 2 from the host's right edge, and
/// 3 down, 1 from its bottom.
const TOAST: (usize, usize) = (27, 100);
/// At the default timings the border draws for 400 ms, and the title then
/// shows for 2000.
const DRAWING: u64 = 200;
const HOLDING: u64 = 1000;
const GONE: u64 = 10_000;

/// Whether the suite runs against a release archive.
fn archive() -> bool {
    std::env::var_os("CLIMON2_E2E_ARCHIVE").is_some()
}

fn preferences(package: &Package) -> PathBuf {
    let home = package.isolation.climon2_home();
    home.join("monitor-preferences.toml")
}

/// Whether the home's preferences say that the first-run toast has shown.
fn saved(package: &Package) -> bool {
    let saved = fs::read_to_string(preferences(package)).unwrap_or_default();
    saved.contains("first_run_hint_shown = true")
}

/// `c2 monitor` on a clock that stands still from its start, once it has
/// drawn its first frame, with which any first toast begins. That frame may
/// show the startup progress or, had discovery ended by then, the empty
/// monitor, and until the clock moves or a key comes no other is due: so
/// any text will do, and waiting for one of the two could last for ever.
fn monitor(package: &Package) -> (Terminal, StillClock) {
    let clock = StillClock::stopped(package.isolation.home().join("interface-clock"));
    let mut command = package.command("c2");
    command.arg("monitor");
    command.env("CLIMON2_MONITOR_INTERFACE_CLOCK", clock.file());
    let terminal = Terminal::spawn(command, ROWS, COLS).unwrap();
    until(&terminal, "the first frame", |screen| {
        !screen.trim().is_empty()
    });
    (terminal, clock)
}

/// Waits until the host's screen `shows` what is asked of it.
fn until(terminal: &Terminal, what: &str, mut shows: impl FnMut(&str) -> bool) {
    let shown = give_up::poll_for(|| shows(&terminal.screen()).then_some(()));
    assert!(shown.is_some(), "never {what}:\n{}", terminal.screen());
}

/// Everything the host received.
fn received(terminal: &Terminal) -> String {
    String::from_utf8_lossy(&terminal.received()).into_owned()
}

/// Whether `screen` shows any of the toast's border.
fn bordered(screen: &str) -> bool {
    screen.contains(['╭', '╮', '╰', '╯'])
}

/// The monitor with the toast's border half drawn and no title yet.
fn drawing(package: &Package) -> (Terminal, StillClock) {
    let (terminal, clock) = monitor(package);
    clock.set(DRAWING);
    until(&terminal, "the border half drawn", bordered);
    assert!(!terminal.screen().contains(TITLE), "{}", terminal.screen());
    (terminal, clock)
}

/// The monitor with the toast's title showing. Its hold cannot end, as the
/// clock stands still.
fn holding(package: &Package) -> (Terminal, StillClock) {
    let (terminal, clock) = monitor(package);
    clock.set(HOLDING);
    until(&terminal, "the title", |screen| screen.contains(TITLE));
    (terminal, clock)
}

/// A restart shows no first-run toast: a notice raised after the monitor
/// started is the first toast to show.
fn never_again(package: &Package) {
    let (mut terminal, clock) = monitor(package);
    // The bell's notice would wait behind it.
    terminal.send("\x10toggle bell\r").unwrap();
    let mut now = 0;
    until(&terminal, "the bell's notice", |screen| {
        now += 100;
        clock.set(now);
        screen.contains("│ Bell off │")
    });
    assert!(!received(&terminal).contains(TITLE), "it showed again");
    collapsed::exited(terminal);
}

/// KEY-10 (Fault): dismissed while its border draws, the first-run toast
/// goes without its title and is not saved as shown: the next start shows
/// it. Dismissed during its hold it was saved already, and never shows
/// again.
#[test]
fn key_10_a_first_run_toast_dismissed_before_its_title_is_not_saved() {
    if archive() {
        return;
    }
    let package = Package::new();
    let (mut terminal, clock) = drawing(&package);
    collapsed::click(&mut terminal, TOAST);
    // The palette opening shows that the click before it was taken.
    terminal.send("\x10").unwrap();
    until(&terminal, "the palette", |screen| {
        screen.contains("Type a command")
    });
    terminal.send(collapsed::ESCAPE).unwrap();
    until(&terminal, "the palette closed", |screen| {
        !screen.contains("Type a command")
    });
    clock.set(GONE);
    until(&terminal, "the toast gone", |screen| !bordered(screen));
    assert!(!received(&terminal).contains(TITLE), "its title showed");
    collapsed::exited(terminal);
    assert!(!saved(&package));

    let (mut terminal, clock) = holding(&package);
    give_up::wait_for("the toast saved as shown", || saved(&package).then_some(()));
    collapsed::click(&mut terminal, TOAST);
    clock.set(GONE);
    until(&terminal, "the toast gone", |screen| !bordered(screen));
    collapsed::exited(terminal);
    assert!(saved(&package));
    never_again(&package);
    package.assert_clean();
}

/// KEY-10 (Fault): a monitor exited while the first-run toast's border
/// draws does not save it as shown, and the next start shows it; one exited
/// as soon as its title shows, its hold not over, does.
#[test]
fn key_10_an_exit_before_the_first_run_toasts_title_is_not_saved() {
    if archive() {
        return;
    }
    let package = Package::new();
    let (terminal, _clock) = drawing(&package);
    collapsed::exited(terminal);
    assert!(!saved(&package));

    let (terminal, _clock) = holding(&package);
    collapsed::exited(terminal);
    assert!(saved(&package));
    never_again(&package);
    package.assert_clean();
}
