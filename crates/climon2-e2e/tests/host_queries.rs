//! #854: the packaged monitor's own host queries and the kitty keyboard
//! protocol (docs/tui/terminal-queries.md). The monitor asks its host
//! without waiting, turns on only what the host answers during the wait,
//! undoes it on every exit path, and gives sessions the legacy bytes the
//! host would have sent without the kitty flag. The emulated host answers
//! as a kitty host, an xterm reporting Alt-sends-Escape reset, a legacy
//! host or no host at all. Tests that move the wait's clock or inject a
//! fault need test hooks; against a release archive they show only what
//! real time shows.
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use climon2_test_term::{HostSignal, Options, Terminal, give_up};
use nix::{
    sys::signal::{Signal, kill},
    unistd::Pid,
};
use std::{fs, path::Path, process::Stdio};
use support::{NO_TIPS, Package, assert_released, outer_with, scripted_to};

const ROWS: u16 = 30;
const COLS: u16 = 120;
/// The kitty flag's push and pop, and Alt-sends-Escape set and reset.
const PUSH: &[u8] = b"\x1b[>1u";
const POP: &[u8] = b"\x1b[<u";
const ALT_SET: &[u8] = b"\x1b[?1036h";
const ALT_RESET: &[u8] = b"\x1b[?1036l";
const LEAVE: &[u8] = b"\x1b[?1049l";

/// A kitty host that also reports Alt-sends-Escape reset.
fn kitty_host() -> Options {
    Options {
        kitty: true,
        alt_sends_escape_reset: true,
        ..Options::default()
    }
}

/// A host that answers nothing.
fn silent_host() -> Options {
    Options {
        replies: false,
        ..Options::default()
    }
}

fn archive() -> bool {
    std::env::var_os("CLIMON2_E2E_ARCHIVE").is_some()
}

/// Saves Don't show again and chrome off (the status bar, #855), patient
/// deadlines, and `config`. The shutdown and the final host phase are
/// patient too: a loaded machine can pass their defaults (the final host
/// phase's is 1 second) with nothing wrong, and the monitor then exits 125
/// (#1074, #1097).
fn configure(package: &Package, config: &str) {
    let home = package.isolation.climon2_home();
    fs::write(
        home.join("monitor-preferences.toml"),
        "version = 1\nfirst_run_hint_shown = true\nchrome = false\n",
    )
    .unwrap();
    let deadlines = [
        "load_ms",
        "start_ms",
        "operation_ms",
        "restoration_stall_ms",
        "delivery_stall_ms",
        "shutdown_ms",
        "final_host_ms",
    ]
    .map(|name| format!("{name} = 60000"))
    .join("\n");
    let config = format!("{NO_TIPS}{config}\n[monitor.limits.deadlines]\n{deadlines}\n");
    fs::write(home.join("config.toml"), config).unwrap();
}

/// A kept session titled `Alpha`, held at Running, its terminal raw and
/// silent, that appends every byte it receives to `$HOME/got`. Once
/// `$HOME/app` exists it turns on application cursor and keypad modes and
/// shows `APP`; once `$HOME/ask` exists it asks for the kitty protocol
/// and pushes its flag, and shows `ASKED`. It ends once `$HOME/finish`
/// exists.
fn recording(package: &Package) {
    let wait = |file: &str| {
        format!(
            "until [ -e \"$HOME/{file}\" ] || [ -e \"$HOME/finish\" ]; \
             do sleep 0.05; done"
        )
    };
    let script = format!(
        "printf '\\033]7501;state=working\\033\\\\'; printf '\\033]2;Alpha\\007'; \
         stty raw -echo; cat </dev/tty >\"$HOME/got\" & printf RAW; \
         {}; printf '\\033[?1h\\033=APP'; {}; printf '\\033[?u\\033[>1uASKED'; {}; kill $!",
        wait("app"),
        wait("ask"),
        wait("finish")
    );
    let args = ["exec", "--detached", "/bin/bash", "-c", &script];
    let output = scripted_to(package, "c2", &args, Stdio::piped());
    assert_eq!(output.status.code(), Some(0), "{output:?}");
}

/// Lets the session [`recording`] made take the step `file` starts.
fn step(package: &Package, file: &str) {
    fs::write(package.isolation.home().join(file), b"").unwrap();
}

/// Waits until the session has received exactly `expected`.
fn received(package: &Package, expected: &[u8]) {
    let path = package.isolation.home().join("got");
    give_up::wait_for(&format!("the session to get {expected:?}"), || {
        (fs::read(&path).unwrap_or_default() == expected).then_some(())
    });
}

/// `c2 monitor`, with `environment` before it, in an outer shell on a host
/// answering as `options` say.
fn monitor(package: &Package, environment: &str, options: Options) -> Terminal {
    let command = format!("{environment} c2 monitor");
    outer_with(
        package,
        Path::new("/bin/bash"),
        &command,
        (ROWS, COLS),
        options,
    )
}

/// Waits until `terminal`'s screen satisfies `shown`.
fn shows(terminal: &Terminal, what: &str, shown: impl Fn(&str) -> bool) {
    give_up::wait_for(what, || shown(&terminal.screen()).then_some(()));
}

/// Waits until the monitor shows Alpha controlled with its output, and
/// the session's cursor after it.
fn controlling(terminal: &Terminal) {
    give_up::wait_for("Alpha controlled", || {
        let screen = terminal.screen();
        let alpha = screen
            .lines()
            .next()
            .is_some_and(|top| top.starts_with("Alpha") && top.contains("   Controlling "));
        let raw = screen
            .lines()
            .nth(1)
            .is_some_and(|row| row.starts_with("RAW"));
        let cursor = terminal.cursor();
        (alpha && raw && (cursor.row, cursor.column, cursor.visible) == (1, 3, true)).then_some(())
    });
}

/// The monitor's general log so far.
fn monitor_log(package: &Package) -> String {
    let logs = package.logs().into_iter().filter(|path| {
        let name = path.file_name().unwrap().to_string_lossy();
        name.starts_with("monitor-")
    });
    logs.map(|path| fs::read_to_string(path).unwrap()).collect()
}

/// Waits until the monitor logged `text`.
fn logged(package: &Package, text: &str) {
    give_up::wait_for(&format!("{text:?} logged"), || {
        monitor_log(package).contains(text).then_some(())
    });
}

/// How often `needle` occurs in `bytes`.
fn count(bytes: &[u8], needle: &[u8]) -> usize {
    bytes
        .windows(needle.len())
        .filter(|window| *window == needle)
        .count()
}

fn position(bytes: &[u8], needle: &[u8]) -> Option<usize> {
    bytes
        .windows(needle.len())
        .position(|window| window == needle)
}

fn last_position(bytes: &[u8], needle: &[u8]) -> Option<usize> {
    bytes
        .windows(needle.len())
        .rposition(|window| window == needle)
}

/// The monitor's process ID.
fn monitor_pid(package: &Package) -> i32 {
    let monitors = package.monitor_pids();
    assert_eq!(monitors.len(), 1, "{monitors:?}");
    monitors[0]
}

/// Ends the session and checks nothing is left behind.
fn finish(package: &Package) {
    step(package, "finish");
    give_up::wait_for("the session to end", || {
        let sessions = package.isolation.climon2_home().join("sessions");
        let left = fs::read_dir(&sessions).map_or(0, |entries| {
            entries
                .filter(|entry| {
                    let path = entry.as_ref().unwrap().path();
                    path.extension().is_some_and(|ext| ext == "pty")
                })
                .count()
        });
        (left == 0).then_some(())
    });
    package.assert_clean();
}

/// TRM-09 and INP-02 (Monitor): on a kitty host the monitor pushes the
/// disambiguate flag and sets Alt-sends-Escape once each. Escape, `Alt+x`,
/// `Ctrl+Shift+S`, a cursor key and keypad keys reach the session as the
/// legacy bytes, in its normal and then its application cursor and keypad
/// modes. The session's own kitty query and push never reach the host,
/// which hears the monitor's query and push once.
#[test]
fn trm_09_a_kitty_hosts_keys_reach_a_session_as_legacy_bytes() {
    let package = Package::new();
    configure(&package, "");
    recording(&package);
    let mut terminal = monitor(&package, "", kitty_host());
    controlling(&terminal);
    logged(
        &package,
        "host queries answered kitty=true alt_sends_escape=true",
    );
    let keys = "\x1b[27u\x1b[120;3u\x1b[115;6u\x1b[A\x1b[57399u\x1b[57419u";
    terminal.send(keys).unwrap();
    let normal: &[u8] = b"\x1b\x1bx\x13\x1b[A0\x1b[A";
    received(&package, normal);
    step(&package, "app");
    shows(&terminal, "APP", |screen| screen.contains("APP"));
    terminal.send(keys).unwrap();
    let application: &[u8] = b"\x1b\x1bx\x13\x1bOA\x1bOp\x1bOA";
    received(&package, &[normal, application].concat());
    step(&package, "ask");
    shows(&terminal, "ASKED", |screen| screen.contains("ASKED"));
    let written = terminal.received();
    assert_eq!(count(&written, b"\x1b[?u"), 1);
    assert_eq!(count(&written, PUSH), 1);
    assert_eq!(count(&written, ALT_SET), 1);
    terminal.send("\x1dx").unwrap();
    assert_released(&package, &mut terminal, 0);
    finish(&package);
}

/// How the monitor is made to leave in [`trm_08_every_exit_path_undoes_what_the_answers_turned_on`].
#[derive(Clone, Copy, Debug)]
enum Exit {
    Prefix,
    Signal(Signal),
    /// A shared render failure, injected once the push reached the host.
    RenderFailure,
    /// A panic, injected once the push reached the host.
    Panic,
}

/// Runs an empty monitor on a host answering as `options` say, waits for
/// its answers, leaves it by `exit`, and gives what the host received.
/// With test hooks the wait's clock stands still, so only the primary
/// device attributes answer ends the wait however late a loaded machine
/// delivers the answers; against a release archive the wait still ends
/// after 1 second of real time (#1097).
fn left_by(package: &Package, options: Options, exit: Exit) -> Vec<u8> {
    let fault = match exit {
        Exit::RenderFailure => "CLIMON2_MONITOR_FAULT=kitty-draw",
        Exit::Panic => "CLIMON2_MONITOR_FAULT=kitty-panic",
        Exit::Prefix | Exit::Signal(_) => "",
    };
    let clock = package.isolation.home().join("query-clock");
    fs::write(&clock, "=0").unwrap();
    let environment = format!(
        "CLIMON2_MONITOR_QUERY_CLOCK={} {fault}",
        support::quote(&clock)
    );
    let before = monitor_log(package)
        .matches("host queries answered")
        .count();
    let mut terminal = monitor(package, &environment, options);
    give_up::wait_for("the host's answers", || {
        let answered = monitor_log(package)
            .matches("host queries answered")
            .count();
        (answered > before).then_some(())
    });
    let status = match exit {
        Exit::Prefix => {
            terminal.send("\x1dx").unwrap();
            0
        }
        Exit::Signal(signal) => {
            kill(Pid::from_raw(monitor_pid(package)), signal).unwrap();
            128 + signal as i32
        }
        Exit::RenderFailure => 125,
        Exit::Panic => 101,
    };
    if matches!(exit, Exit::Panic) {
        terminal.wait_for_text("OUTER-DONE=101").unwrap();
        // The unwinding host also puts the title back (#1504).
        let last = terminal.host_signals().pop();
        assert_eq!(last, Some(HostSignal::TitlePop(b"\x1b[23;0t".to_vec())));
        return terminal.received();
    }
    assert_released(package, &mut terminal, status);
    terminal.received()
}

/// TRM-08 (Monitor, Fault): on a kitty host that reports Alt-sends-Escape
/// reset, the monitor pushes the disambiguate flag and sets the mode once,
/// and every exit path (prefix exit, each catchable signal, a shared render
/// failure and a panic) pops the flag and resets the mode after them and
/// before it leaves the alternate screen. On a legacy host nothing is
/// pushed, set, popped or reset. The faults need test hooks.
#[test]
fn trm_08_every_exit_path_undoes_what_the_answers_turned_on() {
    let package = Package::new();
    configure(&package, "");
    let mut exits = vec![
        Exit::Prefix,
        Exit::Signal(Signal::SIGTERM),
        Exit::Signal(Signal::SIGINT),
        Exit::Signal(Signal::SIGHUP),
    ];
    if !archive() {
        exits.extend([Exit::RenderFailure, Exit::Panic]);
    }
    for exit in exits {
        let written = left_by(&package, kitty_host(), exit);
        let push = position(&written, PUSH).unwrap_or_else(|| panic!("{exit:?}: no push"));
        let set = position(&written, ALT_SET).unwrap_or_else(|| panic!("{exit:?}: not set"));
        let pop = position(&written, POP).unwrap_or_else(|| panic!("{exit:?}: no pop"));
        let reset = position(&written, ALT_RESET).unwrap_or_else(|| panic!("{exit:?}: no reset"));
        assert!(push < pop && set < reset, "{exit:?}");
        for once in [PUSH, ALT_SET, POP, ALT_RESET] {
            assert_eq!(count(&written, once), 1, "{exit:?}: {once:?}");
        }
        if !matches!(exit, Exit::Panic) {
            let left = last_position(&written, LEAVE).unwrap();
            assert!(pop < left && reset < left, "{exit:?}");
        }
        // The faults fire only once the flag is pushed.
        if matches!(exit, Exit::Prefix | Exit::Signal(_)) {
            let legacy = left_by(&package, Options::default(), exit);
            for never in [PUSH, ALT_SET, POP, ALT_RESET] {
                assert_eq!(count(&legacy, never), 0, "{exit:?}: legacy {never:?}");
            }
        }
    }
    package.assert_clean();
}

/// TRM-07 (Monitor): on a host that answers fully, partly and late, the
/// first frame paints and typed keys reach the session at once; the
/// primary device attributes answer ends the wait; an answer after it
/// turns nothing on and reaches no session and no shortcut.
#[test]
fn trm_07_answers_after_the_wait_turn_nothing_on() {
    let package = Package::new();
    configure(&package, "");
    recording(&package);
    let mut terminal = monitor(&package, "", Options::default());
    controlling(&terminal);
    terminal.send("a").unwrap();
    received(&package, b"a");
    logged(
        &package,
        "host queries answered kitty=false alt_sends_escape=false",
    );
    // Late answers, with a pending prefix between them that they leave
    // pending.
    terminal
        .send("\x1b[?1u\x1d\x1b[?1036;2$y\x1b]4;8;rgb:3030/3030/3030\x07\x1d")
        .unwrap();
    terminal.send("b").unwrap();
    received(&package, b"a\x1db");
    let written = terminal.received();
    assert_eq!(count(&written, PUSH), 0);
    assert_eq!(count(&written, ALT_SET), 0);
    terminal.send("\x1dx").unwrap();
    assert_released(&package, &mut terminal, 0);
    finish(&package);
}

/// TRM-07 (Monitor): on a host that answers nothing the first frame paints
/// and typed keys reach the session at once; the wait ends after 1 second,
/// and an answer after that turns nothing on. With test hooks the wait's
/// clock stands still until the test moves it 1 second on, so an answer
/// during the wait shows it still turns the flag on.
#[test]
fn trm_07_without_primary_device_attributes_the_wait_ends_after_one_second() {
    let package = Package::new();
    configure(&package, "");
    recording(&package);
    let clock = package.isolation.home().join("query-clock");
    fs::write(&clock, "=0").unwrap();
    let environment = format!("CLIMON2_MONITOR_QUERY_CLOCK={}", support::quote(&clock));
    let mut terminal = monitor(&package, &environment, silent_host());
    controlling(&terminal);
    terminal.send("a").unwrap();
    received(&package, b"a");
    let written = terminal.received();
    assert!(position(&written, b"\x1b[?u\x1b[?1036$p\x1b[c").is_some());
    if !archive() {
        assert!(!monitor_log(&package).contains("host queries"));
        terminal.send("\x1b[?0u").unwrap();
        give_up::wait_for("the push", || {
            (count(&terminal.received(), PUSH) == 1).then_some(())
        });
        fs::write(&clock, "=1000").unwrap();
    }
    let kitty = !archive();
    logged(
        &package,
        &format!("host queries unanswered after 1 s kitty={kitty} alt_sends_escape=false"),
    );
    terminal.send("\x1b[?0u\x1b[?1036;2$y\x1b[?62cb").unwrap();
    received(&package, b"ab");
    let written = terminal.received();
    assert_eq!(count(&written, PUSH), usize::from(kitty));
    assert_eq!(count(&written, ALT_SET), 0);
    terminal.send("\x1dx").unwrap();
    assert_released(&package, &mut terminal, 0);
    assert_eq!(count(&terminal.received(), POP), usize::from(kitty));
    finish(&package);
}

/// TRM-07 (Monitor, #1469): with animations off and the drawer tint set to
/// a colour, the monitor still asks the host for its colours, all of them
/// before the kitty, Alt and primary device attributes queries; with
/// `tui.color` `"never"` it asks only those three.
#[test]
fn trm_07_the_colour_queries_go_whenever_colour_is_on() {
    let colours: Vec<u8> = (0..16)
        .flat_map(|index| format!("\x1b]4;{index};?\x1b\\").into_bytes())
        .chain(b"\x1b]10;?\x1b\\\x1b]11;?\x1b\\".iter().copied())
        .collect();
    let rest = b"\x1b[?u\x1b[?1036$p\x1b[c";
    for (color, asked) in [("auto", true), ("never", false)] {
        let package = Package::new();
        let tui = format!(
            "tui.animations = false\ntui.color = \"{color}\"\n\
             [tui.theme.drawer]\nbackground = \"red\"\n"
        );
        configure(&package, &tui);
        recording(&package);
        let mut terminal = monitor(&package, "", Options::default());
        controlling(&terminal);
        let written = terminal.received();
        let all = [colours.clone(), rest.to_vec()].concat();
        assert_eq!(count(&written, &all), usize::from(asked), "{color:?}");
        assert_eq!(count(&written, b"\x1b]4;"), 16 * usize::from(asked));
        assert_eq!(count(&written, rest), 1, "{color:?}");
        terminal.send("\x1dx").unwrap();
        assert_released(&package, &mut terminal, 0);
        finish(&package);
    }
}

/// KEY-03 (Monitor; #857 for the drawer): with `Ctrl+[` as the prefix, on a
/// legacy host a bare Escape is the prefix and can neither close the
/// session list nor take the focus from the small sessions drawer; on a
/// kitty host Escape closes the list and the links dialog and gives the
/// session the focus back from the drawer, and `Ctrl+[` is the prefix.
#[test]
fn key_03_escape_closes_on_a_kitty_host_and_is_the_prefix_on_a_legacy_one() {
    let package = Package::new();
    let prefix = "[client]\nescape_prefix = \"Ctrl+[\"\n";
    configure(&package, prefix);
    recording(&package);
    let list = |screen: &str| support::drawer::large(screen).is_some();
    let links = |screen: &str| screen.contains("A relay is a program on another machine");

    let mut legacy = monitor(&package, "", Options::default());
    controlling(&legacy);
    // Ctrl+S opens the small sessions drawer with the focus in it (#857).
    // Escape is the prefix and leaves the focus there, so the next Ctrl+S
    // collapses the drawer rather than focusing it again.
    legacy.send("\x13").unwrap();
    shows(&legacy, "the sessions drawer", drawer);
    legacy.send("\x1bqyyy\x13").unwrap();
    shows(&legacy, "the sessions drawer collapsed", collapsed);
    legacy.send("\x07").unwrap();
    shows(&legacy, "the session list", list);
    // Escape and q are the prefix and a key bound to nothing, which the
    // open list takes as nothing; the search then filters Alpha out.
    legacy.send("\x1bqzzz").unwrap();
    shows(&legacy, "the list searched", |screen| {
        let large = support::drawer::large(screen);
        large.is_some_and(|large| large.rows.iter().all(|row| !row.label.contains("Alpha")))
    });
    legacy.send("\x1bx").unwrap();
    assert_released(&package, &mut legacy, 0);
    let got = fs::read(package.isolation.home().join("got")).unwrap_or_default();
    assert!(got.is_empty(), "{got:?}");

    // The drawer, saved collapsed, starts closed again.
    configure(&package, prefix);
    let mut kitty = monitor(&package, "", kitty_host());
    controlling(&kitty);
    logged(&package, "host queries answered kitty=true");
    kitty.send("\x1b[103;5u").unwrap();
    shows(&kitty, "the session list", list);
    kitty.send("\x1b[27u").unwrap();
    shows(&kitty, "the session list closed", |screen| !list(screen));
    kitty.send("\x1b[108;5u").unwrap();
    shows(&kitty, "the links dialog", links);
    kitty.send("\x1b[27u").unwrap();
    shows(&kitty, "the links dialog closed", |screen| !links(screen));
    // On a kitty host Escape gives the session the focus back, so the
    // next Ctrl+S focuses the drawer again and the one after collapses it.
    kitty.send("\x1b[115;5u").unwrap();
    shows(&kitty, "the sessions drawer", drawer);
    kitty.send("\x1b[27u\x1b[115;5u").unwrap();
    shows(&kitty, "the sessions drawer refocused", drawer);
    kitty.send("\x1b[115;5u").unwrap();
    shows(&kitty, "the sessions drawer collapsed", collapsed);
    kitty.send("\x1b[91;5ux").unwrap();
    assert_released(&package, &mut kitty, 0);
    finish(&package);
}

/// Whether the small sessions drawer shows: the session's first row,
/// `RAW`, starts right of it.
fn drawer(screen: &str) -> bool {
    screen
        .lines()
        .nth(1)
        .is_some_and(|row| !row.starts_with("RAW") && row.trim_start().contains("RAW"))
}

/// Whether the session's first row starts beside the collapsed drawer,
/// five columns wide.
fn collapsed(screen: &str) -> bool {
    let row = screen.lines().nth(1).unwrap_or_default();
    row.chars().skip(5).take(3).eq("RAW".chars())
}

/// KEY-08 (Monitor, #854): the key bindings screen's title says whether
/// the host's keys are enhanced: Legacy keys on a host that answers no
/// `CSI ? u`, Enhanced keys on a kitty host.
#[test]
fn key_08_the_key_bindings_screen_says_whether_keys_are_enhanced() {
    let package = Package::new();
    configure(&package, "");
    recording(&package);

    let mut legacy = monitor(&package, "", Options::default());
    controlling(&legacy);
    legacy.send("\x02").unwrap();
    shows(&legacy, "Legacy keys", |screen| {
        screen.contains("Legacy keys")
    });
    // A focus report releases the lone Escape a legacy host sends.
    legacy.send("\x1b\x1b[I").unwrap();
    shows(&legacy, "the screen closed", |screen| {
        !screen.contains("Legacy keys")
    });
    legacy.send("\x1dx").unwrap();
    assert_released(&package, &mut legacy, 0);

    let mut kitty = monitor(&package, "", kitty_host());
    controlling(&kitty);
    logged(&package, "host queries answered kitty=true");
    kitty.send("\x1b[98;5u").unwrap();
    shows(&kitty, "Enhanced keys", |screen| {
        screen.contains("Enhanced keys")
    });
    kitty.send("\x1b[27u").unwrap();
    shows(&kitty, "the screen closed", |screen| {
        !screen.contains("Enhanced keys")
    });
    kitty.send("\x1b[93;5ux").unwrap();
    assert_released(&package, &mut kitty, 0);
    finish(&package);
}
