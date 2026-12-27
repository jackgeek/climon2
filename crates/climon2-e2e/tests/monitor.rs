//! Spec #73 / #74: the packaged monitor, reached as `c2 monitor` or `c2 m`
//! through the installed launcher, driven through
//! real PTYs from outer shells with isolated homes (the Monitor layer), on
//! macOS and Linux. Every scenario ends with `assert_clean()`.
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

/// The drawers and the terminal view under a slow or failing daemon (#2069).
#[path = "monitor/under_fault.rs"]
mod under_fault;

use climon2_test_term::{
    AnsiColor, Color, CursorShape, HostSignal, InputTerminal, Modes, Mouse, MouseButton, Terminal,
    Underline, Width, bin_path, give_up, hook_clock::StillClock, inside_session, runtime_directory,
};
use nix::{
    sys::signal::{Signal, kill},
    unistd::Pid,
};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    env, fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::Command,
    thread,
};
use support::{Package, executable, quote, sizes};

const VERSION: &str = env!("CARGO_PKG_VERSION");
const ROWS: u16 = 30;
const COLS: u16 = 120;
const TITLE: &str = "OUTER-TITLE";
const BEFORE: &[u8] = b"BEFORE-MONITOR\r\n";
const DONE: &[u8] = b"OUTER-DONE=";
const MONITOR_HINT: &str =
    "usage: c2 monitor [-f] [<verb>]\r\nRun 'c2 monitor --help' for more.\r\n";
const COMMAND_HINT: &str = "usage: c2 <command> [options]\r\nRun 'c2 --help' for more.\r\n";
const NO_TERMINAL: &str = "climon2: error: c2 monitor needs a terminal\r\n";
/// Three bracketed pastes with the default prefix: one holding prefix+x, one
/// after a typed prefix and followed by a typed x, and one holding the prefix
/// alone, followed by a typed x.
const PASTES: &[u8] = b"\x1b[200~\x1dx\x1b[201~\x1d\x1b[200~x\x1b[201~x\x1b[200~\x1d\x1b[201~x";
const TOP_ROW: &str = "No session selected";
/// Escape for the large drawer, then a focus report that nothing takes: a lone
/// Escape waits 20 ms for the byte after it (#2385), so the report makes it
/// take effect at once.
const ESCAPE: &str = "\x1b\x1b[I";
const EMPTY: &str = "No sessions to show.";

/// The [`support::outer`] shell, first titling its host and marking where
/// `command`'s output begins.
fn outer(package: &Package, command: &str) -> Terminal {
    outer_sized(package, command, COLS)
}

/// The rows of a host that opens with chrome on, as with no saved
/// preferences.
const CHROME_ROWS: u16 = 33;

/// [`outer`] on a host `rows` tall.
fn outer_rows(package: &Package, rows: u16, command: &str) -> Terminal {
    support::outer(
        package,
        Path::new("/bin/bash"),
        &titled(command),
        rows,
        COLS,
    )
}

/// Of the signals the host heard, those from the monitor: all but the outer
/// shell's own title, which [`titled`] sets before the monitor starts.
fn from_monitor(signals: &[HostSignal]) -> &[HostSignal] {
    let outer = HostSignal::Title(format!("\x1b]2;{TITLE}\x07").into_bytes());
    signals
        .strip_prefix(std::slice::from_ref(&outer))
        .unwrap_or(signals)
}

/// Every signal the host heard from the monitor ([`from_monitor`]).
fn monitor_signals(terminal: &Terminal) -> Vec<HostSignal> {
    from_monitor(&terminal.host_signals()).to_vec()
}

/// `command`, after the outer shell titles the host and writes a line.
fn titled(command: &str) -> String {
    format!("printf '\\033]2;{TITLE}\\007'; printf 'BEFORE-MONITOR\\n'; {command}")
}

/// [`outer`] on a host `cols` wide.
fn outer_sized(package: &Package, command: &str, cols: u16) -> Terminal {
    support::outer(
        package,
        Path::new("/bin/bash"),
        &titled(command),
        ROWS,
        cols,
    )
}

/// After `command` returned `status`: the host released as
/// [`support::assert_released`] checks, with the outer title back, no OSC
/// output beyond the outer shell's own title, the monitor's (#1504) and its
/// root clear, which came once, after the monitor left its alternate screen
/// (EXT-03, #118), and the host's earlier content.
fn assert_released(package: &Package, terminal: &mut Terminal, status: i32) {
    support::assert_released(package, terminal, status);
    assert_eq!(terminal.title().as_deref(), Some(TITLE));
    assert_only_own_oscs(terminal);
    assert_host_reports(terminal, true);
    assert!(terminal.screen().contains("BEFORE-MONITOR"));
}

/// The outer shell titled the host once; nothing but the monitor's own
/// attention reports and titles ([`assert_host_reports`]) and, once a run,
/// its own colour queries (#854) ever sent another OSC.
fn assert_only_own_oscs(terminal: &Terminal) {
    let received = terminal.received();
    let osc = |window: &&[u8]| window.starts_with(b"\x1b]") && *window != OSC_7501;
    let queried = |window: &&[u8]| COLOUR_QUERIES.iter().any(|query| window.starts_with(query));
    let windows = || received.windows(OSC_7501.len());
    let queries = windows().filter(queried).count();
    assert!(queries == 0 || queries == 18, "{queries} colour queries");
    let titled = |signal: &&HostSignal| matches!(signal, HostSignal::Title(_));
    let titles = monitor_signals(terminal).iter().filter(titled).count();
    assert_eq!(windows().filter(osc).count() - queries - titles, 1);
}

/// The monitor's own colour queries: OSC 4 for indexes 0 to 15, OSC 10 and
/// OSC 11.
const COLOUR_QUERIES: [&[u8]; 3] = [b"\x1b]4;", b"\x1b]10;?", b"\x1b]11;?"];

/// The start of an OSC 7501 report.
const OSC_7501: &[u8] = b"\x1b]7501;";
/// The monitor's root OSC 7501 reports (docs/for-humans/protocol/monitor-host).
const BLOCKED: &[u8] = b"\x1b]7501;state=blocked:kind=question:app=climon2-monitor\x1b\\";
const WORKING: &[u8] = b"\x1b]7501;state=working:app=climon2-monitor\x1b\\";
const CLEAR: &[u8] = b"\x1b]7501;state=clear\x1b\\";

/// The monitor saves the host's title as it starts (#1504).
fn title_pushed() -> HostSignal {
    HostSignal::TitlePush(b"\x1b[22;0t".to_vec())
}

/// The monitor puts the host's title back at orderly exit.
fn title_popped() -> HostSignal {
    HostSignal::TitlePop(b"\x1b[23;0t".to_vec())
}

/// The monitor's own title while `count` sessions need attention.
fn own_title(count: usize) -> String {
    match count {
        0 => "\u{1f517} climon2".to_owned(),
        count => format!("\u{1f517} climon2 ({count})"),
    }
}

/// The host titled [`own_title`].
fn title_set(count: usize) -> HostSignal {
    HostSignal::Title(format!("\x1b]2;{}\x07", own_title(count)).into_bytes())
}

/// The host told `report`, one of the root OSC 7501 reports.
fn told(report: &[u8]) -> HostSignal {
    HostSignal::Osc7501(report.to_vec())
}

/// NOT-04 (Monitor, every scenario that checks its host): besides the
/// bells its own toasts ring (#115, which
/// `toasts_ring_the_bell_once_each_and_only_when_it_is_on` counts, and
/// `the_host_hears_the_attention_state_once_per_change_and_the_clear_on_exit`
/// proves no session's bell is forwarded), the host heard only the
/// monitor's own root OSC 7501 reports, never a session's report: its
/// initial state and then changes only, with no heartbeat, and once
/// `released`, the root clear. Around and between them came only the
/// monitor's own titles (#1504): the push first, the count initially and
/// then each change of it, each agreeing with the state last reported, and
/// once released, the title without a count and the pop last. A monitor that
/// never took its host told it nothing, and one that failed before its first
/// report only pushed and popped.
fn assert_host_reports(terminal: &Terminal, released: bool) {
    let mut signals = monitor_signals(terminal);
    signals.retain(|signal| *signal != HostSignal::Bell);
    if signals.is_empty() {
        return;
    }
    assert_eq!(signals.remove(0), title_pushed(), "{signals:?}");
    if released {
        assert_eq!(signals.pop(), Some(title_popped()), "{signals:?}");
        let farewell = [told(CLEAR), title_set(0)];
        let live = signals.strip_suffix(&farewell[..]).map(<[_]>::to_vec);
        assert!(live.is_some() || signals.is_empty(), "{signals:?}");
        signals = live.unwrap_or_default();
    }
    let (reports, titles): (Vec<_>, Vec<_>) = signals
        .iter()
        .partition(|signal| matches!(signal, HostSignal::Osc7501(_)));
    let changes = |heard: &[&HostSignal]| heard.windows(2).all(|pair| pair[0] != pair[1]);
    assert!(changes(&reports) && changes(&titles), "{signals:?}");
    let mut state = None;
    for signal in &signals {
        if [told(WORKING), told(BLOCKED)].contains(signal) {
            state = Some(*signal == told(BLOCKED));
            continue;
        }
        let counted = title_count(signal).map(|count| count > 0);
        assert!(
            counted.is_some() && counted == state,
            "{signal:?} in {signals:?}"
        );
    }
}

/// The count `signal` titled the host with, if it is one of the monitor's
/// own titles exactly.
fn title_count(signal: &HostSignal) -> Option<usize> {
    let HostSignal::Title(bytes) = signal else {
        return None;
    };
    let text = str::from_utf8(bytes).ok()?;
    let count = match text.split_once(" (") {
        Some((_, count)) => count.strip_suffix(")\x07")?.parse().ok()?,
        None => 0,
    };
    (*signal == title_set(count)).then_some(count)
}

/// Everything `command` wrote to the host, between the outer shell's markers.
fn written(terminal: &mut Terminal) -> String {
    terminal.wait_for_bytes(DONE).unwrap();
    let received = terminal.received();
    let start = position(&received, BEFORE) + BEFORE.len();
    let end = start + position(&received[start..], DONE);
    String::from_utf8(received[start..end].to_vec()).unwrap()
}

fn position(bytes: &[u8], needle: &[u8]) -> usize {
    bytes
        .windows(needle.len())
        .position(|window| window == needle)
        .unwrap_or_else(|| panic!("{:?} missing", String::from_utf8_lossy(needle)))
}

/// A refusal before any terminal mode change or OSC output: one diagnostic
/// line, and a usage hint's lines after a usage error, and no escape
/// sequence at all.
fn refusal(terminal: &mut Terminal) -> String {
    let written = written(terminal);
    assert!(!written.contains('\x1b'), "{written:?}");
    assert_eq!(
        written.matches("climon2: error: ").count(),
        1,
        "{written:?}"
    );
    assert!(written.ends_with("\r\n"), "{written:?}");
    written
}

/// Derived scenario: monitor argument refusal (INP-01 refusals, Monitor layer).
/// Any argument after `monitor` or its shortcut `m` but a first `--force`
/// (ADR 0014) exits 2 with the problem and the monitor's usage before a
/// monitor starts, and so does the removed alias `mon` (#287).
#[test]
fn installed_monitor_arguments_are_a_usage_error() {
    let package = Package::new();
    let wrong = format!("climon2: error: wrong arguments for 'monitor'\r\n{MONITOR_HINT}");
    for (command, expected) in [
        ("c2 monitor extra", wrong.clone()),
        (
            "c2 m --help list",
            format!("climon2: error: unknown option '--help' for 'monitor'\r\n{MONITOR_HINT}"),
        ),
        ("c2 m --force --force", wrong),
        (
            "c2 mon",
            format!("climon2: error: unknown command 'mon'\r\n{COMMAND_HINT}"),
        ),
    ] {
        let mut terminal = outer(&package, command);
        assert_eq!(refusal(&mut terminal), expected, "{command}");
        assert_released(&package, &mut terminal, 2);
    }
    package.assert_clean();
}

/// Spec #73 Entry and startup: a missing monitor executable fails with the
/// climon2 error code, naming the version, before any terminal change.
#[test]
fn missing_installed_monitor_fails_naming_its_version() {
    let package = Package::private();
    fs::remove_file(
        package
            .executable_home()
            .join(VERSION)
            .join("climon2-monitor"),
    )
    .unwrap();
    let mut terminal = outer(&package, "c2 monitor");
    let diagnostic = refusal(&mut terminal);
    assert!(
        diagnostic.starts_with(&format!(
            "climon2: error: cannot start the climon2 {VERSION} monitor: "
        )),
        "{diagnostic:?}"
    );
    assert!(diagnostic.contains(" (logs: "), "{diagnostic:?}");
    assert_released(&package, &mut terminal, 125);
    package.assert_clean();
}

/// Derived scenario: monitor non-TTY refusal (INP-01 refusals, Monitor layer).
/// Without a terminal on stdin or on stdout the monitor prints one diagnostic
/// and exits with the climon2 error code before any terminal mode change or
/// OSC output.
#[test]
fn installed_monitor_refuses_a_non_terminal_stdin_or_stdout() {
    let package = Package::new();
    let stdout = package.isolation.home().join("monitor stdout");
    for command in [
        "c2 monitor < /dev/null".to_owned(),
        format!("c2 m > {}", quote(&stdout)),
    ] {
        let mut terminal = outer(&package, &command);
        assert_eq!(refusal(&mut terminal), NO_TERMINAL);
        assert_released(&package, &mut terminal, 125);
    }
    assert_eq!(fs::read(&stdout).unwrap(), b"");
    package.assert_clean();
}

/// INP-01 (Monitor layer, amended by #644): an escape prefix turned off,
/// like any invalid client setting, is refused with one diagnostic line and
/// the climon2 error code before any terminal change.
#[test]
fn installed_monitor_refuses_a_prefix_turned_off_and_invalid_keys() {
    let package = Package::new();
    for (config, expected) in [
        (
            "client.escape_prefix = false",
            "climon2: error: config.toml is invalid: client.escape_prefix: invalid type: boolean `false`, expected a string (logs: ",
        ),
        (
            r#"client.take_control_key = "Ctrl+\n""#,
            r#"climon2: error: config.toml is invalid: client.take_control_key: invalid key string "Ctrl+\n""#,
        ),
    ] {
        fs::write(config_file(&package), config).unwrap();
        let mut terminal = outer(&package, "c2 monitor");
        let diagnostic = refusal(&mut terminal);
        assert!(diagnostic.starts_with(expected), "{diagnostic:?}");
        assert_released(&package, &mut terminal, 125);
    }
    package.assert_clean();
}

fn config_file(package: &Package) -> PathBuf {
    package.isolation.climon2_home().join("config.toml")
}

/// `value`, a table built in JSON for brevity, written as TOML.
fn toml_text(value: &Value) -> String {
    toml::to_string(value).unwrap()
}

/// The preferences file of a home whose first-run toast has shown, with
/// chrome off.
const SUPPRESSED: &str = "version = 1\nfirst_run_hint_shown = true\nchrome = false\n";

fn preferences_file(package: &Package) -> PathBuf {
    package
        .isolation
        .climon2_home()
        .join("monitor-preferences.toml")
}

/// Saves that the first-run toast has shown in the test's climon2 home, as
/// an earlier run would, so the monitor opens on its empty state without
/// it, and configures the [`PATIENT`] deadlines.
fn without_first_run_toast(package: &Package) {
    fs::write(preferences_file(package), SUPPRESSED).unwrap();
    limits_config(package, json!({}));
}

/// Deadlines a loaded host meets: a gate runs eight suites at once, and
/// every test of a suite starts its sessions together, so a client's start
/// or one operation can take longer than the defaults allow (10 s and 5 s).
/// A test about a deadline sets that deadline itself ([`limits_config`]).
const PATIENT: [(&str, u32); 5] = [
    ("load_ms", 60_000),
    ("start_ms", 60_000),
    ("operation_ms", 60_000),
    ("restoration_stall_ms", 60_000),
    ("delivery_stall_ms", 60_000),
];

/// The new preferences file a release writes when Don't show again is
/// `suppressed`: the version and every current value.
fn saved(suppressed: bool) -> String {
    format!(
        "version = 1\nsessions_drawer = \"hidden\"\nsessions_drawer_collapsed = false\nchrome = true\ndrawers_hidden = false\nbell = true\nfirst_run_hint_shown = {suppressed}\n"
    )
}

/// The climon2 home holds the preferences file `expected`, private, and
/// nothing else a save could have left there.
fn assert_saved_as(package: &Package, expected: &str) {
    let path = preferences_file(package);
    assert_eq!(fs::read_to_string(&path).unwrap(), expected);
    assert_eq!(
        fs::metadata(&path).unwrap().permissions().mode() & 0o7777,
        0o600
    );
    assert_eq!(
        home_entries(package),
        ["logs", "monitor-preferences.toml", "owner"]
    );
}

/// The names in the test's climon2 home, sorted.
fn home_entries(package: &Package) -> Vec<String> {
    let mut entries: Vec<_> = fs::read_dir(package.isolation.climon2_home())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    entries.sort();
    entries
}

/// CFG-01 (Monitor): every invalid configuration, unreadable and malformed
/// TOML included, prints one explicit diagnostic and exits with the climon2
/// error code before any terminal change: a wrong type, a duplicate key, an
/// overflowing count, an out-of-range value, inconsistent limits and a bad
/// `tui` setting (SET-01), the status bar items included (CHR-16, #856).
#[test]
fn installed_monitor_refuses_every_invalid_configuration_before_the_terminal_changes() {
    let package = Package::new();
    let config = config_file(&package);
    fs::create_dir(&config).unwrap();
    let mut terminal = outer(&package, "c2 monitor");
    let diagnostic = refusal(&mut terminal);
    assert!(
        diagnostic.starts_with("climon2: error: cannot read config.toml: "),
        "{diagnostic:?}"
    );
    assert!(diagnostic.contains(" (logs: "), "{diagnostic:?}");
    assert_released(&package, &mut terminal, 125);
    fs::remove_dir(&config).unwrap();
    for (text, expected) in [
        (
            "[monitor",
            "config.toml is malformed: unclosed table, expected `]` at line 1, column 9",
        ),
        (
            "tui.show_key_hints = \"no\"",
            "config.toml is invalid: tui.show_key_hints must be true or false",
        ),
        (
            "[monitor.limits]\n[monitor.limits]",
            "config.toml is malformed: ",
        ),
        (
            "monitor.limits.queues.deliveries = 4294967296",
            "config.toml is invalid: monitor.limits.queues.deliveries: invalid value: integer `4294967296`, expected u32",
        ),
        // LIM-14 (Monitor; #862): the least record ceiling and the least
        // event queue are each 16,384, a link's least ceiling and first
        // credit.
        (
            "monitor.limits.payload.wire_frame_bytes = 16383",
            "config.toml is invalid: monitor.limits.payload.wire_frame_bytes (16383) must be at least 16384, the least record ceiling a link allows",
        ),
        (
            "[monitor.limits]\nqueues.event_bytes = 16383\nqueues.progress_bytes = 8192\n\
             transfer.chunk_bytes = 4096\npayload.metadata_record_bytes = 4096",
            "config.toml is invalid: monitor.limits.queues.event_bytes (16383) must be at least 16384, the least first credit a link allows",
        ),
        (
            "monitor.limits.ui.fps = 121",
            "config.toml is invalid: monitor.limits.ui.fps must be an integer from 1 to 120",
        ),
        (
            "monitor.limits.retry = { initial_ms = 30001, cap_ms = 30000 }",
            "config.toml is invalid: monitor.limits.retry.initial_ms (30001) may not exceed monitor.limits.retry.cap_ms (30000)",
        ),
        (
            "tui.toast.position = \"bottom\"",
            "config.toml is invalid: tui.toast.position must be one of top-left, top-middle, top-right, center-left, center-middle, center-right, bottom-left, bottom-middle, bottom-right",
        ),
        (
            "[[tui.status_bar.items]]\nitem = \"clock\"",
            "config.toml is invalid: tui.status_bar.items[1].item must be one of status, control, key_mode, error, links, label, palette_hint",
        ),
        (
            "[[tui.status_bar.items]]\nitem = \"error\"\nwidth = \"101%\"",
            "config.toml is invalid: tui.status_bar.items[1].width must be 1 to 65535 cells or \"1%\" to \"100%\"",
        ),
        (
            "[[tui.status_bar.items]]\nitem = \"label\"\n[[tui.status_bar.items]]\nitem = \"label\"",
            "config.toml is invalid: tui.status_bar.items[2].item: \"label\" is listed twice",
        ),
        (
            "tui.keys.mode = \"both\"",
            "config.toml is invalid: tui.keys.mode must be \"direct\" or \"prefixed\"",
        ),
    ] {
        fs::write(&config, text).unwrap();
        let mut terminal = outer(&package, "c2 monitor");
        let diagnostic = refusal(&mut terminal);
        assert!(
            diagnostic.starts_with(&format!("climon2: error: {expected}")),
            "{text}: {diagnostic:?}"
        );
        assert!(diagnostic.contains(" (logs: "), "{diagnostic:?}");
        assert_released(&package, &mut terminal, 125);
    }
    // SET-01: exec checks `tui` too, before it starts a session.
    let mut exec = outer(&package, "c2 exec true");
    let diagnostic = refusal(&mut exec);
    assert!(
        diagnostic.starts_with(
            "climon2: error: config.toml is invalid: tui.keys.mode must be \"direct\" or \"prefixed\""
        ),
        "{diagnostic:?}"
    );
    support::assert_released(&package, &mut exec, 125);
    package.assert_clean();
}

/// One 500x200 session's mandatory allocation, as documented in
/// docs/for-humans/behaviour/monitor/operational-limits.md: its 4,850,887-byte current model and
/// the 12,115,200-byte history chunk that holds its recent page, beside its
/// client library's 3,407,872-byte default share of the client's budget
/// (#119), and beside them, in the aggregate budget only, the monitor's one
/// 2 MiB parser (#166). No copy is counted: a session's daemon holds it
/// (ADR 0023).
const MODEL_AND_PAGE: u64 = 20_373_959;
const WITH_PARSER: u64 = 22_471_111;
const PAGE: u64 = 12_115_200;

/// Memory limits of `total` bytes, `client` bytes per client, `history`
/// bytes of history in all and `per_session` bytes of each session's, with
/// every other budget the total contains small enough to fit it.
fn memory([total, client, history, per_session]: [u64; 4]) -> String {
    toml_text(&json!({"monitor": {"limits": {
        "memory": {
            "total_bytes": total,
            "client_bytes": client,
            "history_bytes_total": history,
            "history_bytes_per_session": per_session
        },
        "resources": {"release_bytes": 1_048_576}
    }}, "tui": {"show_tips": false}}))
}

/// CFG-01 (Monitor), LIM-01 (Monitor: the client budget split, #119):
/// limits that cannot hold one session's mandatory allocation at the
/// largest session geometry, 500x200, beside its client library's share
/// and the monitor's one parser, are refused like every other invalid
/// configuration: one byte
/// short of the total, a client's
/// budget, the history total or a session's history budget, the monitor
/// prints one diagnostic naming that limit and exits with the climon2 error
/// code before any terminal change. At exactly those limits it opens, and
/// prefix+x exits 0.
#[test]
fn installed_monitor_refuses_limits_that_cannot_hold_the_largest_session_model() {
    let package = Package::new();
    without_first_run_toast(&package);
    let config = config_file(&package);
    for (limits, expected) in [
        (
            [WITH_PARSER - 1, MODEL_AND_PAGE, PAGE, PAGE],
            "the parser and the current model and recent page of a 500x200 session and its client library's share (22471111) may not exceed monitor.limits.memory.total_bytes (22471110)",
        ),
        (
            [WITH_PARSER, MODEL_AND_PAGE - 1, PAGE, PAGE],
            "the current model and recent page of a 500x200 session and its client library's share (20373959) may not exceed monitor.limits.memory.client_bytes (20373958)",
        ),
        (
            [WITH_PARSER, MODEL_AND_PAGE, PAGE - 1, PAGE - 1],
            "the recent page of a 500x200 session (12115200) may not exceed monitor.limits.memory.history_bytes_total (12115199)",
        ),
        (
            [WITH_PARSER, MODEL_AND_PAGE, PAGE, PAGE - 1],
            "the recent page of a 500x200 session (12115200) may not exceed monitor.limits.memory.history_bytes_per_session (12115199)",
        ),
    ] {
        let text = memory(limits);
        fs::write(&config, &text).unwrap();
        let mut terminal = outer(&package, "c2 monitor");
        let diagnostic = refusal(&mut terminal);
        assert!(
            diagnostic.starts_with(&format!(
                "climon2: error: config.toml is invalid: {expected} (logs: "
            )),
            "{text}: {diagnostic:?}"
        );
        assert_released(&package, &mut terminal, 125);
    }
    fs::write(&config, memory([WITH_PARSER, MODEL_AND_PAGE, PAGE, PAGE])).unwrap();
    let mut terminal = outer(&package, "c2 monitor");
    opened(&mut terminal);
    terminal.send(b"\x1dx").unwrap();
    assert_released(&package, &mut terminal, 0);
    package.assert_clean();
}

/// CFG-01 (Monitor): `tui.show_key_hints = false` shows no key
/// hint and removes no binding, so prefix+x still exits 0. Unknown and unrelated
/// settings, an invalid `scrollback` and the removed `monitor.bell` and
/// `monitor.show_key_hints` among them, are ignored.
#[test]
fn installed_monitor_without_key_hints_shows_none_and_still_exits() {
    let package = Package::new();
    fs::write(
        config_file(&package),
        "future = []\nscrollback.max_rows = \"many\"\n[tui]\nshow_key_hints = false\nshow_tips = false\n[monitor]\nfuture = 1\nbell = \"no\"\nshow_key_hints = true",
    )
    .unwrap();
    let mut terminal = outer(&package, "c2 monitor");
    opened(&mut terminal);
    assert_eq!(terminal.screen(), drawer_monitor(ROWS, COLS, &[EMPTY]));
    terminal.send(b"\x1dx").unwrap();
    assert_released(&package, &mut terminal, 0);
    package.assert_clean();
}

/// CFG-01 (Monitor): the monitor reads its configuration once, before the
/// terminal changes, and never reloads it. After the file is edited, a repaint
/// still shows no hint, and the edited prefix and x, once read, do not exit:
/// the monitor still runs and leaves on SIGTERM with that signal's status.
#[test]
fn editing_the_configuration_while_the_monitor_runs_changes_nothing() {
    let package = Package::new();
    let config = config_file(&package);
    fs::write(
        &config,
        "client.escape_prefix = \"Ctrl+B\"\ntui.show_tips = false\ntui.show_key_hints = false",
    )
    .unwrap();
    let mut terminal = outer(&package, "c2 monitor");
    opened(&mut terminal);
    assert_eq!(terminal.screen(), drawer_monitor(ROWS, COLS, &[EMPTY]));
    fs::write(
        &config,
        "client.escape_prefix = \"Ctrl+A\"\ntui.show_key_hints = true",
    )
    .unwrap();
    terminal.resize(12, 50).unwrap();
    let repainted = drawer_monitor(12, 50, &[EMPTY]);
    shows(&mut terminal, &repainted);
    let monitor = monitor_process(&package).0;
    read_alone(&mut terminal, monitor, b"\x01x");
    kill(Pid::from_raw(monitor), Signal::SIGTERM)
        .expect("the monitor still runs after reading the edited prefix and x");
    assert_released(&package, &mut terminal, 143);
    package.assert_clean();
}

/// The effective configuration expected from the file in
/// [`installed_monitor_logs_its_effective_configuration`]: its three settings
/// and every other default, written out from the operational limits document.
const EFFECTIVE: &str = r#"{
  "client": {"escape_prefix": "Ctrl+]", "take_control_key": "Ctrl+A"},
  "monitor": {
    "limits": {
      "memory": {"total_bytes": 603979776, "client_bytes": 67174400, "history_bytes_per_session": 16777216, "history_bytes_total": 268435456},
      "history": {"max_rows": 200},
      "resources": {"stack_bytes": 2097152, "max_workers_per_client": 2, "descriptors_per_client": 12, "descriptors_per_load": 12, "descriptor_headroom": 64, "release_bytes": 67108864},
      "queues": {"request_bytes": 262144, "request_records": 64, "event_bytes": 1048576, "event_records": 1024, "progress_bytes": 65536, "progress_records": 32, "deliveries": 8, "operations": 16},
      "transfer": {"chunk_bytes": 65536, "drain_records": 64, "drain_payload_bytes": 65536},
      "payload": {"wire_frame_bytes": 1048576, "metadata_record_bytes": 16384, "title_bytes": 4096, "notification_title_bytes": 4096, "notification_body_bytes": 8192, "assembly_records": 32, "assembly_bytes": 65536, "clipboard_kib": 1024},
      "scheduling": {"probes": 8, "loads": 2, "starts": 8, "newer_start_burst": 8},
      "discovery": {"pass_ms": 30000, "batch_records": 128, "batch_bytes": 1048576, "metadata_file_bytes": 262144, "metadata_depth": 32},
      "deadlines": {"load_ms": 10000, "start_ms": 10000, "operation_ms": 5000, "kill_ms": 10000, "restoration_stall_ms": 5000, "restoration_total_ms": 60000, "delivery_stall_ms": 5000, "leave_ms": 5000, "cleanup_ms": 10000, "shutdown_ms": 10000, "final_host_ms": 1000, "assembly_ms": 5000},
      "retry": {"initial_ms": 1000, "cap_ms": 40000, "jitter_percent": 20, "admission_ms": 1000},
      "ui": {"fps": 30, "client_quantum_ms": 2, "background_quantum_ms": 8, "search_bytes": 4096}
    }
  }
}"#;

/// The general logs the monitor runs wrote.
fn monitor_log_files(package: &Package) -> Vec<PathBuf> {
    package
        .logs()
        .into_iter()
        .filter(|path| {
            path.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("monitor-")
        })
        .collect()
}

/// The one general log the monitor wrote.
fn monitor_log(package: &Package) -> String {
    let files = monitor_log_files(package);
    assert_eq!(files.len(), 1, "{:?}", package.logs());
    fs::read_to_string(&files[0]).unwrap()
}

/// Every record the monitor runs wrote to their general logs.
fn monitor_logs(package: &Package) -> String {
    monitor_log_files(package)
        .iter()
        .map(|path| fs::read_to_string(path).unwrap())
        .collect()
}

/// CFG-01 (Monitor): the monitor reports every effective setting, the
/// configured ones and every default, in its general log.
#[test]
fn installed_monitor_logs_its_effective_configuration() {
    let package = Package::new();
    without_first_run_toast(&package);
    fs::write(
        config_file(&package),
        "client.take_control_key = \"Ctrl+A\"\ntui.show_tips = false\nmonitor.bell = false\n[monitor.limits]\nhistory.max_rows = 200\nretry.cap_ms = 40000",
    )
    .unwrap();
    let mut terminal = outer(&package, "c2 monitor");
    opened(&mut terminal);
    terminal.send(b"\x1dx").unwrap();
    assert_released(&package, &mut terminal, 0);
    let log = monitor_log(&package);
    let reported = log
        .lines()
        .find_map(|line| line.split_once(" monitor configuration effective="))
        .unwrap_or_else(|| panic!("{log}"))
        .1;
    assert_eq!(
        serde_json::from_str::<Value>(reported).unwrap(),
        serde_json::from_str::<Value>(EFFECTIVE).unwrap()
    );
    package.assert_clean();
}

/// Spec #73 Entry and startup: the monitor resolves its executable home exactly
/// as the CLI does, so outside an install layout it refuses before touching the
/// terminal.
#[test]
fn a_monitor_outside_a_version_folder_refuses_to_start() {
    let package = Package::new();
    let mut terminal = outer(&package, &quote(&bin_path("climon2-monitor")));
    let diagnostic = refusal(&mut terminal);
    assert!(
        diagnostic.starts_with(
            "climon2: error: cannot find the climon2 executable home: invalid SemVer version (logs: "
        ),
        "{diagnostic:?}"
    );
    assert_released(&package, &mut terminal, 125);
    package.assert_clean();
}

/// The status bar with nothing selected, `cols` wide, with the palette's
/// hint unless key hints are off (#855).
fn unselected_bar(cols: u16, hint: bool) -> String {
    let hint = hint.then_some(SESSIONS_HINT);
    support::status_bar(usize::from(cols), TOP_ROW, ["", "", "Direct"], None, hint)
}

/// The empty monitor as specified: the status bar, then the empty
/// state's `lines` centred in the rows below it, an odd spare row above the
/// text. Each line is centred on the middle column: it starts half the
/// columns less half its width from the left, both halves rounded down.
fn empty_monitor(rows: u16, cols: u16, lines: &[&str]) -> String {
    centred_below(&unselected_bar(cols, true), rows, cols, lines)
}

/// The empty monitor with chrome on and key hints off (#855): the status
/// drawer saying no session is selected, with the key mode inside, then
/// the empty state's `lines` centred in the rows below it.
fn drawer_monitor(rows: u16, cols: u16, lines: &[&str]) -> String {
    framed_below(rows, cols, None, lines)
}

/// [`expected_screen`] with chrome on, as a monitor with no saved
/// preferences opens: the band, with the palette's hint, above the
/// framed empty state.
fn drawer_screen(rows: u16, cols: u16) -> String {
    framed_below(rows, cols, Some(SESSIONS_HINT), &[EMPTY])
}

/// A host `rows` by `cols` with chrome on and no session selected (#1475):
/// the band, its header one cell in from each end with any `hint`, then
/// half blocks framing the empty state's `lines`, centred in the session's
/// area inside the frame and its padding as [`centred_below`] centres them.
fn framed_below(rows: u16, cols: u16, hint: Option<&str>, lines: &[&str]) -> String {
    let wide = usize::from(cols);
    let header = support::status_bar(wide - 2, TOP_ROW, ["", "", "Direct"], None, hint);
    let padding = format!("█{:width$}█", "", width = wide - 2);
    let inside = centred_below("", rows - 4, cols - 4, lines);
    let body = inside.lines().skip(1).map(|line| format!("█ {line} █"));
    [format!(" {header} "), "▄".repeat(wide), padding.clone()]
        .into_iter()
        .chain(body)
        .chain([padding, "▀".repeat(wide)])
        .collect::<Vec<_>>()
        .join("\n")
}

/// A host `rows` by `cols` showing the top row `top` (or the rows of a
/// status drawer) and below it `lines`
/// centred as [`empty_monitor`] centres them.
fn centred_below(top: &str, rows: u16, cols: u16, lines: &[&str]) -> String {
    let (rows, cols) = (usize::from(rows), usize::from(cols));
    let tops: Vec<_> = top.split('\n').collect();
    let first = tops.len() + (rows - tops.len() - lines.len()).div_ceil(2);
    (0..rows)
        .map(|row| match row {
            _ if row < tops.len() => tops[row].to_owned(),
            _ if (first..first + lines.len()).contains(&row) => {
                let line = lines[row - first];
                let left = cols / 2 - line.chars().count() / 2;
                format!("{:left$}{line:<width$}", "", width = cols - left)
            }
            _ => " ".repeat(cols),
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The empty monitor with no session and nothing else to say.
fn expected_screen(rows: u16, cols: u16) -> String {
    empty_monitor(rows, cols, &[EMPTY])
}

/// The monitor owns the host: its own alternate screen showing the top row and
/// the empty state, raw input, bracketed paste, SGR-encoded button and drag
/// mouse reports and focus reports, no cursor, every other mode at the
/// baseline, and the host's title untouched.
fn opened(terminal: &mut Terminal) {
    // The status drawer or bar slides in at start-up (#860): its label in
    // the top row is its end state.
    whole_frame_shows(terminal, EMPTY, |screen| {
        let top = screen.lines().next().unwrap_or_default();
        screen.contains(EMPTY) && top.contains("No session selected")
    });
    owns_host(terminal);
}

/// The monitor owns the host as [`opened`] checks, showing exactly `expected`.
fn opened_on(terminal: &mut Terminal, expected: &str) {
    shows(terminal, expected);
    owns_host(terminal);
}

/// Whether `output` ends where a monitor frame ends: its closing SGR 0, or
/// the cursor shown after it. Neither occurs inside a frame, whose cells
/// set SGR as `0;...` and whose cursor is hidden while they are written.
/// The monitor's attention reports (#114) and a toast's bell (#115) follow
/// the frame they were learned with, so they may end the output after it.
fn frame_ended(output: &[u8]) -> bool {
    let mut output = output;
    while let Some(rest) = [WORKING, BLOCKED, b"\x07"]
        .iter()
        .find_map(|report| output.strip_suffix(*report))
    {
        output = rest;
    }
    output.ends_with(b"\x1b[0m") || output.ends_with(b"\x1b[?25h")
}

/// Waits until `condition` holds of a screen that shows only whole frames:
/// the output ended where a frame ends and nothing arrived while the screen
/// was read. A host read can split a frame, so the screen alone may show one
/// half painted. `what` names the condition for a failure.
fn whole_frame_shows(terminal: &Terminal, what: &str, condition: impl Fn(&str) -> bool) {
    let mut screen = String::new();
    let shown = give_up::poll_for(|| {
        let before = terminal.received_total();
        let ended = frame_ended(&terminal.received_tail(256));
        screen = terminal.screen();
        // A condition may read the terminal too: nothing may arrive until
        // it has.
        let shown = ended && condition(&screen);
        (shown && terminal.received_total() == before).then_some(())
    });
    assert!(
        shown.is_some(),
        "{what} never shown in a whole frame:\n{screen}"
    );
}

/// What `find` finds on a screen that shows only whole frames, as
/// [`whole_frame_shows`] reads one, waited for until it finds something.
/// Whatever `find` reads of `terminal` besides the screen, such as cell
/// styles, is read before the frame is known whole, so it is of the same
/// frame. `what` names the thing found for a failure.
fn whole_frame_found<T>(terminal: &Terminal, what: &str, find: impl Fn(&str) -> Option<T>) -> T {
    give_up::wait_for(what, || {
        let before = terminal.received_total();
        let ended = frame_ended(&terminal.received_tail(256));
        let found = find(&terminal.screen());
        let whole = ended && terminal.received_total() == before;
        found.filter(|_| whole)
    })
}

/// Waits until a whole frame shows no large sessions drawer.
fn drawer_closed(terminal: &Terminal) {
    whole_frame_shows(terminal, "no large drawer", |screen| {
        !support::drawer::any(screen)
    });
}

/// Waits until the host shows exactly `expected`.
fn shows(terminal: &mut Terminal, expected: &str) {
    terminal
        .wait_for_screen(|screen| screen == expected)
        .unwrap();
}

fn owns_host(terminal: &mut Terminal) {
    terminal.wait_for_input_ready().unwrap();
    assert_eq!(
        terminal.modes(),
        Modes {
            alternate_screen: true,
            cursor_visible: false,
            mouse: true,
            mouse_drag: true,
            sgr_mouse: true,
            focus: true,
            bracketed_paste: true,
            ..Modes::BASELINE
        }
    );
    assert_only_own_oscs(terminal);
    assert_host_reports(terminal, false);
}

/// The executable of the one running monitor process this test owns.
fn monitor_process(package: &Package) -> (i32, String) {
    let processes: Vec<_> = package
        .isolation
        .owned_pids()
        .into_iter()
        .map(|pid| (pid, executable(pid)))
        .filter(|(_, command)| command.ends_with("/climon2-monitor"))
        .collect();
    assert_eq!(processes.len(), 1, "{processes:?}");
    processes.into_iter().next().unwrap()
}

/// ENT-01 (Monitor layer): from an installed release, `c2 monitor` and
/// `c2 m` open the same monitor through the launcher, the CLI and the version's installed `climon2-monitor`: one
/// permanent top row above the explicit empty state. Prefix+x exits 0 and releases the host even split across
/// reads: the monitor has read the prefix alone before x is typed.
#[test]
fn installed_monitor_and_m_open_the_same_monitor() {
    let package = Package::new();
    without_first_run_toast(&package);
    let installed = package
        .executable_home()
        .canonicalize()
        .unwrap()
        .join(VERSION)
        .join("climon2-monitor");
    let expected = expected_screen(ROWS, COLS);
    for command in ["c2 monitor", "c2 m"] {
        let mut terminal = outer(&package, command);
        opened(&mut terminal);
        let (monitor, executable) = monitor_process(&package);
        assert_eq!(executable, installed.to_str().unwrap());
        assert_eq!(terminal.screen(), expected, "{command}");
        read_alone(&mut terminal, monitor, b"\x1d");
        terminal.send(b"x").unwrap();
        assert_released(&package, &mut terminal, 0);
    }
    package.assert_clean();
}

/// INP-01 (Monitor layer): the monitor reuses the configured client escape
/// prefix: prefix+x exits 0. Ctrl+C, the default prefix and its x are not
/// exits: a monitor that has read them still runs, and leaves on SIGTERM with
/// that signal's status, not prefix+x's.
#[test]
fn installed_monitor_exits_with_the_configured_prefix() {
    let package = Package::new();
    without_first_run_toast(&package);
    fs::write(
        config_file(&package),
        "client.escape_prefix = \"Ctrl+B\"\ntui.show_tips = false",
    )
    .unwrap();
    let mut ignoring = outer(&package, "c2 monitor");
    opened(&mut ignoring);
    assert_eq!(ignoring.screen(), expected_screen(ROWS, COLS));
    let monitor = monitor_process(&package).0;
    read_alone(&mut ignoring, monitor, b"\x03\x1dx");
    kill(Pid::from_raw(monitor), Signal::SIGTERM)
        .expect("the monitor still runs after reading Ctrl+C and the default prefix+x");
    assert_released(&package, &mut ignoring, 143);
    let mut exiting = outer(&package, "c2 monitor");
    opened(&mut exiting);
    exiting.send(b"\x02x").unwrap();
    assert_released(&package, &mut exiting, 0);
    package.assert_clean();
}

/// The process state `ps` reports, such as `T` once stopped.
fn state(pid: i32) -> String {
    let output = Command::new("/bin/ps")
        .args(["-o", "stat=", "-p", &pid.to_string()])
        .output()
        .unwrap();
    String::from_utf8_lossy(&output.stdout).trim().to_owned()
}

/// Stops `pid`, and returns once it no longer runs.
fn stop(pid: i32) {
    kill(Pid::from_raw(pid), Signal::SIGSTOP).unwrap();
    give_up::wait_for(&format!("{pid} to stop"), || {
        state(pid).starts_with('T').then_some(())
    });
}

/// Has `monitor` read `bytes` in one read of their own: they all reach its
/// terminal while it is stopped, then it resumes and reads every one before
/// this returns. No more than every host holds unread
/// ([`support::HELD_UNREAD`]): the send of more would wait for the stopped
/// monitor forever.
fn read_alone(terminal: &mut Terminal, monitor: i32, bytes: &[u8]) {
    support::assert_held_unread(bytes);
    stop(monitor);
    terminal.send(bytes).unwrap();
    terminal.wait_for_unread_input(bytes.len()).unwrap();
    kill(Pid::from_raw(monitor), Signal::SIGCONT).unwrap();
    terminal.wait_for_unread_input(0).unwrap();
}

/// INP-03 (Monitor layer, empty monitor): a paste never exits, never completes
/// a pending prefix and leaves none pending, so typed x after it is not an
/// exit either. Once the monitor has read every pasted byte it is still
/// running, and leaves on SIGTERM, not with prefix+x's status.
#[test]
fn pastes_never_exit_or_leave_a_pending_prefix() {
    let package = Package::new();
    without_first_run_toast(&package);
    let mut terminal = outer(&package, "c2 monitor");
    opened(&mut terminal);
    let monitor = monitor_process(&package).0;
    read_alone(&mut terminal, monitor, PASTES);
    kill(Pid::from_raw(monitor), Signal::SIGTERM)
        .expect("the monitor still runs after reading every paste");
    assert!(!written(&mut terminal).contains("climon2: error"));
    assert_released(&package, &mut terminal, 143);
    package.assert_clean();
}

/// EXT-03 (Monitor layer, empty monitor): catchable SIGINT, SIGTERM and SIGHUP
/// leave through the same clean path as prefix+x with signal-style status: the
/// baseline and exact termios are restored and nothing is printed.
#[test]
fn signals_release_the_host_with_signal_style_status() {
    let package = Package::new();
    without_first_run_toast(&package);
    for (signal, status) in [
        (Signal::SIGINT, 130),
        (Signal::SIGTERM, 143),
        (Signal::SIGHUP, 129),
    ] {
        let mut terminal = outer(&package, "c2 monitor");
        opened(&mut terminal);
        kill(Pid::from_raw(monitor_process(&package).0), signal).unwrap();
        terminal
            .wait_for_text(&format!("OUTER-DONE={status}"))
            .unwrap();
        assert!(!written(&mut terminal).contains("climon2: error"));
        assert_released(&package, &mut terminal, status);
    }
    package.assert_clean();
}

/// Spec #73 Host terminal; TRM-04 (Monitor layer, empty monitor): SIGWINCH
/// redraws the top row and the empty state at the new size, leaving nothing of
/// the old frame behind, and one frame replaces the other without blanking or
/// flashing: until its exit, the monitor never erases the screen or shows the
/// cursor.
#[test]
fn resizing_the_host_redraws_the_monitor_at_the_new_size() {
    let package = Package::new();
    without_first_run_toast(&package);
    let mut terminal = outer(&package, "c2 monitor");
    opened(&mut terminal);
    for (rows, cols) in [(12, 50), (40, 160)] {
        terminal.resize(rows, cols).unwrap();
        let expected = expected_screen(rows, cols);
        shows(&mut terminal, &expected);
        assert!(!terminal.modes().cursor_visible);
    }
    let received = terminal.received();
    terminal.send(b"\x1dx").unwrap();
    assert_released(&package, &mut terminal, 0);
    let frames = &received[position(&received, b"\x1b[?1049h")..];
    assert!(!contains(frames, b"\x1b[?25h"), "cursor shown");
    assert!(!erases(frames), "screen erased");
    package.assert_clean();
}

fn contains(bytes: &[u8], needle: &[u8]) -> bool {
    bytes.windows(needle.len()).any(|window| window == needle)
}

/// Whether `bytes` hold an erase in display or in line: CSI, optional digits,
/// then `J` or `K`.
fn erases(bytes: &[u8]) -> bool {
    bytes.windows(2).enumerate().any(|(start, window)| {
        window == b"\x1b["
            && bytes[start + 2..]
                .iter()
                .find(|byte| !byte.is_ascii_digit())
                .is_some_and(|last| matches!(last, b'J' | b'K'))
    })
}

/// EXT-03 (Fault layer, empty monitor): a render failure while the monitor owns
/// the host first leaves its alternate screen and restores the baseline and
/// exact termios, then prints one diagnostic, and exits with the climon2 error
/// code. Only hook-enabled debug siblings inject it. The failure comes before
/// the host answers the monitor's own queries, and no answer reaches the
/// shell after the release (#1044).
#[test]
fn debug_hook_render_failure_restores_the_host_before_its_diagnostic() {
    if env::var_os("CLIMON2_E2E_ARCHIVE").is_some() {
        return;
    }
    let package = Package::new();
    let mut terminal = outer(
        &package,
        &format!(
            "{} CLIMON2_MONITOR_FAULT=draw c2 monitor",
            answers_awaited(&package)
        ),
    );
    assert_diagnosed_after_release(
        &mut terminal,
        "climon2: error: injected draw failure (logs: ",
    );
    assert_released(&package, &mut terminal, 125);
    // Nothing was painted, so nothing was reported or titled (#1504).
    let signals = monitor_signals(&terminal);
    assert_eq!(signals, [title_pushed(), title_popped()]);
    package.assert_clean();
}

/// The environment that stands the clock of the wait for the host's answers
/// still, so a monitor that ends before they arrive waits for them however
/// slowly the host answers: an answer arriving after the release would be
/// echoed among what the monitor wrote (#1044).
fn answers_awaited(package: &Package) -> String {
    let clock = package.isolation.home().join("query-clock");
    fs::write(&clock, "=0").unwrap();
    format!("CLIMON2_MONITOR_QUERY_CLOCK={}", quote(&clock))
}

/// Everything the monitor wrote: its own alternate screen entered and left,
/// then exactly one diagnostic line, beginning `diagnostic`, with its log.
fn assert_diagnosed_after_release(terminal: &mut Terminal, diagnostic: &str) {
    let written = written(terminal);
    let entered = written.find("\x1b[?1049h").unwrap();
    let left = written.rfind("\x1b[?1049l").unwrap();
    let reported = written
        .find(diagnostic)
        .unwrap_or_else(|| panic!("{diagnostic:?} missing from {written:?}"));
    assert!(entered < left && left < reported, "{written:?}");
    assert!(written.ends_with(")\r\n"), "{written:?}");
    assert_eq!(written.matches("climon2: error:").count(), 1, "{written:?}");
}

/// EXT-03 (Fault layer, empty monitor): a failed wait for host input ends the
/// monitor at once instead of spinning: it leaves its alternate screen and
/// restores the baseline and exact termios, then prints one diagnostic, and
/// exits with the climon2 error code. Only hook-enabled debug siblings inject
/// it, by failing the wait as the kernel fails one given no descriptor table
/// (EFAULT). No answer to the monitor's own queries reaches the shell after
/// the release (#1044).
#[test]
fn debug_hook_input_wait_failure_restores_the_host_before_its_diagnostic() {
    if env::var_os("CLIMON2_E2E_ARCHIVE").is_some() {
        return;
    }
    let package = Package::new();
    let mut terminal = outer(
        &package,
        &format!(
            "{} CLIMON2_MONITOR_FAULT=poll c2 monitor",
            answers_awaited(&package)
        ),
    );
    assert_diagnosed_after_release(
        &mut terminal,
        "climon2: error: cannot wait for host input: Bad address (os error 14) (logs: ",
    );
    assert_released(&package, &mut terminal, 125);
    package.assert_clean();
}

/// The monitor released the host before its one closed-terminal diagnostic,
/// logged it and exited 125, leaving nothing behind.
fn assert_closed_host_terminal(package: &Package, terminal: &mut Terminal) {
    assert_diagnosed_after_release(terminal, "climon2: error: the host terminal closed (logs: ");
    assert_released(package, terminal, 125);
    let log = monitor_log(package);
    assert!(
        log.contains("monitor failed error=the host terminal closed"),
        "{log}"
    );
    package.assert_clean();
}

/// EXT-03 (Monitor layer, empty monitor): when its host input hangs up, the
/// monitor ends at once instead of spinning: it releases the host it still
/// writes to, then reports the closed terminal, also in its general log, with
/// the climon2 error code. The terminal hangs up while the monitor waits for
/// input, so the monitor may read either the end of input or, while Linux is
/// still hanging the terminal up, EIO: the last close of its master can come
/// later than this test's, from a child that another test is spawning.
#[test]
fn a_hung_up_host_input_releases_the_host_before_its_diagnostic() {
    let package = Package::new();
    without_first_run_toast(&package);
    let input = InputTerminal::open(ROWS, COLS).unwrap();
    let mut terminal = outer(&package, &format!("c2 monitor < {}", quote(input.path())));
    terminal.wait_for_text(EMPTY).unwrap();
    input.hang_up();
    assert_closed_host_terminal(&package, &mut terminal);
}

/// EXT-03 (Monitor layer, empty monitor): host input that fails with EIO is
/// the closed host terminal too, as Linux fails reads while it is still
/// hanging a terminal up: the monitor releases the host before the same one
/// diagnostic, also in its general log, with the climon2 error code. Here the
/// monitor is a background job of the outer shell with SIGTTIN ignored, so
/// its read of the typed newline fails with EIO; the shell then reads that
/// newline once the monitor has restored termios, with echo off for that
/// read alone and then exactly the termios the monitor left: macOS re-runs
/// input that arrived in raw mode through its input processing at the next
/// canonical read (`PENDIN`), which would echo the newline after the
/// diagnostic, where Linux echoed nothing on arrival. Only the monitor writes
/// errors to the host: older bash (macOS `/bin/bash` 3.2, Ubuntu 24.04's
/// 5.2) reports the finished job (`[1]+  Exit 125 ...`) on its own stderr,
/// which goes nowhere.
#[test]
fn host_input_failing_with_eio_releases_the_host_before_its_diagnostic() {
    let package = Package::new();
    without_first_run_toast(&package);
    // A host that answers nothing: its answers to the monitor's own
    // queries would be input the job fails to read before the test types.
    let silent = climon2_test_term::Options {
        replies: false,
        ..climon2_test_term::Options::default()
    };
    let mut terminal = support::outer_with(
        &package,
        Path::new("/bin/bash"),
        &format!(
            "printf '\\033]2;{TITLE}\\007'; printf 'BEFORE-MONITOR\\n'; \
             trap '' TTIN TTOU; set -m; exec 3>&2 2>/dev/null; \
             c2 monitor 2>&3 3>&- & wait $!; s=$?; set +m; exec 3>&-; \
             r=$(stty -g); stty -echo; IFS= read -r _; stty \"$r\"; (exit $s)"
        ),
        (ROWS, COLS),
        silent,
    );
    terminal.wait_for_text(EMPTY).unwrap();
    terminal.send(b"\n").unwrap();
    assert_closed_host_terminal(&package, &mut terminal);
}

/// Spec #73 Exit (diagnostics): the monitor writes content-free records to its
/// own general log in the climon2 home; typed input reaches no log.
#[test]
fn installed_monitor_logs_content_free_records_to_its_general_log() {
    let package = Package::new();
    without_first_run_toast(&package);
    let mut terminal = outer(&package, "CLIMON2_LOG=trace c2 monitor");
    opened(&mut terminal);
    terminal.send("typed-secret-not-for-logs-5e1").unwrap();
    terminal.send(b"\x1dx").unwrap();
    assert_released(&package, &mut terminal, 0);
    let log = monitor_log(&package);
    assert!(log.contains(" role=monitor "), "{log}");
    assert!(
        log.contains(&format!("monitor started version={VERSION}")),
        "{log}"
    );
    assert!(log.contains("monitor stopped status=0"), "{log}");
    for path in package.logs() {
        assert!(!fs::read_to_string(path).unwrap().contains("typed-secret"));
    }
    package.assert_clean();
}

/// KEY-10 and SET-06 (Monitor, amended by #859): with key hints off, or
/// `first_run_hint_shown` saved, no first-run toast shows; Ctrl+B opens
/// the key bindings screen whatever either says, and Escape closes it. A
/// later release's preference file, with a higher version and fields this
/// release does not know, is honoured and left as it is.
#[test]
fn no_first_run_toast_once_shown_or_without_hints_and_a_later_file_is_kept() {
    let package = Package::new();
    fs::write(config_file(&package), QUIET).unwrap();
    let mut hidden = outer_rows(&package, CHROME_ROWS, "c2 monitor");
    let quiet = drawer_monitor(CHROME_ROWS, COLS, &[EMPTY]);
    opened_on(&mut hidden, &quiet);
    hidden.send(b"\x02").unwrap();
    hidden.wait_for_text(" key bindings ").unwrap();
    hidden.send(b"\x1b\x1b[I").unwrap();
    shows(&mut hidden, &quiet);
    hidden.send(b"\x1dx").unwrap();
    assert_released(&package, &mut hidden, 0);
    assert!(!preferences_file(&package).exists());

    fs::write(config_file(&package), support::NO_TIPS).unwrap();
    let later = "version = 2\nfirst_run_hint_shown = true\n\n[tips]\nseen = [\"x\"]\n";
    fs::write(preferences_file(&package), later).unwrap();
    let mut suppressed = outer_rows(&package, CHROME_ROWS, "c2 monitor");
    let empty = drawer_screen(CHROME_ROWS, COLS);
    opened_on(&mut suppressed, &empty);
    suppressed.send(b"\x02").unwrap();
    suppressed.wait_for_text(" key bindings ").unwrap();
    suppressed.send(b"\x1dx").unwrap();
    assert_released(&package, &mut suppressed, 0);
    assert_eq!(
        fs::read_to_string(preferences_file(&package)).unwrap(),
        later
    );
    package.assert_clean();
}

/// The monitor's temporary file for its preference file
/// (`monitor-preferences.toml.<pid>.tmp`), which it renames over that file.
fn temporary_file(package: &Package) -> PathBuf {
    let monitor = monitor_process(package).0;
    package
        .isolation
        .climon2_home()
        .join(format!("monitor-preferences.toml.{monitor}.tmp"))
}

/// Hints and tips off, so no toast about them saves anything, with the [`FLUSH`]
/// toasts and patient deadlines.
const QUIET: &str = "tui.show_tips = false\ntui.show_key_hints = false\ntui.toast.margin = { rows = 0, columns = 0 }\n";

/// The new preferences file a release writes once prefix+2 or prefix+1
/// chose `mode`: the version, every current value, then the key mode and
/// the tips shown, none here.
fn saved_mode(mode: &str) -> String {
    let tips = [
        "attention_jump",
        "name_and_colour",
        "snapshot_mode",
        "machine_links",
        "vscode_title",
    ];
    let tips = tips.map(|tip| format!("tip_{tip}_shown = 0\n")).concat();
    format!("{}key_mode = \"{mode}\"\n{tips}", saved(false))
}

/// The climon2 home's preferences file is readable and writable only by
/// its owner, and no temporary file is left beside it.
fn private(package: &Package) {
    let path = preferences_file(package);
    let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o7777;
    assert_eq!(mode, 0o600);
    let temporary = home_entries(package)
        .into_iter()
        .any(|name| name.ends_with(".tmp"));
    assert!(!temporary, "{:?}", home_entries(package));
}

/// Waits until the climon2 home's preferences file says `expected`.
fn file_says(package: &Package, expected: &str) {
    let path = preferences_file(package);
    give_up::wait_for("the preferences saved", || {
        (fs::read_to_string(&path).ok()? == expected).then_some(())
    });
}

/// SET-04 and SET-05 (Monitor, #849; was HLP-01's Don't show again): a
/// choice, here the key mode's, is saved in the climon2 home's preference
/// file, private to its owner even under umask 000, and atomically: a new
/// temporary file renamed over the old one, so a hard link to the old file
/// keeps its bytes, and no temporary file is left behind. A longer,
/// readable file already under the temporary name, as an interrupted save
/// by a process with the same pid would leave, is replaced. Another climon2
/// home keeps its own choice.
#[test]
fn preferences_are_saved_privately_and_atomically_per_home() {
    let package = Package::new();
    fs::write(config_file(&package), QUIET).unwrap();
    let quiet = drawer_monitor(CHROME_ROWS, COLS, &[EMPTY]);
    let mut first = outer_rows(&package, CHROME_ROWS, "umask 000; c2 monitor");
    opened_on(&mut first, &quiet);
    let interrupted = temporary_file(&package);
    fs::write(
        &interrupted,
        "left by an interrupted save, longer than any saved choice\n",
    )
    .unwrap();
    fs::set_permissions(&interrupted, fs::Permissions::from_mode(0o644)).unwrap();
    first.send(b"\x1d2").unwrap();
    file_says(&package, &saved_mode("prefixed"));
    private(&package);
    first.send(b"\x1dx").unwrap();
    assert_released(&package, &mut first, 0);

    let old = package.isolation.home().join("old preferences");
    fs::hard_link(preferences_file(&package), &old).unwrap();
    let mut second = outer_rows(&package, CHROME_ROWS, "c2 monitor");
    let prefixed = quiet.replacen("Direct  ", "Prefixed", 1);
    opened_on(&mut second, &prefixed);
    second.send(b"\x1d1").unwrap();
    let direct = saved_mode("direct");
    file_says(&package, &direct);
    assert_eq!(fs::read_to_string(&old).unwrap(), saved_mode("prefixed"));
    second.send(b"\x1dx").unwrap();
    assert_released(&package, &mut second, 0);
    private(&package);

    let other = package.isolation.home().join("other home");
    fs::create_dir_all(&other).unwrap();
    fs::write(other.join("config.toml"), QUIET).unwrap();
    let mut elsewhere = outer_rows(
        &package,
        CHROME_ROWS,
        &format!("CLIMON2_HOME={} c2 monitor", quote(&other)),
    );
    opened_on(&mut elsewhere, &quiet);
    elsewhere.send(b"\x1dx").unwrap();
    assert_released(&package, &mut elsewhere, 0);
    assert!(!other.join("monitor-preferences.toml").exists());
    // The isolation removes only its own home's runtime directory.
    fs::remove_dir(runtime_directory(&other)).unwrap();
    private(&package);
    file_says(&package, &direct);
    fs::remove_file(config_file(&package)).unwrap();
    assert_saved_as(&package, &direct);
    let logs = monitor_logs(&package);
    for record in [
        "monitor preference saved field=key_mode value=\"prefixed\"",
        "monitor preference saved field=key_mode value=\"direct\"",
    ] {
        assert!(logs.contains(record), "{logs}");
    }
    package.assert_clean();
}

/// SET-05 (Monitor; derived scenario: a save interrupted before its
/// rename): before it saves, the monitor removes the temporary preference
/// files that processes no longer running left in its climon2 home, so a
/// crash before the rename leaves nothing for good. It keeps those of
/// running processes, which may still be saving, and any other file. No
/// process ever runs as 2147483647, the largest pid: Linux keeps pids below
/// 2^22 and macOS below 100000.
#[test]
fn saving_removes_temporary_files_that_ended_processes_left_behind() {
    let package = Package::new();
    fs::write(config_file(&package), QUIET).unwrap();
    let home = package.isolation.climon2_home();
    let ended = home.join(format!("monitor-preferences.toml.{}.tmp", i32::MAX));
    let running = home.join(format!(
        "monitor-preferences.toml.{}.tmp",
        std::process::id()
    ));
    let other = home.join("monitor-preferences.toml.saved.tmp");
    for path in [&ended, &running, &other] {
        fs::write(path, "left by a save interrupted before its rename\n").unwrap();
    }
    let mut terminal = outer_rows(&package, CHROME_ROWS, "c2 monitor");
    opened_on(&mut terminal, &drawer_monitor(CHROME_ROWS, COLS, &[EMPTY]));
    terminal.send(b"\x1d2").unwrap();
    file_says(&package, &saved_mode("prefixed"));
    assert!(!ended.exists());
    assert!(running.exists() && other.exists());
    terminal.send(b"\x1dx").unwrap();
    assert_released(&package, &mut terminal, 0);
    fs::remove_file(running).unwrap();
    fs::remove_file(other).unwrap();
    fs::remove_file(config_file(&package)).unwrap();
    assert_saved_as(&package, &saved_mode("prefixed"));
    package.assert_clean();
}

/// Waits until the host shows a toast whose line starts `text`, cut to
/// 40% of the host's width.
fn notice_shown(terminal: &Terminal, text: &str) {
    whole_frame_shows(terminal, text, |screen| {
        screen.contains(&format!("│ {text}"))
    });
}

/// SET-06 (Monitor, #859; derived scenario: an unreadable or broken
/// preferences file): a file without a valid version counts as missing, and
/// a bad field takes its default; either is a notice toast naming the
/// problem, and the general log records it. The monitor never rewrites the
/// file implicitly. A directory in place of the file is unreadable.
#[test]
fn an_unreadable_or_malformed_preference_file_is_a_notice_toast() {
    let package = Package::new();
    fs::write(config_file(&package), QUIET).unwrap();
    for (text, reason) in [
        (
            "first_run_hint_shown = true\n",
            "Monitor preferences: version is missing or not a whole number of at least 1; using defaults",
        ),
        (
            "version = 1\nfirst_run_hint_shown = \"yes\"\n",
            "Monitor preferences: first_run_hint_shown must be true or false; using defaults",
        ),
    ] {
        fs::write(preferences_file(&package), text).unwrap();
        let mut terminal = outer_rows(&package, CHROME_ROWS, "c2 monitor");
        notice_shown(&terminal, &reason[..40]);
        terminal.send(b"\x1dx").unwrap();
        assert_released(&package, &mut terminal, 0);
        assert_eq!(
            fs::read_to_string(preferences_file(&package)).unwrap(),
            text
        );
        assert!(
            monitor_logs(&package)
                .contains(&format!("monitor preferences unusable problem={reason}")),
            "{}",
            monitor_logs(&package)
        );
    }
    fs::remove_file(preferences_file(&package)).unwrap();
    fs::create_dir(preferences_file(&package)).unwrap();
    let mut terminal = outer_rows(&package, CHROME_ROWS, "c2 monitor");
    notice_shown(&terminal, "Monitor preferences: cannot read");
    terminal.send(b"\x1dx").unwrap();
    assert_released(&package, &mut terminal, 0);
    assert!(preferences_file(&package).is_dir());
    package.assert_clean();
}

/// SET-07 (Monitor, Fault, #859: a temporary file or a preferences file
/// that cannot be written): a save that fails is a notice toast and logged;
/// the choice holds for the run but nothing is left behind, and once a save
/// succeeds a broken file is replaced by a new one and kept beside it as a
/// backup (SET-06, #974). First a directory occupies the monitor's temporary
/// file, so the save cannot create it; then a directory in place of the
/// preference file, which cannot be read, so no save of that run touches it
/// (#1259).
#[test]
fn a_failing_save_is_a_notice_toast_and_saves_nothing() {
    let package = Package::new();
    fs::write(config_file(&package), QUIET).unwrap();
    let broken = "first_run_hint_shown = true\n";
    fs::write(preferences_file(&package), broken).unwrap();
    let mut terminal = outer_rows(&package, CHROME_ROWS, "c2 monitor");
    notice_shown(&terminal, "Monitor preferences: version is missing");
    let temporary = temporary_file(&package);
    fs::create_dir(&temporary).unwrap();
    terminal.send(b"\x1d2").unwrap();
    notice_shown(&terminal, "Could not save preferences: File exists");
    // Prefix+2 took the monitor to Prefixed mode, which the drawer shows.
    terminal.wait_for_text("Prefixed").unwrap();
    assert!(
        monitor_logs(&package)
            .contains("monitor preference not saved error=File exists (os error 17)")
    );
    fs::remove_dir(&temporary).unwrap();
    // The choice held for the run, so prefix+1 changes it, saved.
    terminal.send(b"\x1d1").unwrap();
    file_says(&package, &saved_mode("direct"));
    terminal.send(b"\x1dx").unwrap();
    assert_released(&package, &mut terminal, 0);
    let backup = "monitor-preferences.toml.1.bak";
    let kept = package.isolation.climon2_home().join(backup);
    assert_eq!(fs::read_to_string(kept).unwrap(), broken);

    fs::remove_file(preferences_file(&package)).unwrap();
    fs::create_dir(preferences_file(&package)).unwrap();
    let mut replaced = outer_rows(&package, CHROME_ROWS, "c2 monitor");
    notice_shown(&replaced, "Monitor preferences: cannot read");
    replaced.send(b"\x1d2").unwrap();
    notice_shown(&replaced, "Could not save preferences: monitor-pref");
    assert_eq!(
        home_entries(&package),
        [
            "config.toml",
            "logs",
            "monitor-preferences.toml",
            backup,
            "owner"
        ]
    );
    replaced.send(b"\x1dx").unwrap();
    assert_released(&package, &mut replaced, 0);
    assert!(preferences_file(&package).is_dir());
    package.assert_clean();
}

/// KEY-03 (Monitor, over the empty monitor): with Ctrl+[ (Escape) as the
/// prefix, Escape cannot close the key bindings screen (#853), the accepted
/// limitation. Ctrl+B opens it, naming the
/// prefix `Ctrl+[`; a doubled Escape is one
/// literal Escape, which it owns, so a resize repaints it still open; a lone
/// Escape waits as the prefix, and x after it exits with status 0.
#[test]
fn with_escape_as_the_prefix_escape_cannot_close_the_key_bindings_and_prefix_x_still_exits() {
    let package = Package::new();
    fs::write(
        config_file(&package),
        "client.escape_prefix = \"Ctrl+[\"\ntui.show_tips = false\ntui.show_key_hints = false",
    )
    .unwrap();
    let mut terminal = outer_rows(&package, CHROME_ROWS, "c2 monitor");
    let quiet = drawer_monitor(CHROME_ROWS, COLS, &[EMPTY]);
    opened_on(&mut terminal, &quiet);
    terminal.send(b"\x02").unwrap();
    terminal.wait_for_text(" key bindings ").unwrap();
    terminal
        .wait_for_text("Legacy keys · Prefix Ctrl+[")
        .unwrap();
    let monitor = monitor_process(&package).0;
    read_alone(&mut terminal, monitor, b"\x1b\x1b");
    terminal.resize(29, 81).unwrap();
    // The test terminal has 29 rows at once; the session frame's bottom
    // edge, on the last row and 81 cells long, shows the monitor has
    // drawn at the new size (#1107).
    let bottom = "▀".repeat(81);
    whole_frame_shows(&terminal, "the key bindings at 29 by 81", |screen| {
        screen.lines().count() == 29
            && screen.lines().nth(28) == Some(bottom.as_str())
            && screen.contains(" key bindings ")
    });
    read_alone(&mut terminal, monitor, b"\x1b");
    terminal.send(b"x").unwrap();
    assert_released(&package, &mut terminal, 0);
    package.assert_clean();
}

/// A kept session running `script` in bash: its full session ID. Each
/// script holds until `$HOME/<finish>` exists, however long that takes; a
/// failed test's `Package` ends what it left. Its daemon reads the
/// status clock [`clock`] gives it. A release archive's daemon has no clock
/// hook, so there it is given none and reads the real clock ([`settled`]).
fn kept(package: &Package, script: &str, finish: &str) -> String {
    let at = clock(package, None);
    kept_on(package, script, finish, (!archive()).then_some(&at))
}

/// The [`T0`] of the daemons' controllable status clock,
/// 2027-01-15T08:00:00.000Z.
const T0: u64 = 1_800_000_000_000;

/// A new controllable status clock for one session's daemon, set to
/// `millis` after [`T0`], or by default one second later than the clock
/// made before it, starting a second after [`T0`]: so idle sessions sort
/// newest created first. Nothing advances it, so no heuristic sample ever
/// changes a session's status; only what its application reports does, at
/// the clock's time.
fn clock(package: &Package, millis: Option<u64>) -> PathBuf {
    let home = package.isolation.home();
    let made = fs::read_dir(home)
        .unwrap()
        .filter(|entry| {
            // Not the `.ack` files the daemons write beside their clocks.
            let name = entry.as_ref().unwrap().file_name();
            let name = name.to_string_lossy();
            name.starts_with("clock-") && !name.contains('.')
        })
        .count() as u64;
    let path = home.join(format!("clock-{made}"));
    let millis = millis.unwrap_or((made + 1) * 1000);
    fs::write(&path, (T0 + millis).to_string()).unwrap();
    path
}

/// [`kept`], by a session daemon that does not offer `yield-v1` (its test
/// hook; a test build only): a daemon from before ADR 0019.
fn kept_without_yield(package: &Package, script: &str, finish: &str) -> String {
    let at = clock(package, None);
    let withheld = ("CLIMON2_DAEMON_WITHHOLD", Path::new("yield-v1"));
    kept_with(
        package,
        script,
        finish,
        vec![("CLIMON2_DAEMON_CLOCK", &at), withheld],
    )
}

/// [`kept`], with the daemon reading its status clock from `clock`,
/// if one is given.
fn kept_on(package: &Package, script: &str, finish: &str, clock: Option<&Path>) -> String {
    kept_with(
        package,
        script,
        finish,
        Vec::new()
            .into_iter()
            .chain(clock.map(|clock| ("CLIMON2_DAEMON_CLOCK", clock)))
            .collect(),
    )
}

/// [`kept`], its daemon given the test `hooks`.
fn kept_with(package: &Package, script: &str, finish: &str, hooks: Vec<(&str, &Path)>) -> String {
    let script = format!("{script}\nuntil [ -e \"$HOME/{finish}\" ]; do sleep 0.05; done");
    let output = support::scripted_with(
        package,
        "c2",
        &["exec", "--detached", "/bin/bash", "-c", &script],
        std::process::Stdio::piped(),
        &hooks,
    );
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

/// Ends every kept session `kept` started, once `finish` exists, and
/// waits until their metadata is gone.
fn finish_sessions(package: &Package, finish: &str) {
    fs::write(package.isolation.home().join(finish), b"").unwrap();
    // Session metadata, not a listing, which could race an ending session.
    let sessions = package.isolation.climon2_home().join("sessions");
    let metadata = || {
        fs::read_dir(&sessions).map_or(0, |entries| {
            entries
                .filter(|entry| {
                    entry
                        .as_ref()
                        .unwrap()
                        .path()
                        .extension()
                        .is_some_and(|ext| ext == "pty")
                })
                .count()
        })
    };
    give_up::wait_for("every session to end", || (metadata() == 0).then_some(()));
}

/// Every `logs/<id>/library-*.log` the monitor's library instances created.
fn library_logs(package: &Package, id: &str) -> Vec<PathBuf> {
    let directory = package.isolation.climon2_home().join("logs").join(id);
    let mut logs: Vec<_> = fs::read_dir(directory)
        .map(|entries| {
            entries
                .map(|entry| entry.unwrap().path())
                .filter(|path| {
                    path.file_name()
                        .and_then(|name| name.to_str())
                        .is_some_and(|name| name.starts_with("library-"))
                })
                .collect()
        })
        .unwrap_or_default();
    logs.sort();
    logs
}

/// Waits until a whole frame has a row that contains `text`.
fn shows_row(terminal: &mut Terminal, text: &str) {
    whole_frame_shows(terminal, text, |screen| match text.strip_prefix('║') {
        Some(row) => listed_row(screen, row),
        None => screen.lines().any(|line| line.contains(text)),
    });
}

/// The rows the large sessions drawer on `screen` lists, none while it is
/// closed or half drawn, each its status then its label, each run of spaces
/// in it one space.
fn drawer_rows(screen: &str) -> Vec<String> {
    let large = support::drawer::large(screen);
    let rows = large.into_iter().flat_map(|large| large.rows);
    rows.map(|row| squeezed(&format!("{} {}", row.status, row.label)))
        .collect()
}

/// Whether the large sessions drawer on `screen` lists a row that `wanted`
/// takes, as [`drawer_rows`] gives it.
fn drawer_row(screen: &str, wanted: impl Fn(&str) -> bool) -> bool {
    drawer_rows(screen).iter().any(|row| wanted(row))
}

/// Waits until a whole frame shows the large sessions drawer listing
/// `count` rows.
fn lists_count(terminal: &Terminal, count: usize) {
    whole_frame_shows(terminal, &format!("{count} rows"), |screen| {
        support::drawer::large(screen).is_some_and(|large| large.rows.len() == count)
    });
}

/// Waits until a whole frame shows the large sessions drawer searching
/// `search`.
fn searching(terminal: &Terminal, search: &str) {
    whole_frame_shows(terminal, search, |screen| {
        support::drawer::large(screen).is_some_and(|large| large.search == search)
    });
}

/// Whether the large sessions drawer on `screen` lists a row whose status,
/// then its label, starts with `text`, each run of spaces in either counting
/// as one.
fn listed_row(screen: &str, text: &str) -> bool {
    let text = squeezed(text);
    drawer_row(screen, |row| {
        format!("{row} ").starts_with(&text) || cut_from(row, &text)
    })
}

/// Whether the drawer row `shown` is `wanted` (both [`squeezed`]), whole
/// or cut with `…` at its column's end.
fn shown_as(shown: &str, wanted: &str) -> bool {
    shown.trim_end() == wanted.trim_end() || cut_from(shown, wanted)
}

/// Whether the drawer rows `shown` are `wanted`, one by one, each by
/// [`shown_as`].
fn rows_as(shown: &[String], wanted: &[String]) -> bool {
    shown.len() == wanted.len()
        && shown
            .iter()
            .zip(wanted)
            .all(|(shown, wanted)| shown_as(shown, wanted))
}

/// Whether `shown` is `wanted` cut with `…`.
fn cut_from(shown: &str, wanted: &str) -> bool {
    shown
        .strip_suffix('…')
        .is_some_and(|cut| !cut.is_empty() && wanted.starts_with(cut.trim_end()))
}

/// `text` with each run of spaces one space, and none at its start.
fn squeezed(text: &str) -> String {
    let mut squeezed = String::new();
    for character in text.trim_start().chars() {
        if character != ' ' || !squeezed.ends_with(' ') {
            squeezed.push(character);
        }
    }
    squeezed
}

/// Whether the packaged binaries are an exact release archive's, which has
/// no test hooks.
fn archive() -> bool {
    env::var_os("CLIMON2_E2E_ARCHIVE").is_some()
}

/// The status a real session whose title changed shows once it has
/// settled. Hooked daemons read the status clock [`kept`] gives them, which
/// nothing advances, so it stays Idle. A release archive's daemon has no
/// such hook: its heuristic sees the change, and ten quiet seconds later
/// requests attention, which stays without user input. Only a title is sure
/// to be seen there: a resize, as when the monitor takes the session, can
/// hide characters printed beside it (#1231).
fn settled() -> &'static str {
    if archive() { "Needs attention" } else { "Idle" }
}

/// The start of a large sessions drawer row showing `status` and `title`,
/// for [`shows_row`].
fn row(status: &str, title: &str) -> String {
    format!("║{status} {title}")
}

/// DSC-03 (Monitor, including its selection case), CTL-01 (Monitor),
/// COM-01 (Monitor), LIB-01 (Monitor) and HDL-01 (Monitor rows), with the
/// empty-start scenario (confirmed 2026-11-08): a monitor started on an
/// empty home lists kept sessions as they are created, without being
/// asked. The first eligible session to appear becomes the one-time
/// initial selection and is acquired (#266); a later arrival never moves
/// it and is never acquired. Each session gets one passive client, reused
/// across later passes: one start and one library log in its own session
/// log directory. A connected row shows the status its daemon reports
/// through `status-v1`, never a fabricated one (#107): Idle, or once a
/// release archive's daemon has seen its title change, Needs attention
/// ([`settled`]); its title
/// arrives through `title-v1`, and an untitled session shows its command
/// and arguments. On Linux the monitor maps exactly the session version's
/// `libclimon2_client.so`.
#[test]
fn sessions_appear_as_they_are_created_each_with_one_passive_client() {
    let package = Package::new();
    without_first_run_toast(&package);
    let mut terminal = outer(&package, "c2 monitor");
    opened(&mut terminal);
    let titled = kept(&package, "printf '\\033]2;Alpha\\007'", "finish");
    let alpha = controlled("Alpha", settled());
    top_row_is(&mut terminal, &alpha);
    // Its screen and title never change, so it stays Idle on any clock.
    let untitled = kept(&package, ": untitled", "finish");
    terminal.send("\x07").unwrap();
    shows_row(&mut terminal, &row("Idle", "/bin/bash -c : untitled"));
    shows_row(&mut terminal, &row(settled(), "Alpha"));
    terminal.send(ESCAPE).unwrap();
    top_row_is(&mut terminal, &alpha);
    for id in [&titled, &untitled] {
        let logs = library_logs(&package, id);
        assert_eq!(logs.len(), 1, "{logs:?}");
    }
    let attached =
        serde_json::json!({"lifecycle": "attached", "attachments": 1, "controlled": true});
    listed_as(&package, "Alpha", &attached);
    let detached =
        serde_json::json!({"lifecycle": "detached", "attachments": 0, "controlled": false});
    listed_as(&package, "untitled", &detached);
    if cfg!(target_os = "linux") {
        let monitor = monitor_process(&package).0;
        let maps = fs::read_to_string(format!("/proc/{monitor}/maps")).unwrap();
        let libraries: std::collections::BTreeSet<_> = maps
            .lines()
            .filter_map(|line| line.find('/').map(|start| &line[start..]))
            .filter(|path| path.ends_with("libclimon2_client.so"))
            .collect();
        let expected = package
            .executable_home()
            .canonicalize()
            .unwrap()
            .join(VERSION)
            .join("libclimon2_client.so");
        assert_eq!(
            libraries.into_iter().collect::<Vec<_>>(),
            [expected.to_str().unwrap()]
        );
    }
    terminal.send("\x1dx").unwrap();
    assert_released(&package, &mut terminal, 0);
    finish_sessions(&package, "finish");
    package.assert_clean();
}

/// How a fake daemon answers each connection.
#[derive(Clone)]
enum Answer {
    /// The hello as `id`, advertising `daemon-wire-v1` and `monitor-v1`;
    /// then, if the peer goes on to send anything (a client's Open, never a
    /// probe), record it and hang up.
    Hello(&'static str),
    /// Read the hello and never answer, until the prober hangs up.
    Silent,
    /// As [`Answer::Silent`], but the first connection waits at this gate
    /// (opened by a test after sending a request) and records
    /// [`Heard::Requested`] if the prober was still waiting for its hello
    /// when it passed. Later connections are [`Answer::Silent`].
    Watched(std::sync::Arc<Gate>),
    /// The hello as [`Answer::Hello`] gives it; then hold the connection,
    /// answering nothing, until the peer hangs up or the fake is dropped:
    /// a client's Open never completes while it holds.
    Held(&'static str),
    /// The hello as its own session, advertising `title-v1`, `status-v1`
    /// and `focus-v1` too, as the real daemon does; then, after a client's
    /// Open, these acts in turn, then a successful answer to its Leave.
    Serve(std::sync::Arc<Vec<Act>>),
    /// As [`Answer::Serve`], without advertising `focus-v1`.
    Unfocused(std::sync::Arc<Vec<Act>>),
    /// The hello as `id`, advertising `daemon-wire-v1` alone, so a monitor
    /// client never sends its Open; then hold until the peer hangs up.
    Bare(&'static str),
    /// As [`Answer::Serve`], each client taking its turn's acts and
    /// recording that it was served and each request it sent after them.
    Turns(std::sync::Arc<Turns>),
}

/// Each client's acts in turn, the last list for every later client, and
/// what a Kill's own connection is answered with.
struct Turns {
    taken: std::sync::atomic::AtomicUsize,
    acts: Vec<Vec<Act>>,
    kills: Vec<Act>,
}

impl Turns {
    fn answer(acts: Vec<Vec<Act>>) -> Answer {
        Self::killing(acts, Vec::new())
    }

    /// [`Turns::answer`], answering each Kill (#117) with `kills`, in which
    /// `"$open"` is the Kill's request ID.
    fn killing(acts: Vec<Vec<Act>>, kills: Vec<Act>) -> Answer {
        Answer::Turns(std::sync::Arc::new(Self {
            taken: std::sync::atomic::AtomicUsize::new(0),
            acts,
            kills,
        }))
    }

    /// The next client's acts.
    fn next(&self) -> Vec<Act> {
        let turn = self.taken.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        self.acts[turn.min(self.acts.len() - 1)].clone()
    }
}

/// What a serving fake daemon does after a client's Open, as the daemon
/// wire reference specifies its frames.
#[derive(Clone)]
enum Act {
    /// A frame of `code` with a JSON body, in which the string `"$open"` is
    /// the Open's request ID.
    Send(u8, Value),
    /// A frame of `code` with this binary body.
    Raw(u8, Vec<u8>),
    /// Wait until this file exists, for at most [`support::TIMEOUT`].
    Await(PathBuf),
    /// Wait until this file exists, for at most five [`support::TIMEOUT`]s: through a
    /// whole scenario.
    Hold(PathBuf),
    /// Answer the client's Leave only once this file exists, for at most
    /// [`support::TIMEOUT`]: its cleanup waits meanwhile.
    HoldLeave(PathBuf),
    /// Hang up.
    Close,
    /// Read every later request and answer none, a Leave included, until
    /// the peer hangs up.
    Unanswered,
}

/// A gate a test opens once, which a fake daemon's thread waits at.
#[derive(Default)]
struct Gate {
    open: std::sync::Mutex<bool>,
    opened: std::sync::Condvar,
}

impl Gate {
    fn open(&self) {
        *self.open.lock().unwrap() = true;
        self.opened.notify_all();
    }

    /// Waits until the gate is open.
    fn pass(&self) {
        let open = self.open.lock().unwrap();
        drop(self.opened.wait_while(open, |open| !*open).unwrap());
    }
}

/// What a fake daemon heard, in the order its threads recorded it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Heard {
    /// A connection was accepted.
    Connected,
    /// After the hello, the peer sent more: a client, not a probe.
    Client,
    /// The daemon is about to hang up on that client.
    HangingUp,
    /// A turn-taking fake has hung up on its client ([`Act::Close`]).
    HungUp,
    /// The peer hung up a silent connection.
    Closed,
    /// A turn-taking fake read a client's Open and began its turn.
    Served,
    /// After its acts, a turn-taking fake read a request with this code.
    Request(u8),
    /// A turn-taking fake read a Kill on its own connection (#117).
    Kill,
    /// A watched first connection was still open after the test's request
    /// was sent.
    Requested,
}

/// Every fake daemon's record of one test, in order: which session, what.
type Ear = std::sync::Arc<std::sync::Mutex<Vec<(&'static str, Heard)>>>;

fn hear(ear: &Ear, id: &'static str, heard: Heard) {
    ear.lock().unwrap().push((id, heard));
}

/// Which sessions `ear` recorded a `heard` of, in order.
fn heard(ear: &Ear, heard: Heard) -> Vec<&'static str> {
    ear.lock()
        .unwrap()
        .iter()
        .filter(|(_, kind)| *kind == heard)
        .map(|(id, _)| *id)
        .collect()
}

/// A fake daemon on its own socket, answering every connection until
/// dropped; its metadata file goes with it.
struct FakeDaemon {
    holding: Holding,
    thread: Option<thread::JoinHandle<()>>,
    socket: PathBuf,
    metadata: PathBuf,
}

/// Valid metadata for `id` created at `created`, of this package's version,
/// whose daemon socket is `socket`.
fn fake_metadata(package: &Package, id: &str, created: &str, socket: &Path) -> PathBuf {
    fake_metadata_of(package, (id, VERSION), created, socket)
}

/// [`fake_metadata`] of release `version`.
fn fake_metadata_of(
    package: &Package,
    (id, version): (&str, &str),
    created: &str,
    socket: &Path,
) -> PathBuf {
    let sessions = package.isolation.climon2_home().join("sessions");
    fs::create_dir_all(&sessions).unwrap();
    let path = sessions.join(format!("{id}.pty"));
    let metadata = serde_json::json!({
        "format_version": 1, "session_id": id, "socket_path": socket,
        "daemon_pid": std::process::id(), "daemon_start_time": 1,
        "daemon_linux_identity": {"boot_id": "00000000-0000-4000-8000-000000000000", "start_ticks": 1},
        "command": "fake", "args": [id], "cwd": package.isolation.home(), "depth": 1,
        "created_at": created, "climon2_version": version,
    });
    fs::write(&path, serde_json::to_vec(&metadata).unwrap()).unwrap();
    path
}

/// What a [`FakeDaemon`]'s threads share to end: whether it is dropped,
/// and the connections it holds as [`Answer::Held`], which its drop shuts
/// down so that each holding thread's blocked read ends.
#[derive(Clone, Default)]
struct Holding {
    stopped: std::sync::Arc<std::sync::atomic::AtomicBool>,
    held: std::sync::Arc<std::sync::Mutex<Vec<std::os::unix::net::UnixStream>>>,
}

impl Holding {
    fn stopped(&self) -> bool {
        self.stopped.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// Keeps a copy of `connection` to shut down on [`Holding::stop`];
    /// whether the fake is still running, so that the caller holds it.
    fn hold(&self, connection: &std::os::unix::net::UnixStream) -> bool {
        let mut held = self.held.lock().unwrap();
        if let Ok(copy) = connection.try_clone() {
            held.push(copy);
        }
        !self.stopped()
    }

    /// Marks the fake dropped and shuts down every connection held.
    fn stop(&self) {
        self.stopped
            .store(true, std::sync::atomic::Ordering::SeqCst);
        for connection in self.held.lock().unwrap().drain(..) {
            let _ = connection.shutdown(std::net::Shutdown::Both);
        }
    }
}

impl FakeDaemon {
    fn start(
        package: &Package,
        id: &'static str,
        created: &str,
        answer: Answer,
        ear: &Ear,
    ) -> Self {
        Self::of(package, (id, VERSION), created, answer, ear)
    }

    /// [`FakeDaemon::start`] for a session of release `version`.
    fn of(
        package: &Package,
        (id, version): (&'static str, &'static str),
        created: &str,
        answer: Answer,
        ear: &Ear,
    ) -> Self {
        let socket = package
            .isolation
            .home()
            .join(format!("{}.sock", &id[id.len() - 4..]));
        let metadata = fake_metadata_of(package, (id, version), created, &socket);
        let listener = std::os::unix::net::UnixListener::bind(&socket).unwrap();
        let holding = Holding::default();
        let stopping = holding.clone();
        let ear = ear.clone();
        let mut answer = answer;
        // The drop wakes the blocked accept with a connection of its own.
        let thread = thread::spawn(move || {
            for connection in listener.incoming() {
                if stopping.stopped() {
                    return;
                }
                let Ok(mut connection) = connection else {
                    continue;
                };
                hear(&ear, id, Heard::Connected);
                let ear = ear.clone();
                let answer = match answer {
                    Answer::Watched(_) => std::mem::replace(&mut answer, Answer::Silent),
                    _ => answer.clone(),
                };
                let holding = stopping.clone();
                thread::spawn(move || {
                    answer_once(&mut connection, (id, version), &answer, &ear, &holding);
                });
            }
        });
        Self {
            holding,
            thread: Some(thread),
            socket,
            metadata,
        }
    }
}

fn answer_once(
    connection: &mut std::os::unix::net::UnixStream,
    (id, version): (&'static str, &'static str),
    answer: &Answer,
    ear: &Ear,
    holding: &Holding,
) {
    use climon2_core::{protocol::read_frame, wire::Family};
    use std::io::Read;
    give_up::limit_reads(connection);
    let _ = read_frame(connection);
    match answer {
        Answer::Serve(acts) => {
            let families = [
                Family::MonitorV1,
                Family::TitleV1,
                Family::StatusV1,
                Family::FocusV1,
            ];
            if hello(connection, (id, version), families) {
                serve(connection, acts);
            }
        }
        Answer::Unfocused(acts) => {
            let families = [Family::MonitorV1, Family::TitleV1, Family::StatusV1];
            if hello(connection, (id, version), families) {
                serve(connection, acts);
            }
        }
        Answer::Bare(answered) => {
            let _ = hello(connection, (answered, version), []);
            let _ = connection.read_to_end(&mut Vec::new());
        }
        Answer::Turns(turns) => {
            let families = [Family::MonitorV1, Family::TitleV1, Family::StatusV1];
            if hello(connection, (id, version), families) {
                let acts = |kill: bool| {
                    if kill {
                        turns.kills.clone()
                    } else {
                        turns.next()
                    }
                };
                serve_heard(connection, acts, Some((ear, id)));
            }
        }
        Answer::Hello(answered) => {
            let _ = hello(connection, (answered, version), [Family::MonitorV1]);
            if connection.read(&mut [0; 1]).is_ok_and(|read| read > 0) {
                hear(ear, id, Heard::Client);
                hear(ear, id, Heard::HangingUp);
            }
        }
        Answer::Silent => {
            let _ = connection.read_to_end(&mut Vec::new());
            hear(ear, id, Heard::Closed);
        }
        Answer::Watched(gate) => {
            gate.pass();
            // Nothing to read shows the prober has neither hung up nor sent
            // more (a probe never does): it still waits for its hello.
            let _ = connection.set_nonblocking(true);
            let read = connection.read(&mut [0; 1]);
            if read.is_err_and(|error| error.kind() == std::io::ErrorKind::WouldBlock) {
                hear(ear, id, Heard::Requested);
            }
            let _ = connection.set_nonblocking(false);
            let _ = connection.read_to_end(&mut Vec::new());
            hear(ear, id, Heard::Closed);
        }
        Answer::Held(answered) => {
            let _ = hello(connection, (answered, version), [Family::MonitorV1]);
            if !holding.hold(connection) {
                return;
            }
            // Until the peer hangs up or the drop shuts the connection down;
            // a read that gives up only ends a hung test.
            loop {
                match connection.read(&mut [0; 256]) {
                    Ok(0) | Err(_) => return,
                    Ok(_) => {}
                }
            }
        }
    }
}

/// Answers the hello as session `id` of release `version`, advertising
/// `daemon-wire-v1` and `families`; whether the answer was written.
fn hello(
    connection: &mut std::os::unix::net::UnixStream,
    (id, version): (&str, &str),
    families: impl IntoIterator<Item = climon2_core::wire::Family>,
) -> bool {
    use climon2_core::{
        hello::{Lifecycle, SessionState, advertise_revision1},
        protocol::{HelloReply, write_frame},
        wire::{Advertisement, Annotations, FrameLimit, FrameLimits},
    };
    let reply = HelloReply {
        session_id: id.parse().unwrap(),
        climon2_version: version.parse().unwrap(),
        protocol: 1,
    };
    let limit = FrameLimit::new(1_048_576).unwrap();
    let limits = FrameLimits {
        max_request_frame_bytes: limit,
        max_server_frame_bytes: limit,
    };
    let state = SessionState::new(Lifecycle::Detached, 0, false).unwrap();
    let hello = advertise_revision1(
        &reply,
        state,
        &Advertisement::new(families, limits),
        &Annotations::default(),
    )
    .unwrap();
    write_frame(connection, &hello).is_ok()
}

/// Serves one client: reads its Open, performs `acts`, then answers its
/// Leave and hangs up.
fn serve(connection: &mut std::os::unix::net::UnixStream, acts: &[Act]) {
    serve_heard(connection, |_| acts.to_vec(), None);
}

/// [`serve`] with the acts `acts` gives once the Open, or a Kill on its own
/// connection, is read, recording in `heard`, if given, the Open or the
/// Kill and every later request.
fn serve_heard(
    connection: &mut std::os::unix::net::UnixStream,
    acts: impl FnOnce(bool) -> Vec<Act>,
    heard: Option<(&Ear, &'static str)>,
) {
    use climon2_core::wire::{Frame, FrameLimit, read_frame, write_frame};
    let limit = FrameLimit::new(1_048_576).unwrap();
    let Ok(Some(open)) = read_frame(connection, limit) else {
        return;
    };
    let kill = open.code() == KILL;
    if let Some((ear, id)) = heard {
        hear(ear, id, [Heard::Served, Heard::Kill][usize::from(kill)]);
    }
    let acts = acts(kill);
    let mut leave_after = None;
    // The client stays until it leaves or the monitor exits.
    let _ = connection.set_read_timeout(None);
    let open: Value = serde_json::from_slice(open.body()).unwrap();
    let request = open["request_id"].to_string();
    let send = |connection: &mut std::os::unix::net::UnixStream, code: u8, body: &Value| {
        let body = body.to_string().replace("\"$open\"", &request);
        write_frame(connection, &Frame::new(code, body.into_bytes()), limit).is_ok()
    };
    for act in &acts {
        let sent = match act {
            Act::Send(code, body) => send(connection, *code, body),
            Act::Raw(code, body) => {
                write_frame(connection, &Frame::new(*code, body.clone()), limit).is_ok()
            }
            Act::Await(path) | Act::Hold(path) => {
                // A hold outlasts the test's own waits, which give up first.
                let exists = || path.exists().then_some(());
                if matches!(act, Act::Hold(_)) {
                    climon2_test_term::give_up::poll_for_run(exists);
                } else {
                    climon2_test_term::give_up::poll_for(exists);
                }
                true
            }
            Act::HoldLeave(path) => {
                leave_after = Some(path);
                true
            }
            Act::Close => {
                let _ = connection.shutdown(std::net::Shutdown::Both);
                if let Some((ear, id)) = heard {
                    hear(ear, id, Heard::HungUp);
                }
                false
            }
            Act::Unanswered => {
                while let Ok(Some(frame)) = read_frame(connection, limit) {
                    if let Some((ear, id)) = heard {
                        hear(ear, id, Heard::Request(frame.code()));
                    }
                }
                false
            }
        };
        if !sent {
            return;
        }
    }
    while let Ok(Some(frame)) = read_frame(connection, limit) {
        if let Some((ear, id)) = heard {
            hear(ear, id, Heard::Request(frame.code()));
        }
        if frame.code() == LEAVE {
            if let Some(path) = leave_after {
                await_file(path);
            }
            let leave: Value = serde_json::from_slice(frame.body()).unwrap();
            let left = json!({
                "request_id": leave["request_id"], "outcome": "ok",
                "result": {"kind": "left", "attachment_detached": false}, "error": null,
            });
            send(connection, RESPONSE, &left);
            return;
        }
    }
}

/// Waits until `path` exists, or until the wait is given up: a caller then
/// goes on without it.
fn await_file(path: &Path) {
    let _ = give_up::poll_for(|| path.exists().then_some(()));
}

/// Daemon wire revision 1 frame types, from the daemon wire reference.
const ACQUIRE: u8 = 0x33;
const LEAVE: u8 = 0x37;
const KILL: u8 = 0x38;
const RESPONSE: u8 = 0x40;
const INITIAL_METADATA: u8 = 0x41;
const STATUS_CHANGED: u8 = 0x43;
const COMMAND_FINAL: u8 = 0x4c;

impl Drop for FakeDaemon {
    fn drop(&mut self) {
        self.holding.stop();
        let _ = std::os::unix::net::UnixStream::connect(&self.socket);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        let _ = fs::remove_file(&self.socket);
        let _ = fs::remove_file(&self.metadata);
    }
}

/// Writes `config.toml` with these `monitor.limits` values, and the
/// [`PATIENT`] deadlines that `limits` does not set.
fn limits_config(package: &Package, mut limits: serde_json::Value) {
    let deadlines = limits
        .as_object_mut()
        .unwrap()
        .entry("deadlines")
        .or_insert_with(|| json!({}))
        .as_object_mut()
        .unwrap();
    for (name, milliseconds) in PATIENT {
        deadlines.entry(name).or_insert(json!(milliseconds));
    }
    fs::write(
        config_file(package),
        toml_text(&json!({"monitor": {"limits": limits}, "tui": FLUSH.clone()})),
    )
    .unwrap();
}

/// Toasts flush with the bottom-right corner of the session's area, as
/// these tests were written for before toasts kept a margin (#859): TST-01
/// is proven with the default margin in `tests/toasts.rs`. And no tip
/// (`support::NO_TIPS`).
static FLUSH: std::sync::LazyLock<serde_json::Value> = std::sync::LazyLock::new(
    || json!({"show_tips": false, "toast": {"margin": {"rows": 0, "columns": 0}}}),
);

/// DSC-04 (Monitor, Fault): malformed and oversized metadata add no row and
/// stay; a mismatched hello and a silent daemon show Unavailable rows, the
/// silent one only after the frozen hello deadline, and get no client. An
/// inaccessible sessions directory shows incomplete discovery while every
/// row and the live session's client stay, and a live session's metadata
/// disappearing never removes its row or tears its client down. A session
/// proven gone (its socket missing, its daemon identity not running) that no
/// client ever reached adds no row and gets no client (stale rows, owner
/// decision on #106). No metadata is ever deleted. With the live session
/// connected without `status-v1`, no row is eligible, so nothing is
/// selected (DSC-01 confirmed exclusion, #266) and the body stays in view.
#[test]
fn uncertain_discovery_is_explicit_and_never_deletes_metadata_or_clients() {
    let package = Package::new();
    without_first_run_toast(&package);
    limits_config(
        &package,
        serde_json::json!({"discovery": {"metadata_file_bytes": 4096}}),
    );
    let ear = Ear::default();
    let live = FakeDaemon::start(
        &package,
        fake_id(0xf5),
        "2026-01-02T00:00:00.000Z",
        serving(vec![
            opened_with(false),
            initial_metadata("Live", None, None),
        ]),
        &ear,
    );
    let sessions = package.isolation.climon2_home().join("sessions");
    let malformed = sessions.join("not-a-session.pty");
    fs::write(&malformed, b"{}").unwrap();
    let oversized_id = "0d5c0000-0000-4000-8000-0000000000f1";
    let oversized = fake_metadata(
        &package,
        oversized_id,
        "2026-01-01T00:00:00.000Z",
        Path::new("/tmp/none"),
    );
    let mut padded = fs::read(&oversized).unwrap();
    padded.resize(4097, b' ');
    fs::write(&oversized, &padded).unwrap();
    let stale_id = "0d5c0000-0000-4000-8000-0000000000f4";
    let stale = fake_metadata(
        &package,
        stale_id,
        "2026-01-01T00:00:00.000Z",
        &package.isolation.home().join("gone.sock"),
    );
    let mismatched = FakeDaemon::start(
        &package,
        "0d5c0000-0000-4000-8000-0000000000f2",
        "2026-01-01T00:00:00.000Z",
        Answer::Hello("0d5c0000-0000-4000-8000-0000000000ff"),
        &ear,
    );
    let silent = FakeDaemon::start(
        &package,
        "0d5c0000-0000-4000-8000-0000000000f3",
        "2025-01-01T00:00:00.000Z",
        Answer::Silent,
        &ear,
    );
    let mut terminal = outer(&package, "c2 monitor");
    terminal.wait_for_text("No session selected.").unwrap();
    terminal.send("\x07").unwrap();
    shows_row(&mut terminal, "║Unavailable Live");
    shows_row(
        &mut terminal,
        "║Unavailable fake 0d5c0000-0000-4000-8000-0000000000f2",
    );
    shows_row(
        &mut terminal,
        "║Unavailable fake 0d5c0000-0000-4000-8000-0000000000f3",
    );
    assert!(
        !terminal.screen().contains("0000000000f1"),
        "{}",
        terminal.screen()
    );

    terminal.send(ESCAPE).unwrap();
    terminal.wait_for_text("No session selected.").unwrap();
    let parked = package.isolation.home().join("parked.pty");
    fs::rename(&live.metadata, &parked).unwrap();
    fs::set_permissions(&sessions, fs::Permissions::from_mode(0o000)).unwrap();
    shows_row(
        &mut terminal,
        "Discovery incomplete: cannot list sessions: Permission denied (os error 13)",
    );
    terminal.send("\x07").unwrap();
    shows_row(&mut terminal, "║Unavailable Live");
    terminal.send(ESCAPE).unwrap();
    fs::set_permissions(&sessions, fs::Permissions::from_mode(0o700)).unwrap();
    terminal
        .wait_for_screen(|screen| !screen.contains("Discovery incomplete"))
        .unwrap();
    terminal.send("\x07").unwrap();
    // The live session's client was never torn down: its row is still
    // connected, never Disconnected.
    shows_row(&mut terminal, "║Unavailable Live");
    // A complete pass has reported every batch, the stale session's included.
    assert!(
        !terminal.screen().contains("0000000000f4"),
        "{}",
        terminal.screen()
    );
    assert_eq!(library_logs(&package, stale_id), Vec::<PathBuf>::new());
    fs::rename(&parked, &live.metadata).unwrap();
    assert_eq!(heard(&ear, Heard::Client), [""; 0]);
    for file in [
        &malformed,
        &oversized,
        &stale,
        &mismatched.metadata,
        &silent.metadata,
    ] {
        assert!(file.exists(), "{}", file.display());
    }
    terminal.send("\x1dx").unwrap();
    assert_released(&package, &mut terminal, 0);
    drop((live, mismatched, silent));
    fs::remove_file(&malformed).unwrap();
    fs::remove_file(&oversized).unwrap();
    fs::remove_file(&stale).unwrap();
    package.assert_clean();
}

/// DSC-01 (Monitor, start-order case): with `scheduling.starts` at 1, clients
/// start one at a time, newest created first, with ascending full session ID
/// breaking ties; each start waits for the one before it to open or fail.
/// The fake daemons are the oracle: each records a client (a peer that sends
/// Open after the hello, which a probe never does) before hanging up on it.
/// Each failed client's passive retry (#116) waits a minute, beyond the
/// test, so the oracle hears the four first starts and nothing after them
/// however slowly the test reads it.
#[test]
fn clients_start_one_at_a_time_newest_first_with_ascending_id_ties() {
    let package = Package::new();
    without_first_run_toast(&package);
    limits_config(
        &package,
        serde_json::json!({
            "scheduling": {"starts": 1},
            "retry": {"initial_ms": 60_000, "cap_ms": 60_000},
        }),
    );
    let ids = [
        (
            "0d5c0000-0000-4000-8000-0000000000a2",
            "2026-01-01T00:00:02.000Z",
        ),
        (
            "0d5c0000-0000-4000-8000-0000000000b0",
            "2026-01-01T00:00:01.000Z",
        ),
        (
            "0d5c0000-0000-4000-8000-0000000000a3",
            "2026-01-01T00:00:03.000Z",
        ),
        (
            "0d5c0000-0000-4000-8000-0000000000a1",
            "2026-01-01T00:00:02.000Z",
        ),
    ];
    let ear = Ear::default();
    let fakes: Vec<_> = ids
        .iter()
        .map(|&(id, created)| FakeDaemon::start(&package, id, created, Answer::Hello(id), &ear))
        .collect();
    let mut terminal = outer(&package, "c2 monitor");
    terminal.wait_for_text("No session selected.").unwrap();
    terminal.send("\x07").unwrap();
    for (id, _) in ids {
        shows_row(&mut terminal, &format!("║Unavailable fake {id}"));
    }
    let order = [ids[2].0, ids[3].0, ids[0].0, ids[1].0];
    let events: Vec<_> = ear
        .lock()
        .unwrap()
        .iter()
        .filter(|(_, heard)| matches!(heard, Heard::Client | Heard::HangingUp))
        .copied()
        .collect();
    let expected: Vec<_> = order
        .iter()
        .flat_map(|id| [(*id, Heard::Client), (*id, Heard::HangingUp)])
        .collect();
    assert_eq!(events, expected);
    terminal.send("\x1dx").unwrap();
    assert_released(&package, &mut terminal, 0);
    drop(fakes);
    package.assert_clean();
}

/// DSC-03 (Monitor, cadence cases): discovery starts at once, and each later
/// pass starts a second after the previous one finished, never overlapping
/// it, even when the large drawer is opened during a pass. With
/// `scheduling.probes` at 1, each pass probes three silent daemons one at a
/// time, each for the frozen two-second hello deadline, so the first pass
/// lasts about six seconds: the large drawer is requested in it under any
/// load that lets the test act within that time. That the request came
/// during the first pass is proven, not assumed: a daemon's first probe,
/// still waiting for its hello when the test opens the daemons' gate after
/// sending the request, records it. Each daemon's nth probe belongs to the
/// nth pass. A pass starts when its first probe connects and ends when its
/// last probe hangs up; an overlap would start the next pass before that
/// end.
///
/// With test hooks the cadence runs on discovery's clock, standing still
/// (#1702), so no real time is measured: the first pass starts before the
/// clock has moved at all. After each pass the monitor logs that its second
/// had not gone at the reading the pass ended at, and again a millisecond
/// short of the second, and no pass starts meanwhile, however long that
/// takes; the next starts once the test moves the clock the whole second.
/// A zero cadence, or one counted from the pass's start or from the first
/// pass's end, starts a pass early. A release archive has no such clock:
/// there the test checks the order of the passes only.
#[test]
fn discovery_passes_start_a_second_after_the_previous_one_ends_without_overlap() {
    let package = Package::new();
    without_first_run_toast(&package);
    limits_config(&package, serde_json::json!({"scheduling": {"probes": 1}}));
    let ear = Ear::default();
    let gate = std::sync::Arc::new(Gate::default());
    let ids = [
        "0d5c0000-0000-4000-8000-0000000000c1",
        "0d5c0000-0000-4000-8000-0000000000c2",
        "0d5c0000-0000-4000-8000-0000000000c3",
    ];
    let silent: Vec<_> = ids
        .iter()
        .map(|id| {
            let answer = Answer::Watched(gate.clone());
            FakeDaemon::start(&package, id, "2026-01-01T00:00:00.000Z", answer, &ear)
        })
        .collect();
    let file = package.isolation.home().join("discovery-clock");
    let clock = (!archive()).then(|| StillClock::stopped(file.clone()));
    let hook = format!("CLIMON2_MONITOR_DISCOVERY_CLOCK={}", quote(&file));
    let mut terminal = outer(&package, &format!("{hook} c2 monitor"));
    // The first pass has started: request the large drawer during it.
    until_connected(&ear, 1);
    terminal.send("\x07").unwrap();
    gate.open();
    shows_row(&mut terminal, "║Unavailable fake");
    if let Some(clock) = &clock {
        for pass in 0..2 {
            held_a_second(&package, &ear, clock, pass, ids.len());
        }
    }
    // The third pass has started.
    until_connected(&ear, 2 * ids.len() + 1);
    terminal.send("\x1dx").unwrap();
    assert_released(&package, &mut terminal, 0);
    drop(silent);
    let ear = ear.lock().unwrap().clone();
    assert!(
        ear.iter().any(|(_, heard)| *heard == Heard::Requested),
        "the large drawer was not requested during the first pass: {ear:?}"
    );
    // Where in the record each daemon's nth record of a kind is, if it is.
    let nth = |kind: Heard, n: usize| {
        ids.map(|id| {
            let of = ear.iter().enumerate();
            let mut of = of.filter(|(_, heard)| **heard == (id, kind));
            of.nth(n).map(|(at, _)| at)
        })
    };
    for pass in 0..2 {
        // Every probe of this pass hung up before the next pass's first
        // connected.
        let ended = nth(Heard::Closed, pass).map(|at| at.unwrap_or_else(|| panic!("{ear:?}")));
        let ended = ended.into_iter().max().unwrap();
        let began = nth(Heard::Connected, pass + 1).into_iter().flatten().min();
        assert!(
            began.is_some_and(|began| began > ended),
            "pass {pass} to the next: {ended} {began:?}: {ear:?}"
        );
    }
    package.assert_clean();
}

/// Waits until the fake daemons in `ear` heard `count` connections.
fn until_connected(ear: &Ear, count: usize) {
    let reached = give_up::poll_for(|| (heard(ear, Heard::Connected).len() >= count).then_some(()));
    assert!(reached.is_some(), "{:?}", ear.lock().unwrap());
}

/// What the monitor logs once it found discovery's second after a pass not
/// yet gone at a reading `at` milliseconds past the origin of discovery's
/// clock, standing still.
fn cadence_kept(at: u64) -> String {
    format!("test hook: discovery cadence kept at {at} ms on a clock standing still")
}

/// With discovery's `clock` standing still where the test left it, the
/// `pass`th pass's second, counting from 0: waits until each of its
/// `probes` probes hung up and the monitor found the second not gone at the
/// reading the pass ended at, a second for each earlier pass; moves the
/// clock a millisecond short of the second and checks that the monitor
/// looked again and no pass started; then moves it the whole second and
/// waits until the next pass starts.
fn held_a_second(package: &Package, ear: &Ear, clock: &StillClock, pass: u64, probes: usize) {
    let ended = 1000 * pass;
    let probed = probes * (pass as usize + 1);
    // Each look finds no pass started beyond this one.
    let kept = |at| {
        let connected = heard(ear, Heard::Connected).len();
        assert!(
            connected <= probed,
            "a pass started early: {:?}",
            ear.lock().unwrap()
        );
        monitor_log(package).contains(&cadence_kept(at))
    };
    give_up::wait_for("the pass's end and the second's first look", || {
        (heard(ear, Heard::Closed).len() >= probed && kept(ended)).then_some(())
    });
    clock.set(ended + 999);
    give_up::wait_for("a look a millisecond short", || {
        kept(ended + 999).then_some(())
    });
    let connected = heard(ear, Heard::Connected).len();
    assert_eq!(
        connected,
        probed,
        "a pass started early: {:?}",
        ear.lock().unwrap()
    );
    clock.set(ended + 1000);
    until_connected(ear, probed + 1);
}

/// [`titled_hold`], reporting a root OSC 7501 `clear` after the title: the
/// session stays Idle, never needing attention, on any clock.
fn quiet_hold(title: &str) -> String {
    titled_hold(title).replacen("; until", &format!("; {}; until", report("clear")), 1)
}

/// Bash that sets its session's title to `title`, then holds as
/// [`kept`]'s scripts do.
fn titled_hold(title: &str) -> String {
    format!("printf '\\033]2;{title}\\007'; until [ -e \"$HOME/finish\" ]; do sleep 0.05; done")
}

/// The listed session whose arguments contain `text`.
fn listed(package: &Package, text: &str) -> Value {
    package
        .list()
        .into_iter()
        .find(|session| session["args"].to_string().contains(text))
        .unwrap_or_else(|| panic!("no session runs {text:?}"))
}

/// Own-session scenario (confirmed 2026-11-08; owner decision on #110,
/// 2026-11-14: hidden), DSC-06 (Monitor), HDL-01 (Monitor rows) and CTL-01
/// (Monitor): a monitor running inside a session never lists that session
/// and starts no client for it, while a nested kept session and a
/// session controlled elsewhere appear with their titles, wide text
/// included, in the home they share; labels keep the large drawer's edge
/// and divider whole however wide or long (TRM-06 label cases, DRW-02
/// cell-safe clipping). A session created once the monitor runs appears in a later
/// pass, so every earlier pass, which found the monitor's own session too,
/// has been shown. Passive clients leave the controller in control.
#[test]
fn the_own_session_is_hidden_while_nested_and_controlled_sessions_appear() {
    let package = Package::new();
    without_first_run_toast(&package);
    let mut elsewhere = package.command("c2");
    // A release archive's daemon has no clock hook.
    let at = clock(&package, None);
    if !archive() {
        elsewhere.env("CLIMON2_DAEMON_CLOCK", at);
    }
    elsewhere.args(["exec", "/bin/bash", "-c", &quiet_hold("Elsewhere")]);
    let mut elsewhere = Terminal::spawn(elsewhere, ROWS, COLS).unwrap();
    // The controlled session's metadata, not a listing that could race its
    // creation.
    let sessions = package.isolation.climon2_home().join("sessions");
    let reached = climon2_test_term::give_up::poll_for(|| {
        (!(fs::read_dir(&sessions).map_or(true, |mut entries| entries.next().is_none())))
            .then_some(())
    });
    assert!(reached.is_some(), "the controlled session never started");
    // The session that starts the nested one prints its ID, then reports
    // `clear`, so it stays Idle on any clock. Left to a release archive's
    // heuristic it would ask for attention or not by chance: the monitor
    // may take it, and so resize it, just as it prints the ID (#1231).
    let nested = format!(
        "c2 exec --detached /bin/bash -c {}; {}",
        quote(Path::new(&working(&titled_hold("Nested 日本")))),
        report("clear")
    );
    kept(&package, &nested, "finish");
    let mut terminal = outer(&package, "c2 exec /bin/bash -c 'c2 monitor'");
    // Initial selection takes one of the kept pair: never the
    // monitor's own session, nor the session controlled elsewhere, which
    // stays Idle with the oldest change time below them on any clock.
    // Which of the pair depends on the machine (#996): the nested one,
    // Running, sorts first, but if collection ends before it has started,
    // the one that started it is taken. That one's label, the command, is
    // wider than the bar alone, so the bar cuts it with `…` and drops every
    // slot after it (CHR-15); its control shows in the listing instead.
    let outer_kept = "c2 exec --detached";
    let took_outer = std::cell::Cell::new(false);
    whole_frame_shows(&terminal, "an initial selection", |screen| {
        screen.lines().next().is_some_and(|top| {
            let outer = top.starts_with(&format!("/bin/bash -c {outer_kept} "))
                && top.trim_end().ends_with('…');
            took_outer.set(outer);
            outer
                || (top.starts_with("Nested 日 本 ")
                    && top.contains(&format!("   {CONTROLLING:<15}   ")))
        })
    });
    if took_outer.get() {
        listed_as(
            &package,
            outer_kept,
            &serde_json::json!({"lifecycle": "attached", "attachments": 1, "controlled": true}),
        );
    }
    terminal.send("\x07").unwrap();
    // The host's screen text follows each wide character with its covered cell.
    for (status, title) in [
        (RUNNING, "Nested 日 本 "),
        ("Idle", "Elsewhere"),
        ("Idle", "/bin/bash -c c2 exec --detached"),
    ] {
        shows_row(&mut terminal, &row(status, title));
    }
    kept(&package, &working(&titled_hold("Later")), "finish");
    shows_row(&mut terminal, &row(RUNNING, "Later"));
    // Every pass so far is shown: four rows, and none is the monitor's own.
    // Wide labels, and the long one clipped to its column, keep the drawer's
    // edge whole once the frame is painted: a row that broke it would end
    // the drawer, and one snapshot may land mid-paint.
    terminal
        .wait_for_screen(|screen| {
            support::drawer::large(screen)
                .is_some_and(|large| large.rows.len() == 4 && large.strip.is_none())
        })
        .unwrap_or_else(|_| panic!("a drawer row stays broken:\n{}", terminal.screen()));
    assert!(
        !terminal.screen().contains("c2 monitor"),
        "{}",
        terminal.screen()
    );

    let own = listed(&package, "c2 monitor");
    let own = own["session_id"].as_str().unwrap();
    // The own session's client executable logs its own library use there
    // (#101), but the monitor's process must have started no client for it.
    let monitor = format!("-{}.log", monitor_process(&package).0);
    let logs = library_logs(&package, own);
    assert!(
        logs.iter()
            .all(|log| !log.to_string_lossy().ends_with(&monitor)),
        "{logs:?}"
    );
    // The session that started the nested one names it in its arguments too.
    let inner = package
        .list()
        .into_iter()
        .find(|session| {
            let args = session["args"].to_string();
            args.contains("Nested") && !args.contains("--detached")
        })
        .unwrap();
    assert_eq!(inner["depth"], 2);
    assert_eq!(
        listed(&package, "Elsewhere")["state"],
        serde_json::json!({"lifecycle": "attached", "attachments": 1, "controlled": true})
    );
    terminal.send("\x1dx").unwrap();
    support::assert_released(&package, &mut terminal, 0);
    finish_sessions(&package, "finish");
    assert_eq!(elsewhere.wait_exit().unwrap(), 0);
    package.assert_clean();
}

/// Rows of the large sessions drawer, each its status and title.
type Rows<'a> = &'a [(&'a str, &'a str)];

/// The host row of the large drawer's first list line, with chrome off on
/// the default host: below the status bar, the heading, the search and the
/// rule under it.
const FIRST: usize = 4;

/// The host rows of the open large drawer's rows whose cells are
/// reversed: the highlighted one, as every status label's cells take its
/// state's style alone (#848).
fn highlighted_rows(terminal: &Terminal) -> Vec<usize> {
    let large = support::drawer::open(terminal);
    large.map_or_else(Vec::new, |large| {
        support::drawer::highlighted(terminal, &large)
    })
}

/// Waits until a whole frame shows the large sessions drawer searching
/// `search`, listing exactly `rows` in order, each its status and title
/// (each run of spaces counting as one), with exactly the host rows
/// `highlighted` reversed and the last line saying `strip`.
fn drawer_shows(
    terminal: &Terminal,
    (search, strip): (&str, Option<&str>),
    rows: Rows,
    highlighted: &[usize],
) {
    let wanted: Vec<String> = rows
        .iter()
        .map(|(status, title)| squeezed(&format!("{status} {title}")).trim_end().to_owned())
        .collect();
    let what = format!("{search:?} {wanted:?} {highlighted:?} {strip:?}");
    whole_frame_shows(terminal, &what, |screen| {
        let Some(large) = support::drawer::large(screen) else {
            return false;
        };
        let texts = drawer_rows(screen);
        let lit = support::drawer::highlighted(terminal, &large);
        large.search == search.trim_end()
            && rows_as(&texts, &wanted)
            && lit == highlighted
            && large.strip.as_deref() == strip
    });
}

/// A left click at the host cell `row`, `column`: a press and its release.
fn click(terminal: &mut Terminal, row: usize, column: usize) {
    terminal
        .mouse(Mouse::Press(MouseButton::Left), row, column)
        .unwrap();
    terminal
        .mouse(Mouse::Release(MouseButton::Left), row, column)
        .unwrap();
}

/// DRW-01 and DRW-03 (Monitor, basic cases; #858): Ctrl+G opens the large
/// sessions drawer over the hidden one with the title column and the
/// selected row highlighted, reversed; Up and Down move the highlight
/// without wrapping, Ctrl+G while it is open changes nothing, and Escape
/// closes it, back to the selected session. Every step is followed by a
/// key with a known effect, so a step that wrapped or reopened the drawer
/// ends on another row. After an empty start, initial selection acquires
/// and resizes C3, the first to appear (#266); the drawer, opened from
/// hidden, covers C3 at its full width without resizing it (owner decision
/// of 2026-12-12 on #858), and never resizes or acquires the others: they
/// keep their size and stay detached. Each reports `working`,
/// so the rows list newest first, A1, B2, C3, on any clock.
#[test]
fn drw_01_the_large_drawer_lists_rows_and_covers_the_session_without_resizing() {
    let package = Package::new();
    without_first_run_toast(&package);
    let sized = |name: &str| {
        format!(
            "stty size > \"$HOME/{name}.size\"; trap 'stty size >> \"$HOME/{name}.winch\"' WINCH; printf '\\033]2;{name}\\007'"
        )
    };
    let mut terminal = outer(&package, "c2 monitor");
    opened(&mut terminal);
    kept(&package, &working(&sized("C3")), "finish");
    let body = centred_below(&controlled("C3", RUNNING), ROWS, COLS, &[]);
    shows(&mut terminal, &body);
    for name in ["B2", "A1"] {
        kept(&package, &working(&sized(name)), "finish");
    }
    terminal.send("\x07").unwrap();
    let rows = [(RUNNING, "A1"), (RUNNING, "B2"), (RUNNING, "C3")];
    // Rows reorder as their statuses arrive, and the highlight keeps the row
    // that was first when the drawer opened: reopen it on the settled list.
    drawer_shows(&terminal, ("", None), &rows, &[FIRST + 2]);
    terminal.send(ESCAPE).unwrap();
    shows(&mut terminal, &body);
    terminal.send("\x07").unwrap();
    // It opens on the selected session, C3, the last row (#113).
    drawer_shows(&terminal, ("", None), &rows, &[FIRST + 2]);
    // Each step's keys end on a row that differs from where the step
    // started, and that no wrapping, dropped or reopening step could reach:
    // Down at the bottom then Up; Up; Ctrl+G while open, which must not
    // reopen on C3, then Down; Down past the bottom; Up past the top then
    // Down.
    for (keys, expected) in [
        (&b"\x1b[B\x1b[A"[..], 1),
        (b"\x1b[A", 0),
        (b"\x07\x1b[B", 1),
        (b"\x1b[B\x1b[B", 2),
        (b"\x1b[A\x1b[A\x1b[A\x1b[B", 1),
    ] {
        terminal.send(keys).unwrap();
        drawer_shows(&terminal, ("", None), &rows, &[FIRST + expected]);
    }
    terminal.send(ESCAPE).unwrap();
    shows(&mut terminal, &body);
    for name in ["A1", "B2"] {
        assert_eq!(listed(&package, name)["state"]["lifecycle"], "detached");
    }
    assert_eq!(listed(&package, "C3")["state"]["lifecycle"], "attached");
    let home = package.isolation.home();
    // C3 was sized to the host, and only to the host.
    let winched = home.join("C3.winch");
    let reached = climon2_test_term::give_up::poll_for(|| winched.exists().then_some(()));
    assert!(reached.is_some(), "C3 was never resized");
    terminal.send("\x1dx").unwrap();
    // Its many frames can outgrow the oracle's recent bytes under load, so
    // only the title itself is checked.
    support::assert_released(&package, &mut terminal, 0);
    assert_eq!(terminal.title().as_deref(), Some(TITLE));
    finish_sessions(&package, "finish");
    let winches = fs::read_to_string(&winched).unwrap();
    assert!(winches.lines().all(|size| size == "29 120"), "{winches:?}");
    for name in ["A1", "B2", "C3"] {
        assert_eq!(
            fs::read_to_string(home.join(format!("{name}.size")))
                .unwrap()
                .trim(),
            "24 80"
        );
        let resized = home.join(format!("{name}.winch")).exists();
        assert_eq!(resized, name == "C3", "{name}");
    }
    package.assert_clean();
}

/// DRW-06 (Contract and Monitor: the matcher, editing and paste; #858): the
/// large drawer opens with an empty search on the selected session, the
/// search's cursor at its start. Typed text filters the rows by
/// `SkimMatcherV2` ordered-subsequence matching over the displayed status,
/// a space and the title, ignoring case beyond ASCII: a short query keeps
/// every row containing it, a subsequence, a spaced query, one crossing
/// from status into title, a Unicode one and wide text each keep exactly
/// their rows, always in row order, never by score (Build Replica, the
/// newer, stays above Build, the closer match), and a query nothing matches
/// empties the list. Each edit keeps a highlight that still matches,
/// otherwise highlights the first match. Left, Home and End move the
/// search's cursor and typing inserts there. A bracketed paste is one line
/// of search text: its CRLF a space, its prefix byte discarded and its x
/// inserted, so neither its prefix+x nor its CR acts. Enter then selects
/// the highlighted row.
#[test]
fn drw_06_the_search_filters_by_status_and_title_in_row_order() {
    let package = Package::new();
    without_first_run_toast(&package);
    for title in ["ÉTÉ 日本", "fox bar", "Build", "Build Replica"] {
        kept(&package, &working(&titled_hold(title)), "finish");
    }
    let mut terminal = outer(&package, "c2 monitor");
    top_row_is(&mut terminal, &controlled("Build Replica", RUNNING));
    terminal.send("\x07").unwrap();
    // The host's screen text follows each wide character with its covered
    // cell.
    let (replica, build, fox, wide) = (
        (RUNNING, "Build Replica"),
        (RUNNING, "Build"),
        (RUNNING, "fox bar"),
        (RUNNING, "ÉTÉ 日 本 "),
    );
    let searched = |terminal: &Terminal, search: &str, rows: Rows, lit: &[usize]| {
        drawer_shows(terminal, (search, None), rows, lit);
    };
    searched(&terminal, "", &[replica, build, fox, wide], &[FIRST]);
    search_at(&terminal, 1);
    // Each step: keys typed, the search then shown, the rows it lists and
    // the search cursor's column.
    let steps: [(&str, &str, Rows, usize); 7] = [
        ("b", "b", &[replica, build, fox], 2),
        ("ld", "bld", &[replica, build], 4),
        ("\x7f\x7f\x7fo b", "o b", &[fox], 4),
        ("\x7f\x7f\x7fnBu", "nBu", &[replica, build], 4),
        ("\x7f\x7f\x7fété", "été", &[wide], 4),
        ("\x7f\x7f\x7f日本", "日 本 ", &[wide], 5),
        ("\x7f\x7fzzz", "zzz", &[], 4),
    ];
    for (typed, search, rows, column) in steps {
        terminal.send(typed).unwrap();
        let highlighted: &[usize] = if rows.is_empty() { &[] } else { &[FIRST] };
        searched(&terminal, search, rows, highlighted);
        search_at(&terminal, column);
    }
    terminal.send("\x7f\x7f\x7fbr\x1b[Da").unwrap();
    searched(&terminal, "bar", &[fox], &[FIRST]);
    search_at(&terminal, 3);
    terminal.send("\x1b[Ho \x1b[F").unwrap();
    searched(&terminal, "o bar", &[fox], &[FIRST]);
    search_at(&terminal, 6);
    terminal.send("\x7f".repeat(5)).unwrap();
    searched(&terminal, "", &[replica, build, fox, wide], &[FIRST + 2]);
    terminal.paste("f\x1dx\r\nb").unwrap();
    searched(&terminal, "fx b", &[fox], &[FIRST]);
    search_at(&terminal, 5);
    terminal.send("\r").unwrap();
    top_row_is(&mut terminal, &controlled("fox bar", RUNNING));
    drawer_closed(&terminal);
    terminal.send("\x1dx").unwrap();
    support::assert_released(&package, &mut terminal, 0);
    finish_sessions(&package, "finish");
    package.assert_clean();
}

/// The narrow host of
/// [`drw_04_navigation_clicks_and_the_wheel_on_narrow_and_large_hosts`],
/// rows by columns: the large drawer's list shows six of its eight rows.
const NARROW: (u16, u16) = (9, 40);

/// DRW-02 (Monitor: narrow and large hosts, scrolling, cell-safe clipping),
/// DRW-03 (Monitor: navigation and Tab) and DRW-04 (Monitor: clicks and the
/// wheel; #858): on a 40x9 host the large drawer fills the area under the
/// status bar (#1484) and its list shows five of eight rows; a long title and a wide one end in "…"
/// without splitting a character (owner decision on #112). Tab and
/// Shift+Tab change nothing; Down, PageDown, PageUp and Up move the
/// highlight a row or a page, never wrapping, scrolling to keep it in view.
/// Each wheel notch over the drawer, its search line included, moves the
/// highlight a row, never wrapping or switching, and scrolls only to keep
/// it in view (#1488); clicks on the heading, the search line or the
/// rule under it, or with the right button, do nothing. A left click on a
/// row selects and acquires it, closing the drawer; reopened, it highlights
/// that row. Resized to 200x60, the open drawer lists every row whole, the
/// wheel outside it does nothing (#1488), and a click there closes it,
/// switching nothing.
#[test]
fn drw_04_navigation_clicks_and_the_wheel_on_narrow_and_large_hosts() {
    let package = Package::new();
    without_first_run_toast(&package);
    let long = "S1 with a title far too long for this narrow host";
    let mut titles = vec![long.to_owned(), format!("S2 {}", "日".repeat(20))];
    titles.extend((3..=8).map(|index| format!("S{index}")));
    for title in &titles {
        kept(&package, &working(&titled_hold(title)), "finish");
    }
    let mut terminal = support::outer(
        &package,
        Path::new("/bin/bash"),
        &format!("printf '\\033]2;{TITLE}\\007'; printf 'BEFORE-MONITOR\\n'; c2 monitor"),
        NARROW.0,
        NARROW.1,
    );
    let controlled_here =
        serde_json::json!({"lifecycle": "attached", "attachments": 1, "controlled": true});
    // Initial selection takes S8, the newest, before the drawer opens.
    listed_as(&package, "]2;S8", &controlled_here);
    terminal.send("\x07").unwrap();
    let names: Vec<String> = (3..=8).rev().map(|index| format!("S{index}")).collect();
    let clipped_wide = format!("S2 {}…", "日 ".repeat(12));
    let mut rows: Vec<(&str, &str)> = names.iter().map(|name| (RUNNING, name.as_str())).collect();
    rows.push((RUNNING, &clipped_wide));
    rows.push((RUNNING, "S1 with a title far too long…"));
    let window = |terminal: &Terminal, first: usize, lit: &[usize]| {
        drawer_shows(terminal, ("", None), &rows[first..first + 5], lit);
    };
    window(&terminal, 0, &[FIRST]);
    let steps: [(&[u8], usize, &[usize]); 7] = [
        (b"\t\x1b[Z", 0, &[FIRST]),
        (b"\x1b[B\x1b[B", 0, &[FIRST + 2]),
        (b"\x1b[6~", 3, &[FIRST + 4]),
        (b"\x1b[6~\x1b[B", 3, &[FIRST + 4]),
        (b"\x1b[5~", 2, &[FIRST]),
        (b"\x1b[A", 1, &[FIRST]),
        (b"\x1b[A\x1b[A", 0, &[FIRST]),
    ];
    for (keys, first, highlighted) in steps {
        terminal.send(keys).unwrap();
        window(&terminal, first, highlighted);
    }
    let turns = [
        (Mouse::WheelDown, 4, 5, 1, FIRST + 4),
        (Mouse::WheelUp, 4, 1, 1, FIRST + 3),
        (Mouse::WheelUp, 2, 5, 0, FIRST),
        (Mouse::WheelDown, 4, 9, 3, FIRST + 4),
        (Mouse::WheelUp, 4, 9, 0, FIRST),
    ];
    for (notch, row, notches, first, highlighted) in turns {
        for _ in 0..notches {
            terminal.mouse(notch, row, 5).unwrap();
        }
        window(&terminal, first, &[highlighted]);
    }
    listed_as(&package, "]2;S8", &controlled_here);
    for (row, column) in [(1, 5), (2, 5), (3, 5)] {
        click(&mut terminal, row, column);
    }
    terminal
        .mouse(Mouse::Press(MouseButton::Right), 5, 5)
        .unwrap();
    terminal
        .mouse(Mouse::Release(MouseButton::Right), 5, 5)
        .unwrap();
    // Down then Up lands back on S8 only if no click moved the highlight.
    terminal.send("\x1b[B\x1b[A").unwrap();
    window(&terminal, 0, &[FIRST]);
    click(&mut terminal, FIRST + 2, 5);
    listed_as(&package, "]2;S6", &controlled_here);
    drawer_closed(&terminal);
    terminal.send("\x07").unwrap();
    window(&terminal, 0, &[FIRST + 2]);
    terminal.send("\x1b[A").unwrap();
    window(&terminal, 0, &[FIRST + 1]);
    terminal.resize(60, 200).unwrap();
    let full_wide = format!("S2 {}", "日 ".repeat(20));
    let mut whole: Vec<(&str, &str)> = names.iter().map(|name| (RUNNING, name.as_str())).collect();
    whole.push((RUNNING, &full_wide));
    whole.push((RUNNING, long));
    drawer_shows(&terminal, ("", None), &whole, &[FIRST + 1]);
    // Only the second notch, over the drawer, moves the highlight.
    terminal.mouse(Mouse::WheelDown, 30, 10).unwrap();
    terminal.mouse(Mouse::WheelDown, 30, 100).unwrap();
    drawer_shows(&terminal, ("", None), &whole, &[FIRST + 2]);
    click(&mut terminal, 30, 10);
    drawer_closed(&terminal);
    listed_as(&package, "]2;S6", &controlled_here);
    terminal.send("\x1dx").unwrap();
    support::assert_released(&package, &mut terminal, 0);
    finish_sessions(&package, "finish");
    package.assert_clean();
}

/// DRW-06 (Monitor: asynchronous title and status updates) and DRW-07
/// (Monitor and Fault: reorder and takeover; #858): after an empty start
/// Beta is the initial selection and Alpha appears above it. A highlighted
/// row whose new title stops matching the search loses the highlight, and
/// matching again does not bring it back; Enter then selects nothing until
/// Down highlights the first match. Clearing the search keeps the highlight
/// on its row; when Beta's report moves it above Alpha and another client
/// takes Alpha over, Enter still selects and acquires exactly Alpha, and no
/// drawer key reached a session.
#[test]
fn drw_06_async_updates_clear_the_highlight_and_enter_pins_the_highlighted_session() {
    let package = Package::new();
    without_first_run_toast(&package);
    let mut terminal = outer(&package, "c2 monitor");
    opened(&mut terminal);
    kept(&package, &watched("Beta"), "finish");
    ready_at(&mut terminal, "Beta", RUNNING, "29 120");
    let alpha = kept(&package, &watched("Alpha"), "finish");
    terminal.send("\x07").unwrap();
    listed_with(&terminal, RUNNING, "Alpha");
    terminal.send("al").unwrap();
    let searched = |terminal: &Terminal, search: &str, rows: Rows, lit: &[usize]| {
        drawer_shows(terminal, (search, None), rows, lit);
    };
    let alpha_row = [(RUNNING, "Alpha")];
    searched(&terminal, "al", &alpha_row, &[FIRST]);
    retitle(&package, "Alpha", "Omega");
    searched(&terminal, "al", &[], &[]);
    retitle(&package, "Alpha", "Alpha");
    searched(&terminal, "al", &alpha_row, &[]);
    // Enter selects nothing: the drawer stays open over Beta, and the Down
    // after it highlights the first match.
    terminal.send("\r\x1b[B").unwrap();
    searched(&terminal, "al", &alpha_row, &[FIRST]);
    top_row_is(&mut terminal, &controlled("Beta", RUNNING));
    terminal.send("\x7f\x7f").unwrap();
    let both = [(RUNNING, "Alpha"), (RUNNING, "Beta")];
    searched(&terminal, "", &both, &[FIRST]);
    report_state(&package, "Beta", "idle");
    let moved = [("Needs attention", "Beta"), (RUNNING, "Alpha")];
    searched(&terminal, "", &moved, &[FIRST + 1]);
    let mut other = attach(&package, &alpha);
    terminal.send("\r").unwrap();
    ready_at(&mut terminal, "Alpha", RUNNING, "29 120");
    other.wait_for_text(VIEWED_ELSEWHERE).unwrap();
    terminal.send("z").unwrap();
    received_by(&package, "Alpha", b"z");
    terminal.send("\x1dx").unwrap();
    support::assert_released(&package, &mut terminal, 0);
    received_by(&package, "Beta", b"");
    detach(other);
    finish_sessions(&package, "finish");
    package.assert_clean();
}

/// DRW-07 (Monitor and Fault: loss; #858): after an empty start Beta is the
/// initial selection, and Alpha then Gamma appear above it. A session lost
/// while its row is highlighted (Gamma's daemon killed) turns Disconnected
/// and moves below the connected rows, and the highlight moves with it.
/// Enter there selects that session read-only, acquiring nothing (#116),
/// never Alpha, which the loss moved into the highlighted row's old place.
/// Reopened on Gamma, Up twice then highlights Alpha, and Enter acquires
/// exactly Alpha. No drawer key reached a session.
#[test]
fn drw_07_enter_pins_the_highlighted_session_while_it_is_lost() {
    let package = Package::new();
    without_first_run_toast(&package);
    // Gamma's passive retries fail before discovery proves it gone.
    limits_config(
        &package,
        json!({"retry": {"initial_ms": 50, "cap_ms": 50, "jitter_percent": 0}}),
    );
    let mut terminal = outer(&package, "c2 monitor");
    opened(&mut terminal);
    kept(&package, &watched("Beta"), "finish");
    ready_at(&mut terminal, "Beta", RUNNING, "29 120");
    kept(&package, &watched("Alpha"), "finish");
    let gamma = kept(&package, &watched("Gamma"), "finish");
    terminal.send("\x07").unwrap();
    for label in ["Alpha", "Gamma"] {
        listed_with(&terminal, RUNNING, label);
    }
    let listing = |terminal: &Terminal, rows: Rows, lit: &[usize]| {
        drawer_shows(terminal, ("", None), rows, lit);
    };
    let connected = [(RUNNING, "Gamma"), (RUNNING, "Alpha"), (RUNNING, "Beta")];
    listing(&terminal, &connected, &[FIRST + 2]);
    terminal.send("\x1b[A\x1b[A").unwrap();
    listing(&terminal, &connected, &[FIRST]);
    kill(Pid::from_raw(daemon_of(&package, &gamma)), Signal::SIGKILL).unwrap();
    let lost = [
        (RUNNING, "Alpha"),
        (RUNNING, "Beta"),
        ("Disconnected", "Gamma"),
    ];
    listing(&terminal, &lost, &[FIRST + 2]);
    terminal.send("\r").unwrap();
    drawer_closed(&terminal);
    whole_frame_shows(&terminal, "Gamma read-only", |screen| {
        screen.lines().next().is_some_and(|top| {
            top.starts_with("Gamma")
                && top.contains(&format!("   {:<15}   Direct  ", ""))
                && top.ends_with(SESSIONS_HINT)
        })
    });
    terminal.send("\x07").unwrap();
    listing(&terminal, &lost, &[FIRST + 2]);
    terminal.send("\x1b[A\x1b[A\r").unwrap();
    ready_at(&mut terminal, "Alpha", RUNNING, "29 120");
    terminal.send("z").unwrap();
    received_by(&package, "Alpha", b"z");
    terminal.send("\x1dx").unwrap();
    support::assert_released(&package, &mut terminal, 0);
    received_by(&package, "Beta", b"");
    // Listing removes the lost session's stale metadata.
    let detached =
        serde_json::json!({"lifecycle": "detached", "attachments": 0, "controlled": false});
    listed_as(&package, "Alpha", &detached);
    finish_sessions(&package, "finish");
    package.assert_clean();
}

/// DRW-03 (Monitor: Escape and a prefix that consumes it) and DRW-04
/// (Monitor: a click outside; #858): after an empty start Beta is the
/// initial selection. Escape closes the large drawer after the search was
/// edited and the highlight moved to Alpha, leaving Beta controlled and
/// Alpha unacquired, and none of those keys reached a session; a click
/// outside the drawer closes it as Escape does, and Beta receives none of
/// it. With Ctrl+[ as the prefix a lone Escape
/// waits as the prefix: the key after it completes no action and reaches
/// neither the search nor a session, so the drawer stays open with its
/// highlight, nothing is acquired, and prefix+x still exits.
#[test]
fn drw_03_escape_closes_and_an_escape_prefix_cannot() {
    let package = Package::new();
    without_first_run_toast(&package);
    let mut terminal = outer(&package, "c2 monitor");
    opened(&mut terminal);
    kept(&package, &watched("Beta"), "finish");
    ready_at(&mut terminal, "Beta", RUNNING, "29 120");
    kept(&package, &watched("Alpha"), "finish");
    terminal.send("\x07").unwrap();
    listed_with(&terminal, RUNNING, "Alpha");
    terminal.send("al").unwrap();
    let searched =
        |terminal: &Terminal| drawer_shows(terminal, ("al", None), &[(RUNNING, "Alpha")], &[FIRST]);
    searched(&terminal);
    terminal.send(ESCAPE).unwrap();
    drawer_closed(&terminal);
    terminal.send("z").unwrap();
    received_by(&package, "Beta", b"z");
    terminal.send("\x07al").unwrap();
    searched(&terminal);
    click(&mut terminal, 29, 110);
    drawer_closed(&terminal);
    terminal.send("y").unwrap();
    received_by(&package, "Beta", b"zy");
    let detached =
        serde_json::json!({"lifecycle": "detached", "attachments": 0, "controlled": false});
    listed_as(&package, "Alpha", &detached);
    terminal.send("\x1dx").unwrap();
    support::assert_released(&package, &mut terminal, 0);

    fs::write(
        config_file(&package),
        "client.escape_prefix = \"Ctrl+[\"\ntui.show_tips = false",
    )
    .unwrap();
    let mut terminal = outer(&package, "c2 monitor");
    // Whichever session the initial selection takes, its top row must not
    // change while the drawer is open.
    let hint = SESSIONS_HINT;
    let top = whole_frame_found(&terminal, "a controlled selection", |screen| {
        let top = screen.lines().next()?;
        (top.contains(CONTROLLING) && top.ends_with(hint)).then(|| top.to_owned())
    });
    terminal.send("\x07").unwrap();
    listed_with(&terminal, RUNNING, "Alpha");
    terminal.send("al").unwrap();
    let searched =
        |terminal: &Terminal| drawer_shows(terminal, ("al", None), &[(RUNNING, "Alpha")], &[FIRST]);
    searched(&terminal);
    let monitor = monitor_process(&package).0;
    read_alone(&mut terminal, monitor, b"\x1b");
    read_alone(&mut terminal, monitor, b"a");
    terminal.resize(25, 81).unwrap();
    terminal.resize(ROWS, COLS).unwrap();
    searched(&terminal);
    top_row_is(&mut terminal, &top);
    terminal.send("\x1bx").unwrap();
    support::assert_released(&package, &mut terminal, 0);
    received_by(&package, "Beta", b"zy");
    received_by(&package, "Alpha", b"");
    finish_sessions(&package, "finish");
    package.assert_clean();
}

/// KEY-04 (Monitor, over the large sessions drawer; #851, #858): after an
/// empty start Beta is the initial selection and Alpha appears above it.
/// Under the large drawer, a modal element, Ctrl+B does nothing: the
/// drawer keeps its search, highlight and cursor, while the selected
/// session's output keeps reaching its model. Escape then closes the drawer
/// and the session shows the output it wrote meanwhile, still controlled,
/// the other session never acquired. Prefix+x exits from the drawer.
#[test]
fn key_04_the_key_bindings_command_does_nothing_over_the_large_drawer() {
    let package = Package::new();
    without_first_run_toast(&package);
    let mut terminal = outer(&package, "c2 monitor");
    opened(&mut terminal);
    kept(&package, &watched("Beta"), "finish");
    ready_at(&mut terminal, "Beta", RUNNING, "29 120");
    kept(&package, &watched("Alpha"), "finish");
    terminal.send("\x07").unwrap();
    listed_with(&terminal, RUNNING, "Alpha");
    terminal.send("a\x1b[A").unwrap();
    let rows = [(RUNNING, "Alpha"), (RUNNING, "Beta")];
    drawer_shows(&terminal, ("a", None), &rows, &[FIRST]);
    search_at(&terminal, 2);
    say(&package, "Beta");
    terminal.send("\x02").unwrap();
    terminal.send("l").unwrap();
    drawer_shows(&terminal, ("al", None), &[(RUNNING, "Alpha")], &[FIRST]);
    search_at(&terminal, 3);
    terminal.send(ESCAPE).unwrap();
    drawer_closed(&terminal);
    first_row_starts(&terminal, "RAW SAID");
    top_row_is(&mut terminal, &controlled("Beta", RUNNING));
    terminal.send("z").unwrap();
    received_by(&package, "Beta", b"z");
    let detached =
        serde_json::json!({"lifecycle": "detached", "attachments": 0, "controlled": false});
    listed_as(&package, "Alpha", &detached);
    // The key bindings command does nothing over the drawer (KEY-04);
    // prefix+x still exits from it.
    terminal.send("\x07\x02").unwrap();
    whole_frame_shows(&terminal, "the drawer alone", |screen| {
        !screen.contains("Exit the monitor") && support::drawer::large(screen).is_some()
    });
    terminal.send("\x1dx").unwrap();
    support::assert_released(&package, &mut terminal, 0);
    finish_sessions(&package, "finish");
    package.assert_clean();
}

/// Operational limits (`ui.search_bytes`, Monitor) and DRW-03 (Monitor,
/// paste; #858): with the limit at 6 bytes, the search takes `abcdé` (6
/// bytes) and refuses `f` visibly, the drawer's last line saying why until
/// the next key; typed `é` one byte past the limit is refused whole, as is
/// a paste one byte past it, while a paste reaching it exactly is taken,
/// its tab a space. Nothing typed or pasted reaches the session.
#[test]
fn search_text_past_its_byte_limit_is_refused_visibly() {
    let package = Package::new();
    without_first_run_toast(&package);
    limits_config(&package, serde_json::json!({"ui": {"search_bytes": 6}}));
    kept(&package, &watched("Beta"), "finish");
    let mut terminal = outer(&package, "c2 monitor");
    ready_at(&mut terminal, "Beta", RUNNING, "29 120");
    let refused = Some("Search is limited to 6 bytes");
    let searched = |terminal: &Terminal, search: &str, strip: Option<&str>| {
        drawer_shows(terminal, (search, strip), &[], &[]);
    };
    let steps: [(&str, &str, Option<&str>, usize); 5] = [
        ("\x07abcdé", "abcdé", None, 6),
        ("f", "abcdé", refused, 6),
        ("\x1b[D", "abcdé", None, 5),
        ("\x7f\x1b[Fé", "abcé", refused, 5),
        ("\x7f", "abc", None, 4),
    ];
    for (typed, search, strip, column) in steps {
        terminal.send(typed).unwrap();
        searched(&terminal, search, strip);
        search_at(&terminal, column);
    }
    terminal.paste("xyzw").unwrap();
    searched(&terminal, "abc", refused);
    terminal.paste("x\ty").unwrap();
    searched(&terminal, "abcx y", None);
    search_at(&terminal, 7);
    terminal.send(ESCAPE).unwrap();
    drawer_closed(&terminal);
    terminal.send("q").unwrap();
    received_by(&package, "Beta", b"q");
    terminal.send("\x1dx").unwrap();
    support::assert_released(&package, &mut terminal, 0);
    finish_sessions(&package, "finish");
    package.assert_clean();
}

/// The top row's key hint beside a selected session, with the default
/// prefix.
const SESSIONS_HINT: &str = support::PALETTE_HINT;
/// The status a selected session shows: its daemon's status clock never
/// advances (#107), and the control the monitor holds once input may go.
const STATUS: &str = "Idle";
/// The status of a session that reported a root OSC 7501 `working`
/// ([`working`]), or that accepted typed input on a clock that never
/// advances.
const RUNNING: &str = "Running";

/// `script`, after a root OSC 7501 `working` report: explicit detection then
/// holds the session's status at Running on any clock, through output,
/// title changes and typed input (user work ends in agent work again), so
/// neither its label nor its order depends on the daemon's clock, a test
/// hook release archives lack.
fn working(script: &str) -> String {
    format!("{}; {script}", report("working"))
}
const CONTROLLING: &str = "Controlling";

/// The status bar with a session selected (#855; chrome is off in these
/// tests): the label, the status (`fields[0]`), the control (`fields[1]`)
/// and the key mode, Direct, and any key hint (`fields[2]`) on the right.
/// A `label` of `name | error` puts the error after the key mode.
fn session_top_row(cols: usize, label: &str, fields: &[&str]) -> String {
    let slots = [fields[0], fields[1], "Direct"];
    let (label, error) = label
        .split_once(" | ")
        .map_or((label, None), |(label, error)| (label, Some(error)));
    support::status_bar(cols, label, slots, error, fields.get(2).copied())
}

/// Whether the status bar `top` says `said`: its label, then, after a
/// ` | `, the start of its error, which the bar may cut short (#855).
fn top_says(top: &str, said: &str) -> bool {
    let Some((label, error)) = said.split_once(" | ") else {
        return top.starts_with(said);
    };
    // The label, the status, control and key mode slots and their gaps.
    // The status slot is 18 cells, or its padded label's width when wider
    // (#1473), as `Awaiting resources` is.
    let error = error.trim_end();
    let ends = |status: usize| {
        let at = label.chars().count() + 3 + status + 3 + 15 + 3 + 8 + 3;
        let rest: String = top.chars().skip(at).collect();
        let rest = rest.trim_end();
        let rest = rest.strip_suffix(SESSIONS_HINT).unwrap_or(rest).trim_end();
        !rest.is_empty() && (error.starts_with(rest) || rest.starts_with(error))
    };
    top.starts_with(&format!("{label}   ")) && (18..=22).any(ends)
}

/// The top row of `label`'s session, selected and controlled by the
/// monitor, showing `status`, with the default prefix's hint.
fn controlled(label: &str, status: &str) -> String {
    session_top_row(
        usize::from(COLS),
        label,
        &[status, CONTROLLING, SESSIONS_HINT],
    )
}

/// Waits until a whole frame's top row is exactly `expected`.
fn top_row_is(terminal: &mut Terminal, expected: &str) {
    whole_frame_shows(terminal, expected, |screen| {
        screen.lines().next() == Some(expected)
    });
}

/// Waits until the host's cursor is before the character `column`, from
/// 1, of the open large drawer's search, on the default host with chrome
/// off: 80% wide and centred, the drawer's text starts at column 13, and
/// the search after its bracket at 15.
fn search_at(terminal: &Terminal, column: usize) {
    cursor_at(terminal, 2, column + 14);
}

/// Waits until the host shows its cursor at `row` and `column`: a frame's
/// cursor follows its cells, and a host read can split them.
fn cursor_at(terminal: &Terminal, row: usize, column: usize) {
    let at = || {
        let cursor = terminal.cursor();
        (cursor.row, cursor.column, cursor.visible) == (row, column, true)
    };
    if give_up::poll_for(|| at().then_some(())).is_none() {
        panic!("cursor {:?}", terminal.cursor());
    }
}

/// Bash that titles its session `title`, then, until `$HOME/finish` exists,
/// appends each new `stty size` of its terminal to `$HOME/<title>.sizes`.
/// A `$HOME/<title>.probe` seen before a read is renamed `.probed` after it.
fn sized(title: &str) -> String {
    format!(
        "printf '\\033]2;{title}\\007'; p=; \
         until [ -e \"$HOME/finish\" ]; do \
         q=; [ -e \"$HOME/{title}.probe\" ] && q=1; \
         s=$(stty size); if [ \"$s\" != \"$p\" ]; then echo \"$s\" >> \"$HOME/{title}.sizes\"; p=$s; fi; \
         [ -n \"$q\" ] && mv \"$HOME/{title}.probe\" \"$HOME/{title}.probed\"; \
         sleep 0.05; done"
    )
}

/// The sizes [`sized`]'s session `title` has had once it has read its size
/// after this call: every resize applied before the call is among them.
fn settled_sizes(package: &Package, title: &str) -> Vec<String> {
    let home = package.isolation.home();
    let probed = home.join(format!("{title}.probed"));
    let _ = fs::remove_file(&probed);
    fs::write(home.join(format!("{title}.probe")), b"").unwrap();
    give_up::wait_for(&format!("{title} to read its size"), || {
        probed.exists().then_some(())
    });
    sizes(package, title)
}

/// Waits until session `title` has had exactly the sizes `expected`.
fn sized_to(package: &Package, title: &str, expected: &[&str]) {
    if give_up::poll_for(|| (sizes(package, title) == expected).then_some(())).is_none() {
        panic!(
            "{title} sizes {:?}, not {expected:?}",
            sizes(package, title)
        );
    }
}

/// CTL-05 (Monitor) and TRM-01 (Monitor, basic cases), with spec #73's
/// initial selection (#266): the one session, Idle, is selected and
/// acquired once collection ends, and its screen is painted directly below
/// the top row from the monitor's own model: plain, ANSI-coloured,
/// bold-on-blue, wide and combining text, each cell as written, and the
/// cursor where the application left it. Later output is painted live. A
/// session created later never moves the selection, and the monitor
/// controls the session.
#[test]
fn the_initial_selection_is_acquired_and_painted_live() {
    let package = Package::new();
    without_first_run_toast(&package);
    let script = r#"printf '\033]2;Paint\007plain \033[31mred\033[0m \033[1;44mbold\033[0m \xe7\x95\x8ce\xcc\x81\r\n\033[3;5H'; until [ -e "$HOME/more" ] || [ -e "$HOME/finish" ]; do sleep 0.05; done; printf 'MORE'"#;
    kept(&package, &working(script), "finish");
    let mut terminal = outer(&package, "c2 monitor");
    let top = session_top_row(
        usize::from(COLS),
        "Paint",
        &[RUNNING, CONTROLLING, SESSIONS_HINT],
    );
    top_row_is(&mut terminal, &top);
    // The host's row text has each cell's character alone, and a blank for
    // the column a wide character covers.
    assert_eq!(terminal.row(1).trim_end(), "plain red bold 界 e");
    let cells = terminal.cells(1);
    let red = Color::Ansi(AnsiColor::Red);
    assert_eq!(
        (cells[5].text.as_str(), cells[5].foreground),
        (" ", Color::Default)
    );
    for cell in &cells[6..9] {
        assert_eq!(cell.foreground, red, "{cell:?}");
        assert!(!cell.rendition.bold);
    }
    assert_eq!(cells[9].foreground, Color::Default);
    for cell in &cells[10..14] {
        assert!(cell.rendition.bold, "{cell:?}");
        assert_eq!(
            (cell.foreground, cell.background),
            (Color::Default, Color::Ansi(AnsiColor::Blue))
        );
    }
    assert_eq!(cells[14].background, Color::Default);
    assert_eq!(
        (cells[15].text.as_str(), cells[15].width),
        ("界", Width::Wide)
    );
    assert_eq!(cells[16].width, Width::Spacer);
    assert_eq!(
        (cells[17].text.as_str(), cells[17].width),
        ("e\u{301}", Width::Single)
    );
    cursor_at(&terminal, 3, 4);
    for row in 2..usize::from(ROWS) {
        assert_eq!(terminal.row(row).trim_end(), "", "row {row}");
    }

    fs::write(package.isolation.home().join("more"), b"").unwrap();
    terminal
        .wait_for_screen(|screen| {
            screen
                .lines()
                .nth(3)
                .is_some_and(|row| row.starts_with("    MORE"))
        })
        .unwrap();
    cursor_at(&terminal, 3, 8);

    kept(&package, &working(&titled_hold("Later")), "finish");
    terminal.send("\x07").unwrap();
    shows_row(&mut terminal, &format!("║{RUNNING} Later"));
    // The large drawer covers the canvas, but control has not changed: the top
    // row still says Controlling (owner decision, 2026-11-14).
    top_row_is(&mut terminal, &top);
    terminal.send(ESCAPE).unwrap();
    drawer_closed(&terminal);
    assert_eq!(terminal.row(0), top);
    assert_eq!(
        listed(&package, "Paint")["state"],
        serde_json::json!({"lifecycle": "attached", "attachments": 1, "controlled": true})
    );
    assert_eq!(listed(&package, "Later")["state"]["controlled"], false);
    terminal.send("\x1dx").unwrap();
    assert_released(&package, &mut terminal, 0);
    finish_sessions(&package, "finish");
    package.assert_clean();
}

/// TRM-02 (Monitor): the session daemon alone answers a session's queries;
/// the monitor asks the host nothing but its own start-up queries, once
/// (#854), never forwards a session's bytes (its queries, a title it sets,
/// and its own push and pop of a title stack) to the host, and shows the
/// title only as an inert label, so the host's title is only the monitor's
/// own until exit brings back the outer shell's (#1504).
#[test]
fn only_the_daemon_answers_session_queries_and_no_session_byte_reaches_the_host() {
    let package = Package::new();
    without_first_run_toast(&package);
    // Echo is off before the query: `read -s` turns it off only once it starts, so a quick
    // reply would otherwise be echoed onto the row first (as continuity.rs does).
    let script = r#"stty -echo; printf '\033]2;Queries\007\033[22;0t\033[23;0t\033[6n'; IFS= read -r -t 10 -d R reply; printf 'GOT %s\r\n\033[c' "${reply#*[}""#;
    kept(&package, &working(script), "finish");
    let mut terminal = outer(&package, "c2 monitor");
    // Initial selection acquires Queries, the only session (#266).
    top_row_is(
        &mut terminal,
        &session_top_row(
            usize::from(COLS),
            "Queries",
            &[RUNNING, CONTROLLING, SESSIONS_HINT],
        ),
    );
    assert_eq!(terminal.row(1).trim_end(), "GOT 1;1");
    assert_eq!(support::others_requests(&terminal), Vec::<String>::new());
    let received = terminal.received();
    for forwarded in [&b"\x1b[6n"[..], b"\x1b]2;Queries"] {
        assert!(
            !contains(&received, forwarded),
            "{forwarded:?} reached the host"
        );
    }
    // The monitor's own push, once, and no pop before it exits.
    let stack: Vec<_> = monitor_signals(&terminal)
        .into_iter()
        .filter(|signal| matches!(signal, HostSignal::TitlePush(_) | HostSignal::TitlePop(_)))
        .collect();
    assert_eq!(stack, [title_pushed()]);
    // The monitor's own primary device attributes query, once.
    let asked = received
        .windows(3)
        .filter(|window| window == b"\x1b[c")
        .count();
    assert_eq!(asked, 1, "the session's query reached the host");
    terminal.send("\x1dx").unwrap();
    assert_released(&package, &mut terminal, 0);
    finish_sessions(&package, "finish");
    package.assert_clean();
}

/// TRM-03 (Monitor) at 80x24, 200x60, the 500x200 boundary and a larger
/// host: one top row; the selected session is asked for the host width by
/// its height less one, which the daemon clamps to 500x200; the session's
/// bottom-right cell, written by absolute position at its own geometry,
/// lands there below the top row; and the margins beyond it stay blank.
#[test]
fn the_selected_session_fills_the_host_below_one_top_row_at_its_effective_geometry() {
    let hosts: [(u16, u16, (u16, u16)); 4] = [
        (24, 80, (23, 80)),
        (60, 200, (59, 200)),
        (201, 500, (200, 500)),
        (204, 503, (200, 500)),
    ];
    for (rows, cols, session) in hosts {
        let package = Package::new();
        without_first_run_toast(&package);
        let corner = format!(
            "printf '\\033]2;Corner\\007'; until [ \"$(stty size)\" = '{} {}' ] || [ -e \"$HOME/finish\" ]; do sleep 0.05; done; printf '\\033[{};{}HZ'",
            session.0, session.1, session.0, session.1
        );
        kept(&package, &working(&corner), "finish");
        let mut terminal =
            support::outer(&package, Path::new("/bin/bash"), "c2 monitor", rows, cols);
        // Initial selection acquires Corner, the only session (#266).
        let (bottom, right) = (usize::from(session.0), usize::from(session.1) - 1);
        terminal
            .wait_for_screen(|screen| {
                screen
                    .lines()
                    .nth(bottom)
                    .and_then(|row| row.chars().nth(right))
                    == Some('Z')
            })
            .unwrap_or_else(|_| panic!("{rows}x{cols}: no corner"));
        let top = session_top_row(
            usize::from(cols),
            "Corner",
            &[RUNNING, CONTROLLING, SESSIONS_HINT],
        );
        top_row_is(&mut terminal, &top);
        let screen = terminal.screen();
        let lines: Vec<&str> = screen.lines().collect();
        assert_eq!(lines.len(), usize::from(rows));
        for (index, line) in lines.iter().enumerate().skip(1) {
            let expected = if index == bottom {
                format!("{}Z", " ".repeat(right))
            } else {
                String::new()
            };
            assert_eq!(line.trim_end(), expected, "{rows}x{cols} row {index}");
        }
        cursor_at(&terminal, bottom, right);
        terminal.send("\x1dx").unwrap();
        support::assert_released(&package, &mut terminal, 0);
        finish_sessions(&package, "finish");
        package.assert_clean();
    }
}

/// CTL-05 (Monitor) and TRM-03 (real host resizes): Resize goes only to the
/// selected controller. Selecting a session, initially or explicitly, sizes
/// it to the host less the top row; after another is selected, host resizes
/// reach only that one, the first having been yielded (ADR 0019);
/// selecting the first again takes control of it and sizes it to the host as it is
/// then.
#[test]
fn host_resizes_reach_only_the_selected_controller() {
    let package = Package::new();
    without_first_run_toast(&package);
    // After an empty start First, the first to appear, is the initial
    // selection (#266); Second comes after it. Both report `working`, so
    // their rows stay put: Second, newer, then First.
    let mut terminal = outer(&package, "c2 monitor");
    opened(&mut terminal);
    kept(&package, &working(&sized("First")), "finish");
    sized_to(&package, "First", &["24 80", "29 120"]);
    kept(&package, &working(&sized("Second")), "finish");
    terminal.send("\x07").unwrap();
    listed_with(&terminal, RUNNING, "Second");
    enter_on(&mut terminal, "Second");
    sized_to(&package, "Second", &["24 80", "29 120"]);
    terminal.resize(40, 100).unwrap();
    sized_to(&package, "Second", &["24 80", "29 120", "39 100"]);
    terminal.resize(35, 90).unwrap();
    sized_to(&package, "Second", &["24 80", "29 120", "39 100", "34 90"]);
    terminal.send("\x07").unwrap();
    enter_on(&mut terminal, "First");
    sized_to(&package, "First", &["24 80", "29 120", "34 90"]);
    let state = |title: &str| listed(&package, title)["state"]["controlled"].clone();
    assert_eq!(state("First"), true);
    listed_as(
        &package,
        "Second",
        &json!({"lifecycle": "detached", "attachments": 0, "controlled": false}),
    );
    terminal.send("\x1dx").unwrap();
    support::assert_released(&package, &mut terminal, 0);
    finish_sessions(&package, "finish");
    assert_eq!(sizes(&package, "First"), ["24 80", "29 120", "34 90"]);
    package.assert_clean();
}

/// The host shows only `Terminal too small` in its top row, clipped to
/// its width, above blank rows, with no cursor.
fn shows_too_small(terminal: &mut Terminal, rows: u16, cols: u16) {
    let width = usize::from(cols);
    let shown: String = "Terminal too small".chars().take(width).collect();
    let blank = format!("\n{:width$}", "").repeat(usize::from(rows) - 1);
    shows(terminal, &format!("{shown:<width$}{blank}"));
    assert!(!terminal.cursor().visible);
}

/// TRM-04 (Monitor, too-small cases; owner decision 2026-11-14): a host
/// under four rows or five columns shows `Terminal too small` and sends no
/// resize, at each limit and one below it: once the too-small frame shows,
/// the session reads its size, and never had the one a resize would have
/// given it (2x120, 29x4). Four rows and five columns are room enough, and
/// each recovery resizes the selected session to the host less its top
/// row. The client and control survive throughout, and prefix+x still exits
/// while too small.
#[test]
fn a_host_too_small_for_a_session_says_so_sends_no_resize_and_recovers() {
    let package = Package::new();
    without_first_run_toast(&package);
    kept(&package, &working(&sized("Small")), "finish");
    let mut terminal = outer(&package, "c2 monitor");
    // Initial selection acquires Small, the only session (#266).
    sized_to(&package, "Small", &["24 80", "29 120"]);
    let fields = [RUNNING, CONTROLLING, SESSIONS_HINT];
    let mut expected = vec!["24 80", "29 120"];
    for (rows, cols, size) in [
        (3, 120, None),
        (4, 120, Some("3 120")),
        (30, 4, None),
        (30, 5, Some("29 5")),
        (30, 120, Some("29 120")),
    ] {
        terminal.resize(rows, cols).unwrap();
        match size {
            None => {
                shows_too_small(&mut terminal, rows, cols);
                assert_eq!(settled_sizes(&package, "Small"), expected);
            }
            Some(size) => {
                expected.push(size);
                sized_to(&package, "Small", &expected);
            }
        }
    }
    top_row_is(
        &mut terminal,
        &session_top_row(usize::from(COLS), "Small", &fields),
    );
    assert_eq!(listed(&package, "Small")["state"]["controlled"], true);
    terminal.resize(3, 120).unwrap();
    shows_too_small(&mut terminal, 3, 120);
    terminal.send("\x1dx").unwrap();
    terminal.wait_for_bytes(b"OUTER-DONE=0").unwrap();
    // The outer shell's lines need more than three rows to be read back.
    terminal.resize(ROWS, COLS).unwrap();
    support::assert_released(&package, &mut terminal, 0);
    finish_sessions(&package, "finish");
    assert_eq!(sizes(&package, "Small"), expected);
    package.assert_clean();
}

/// Top-row key hints (#108): with `tui.show_key_hints` false, the top
/// row beside a selected session shows its label, status and control and
/// no hint.
#[test]
fn without_key_hints_the_top_row_shows_no_hint() {
    let package = Package::new();
    fs::write(config_file(&package), QUIET).unwrap();
    fs::write(preferences_file(&package), SUPPRESSED).unwrap();
    kept(&package, &working(&titled_hold("Plain")), "finish");
    let mut terminal = outer(&package, "c2 monitor");
    // Initial selection acquires Plain, the only session (#266).
    top_row_is(
        &mut terminal,
        &session_top_row(usize::from(COLS), "Plain", &[RUNNING, CONTROLLING]),
    );
    terminal.send("\x1dx").unwrap();
    assert_released(&package, &mut terminal, 0);
    finish_sessions(&package, "finish");
    package.assert_clean();
}

/// Spec #73 Enter ("never exposing cached output") and CTL-05 (revoked):
/// when another client takes control of the selected session, the monitor
/// shows it is no longer controlling and paints only the take control screen
/// (#110), so its now-cached screen never shows. The session's screen then changes
/// while the other client controls it; Enter takes control back, and only
/// the new restoration is painted, never the cache.
#[test]
fn a_revoked_session_shows_no_cached_output_until_enter_takes_control_again() {
    let package = Package::new();
    without_first_run_toast(&package);
    let script = "printf '\\033]2;Taken\\007VISIBLE\\r\\n'; \
         until [ -e \"$HOME/change\" ] || [ -e \"$HOME/finish\" ]; do sleep 0.05; done; \
         printf '\\033[2J\\033[HCHANGED\\r\\n'";
    let id = kept(&package, &working(script), "finish");
    let mut terminal = outer(&package, "c2 monitor");
    // Initial selection acquires Taken, the only session (#266).
    let fields = |control| [RUNNING, control, SESSIONS_HINT];
    let controlling = session_top_row(usize::from(COLS), "Taken", &fields(CONTROLLING));
    top_row_is(&mut terminal, &controlling);
    assert_eq!(terminal.row(1).trim_end(), "VISIBLE");

    let mut attach = package.command("c2");
    attach.args(["attach", &id]);
    let mut attach = Terminal::spawn(attach, ROWS, COLS).unwrap();
    attach.wait_for_text("VISIBLE").unwrap();
    // The whole frame, since a host read can split it after its top row:
    // only the take control screen (#110), never the cached screen.
    shows(&mut terminal, &take_control_screen("Taken", RUNNING));
    assert!(!terminal.cursor().visible);
    fs::write(package.isolation.home().join("change"), b"").unwrap();
    attach.wait_for_text("CHANGED").unwrap();

    terminal.send("\x07").unwrap();
    enter_on(&mut terminal, "Taken");
    top_row_is(&mut terminal, &controlling);
    // The large drawer fades out over the canvas before it shows whole.
    let uncovered = |screen: &str| screen.lines().nth(1).map(str::trim_end) == Some("CHANGED");
    if terminal.wait_for_screen(uncovered).is_err() {
        panic!("the canvas stayed covered:\n{}", terminal.screen());
    }
    assert_eq!(terminal.row(2).trim_end(), "");
    attach
        .wait_for_text("This session is being viewed elsewhere.")
        .unwrap();
    attach.send("\x1dd").unwrap();
    assert_eq!(attach.wait_exit().unwrap(), 0);
    terminal.send("\x1dx").unwrap();
    assert_released(&package, &mut terminal, 0);
    finish_sessions(&package, "finish");
    package.assert_clean();
}

/// The #94 rule for #108, with COM-06 (Monitor labels, #107): a finished
/// session's view freezes at its Command final. Its last screen stays
/// painted, and the top row says it ended with its exact outcome, which
/// outlives its connection; Enter on its row, known final, neither selects
/// nor acquires anything.
#[test]
fn a_finished_session_keeps_its_last_screen_and_cannot_be_acquired() {
    let package = Package::new();
    without_first_run_toast(&package);
    // The read-only history tab covers the first row.
    let script = "printf '\\033]2;Done\\007\\nFINAL OUTPUT'; until [ -e \"$HOME/end\" ] || [ -e \"$HOME/finish\" ]; do sleep 0.05; done; exit 3";
    kept(&package, &working(script), "finish");
    let mut terminal = outer(&package, "c2 monitor");
    // Initial selection acquires Done, the only session (#266).
    top_row_is(
        &mut terminal,
        &session_top_row(
            usize::from(COLS),
            "Done",
            &[RUNNING, CONTROLLING, SESSIONS_HINT],
        ),
    );
    fs::write(package.isolation.home().join("end"), b"").unwrap();
    let ended = session_top_row(
        usize::from(COLS),
        "Done",
        &["Failed (exit 3)", READ_ONLY, SESSIONS_HINT],
    );
    top_row_is(&mut terminal, &ended);
    let tab = " Failed (exit 3) · read-only history";
    assert_eq!(terminal.row(1).trim_end(), tab);
    assert_eq!(terminal.row(2).trim_end(), "FINAL OUTPUT");
    terminal.send("\x07").unwrap();
    shows_row(&mut terminal, "║Failed (exit 3) Done");
    terminal.send("\r").unwrap();
    terminal.send(ESCAPE).unwrap();
    // The drawer fades out over the canvas before the last screen shows
    // whole again (#1002).
    whole_frame_shows(&terminal, "the last screen uncovered", |screen| {
        let row = screen.lines().nth(2).map(str::trim_end);
        !support::drawer::any(screen) && row == Some("FINAL OUTPUT")
    });
    assert_eq!(terminal.row(0), ended);
    terminal.send("\x1dx").unwrap();
    assert_released(&package, &mut terminal, 0);
    finish_sessions(&package, "finish");
    package.assert_clean();
}

/// Bash that titles its session `title`, puts its terminal in raw mode
/// without echo, and appends every byte it receives to `$HOME/got`, saying
/// `RAW` once it does; when `$HOME/modes` appears it turns on application
/// cursor keys (DECCKM) and the application keypad (DECKPAM). It holds until
/// `$HOME/finish` exists.
fn recorder(title: &str) -> String {
    recording(title, "-echo")
}

/// A [`recorder`] whose terminal echoes every byte it receives after `RAW`.
/// The daemon answers an Input before it reads the echo, on the same
/// connection, so once the monitor shows a byte's echo, every operation it
/// submitted before that byte has been answered.
fn echoing_recorder(title: &str) -> String {
    recording(title, "echo")
}

/// The [`recorder`] script, with stty's `echo` setting `echo`.
fn recording(title: &str, echo: &str) -> String {
    working(&format!(
        "printf '\\033]2;{title}\\007'; stty raw {echo}; cat </dev/tty >\"$HOME/got\" & printf RAW; \
         until [ -e \"$HOME/finish\" ]; do \
         if [ -e \"$HOME/modes\" ] && [ -z \"$m\" ]; then printf '\\033[?1h\\033='; m=1; fi; \
         sleep 0.05; done; kill $!"
    ))
}

/// Waits until the [`recorder`] session has received exactly `expected`.
fn received(package: &Package, expected: &[u8]) {
    let path = package.isolation.home().join("got");
    let got = || fs::read(&path).unwrap_or_default();
    if give_up::poll_for(|| (got() == expected).then_some(())).is_none() {
        panic!(
            "the session received {:?}, not {:?}",
            got().escape_ascii().to_string(),
            expected.escape_ascii().to_string()
        );
    }
}

/// Waits until initial selection has selected and acquired the
/// [`recorder`] session `title`, the first to appear after an empty start
/// or the only session (#266), and the monitor
/// controls it with its terminal raw.
fn record(terminal: &mut Terminal, title: &str, cols: u16) {
    top_row_is(
        terminal,
        &session_top_row(
            usize::from(cols),
            title,
            &[RUNNING, CONTROLLING, SESSIONS_HINT],
        ),
    );
    whole_frame_shows(terminal, "RAW", |screen| {
        screen
            .lines()
            .nth(1)
            .is_some_and(|row| row.starts_with("RAW"))
    });
}

/// Typed keys, host replies and reports, as the host sends them: NUL, a
/// non-UTF-8 byte, `A`, Ctrl+C and invalid UTF-8; a doubled prefix; the
/// prefix with e, f, w, uppercase J and Ctrl+T, which no command binds;
/// Ctrl+F and prefix+1, commands that change nothing here;
/// Up as CSI and Down as SS3; keypad 0 in application form; Alt+x; a device
/// attributes reply, an OSC colour reply, a focus report, an SGR mouse
/// press and release; then `end`.
const TYPED: &[u8] = b"\x00\xff\x41\x03\xc3\x28\x1d\x1d\x1de\x1df\x1dw\x1dJ\x1d\x14\x06\x1d1\
\x1b[A\x1bOB\x1bOp\x1bx\x1b[?62;22c\x1b]11;rgb:0/0/0\x07\x1b[I\x1b[<0;5;5M\x1b[<0;5;5mend";

/// What an application in normal cursor and keypad modes receives for
/// [`TYPED`], written by hand: every key exactly, one literal prefix for
/// the doubled one, both bytes of each unknown suffix, nothing for Ctrl+F and prefix+1,
/// the replies and the reports, the cursor keys as CSI and keypad 0 as `0`.
const RECEIVED: &[u8] =
    b"\x00\xff\x41\x03\xc3\x28\x1d\x1de\x1df\x1dw\x1dJ\x1d\x14\x1b[A\x1b[B0\x1bxend";

/// [`TYPED`] cut inside a doubled prefix, after a lone prefix, right after a
/// cursor key's Escape (released to the session at once), inside a keypad
/// key, a reply, its OSC string and a mouse report.
const FRAGMENTS: [&[u8]; 10] = [
    b"\x00\xff\x41\x03\xc3",
    b"\x28\x1d",
    b"\x1d\x1d",
    b"e\x1df\x1dw\x1dJ\x1d\x14\x06\x1d",
    b"1\x1b",
    b"[A\x1bOB\x1bO",
    b"p\x1bx\x1b[?62;",
    b"22c\x1b]11;rgb",
    b":0/0/0\x07\x1b[I\x1b[<0;5",
    b";5M\x1b[<0;5;5mend",
];

/// INP-01, INP-02 and TRM-02 (Monitor), COM-04 (Monitor, typed cases) and
/// EXT-03 (Monitor, Ctrl+C): bytes typed at the host reach the selected,
/// controlling session's application exactly: binary and invalid UTF-8
/// bytes and Ctrl+C as they are, a doubled prefix as one literal prefix,
/// the prefix with a key no command binds as both bytes (#851), and
/// Ctrl+F, prefix+1, host replies, focus and mouse reports never. The same bytes
/// cut into ten reads, each read alone, arrive identically. Once the
/// application turns on application cursor keys and keypad, the host keypad
/// follows it, and cursor keys typed in either form arrive as SS3, keypad
/// keys as sent and modified cursor keys unchanged. A lone Escape reaches
/// the session at once, before the rest of its key arrives, and that rest
/// still follows the application's cursor mode. Keys read with prefix+x
/// before it reach the session before the monitor shuts down (owner
/// decision on #109), and none after it.
#[test]
fn typed_bytes_reach_the_selected_session_exactly_however_reads_split() {
    let package = Package::new();
    without_first_run_toast(&package);
    kept(&package, &recorder("Keys"), "finish");
    let mut terminal = outer(&package, "c2 monitor");
    record(&mut terminal, "Keys", COLS);
    terminal.send(TYPED).unwrap();
    received(&package, RECEIVED);
    assert_eq!(FRAGMENTS.concat(), TYPED);
    let monitor = monitor_process(&package).0;
    for fragment in FRAGMENTS {
        read_alone(&mut terminal, monitor, fragment);
    }
    let twice = [RECEIVED, RECEIVED].concat();
    received(&package, &twice);
    assert!(!terminal.modes().application_keypad);
    fs::write(package.isolation.home().join("modes"), b"").unwrap();
    let reached = climon2_test_term::give_up::poll_for(|| {
        (terminal.modes().application_keypad).then_some(())
    });
    assert!(reached.is_some(), "the host keypad never followed");
    terminal
        .send(b"\x1b[A\x1bOB\x1b[D\x1bOp\x1bOM\x1b[1;5A")
        .unwrap();
    let moded = [&twice[..], b"\x1bOA\x1bOB\x1bOD\x1bOp\x1bOM\x1b[1;5A"].concat();
    received(&package, &moded);
    read_alone(&mut terminal, monitor, b"\x1b");
    received(&package, &[&moded[..], b"\x1b"].concat());
    read_alone(&mut terminal, monitor, b"[C");
    let moded = [&moded[..], b"\x1bOC"].concat();
    received(&package, &moded);
    read_alone(&mut terminal, monitor, b"z\x1dxlate");
    assert_released(&package, &mut terminal, 0);
    received(&package, &[&moded[..], b"z"].concat());
    finish_sessions(&package, "finish");
    package.assert_clean();
}

/// INP-01 (Monitor: live and too-small screens) and spec #73 Routing: from a
/// live session, Ctrl+B opens the key bindings screen and Ctrl+G the
/// large drawer, and keys typed while either is open reach neither the session
/// nor anything later. On a host too small for any session, typed input is
/// discarded, never kept for later, while Ctrl+G still opens the large drawer,
/// shown once the host has room again, and prefix+x still exits.
#[test]
fn global_actions_work_from_live_and_too_small_screens_and_input_is_never_buffered() {
    let package = Package::new();
    without_first_run_toast(&package);
    kept(&package, &recorder("Keys"), "finish");
    let mut terminal = outer(&package, "c2 monitor");
    record(&mut terminal, "Keys", COLS);
    terminal.send("\x02").unwrap();
    shows_row(&mut terminal, "Exit the monitor");
    terminal.send("a").unwrap();
    terminal.send(ESCAPE).unwrap();
    whole_frame_shows(&terminal, "no key bindings screen", |screen| {
        !screen.contains("Exit the monitor")
    });
    terminal.send("\x07").unwrap();
    shows_row(&mut terminal, &format!("║{RUNNING} Keys"));
    terminal.send("b").unwrap();
    terminal.send(ESCAPE).unwrap();
    drawer_closed(&terminal);
    terminal.send("c").unwrap();
    received(&package, b"c");
    terminal.resize(3, COLS).unwrap();
    top_row_is(&mut terminal, &format!("{:<120}", "Terminal too small"));
    let monitor = monitor_process(&package).0;
    read_alone(&mut terminal, monitor, b"lost\x07");
    terminal.resize(ROWS, COLS).unwrap();
    shows_row(&mut terminal, &format!("║{RUNNING} Keys"));
    terminal.send(ESCAPE).unwrap();
    drawer_closed(&terminal);
    terminal.send("d").unwrap();
    received(&package, b"cd");
    terminal.resize(3, COLS).unwrap();
    top_row_is(&mut terminal, &format!("{:<120}", "Terminal too small"));
    terminal.send("\x1dx").unwrap();
    terminal.wait_for_bytes(b"OUTER-DONE=0").unwrap();
    // The three-row host scrolled the status away; growing it brings it back.
    terminal.resize(ROWS, COLS).unwrap();
    assert_released(&package, &mut terminal, 0);
    finish_sessions(&package, "finish");
    package.assert_clean();
}

/// INP-02, CLP-04 and TRM-05 (Monitor, against a real daemon, #2316): with
/// every read of host input ending after one byte, a drag, the wheel and a
/// cursor key whose rest already waits send the session no Escape: the text
/// selection and history stay, and the key arrives once, whole. An Escape
/// with nothing behind it then reaches the session, with no key after it.
/// Release archives lack the hook, so it returns early in archive mode.
#[test]
fn inp_02_a_read_cut_after_a_sequences_escape_sends_none() {
    use support::selecting::{self, print, until};
    if archive() {
        return;
    }
    let package = Package::new();
    selecting::configure_with(&package, "chrome = false\n", "");
    let hooks = [("CLIMON2_MONITOR_HOST_READ", "1")];
    let mut terminal = selecting::monitor_hooked(&package, false, &hooks);
    let lines: String = (1..=40).map(|line| format!("line {line}\r\n")).collect();
    print(&package, &mut terminal, lines.as_bytes(), "line 40");
    print(&package, &mut terminal, b"READY", "READY");
    let monitor = monitor_process(&package).0;
    // The session's 29 rows end with READY, so line 13 is on host row 1.
    let marked = |terminal: &Terminal, row: usize, text: &str| {
        until(terminal, text, |_| {
            let reversed = |row: usize| {
                let cells = terminal.cells(row);
                cells[..7].iter().all(|cell| cell.rendition.inverse)
            };
            terminal.row(row).starts_with(text) && reversed(row)
        });
    };
    assert!(
        terminal.row(5).starts_with("line 17"),
        "{}",
        terminal.screen()
    );
    let drag = b"\x1b[<0;1;6M\x1b[<32;7;6M\x1b[<0;7;6m";
    read_alone(&mut terminal, monitor, drag);
    marked(&terminal, 5, "line 17");
    for (wheel, row) in [("\x1b[<64;1;2M", 8), ("\x1b[<65;1;2M", 5)] {
        read_alone(&mut terminal, monitor, wheel.repeat(3).as_bytes());
        marked(&terminal, row, "line 17");
    }
    let last = |terminal: &Terminal, text: &str| {
        until(terminal, text, |_| {
            terminal.row(usize::from(selecting::ROWS) - 1).trim_end() == text
        });
    };
    last(&terminal, "READY");
    read_alone(&mut terminal, monitor, b"\x1b[A");
    last(&terminal, "READY^[[A");
    read_alone(&mut terminal, monitor, b"\x1b");
    last(&terminal, "READY^[[A^[");
    selecting::finish(&package);
}

/// INP-02, CLP-04 and TRM-05 (Monitor, against a real daemon, #2316): 2,000
/// wheel reports in one write are more than a host's terminal holds, so the
/// monitor empties it while the rest is still to come. Each report has 11
/// bytes, so of the reads that take all it holds, 1,022 bytes on macOS and
/// 4,095 on Linux, some end right after a report's Escape. The session gets
/// none, and the text selection is still there once history is back.
#[test]
fn inp_02_more_reports_than_a_terminal_holds_send_no_escape() {
    use support::selecting::{self, drag, print, until};
    let package = Package::new();
    selecting::configure_with(&package, "chrome = false\n", "");
    let mut terminal = selecting::monitor(&package, false);
    let lines: String = (1..=40).map(|line| format!("line {line}\r\n")).collect();
    print(&package, &mut terminal, lines.as_bytes(), "line 40");
    print(&package, &mut terminal, b"READY", "READY");
    drag(
        &mut terminal,
        climon2_test_term::MouseModifiers::NONE,
        ((5, 0), (5, 6)),
    );
    let selected = |terminal: &Terminal| {
        let cells = terminal.cells(5);
        let reversed = cells[..7].iter().all(|cell| cell.rendition.inverse);
        terminal.row(5).starts_with("line 17") && reversed
    };
    until(&terminal, "the text selection", |_| selected(&terminal));
    terminal.send("\x1b[<64;10;2M".repeat(2000)).unwrap();
    until(&terminal, "the start of history", |_| {
        terminal.row(1).starts_with("line 1 ")
    });
    terminal.send("\x1b[<65;10;2M".repeat(2000)).unwrap();
    until(&terminal, "the live view", |screen| {
        screen.contains("READY")
    });
    until(&terminal, "the text selection again", |_| {
        selected(&terminal)
    });
    assert!(!terminal.screen().contains('^'), "{}", terminal.screen());
    selecting::finish(&package);
}

/// INP-02 (Monitor, against a real daemon, #2367): an Escape that ends as
/// many bytes as a full macOS terminal holds, read together, reaches the
/// session with no key after it. The wheel reports before it do nothing in
/// the live view.
#[test]
fn inp_02_an_escape_that_ends_a_full_terminal_needs_no_key_after_it() {
    use support::selecting::{self, print, until};
    let package = Package::new();
    selecting::configure_with(&package, "chrome = false\n", "");
    let mut terminal = selecting::monitor(&package, false);
    print(&package, &mut terminal, b"READY", "READY");
    let monitor = monitor_process(&package).0;
    let full = [&b"\x1b[<65;1;2M".repeat(102)[..], b"x\x1b"].concat();
    assert_eq!(full.len(), 1022);
    read_alone(&mut terminal, monitor, &full);
    until(&terminal, "the Escape", |screen| {
        screen.contains("READYx^[")
    });
    selecting::finish(&package);
}

/// INP-02 (Monitor) and HLP-02 (Monitor, Escape), by owner decisions on
/// #106, #105, #109 and #2385: Up and Down split after their introducer,
/// each part read alone, move the large drawer's highlight and never close
/// it. A lone Escape closes the large drawer with no key after it, and one
/// over another dialog closes that one alone. The key introduction behaves
/// alike with a split key, and Escape and Ctrl+G in one read close it (the
/// Ctrl key does not consume Escape) and then open the large drawer. A key
/// split right after its Escape is a matter of 20 ms, which the interface's
/// own tests hold to a still clock. Escape and a key in one read close the large drawer or the key
/// introduction and the key reaches the session (owner decision on #109:
/// the uncovered session is painted before the rest of the read is
/// routed), as does a key read after a lone Escape. No other dialog key
/// reaches the session, and prefix+x exits from the large drawer (INP-01).
#[test]
fn a_lone_escape_closes_a_drawer_or_dialog_and_a_split_sequence_does_not() {
    let package = Package::new();
    without_first_run_toast(&package);
    // After an empty start Keys, the first to appear, is the initial
    // selection; Other comes after it.
    let mut terminal = outer(&package, "c2 monitor");
    opened(&mut terminal);
    kept(&package, &recorder("Keys"), "finish");
    record(&mut terminal, "Keys", COLS);
    kept(&package, &working(&titled_hold("Other")), "finish");
    let monitor = monitor_process(&package).0;
    // Once Other's row has its status, reopen the large drawer on the settled
    // list: Other, the newer, then Keys, the selected row it opens on (#113).
    terminal.send("\x07").unwrap();
    shows_row(&mut terminal, &format!("║{RUNNING} Other"));
    terminal.send(ESCAPE).unwrap();
    drawer_closed(&terminal);
    terminal.send("\x07").unwrap();
    shows_row(&mut terminal, &format!("║{RUNNING} Other"));
    highlight_at(&terminal, FIRST + 1);
    for (reads, row) in [
        ([&b"\x1b["[..], b"A"], FIRST),
        ([b"\x1b[", b"B"], FIRST + 1),
    ] {
        for read in reads {
            read_alone(&mut terminal, monitor, read);
        }
        highlight_at(&terminal, row);
    }
    read_alone(&mut terminal, monitor, b"\x1b");
    drawer_closed(&terminal);
    read_alone(&mut terminal, monitor, b"\x02");
    whole_frame_shows(&terminal, "the key introduction alone", |screen| {
        !support::drawer::any(screen) && screen.contains("Exit the monitor")
    });
    read_alone(&mut terminal, monitor, b"\x10");
    whole_frame_shows(&terminal, "the palette over it", |screen| {
        !screen.contains("Exit the monitor")
    });
    read_alone(&mut terminal, monitor, b"\x1b");
    whole_frame_shows(&terminal, "the key introduction again", |screen| {
        screen.contains("Exit the monitor")
    });
    for read in [&b"\x1b["[..], b"A", b"\x1b[", b"B", b"\x1b\x07"] {
        read_alone(&mut terminal, monitor, read);
    }
    whole_frame_shows(&terminal, "the drawer alone", |screen| {
        support::drawer::large(screen).is_some() && !screen.contains("Exit the monitor")
    });
    read_alone(&mut terminal, monitor, b"\x1bq");
    received(&package, b"q");
    drawer_closed(&terminal);
    terminal.send("\x02").unwrap();
    shows_row(&mut terminal, "Exit the monitor");
    read_alone(&mut terminal, monitor, b"\x1bz");
    received(&package, b"qz");
    terminal.send("\x07").unwrap();
    shows_row(&mut terminal, &format!("║{RUNNING} Other"));
    read_alone(&mut terminal, monitor, b"\x1b");
    read_alone(&mut terminal, monitor, b"y");
    received(&package, b"qzy");
    drawer_closed(&terminal);
    terminal.send("\x07").unwrap();
    shows_row(&mut terminal, &format!("║{RUNNING} Other"));
    terminal.send("\x1dx").unwrap();
    // Its many frames outgrow the oracle's recent bytes, so only the
    // title itself is checked.
    support::assert_released(&package, &mut terminal, 0);
    assert_eq!(terminal.title().as_deref(), Some(TITLE));
    finish_sessions(&package, "finish");
    package.assert_clean();
}

/// In the open large drawer, once a whole frame lists a row containing `text`,
/// moves the highlight from where it is to that row and presses Enter. The
/// rows must not reorder meanwhile. A row whose title is cut before `text`
/// is found by searching for `text` instead ([`highlight_on`]).
fn enter_on(terminal: &mut Terminal, text: &str) {
    highlight_on(terminal, text);
    terminal.send("\r").unwrap();
}

/// The host row of the open large drawer's one row on `screen` showing
/// `text`.
fn row_showing(screen: &str, text: &str) -> Option<usize> {
    let large = support::drawer::large(screen)?;
    let mut found = large.rows.iter().filter(|row| shows_text(&row.label, text));
    let row = found.next()?;
    // Rows cut alike could each be the one.
    found.next().is_none().then_some(row.at)
}

/// Whether the drawer row labelled `row` shows `text`, whole or from its
/// start up to the `…` that cuts it.
fn shows_text(row: &str, text: &str) -> bool {
    let cut = |row: &str| {
        let cut = row.strip_suffix('…')?;
        let start: String = text.chars().take(8).collect();
        let at = cut.find(&start)?;
        Some(text.starts_with(&cut[at..]))
    };
    row.contains(text) || cut(row) == Some(true)
}

/// Whether the open large drawer on `screen` lists a row cut with `…`.
fn cut_row(screen: &str) -> bool {
    let large = support::drawer::large(screen);
    large.is_some_and(|large| large.rows.iter().any(|row| row.label.ends_with('…')))
}

/// In the open large drawer, once a whole frame lists a row containing `text`,
/// moves the highlight from where it is to that row, and waits until it is
/// there. The rows must not reorder meanwhile. While no row shows `text`
/// but one is cut, `text` is typed as the search instead, which then
/// highlights its first match, and stays: `text` must match one row.
fn highlight_on(terminal: &mut Terminal, text: &str) {
    let showing = whole_frame_found(terminal, text, |screen| {
        let row = row_showing(screen, text);
        (row.is_some() || cut_row(screen)).then_some(row)
    });
    let Some(target) = showing else {
        terminal.send(text).unwrap();
        return whole_frame_shows(terminal, text, |screen| {
            let large = support::drawer::large(screen);
            large.is_some_and(|large| {
                large.search == text
                    && large.rows.len() == 1
                    && support::drawer::highlighted(terminal, &large).len() == 1
            })
        });
    };
    highlight_row(terminal, target);
}

/// Moves the open large drawer's highlight to host row `target` with Up
/// or Down, from where a whole frame shows it ([`lit_row`]), and waits
/// until it is there.
fn highlight_row(terminal: &mut Terminal, target: usize) {
    let from = lit_row(terminal);
    let keys = if target < from {
        "\x1b[A".repeat(from - target)
    } else {
        "\x1b[B".repeat(target - from)
    };
    terminal.send(keys).unwrap();
    highlight_at(terminal, target);
}

/// The host row the open large drawer highlights, read from a whole frame
/// listing rows, which a slow machine can draw long after the drawer
/// opens (#1168). A drawer that highlights no row keeps none until a key
/// moves it (#663), so Down then highlights its first match, and the row
/// is read once a whole frame shows it.
fn lit_row(terminal: &mut Terminal) -> usize {
    let listed = whole_frame_found(terminal, "the large drawer's rows", |screen| {
        let large = support::drawer::large(screen)?;
        let lit = support::drawer::highlighted(terminal, &large);
        (!large.rows.is_empty() && lit.len() <= 1).then_some(lit)
    });
    if let [row] = listed[..] {
        return row;
    }
    terminal.send("\x1b[B").unwrap();
    whole_frame_found(terminal, "the large drawer's highlight", |screen| {
        let large = support::drawer::large(screen)?;
        match support::drawer::highlighted(terminal, &large)[..] {
            [row] => Some(row),
            _ => None,
        }
    })
}

/// Waits until the large drawer highlights host row `row` alone.
fn highlight_at(terminal: &Terminal, row: usize) {
    whole_frame_shows(terminal, "the highlight", |_| {
        highlighted_rows(terminal) == [row]
    });
}

/// Waits until the echoing recorder's row shows `typed` after its RAW.
/// The daemon answers each input before the session can echo it, so every
/// input the echo shows is answered.
fn echoed(terminal: &Terminal, typed: &str) {
    let row = format!("RAW{typed}");
    whole_frame_shows(terminal, &format!("the echoed {typed}"), |screen| {
        screen
            .lines()
            .nth(1)
            .is_some_and(|line| line.starts_with(&row))
    });
}

/// COM-03 (Monitor, queue-full case) and COM-04 (Monitor, chunking): with
/// two-byte chunks and room for three outstanding operations, once every
/// earlier operation is answered (a typed z is echoed) and while the
/// session's daemon is stopped, nine typed bytes are submitted as ab, cd
/// and ef, and the fourth chunk does not fit: the top row says that its
/// three bytes and those after them (ghi) were not sent and that earlier
/// input was accepted. Once the daemon resumes, the session has received exactly
/// zabcdef, nothing is replayed, and typing once ef is answered (echoed)
/// reaches it.
#[test]
fn a_full_input_queue_is_shown_and_only_accepted_input_arrives() {
    const WIDE: u16 = 250;
    let package = Package::new();
    without_first_run_toast(&package);
    // ab, cd and ef stay unanswered while the daemon is stopped, and an
    // operation past `deadlines.operation_ms` fails the connection: the
    // deadline must outlast the test's steps until it resumes the daemon,
    // even on a loaded host. The operations a newly ready controller
    // submits by itself, such as Focus, leave room for the z typed to wait
    // for their answers.
    limits_config(
        &package,
        serde_json::json!({
            "transfer": {"chunk_bytes": 2},
            "queues": {"operations": 3},
            "deadlines": {"operation_ms": 120_000},
        }),
    );
    kept(&package, &echoing_recorder("Keys"), "finish");
    let daemon = package.metadata().daemon_pid;
    let mut terminal = outer_sized(&package, "c2 monitor", WIDE);
    record(&mut terminal, "Keys", WIDE);
    terminal.send("z").unwrap();
    echoed(&terminal, "z");
    let monitor = monitor_process(&package).0;
    stop(daemon as i32);
    read_alone(&mut terminal, monitor, b"abcdefghi");
    shows_row(
        &mut terminal,
        "Input not sent (3 bytes; earlier input was accepted): queue_full: the request does not fit",
    );
    kill(Pid::from_raw(daemon as i32), Signal::SIGCONT).unwrap();
    received(&package, b"zabcdef");
    // The daemon answers ef before writing it, but the session can read it
    // before the monitor's client has that answer, and until then the queue
    // is still full: j waits for the echo, which follows the answer.
    echoed(&terminal, "zabcdef");
    terminal.send("j").unwrap();
    received(&package, b"zabcdefj");
    terminal.send("\x1dx").unwrap();
    // Its wide frames can outgrow the oracle's recent bytes, so only the
    // title itself is checked.
    support::assert_released(&package, &mut terminal, 0);
    assert_eq!(terminal.title().as_deref(), Some(TITLE));
    finish_sessions(&package, "finish");
    package.assert_clean();
}

/// Spec #73 exit (owner decision on #109): input accepted before prefix+x
/// holds shutdown only until it is answered or `deadlines.operation_ms`
/// passes, inside `deadlines.shutdown_ms` (owner decision on #118).
/// EXT-02 and EXT-04 (Monitor, Fault; #118): with the session's daemon
/// stopped, a key read with prefix+x is never answered, so its ten-second
/// operation deadline fails the client's connection during the twelve-second
/// shutdown, with no Leave confirmed: the monitor releases the host and
/// clears it within the deadlines (and a few seconds' margin for the host's
/// release), well before the test's own bound, then exits with the climon2
/// error code and one diagnostic naming the session and why, never status
/// 0. The operation deadline also bounds every operation before the daemon
/// stops, Acquire, Ready and Focus among them, so it is long enough for a
/// loaded host to answer those.
///
/// With test hooks no real time passes on either deadline (#1608): the
/// shutdown's clock stands still short of its deadline, and the test moves
/// the client's clock on a second at a time, as real time would, until the
/// monitor ends, so only the operation deadline can end the wait. A
/// release archive has no such clocks: there the scenario only waits for
/// the exit, and its real-time bound belongs to the release-timing suite
/// (#1820).
#[test]
fn a_stuck_session_cannot_hold_exit_beyond_the_operation_deadline() {
    let package = Package::new();
    without_first_run_toast(&package);
    limits_config(
        &package,
        serde_json::json!({"deadlines": {"operation_ms": 10_000, "shutdown_ms": 12_000}}),
    );
    let id = kept(&package, &recorder("Keys"), "finish");
    let daemon = package.metadata().daemon_pid as i32;
    let shutdown = package.isolation.home().join("shutdown-clock");
    let hooked = (!archive()).then(|| StillClock::stopped(shutdown.clone()));
    let hook = format!("CLIMON2_MONITOR_SHUTDOWN_CLOCK={}", quote(&shutdown));
    let mut terminal = outer(&package, &format!("{hook} c2 monitor"));
    record(&mut terminal, "Keys", COLS);
    let monitor = monitor_process(&package).0;
    stop(daemon);
    climon2_test_term::release_timing::mark("stuck exit asked");
    read_alone(&mut terminal, monitor, b"k\x1dx");
    if hooked.is_some() {
        let mut client = 0;
        give_up::wait_for("the exit at the operation deadline", || {
            if contains(&terminal.received(), DONE) {
                return Some(());
            }
            client += 1000;
            package.client_clock().set(client);
            None
        });
    } else {
        // The release-timing suite holds the exit to under 17 s between
        // these marks (#1820).
        terminal.wait_for_bytes(DONE).unwrap();
        climon2_test_term::release_timing::mark("stuck exited");
    }
    kill(Pid::from_raw(daemon), Signal::SIGCONT).unwrap();
    // Whether the client sent its Leave before the operation deadline failed
    // it depends on scheduling (release builds usually do): either way the
    // departure is unconfirmed, and the diagnostic says which evidence is
    // missing.
    let leave = ["", "Leave unconfirmed, "]
        [usize::from(written(&mut terminal).contains(": Leave unconfirmed, client failed"))];
    assert_diagnosed_after_release(
        &mut terminal,
        &format!(
            "climon2: error: monitor shutdown unconfirmed: session {id}: {leave}client \
             failed: timeout: the session daemon did not answer in time (logs: "
        ),
    );
    assert_released(&package, &mut terminal, 125);
    finish_sessions(&package, "finish");
    package.assert_clean();
}

/// The take control screen (#110), as the client executable words
/// it, once another client took control; while no other client is known to
/// have taken it, it says only that the monitor does not control it
/// (#400).
const VIEWED_ELSEWHERE: &str = "This session is being viewed elsewhere.";
const NOT_CONTROLLED_HERE: &str = "This session is not controlled here.";
const NO_CONTENT: &str = "No terminal content is available.";
const NOT_CONTROLLING: &str = "Not controlling";

/// Bash for a session the #110 scenarios watch. It reports `working`
/// ([`working`]), titles its session
/// `title`, puts its terminal in raw mode without echo, appends every byte
/// it receives to `$HOME/<title>.got` and says `RAW`. Until `$HOME/finish`
/// exists it appends each new `stty size` to `$HOME/<title>.sizes` (with
/// [`sized`]'s probe) and writes it on its second row as `SIZE <rows>
/// <cols>`, leaving the cursor where it was; it retitles itself whenever
/// `$HOME/<title>.title` holds a new title, reports the root OSC 7501 state
/// `$HOME/<title>.state` holds whenever it changes, says ` SAID` once
/// `$HOME/<title>.say` exists, and writes, then removes, whatever
/// `$HOME/<title>.mode` holds ([`set_modes`]).
fn watched(title: &str) -> String {
    working(&format!(
        "printf '\\033]2;{title}\\007'; stty raw -echo; cat </dev/tty >\"$HOME/{title}.got\" & printf RAW; \
         p=; t=; o=; w=; \
         until [ -e \"$HOME/finish\" ]; do \
         q=; [ -e \"$HOME/{title}.probe\" ] && q=1; \
         s=$(stty size); if [ \"$s\" != \"$p\" ]; then echo \"$s\" >> \"$HOME/{title}.sizes\"; p=$s; \
         printf '\\x1b7\\033[2;1HSIZE %s\\033[K\\x1b8' \"$s\"; fi; \
         n=$(cat \"$HOME/{title}.title\" 2>/dev/null); \
         if [ \"$n\" != \"$t\" ]; then printf '\\033]2;%s\\007' \"$n\"; t=$n; fi; \
         r=$(cat \"$HOME/{title}.state\" 2>/dev/null); \
         if [ -n \"$r\" ] && [ \"$r\" != \"$w\" ]; then printf '\\033]7501;state=%s\\033\\\\' \"$r\"; w=$r; fi; \
         if [ -e \"$HOME/{title}.say\" ] && [ -z \"$o\" ]; then printf ' SAID'; o=1; fi; \
         if [ -e \"$HOME/{title}.mode\" ]; then cat \"$HOME/{title}.mode\"; rm \"$HOME/{title}.mode\"; fi; \
         [ -n \"$q\" ] && mv \"$HOME/{title}.probe\" \"$HOME/{title}.probed\"; \
         sleep 0.05; done; kill $!"
    ))
}

/// Has the [`watched`] session `title` retitle itself `new`.
fn retitle(package: &Package, title: &str, new: &str) {
    let home = package.isolation.home();
    let staged = home.join(format!("{title}.title.new"));
    fs::write(&staged, new).unwrap();
    fs::rename(staged, home.join(format!("{title}.title"))).unwrap();
}

/// Has the [`watched`] session `title` say ` SAID`.
/// Makes the [`watched`] session `title` report the root OSC 7501 `state`.
fn report_state(package: &Package, title: &str, state: &str) {
    let home = package.isolation.home();
    let staged = home.join(format!("{title}.state.new"));
    fs::write(&staged, state).unwrap();
    fs::rename(staged, home.join(format!("{title}.state"))).unwrap();
}

/// Waits until the open large drawer lists `label` with `status`, whatever
/// the status column's width.
fn listed_with(terminal: &Terminal, status: &str, label: &str) {
    let row = format!("{status} {label}");
    whole_frame_shows(terminal, &row, |screen| listed_row(screen, &row));
}

fn say(package: &Package, title: &str) {
    fs::write(package.isolation.home().join(format!("{title}.say")), b"").unwrap();
}

/// Waits until the [`watched`] session `title` has received exactly
/// `expected`.
fn received_by(package: &Package, title: &str, expected: &[u8]) {
    let path = package.isolation.home().join(format!("{title}.got"));
    let got = || fs::read(&path).unwrap_or_default();
    if give_up::poll_for(|| (got() == expected).then_some(())).is_none() {
        panic!(
            "{title} received {:?}, not {:?}",
            got().escape_ascii().to_string(),
            expected.escape_ascii().to_string()
        );
    }
}

/// Waits until a whole frame shows the [`watched`] session `label`
/// controlled with input open at `size`: its top row says Controlling and
/// its canvas shows the `SIZE` line the session wrote once resized to
/// `size`. That line follows the restoration the resize brought, which the
/// canvas shows only once applied, and Controlling means its Ready was
/// accepted, so the frame shows the restoration and keys typed now reach
/// the session.
fn ready_at(terminal: &mut Terminal, label: &str, status: &str, size: &str) {
    ready_on(terminal, COLS, (label, status), size);
}

/// [`ready_at`] on a host `cols` wide.
fn ready_on(terminal: &mut Terminal, cols: u16, (label, status): (&str, &str), size: &str) {
    let top = session_top_row(
        usize::from(cols),
        label,
        &[status, CONTROLLING, SESSIONS_HINT],
    );
    let line = format!("SIZE {size}");
    whole_frame_shows(terminal, &line, |screen| {
        let mut rows = screen.lines();
        rows.next() == Some(top.as_str()) && rows.nth(1).is_some_and(|row| row.starts_with(&line))
    });
}

/// Waits until a whole frame's second row starts with `text`: the
/// selected session's first row.
fn first_row_starts(terminal: &Terminal, text: &str) {
    whole_frame_shows(terminal, text, |screen| {
        screen
            .lines()
            .nth(1)
            .is_some_and(|row| row.starts_with(text))
    });
}

/// KEY-05 (Monitor; owner's decision of 2026-12-25): prefix `Down` selects
/// the next session in the list's order and, on the last, goes round to the
/// first; prefix `Up` goes the other way. The session gone round to is
/// controlled, and is the one typed keys reach.
#[test]
fn key_05_next_and_previous_session_go_round_at_the_ends() {
    const NEXT: &str = "\x1d\x1b[B";
    const PREVIOUS: &str = "\x1d\x1b[A";
    let package = Package::new();
    without_first_run_toast(&package);
    // Idle sessions sort newest created first: Gamma, Beta, Alpha.
    for title in ["Alpha", "Beta", "Gamma"] {
        kept(&package, &watched(title), "finish");
    }
    let mut terminal = outer(&package, "c2 monitor");
    let controls = |terminal: &Terminal, label: &str| {
        whole_frame_shows(terminal, &format!("{label} controlled"), |screen| {
            let top = screen.lines().next().unwrap_or_default();
            top.contains(label) && top.contains(CONTROLLING)
        });
    };
    controls(&terminal, "Gamma");
    let steps = [
        (NEXT, "Beta"),
        (NEXT, "Alpha"),
        (NEXT, "Gamma"),
        (PREVIOUS, "Alpha"),
        (PREVIOUS, "Beta"),
    ];
    for (keys, label) in steps {
        terminal.send(keys).unwrap();
        controls(&terminal, label);
    }
    terminal.send("k").unwrap();
    received_by(&package, "Beta", b"k");
    terminal.send("\x1dx").unwrap();
    assert_released(&package, &mut terminal, 0);
    for title in ["Alpha", "Gamma"] {
        received_by(&package, title, b"");
    }
    finish_sessions(&package, "finish");
    package.assert_clean();
}

/// The `c2 list` state of the session whose arguments contain `text`, once
/// it is `expected`.
fn listed_as(package: &Package, text: &str, expected: &Value) {
    let state = || listed(package, text)["state"].clone();
    if give_up::poll_for(|| (state() == *expected).then_some(())).is_none() {
        panic!("{text} is {}, not {expected}", state());
    }
}

/// The daemon process of session `id`, from its metadata.
fn daemon_of(package: &Package, id: &str) -> i32 {
    let path = package
        .isolation
        .climon2_home()
        .join("sessions")
        .join(format!("{id}.pty"));
    let metadata: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    i32::try_from(metadata["daemon_pid"].as_i64().unwrap()).unwrap()
}

/// `c2 attach` to the [`watched`] session `id` on its own host, once it is
/// ready: keys typed then reach the session. Its grant resizes the session
/// to the host, and the session writes that size only after the
/// restoration's snapshot, so the line arrives as live output, which the
/// client shows only after its restoration ended.
fn attach(package: &Package, id: &str) -> Terminal {
    let mut attach = package.command("c2");
    attach.args(["attach", id]);
    let mut attach = Terminal::spawn(attach, ROWS, COLS).unwrap();
    attached_ready(&mut attach);
    attach
}

/// Waits until the attached client `attach`, granted control on its own
/// host, shows the [`watched`] session's `SIZE` line for that host: live
/// output, as the session was another size before the grant.
fn attached_ready(attach: &mut Terminal) {
    let line = format!("SIZE {ROWS} {COLS}");
    attach
        .wait_for_screen(|screen| {
            let mut rows = screen.lines();
            rows.next().is_some_and(|row| row.starts_with("RAW"))
                && rows.next().is_some_and(|row| row.starts_with(&line))
        })
        .unwrap();
}

/// Waits until the attached client `attach`, after its take control screen, shows
/// the [`watched`] session again: a grant's restoration, painted.
fn restored(attach: &mut Terminal) {
    attach
        .wait_for_screen(|screen| screen.starts_with("RAW") && !screen.contains(VIEWED_ELSEWHERE))
        .unwrap();
}

/// Detaches the attached client `attach`, which exits 0.
fn detach(mut attach: Terminal) {
    attach.send("\x1dd").unwrap();
    assert_eq!(attach.wait_exit().unwrap(), 0);
}

/// The whole host showing `label`'s session revoked: its top row not
/// controlling, and only the take control screen, never its cached output.
fn take_control_screen(label: &str, status: &str) -> String {
    let top = session_top_row(
        usize::from(COLS),
        label,
        &[status, NOT_CONTROLLING, SESSIONS_HINT],
    );
    centred_below(&top, ROWS, COLS, &[VIEWED_ELSEWHERE])
}

/// CTL-02 (Monitor), CTL-03 (Monitor), CTL-05 (Monitor: background and
/// revoked), DSC-05 (Monitor: revocation) and INP-01 (Monitor: takeover):
/// Alpha, the first to appear after an empty start, is the initial
/// selection (#266); explicitly selecting
/// Beta then yields Alpha (ADR 0019), which its daemon reports with no
/// attachment, and typed keys reach only the selected session. Alpha's
/// title updates while it is yielded, under the large drawer, and switching
/// back takes control of Alpha again. When another client attaches,
/// the last acquisition wins: the selection stays on Alpha, which shows
/// only the take control screen, never its cached output;
/// typed keys and a host resize reach no session, the take-control key does
/// nothing in the large drawer or the key introduction, Alpha's title still
/// updates, and the monitor never takes control back by itself. The
/// take-control key then acquires Alpha and is consumed; once the monitor
/// controls Alpha it is ordinary input. Beta, yielded meanwhile, then
/// receives only what is typed once it is selected again.
#[test]
fn a_revoked_selection_shows_only_the_take_control_screen_until_the_take_control_key() {
    let package = Package::new();
    without_first_run_toast(&package);
    // After an empty start Alpha, the first to appear, is the initial
    // selection; Beta comes after it.
    let mut terminal = outer(&package, "c2 monitor");
    opened(&mut terminal);
    let alpha = kept(&package, &watched("Alpha"), "finish");
    top_row_is(&mut terminal, &controlled("Alpha", RUNNING));
    kept(&package, &watched("Beta"), "finish");
    first_row_starts(&terminal, "RAW");
    terminal.send("a").unwrap();
    received_by(&package, "Alpha", b"a");
    // Rows, both Running: Beta, newer, then Alpha.
    terminal.send("\x07").unwrap();
    listed_with(&terminal, RUNNING, "Beta");
    enter_on(&mut terminal, "Beta");
    top_row_is(&mut terminal, &controlled("Beta", RUNNING));
    first_row_starts(&terminal, "RAW");
    terminal.send("b").unwrap();
    received_by(&package, "Beta", b"b");
    let yielded =
        serde_json::json!({"lifecycle": "detached", "attachments": 0, "controlled": false});
    listed_as(&package, "Alpha", &yielded);

    terminal.send("\x07").unwrap();
    shows_row(&mut terminal, &format!("║{RUNNING} Alpha"));
    retitle(&package, "Alpha", "Alpha background");
    shows_row(&mut terminal, &format!("║{RUNNING} Alpha background"));
    enter_on(&mut terminal, "Alpha background");
    top_row_is(&mut terminal, &controlled("Alpha background", RUNNING));
    first_row_starts(&terminal, "RAW");
    terminal.send("c").unwrap();
    received_by(&package, "Alpha", b"ac");

    let mut other = attach(&package, &alpha);
    shows(
        &mut terminal,
        &take_control_screen("Alpha background", RUNNING),
    );
    assert!(!terminal.cursor().visible);
    terminal.send("x").unwrap();
    terminal.resize(40, 100).unwrap();
    let wide = session_top_row(
        100,
        "Alpha background",
        &[RUNNING, NOT_CONTROLLING, SESSIONS_HINT],
    );
    shows(
        &mut terminal,
        &centred_below(&wide, 40, 100, &[VIEWED_ELSEWHERE]),
    );
    terminal.resize(ROWS, COLS).unwrap();
    shows(
        &mut terminal,
        &take_control_screen("Alpha background", RUNNING),
    );
    // Alpha was sized for the monitor, then for the attached client; Beta
    // only for the monitor.
    assert_eq!(
        settled_sizes(&package, "Alpha"),
        ["24 80", "29 120", "30 120"]
    );
    assert_eq!(settled_sizes(&package, "Beta"), ["24 80", "29 120"]);

    terminal.send("\x07").unwrap();
    shows_row(&mut terminal, &format!("║{RUNNING} Alpha background"));
    terminal.send("t").unwrap();
    terminal.send(ESCAPE).unwrap();
    drawer_closed(&terminal);
    terminal.send("\x02").unwrap();
    terminal.wait_for_text(" key bindings ").unwrap();
    terminal.send("t").unwrap();
    terminal.send(ESCAPE).unwrap();
    retitle(&package, "Alpha", "Alpha revoked");
    shows(
        &mut terminal,
        &take_control_screen("Alpha revoked", RUNNING),
    );
    assert!(
        !other.screen().contains(VIEWED_ELSEWHERE),
        "{}",
        other.screen()
    );

    terminal.send("t").unwrap();
    other.wait_for_text(VIEWED_ELSEWHERE).unwrap();
    // The attached client sized Alpha 30 by 120; the grant's resize brings
    // it back, and its restoration.
    ready_at(&mut terminal, "Alpha revoked", RUNNING, "29 120");
    terminal.send("td").unwrap();
    received_by(&package, "Alpha", b"actd");
    // Beta, yielded all along, received nothing more: once selected and
    // taken again, what it receives next follows anything sent before.
    terminal.send("\x07").unwrap();
    enter_on(&mut terminal, "Beta");
    top_row_is(&mut terminal, &controlled("Beta", RUNNING));
    first_row_starts(&terminal, "RAW");
    terminal.send("e").unwrap();
    received_by(&package, "Beta", b"be");
    terminal.send("\x1dx").unwrap();
    // Its many frames can outgrow the oracle's recent bytes, so only the
    // title itself is checked.
    support::assert_released(&package, &mut terminal, 0);
    assert_eq!(terminal.title().as_deref(), Some(TITLE));
    // Leaving Alpha for Beta yielded it, which handed Alpha back to the
    // attached client, whose grant resized it back to that client's host.
    attached_ready(&mut other);
    detach(other);
    finish_sessions(&package, "finish");
    package.assert_clean();
}

/// Without the key introduction, with `client.take_control_key` set to
/// `key`.
fn with_take_control_key(package: &Package, key: Value) {
    without_first_run_toast(package);
    let path = config_file(package);
    let mut config: Value = serde_json::to_value(
        fs::read_to_string(&path)
            .unwrap()
            .parse::<toml::Table>()
            .unwrap(),
    )
    .unwrap();
    config["client"] = json!({ "take_control_key": key });
    fs::write(path, toml_text(&config)).unwrap();
}

/// Starts the monitor and Alpha, its initial selection, then attaches
/// another client to Alpha, which takes it over: the monitor shows the
/// take control screen. Returns the monitor's host and the
/// attached client.
fn taken_over(package: &Package) -> (Terminal, Terminal) {
    let mut terminal = outer(package, "c2 monitor");
    opened(&mut terminal);
    let alpha = kept(package, &watched("Alpha"), "finish");
    top_row_is(&mut terminal, &controlled("Alpha", RUNNING));
    first_row_starts(&terminal, "RAW");
    let other = attach(package, &alpha);
    let top = session_top_row(
        usize::from(COLS),
        "Alpha",
        &[RUNNING, NOT_CONTROLLING, SESSIONS_HINT],
    );
    shows(
        &mut terminal,
        &centred_below(&top, ROWS, COLS, &[VIEWED_ELSEWHERE]),
    );
    (terminal, other)
}

/// Exits the monitor, which hands Alpha back to the attached client
/// `other`, then detaches it and ends the sessions.
fn leave_taken_over(package: &Package, mut terminal: Terminal, mut other: Terminal) {
    terminal.send("\x1dx").unwrap();
    support::assert_released(package, &mut terminal, 0);
    attached_ready(&mut other);
    detach(other);
    finish_sessions(package, "finish");
    package.assert_clean();
}

/// #187, INP-01 (Monitor: takeover): on the take control screen the configured
/// take-control key, here Ctrl+B, acts. T, the default, is then an ordinary
/// key, which reaches no session while the monitor does not control it;
/// Ctrl+B takes control back and the session's content returns.
#[test]
fn the_configured_take_control_key_takes_control_back() {
    let package = Package::new();
    with_take_control_key(&package, json!("Ctrl+B"));
    let (mut terminal, mut other) = taken_over(&package);
    terminal.send("t").unwrap();
    terminal.send("\x02").unwrap();
    other.wait_for_text(VIEWED_ELSEWHERE).unwrap();
    ready_at(&mut terminal, "Alpha", RUNNING, "29 120");
    terminal.send("k").unwrap();
    received_by(&package, "Alpha", b"k");
    leave_taken_over(&package, terminal, other);
}

/// CTL-03 (Monitor, status-value case, moved from #107 to #266 by the
/// owner): a session's effective status keeps updating in the monitor
/// whatever its role, on any clock: each session reports `working` at
/// start, then what the test makes it report. Alpha, the initial selection
/// after an empty start, keeps control in the background once Beta is
/// selected, and its row turns Needs attention when it reports `idle`;
/// Beta's row, its canvas covered by the open large drawer, turns Needs
/// attention when Beta reports `idle`; cancelling the large drawer back to Beta
/// acknowledges it once ready (SEL-03, STA-08; #114), so its top row turns
/// Acknowledged. After another client's attach takes Alpha over and
/// acknowledges its attention, its revoked row turns Acknowledged, then
/// Needs attention again when Alpha reports `done`.
#[test]
fn status_keeps_updating_for_background_covered_and_revoked_rows() {
    let package = Package::new();
    without_first_run_toast(&package);
    let mut terminal = outer(&package, "c2 monitor");
    opened(&mut terminal);
    let alpha = kept(&package, &watched("Alpha"), "finish");
    ready_at(&mut terminal, "Alpha", RUNNING, "29 120");
    kept(&package, &watched("Beta"), "finish");
    terminal.send("\x07").unwrap();
    listed_with(&terminal, RUNNING, "Beta");
    enter_on(&mut terminal, "Beta");
    ready_at(&mut terminal, "Beta", RUNNING, "29 120");

    report_state(&package, "Alpha", "idle");
    terminal.send("\x07").unwrap();
    listed_with(&terminal, "Needs attention", "Alpha");
    report_state(&package, "Beta", "idle");
    listed_with(&terminal, "Needs attention", "Beta");
    terminal.send(ESCAPE).unwrap();
    drawer_closed(&terminal);
    ready_at(&mut terminal, "Beta", "Acknowledged", "29 120");

    // Ready on its own host once Alpha, resized for it, says so live; its
    // attach acknowledged Alpha's pending attention (#102).
    let other = attach(&package, &alpha);
    terminal.send("\x07").unwrap();
    listed_with(&terminal, "Acknowledged", "Alpha");
    report_state(&package, "Alpha", "done");
    listed_with(&terminal, "Needs attention", "Alpha");
    terminal.send("\x1dx").unwrap();
    support::assert_released(&package, &mut terminal, 0);
    assert_eq!(terminal.title().as_deref(), Some(TITLE));
    detach(other);
    finish_sessions(&package, "finish");
    package.assert_clean();
}

/// DSC-01 (Monitor, bounded collection; uncertainty explicit), the owner's
/// decisions of 2026-11-16 and spec #73 initial selection, with fake
/// daemons and one start slot: Held never completes its client's Open, so
/// Slow waits for the slot. While both start the body shows the startup
/// progress, `Connecting to 2 sessions (0 ready)`; at `deadlines.start_ms`
/// collection ends without them, selecting nothing, and the body says
/// discovery is incomplete while a late session still starts, also in the
/// top row's error slot once a row is selected (owner decision on #266,
/// 2026-11-16). Once Slow's
/// Initial metadata reports its status, it is the first eligible row and
/// becomes the one-time initial selection, acquired. Had the user selected
/// a row meanwhile, even read-only, Slow would not be selected by it: here
/// the user selects Slow itself while it still starts, and the monitor takes
/// control of it once its client opens, with no key pressed (#1963). Slow's Open stays unanswered until the test
/// releases it, so Slow is the late session whatever the host's speed;
/// Held's client fails at its own start deadline soon after collection
/// ends, and its row then shows that failure instead. Its passive retry
/// (#116) waits beyond the test: a retried start still under way at prefix+x
/// would fail at its deadline during shutdown and fail the exit, however
/// slowly the test reaches prefix+x.
#[test]
fn a_late_session_ends_collection_at_its_deadline_and_is_selected_once_eligible() {
    // Wide enough for the late note beside the held row's label.
    const WIDE: u16 = 200;
    let held = fake_id(0xd1);
    for explicit in [false, true] {
        let package = Package::new();
        without_first_run_toast(&package);
        // Slow's client starts only once Held's fails at its own start
        // deadline, about when collection ends, and then has one more
        // deadline to receive Slow's Initial metadata: the test's steps
        // between seeing the late note and releasing Slow must fit in it,
        // even on a loaded host.
        limits_config(
            &package,
            serde_json::json!({
                "scheduling": {"starts": 1},
                "deadlines": {"start_ms": 10_000, "operation_ms": 120_000},
                "retry": {"initial_ms": 120_000, "cap_ms": 120_000},
            }),
        );
        let go = package.isolation.home().join("slow.go");
        let ear = Ear::default();
        let slow_id = fake_id(0xd2);
        let slow = serving(vec![
            Act::Await(go.clone()),
            opened_with(true),
            initial_metadata("Slow", Some(wire_status("idle", &utc(1))), None),
        ]);
        let daemons = [
            FakeDaemon::start(
                &package,
                held,
                "2026-01-01T00:00:02.000Z",
                Answer::Held(held),
                &ear,
            ),
            FakeDaemon::start(&package, slow_id, "2026-01-01T00:00:01.000Z", slow, &ear),
        ];
        let mut terminal = outer_sized(&package, "c2 monitor", WIDE);
        shows(
            &mut terminal,
            &empty_monitor(ROWS, WIDE, &["Connecting to 2 sessions (0 ready)"]),
        );
        let late = "Discovery incomplete: some sessions are still starting";
        shows(
            &mut terminal,
            &empty_monitor(ROWS, WIDE, &["No session selected.", late]),
        );
        // Held's start began while the clients' clock stood at its origin:
        // moved past its start deadline, Held's client fails (#1608).
        package.client_clock().set(10_001);
        if explicit {
            terminal.send("\x07").unwrap();
            // Once Held's client has failed the rows keep their order.
            listed_with(&terminal, "Unavailable", &format!("fake {held}"));
            enter_on(&mut terminal, slow_id);
            // With a row selected, the top row's error slot says it.
            let noted = format!("   {late}");
            let label = format!("fake {slow_id}");
            whole_frame_shows(&terminal, &noted, |screen| {
                screen.starts_with(&label)
                    && screen
                        .lines()
                        .next()
                        .is_some_and(|top| top.contains(&noted))
            });
        }
        fs::write(&go, b"").unwrap();
        if explicit {
            terminal.send("\x07").unwrap();
            listed_with(&terminal, STATUS, "Slow");
            terminal.send(ESCAPE).unwrap();
            drawer_closed(&terminal);
            // Selected by the user while it started: acquired as it opened.
            let top = session_top_row(
                usize::from(WIDE),
                "Slow",
                &[STATUS, "Acquiring", SESSIONS_HINT],
            );
            top_row_is(&mut terminal, &top);
        } else {
            let top = session_top_row(
                usize::from(WIDE),
                "Slow",
                &[STATUS, "Acquiring", SESSIONS_HINT],
            );
            shows(&mut terminal, &centred_below(&top, ROWS, WIDE, &[]));
        }
        terminal.send("\x1dx").unwrap();
        // Its wide frames can outgrow the oracle's recent bytes, so only the
        // title itself is checked.
        support::assert_released(&package, &mut terminal, 0);
        assert_eq!(terminal.title().as_deref(), Some(TITLE));
        drop(daemons);
        package.assert_clean();
    }
}

/// The status bar's slots after the label: `status`, `control` and the key
/// mode, Direct (#855).
fn bar_slots(status: &str, control: &str) -> String {
    let bar = support::status_bar(200, "", [status, control, "Direct"], None, None);
    bar.trim_end().to_owned() + "  "
}

/// Waits until a whole frame shows `lines` centred below a top row whose
/// slots read `status` and `control`.
fn read_only_shows(terminal: &Terminal, status: &str, control: &str, lines: &[&str]) {
    let expected = centred_below("", ROWS, COLS, lines);
    let slots = bar_slots(status, control);
    whole_frame_shows(terminal, &expected, |screen| {
        let (top, below) = screen.split_once('\n').unwrap();
        // A label as wide as the bar leaves no room for the slots (#855).
        let filled = !top.contains("   ");
        let slotted = top.contains(&slots) && top.ends_with(SESSIONS_HINT);
        (slotted || filled) && below == &expected[1..]
    });
}

/// Spec #73 Enter on unconnected rows (derived scenarios) and CTL-05
/// (Monitor: unavailable): with one start slot held by a fake daemon that
/// never completes its client's Open, Enter on an Unavailable row with no
/// client (its daemon stopped) and then on a Starting row selects each
/// read-only: no terminal content, its condition, nothing acquired, and
/// typed keys reach no session, not even the one the monitor controlled
/// before. Once the Starting row's client connects, the monitor takes
/// control of it with no key pressed (#1963).
#[test]
fn enter_selects_starting_and_unavailable_rows_read_only_until_their_client_opens() {
    const HELD: &str = "0d5c0000-0000-4000-8000-0000000000c1";
    let package = Package::new();
    without_first_run_toast(&package);
    limits_config(
        &package,
        serde_json::json!({"scheduling": {"starts": 1}, "deadlines": {"start_ms": 120_000}}),
    );
    kept(&package, &watched("Alpha"), "finish");
    let paused = kept(&package, &watched("Paused"), "finish");
    let paused = daemon_of(&package, &paused);
    stop(paused);
    let mut terminal = outer(&package, "c2 monitor");
    terminal.send("\x07").unwrap();
    // A stopped daemon never answers the probe's hello: no client.
    terminal.send("Paused").unwrap();
    whole_frame_shows(&terminal, "Paused unavailable", |screen| {
        drawer_row(screen, |row| row.starts_with("Unavailable /bin/bash"))
    });
    terminal.send(ESCAPE).unwrap();
    drawer_closed(&terminal);
    // Initial selection acquires Alpha, the one connected row (#266).
    top_row_is(&mut terminal, &controlled("Alpha", RUNNING));
    terminal.send("a").unwrap();
    received_by(&package, "Alpha", b"a");

    let ear = Ear::default();
    let held = FakeDaemon::start(
        &package,
        HELD,
        "2099-01-01T00:00:00.000Z",
        Answer::Held(HELD),
        &ear,
    );
    terminal.send("\x07").unwrap();
    shows_row(&mut terminal, &format!("║Starting fake {HELD}"));
    // Reopened, the large drawer highlights the selected session, Alpha.
    terminal.send(ESCAPE).unwrap();
    drawer_closed(&terminal);
    kept(&package, &watched("Slow"), "finish");
    terminal.send("\x07").unwrap();
    terminal.send("Slow").unwrap();
    whole_frame_shows(&terminal, "Slow starting", |screen| {
        drawer_row(screen, |row| row.starts_with("Starting /bin/bash"))
    });
    terminal.send("\x7f".repeat(4)).unwrap();
    searching(&terminal, "");
    // Rows: Alpha, then the not-connected rows by entry, newest first:
    // Slow, the held fake, Paused. The list cuts the command lines that
    // label Slow and Paused before their names, and any search for those
    // names matches both, so the highlight moves to them by position.
    lists_count(&terminal, 4);
    highlight_row(&mut terminal, FIRST + 3);
    terminal.send("\r").unwrap();
    read_only_shows(&terminal, "Unavailable", "", &[NO_CONTENT, "Unavailable"]);
    terminal.send("k").unwrap();
    terminal.send("\x07").unwrap();
    lists_count(&terminal, 4);
    highlight_row(&mut terminal, FIRST + 1);
    terminal.send("\r").unwrap();
    read_only_shows(&terminal, "Starting", "", &[NO_CONTENT, "Starting"]);
    terminal.send("kt").unwrap();
    // Keys are handled in order, so once the drawer opens, `t` was handled
    // while Slow was still starting. Only then may Slow connect: a key
    // handled after that could reach it (#1205).
    terminal.send("\x07").unwrap();
    lists_count(&terminal, 4);
    terminal.send(ESCAPE).unwrap();
    drawer_closed(&terminal);

    drop(held);
    top_row_is(&mut terminal, &controlled("Slow", RUNNING));
    ready_at(&mut terminal, "Slow", RUNNING, "29 120");
    // The keys typed before reached no session.
    terminal.send("s").unwrap();
    received_by(&package, "Slow", b"s");

    kill(Pid::from_raw(paused), Signal::SIGCONT).unwrap();
    terminal.send("\x07").unwrap();
    // Every session reported `working`; once Paused's resumed daemon is
    // reached too, the rows stay put.
    for label in ["Slow", "Paused", "Alpha"] {
        listed_with(&terminal, RUNNING, label);
    }
    // Alpha was yielded, so its keys go once control of it is back.
    enter_on(&mut terminal, "Alpha");
    ready_at(&mut terminal, "Alpha", RUNNING, "29 120");
    terminal.send("z").unwrap();
    received_by(&package, "Alpha", b"az");
    terminal.send("\x1dx").unwrap();
    // Its many frames can outgrow the oracle's recent bytes, so only the
    // title itself is checked.
    support::assert_released(&package, &mut terminal, 0);
    assert_eq!(terminal.title().as_deref(), Some(TITLE));
    finish_sessions(&package, "finish");
    package.assert_clean();
}

/// CTL-10 (Monitor, Fault; test build only), as CTL-04 stood before
/// ADR 0019: Promoted's daemon withholds `yield-v1`, so the monitor cannot
/// yield it. When the only attached client of a session detaches,
/// the daemon promotes the monitor's passive client. The monitor applies
/// that restoration and keeps the model live in the background without
/// selecting the session, resizing it or sending it input: the selection
/// stays where it was and typed keys still reach only it. Enter then finds
/// the session already controlled, so the daemon starts no new
/// restoration, and the model built in the background is painted at once,
/// output written since included; only now is the session resized.
#[test]
fn promotion_keeps_a_background_model_without_selection_resize_or_input() {
    if archive() {
        return;
    }
    let package = Package::new();
    without_first_run_toast(&package);
    // After an empty start Other, the first to appear, is the initial
    // selection; Promoted, attached elsewhere, comes after it.
    let mut terminal = outer(&package, "c2 monitor");
    opened(&mut terminal);
    kept(&package, &watched("Other"), "finish");
    top_row_is(&mut terminal, &controlled("Other", RUNNING));
    let promoted = kept_without_yield(&package, &watched("Promoted"), "finish");
    let other = attach(&package, &promoted);
    terminal.send("\x07").unwrap();
    shows_row(&mut terminal, &format!("║{RUNNING} Promoted"));
    terminal.send(ESCAPE).unwrap();
    drawer_closed(&terminal);

    detach(other);
    let attached =
        serde_json::json!({"lifecycle": "attached", "attachments": 1, "controlled": true});
    listed_as(&package, "Promoted", &attached);
    say(&package, "Promoted");
    terminal.send("o").unwrap();
    received_by(&package, "Other", b"o");
    top_row_is(&mut terminal, &controlled("Other", RUNNING));
    assert_eq!(settled_sizes(&package, "Promoted"), ["24 80", "30 120"]);

    // Rows, both Running: Promoted, newer, then Other.
    terminal.send("\x07").unwrap();
    enter_on(&mut terminal, "Promoted");
    top_row_is(&mut terminal, &controlled("Promoted", RUNNING));
    first_row_starts(&terminal, "RAW SAID");
    sized_to(&package, "Promoted", &["24 80", "30 120", "29 120"]);
    // The resize brings a restoration, which closes input until it is ready.
    ready_at(&mut terminal, "Promoted", RUNNING, "29 120");
    terminal.send("p").unwrap();
    received_by(&package, "Promoted", b"p");
    received_by(&package, "Other", b"o");
    terminal.send("\x1dx").unwrap();
    assert_released(&package, &mut terminal, 0);
    finish_sessions(&package, "finish");
    package.assert_clean();
}

/// The top row's start once Taken's Acquire timed out: its label and the
/// library's timeout.
const TIMED_OUT: &str = "Taken | the session daemon did not answer in time";

/// DSC-05 (Monitor, Fault: failed acquisition and loss): with a session's
/// daemon stopped, Enter selects it and its Acquire times out, which also
/// ends that client. The selection stays on it, showing the failure, and
/// typed keys reach no session (not the one the monitor still controls in
/// the background). The resumed daemon still serves that Acquire, so the
/// client that controls the session loses control and gets it back.
#[test]
fn a_failed_acquisition_keeps_the_selection_and_redirects_no_input() {
    let package = Package::new();
    // Taken's Acquire must time out while every other operation of the
    // monitor's clients is answered: they share one clock, so moving it
    // could time out Alpha's too, and nothing shows when the Acquire is
    // sent to move it just past that one. Its clients keep the system's
    // clock (#1608).
    package.run_client_clock();
    without_first_run_toast(&package);
    // Taken's Acquire times out at the default operation deadline.
    limits_config(&package, json!({"deadlines": {"operation_ms": 5000}}));
    // After an empty start Alpha, the first to appear, is the initial
    // selection; Taken, attached elsewhere, comes after it.
    let mut terminal = outer(&package, "c2 monitor");
    opened(&mut terminal);
    kept(&package, &watched("Alpha"), "finish");
    top_row_is(&mut terminal, &controlled("Alpha", RUNNING));
    let taken = kept(&package, &watched("Taken"), "finish");
    let mut other = attach(&package, &taken);
    answered_before_the_stop(&package, &mut other, "Taken");
    first_row_starts(&terminal, "RAW");
    terminal.send("a").unwrap();
    received_by(&package, "Alpha", b"a");
    // Rows, both Running: Taken, newer, then Alpha.
    terminal.send("\x07").unwrap();
    listed_with(&terminal, RUNNING, "Taken");
    highlight_on(&mut terminal, "Taken");
    let daemon = daemon_of(&package, &taken);
    stop(daemon);
    terminal.send("\r").unwrap();
    whole_frame_shows(&terminal, "the failed acquisition", |screen| {
        let top = screen.lines().next().unwrap_or_default();
        top_says(top, TIMED_OUT)
            && top.contains(&format!("   {:<18}   {:<15}   ", " Disconnected ", ""))
    });
    terminal.send("k").unwrap();
    kill(Pid::from_raw(daemon), Signal::SIGCONT).unwrap();
    // The timeout left the Acquire's outcome indeterminate, not failed: the
    // resumed daemon serves it before it sees that connection closed. The
    // other client loses control to it, then gets control back with a new
    // restoration, which discards keys typed before it ends.
    other.wait_for_bytes(VIEWED_ELSEWHERE.as_bytes()).unwrap();
    restored(&mut other);
    // Live output follows the restoration, so the other client is ready.
    say(&package, "Taken");
    other.wait_for_text("RAW SAID").unwrap();
    assert!(top_says(&terminal.row(0), TIMED_OUT));
    terminal.send("\x07").unwrap();
    // Taken's row may be Disconnected or already retried: its status
    // column's width is not settled here, nor its place. Its retry moves
    // it from below Alpha to above it, so Alpha is found by search, not by
    // moving the highlight (#1063).
    listed_with(&terminal, RUNNING, "Alpha");
    enter_on_found(&mut terminal, "Alpha");
    // Alpha was yielded while Taken was selected, and its text can show
    // before control of it is back: keys typed until then are discarded.
    top_row_is(&mut terminal, &controlled("Alpha", RUNNING));
    first_row_starts(&terminal, "RAW");
    terminal.send("z").unwrap();
    received_by(&package, "Alpha", b"az");
    // What Taken receives from its controller follows anything sent before.
    other.send("t").unwrap();
    received_by(&package, "Taken", b"rt");
    terminal.send("\x1dx").unwrap();
    assert_released(&package, &mut terminal, 0);
    detach(other);
    finish_sessions(&package, "finish");
    package.assert_clean();
}

/// In the open large drawer, types `text` as the search, which must match
/// one row alone, and presses Enter once a whole frame highlights that
/// row. Unlike [`enter_on`], the rows may reorder meanwhile: the search
/// keeps only that row, so Enter cannot land on another.
fn enter_on_found(terminal: &mut Terminal, text: &str) {
    terminal.send(text).unwrap();
    whole_frame_shows(terminal, text, |screen| {
        support::drawer::large(screen).is_some_and(|large| {
            large.search == text
                && large.rows.len() == 1
                && shows_text(&large.rows[0].label, text)
                && support::drawer::highlighted(terminal, &large).len() == 1
        })
    });
    terminal.send("\r").unwrap();
}

/// Waits until the [`watched`] session `title`'s daemon has sent every
/// answer its attached client `other` awaits, so stopping the daemon then
/// leaves none of them due. Once its restoration is shown the client sends
/// Ready, Set viewing and Acknowledge, each bounded by the operation
/// deadline; a loaded daemon may not have answered them yet. The key goes
/// after them on the same connection, and the listing's Hello, read after
/// the key reached the session, is answered only after the turn that read
/// the key has sent its answer and theirs.
fn answered_before_the_stop(package: &Package, other: &mut Terminal, title: &str) {
    other.send("r").unwrap();
    received_by(package, title, b"r");
    let attached = json!({"lifecycle": "attached", "attachments": 1, "controlled": true});
    listed_as(package, title, &attached);
}

/// INP-01 (Monitor: takeover on a too-small host; owner decision on #110,
/// 2026-11-14): the take-control key acquires a revoked selection even on
/// a host under four rows or five columns, where the take control screen cannot
/// show. Nothing is resized while the host is too small; once it has room
/// again the session is resized, painted, and takes input. When the other
/// client takes control back, prefix+x exits from the take control screen (INP-01,
/// the take control screen).
#[test]
fn the_take_control_key_acquires_on_a_too_small_host() {
    let package = Package::new();
    without_first_run_toast(&package);
    let alpha = kept(&package, &watched("Alpha"), "finish");
    let mut terminal = outer(&package, "c2 monitor");
    // Initial selection acquires Alpha, the only session (#266).
    ready_at(&mut terminal, "Alpha", RUNNING, "29 120");
    let mut other = attach(&package, &alpha);
    shows(&mut terminal, &take_control_screen("Alpha", RUNNING));
    terminal.resize(3, 4).unwrap();
    shows_too_small(&mut terminal, 3, 4);
    terminal.send("t").unwrap();
    other.wait_for_text(VIEWED_ELSEWHERE).unwrap();
    assert_eq!(
        settled_sizes(&package, "Alpha"),
        ["24 80", "29 120", "30 120"]
    );
    terminal.resize(ROWS, COLS).unwrap();
    ready_at(&mut terminal, "Alpha", RUNNING, "29 120");
    terminal.send("z").unwrap();
    received_by(&package, "Alpha", b"z");
    // The other client takes control back with its own take-control key,
    // and prefix+x exits from the take control screen.
    other.send("t").unwrap();
    shows(&mut terminal, &take_control_screen("Alpha", RUNNING));
    // Its grant resized Alpha back to its host, after its restoration.
    attached_ready(&mut other);
    terminal.send("\x1dx").unwrap();
    support::assert_released(&package, &mut terminal, 0);
    assert_eq!(terminal.title().as_deref(), Some(TITLE));
    detach(other);
    finish_sessions(&package, "finish");
    package.assert_clean();
}

/// A kept [`watched`] session `title` whose daemon has the
/// `CLIMON2_DAEMON_HOLD` test hook at `hold`: its full session ID.
fn held_kept(package: &Package, title: &str, hold: &Path) -> String {
    let script = watched(title);
    let mut command = package.command("c2");
    command.args(["exec", "--detached", "/bin/bash", "-c", &script]);
    command.env("CLIMON2_DAEMON_HOLD", hold);
    command.env("CLIMON2_DAEMON_CLOCK", clock(package, None));
    // As small as `kept` creates its sessions.
    let mut created = Terminal::spawn(command, 24, 80).unwrap();
    assert_eq!(created.wait_exit().unwrap(), 0);
    created.screen().trim().to_owned()
}

/// Holds every frame the session daemon would read, through its
/// `CLIMON2_DAEMON_HOLD` hook at `hold`, once it has said it holds them.
fn hold(hold: &Path) {
    fs::write(hold, b"").unwrap();
    let held = hold.with_extension("held");
    let reached = climon2_test_term::give_up::poll_for(|| held.exists().then_some(()));
    assert!(reached.is_some(), "the daemon never held its input");
}

/// CTL-05 (Monitor: restoring): while a restoration is in progress (the
/// hand-back's restoration applied, its Ready not yet accepted, because
/// the daemon holds every frame it would read), the top row says
/// Restoring, typed keys reach no session and are never kept for later,
/// and a host resize reaches no session; the background controller gets
/// nothing either. The monitor's stop makes the order deterministic: the
/// hand-back's records wait in its socket, flushed in the daemon pass that
/// answers the departing client, before the hold begins. Once the daemon
/// reads again, the restoration becomes ready, the session is sized to the
/// host as it is then, and keys reach it.
/// It holds the daemon with the `CLIMON2_DAEMON_HOLD` test hook, which
/// release archives lack, so it returns early in archive mode.
#[test]
fn keys_and_resizes_during_a_restoration_reach_no_session() {
    if archive() {
        return;
    }
    let package = Package::new();
    without_first_run_toast(&package);
    // Ready is held for as long as the test holds the daemon.
    limits_config(
        &package,
        serde_json::json!({"deadlines": {"operation_ms": 120_000}}),
    );
    let gate = package.isolation.home().join("hold");
    // After an empty start Alpha, the first to appear, is the initial
    // selection; Held comes after it.
    let mut terminal = outer(&package, "c2 monitor");
    opened(&mut terminal);
    kept(&package, &watched("Alpha"), "finish");
    ready_at(&mut terminal, "Alpha", RUNNING, "29 120");
    let restoring = held_kept(&package, "Held", &gate);
    terminal.send("a").unwrap();
    received_by(&package, "Alpha", b"a");
    // Rows, both Running: Held, newer, then Alpha.
    terminal.send("\x07").unwrap();
    listed_with(&terminal, RUNNING, "Held");
    enter_on(&mut terminal, "Held");
    ready_at(&mut terminal, "Held", RUNNING, "29 120");
    let other = attach(&package, &restoring);
    shows(&mut terminal, &take_control_screen("Held", RUNNING));

    let monitor = monitor_process(&package).0;
    stop(monitor);
    detach(other);
    hold(&gate);
    kill(Pid::from_raw(monitor), Signal::SIGCONT).unwrap();
    let held = session_top_row(
        usize::from(COLS),
        "Held",
        &[RUNNING, "Restoring", SESSIONS_HINT],
    );
    whole_frame_shows(&terminal, "Restoring", |screen| {
        let mut rows = screen.lines();
        rows.next() == Some(held.as_str())
            && rows
                .nth(1)
                .is_some_and(|row| row.starts_with("SIZE 30 120"))
    });
    terminal.send("k").unwrap();
    terminal.resize(40, 100).unwrap();
    let wide = session_top_row(100, "Held", &[RUNNING, "Restoring", SESSIONS_HINT]);
    top_row_is(&mut terminal, &wide);
    assert_eq!(
        settled_sizes(&package, "Held"),
        ["24 80", "29 120", "30 120"]
    );
    assert_eq!(settled_sizes(&package, "Alpha"), ["24 80", "29 120"]);

    fs::remove_file(&gate).unwrap();
    ready_on(&mut terminal, 100, ("Held", RUNNING), "39 100");
    terminal.send("z").unwrap();
    received_by(&package, "Held", b"z");
    terminal.send("\x07").unwrap();
    shows_row(&mut terminal, &format!("║{RUNNING} Held"));
    enter_on(&mut terminal, "Alpha");
    // Alpha, background throughout, is sized only now that it is selected.
    sized_to(&package, "Alpha", &["24 80", "29 120", "39 100"]);
    ready_on(&mut terminal, 100, ("Alpha", RUNNING), "39 100");
    terminal.send("y").unwrap();
    received_by(&package, "Alpha", b"ay");
    terminal.send("\x1dx").unwrap();
    support::assert_released(&package, &mut terminal, 0);
    assert_eq!(terminal.title().as_deref(), Some(TITLE));
    finish_sessions(&package, "finish");
    package.assert_clean();
}

/// CTL-05 and INP-04 (Monitor, #1919): keys typed after a host resize and
/// before its restoration takes input reach the session in order, each
/// once, and a prefix pressed before a resize still waits for its key after
/// it. The interface's clock stands still
/// (`CLIMON2_MONITOR_INTERFACE_CLOCK`), so once the session has its new
/// size no frame shows the new restoration, and it takes no input, until a
/// key is read: the first key always comes too early. Release archives lack
/// the hook, so it returns early in archive mode.
#[test]
fn keys_and_a_prefix_typed_around_a_host_resize_reach_the_session() {
    if archive() {
        return;
    }
    let package = Package::new();
    without_first_run_toast(&package);
    kept(&package, &watched("Alpha"), "finish");
    let file = package.isolation.home().join("interface-clock");
    let clock = StillClock::stopped(file.clone());
    let hook = format!("CLIMON2_MONITOR_INTERFACE_CLOCK={}", quote(&file));
    let mut terminal = outer(&package, &format!("{hook} c2 monitor"));
    let mut from = 0;
    // Ready to type at `size`, its key mode slot saying `mode`.
    let mut ready = |terminal: &mut Terminal, cols: u16, size: &str, mode: &str| {
        let slots = [RUNNING, CONTROLLING, mode];
        let top = support::status_bar(usize::from(cols), "Alpha", slots, None, Some(SESSIONS_HINT));
        let line = format!("SIZE {size}");
        moving(Some(&clock), &mut from, terminal, |screen| {
            let mut rows = screen.lines();
            rows.next() == Some(top.as_str())
                && rows.nth(1).is_some_and(|row| row.starts_with(&line))
        });
    };
    ready(&mut terminal, COLS, "29 120", "Direct");

    terminal.resize(40, 100).unwrap();
    sized_to(&package, "Alpha", &["24 80", "29 120", "39 100"]);
    terminal.send("k").unwrap();
    terminal.send("l").unwrap();
    ready(&mut terminal, 100, "39 100", "Direct");
    // Its prefix waits, read with a key the session has received.
    terminal.send("m\x1d").unwrap();
    received_by(&package, "Alpha", b"klm");
    terminal.resize(30, 100).unwrap();
    ready(&mut terminal, 100, "29 100", "Direct · prefix…");
    terminal.send("\x1d").unwrap();
    received_by(&package, "Alpha", b"klm\x1d");

    terminal.send("\x1dx").unwrap();
    support::assert_released(&package, &mut terminal, 0);
    finish_sessions(&package, "finish");
    package.assert_clean();
}

/// Bash that titles its session `name`, then runs each of `steps` once
/// `$HOME/<name>.<n>` exists, `n` counting from 1, or skips straight
/// through them once `$HOME/finish` exists.
fn stepped(name: &str, steps: &[&str]) -> String {
    let mut script = format!("printf '\\033]2;{name}\\007'");
    for (step, action) in (1..).zip(steps) {
        script.push_str(&format!(
            "\nuntil [ -e \"$HOME/{name}.{step}\" ] || [ -e \"$HOME/finish\" ]; do sleep 0.05; done; {action}"
        ));
    }
    script
}

/// Lets the session [`stepped`] named `name` take its step `step`.
fn step(package: &Package, name: &str, step: u32) {
    fs::write(package.isolation.home().join(format!("{name}.{step}")), b"").unwrap();
}

/// A root OSC 7501 program status report of `state`, as bash prints it.
fn report(state: &str) -> String {
    format!("printf '\\033]7501;state={state}\\033\\\\'")
}

/// Waits until the rows of the open large drawer are exactly `rows`, with
/// an empty search, above the screen `beneath` it: the status bar its top
/// line shows.
fn lists(terminal: &Terminal, beneath: &str, rows: &[(&str, &str)]) {
    let wanted: Vec<String> = rows
        .iter()
        .map(|(status, title)| squeezed(&format!("{status} {title}")))
        .collect();
    let top = beneath.lines().next();
    whole_frame_shows(terminal, &format!("{wanted:?} below {top:?}"), |screen| {
        let large = support::drawer::large(screen);
        screen.lines().next() == top
            && large.is_some_and(|large| large.search.is_empty())
            && rows_as(&drawer_rows(screen), &wanted)
    });
}

/// A host showing the top row `top` above a blank canvas.
fn beneath(top: &str) -> String {
    centred_below(top, ROWS, COLS, &[])
}

/// Waits until the open large drawer highlights exactly the host row
/// `row`.
fn highlights(terminal: &Terminal, row: usize) {
    let reached = climon2_test_term::give_up::poll_for(|| {
        (highlighted_rows(terminal) == [row]).then_some(())
    });
    assert!(
        reached.is_some(),
        "highlighted {:?}, not {row}",
        highlighted_rows(terminal)
    );
}

/// DSC-01 (Monitor, status order), COM-06 (Monitor labels), STA-07
/// (Monitor) and DSC-05 (Monitor, reorder case), with real sessions whose
/// daemons' status clocks stand at known times: rows show the effective
/// status the daemon reports, Needs attention, Running and Idle, and sort by
/// group, then by the daemon's change time, newest first. A command that
/// exits 0 shows Succeeded; one that exits 143 shows Failed (exit 143) and
/// one killed by SIGTERM Failed (signal 15), each after the status rows by
/// its terminal status time, and each stays once its session has ended. A
/// hidden change (working under pending attention) moves nothing, even with
/// its daemon's clock moved past a newer attention row's time. A status
/// change that moves the highlighted row keeps the highlight on it. The
/// daemons' status clock is a test hook, which release archives lack, so
/// this returns early in archive mode.
#[test]
fn real_sessions_show_their_effective_status_and_final_outcomes_in_order() {
    if archive() {
        return;
    }
    let package = Package::new();
    without_first_run_toast(&package);
    let mut clocks = BTreeMap::new();
    let sessions: [(&str, u64, &[&str]); 7] = [
        (
            "attention",
            1000,
            &[
                &report("idle"),
                &format!("{}; printf '\\033]2;attention 2\\007'", report("working")),
            ],
        ),
        ("waiting", 1500, &[&report("idle")]),
        ("running", 2000, &[&report("working"), &report("clear")]),
        ("idle", 3000, &[]),
        ("succeeded", 4000, &["exit 0"]),
        ("exit 143", 5000, &["exit 143"]),
        ("signal", 6000, &["kill -TERM $$"]),
    ];
    for (name, millis, steps) in sessions {
        let at = clock(&package, Some(millis));
        kept_on(&package, &stepped(name, steps), "finish", Some(&at));
        clocks.insert(name, at);
    }
    let mut terminal = outer(&package, "c2 monitor");
    // Initial selection acquires signal, the first row (#266).
    let selected = beneath(&controlled("signal", "Idle"));
    shows(&mut terminal, &selected);
    terminal.send("\x07").unwrap();
    lists(
        &terminal,
        &selected,
        &[
            ("Idle", "signal"),
            ("Idle", "exit 143"),
            ("Idle", "succeeded"),
            ("Idle", "idle"),
            ("Idle", "running"),
            ("Idle", "waiting"),
            ("Idle", "attention"),
        ],
    );
    for name in ["attention", "waiting", "running"] {
        step(&package, name, 1);
    }
    lists(
        &terminal,
        &selected,
        &[
            ("Needs attention", "waiting"),
            ("Needs attention", "attention"),
            ("Running", "running"),
            ("Idle", "signal"),
            ("Idle", "exit 143"),
            ("Idle", "succeeded"),
            ("Idle", "idle"),
        ],
    );
    for name in ["succeeded", "exit 143", "signal"] {
        step(&package, name, 1);
    }
    let finals = [
        ("Failed (signal 15)", "signal"),
        ("Failed (exit 143)", "exit 143"),
        ("Succeeded", "succeeded"),
    ];
    let mut rows = vec![
        ("Needs attention", "waiting"),
        ("Needs attention", "attention"),
        ("Running", "running"),
        ("Idle", "idle"),
    ];
    rows.extend(finals);
    let ended = beneath(&session_top_row(
        usize::from(COLS),
        "signal",
        &["Failed (signal 15)", READ_ONLY, SESSIONS_HINT],
    ));
    lists(&terminal, &ended, &rows);
    // Past waiting's attention time, any status the hidden change caused
    // would move the row above it. The hidden change comes before the title
    // change on the same connection, so any such status has arrived once the
    // title shows.
    fs::write(&clocks["attention"], (T0 + 2500).to_string()).unwrap();
    step(&package, "attention", 2);
    rows[1] = ("Needs attention", "attention 2");
    lists(&terminal, &ended, &rows);

    // The large drawer opened on whichever row was first then; Up without
    // wrapping brings the highlight to the top.
    terminal.send("\x1b[A".repeat(rows.len())).unwrap();
    highlights(&terminal, FIRST);
    terminal.send("\x1b[B".repeat(3)).unwrap();
    highlights(&terminal, FIRST + 3);
    step(&package, "running", 2);
    let mut reordered = vec![
        ("Needs attention", "waiting"),
        ("Needs attention", "attention 2"),
        ("Idle", "idle"),
        ("Idle", "running"),
    ];
    reordered.extend(finals);
    lists(&terminal, &ended, &reordered);
    highlights(&terminal, FIRST + 2);
    terminal.send("\x1dx").unwrap();
    // Its many frames can outgrow the oracle's recent bytes, so only the
    // title itself is checked.
    support::assert_released(&package, &mut terminal, 0);
    assert_eq!(terminal.title().as_deref(), Some(TITLE));
    finish_sessions(&package, "finish");
    package.assert_clean();
}

/// Moves a hooked daemon's `clock` to `to` milliseconds after [`T0`] from
/// `from`, 1,500 ms at a time: no wait between samples is longer, so each
/// step takes one.
fn sampled(clock: &Path, from: u64, to: u64) {
    for millis in (from..=to).step_by(1_500).skip(1) {
        set_clock(clock, T0 + millis);
    }
}

/// STA-01, STA-02 and FOC-01 (Monitor, initial selection; #1231): taking a
/// session, which resizes it, never clears or acknowledges the attention it
/// asked for, nor stops a working one asking ten quiet seconds later. The
/// one output that asks for nothing is what it printed between the same
/// two samples as that resize: the sample after it only takes a new
/// baseline, so the session stays Idle for good. A new title, which no
/// resize hides and which follows any status on the same connection, shows
/// that each status was the last. The daemon's status clock is a test hook,
/// which release archives lack, so this returns early in archive mode.
#[test]
fn a_session_the_monitor_takes_asks_for_attention_unless_the_resize_hid_its_output() {
    if archive() {
        return;
    }
    // Its output is printed at 13,000 ms and, when it is, first sampled at
    // 14,500 ms.
    for (taken_at, taken, settled) in [
        (26_500, "Needs attention", "Needs attention"),
        (14_500, "Running", "Needs attention"),
        (13_000, "Idle", "Idle"),
    ] {
        let package = Package::new();
        without_first_run_toast(&package);
        let at = clock(&package, Some(1_000));
        // The daemon answers the cursor position query once it has read
        // what came before it.
        let read =
            |step: u32| format!("printf '\\033[6n'; read -rsdR; : > \"$HOME/Asker.read.{step}\"");
        let steps = [
            format!("stty -echo; {}; {}", report("clear"), read(1)),
            format!("printf Ready; {}", read(2)),
            "printf '\\033]2;Asker 2\\007'".to_owned(),
        ];
        let steps = steps.each_ref().map(String::as_str);
        kept_on(&package, &stepped("Asker", &steps), "finish", Some(&at));
        let take = |number: u32| {
            step(&package, "Asker", number);
            let read = package
                .isolation
                .home()
                .join(format!("Asker.read.{number}"));
            give_up::wait_for("the daemon to read the step", || {
                read.exists().then_some(())
            });
        };
        // The report's ten seconds of grace leave the title no activity.
        take(1);
        sampled(&at, 1_000, 13_000);
        take(2);
        sampled(&at, 13_000, taken_at);

        let mut terminal = outer(&package, "c2 monitor");
        top_row_is(&mut terminal, &controlled("Asker", taken));
        sampled(&at, taken_at, taken_at + 30_000);
        step(&package, "Asker", 3);
        top_row_is(&mut terminal, &controlled("Asker 2", settled));
        terminal.send("\x1dx").unwrap();
        support::assert_released(&package, &mut terminal, 0);
        finish_sessions(&package, "finish");
        package.assert_clean();
    }
}

/// A wire UTC time `seconds` into 2027-01-15T08:00.
fn utc(seconds: u32) -> String {
    format!("2027-01-15T08:00:{seconds:02}.000Z")
}

/// A wire Status of `state` changed at `changed_at`, with the attention
/// episode exactly when the state carries one.
fn wire_status(state: &str, changed_at: &str) -> Value {
    let episode = matches!(state, "needs_attention" | "acknowledged").then_some("1");
    json!({"state": state, "changed_at": changed_at, "episode_id": episode})
}

/// A wire normal exit with `code`.
fn exited(code: u32) -> Value {
    json!({"kind": "exit", "code": code})
}

/// The Open's success, selecting `title-v1` and `focus-v1` and, with
/// `status`, `status-v1`.
fn opened_with(status: bool) -> Act {
    opened_selecting(status, true)
}

/// The Open's success, selecting `title-v1`, with `status` `status-v1` and
/// with `focus` `focus-v1`.
fn opened_selecting(status: bool, focus: bool) -> Act {
    let mut selected = vec!["daemon-wire-v1", "monitor-v1", "title-v1"];
    selected.extend(status.then_some("status-v1"));
    selected.extend(focus.then_some("focus-v1"));
    Act::Send(
        RESPONSE,
        json!({
            "request_id": "$open", "outcome": "ok", "error": null,
            "result": {
                "kind": "opened",
                "connection_id": "00112233-4455-4677-8899-aabbccddeeff",
                "selected_capabilities": selected,
            },
        }),
    )
}

/// Initial metadata titled `title`, with `status` exactly when `status-v1`
/// is selected, and the command's `result` once it is known.
fn initial_metadata(title: &str, status: Option<Value>, result: Option<Value>) -> Act {
    Act::Send(
        INITIAL_METADATA,
        json!({
            "title": {"available": true, "value": title},
            "status": {"available": status.is_some(), "value": status},
            "progress": {"available": false, "value": null},
            "command_result": result,
        }),
    )
}

/// A fake daemon serving `acts` after a client's Open.
fn serving(acts: Vec<Act>) -> Answer {
    Answer::Serve(std::sync::Arc::new(acts))
}

/// A fake daemon whose Open selects `status-v1` and whose Initial metadata
/// reports `title`, `status` and `result`, then `after`.
fn with_status(title: &str, status: Value, result: Option<Value>, after: Vec<Act>) -> Answer {
    let mut acts = vec![
        opened_with(true),
        initial_metadata(title, Some(status), result),
    ];
    acts.extend(after);
    serving(acts)
}

/// `00..ff` as the last byte of a fake session ID.
fn fake_id(suffix: u8) -> &'static str {
    format!("0d5c0000-0000-4000-8000-0000000000{suffix:02x}").leak()
}

/// DSC-01 (Monitor, status order and initial-selection case) and DSC-05
/// (Monitor, reorder case), with fake daemons reporting exact statuses and
/// times: rows order by group, then by the daemon's change time, newest
/// first, then by ascending full session ID on a tie, never by creation
/// (each fake was created the later, the lower it should sort) or by when
/// the monitor heard it. A client whose Initial metadata is delayed shows
/// Starting in the not-connected group until it arrives, and the startup
/// progress, `Connecting to 9 sessions (8 ready)`, shows until then (#266).
/// Initial selection then takes the first eligible row, the oldest created
/// and the last started, and acquires it, never moving the open large drawer's
/// highlight. The highlighted row keeps the highlight while a delayed row
/// moves in above it and while its own status change moves it.
#[test]
fn rows_order_by_status_group_daemon_change_time_and_full_session_id() {
    let package = Package::new();
    without_first_run_toast(&package);
    limits_config(
        &package,
        serde_json::json!({"deadlines": {"start_ms": 120_000, "operation_ms": 120_000}}),
    );
    let home = package.isolation.home().to_owned();
    let (idle_go, delayed_go) = (home.join("idle.go"), home.join("delayed.go"));
    let fakes = [
        (
            0xa9,
            with_status(
                "attention new",
                wire_status("needs_attention", &utc(2)),
                None,
                vec![],
            ),
        ),
        (
            0xa8,
            with_status(
                "attention old",
                wire_status("needs_attention", &utc(1)),
                None,
                vec![],
            ),
        ),
        (
            0xa7,
            with_status(
                "acknowledged",
                wire_status("acknowledged", &utc(1)),
                None,
                vec![],
            ),
        ),
        (
            0xa5,
            with_status("running low", wire_status("running", &utc(5)), None, vec![]),
        ),
        (
            0xa6,
            with_status(
                "running high",
                wire_status("running", &utc(5)),
                None,
                vec![],
            ),
        ),
        (
            0xa4,
            with_status(
                "idle",
                wire_status("idle", &utc(9)),
                None,
                vec![
                    Act::Await(idle_go.clone()),
                    Act::Send(
                        STATUS_CHANGED,
                        json!({"status": wire_status("running", &utc(10))}),
                    ),
                ],
            ),
        ),
        (
            0xa3,
            with_status(
                "failed",
                wire_status("failed", &utc(3)),
                Some(exited(3)),
                vec![],
            ),
        ),
        (
            0xa2,
            with_status(
                "succeeded",
                wire_status("completed", &utc(8)),
                Some(exited(0)),
                vec![],
            ),
        ),
        (
            0xa1,
            serving(vec![
                opened_with(true),
                Act::Await(delayed_go.clone()),
                initial_metadata("delayed", Some(wire_status("running", &utc(6))), None),
            ]),
        ),
    ];
    let ear = Ear::default();
    let daemons: Vec<_> = (1..)
        .zip(fakes)
        .map(|(second, (suffix, answer))| {
            let created = format!("2026-01-01T00:00:{second:02}.000Z");
            FakeDaemon::start(&package, fake_id(suffix), &created, answer, &ear)
        })
        .collect();
    let mut terminal = outer(&package, "c2 monitor");
    // Collection waits for the delayed client's Initial metadata, showing
    // its progress: every client was started for the first pass.
    let collecting = empty_monitor(ROWS, COLS, &["Connecting to 9 sessions (8 ready)"]);
    shows(&mut terminal, &collecting);
    terminal.send("\x07").unwrap();
    let mut rows = vec![
        ("Needs attention", "attention new"),
        ("Needs attention", "attention old"),
        ("Acknowledged", "acknowledged"),
        ("Running", "running low"),
        ("Running", "running high"),
        ("Idle", "idle"),
        ("Failed (exit 3)", "failed"),
        ("Succeeded", "succeeded"),
        // Until its Initial metadata, nothing reported its title either.
        ("Starting", "fake 0d5c0000-0000-4000-8000-0000000000a1"),
    ];
    lists(&terminal, &collecting, &rows);
    // The large drawer opened on whichever row was first then; Up without
    // wrapping brings the highlight to the top.
    terminal.send("\x1b[A".repeat(rows.len())).unwrap();
    highlights(&terminal, FIRST);
    terminal.send("\x1b[B".repeat(5)).unwrap();
    highlights(&terminal, FIRST + 5);

    fs::write(&delayed_go, b"").unwrap();
    rows.pop();
    rows.insert(3, ("Running", "delayed"));
    // Collection over, initial selection takes the first eligible row,
    // neither the newest created nor the first connected, and acquires it,
    // which no fake ever grants; the open large drawer stays open over it.
    let selected = beneath(&session_top_row(
        usize::from(COLS),
        "attention new",
        &["Needs attention", "Acquiring", SESSIONS_HINT],
    ));
    lists(&terminal, &selected, &rows);
    highlights(&terminal, FIRST + 6);

    fs::write(&idle_go, b"").unwrap();
    rows.remove(6);
    rows.insert(3, ("Running", "idle"));
    lists(&terminal, &selected, &rows);
    highlights(&terminal, FIRST + 3);
    terminal.send("\x1dx").unwrap();
    assert_released(&package, &mut terminal, 0);
    drop(daemons);
    package.assert_clean();
}

/// Not-connected rows (confirmed 2026-11-08), final rows (derived) and
/// STA-07 (Monitor, disconnection case), with fake daemons: rows with no
/// current status and no final outcome (Unavailable without `status-v1` or
/// uncertain, Disconnected) sort after every status and final row, newest
/// condition first; the monitor's own session is never listed (owner
/// decision on #110). A connection lost without final
/// evidence shows Disconnected there, by when it was lost, never its stale
/// Running nor a fabricated outcome. Final rows without a status time (no
/// `status-v1`), from the Initial metadata or a later Command final, sort
/// by when the monitor learned them, between finals whose daemon times are
/// newer and older.
#[test]
fn not_connected_rows_and_untimed_finals_sort_by_when_the_monitor_recorded_them() {
    let package = Package::new();
    without_first_run_toast(&package);
    // The acquisition initial selection starts is never granted, nor timed
    // out while the test runs. Nor is lost's client retried: each retry its
    // fake daemon accepts would lose it again and re-record when, so on a
    // slow host lost could sort as newer than rows the test adds after it.
    limits_config(
        &package,
        serde_json::json!({
            "deadlines": {"operation_ms": 120_000},
            "retry": {"initial_ms": 120_000, "cap_ms": 120_000},
        }),
    );
    let home = package.isolation.home().to_owned();
    let (lost_go, late_go) = (home.join("lost.go"), home.join("late.go"));
    let ear = Ear::default();
    let created = "2026-01-01T00:00:00.000Z";
    let own = fake_id(0xc0);
    let start = |suffix: u8, answer: Answer| {
        FakeDaemon::start(&package, fake_id(suffix), created, answer, &ear)
    };
    let mut daemons = vec![start(0xc0, Answer::Hello(own))];
    let mut shell = support::outer_shell(&package, Path::new("/bin/bash"), &titled("c2 monitor"));
    inside_session(&mut shell, own, "1");
    let mut terminal = Terminal::spawn(shell, ROWS, COLS).unwrap();
    terminal.wait_for_text("No sessions to show.").unwrap();
    // After the empty start, the first eligible arrival is the one-time
    // initial selection (#266); no later arrival moves it.
    daemons.push(start(
        0xc1,
        with_status("idle", wire_status("idle", &utc(1)), None, vec![]),
    ));
    let selected = beneath(&session_top_row(
        usize::from(COLS),
        "idle",
        &["Idle", "Acquiring", SESSIONS_HINT],
    ));
    shows(&mut terminal, &selected);

    let without = vec![opened_with(false), initial_metadata("without", None, None)];
    daemons.extend([
        start(
            0xc2,
            with_status(
                "lost",
                wire_status("running", &utc(7)),
                None,
                vec![Act::Await(lost_go.clone()), Act::Close],
            ),
        ),
        start(
            0xc3,
            with_status(
                "fail new",
                wire_status("failed", &utc(4)),
                Some(exited(6)),
                vec![],
            ),
        ),
        start(
            0xc4,
            with_status(
                "fail old",
                wire_status("failed", "2001-01-01T00:00:00.000Z"),
                Some(exited(4)),
                vec![],
            ),
        ),
        start(0xc5, serving(without)),
    ]);
    let mut rows = vec![
        ("Running", "lost"),
        ("Idle", "idle"),
        ("Failed (exit 6)", "fail new"),
        ("Failed (exit 4)", "fail old"),
        ("Unavailable", "without"),
    ];
    terminal.send("\x07").unwrap();
    lists(&terminal, &selected, &rows);

    daemons.push(start(0xc6, Answer::Silent));
    let silent = format!("fake {}", fake_id(0xc6));
    rows.insert(4, ("Unavailable", &silent));
    lists(&terminal, &selected, &rows);

    fs::write(&lost_go, b"").unwrap();
    rows.remove(0);
    rows.insert(3, ("Disconnected", "lost"));
    lists(&terminal, &selected, &rows);

    let late = vec![
        opened_with(false),
        initial_metadata("late metadata", None, Some(exited(5))),
    ];
    daemons.push(start(0xc7, serving(late)));
    rows.insert(2, ("Failed (exit 5)", "late metadata"));
    lists(&terminal, &selected, &rows);

    let command = vec![
        opened_with(false),
        initial_metadata("late command", None, None),
        Act::Await(late_go.clone()),
        Act::Send(
            COMMAND_FINAL,
            json!({"command_result": {"kind": "signal", "number": 9, "name": "SIGKILL"}, "status": null}),
        ),
    ];
    daemons.push(start(0xc8, serving(command)));
    rows.insert(4, ("Unavailable", "late command"));
    lists(&terminal, &selected, &rows);
    fs::write(&late_go, b"").unwrap();
    rows.remove(4);
    rows.insert(2, ("Failed (signal 9)", "late command"));
    lists(&terminal, &selected, &rows);
    terminal.send("\x1dx").unwrap();
    assert_released(&package, &mut terminal, 0);
    drop(daemons);
    package.assert_clean();
}

/// Has the selected [`watched`] session `title` write `modes`, then
/// `marker`, and waits until a whole frame shows `marker` on its first row:
/// the monitor's model of the session then has those modes. The marker
/// before can show before the session removes its file, so [`emit`] waits
/// for that removal, which would otherwise take these.
fn set_modes(package: &Package, terminal: &Terminal, title: &str, modes: &[u8], marker: &str) {
    emit(package, title, &[modes, marker.as_bytes()].concat());
    whole_frame_shows(terminal, marker, |screen| {
        screen
            .lines()
            .nth(1)
            .is_some_and(|row| row.contains(marker))
    });
}

/// INP-03 (Monitor) and COM-04 (Monitor, paste cases): a paste reaches the
/// selected session exactly, binary bytes, prefix commands, a nested start
/// and a broken end marker included, never acting as shortcuts: as the
/// payload alone while the application has bracketed paste off, between
/// its markers while it has it on, and alone again once it turns it off.
/// A pending prefix followed by a paste reaches the session as one literal
/// prefix before it, and the paste's end leaves no prefix pending, so the
/// x typed after it is ordinary. A paste whose markers the host splits
/// across reads arrives exactly the same. A prefix left pending by the read
/// that opened the large drawer still completes prefix+x (INP-04: that opening
/// came before the prefix).
#[test]
fn pastes_reach_the_selected_session_exactly_with_markers_only_when_it_asks() {
    let package = Package::new();
    without_first_run_toast(&package);
    kept(&package, &watched("Paste"), "finish");
    let mut terminal = outer(&package, "c2 monitor");
    ready_at(&mut terminal, "Paste", RUNNING, "29 120");
    let monitor = monitor_process(&package).0;
    terminal
        .send(b"\x1b[200~\x00\xffp\x1dx\x1d\x1ds\x1b[200~\x1b[201\x1b[A\r\x1b[201~")
        .unwrap();
    let mut expected = b"\x00\xffp\x1dx\x1d\x1ds\x1b[200~\x1b[201\x1b[A\r".to_vec();
    received_by(&package, "Paste", &expected);
    read_alone(&mut terminal, monitor, b"\x1d");
    terminal.send(b"\x1b[200~q\x1b[201~x").unwrap();
    expected.extend(b"\x1dqx");
    received_by(&package, "Paste", &expected);

    set_modes(&package, &terminal, "Paste", b"\x1b[?2004h", "B1");
    for fragment in [&b"\x1b[2"[..], b"00~ab\x1b", b"[201", b"x\x1b[20", b"1~"] {
        read_alone(&mut terminal, monitor, fragment);
    }
    expected.extend(b"\x1b[200~ab\x1b[201x\x1b[201~");
    received_by(&package, "Paste", &expected);
    read_alone(&mut terminal, monitor, b"\x1d");
    terminal.send(b"\x1b[200~\x1dx\x1b[201~y").unwrap();
    expected.extend(b"\x1d\x1b[200~\x1dx\x1b[201~y");
    received_by(&package, "Paste", &expected);

    set_modes(&package, &terminal, "Paste", b"\x1b[?2004l", "B0");
    terminal.send(b"\x1b[200~off\x1b[201~").unwrap();
    expected.extend(b"off");
    received_by(&package, "Paste", &expected);
    // A modal the read itself opens is no target change for the prefix
    // that read leaves pending after it: prefix+x still exits.
    read_alone(&mut terminal, monitor, b"\x07\x1d");
    terminal.send("x").unwrap();
    support::assert_released(&package, &mut terminal, 0);
    assert_eq!(terminal.title().as_deref(), Some(TITLE));
    finish_sessions(&package, "finish");
    package.assert_clean();
}

/// INP-03 (Monitor, Fault; owner decision on #111) and COM-04 (Monitor,
/// paste chunks): with eight-byte chunks and three outstanding operations,
/// while the session's daemon is stopped a bracketed paste does not fit.
/// The top row says it was truncated; the rest of the paste, in a later
/// read, is discarded; and once the daemon resumes the application has
/// received the start marker, whole chunks of the paste and then the end
/// marker, so the x typed next is outside the paste.
#[test]
fn a_paste_refused_partway_is_truncated_and_its_application_gets_the_end_marker() {
    const WIDE: u16 = 250;
    let package = Package::new();
    without_first_run_toast(&package);
    limits_config(
        &package,
        serde_json::json!({"transfer": {"chunk_bytes": 8}, "queues": {"operations": 3}}),
    );
    kept(&package, &watched("Cut"), "finish");
    let daemon = package.metadata().daemon_pid as i32;
    let mut terminal = outer_sized(&package, "c2 monitor", WIDE);
    ready_on(&mut terminal, WIDE, ("Cut", RUNNING), "29 250");
    set_modes(&package, &terminal, "Cut", b"\x1b[?2004h", "B1");
    // Typed input is answered, and turns the session Running, before the
    // daemon stops: nothing earlier holds an operation.
    terminal.send("k").unwrap();
    received_by(&package, "Cut", b"k");
    ready_on(&mut terminal, WIDE, ("Cut", RUNNING), "29 250");
    let monitor = monitor_process(&package).0;
    stop(daemon);
    read_alone(&mut terminal, monitor, b"\x1b[200~abcdefghijklmnop");
    read_alone(&mut terminal, monitor, b"qrstuvwx\x1b[201~");
    top_row_starts(&terminal, "Cut | Paste truncated");
    kill(Pid::from_raw(daemon), Signal::SIGCONT).unwrap();
    let path = package.isolation.home().join("Cut.got");
    let got = give_up::until(|gave_up| {
        let got = fs::read(&path).unwrap_or_default();
        if got.ends_with(b"\x1b[201~") {
            return Some(got);
        }
        assert!(!gave_up, "{:?}", got.escape_ascii().to_string());
        None
    });
    let pasted = got
        .strip_prefix(b"k\x1b[200~")
        .and_then(|got| got.strip_suffix(b"\x1b[201~"))
        .unwrap_or_else(|| panic!("{:?}", got.escape_ascii().to_string()));
    let whole = b"abcdefghijklmnopqrstuvwx";
    assert!(
        pasted.len() % 8 == 0 && pasted.len() < whole.len() && whole.starts_with(pasted),
        "{:?}",
        pasted.escape_ascii().to_string()
    );
    terminal.send("z").unwrap();
    received_by(&package, "Cut", &[&got[..], b"z"].concat());
    terminal.send("\x1dx").unwrap();
    support::assert_released(&package, &mut terminal, 0);
    assert_eq!(terminal.title().as_deref(), Some(TITLE));
    finish_sessions(&package, "finish");
    package.assert_clean();
}

/// COM-04 (Monitor, Fault; #1281): at limits `config.toml` accepts where a
/// chunk is as large as the whole request queue, which leaves no room for
/// the 64 bytes a request costs, a paste of a full chunk is cut into chunks
/// that fit with their cost. The application receives the first, 448 bytes;
/// the 64 bytes left follow only if the library has taken the first by
/// then, and the session stays open to typing. The queue is 512 bytes so
/// the whole paste, markers and all, is held for one read on every host
/// ([`support::HELD_UNREAD`]).
#[test]
fn a_paste_of_a_chunk_as_large_as_the_request_queue_is_cut_to_fit() {
    let package = Package::new();
    without_first_run_toast(&package);
    limits_config(
        &package,
        json!({"transfer": {"chunk_bytes": 512}, "queues": {"request_bytes": 512}}),
    );
    kept(&package, &watched("Full"), "finish");
    let mut terminal = outer(&package, "c2 monitor");
    ready_at(&mut terminal, "Full", RUNNING, "29 120");
    // Once the session has this, no earlier request is queued.
    terminal.send("k").unwrap();
    received_by(&package, "Full", b"k");
    ready_at(&mut terminal, "Full", RUNNING, "29 120");
    let monitor = monitor_process(&package).0;
    let pasted: Vec<u8> = (b'a'..=b'z').cycle().take(512).collect();
    let paste = [b"\x1b[200~", &pasted[..], b"\x1b[201~"].concat();
    read_alone(&mut terminal, monitor, &paste);
    let path = package.isolation.home().join("Full.got");
    give_up::wait_for("the paste's first chunk", || {
        fs::read(&path).ok().filter(|got| got.len() > 448)
    });
    terminal.send("Z").unwrap();
    let got = give_up::wait_for("the Z typed after the paste", || {
        fs::read(&path).ok().filter(|got| got.ends_with(b"Z"))
    });
    let whole = [b"k", &pasted[..], b"Z"].concat();
    let first = [b"k", &pasted[..448], b"Z"].concat();
    assert!(
        got == whole || got == first,
        "{:?}",
        got.escape_ascii().to_string()
    );
    terminal.send("\x1dx").unwrap();
    support::assert_released(&package, &mut terminal, 0);
    finish_sessions(&package, "finish");
    package.assert_clean();
}

/// INP-04 (Monitor, Fault): a target change in the middle of a paste or a
/// pending prefix. Another client's takeover revokes the monitor in the
/// middle of a bracketed paste: the daemon ends the paste for the
/// application, and the rest of it is discarded, even after the session
/// hands control back and is ready again; only what is typed after the
/// paste's end arrives. A prefix pending when the monitor is revoked is
/// discarded, so the take-control key after it takes control rather than
/// following the prefix. A host resize brings a new restoration in the
/// middle of a paste, which keeps admission: the rest of that paste is
/// discarded too, and once the new restoration is ready the application
/// receives the end marker under it, before anything typed later (owner
/// decision on #111). A host too small for the session in the middle of a
/// paste also keeps admission: the application receives the end marker at
/// once, under the same restoration, and the rest of the paste is
/// discarded even once the host has room again.
#[test]
fn a_target_change_discards_the_rest_of_a_paste_and_a_pending_prefix() {
    let package = Package::new();
    without_first_run_toast(&package);
    let id = kept(&package, &watched("Moved"), "finish");
    let mut terminal = outer(&package, "c2 monitor");
    ready_at(&mut terminal, "Moved", RUNNING, "29 120");
    set_modes(&package, &terminal, "Moved", b"\x1b[?2004h", "B1");
    let monitor = monitor_process(&package).0;
    read_alone(&mut terminal, monitor, b"\x1b[200~abc");
    received_by(&package, "Moved", b"\x1b[200~abc");
    let other = attach(&package, &id);
    received_by(&package, "Moved", b"\x1b[200~abc\x1b[201~");
    shows(&mut terminal, &take_control_screen("Moved", RUNNING));
    read_alone(&mut terminal, monitor, b"def");
    detach(other);
    ready_at(&mut terminal, "Moved", RUNNING, "29 120");
    read_alone(&mut terminal, monitor, b"ghi\x1b[201~z");
    let mut expected = b"\x1b[200~abc\x1b[201~z".to_vec();
    received_by(&package, "Moved", &expected);

    read_alone(&mut terminal, monitor, b"\x1d");
    let mut other = attach(&package, &id);
    shows(&mut terminal, &take_control_screen("Moved", RUNNING));
    terminal.send("t").unwrap();
    other.wait_for_text(VIEWED_ELSEWHERE).unwrap();
    ready_at(&mut terminal, "Moved", RUNNING, "29 120");
    terminal.send("y").unwrap();
    expected.extend(b"y");
    received_by(&package, "Moved", &expected);

    read_alone(&mut terminal, monitor, b"\x1b[200~r1");
    expected.extend(b"\x1b[200~r1");
    received_by(&package, "Moved", &expected);
    terminal.resize(ROWS, 100).unwrap();
    ready_on(&mut terminal, 100, ("Moved", RUNNING), "29 100");
    read_alone(&mut terminal, monitor, b"r2\x1b[201~x");
    expected.extend(b"\x1b[201~x");
    received_by(&package, "Moved", &expected);

    read_alone(&mut terminal, monitor, b"\x1b[200~s1");
    expected.extend(b"\x1b[200~s1");
    received_by(&package, "Moved", &expected);
    terminal.resize(3, 100).unwrap();
    shows_too_small(&mut terminal, 3, 100);
    expected.extend(b"\x1b[201~");
    received_by(&package, "Moved", &expected);
    terminal.resize(ROWS, 100).unwrap();
    ready_on(&mut terminal, 100, ("Moved", RUNNING), "29 100");
    read_alone(&mut terminal, monitor, b"s2\x1b[201~y");
    expected.extend(b"y");
    received_by(&package, "Moved", &expected);
    terminal.send("\x1dx").unwrap();
    support::assert_released(&package, &mut terminal, 0);
    assert_eq!(terminal.title().as_deref(), Some(TITLE));
    attached_ready(&mut other);
    detach(other);
    finish_sessions(&package, "finish");
    package.assert_clean();
}

/// INP-04 (Monitor, Fault: disconnect): the selected session's daemon dies
/// while a prefix is pending. The lost connection is a target change, so
/// the prefix is discarded: the x read after it is no exit, the monitor
/// still opens the large drawer, and the x never reaches the other session,
/// which receives only what is typed once it is selected and ready.
#[test]
fn a_disconnect_discards_a_pending_prefix() {
    let package = Package::new();
    without_first_run_toast(&package);
    // After an empty start Gone, the first to appear, is the initial
    // selection (#266); Other comes after it.
    let mut terminal = outer(&package, "c2 monitor");
    opened(&mut terminal);
    let gone = kept(&package, &watched("Gone"), "finish");
    ready_at(&mut terminal, "Gone", RUNNING, "29 120");
    kept(&package, &watched("Other"), "finish");
    let monitor = monitor_process(&package).0;
    read_alone(&mut terminal, monitor, b"\x1d");
    kill(Pid::from_raw(daemon_of(&package, &gone)), Signal::SIGKILL).unwrap();
    whole_frame_shows(&terminal, "the lost connection", |screen| {
        let top = screen.lines().next().unwrap_or_default();
        top.starts_with("Gone") && top.contains("Disconnected")
    });
    read_alone(&mut terminal, monitor, b"x");
    terminal.send("\x07").unwrap();
    // Gone's row is Disconnected until its passive retry fails, then
    // Unavailable, one column narrower: either may be listed by now.
    listed_with(&terminal, RUNNING, "Other");
    enter_on(&mut terminal, "Other");
    ready_at(&mut terminal, "Other", RUNNING, "29 120");
    terminal.send("y").unwrap();
    received_by(&package, "Other", b"y");
    terminal.send("\x1dx").unwrap();
    support::assert_released(&package, &mut terminal, 0);
    assert_eq!(terminal.title().as_deref(), Some(TITLE));
    // A real listing reclaims the killed daemon's stale metadata.
    assert_eq!(package.list().len(), 1);
    finish_sessions(&package, "finish");
    package.assert_clean();
}

/// Of a lost session, while a passive retry is scheduled or running (#116).
const RECONNECTING: &str = "Reconnecting...";
/// A lost session's daemon proven gone (owner decision on #116).
const GONE: &str = "Session no longer exists";

/// The requests each client of fake `id` sent after its turn's acts, by
/// turn, as `ear` recorded them.
fn requests_by_turn(ear: &Ear, id: &str) -> Vec<Vec<u8>> {
    let mut turns: Vec<Vec<u8>> = Vec::new();
    for (heard_by, heard) in ear.lock().unwrap().iter() {
        match heard {
            Heard::Served if *heard_by == id => turns.push(Vec::new()),
            Heard::Request(code) if *heard_by == id => turns.last_mut().unwrap().push(*code),
            _ => {}
        }
    }
    turns
}

/// How many client instances the monitor `pid` made for session `id`: its
/// library logs, apart from any other process's, such as `c2 kill`'s.
fn instances(package: &Package, id: &str, pid: i32) -> usize {
    let infix = format!("-{pid}-");
    let logs = library_logs(package, id);
    logs.iter()
        .filter(|log| log.to_string_lossy().contains(&infix))
        .count()
}

/// Waits until a whole frame's top row ends with the slots `status` and
/// `control` (and the sessions hint, which an error that leaves it no room
/// takes the place of, #1482) and its rows satisfy `rows`.
fn read_only_frame(
    terminal: &Terminal,
    (status, control): (&str, &str),
    what: &str,
    rows: impl Fn(&[&str]) -> bool,
) {
    let slots = bar_slots(status, control);
    whole_frame_shows(terminal, what, |screen| {
        let lines: Vec<_> = screen.lines().collect();
        let top = lines.first().copied().unwrap_or_default();
        let hinted = top.ends_with(SESSIONS_HINT);
        let room = usize::from(COLS) - SESSIONS_HINT.len() - 3;
        let crowded = !top.contains(SESSIONS_HINT) && top.trim_end().chars().count() > room;
        let shown = top.contains(&slots) && (hinted || crowded);
        lines.len() == usize::from(ROWS) && shown && rows(&lines)
    });
}

/// The control slot over a session's retained history.
const READ_ONLY: &str = "Read-only";
/// The read-only history tab of a session whose connection was lost, while
/// a passive retry is scheduled or running.
const LOST_TAB: &str = "Disconnected · Reconnecting... · read-only history";

/// With chrome off, the canvas's top row starts with the read-only history
/// tab saying `tab`.
fn tabbed(lines: &[&str], tab: &str) -> bool {
    lines[1].starts_with(&format!(" {tab} "))
}

/// The session [`lost_while_selected`] loses.
const LOST: &str = "0d5c0000-0000-4000-8000-0000000000d1";

/// A monitor whose selected session, [`LOST`], titled Kept, just lost its
/// connection to a fake daemon: its first client was granted control by
/// succession in the background and restored to two lines, under a blank
/// one that the read-only history tab covers, then selected,
/// so the monitor's Acquire was left unanswered, and the daemon hung up.
/// The retry comes `retry_ms` later, and the daemon serves it `later`.
fn lost_while_selected(
    package: &Package,
    retry_ms: u32,
    later: Vec<Act>,
    ear: &Ear,
) -> (FakeDaemon, Terminal) {
    without_first_run_toast(package);
    // The fake never answers a request, and may hold a client's Open:
    // both wait as long as the test may.
    limits_config(
        package,
        json!({
            "retry": {"initial_ms": retry_ms, "cap_ms": retry_ms, "jitter_percent": 0},
            "deadlines": {"start_ms": 600_000, "operation_ms": 600_000},
        }),
    );
    let drop = package.isolation.home().join("drop");
    let mut first = restored_by_succession("Kept", b"\r\nCACHED-LINE\r\nsecond");
    first.extend([Act::Await(drop.clone()), Act::Close]);
    let fake = FakeDaemon::start(
        package,
        LOST,
        "2099-01-01T00:00:00.000Z",
        Turns::answer(vec![first, later]),
        ear,
    );
    let mut terminal = outer(package, "c2 monitor");
    terminal.send("\x07").unwrap();
    listed_with(&terminal, "Unavailable", "Kept");
    // Reopened over its row, the large drawer highlights it.
    terminal.send(ESCAPE).unwrap();
    drawer_closed(&terminal);
    terminal.send("\x07").unwrap();
    enter_on(&mut terminal, "Kept");
    read_only_frame(
        &terminal,
        ("Unavailable", "Restoring"),
        "the background restoration",
        keeps_both_lines,
    );
    fs::write(drop, b"").unwrap();
    (fake, terminal)
}

/// The two lines [`lost_while_selected`] restored are the canvas's second
/// and third.
fn keeps_both_lines(lines: &[&str]) -> bool {
    lines[2].trim_end() == "CACHED-LINE" && lines[3].trim_end() == "second"
}

/// REC-01 (Monitor, Fault: transport loss), REC-02 (Monitor, Fault: full
/// history, reconnecting while scheduled) and DSC-05 (Monitor, Fault: loss
/// keeps the selection): a selected session that loses its connection
/// stays selected, Disconnected, its retained history read-only under the
/// tab `Disconnected · Reconnecting... · read-only history` while its retry
/// is scheduled. The retry is an
/// hour away, so the state lasts however slowly the test looks (#1217),
/// and no second client reaches the daemon before it.
#[test]
fn a_lost_connection_keeps_its_history_read_only_while_its_retry_is_scheduled() {
    let package = Package::new();
    let ear = Ear::default();
    let later = vec![Act::Unanswered];
    let (fake, mut terminal) = lost_while_selected(&package, 3_600_000, later, &ear);
    read_only_frame(
        &terminal,
        ("Disconnected", READ_ONLY),
        "the retained history, reconnecting",
        |lines| keeps_both_lines(lines) && tabbed(lines, LOST_TAB),
    );
    terminal.send("\x1dx").unwrap();
    support::assert_released(&package, &mut terminal, 0);
    let turns = requests_by_turn(&ear, LOST);
    assert_eq!(turns.len(), 1, "{turns:?}");
    drop(fake);
    package.assert_clean();
}

/// REC-01 (Monitor, Fault: transport loss), REC-02 (Monitor, Fault: full
/// history, reconnecting while the retry runs, take control screen after the
/// reconnect), COM-03 and COM-05 (Monitor cases: indeterminate work never
/// replayed, a fresh attempt sees no old delivery), DSC-05 (Monitor, Fault:
/// loss keeps the selection) and Enter on an unconnected Starting row
/// (derived scenario): the retry of a lost connection
/// ([`lost_while_selected`]) reaches the daemon by itself, which holds its
/// Open. Meanwhile the row is Starting and stays selected, its retained
/// history read-only under the same tab. Typed keys reach no
/// session. Once the new client opens, the tab and the cache give way:
/// the monitor controlled the session when the connection was lost and
/// still shows it, so it asks for control again by itself (owner decision,
/// 2026-12-22). The second client was sent that one Acquire, which this
/// daemon never answers, then no Ready and no input, only its Leave at
/// exit.
#[test]
fn a_lost_connection_keeps_its_history_read_only_until_the_reconnect_takes_control() {
    let package = Package::new();
    let answer = package.isolation.home().join("answer");
    let later = vec![
        Act::Hold(answer.clone()),
        opened_selecting(false, false),
        initial_metadata("Kept", None, None),
    ];
    let ear = Ear::default();
    let (fake, mut terminal) = lost_while_selected(&package, 300, later, &ear);
    // The retry's client is held at its Open, still Starting.
    give_up::wait_for("the retry to reach the daemon", || {
        (heard(&ear, Heard::Served).len() == 2).then_some(())
    });
    read_only_frame(
        &terminal,
        ("Starting", READ_ONLY),
        "the retained history while the retry is held",
        |lines| keeps_both_lines(lines) && tabbed(lines, LOST_TAB),
    );
    terminal.send("typed\r").unwrap();
    fs::write(answer, b"").unwrap();
    read_only_frame(
        &terminal,
        ("Unavailable", "Acquiring"),
        "control asked for after the reconnect",
        |lines| {
            !lines
                .iter()
                .any(|line| line.contains("CACHED") || line.contains(RECONNECTING))
        },
    );
    terminal.send("\x1dx").unwrap();
    support::assert_released(&package, &mut terminal, 0);
    let turns = requests_by_turn(&ear, LOST);
    assert_eq!(turns.len(), 2, "{turns:?}");
    // The first client was held in its acts until it was lost; the second
    // was sent one Acquire and its Leave at exit: no Ready and no input.
    assert_eq!(turns[1], [ACQUIRE, LEAVE]);
    drop(fake);
    package.assert_clean();
}

/// REC-02 (Monitor: full history, cache loss to a gone daemon), REC-01
/// (Monitor: a definitive outcome and a gone daemon stop retry), HDL-01
/// (Monitor case), COM-06 (Monitor: a known outcome survives, the loss is
/// never completion), DSC-05 (Monitor: loss and completion keep the
/// selection; with every row final or gone the monitor stays open and
/// keeps discovering) and Enter on final rows (derived scenario): after an
/// empty start, Lost is selected and acquired, writes forty lines and its
/// daemon is killed. Lost stays selected with its retained history
/// read-only under its `Reconnecting...` tab while retries run, then, once
/// discovery proves its daemon gone, under the tab `Session no longer exists`,
/// which its top row's error slot also says, and retries stop. A wheel
/// notch scrolls the read-only history; one on the small sessions drawer
/// beside it does not. `c2 kill` from another
/// terminal ends Ended, which stays listed Failed with its signal; Enter
/// selects it read-only with no terminal content, the monitor never having
/// controlled it, and it is never retried. A session created then still
/// appears.
#[test]
fn killed_and_ended_sessions_stay_read_only_and_are_never_retried() {
    let package = Package::new();
    without_first_run_toast(&package);
    limits_config(
        &package,
        json!({"retry": {"initial_ms": 100, "cap_ms": 100}}),
    );
    let mut terminal = outer(&package, "c2 monitor");
    opened(&mut terminal);
    let lost = kept(&package, &watched("Lost"), "finish");
    ready_at(&mut terminal, "Lost", RUNNING, "29 120");
    emit(&package, "Lost", &numbered(1..=40));
    frame_rows(&terminal, &controlled("Lost", RUNNING), &[(29, "line40")]);
    let ended = kept(&package, &watched("Ended"), "finish");
    terminal.send("\x07").unwrap();
    shows_row(&mut terminal, &format!("║{RUNNING} Ended"));
    terminal.send(ESCAPE).unwrap();
    drawer_closed(&terminal);
    kill(Pid::from_raw(daemon_of(&package, &lost)), Signal::SIGKILL).unwrap();
    let reached = climon2_test_term::give_up::poll_for(|| {
        contains(&terminal.received(), LOST_TAB.as_bytes()).then_some(())
    });
    assert!(reached.is_some(), "never reconnecting");
    let history = |lines: &[&str], first: &str| {
        lines[2].starts_with(first) && lines[29].starts_with("line40")
    };
    let gone = |status: &str| {
        let label = format!("Lost | {GONE}");
        session_top_row(
            usize::from(COLS),
            &label,
            &[status, READ_ONLY, SESSIONS_HINT],
        )
    };
    whole_frame_shows(&terminal, "the gone session's history", |screen| {
        let lines: Vec<_> = screen.lines().collect();
        if lines.len() != usize::from(ROWS) {
            return false;
        }
        lines[0] == gone("Disconnected") && history(&lines, "line13") && tabbed(&lines, GONE)
    });
    let monitor = monitor_process(&package).0;
    let scheduled = retry_delays(&package, &lost);
    terminal.send(WHEEL_UP).unwrap();
    whole_frame_shows(&terminal, "the scrolled history", |screen| {
        let lines: Vec<_> = screen.lines().collect();
        if lines.len() != usize::from(ROWS) {
            return false;
        }
        lines[0].contains("   Read-only ") && lines[2].starts_with("line12") && tabbed(&lines, GONE)
    });
    // CHR-06 and DRW-04 (#1475): a wheel notch on the small sessions
    // drawer scrolls the drawer, never the read-only history beside it.
    // Collapsing the drawer after it proves the notch was read.
    terminal.send("\x13").unwrap();
    whole_frame_shows(&terminal, "the small drawer beside the history", |screen| {
        // The drawer's default width: its least, as 15% of 120 is fewer.
        let rows = climon2_test_term::look::small_rows(screen, 30);
        rows.iter().any(|row| row.selected && row.label == "Lost")
            && screen
                .lines()
                .nth(2)
                .is_some_and(|row| row.contains("line12"))
    });
    terminal.mouse(Mouse::WheelUp, 10, 2).unwrap();
    terminal.send("\x13").unwrap();
    whole_frame_shows(
        &terminal,
        "the history unscrolled by the drawer",
        |screen| {
            let lines: Vec<_> = screen.lines().collect();
            lines.len() == usize::from(ROWS)
                && climon2_test_term::look::blocks(screen).is_some()
                && lines[0].contains("   Read-only ")
                && lines[2].contains("line12")
        },
    );

    support::kill_session(&package, &ended);
    terminal.send("\x07").unwrap();
    // The final row is listed first; the large drawer opens on Lost, selected,
    // the row below it, and the read-only history shows beside its box.
    shows_row(&mut terminal, "║Failed (signal 1) Ended");
    highlight_at(&terminal, FIRST + 1);
    terminal.send("\x1b[A\r").unwrap();
    whole_frame_shows(&terminal, "Ended read-only", |screen| {
        let lines: Vec<_> = screen.lines().collect();
        if lines.is_empty() {
            return false;
        }
        // Beside the collapsed drawer, five columns wide.
        let top = session_top_row(
            usize::from(COLS) - 5,
            "Ended",
            &["Failed (signal 1)", "", SESSIONS_HINT],
        );
        let beside: Vec<String> = lines
            .iter()
            .map(|line| line.chars().skip(5).collect())
            .collect();
        beside[0] == top
            && beside.iter().any(|line| line.trim() == NO_CONTENT)
            && beside.iter().any(|line| line.trim() == "Failed (signal 1)")
    });
    kept(&package, &watched("Later"), "finish");
    terminal.send("\x07").unwrap();
    shows_row(&mut terminal, "Later");
    // Retries of Lost stopped once discovery proved it gone, and Ended was
    // never retried: the supervisor schedules a retry, and logs it, as it
    // takes a loss, so once the monitor has exited its log holds every
    // retry it ever scheduled. A retry scheduled before that proof can still
    // have been starting as it came (#2478), so Lost has at most a client for
    // each one scheduled, beside its first.
    terminal.send("\x1dx").unwrap();
    support::assert_released(&package, &mut terminal, 0);
    assert_eq!(retry_delays(&package, &lost), scheduled, "Lost retried");
    assert!(retry_delays(&package, &ended).is_empty(), "Ended retried");
    let made = instances(&package, &lost, monitor);
    let most = 1 + scheduled.len();
    assert!(made <= most, "{made} clients of Lost, {most} accounted for");
    assert_eq!(instances(&package, &ended, monitor), 1);
    // A real listing reclaims the killed daemon's stale metadata.
    package.list();
    finish_sessions(&package, "finish");
    package.assert_clean();
}

/// The delays the monitor's general log says it scheduled for `id`'s
/// retries, in order.
fn retry_delays(package: &Package, id: &str) -> Vec<u64> {
    let session = format!("session={id}");
    monitor_logs(package)
        .lines()
        .filter(|line| line.contains("client retry scheduled") && line.contains(&session))
        .map(|line| {
            let delay = line.split("delay_ms=").nth(1).unwrap();
            delay.split_whitespace().next().unwrap().parse().unwrap()
        })
        .collect()
}

/// REC-01 (Monitor, Fault: missing library, repaired installation,
/// permanently rejected protocol; visible exponential retry with jitter and
/// cap), LIB-02 (Monitor: a library error stays on its rows) and DSC-05
/// (Monitor, Fault: every row unavailable): with its version's client
/// library missing, every row is Unavailable and the monitor stays open,
/// still discovering a newly appearing session; selected, that row shows no
/// terminal content, its condition and exactly `Reconnecting...`, the
/// loader's diagnostic in its top row's error slot. Once the installation
/// is repaired, the real session connects by itself and is listed Running,
/// not selected, as an explicit selection came first. The other row's
/// daemon lacks
/// `monitor-v1`, a permanent rejection: it says it is not reconnecting and
/// is never retried, while a session whose daemon keeps hanging up before
/// answering its Open is retried with delays doubling from
/// `retry.initial_ms`, each within its jitter, held at `retry.cap_ms`.
#[test]
fn failed_clients_retry_with_backoff_until_repaired_or_rejected_for_good() {
    const REJECTING: &str = "0d5c0000-0000-4000-8000-0000000000d2";
    const FLAKY: &str = "0d5c0000-0000-4000-8000-0000000000d3";
    let package = Package::private();
    without_first_run_toast(&package);
    limits_config(
        &package,
        json!({"retry": {"initial_ms": 200, "cap_ms": 800, "jitter_percent": 10}}),
    );
    kept(&package, &watched("Fixed"), "finish");
    let library = package
        .executable_home()
        .join(VERSION)
        .join(support::LIBRARY);
    let moved = library.with_file_name(format!("{}.moved", support::LIBRARY));
    fs::rename(&library, &moved).unwrap();
    let mut terminal = outer(&package, "c2 monitor");
    terminal.send("\x07").unwrap();
    terminal.send("Fixed").unwrap();
    whole_frame_shows(&terminal, "Fixed unavailable", |screen| {
        drawer_row(screen, |row| row.starts_with("Unavailable /bin/bash"))
    });
    terminal.send("\x7f".repeat(5)).unwrap();
    searching(&terminal, "");
    let ear = Ear::default();
    let rejecting = FakeDaemon::start(
        &package,
        REJECTING,
        "2099-01-01T00:00:00.000Z",
        Answer::Bare(REJECTING),
        &ear,
    );
    listed_with(&terminal, "Unavailable", &format!("fake {REJECTING}"));
    // Opened before any row existed, the large drawer highlights none until
    // it is opened again.
    terminal.send(ESCAPE).unwrap();
    drawer_closed(&terminal);
    terminal.send("\x07").unwrap();
    // Both rows retry, and each retry moves its row to the top as it enters
    // its condition again (DSC-01), so the highlight is put on the rejecting
    // row by searching for it, never by moving it to where the row was.
    terminal.send(REJECTING).unwrap();
    whole_frame_shows(&terminal, "the rejecting row alone", |screen| {
        let Some(large) = support::drawer::large(screen) else {
            return false;
        };
        let listed: Vec<_> = large
            .rows
            .iter()
            .filter(|row| row.status == "Unavailable")
            .collect();
        // The search matches the whole title, which the list cuts.
        matches!(listed[..], [row] if row.label.contains("fake 0d5c")
            && support::drawer::highlighted(&terminal, &large) == [row.at])
    });
    terminal.send("\r").unwrap();
    let missing = |lines: &[&str]| {
        lines[0].starts_with(&format!("fake {REJECTING}   "))
            && lines.iter().any(|line| line.trim() == NO_CONTENT)
            && lines.iter().any(|line| line.trim() == RECONNECTING)
    };
    read_only_frame(
        &terminal,
        ("Unavailable", ""),
        "the missing library",
        missing,
    );
    fs::rename(&moved, &library).unwrap();
    read_only_frame(
        &terminal,
        ("Unavailable", ""),
        "the permanent rejection",
        |lines| {
            lines
                .iter()
                .any(|line| line.trim().starts_with("Not reconnecting: "))
                && !lines.iter().any(|line| line.contains(RECONNECTING))
        },
    );
    terminal.send("\x07").unwrap();
    listed_with(&terminal, RUNNING, "Fixed");
    terminal.send(ESCAPE).unwrap();
    drawer_closed(&terminal);
    let monitor = monitor_process(&package).0;
    let rejected = instances(&package, REJECTING, monitor);
    let flaky = FakeDaemon::start(
        &package,
        FLAKY,
        "2099-01-01T00:00:01.000Z",
        Turns::answer(vec![vec![Act::Close]]),
        &ear,
    );
    let reached = climon2_test_term::give_up::poll_for(|| {
        (retry_delays(&package, FLAKY).len() >= 5).then_some(())
    });
    assert!(reached.is_some(), "the flaky session was not retried");
    let delays = retry_delays(&package, FLAKY);
    let ranges = [180..=220, 360..=440, 720..=800, 720..=800, 720..=800];
    for (delay, range) in delays.iter().zip(ranges) {
        assert!(range.contains(delay), "{delays:?}");
    }
    assert_eq!(instances(&package, REJECTING, monitor), rejected);
    terminal.send("\x1dx").unwrap();
    support::assert_released(&package, &mut terminal, 0);
    drop((rejecting, flaky));
    finish_sessions(&package, "finish");
    package.assert_clean();
}

/// REC-01 (Monitor, Fault: a contained panic) and LIB-05 (Monitor: a
/// panicking instance stays on its own row): with the hooked library
/// panicking once in the monitor's process as a connection handles its
/// first frame, that session's first client fails, contained, while the
/// other session connects; the failed one is retried passively, connects,
/// and the first row to become eligible is selected and acquired. Fault
/// hooks are absent from release archives, so this returns early there.
#[test]
fn a_contained_panic_is_retried_on_its_own_row() {
    if archive() {
        return;
    }
    let package = Package::new();
    without_first_run_toast(&package);
    let first = kept(&package, &watched("First"), "finish");
    let second = kept(&package, &watched("Second"), "finish");
    let mut terminal = outer(&package, "CLIMON2_LIBRARY_FAULT=panic:receive c2 monitor");
    terminal.send("\x07").unwrap();
    for label in ["First", "Second"] {
        listed_with(&terminal, RUNNING, label);
    }
    terminal.send(ESCAPE).unwrap();
    drawer_closed(&terminal);
    let retried: Vec<_> = [&first, &second]
        .into_iter()
        .filter(|id| !retry_delays(&package, id).is_empty())
        .collect();
    assert_eq!(retried.len(), 1, "{retried:?}");
    let monitor = monitor_process(&package).0;
    assert_eq!(instances(&package, retried[0], monitor), 2);
    terminal.send("\x1dx").unwrap();
    support::assert_released(&package, &mut terminal, 0);
    finish_sessions(&package, "finish");
    package.assert_clean();
}

/// The memory limits that admit the largest session at exactly its
/// mandatory allocation (#167): a session's model may hold 16,966,087
/// bytes, its client budget less the library's share and the held copy
/// (#476); quick, unjittered
/// retries; and starts and operations the fakes leave unanswered, and
/// deliveries a loaded host applies slowly, waiting as long as a test may.
fn tight_model(package: &Package) {
    limits_config(
        package,
        json!({
            "memory": {"client_bytes": MODEL_AND_PAGE},
            "retry": {"initial_ms": 300, "cap_ms": 300, "jitter_percent": 0},
            "deadlines": {"start_ms": 600_000, "operation_ms": 600_000, "delivery_stall_ms": 600_000},
        }),
    );
}

/// A Display of the restoration or output of period 1, restoration 1.
fn display(bytes: &[u8]) -> Act {
    display_of(1, bytes)
}

/// A Display of period 1's restoration `restoration`, or of its output.
fn display_of(restoration: u8, bytes: &[u8]) -> Act {
    let mut body = [0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, restoration].to_vec();
    body.extend(bytes);
    Act::Raw(0x49, body)
}

/// A first client granted control by succession in the background and
/// restored to `text` at 120x29.
fn restored_by_succession(title: &str, text: &[u8]) -> Vec<Act> {
    let authority = json!({"period": "1", "restoration_id": "1"});
    let geometry = json!({"cols": 120, "rows": 29});
    vec![
        opened_selecting(false, false),
        initial_metadata(title, None, None),
        Act::Send(
            0x46,
            json!({"period": "1", "restoration_id": "1", "geometry": geometry, "reason": "successor"}),
        ),
        Act::Send(
            0x48,
            json!({"period": "1", "restoration_id": "1", "geometry": geometry, "last_screen": false}),
        ),
        display(text),
        Act::Send(0x4a, authority),
    ]
}

/// LIM-03 (Monitor, Fault: rejected updates, little received history; owner
/// decisions on #119: retried passively with backoff, the client budget
/// split), LIM-01 (Monitor: the model's share of the client budget), REC-01
/// and REC-02 (Monitor: the recovery overlay and reconnect), against fake
/// daemons: with the client budget at the largest session's mandatory
/// allocation, Bloated's model may hold 16,966,087 bytes. Restored and
/// selected, it receives a line, then a second restoration, staged beside
/// the first, with more combining marks on one cell than that limit holds
/// (1,280,000, 16 bytes each). The session becomes unavailable: its row
/// keeps the lines its applied restoration and output left read-only, the
/// refused restoration never shown, under the tab
/// `Unavailable · Reconnecting... · read-only history`, its top row's error slot says the model is over its
/// 16,966,087-byte limit, and its client is retried passively in a new
/// instance. The daemon holds that instance's Open until the test has seen
/// the dropped session, so however slowly the test looks, the retry has not
/// replaced it (#1218); then it opens to the take control screen.
/// The other session's client goes on: its later title reaches the large
/// drawer.
#[test]
fn a_session_over_its_memory_limit_becomes_unavailable_read_only_and_is_retried() {
    const ID: &str = "0d5c0000-0000-4000-8000-0000000000e1";
    const OTHER: &str = "0d5c0000-0000-4000-8000-0000000000e2";
    let package = Package::new();
    without_first_run_toast(&package);
    tight_model(&package);
    let home = package.isolation.home();
    let mut first = restored_by_succession("Bloated", b"\r\nSAFE-LINE");
    first.push(Act::Await(home.join("bloat")));
    first.push(display(b"\r\nLIVE-LINE"));
    first.push(Act::Send(
        0x48,
        json!({"period": "1", "restoration_id": "2", "geometry": {"cols": 120, "rows": 29}, "last_screen": false}),
    ));
    let marks = "\u{301}".repeat(32_000);
    first.push(display_of(2, format!("e{marks}").as_bytes()));
    for _ in 1..40 {
        first.push(display_of(2, marks.as_bytes()));
    }
    let later = vec![
        Act::Hold(home.join("answer")),
        opened_selecting(false, false),
        initial_metadata("Bloated", None, None),
    ];
    let ear = Ear::default();
    let bloated = FakeDaemon::start(
        &package,
        ID,
        "2099-01-01T00:00:00.000Z",
        Turns::answer(vec![first, later]),
        &ear,
    );
    let other = FakeDaemon::start(
        &package,
        OTHER,
        "2098-01-01T00:00:00.000Z",
        serving(vec![
            opened_selecting(false, false),
            initial_metadata("Other", None, None),
            Act::Await(home.join("retitle")),
            Act::Send(TITLE_CHANGED, json!({"title": "Other later"})),
        ]),
        &ear,
    );
    let mut terminal = outer(&package, "c2 monitor");
    terminal.send("\x07").unwrap();
    listed_with(&terminal, "Unavailable", "Bloated");
    listed_with(&terminal, "Unavailable", "Other");
    // Reopened over its rows, the large drawer highlights one.
    terminal.send(ESCAPE).unwrap();
    drawer_closed(&terminal);
    terminal.send("\x07").unwrap();
    enter_on(&mut terminal, "Bloated");
    read_only_frame(
        &terminal,
        ("Unavailable", "Restoring"),
        "the background restoration",
        |lines| lines[2].trim_end() == "SAFE-LINE",
    );
    fs::write(home.join("bloat"), b"").unwrap();
    let error = "Bloated | terminal model over its limit: ";
    let kept =
        |lines: &[&str]| lines[2].trim_end() == "SAFE-LINE" && lines[3].trim_end() == "LIVE-LINE";
    whole_frame_shows(&terminal, "the dropped session read-only", |screen| {
        let lines: Vec<_> = screen.lines().collect();
        lines.len() == usize::from(ROWS)
            && top_says(lines[0], error)
            && kept(&lines)
            && tabbed(&lines, "Unavailable · Reconnecting... · read-only history")
    });
    let reasons = monitor_logs(&package);
    assert!(
        reasons.contains("16966087 allowed"),
        "the model's limit is its share: {reasons}"
    );
    fs::write(home.join("retitle"), b"").unwrap();
    fs::write(home.join("answer"), b"").unwrap();
    read_only_frame(
        &terminal,
        ("Unavailable", NOT_CONTROLLING),
        "the take control screen after the passive retry",
        |lines| {
            lines.iter().any(|line| line.trim() == NOT_CONTROLLED_HERE)
                && !lines.iter().any(|line| line.contains(RECONNECTING))
        },
    );
    terminal.send("\x07").unwrap();
    listed_with(&terminal, "Unavailable", "Other later");
    terminal.send(ESCAPE).unwrap();
    drawer_closed(&terminal);
    terminal.send("\x1dx").unwrap();
    support::assert_released(&package, &mut terminal, 0);
    assert_eq!(heard(&ear, Heard::Served).len(), 2, "one passive retry");
    drop((bloated, other));
    package.assert_clean();
}

/// LIM-05 (Monitor, Fault: generation exhaustion; hooked only, as test
/// hooks start the monitor's generations near exhaustion), REC-02 (Monitor:
/// the protected cache survives), against a fake daemon that hangs up on
/// every client: the first, in generation 18,446,744,073,709,551,614,
/// restores Kept in the background and is lost once selected; its passive
/// retry, in the last generation, is lost too. The next attempt is never
/// made: Kept keeps its restored line read-only under a tab saying `Not
/// reconnecting: connection generations are exhausted`, which its top
/// row's error slot also says, and no third client ever reaches the daemon
/// or makes a library log.
#[test]
fn a_session_whose_generations_are_exhausted_keeps_its_cache_and_stops() {
    if archive() {
        return;
    }
    const ID: &str = "0d5c0000-0000-4000-8000-0000000000e3";
    let package = Package::new();
    without_first_run_toast(&package);
    limits_config(
        &package,
        json!({
            "retry": {"initial_ms": 300, "cap_ms": 300, "jitter_percent": 0},
            "deadlines": {"operation_ms": 600_000},
        }),
    );
    let home = package.isolation.home();
    let mut first = restored_by_succession("Kept", b"\r\nCACHED-LINE");
    first.extend([Act::Await(home.join("drop")), Act::Close]);
    let later = vec![
        opened_selecting(false, false),
        initial_metadata("Kept", None, None),
        Act::Close,
    ];
    let ear = Ear::default();
    let fake = FakeDaemon::start(
        &package,
        ID,
        "2099-01-01T00:00:00.000Z",
        Turns::answer(vec![first, later]),
        &ear,
    );
    let mut terminal = outer(
        &package,
        "CLIMON2_MONITOR_FIRST_GENERATION=18446744073709551614 c2 monitor",
    );
    terminal.send("\x07").unwrap();
    listed_with(&terminal, "Unavailable", "Kept");
    terminal.send(ESCAPE).unwrap();
    drawer_closed(&terminal);
    terminal.send("\x07").unwrap();
    enter_on(&mut terminal, "Kept");
    let cached = |lines: &[&str]| lines[2].trim_end() == "CACHED-LINE";
    read_only_frame(
        &terminal,
        ("Unavailable", "Restoring"),
        "the background restoration",
        cached,
    );
    fs::write(home.join("drop"), b"").unwrap();
    let exhausted = "connection generations are exhausted";
    let tab = format!("Unavailable · Not reconnecting: {exhausted} · read-only history");
    let top = session_top_row(
        usize::from(COLS),
        &format!("Kept | {exhausted}"),
        &["Unavailable", READ_ONLY, SESSIONS_HINT],
    );
    whole_frame_shows(&terminal, "the exhausted session read-only", |screen| {
        let lines: Vec<_> = screen.lines().collect();
        lines.len() == usize::from(ROWS)
            && lines[0] == top
            && cached(&lines)
            && tabbed(&lines, &tab)
    });
    let monitor = monitor_process(&package).0;
    // Two retries were scheduled: the passive retry, and the one that
    // found the generations exhausted as it started.
    let scheduled = retry_delays(&package, ID);
    assert_eq!(scheduled.len(), 2, "{scheduled:?}");
    // The supervisor schedules a retry, and logs it, as it takes the loss
    // it shows: once the monitor has exited, its log holds every retry it
    // ever scheduled, and a retry is only ever made once scheduled.
    terminal.send("\x1dx").unwrap();
    support::assert_released(&package, &mut terminal, 0);
    assert_eq!(
        retry_delays(&package, ID),
        scheduled,
        "a retry was scheduled"
    );
    assert_eq!(heard(&ear, Heard::Served).len(), 2);
    assert_eq!(instances(&package, ID, monitor), 2);
    drop(fake);
    package.assert_clean();
}

/// Waits until the host's mouse tracking is the monitor's own button-event
/// tracking (1002), or with `level` 1000 click-only or 1003 any-event
/// tracking, as the bytes the monitor wrote set it.
fn host_tracks(terminal: &Terminal, level: u16) {
    give_up::until(|gave_up| {
        let modes = terminal.modes();
        let tracking = (modes.mouse, modes.mouse_drag, modes.mouse_motion);
        let expected = (true, level == 1002, level == 1003);
        if tracking == expected {
            return Some(());
        }
        assert!(!gave_up, "host mouse tracking {tracking:?}, not {level}");
        None
    });
}

/// INP-05 (Monitor; owner decision on #111): the host mirrors the mouse
/// tracking level of the application taking input, so an application
/// asking for any-event tracking (1003) gets motion with no button held,
/// and one asking for clicks only (1000) gets no drags from the host. The
/// host returns to the monitor's own button-event tracking (1002) while
/// the application reports nothing, while the large drawer covers it, and
/// while another client's takeover has it, and mirrors it again once it
/// takes input again; leaving restores the baseline.
#[test]
fn the_host_mirrors_the_application_mouse_tracking_level() {
    let package = Package::new();
    without_first_run_toast(&package);
    let id = kept(&package, &watched("Track"), "finish");
    let mut terminal = outer(&package, "c2 monitor");
    ready_at(&mut terminal, "Track", RUNNING, "29 120");
    host_tracks(&terminal, 1002);
    set_modes(
        &package,
        &terminal,
        "Track",
        b"\x1b[?1003h\x1b[?1006h",
        "T3",
    );
    host_tracks(&terminal, 1003);
    terminal.send("\x1b[<35;6;4M").unwrap();
    received_by(&package, "Track", b"\x1b[<35;6;3M");
    terminal.send("\x07").unwrap();
    shows_row(&mut terminal, "║Running Track");
    host_tracks(&terminal, 1002);
    terminal.send(ESCAPE).unwrap();
    drawer_closed(&terminal);
    host_tracks(&terminal, 1003);
    set_modes(
        &package,
        &terminal,
        "Track",
        b"\x1b[?1003l\x1b[?1000h",
        "T1",
    );
    host_tracks(&terminal, 1000);
    set_modes(&package, &terminal, "Track", b"\x1b[?1000l", "T0");
    host_tracks(&terminal, 1002);
    set_modes(&package, &terminal, "Track", b"\x1b[?1003h", "T4");
    host_tracks(&terminal, 1003);
    let other = attach(&package, &id);
    shows(&mut terminal, &take_control_screen("Track", RUNNING));
    host_tracks(&terminal, 1002);
    detach(other);
    ready_at(&mut terminal, "Track", RUNNING, "29 120");
    host_tracks(&terminal, 1003);
    terminal.send("\x1dx").unwrap();
    support::assert_released(&package, &mut terminal, 0);
    assert_eq!(terminal.title().as_deref(), Some(TITLE));
    finish_sessions(&package, "finish");
    package.assert_clean();
}

/// INP-05 (Monitor: application, chrome and large drawer cases) and INP-04
/// (Monitor: a modal in the middle of a gesture): with button-event
/// tracking in SGR form, a click below the top row reaches the application
/// one row up, a drag that strays onto the top row is reported at the
/// application's first row, and the wheel reaches it at the bottom row. A
/// gesture that begins on the top row, off its label, hint and links slot,
/// stays the monitor's over the application. When the large drawer opens in the middle of a drag, the rest
/// of the drag is discarded through its release, even once the large drawer
/// has closed, and clicks in the large drawer reach no application, nor
/// does one outside it, which closes it. In the
/// single-byte encoding a click and its release arrive as button 0 and 3,
/// and with reporting off nothing arrives.
#[test]
fn mouse_events_reach_the_application_translated_and_keep_their_gesture() {
    let package = Package::new();
    without_first_run_toast(&package);
    kept(&package, &watched("Mouse"), "finish");
    let mut terminal = outer(&package, "c2 monitor");
    ready_at(&mut terminal, "Mouse", RUNNING, "29 120");
    set_modes(
        &package,
        &terminal,
        "Mouse",
        b"\x1b[?1002h\x1b[?1006h",
        "M1",
    );
    terminal.send("\x1b[<0;5;3M\x1b[<0;5;3m").unwrap();
    let mut expected = b"\x1b[<0;5;2M\x1b[<0;5;2m".to_vec();
    received_by(&package, "Mouse", &expected);
    terminal
        .send("\x1b[<0;7;4M\x1b[<32;8;1M\x1b[<0;8;1m\x1b[<65;2;30M")
        .unwrap();
    expected.extend(b"\x1b[<0;7;3M\x1b[<32;8;1M\x1b[<0;8;1m\x1b[<65;2;29M");
    received_by(&package, "Mouse", &expected);
    // The press is on the status bar's status slot, right of the label:
    // a click on the label opens the annotations editor (CHR-06, #861).
    terminal
        .send("\x1b[<0;20;1M\x1b[<32;20;5M\x1b[<0;20;5ma")
        .unwrap();
    expected.extend(b"a");
    received_by(&package, "Mouse", &expected);

    terminal.send("\x1b[<0;4;4M").unwrap();
    expected.extend(b"\x1b[<0;4;3M");
    received_by(&package, "Mouse", &expected);
    terminal.send("\x07").unwrap();
    shows_row(&mut terminal, "║Running Mouse");
    terminal.send("\x1b[<32;5;5M").unwrap();
    terminal.send(ESCAPE).unwrap();
    drawer_closed(&terminal);
    terminal
        .send("\x1b[<32;6;6M\x1b[<0;6;6m\x1b[<0;9;9M\x1b[<0;9;9m")
        .unwrap();
    expected.extend(b"\x1b[<0;9;8M\x1b[<0;9;8m");
    received_by(&package, "Mouse", &expected);
    terminal.send("\x07").unwrap();
    shows_row(&mut terminal, "║Running Mouse");
    terminal.send("\x1b[<0;40;3M\x1b[<0;40;3m").unwrap();
    // Outside the list, a press closes it and is used up with the rest of
    // its gesture.
    terminal
        .send("\x1b[<0;4;9M\x1b[<32;9;9M\x1b[<0;9;9m")
        .unwrap();
    drawer_closed(&terminal);
    terminal.send("c").unwrap();
    expected.extend(b"c");
    received_by(&package, "Mouse", &expected);

    set_modes(&package, &terminal, "Mouse", b"\x1b[?1006l", "M2");
    terminal.send("\x1b[<0;5;3M\x1b[<0;5;3m").unwrap();
    expected.extend(b"\x1b[M\x20\x25\x22\x1b[M\x23\x25\x22");
    received_by(&package, "Mouse", &expected);
    set_modes(&package, &terminal, "Mouse", b"\x1b[?1002l", "M0");
    terminal.send("\x1b[<0;5;3M\x1b[<0;5;3mb").unwrap();
    expected.extend(b"b");
    received_by(&package, "Mouse", &expected);
    terminal.send("\x1dx").unwrap();
    support::assert_released(&package, &mut terminal, 0);
    assert_eq!(terminal.title().as_deref(), Some(TITLE));
    finish_sessions(&package, "finish");
    package.assert_clean();
}

/// FOC-01 (Monitor: application focus cases): application focus follows
/// selection, menus and host focus, each change once. Alpha, selected, ready
/// and assumed host-focused, enables focus reporting and receives focus in
/// once. Opening the large drawer sends focus out, closing it focus in; the
/// host's focus out sends focus out, and a second focus out or a menu
/// opened while the host is unfocused sends nothing more, until the host's
/// focus in. Switching to Beta sends Alpha focus out when the large drawer
/// opens and Beta its focus once ready; switching back focuses Alpha and
/// unfocuses Beta, once each.
#[test]
fn application_focus_follows_selection_menus_and_host_focus_once_each() {
    let package = Package::new();
    without_first_run_toast(&package);
    // After an empty start Alpha, the first to appear, is the initial
    // selection (#266); Beta comes after it.
    let mut terminal = outer(&package, "c2 monitor");
    opened(&mut terminal);
    kept(&package, &watched("Alpha"), "finish");
    ready_at(&mut terminal, "Alpha", RUNNING, "29 120");
    kept(&package, &watched("Beta"), "finish");
    set_modes(&package, &terminal, "Alpha", b"\x1b[?1004h", "F1");
    let mut alpha = b"\x1b[I".to_vec();
    received_by(&package, "Alpha", &alpha);
    terminal.send("\x07").unwrap();
    alpha.extend(b"\x1b[O");
    received_by(&package, "Alpha", &alpha);
    terminal.send(ESCAPE).unwrap();
    alpha.extend(b"\x1b[I");
    received_by(&package, "Alpha", &alpha);
    terminal.send("\x1b[O").unwrap();
    alpha.extend(b"\x1b[O");
    received_by(&package, "Alpha", &alpha);
    terminal.send("\x1b[O\x07").unwrap();
    shows_row(&mut terminal, "║Running Alpha");
    // Escape closes the large drawer; the host then reports focus in.
    terminal.send(ESCAPE).unwrap();
    alpha.extend(b"\x1b[I");
    received_by(&package, "Alpha", &alpha);

    terminal.send("\x07").unwrap();
    alpha.extend(b"\x1b[O");
    received_by(&package, "Alpha", &alpha);
    listed_with(&terminal, RUNNING, "Beta");
    enter_on(&mut terminal, "Beta");
    ready_at(&mut terminal, "Beta", RUNNING, "29 120");
    set_modes(&package, &terminal, "Beta", b"\x1b[?1004h", "F2");
    let mut beta = b"\x1b[I".to_vec();
    received_by(&package, "Beta", &beta);
    terminal.send("\x07").unwrap();
    beta.extend(b"\x1b[O");
    received_by(&package, "Beta", &beta);
    enter_on(&mut terminal, "Alpha");
    alpha.extend(b"\x1b[I");
    received_by(&package, "Alpha", &alpha);
    terminal.send("\x1dx").unwrap();
    support::assert_released(&package, &mut terminal, 0);
    assert_eq!(terminal.title().as_deref(), Some(TITLE));
    received_by(&package, "Alpha", &alpha);
    received_by(&package, "Beta", &beta);
    finish_sessions(&package, "finish");
    package.assert_clean();
}

/// FOC-02 (Monitor; owner decisions on #111): missing focus support is a
/// documented limitation only, never shown. A host that never reports
/// focus (this test host) leaves sessions usable with focus assumed: Real,
/// served by a daemon with `focus-v1`, takes typed input. A session whose
/// daemon lacks `focus-v1` shows nothing about it in its top row.
#[test]
fn without_focus_support_sessions_stay_usable_and_nothing_is_shown() {
    let package = Package::new();
    without_first_run_toast(&package);
    limits_config(
        &package,
        serde_json::json!({"deadlines": {"operation_ms": 600_000}}),
    );
    kept(&package, &watched("Real"), "finish");
    let ear = Ear::default();
    let unfocused = Answer::Unfocused(std::sync::Arc::new(vec![
        opened_selecting(true, false),
        initial_metadata("plain", Some(wire_status("idle", &utc(1))), None),
    ]));
    let fake = FakeDaemon::start(
        &package,
        fake_id(0xd1),
        "2026-01-01T00:00:01.000Z",
        unfocused,
        &ear,
    );
    let mut terminal = outer(&package, "c2 monitor");
    // Initial selection picks one of the two; both are listed by then.
    // Until the status bar slides in (#860) the top row is the session's
    // own first row, and the bar's arrival moves every row below it down
    // one, a large drawer's rows too (#1048).
    whole_frame_shows(&terminal, "a selection", |screen| {
        let top = screen.lines().next().unwrap_or_default();
        let bar = top.trim_end().ends_with(SESSIONS_HINT);
        bar && ["Real", "plain"].iter().any(|label| top_says(top, label))
    });
    terminal.send("\x07").unwrap();
    enter_on(&mut terminal, "Real");
    ready_at(&mut terminal, "Real", RUNNING, "29 120");
    terminal.send("u").unwrap();
    received_by(&package, "Real", b"u");
    terminal.send("\x07").unwrap();
    enter_on(&mut terminal, "plain");
    let fields = ["Idle", "Acquiring", SESSIONS_HINT];
    let top = session_top_row(usize::from(COLS), "plain", &fields);
    top_row_is(&mut terminal, &top);
    terminal.send("\x1dx").unwrap();
    support::assert_released(&package, &mut terminal, 0);
    assert_eq!(terminal.title().as_deref(), Some(TITLE));
    drop(fake);
    finish_sessions(&package, "finish");
    package.assert_clean();
}

/// Has the [`watched`] session `title` write `bytes`, as [`set_modes`]
/// does, without waiting for them to show; first it waits until the
/// session has written, and removed, what it was given before, so the
/// removal never takes these.
fn emit(package: &Package, title: &str, bytes: &[u8]) {
    let home = package.isolation.home();
    let pending = home.join(format!("{title}.mode"));
    let reached = climon2_test_term::give_up::poll_for(|| (!pending.exists()).then_some(()));
    assert!(reached.is_some(), "{title} never wrote its bytes");
    let staged = home.join(format!("{title}.mode.new"));
    fs::write(&staged, bytes).unwrap();
    fs::rename(&staged, home.join(format!("{title}.mode"))).unwrap();
}

/// `line<n>` for each `n` in `numbers`, two digits at least, each on a new
/// line with the rest of that line erased.
fn numbered(numbers: std::ops::RangeInclusive<u32>) -> Vec<u8> {
    numbers
        .flat_map(|number| format!("\r\nline{number:02}\x1b[K").into_bytes())
        .collect()
}

/// Waits until a whole frame's top row is `top` and each host row in
/// `rows` starts with its text.
fn frame_rows(terminal: &Terminal, top: &str, rows: &[(usize, &str)]) {
    whole_frame_shows(terminal, &format!("{top:?} over {rows:?}"), |screen| {
        let lines: Vec<_> = screen.lines().collect();
        lines.first() == Some(&top)
            && rows
                .iter()
                .all(|(row, text)| lines.get(*row).is_some_and(|line| line.starts_with(text)))
    });
}

/// A wheel notch up (back) or down over the session's canvas.
const WHEEL_UP: &str = "\x1b[<64;10;10M";
const WHEEL_DOWN: &str = "\x1b[<65;10;10M";
/// Wheel notches that one host read holds whole: within 1,000 bytes, which
/// the terminal's input queue holds before a write to it waits (1,024 bytes
/// on macOS, 4,095 on Linux).
const NOTCHES_PER_READ: usize = 1000 / WHEEL_UP.len();
/// The glossary's truncation notice.
const NOTICE: &str = "[climon2: older session scrollback was discarded]";

/// TRM-05 (Monitor; owner decisions on #112) and FOC-01 (Monitor, history
/// case): the wheel scrolls the selected session's normal history one row
/// a notch while the application does not report the mouse, `History`
/// shows in the control slot and the cursor, scrolled out of view, hides.
/// Output keeps the view anchored on the rows it shows. Typing returns it
/// live and reaches the application, which saw focus in once and no focus
/// change from scrolling, and so does a paste. Scrolled to the oldest row (`RAW`, history not
/// truncated, so no notice), 210 more rows with 200 history rows kept
/// evict it: the view moves to the truncation notice above the oldest row
/// kept, and one notch down leaves the notice. On the alternate screen the
/// wheel shows no history: it sends nothing, then cursor keys once the
/// application turns alternate scroll on, in its cursor mode. Nothing
/// reaches the host's native scrollback.
#[test]
fn the_wheel_scrolls_anchored_history_and_typing_returns_live() {
    let package = Package::new();
    without_first_run_toast(&package);
    limits_config(&package, json!({"history": {"max_rows": 200}}));
    kept(&package, &watched("Hist"), "finish");
    let mut terminal = outer(&package, "c2 monitor");
    ready_at(&mut terminal, "Hist", RUNNING, "29 120");
    let native = terminal.history();
    let live = session_top_row(
        usize::from(COLS),
        "Hist",
        &[RUNNING, CONTROLLING, SESSIONS_HINT],
    );
    let history = session_top_row(
        usize::from(COLS),
        "Hist",
        &[RUNNING, "History", SESSIONS_HINT],
    );

    emit(
        &package,
        "Hist",
        &[&b"\x1b[?1004h"[..], &numbered(1..=60)].concat(),
    );
    received_by(&package, "Hist", b"\x1b[I");
    frame_rows(&terminal, &live, &[(1, "line32"), (29, "line60")]);
    terminal.send(WHEEL_UP.repeat(3)).unwrap();
    frame_rows(
        &terminal,
        &history,
        &[(1, "line29"), (3, "line31"), (4, "line32"), (29, "line57")],
    );
    assert!(!terminal.cursor().visible, "scrolled out of view");

    emit(
        &package,
        "Hist",
        &[&numbered(61..=65)[..], b"\x1b[1;1HMARKER\x1b[29;7H"].concat(),
    );
    frame_rows(
        &terminal,
        &history,
        &[(1, "line29"), (8, "line36"), (9, "MARKER"), (29, "line57")],
    );
    terminal.send("k").unwrap();
    received_by(&package, "Hist", b"\x1b[Ik");
    frame_rows(&terminal, &live, &[(1, "MARKER"), (29, "line65")]);
    cursor_at(&terminal, 29, 6);

    terminal.send(WHEEL_UP.repeat(60)).unwrap();
    frame_rows(&terminal, &history, &[(1, "RAW"), (2, "line01")]);
    emit(&package, "Hist", &numbered(66..=275));
    frame_rows(
        &terminal,
        &history,
        &[(1, NOTICE), (2, "line47"), (29, "line74")],
    );
    terminal.send(WHEEL_DOWN).unwrap();
    frame_rows(&terminal, &history, &[(1, "line47"), (29, "line75")]);

    // A paste returns the view live too; the application, without
    // bracketed paste, receives its payload alone.
    terminal.send("\x1b[200~j\x1b[201~").unwrap();
    received_by(&package, "Hist", b"\x1b[Ikj");
    frame_rows(&terminal, &live, &[(1, "line247"), (29, "line275")]);
    emit(&package, "Hist", b"\x1b[?1049h\x1b[HALT");
    frame_rows(&terminal, &live, &[(1, "ALT"), (2, "")]);
    terminal.send(format!("{WHEEL_UP}{WHEEL_DOWN}a")).unwrap();
    received_by(&package, "Hist", b"\x1b[Ikja");
    frame_rows(&terminal, &live, &[(1, "ALT")]);
    emit(&package, "Hist", b"\x1b[?1007h\x1b[2;1HSCROLL");
    frame_rows(&terminal, &live, &[(2, "SCROLL")]);
    terminal.send(format!("{WHEEL_UP}{WHEEL_DOWN}b")).unwrap();
    received_by(&package, "Hist", b"\x1b[Ikja\x1b[A\x1b[Bb");
    emit(&package, "Hist", b"\x1b[?1h\x1b[3;1HCURSOR");
    frame_rows(&terminal, &live, &[(3, "CURSOR")]);
    terminal.send(format!("{WHEEL_UP}c")).unwrap();
    received_by(&package, "Hist", b"\x1b[Ikja\x1b[A\x1b[Bb\x1bOAc");
    emit(&package, "Hist", b"\x1b[?1049l");
    frame_rows(&terminal, &live, &[(29, "line275")]);

    assert_eq!(terminal.history(), native, "no native scrollback");
    terminal.send("\x1dx").unwrap();
    support::assert_released(&package, &mut terminal, 0);
    assert_eq!(terminal.title().as_deref(), Some(TITLE));
    finish_sessions(&package, "finish");
    package.assert_clean();
}

/// LIM-03 (Monitor: history bounded by its bytes, explicit truncation, the
/// newest page kept; #119): with `memory.history_bytes_per_session` at its
/// least, the history holding a 500x200 session's page (12,115,200
/// bytes), a 120x29 session that writes 8,000 lines, far fewer than
/// `history.max_rows`, keeps only the newest of them: its live page ends
/// at the last line, and scrolled to its oldest row the view shows the
/// truncation notice above a line written after the first thousand. The
/// session receives none of the wheel's bytes.
#[test]
fn history_past_its_byte_budget_is_discarded_oldest_first_with_its_notice() {
    let package = Package::new();
    without_first_run_toast(&package);
    limits_config(
        &package,
        json!({"memory": {"history_bytes_per_session": 12_115_200}}),
    );
    kept(&package, &watched("Deep"), "finish");
    let mut terminal = outer(&package, "c2 monitor");
    ready_at(&mut terminal, "Deep", RUNNING, "29 120");
    let live = controlled("Deep", RUNNING);
    emit(&package, "Deep", &numbered(1..=8000));
    frame_rows(&terminal, &live, &[(29, "line8000")]);
    let history = session_top_row(
        usize::from(COLS),
        "Deep",
        &[RUNNING, "History", SESSIONS_HINT],
    );
    let oldest_kept = |screen: &str| {
        let lines: Vec<_> = screen.lines().collect();
        let oldest = lines
            .get(2)
            .and_then(|line| line.trim_end().strip_prefix("line"));
        lines.first() == Some(&history.as_str())
            && lines.get(1).is_some_and(|line| line.starts_with(NOTICE))
            && oldest
                .and_then(|number| number.parse::<u32>().ok())
                .is_some_and(|number| number > 1000)
    };
    // 8,000 notches reach the oldest row, each host read holding whole
    // reports. A read that ended right after a report's Escape would
    // release that Escape to the session, which returns the view live (a
    // known limit of the release, monitor README), and a loaded monitor
    // that falls behind reads as much as its terminal holds, split anywhere.
    let monitor = monitor_process(&package).0;
    let notches = WHEEL_UP.repeat(8000);
    for read in notches.as_bytes().chunks(WHEEL_UP.len() * NOTCHES_PER_READ) {
        read_alone(&mut terminal, monitor, read);
    }
    whole_frame_shows(&terminal, "the oldest row kept", oldest_kept);
    received_by(&package, "Deep", b"");
    terminal.send("\x1dx").unwrap();
    support::assert_released(&package, &mut terminal, 0);
    finish_sessions(&package, "finish");
    package.assert_clean();
}

/// LIM-06 (Monitor: notification work; #119), NOT-02 (Monitor: the toast
/// queue under a storm): eight fake sessions each report 25 attention
/// episodes at once, each under a new title, 200 in all, while the
/// large drawer is opened and closed. Every row ends on its last episode, the
/// toasts stay within the queue's bound (the one shown, three waiting and
/// `More events occurred. Check sessions list`, so at most five bells),
/// and prefix+x exits.
#[test]
fn a_notification_storm_stays_within_the_toast_bound_while_input_responds() {
    let package = Package::new();
    without_first_run_toast(&package);
    limits_config(&package, json!({"deadlines": {"operation_ms": 120_000}}));
    let go = package.isolation.home().join("storm.go");
    let ear = Ear::default();
    let daemons: Vec<_> = (0..8u8)
        .map(|index| {
            let mut storm = vec![Act::Await(go.clone())];
            for episode in 1..=25u32 {
                if episode > 1 {
                    storm.push(episode_status("acknowledged", (episode - 1).into(), 2));
                }
                let title = format!("S{index}E{episode}");
                storm.push(Act::Send(TITLE_CHANGED, json!({"title": title})));
                storm.push(episode_status("needs_attention", episode.into(), 3));
            }
            let answer = with_status(
                &format!("S{index}"),
                wire_status("running", &utc(1)),
                None,
                storm,
            );
            FakeDaemon::start(
                &package,
                fake_id(0xf0 + index),
                "2026-01-01T00:00:00.000Z",
                answer,
                &ear,
            )
        })
        .collect();
    let mut terminal = outer(&package, "c2 monitor");
    terminal.send("\x07").unwrap();
    listed_with(&terminal, RUNNING, "S7");
    terminal.send(ESCAPE).unwrap();
    drawer_closed(&terminal);
    fs::write(&go, b"").unwrap();
    terminal.send("\x07").unwrap();
    for index in 0..8 {
        listed_with(&terminal, ATTENTION, &format!("S{index}E25"));
    }
    terminal.send(ESCAPE).unwrap();
    drawer_closed(&terminal);
    // The first toast's bell rings once its title has been written (owner
    // decision on #115, 2026-11-17).
    terminal
        .wait_for_host_signals(|signals| signals.contains(&HostSignal::Bell))
        .unwrap();
    assert!(bells(&terminal) <= 5, "{} bells", bells(&terminal));
    terminal.send("\x1dx").unwrap();
    support::assert_released(&package, &mut terminal, 0);
    assert!(bells(&terminal) <= 5, "{} bells", bells(&terminal));
    drop(daemons);
    package.assert_clean();
}

/// The status bar of a session whose label the host shows as `label` over
/// `cells` cells (its row text has a wide character's covered cell as a
/// blank, and no combining mark): a label as wide as the bar leaves no
/// room for any other item, so it is all the bar shows (#855, too narrow).
fn labelled(label: &str, cells: usize) -> String {
    format!("{label}{}", " ".repeat(usize::from(COLS) - cells))
}

/// TRM-06 (Monitor; owner decision on #112: nothing marquees): the label
/// is the latest nonempty title, literal. When it is as wide as the
/// status bar the bar drops every other item and shows it whole; one a
/// cell longer is truncated statically to end with `…`. A wide character
/// that would cross the limit leaves a blank cell instead, and combining
/// marks stay with their base. An empty title keeps the latest nonempty
/// one, and a status change does not move the truncated label.
#[test]
fn overflowing_titles_are_truncated_statically_with_an_ellipsis() {
    let package = Package::new();
    without_first_run_toast(&package);
    kept(&package, &watched("Title"), "finish");
    let mut terminal = outer(&package, "c2 monitor");
    ready_at(&mut terminal, "Title", RUNNING, "29 120");

    let fits = "a".repeat(120);
    retitle(&package, "Title", &fits);
    top_row_is(&mut terminal, &labelled(&fits, 120));
    retitle(&package, "Title", &"b".repeat(121));
    let cut = format!("{}…", "b".repeat(119));
    top_row_is(&mut terminal, &labelled(&cut, 120));
    retitle(&package, "Title", &format!("cc{}", "日".repeat(60)));
    let wide = format!("cc{}…", "日 ".repeat(58));
    top_row_is(&mut terminal, &labelled(&wide, 119));
    retitle(&package, "Title", &"e\u{301}".repeat(121));
    let combining = format!("{}…", "e".repeat(119));
    top_row_is(&mut terminal, &labelled(&combining, 120));
    let marks = terminal.cells(0);
    assert_eq!(marks[0].text, "e\u{301}");
    assert_eq!(marks[118].text, "e\u{301}");
    assert_eq!(marks[119].text, "…");
    retitle(&package, "Title", "");
    report_state(&package, "Title", "idle");
    // The bar has no room for the status: the list shows it changed.
    terminal.send("\x07").unwrap();
    shows_row(&mut terminal, "║Needs attention ");
    terminal.send(ESCAPE).unwrap();
    drawer_closed(&terminal);
    top_row_is(&mut terminal, &labelled(&combining, 120));
    terminal.send("\x1dx").unwrap();
    support::assert_released(&package, &mut terminal, 0);
    assert_eq!(terminal.title().as_deref(), Some(TITLE));
    finish_sessions(&package, "finish");
    package.assert_clean();
}

/// TRM-01 (Monitor; #108's note on #112): what an application draws
/// reaches the host faithfully. Each underline style keeps its style;
/// the cursor keeps its DECSCUSR shape and blink, and hides when the
/// application hides it; the 1049 alternate screen replaces the normal
/// one and leaving it restores the normal screen and cursor; a
/// synchronized update that spans two writes shows whole once it ends.
#[test]
fn underline_styles_cursor_styles_screens_and_synchronized_updates_reach_the_host() {
    let package = Package::new();
    without_first_run_toast(&package);
    kept(&package, &watched("Fid"), "finish");
    let mut terminal = outer(&package, "c2 monitor");
    ready_at(&mut terminal, "Fid", RUNNING, "29 120");
    let live = session_top_row(
        usize::from(COLS),
        "Fid",
        &[RUNNING, CONTROLLING, SESSIONS_HINT],
    );

    emit(
        &package,
        "Fid",
        b"\x1b[3;1H\x1b[4mS\x1b[4:2mD\x1b[4:3mC\x1b[4:4mO\x1b[4:5mA\x1b[0mN\x1b[5 q",
    );
    frame_rows(&terminal, &live, &[(3, "SDCOAN")]);
    let styles: Vec<_> = terminal.cells(3)[..6]
        .iter()
        .map(|cell| cell.rendition.underline)
        .collect();
    assert_eq!(
        styles,
        [
            Some(Underline::Single),
            Some(Underline::Double),
            Some(Underline::Curly),
            Some(Underline::Dotted),
            Some(Underline::Dashed),
            None,
        ]
    );
    cursor_at(&terminal, 3, 6);
    let cursor = terminal.cursor();
    assert_eq!((cursor.shape, cursor.blinking), (CursorShape::Bar, true));
    emit(&package, "Fid", b"\x1b[4 q\x1b[3;8HU");
    frame_rows(&terminal, &live, &[(3, "SDCOAN U")]);
    cursor_at(&terminal, 3, 8);
    let cursor = terminal.cursor();
    assert_eq!(
        (cursor.shape, cursor.blinking),
        (CursorShape::Underline, false)
    );
    emit(&package, "Fid", b"\x1b[?25l\x1b[3;10HH");
    frame_rows(&terminal, &live, &[(3, "SDCOAN U H")]);
    assert!(!terminal.cursor().visible);

    emit(&package, "Fid", b"\x1b[?25h\x1b[?1049h\x1b[2;2HALT");
    frame_rows(&terminal, &live, &[(1, ""), (2, " ALT"), (3, "")]);
    cursor_at(&terminal, 2, 4);
    emit(&package, "Fid", b"\x1b[?1049l");
    frame_rows(&terminal, &live, &[(3, "SDCOAN U H")]);
    cursor_at(&terminal, 3, 10);

    emit(&package, "Fid", b"\x1b[?2026h\x1b[5;1HHALF");
    emit(&package, "Fid", b"DONE\x1b[?2026l");
    frame_rows(&terminal, &live, &[(5, "HALFDONE")]);
    terminal.send("\x1dx").unwrap();
    support::assert_released(&package, &mut terminal, 0);
    assert_eq!(terminal.title().as_deref(), Some(TITLE));
    finish_sessions(&package, "finish");
    package.assert_clean();
}

/// Bash that titles its session `title`, then, until `$HOME/finish`
/// exists, prints `tick <n>` lines every 20 ms and appends each new `stty
/// size` of its terminal to `$HOME/<title>.sizes`.
fn ticking(title: &str) -> String {
    working(&format!(
        "printf '\\033]2;{title}\\007'; p=; i=0; \
         until [ -e \"$HOME/finish\" ]; do \
         s=$(stty size); if [ \"$s\" != \"$p\" ]; then echo \"$s\" >> \"$HOME/{title}.sizes\"; p=$s; fi; \
         i=$((i+1)); printf 'tick %d\\r\\n' \"$i\"; sleep 0.02; done"
    ))
}

/// Resizes the host to `rows` by `cols`, then waits until a whole frame
/// meets `done`, checking that every whole frame the monitor paints for
/// the new size is coherent: `Terminal too small` alone, or the `Tick`
/// session's top row over a canvas showing its output, never a blank or
/// partial one. Until the monitor has painted one frame laid out for the
/// new size (its top row too small, or the session's top row at the new
/// width), the host shows its own reflow of earlier frames and whatever a
/// frame painted for the old size makes of it, which is not judged.
fn resized_coherently(
    terminal: &mut Terminal,
    (rows, cols): (u16, u16),
    what: &str,
    done: impl Fn(&str) -> bool,
) {
    let laid_out: Vec<_> = ["Acquiring", "Restoring", CONTROLLING]
        .into_iter()
        .map(|control| {
            session_top_row(
                usize::from(cols),
                "Tick",
                &[RUNNING, control, SESSIONS_HINT],
            )
        })
        .collect();
    let started = std::cell::Cell::new(false);
    terminal.resize(rows, cols).unwrap();
    whole_frame_shows(terminal, what, |screen| {
        let mut lines = screen.lines();
        let top = lines.next().unwrap_or_default();
        let canvas: Vec<_> = lines.collect();
        let small = top.starts_with("Terminal too small");
        started.set(started.get() || small || laid_out.iter().any(|row| row == top));
        if !started.get() {
            return false;
        }
        let blank = canvas.iter().all(|row| row.trim().is_empty());
        let painted = top.starts_with("Tick") && canvas.iter().any(|row| row.starts_with("tick "));
        assert!(
            (small && blank) || painted,
            "an incoherent frame:\n{screen}"
        );
        done(screen)
    });
}

/// TRM-04 (Monitor): while the session prints continuously, host resizes
/// to a narrower host, to one too small and back each show only coherent
/// frames: the last frame clipped or padded until the restoration at the
/// new size is applied, `Terminal too small` alone while too small, and
/// the session at its new size after; never a blank or partial canvas. The
/// session is resized to each size the monitor sent, and never to one
/// while too small. Each resize waits until the session has read the size
/// before it: a session reads its size only when it looks, so two sizes
/// close together may reach it as one (#1122).
#[test]
fn resizes_under_continuous_output_show_only_coherent_frames() {
    let package = Package::new();
    without_first_run_toast(&package);
    kept(&package, &ticking("Tick"), "finish");
    let mut terminal = outer(&package, "c2 monitor");
    let wide = controlled("Tick", RUNNING);
    whole_frame_shows(&terminal, "the first ticks", |screen| {
        screen.lines().next() == Some(wide.as_str()) && screen.contains("\ntick ")
    });
    sized_to(&package, "Tick", &["24 80", "29 120"]);
    let narrow = session_top_row(100, "Tick", &[RUNNING, CONTROLLING, SESSIONS_HINT]);
    resized_coherently(&mut terminal, (ROWS, 100), "the narrower host", |screen| {
        screen.lines().next() == Some(narrow.as_str())
    });
    sized_to(&package, "Tick", &["24 80", "29 120", "29 100"]);
    resized_coherently(&mut terminal, (3, 100), "a host too small", |screen| {
        screen.starts_with("Terminal too small")
    });
    resized_coherently(
        &mut terminal,
        (ROWS, COLS),
        "the recovered host",
        |screen| screen.lines().next() == Some(wide.as_str()),
    );
    sized_to(&package, "Tick", &["24 80", "29 120", "29 100", "29 120"]);
    terminal.send("\x1dx").unwrap();
    support::assert_released(&package, &mut terminal, 0);
    assert_eq!(terminal.title().as_deref(), Some(TITLE));
    finish_sessions(&package, "finish");
    package.assert_clean();
}

/// How many frames the monitor has painted on `terminal`: each begins by
/// hiding the host cursor, which nothing else the monitor writes does.
fn frames_painted(terminal: &Terminal) -> usize {
    let received = terminal.received();
    received
        .windows(6)
        .filter(|window| window == b"\x1b[?25l")
        .count()
}

/// LIM-06 (Monitor: render cadence; #119): with `ui.fps` 5, a selected
/// session ticking 50 lines a second is painted at most 5 frames a second,
/// one more for a frame already due when counting began, yet keeps being
/// painted (its later ticks show); the large drawer opens, closes and prefix+x
/// exits while it ticks.
///
/// In a test build the interface's clock stands still from its start
/// (`CLIMON2_MONITOR_INTERFACE_CLOCK`), and the scenario moves it on a tenth
/// of a second at a time until ten frames are painted, each time waiting for
/// the interface's word that it took a step at that reading without a frame
/// being due: a frame comes due at each fifth of a second, and only then,
/// and is painted if the session has printed since (#1922). A release
/// archive has no hook: there the scenario holds only that the drawer
/// opens, closes and exit responds while the session ticks, and the
/// real-time cadence belongs to the release-timing suite (#1820).
#[test]
fn rendering_keeps_to_its_frame_rate_while_input_the_large_drawer_and_exit_respond() {
    let package = Package::new();
    without_first_run_toast(&package);
    limits_config(&package, json!({"ui": {"fps": 5}}));
    kept(&package, &ticking("Tick"), "finish");
    let file = package.isolation.home().join("interface-clock");
    let clock = (!archive()).then(|| StillClock::stopped(file.clone()));
    let hook = format!("CLIMON2_MONITOR_INTERFACE_CLOCK={}", quote(&file));
    let mut terminal = outer(&package, &format!("{hook} c2 monitor"));
    let top = controlled("Tick", RUNNING);
    let ticks =
        |screen: &str| screen.lines().next() == Some(top.as_str()) && screen.contains("\ntick ");
    // In a test build frames come only as the scenario moves the clock: a
    // fifth of a second at a time, until the ticks show.
    let mut from = 0;
    if let Some(clock) = &clock {
        give_up::wait_for("the first ticks", || {
            if ticks(&terminal.screen()) {
                return Some(());
            }
            from += 200;
            clock.set(from);
            None
        });
    }
    whole_frame_shows(&terminal, "the first ticks", ticks);
    if let Some(clock) = &clock {
        let before = frames_painted(&terminal);
        // A frame that comes due while the session has printed nothing new
        // paints nothing, so how far the clock moves until ten are painted
        // depends on the session; how many may be painted by then does not:
        // one for each fifth of a second, and one already due.
        let start = from;
        give_up::wait_for("ten frames", || {
            from += 100;
            clock.set(from);
            let line = format!("test hook: frame kept at {from} ms on a clock standing still");
            give_up::wait_for(&line, || {
                monitor_log(&package).contains(&line).then_some(())
            });
            let painted = frames_painted(&terminal) - before;
            let most = (from - start) / 200 + 1;
            assert!(
                painted as u64 <= most,
                "{painted} frames in {} ms",
                from - start
            );
            (painted >= 10).then_some(())
        });
    }
    // Against an archive, only when the release-timing suite runs it: the
    // suite holds the scenario 2 s and holds that the count took under
    // 2.2 s, so at most a frame each fifth of a second and one already due,
    // 11, are painted, and at least 2 (#1820).
    if clock.is_none() && climon2_test_term::release_timing::active() {
        let before = frames_painted(&terminal);
        climon2_test_term::release_timing::hold("lim-06 counting");
        let painted = frames_painted(&terminal) - before;
        climon2_test_term::release_timing::mark("lim-06 counted");
        assert!(painted <= 11, "{painted} frames in 2 s");
        assert!(painted >= 2, "{painted} frames in 2 s");
    }
    // The drawer slides on the interface's clock: in a test build the
    // scenario moves it on a tenth of a second at a time until the drawer
    // shows, and again until it has gone.
    terminal.send("\x07").unwrap();
    let row = format!("{RUNNING} Tick");
    moving(clock.as_ref(), &mut from, &terminal, |screen| {
        listed_row(screen, &row)
    });
    shows_row(&mut terminal, &format!("║{RUNNING} Tick"));
    terminal.send(ESCAPE).unwrap();
    moving(clock.as_ref(), &mut from, &terminal, |screen| {
        !support::drawer::any(screen)
    });
    drawer_closed(&terminal);
    terminal.send("\x1dx").unwrap();
    support::assert_released(&package, &mut terminal, 0);
    finish_sessions(&package, "finish");
    package.assert_clean();
}

/// Moves the interface's `clock`, if there is one, on from `from` a tenth
/// of a second at a time until `terminal`'s screen holds to `condition`,
/// as the drawer slides on that clock.
fn moving(
    clock: Option<&StillClock>,
    from: &mut u64,
    terminal: &Terminal,
    condition: impl Fn(&str) -> bool,
) {
    let Some(clock) = clock else {
        return;
    };
    give_up::wait_for("the drawer to slide", || {
        if condition(&terminal.screen()) {
            return Some(());
        }
        *from += 100;
        clock.set(*from);
        None
    });
}

/// Whether every cell of `said` on the host's `row` is reversed (true) or
/// none is (false); none while the row does not say it.
fn reversed(terminal: &Terminal, row: usize, said: &str) -> Option<bool> {
    let cells = terminal.cells(row);
    let text: Vec<_> = said.chars().map(String::from).collect();
    let at = cells
        .windows(text.len())
        .position(|window| window.iter().map(|cell| &cell.text).eq(&text))?;
    let cells = &cells[at..at + text.len()];
    let first = cells[0].rendition.inverse;
    cells
        .iter()
        .all(|cell| cell.rendition.inverse == first)
        .then_some(first)
}

/// Types `keys`, which no session takes, and holds that `said`, on the
/// host's `row`, flashes for one beat of the interface's `clock`: from
/// whether it is reversed `rest`ing to the opposite, with nothing on the
/// host moved and no bell. The keys typed again before the beat is over do
/// not lengthen it.
fn flashes(
    (package, terminal): (&Package, &mut Terminal),
    (clock, from): (&StillClock, &mut u64),
    keys: &[u8],
    (row, said, rest): (usize, &str, bool),
) {
    let looks = |terminal: &Terminal, look: bool| {
        whole_frame_shows(terminal, &format!("{said}, reversed: {look}"), |_| {
            reversed(terminal, row, said) == Some(look)
        });
    };
    looks(terminal, rest);
    let (screen, heard) = (terminal.screen(), monitor_signals(terminal));
    terminal.send(keys).unwrap();
    looks(terminal, !rest);
    *from += 349;
    clock.set(*from);
    read_alone(terminal, monitor_process(package).0, keys);
    looks(terminal, !rest);
    // Past the beat, and past when the next frame is due.
    *from += 100;
    clock.set(*from);
    looks(terminal, rest);
    assert_eq!(terminal.screen(), screen, "nothing moves");
    assert_eq!(monitor_signals(terminal), heard, "no bell");
}

/// INP-06, INP-01 (unknown suffix), TRM-04 (typing while too small) and
/// SET-01 (`key_dropped`'s default, animations off) (Monitor): a key, a
/// paste and the take-control key where it cannot act flash the reason
/// already on screen for one beat, `Terminal too small`, the take control
/// screen's text and the read-only history tab in turn. The prefix then an
/// unbound key goes to a session that takes input with no message, and
/// with one that cannot, or the palette open, is one notice naming the
/// prefix's digit, without a flash.
///
/// The interface's clock stands still, and the scenario moves it, so a
/// release archive, which has no hook, is not asked.
#[test]
fn inp_06_a_dropped_key_flashes_the_reason_on_screen_for_one_beat() {
    if archive() {
        return;
    }
    let package = Package::new();
    without_first_run_toast(&package);
    let config = fs::read_to_string(config_file(&package)).unwrap();
    let still = config.replacen("[tui]", "[tui]\nanimations = false", 1);
    fs::write(config_file(&package), still).unwrap();
    let alpha = kept(&package, &watched("Alpha"), "finish");
    let file = package.isolation.home().join("interface-clock");
    let clock = StillClock::stopped(file.clone());
    let hook = format!("CLIMON2_MONITOR_INTERFACE_CLOCK={}", quote(&file));
    let mut terminal = outer(&package, &format!("{hook} c2 monitor"));
    let mut from = 0;
    let live = controlled("Alpha", RUNNING);
    // Controlling at its new size: a key typed sooner can be lost (#1919).
    moving(Some(&clock), &mut from, &terminal, |screen| {
        screen.lines().next() == Some(live.as_str()) && screen.contains("SIZE 29 120")
    });
    terminal.send("\x1dv").unwrap();
    received_by(&package, "Alpha", b"\x1dv");

    terminal.resize(3, COLS).unwrap();
    let small = format!("{:<120}", "Terminal too small");
    top_row_is(&mut terminal, &small);
    for keys in [&b"u"[..], b"t", b"\x1b[200~one\x1b[201~"] {
        let at = (0, "Terminal too small", true);
        flashes((&package, &mut terminal), (&clock, &mut from), keys, at);
    }
    terminal.resize(ROWS, COLS).unwrap();
    moving(Some(&clock), &mut from, &terminal, |screen| {
        screen.lines().next() == Some(live.as_str()) && screen.contains("RAW")
    });
    assert!(
        !terminal.screen().contains("No command on"),
        "{}",
        terminal.screen()
    );

    let mut other = attach(&package, &alpha);
    moving(Some(&clock), &mut from, &terminal, |screen| {
        screen == take_control_screen("Alpha", RUNNING)
    });
    let screen = terminal.screen();
    let on = |said: &str| screen.lines().position(|line| line.contains(said)).unwrap();
    let at = (on(VIEWED_ELSEWHERE), VIEWED_ELSEWHERE, false);
    flashes((&package, &mut terminal), (&clock, &mut from), b"u", at);
    let notices = |screen: &str, key: &str| {
        let notice = format!("No command on Ctrl+5 then {key}");
        screen.matches(&notice).count()
    };
    terminal.send("\x1dv\x1dv").unwrap();
    moving(Some(&clock), &mut from, &terminal, |screen| {
        notices(screen, "V") == 1
    });
    let says = on(VIEWED_ELSEWHERE);
    assert_eq!(reversed(&terminal, says, VIEWED_ELSEWHERE), Some(false));
    terminal.send("\x10\x1dW").unwrap();
    moving(Some(&clock), &mut from, &terminal, |screen| {
        notices(screen, "Shift+W") == 1
    });
    terminal.send(ESCAPE).unwrap();
    moving(Some(&clock), &mut from, &terminal, |screen| {
        screen == take_control_screen("Alpha", RUNNING)
    });
    other.send("\x1dd").unwrap();
    assert_eq!(other.wait_exit().unwrap(), 0);

    fs::write(package.isolation.home().join("finish"), b"").unwrap();
    let tab = "Succeeded · read-only history";
    moving(Some(&clock), &mut from, &terminal, |screen| {
        tabbed(&screen.lines().collect::<Vec<_>>(), tab)
            && !screen.contains("Alpha succeeded")
            && !screen.contains('╭')
    });
    for keys in [&b"u"[..], b"t"] {
        let at = (1, tab, true);
        flashes((&package, &mut terminal), (&clock, &mut from), keys, at);
    }
    received_by(&package, "Alpha", b"\x1dv");
    terminal.send("\x1dx").unwrap();
    assert_released(&package, &mut terminal, 0);
    finish_sessions(&package, "finish");
    package.assert_clean();
}

/// INP-06 (Monitor): a key typed for a session that has not connected yet
/// flashes `No terminal content is available.`, and not its condition
/// below it. The interface's clock stands still, as above.
#[test]
fn inp_06_a_dropped_key_flashes_that_a_session_has_no_content_yet() {
    const HELD: &str = "0d5c0000-0000-4000-8000-0000000000c2";
    if archive() {
        return;
    }
    let package = Package::new();
    without_first_run_toast(&package);
    limits_config(&package, json!({"deadlines": {"start_ms": 600_000}}));
    let ear = Ear::default();
    let held = FakeDaemon::start(
        &package,
        HELD,
        "2099-01-01T00:00:00.000Z",
        Answer::Held(HELD),
        &ear,
    );
    let file = package.isolation.home().join("interface-clock");
    let clock = StillClock::stopped(file.clone());
    let hook = format!("CLIMON2_MONITOR_INTERFACE_CLOCK={}", quote(&file));
    let mut terminal = outer(&package, &format!("{hook} c2 monitor"));
    let mut from = 0;
    terminal.send("\x07").unwrap();
    moving(Some(&clock), &mut from, &terminal, |screen| {
        drawer_row(screen, |row| row.starts_with("Starting"))
    });
    terminal.send("\r").unwrap();
    // The band slides back in once the drawer has gone, and moves what is
    // below it down a row.
    moving(Some(&clock), &mut from, &terminal, |screen| {
        let band = screen.lines().next().unwrap_or_default();
        band.contains("Starting") && screen.contains(NO_CONTENT) && !support::drawer::any(screen)
    });
    let screen = terminal.screen();
    let row = screen.lines().position(|line| line.contains(NO_CONTENT));
    let at = (row.unwrap(), NO_CONTENT, false);
    flashes((&package, &mut terminal), (&clock, &mut from), b"u", at);
    terminal.send("u").unwrap();
    whole_frame_shows(&terminal, "the flash", |_| {
        reversed(&terminal, at.0, NO_CONTENT) == Some(true)
    });
    assert_eq!(reversed(&terminal, at.0 + 1, "Starting"), Some(false));
    // Its client ends at exit only once its daemon has gone.
    drop(held);
    terminal.send("\x1dx").unwrap();
    assert_released(&package, &mut terminal, 0);
    package.assert_clean();
}

/// Bash that titles its session `title`, keeps what it is typed in
/// `$HOME/<title>.got`, and until `$HOME/finish` exists prints `tick <n>`
/// lines every 20 ms, each once `n` is in `$HOME/<title>.tick`: frames
/// keep coming, so a host that stops reading soon has a full buffer. Once
/// `$HOME/<title>.ask` exists it also asks for bracketed paste after each
/// tick, for [`applied`].
fn flooding(title: &str) -> String {
    working(&format!(
        "printf '\\033]2;{title}\\007'; stty raw -echo; cat </dev/tty >\"$HOME/{title}.got\" & i=0; \
         until [ -e \"$HOME/finish\" ]; do \
         i=$((i+1)); echo \"$i\" > \"$HOME/{title}.tick\"; printf 'tick %d\\r\\n' \"$i\"; \
         [ ! -e \"$HOME/{title}.ask\" ] || printf '\\033[?2004h'; \
         sleep 0.02; done; kill $!"
    ))
}

/// The last tick the [`flooding`] session `title` printed, or is printing.
fn ticked(package: &Package, title: &str) -> u64 {
    let path = package.isolation.home().join(format!("{title}.tick"));
    give_up::until(|gave_up| {
        // `echo` truncates the file before writing it.
        let tick = fs::read_to_string(&path).unwrap_or_default();
        if let Ok(tick) = tick.trim().parse() {
            return Some(tick);
        }
        assert!(!gave_up, "{title} never ticked");
        None
    })
}

/// Waits until the [`flooding`] session `title` has printed tick `tick`.
fn ticked_to(package: &Package, title: &str, tick: u64) {
    let reached =
        climon2_test_term::give_up::poll_for(|| (ticked(package, title) >= tick).then_some(()));
    assert!(reached.is_some(), "{title} never reached tick {tick}");
}

/// Waits until the monitor on `terminal` has applied every tick the
/// selected [`flooding`] session `title` has printed by now, which the
/// session's own count does not say: a loaded machine can leave the monitor
/// far behind it (#2017). The session asks for bracketed paste only after
/// those ticks, and the monitor sends a paste on in brackets only once its
/// own model of the session has that request.
fn applied(package: &Package, terminal: &mut Terminal, title: &str) {
    let home = package.isolation.home();
    fs::write(home.join(format!("{title}.ask")), b"").unwrap();
    let got = home.join(format!("{title}.got"));
    let paste = b"\x1b[200~applied\x1b[201~";
    climon2_test_term::give_up::retrying("the monitor to apply the ticks", |again| {
        if again {
            terminal.send(paste).unwrap();
        }
        let typed = fs::read(&got).unwrap_or_default();
        typed
            .windows(paste.len())
            .any(|bytes| bytes == paste)
            .then_some(())
    });
}

/// Every tick number `bytes` paint, in order.
fn painted_ticks(bytes: &[u8]) -> Vec<u64> {
    let text = String::from_utf8_lossy(bytes);
    text.match_indices("tick ")
        .filter_map(|(at, found)| {
            let rest = &text[at + found.len()..];
            let digits = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit()).len();
            rest[..digits].parse().ok()
        })
        .collect()
}

/// Waits until the host shows the [`flooding`] session `title` controlled,
/// with its ticks.
fn flooded(terminal: &Terminal, title: &str) {
    let top = controlled(title, RUNNING);
    whole_frame_shows(terminal, "the ticks", |screen| {
        screen.lines().next() == Some(top.as_str()) && screen.contains("\ntick ")
    });
}

/// LIM-06 (Monitor: a host that stops reading; #285): while the host reads
/// nothing, its buffer full, the selected session keeps printing and the
/// monitor keeps applying it, drawing each newer frame in place of the one
/// the host has not taken. Once the host reads again it receives the rest
/// of the frame it was given before it stopped, then the newest: never a
/// frame showing what the session printed while the host was backed up and
/// overtook long before it read again. The monitor still exits on prefix+x.
#[test]
fn a_backed_up_host_receives_only_the_newest_frame_once_it_drains() {
    let package = Package::new();
    without_first_run_toast(&package);
    kept(&package, &flooding("Flood"), "finish");
    let mut terminal = outer(&package, "c2 monitor");
    flooded(&terminal, "Flood");
    let mark = terminal.received_total();
    terminal.stop_reading();
    terminal.wait_for_output_blocked().unwrap();
    let blocked = ticked(&package, "Flood");
    ticked_to(&package, "Flood", blocked + 120);
    applied(&package, &mut terminal, "Flood");
    terminal.resume_reading();
    let newest = blocked + 90;
    whole_frame_shows(&terminal, &format!("tick {newest} or later"), |_| {
        painted_ticks(&terminal.received_tail(64 * 1024))
            .iter()
            .any(|tick| *tick >= newest)
    });
    let received = terminal.received();
    let since = usize::try_from(terminal.received_total() - mark).unwrap();
    let painted = painted_ticks(&received[received.len() - since..]);
    // Frames a monitor that queued them would have sent: drawn while the
    // host was backed up, each overtaken many ticks before it read again.
    // The few ticks after `blocked` allow for a frame the host's buffer
    // took as it filled.
    let obsolete = blocked + 10..=blocked + 60;
    let stale: Vec<_> = painted
        .iter()
        .filter(|tick| obsolete.contains(tick))
        .collect();
    assert!(stale.is_empty(), "obsolete ticks {stale:?} after {blocked}");
    terminal.send("\x1dx").unwrap();
    support::assert_released(&package, &mut terminal, 0);
    finish_sessions(&package, "finish");
    package.assert_clean();
}

/// LIM-06 (Monitor: a host that stops reading; #285), EXT-01 (Monitor: exit
/// under a stalled host): a host that reads nothing for longer than the
/// operation and delivery-stall deadlines (2 s here) stalls nothing but its
/// own output. Keys typed meanwhile reach the selected session, another
/// session's attention report is applied, a session started meanwhile is
/// admitted and its client started, and prefix+x shuts every client down
/// within the shutdown deadline while the host still reads nothing.
/// Once it reads again, it hears the attention report and is released,
/// and the monitor exits 0.
///
/// In a test build the clients' clock stands still, as every package's
/// does, and so do the client supervisor's and the shutdown's: the
/// supervisor's is moved to twice the deadlines once the host stalls, and
/// the scenario waits for a round of the supervisor that weighed every
/// client's congestion at that reading. The shutdown's never moves, so the
/// exit comes within its deadline. A release archive has no hooks: there
/// the scenario holds what the stall leaves working, and the real-time
/// bounds belong to the release-timing suite (#1820).
#[test]
fn a_host_that_stops_reading_stalls_only_its_own_output() {
    let package = Package::new();
    without_first_run_toast(&package);
    limits_config(
        &package,
        json!({"deadlines": {
            "operation_ms": 2000,
            "delivery_stall_ms": 2000,
            "shutdown_ms": 10_000,
            // The release waits for the host to read again.
            "final_host_ms": 300_000,
        }}),
    );
    // Flood, the newer, is the initial selection.
    let beta = kept(&package, &watched("Beta"), "finish");
    let flood = kept(&package, &flooding("Flood"), "finish");
    let home = package.isolation.home();
    let (supervisor, shutdown) = (home.join("supervisor-clock"), home.join("shutdown-clock"));
    let clocks = (!archive()).then(|| {
        (
            StillClock::stopped(supervisor.clone()),
            StillClock::stopped(shutdown.clone()),
        )
    });
    let hook = format!(
        "CLIMON2_MONITOR_SUPERVISOR_CLOCK={} CLIMON2_MONITOR_SHUTDOWN_CLOCK={}",
        quote(&supervisor),
        quote(&shutdown)
    );
    let mut terminal = outer(&package, &format!("{hook} c2 monitor"));
    flooded(&terminal, "Flood");
    let published = format!("client published session={beta}");
    climon2_test_term::give_up::until(|gave_up| {
        if monitor_log(&package).contains(&published) {
            return Some(());
        }
        assert!(!gave_up, "{}", monitor_log(&package));
        None
    });

    terminal.stop_reading();
    terminal.wait_for_output_blocked().unwrap();
    climon2_test_term::release_timing::mark("stall began");
    terminal.send("typed while stalled").unwrap();
    let got = package.isolation.home().join("Flood.got");
    give_up::wait_for("the keys to reach Flood", || {
        let typed = fs::read(&got).unwrap_or_default();
        typed.ends_with(b"typed while stalled").then_some(())
    });
    report_state(&package, "Beta", "idle");
    let late = kept(&package, &watched("Late"), "finish");
    let starting = format!("client starting session={late} ");
    climon2_test_term::give_up::until(|gave_up| {
        if monitor_log(&package).contains(&starting) {
            return Some(());
        }
        assert!(!gave_up, "{}", monitor_log(&package));
        None
    });
    let published = format!("client published session={late}");
    climon2_test_term::give_up::until(|gave_up| {
        if monitor_log(&package).contains(&published) {
            return Some(());
        }
        assert!(!gave_up, "{}", monitor_log(&package));
        None
    });
    // A round that weighs congestion at a reading starts only once the one
    // before has weighed it at the reading before.
    if let Some((supervisor, _)) = &clocks {
        for at in [4_000, 4_001] {
            supervisor.set(at);
            let round =
                format!("test hook: delivery stall kept at {at} ms on a clock standing still");
            give_up::wait_for(&round, || {
                monitor_log(&package).contains(&round).then_some(())
            });
        }
    }
    // Against an archive, the release-timing suite holds the stall to 4 s,
    // twice the deadlines, before the exit, and the exit to under 10 s
    // between the marks (#1820).
    climon2_test_term::release_timing::hold("stall exit");
    terminal.send("\x1dx").unwrap();
    climon2_test_term::release_timing::mark("stall exit asked");
    give_up::until(|gave_up| {
        let log = monitor_log(&package);
        let evidence =
            |id: &&String| log.contains(&format!("client shutdown evidence session={id} "));
        if [&flood, &beta, &late].iter().all(evidence) {
            return Some(());
        }
        assert!(!gave_up, "{log}");
        None
    });
    climon2_test_term::release_timing::mark("stall exited");
    let confirmed = |detached: bool| {
        format!(
            "leave=Some(Confirmed) detached=Some({detached}) closed=Some(true) \
             failed=Some(false) ended_by_relay=Some(false) workers=Some(true) released=true \
             destroyed=Some(true) joined=true"
        )
    };
    assert_eq!(evidence(&package, &flood), confirmed(true));
    assert_eq!(evidence(&package, &beta), confirmed(false));
    terminal.resume_reading();
    support::assert_released(&package, &mut terminal, 0);
    let blocked = HostSignal::Osc7501(BLOCKED.to_vec());
    assert!(terminal.host_signals().contains(&blocked));
    finish_sessions(&package, "finish");
    package.assert_clean();
}

const ATTENTION: &str = "Needs attention";
const ACKNOWLEDGED: &str = "Acknowledged";
/// What Ctrl+F says when no session qualifies (owner decision on #114).
const NO_ATTENTION: &str = "No sessions need attention";

/// Waits until a whole frame shows `text` anywhere.
fn frame_contains(terminal: &Terminal, text: &str) {
    whole_frame_shows(terminal, text, |screen| screen.contains(text));
}

/// Waits until a whole frame no longer shows `text` anywhere.
fn frame_lacks(terminal: &Terminal, text: &str) {
    whole_frame_shows(terminal, text, |screen| !screen.contains(text));
}

/// Opens the large drawer, waits until it lists `label` with `status`, and
/// cancels it again with Escape.
fn glance(terminal: &mut Terminal, status: &str, label: &str) {
    terminal.send("\x07").unwrap();
    listed_with(terminal, status, label);
    terminal.send(ESCAPE).unwrap();
    drawer_closed(terminal);
}

/// NOT-03 (Monitor and Fault), INP-01 (Monitor, Ctrl+F from the empty,
/// large drawer, help, take control screen and live screens) and STA-08 (Monitor, jump
/// case), against real daemons: Ctrl+F picks the connected session that
/// needs attention with the newest change at the keypress, closes any
/// overlay, takes control only when the monitor does not hold it, and
/// acknowledges it once ready. From the empty screen nothing qualifies, so
/// the body says `No sessions need attention` until it disappears (3 s,
/// owner decision on #114). Alpha is the initial selection; Beta, then
/// Gamma report `idle`, and from the open large drawer Ctrl+F jumps to Gamma,
/// the newer, acquiring it, then from Gamma's live screen to Beta, as Gamma
/// is acknowledged; from the key introduction to Alpha once it reports
/// `done`, controlled in the background, so never acquired again. Another
/// client's attach takes Alpha over, and from Alpha's take control screen Ctrl+F
/// jumps to Gamma once Gamma reports `done`; then, once Alpha reports
/// `blocked` while the other client shows it, Ctrl+F takes Alpha back.
/// Beta's daemon killed after Beta reported `done` leaves it Disconnected,
/// which never qualifies, so Ctrl+F keeps Alpha selected and says so in
/// the top row's error slot. Each jump's acknowledgement shows only once
/// its session is ready, never refused.
#[test]
fn ctrl_f_jumps_to_the_newest_connected_attention_and_acknowledges_it_once_ready() {
    let package = Package::new();
    without_first_run_toast(&package);
    let mut terminal = outer(&package, "c2 monitor");
    opened(&mut terminal);
    terminal.send("\x06").unwrap();
    shows(&mut terminal, &empty_monitor(ROWS, COLS, &[NO_ATTENTION]));
    frame_contains(&terminal, EMPTY);

    let alpha = kept(&package, &watched("Alpha"), "finish");
    ready_at(&mut terminal, "Alpha", RUNNING, "29 120");
    let beta = kept(&package, &watched("Beta"), "finish");
    kept(&package, &watched("Gamma"), "finish");
    terminal.send("\x07").unwrap();
    report_state(&package, "Beta", "idle");
    listed_with(&terminal, ATTENTION, "Beta");
    report_state(&package, "Gamma", "idle");
    listed_with(&terminal, ATTENTION, "Gamma");
    terminal.send("\x06").unwrap();
    ready_at(&mut terminal, "Gamma", ACKNOWLEDGED, "29 120");
    terminal.send("\x06").unwrap();
    ready_at(&mut terminal, "Beta", ACKNOWLEDGED, "29 120");

    report_state(&package, "Alpha", "done");
    glance(&mut terminal, ATTENTION, "Alpha");
    terminal.send("\x02").unwrap();
    shows_row(&mut terminal, "Exit the monitor");
    terminal.send("\x06").unwrap();
    ready_at(&mut terminal, "Alpha", ACKNOWLEDGED, "29 120");

    let mut other = attach(&package, &alpha);
    shows(&mut terminal, &take_control_screen("Alpha", ACKNOWLEDGED));
    report_state(&package, "Gamma", "done");
    glance(&mut terminal, ATTENTION, "Gamma");
    terminal.send("\x06").unwrap();
    ready_at(&mut terminal, "Gamma", ACKNOWLEDGED, "29 120");
    report_state(&package, "Alpha", "blocked");
    glance(&mut terminal, ATTENTION, "Alpha");
    terminal.send("\x06").unwrap();
    ready_at(&mut terminal, "Alpha", ACKNOWLEDGED, "29 120");
    other.wait_for_text(VIEWED_ELSEWHERE).unwrap();

    report_state(&package, "Beta", "done");
    glance(&mut terminal, ATTENTION, "Beta");
    kill(Pid::from_raw(daemon_of(&package, &beta)), Signal::SIGKILL).unwrap();
    glance(&mut terminal, "Disconnected", "Beta");
    terminal.send("\x06").unwrap();
    let noticed = session_top_row(
        usize::from(COLS),
        &format!("Alpha | {NO_ATTENTION}"),
        &[ACKNOWLEDGED, CONTROLLING, SESSIONS_HINT],
    );
    top_row_is(&mut terminal, &noticed);
    top_row_is(&mut terminal, &controlled("Alpha", ACKNOWLEDGED));
    terminal.send("\x1dx").unwrap();
    assert_released(&package, &mut terminal, 0);
    detach(other);
    let detached =
        serde_json::json!({"lifecycle": "detached", "attachments": 0, "controlled": false});
    listed_as(&package, "Alpha", &detached);
    finish_sessions(&package, "finish");
    package.assert_clean();
}

/// STA-08 (Monitor: acknowledgement timing), SEL-03 (Monitor,
/// acknowledgement case) and FOC-01 (Monitor, viewing cases), against a
/// real daemon. A daemon processes its client's requests in order and
/// reports in order, so once the monitor shows what the session wrote after
/// a later request (its new `SIZE` after a host resize, or its new title
/// after it received a focus report), an acknowledgement sent before that
/// request would already show: the scenario proves each "not acknowledged"
/// that way. Alpha, the initial selection, needs attention once it reports
/// `idle`, and stays so while viewed (visibility alone never
/// acknowledges), after the key introduction opens and closes, and after
/// the host's focus goes out and comes back in. Cancelling the large drawer
/// back to Alpha while the host reports focus lost does not acknowledge it
/// either: viewing waits for host focus, and once focus returns, the
/// cancel's deferred acknowledgement goes (owner decision on #114). Once
/// Alpha reports `done`, such a deferred acknowledgement is cancelled when
/// the key introduction opens before focus returns, so closing it
/// acknowledges nothing (NOT-03 and STA-08: a context change cancels a
/// deferred acknowledgement). Once Alpha reports `blocked`, its view
/// scrolled back into history is not viewed: closing the large drawer
/// there acknowledges nothing until a wheel notch returns the view live. Once
/// Alpha reports `idle`, Ctrl+F on a host too small to show it (INP-01's
/// too-small case) acknowledges it once the host has room again, at a new
/// size; once it reports `done`, Ctrl+F from its history (INP-01's
/// history case) returns its view live and acknowledges it.
#[test]
fn acknowledgement_waits_until_viewed_and_closing_help_or_focus_in_never_acknowledges() {
    let package = Package::new();
    without_first_run_toast(&package);
    let mut terminal = outer(&package, "c2 monitor");
    opened(&mut terminal);
    kept(&package, &watched("Alpha"), "finish");
    ready_at(&mut terminal, "Alpha", RUNNING, "29 120");
    set_modes(&package, &terminal, "Alpha", b"\x1b[?1004h", "F1");
    let mut got = b"\x1b[I".to_vec();
    received_by(&package, "Alpha", &got);
    report_state(&package, "Alpha", "idle");
    top_row_is(&mut terminal, &controlled("Alpha", ATTENTION));

    terminal.send("\x02").unwrap();
    shows_row(&mut terminal, "Exit the monitor");
    got.extend(b"\x1b[O");
    received_by(&package, "Alpha", &got);
    terminal.send(ESCAPE).unwrap();
    frame_lacks(&terminal, "Exit the monitor");
    got.extend(b"\x1b[I");
    received_by(&package, "Alpha", &got);
    terminal.focus(false).unwrap();
    got.extend(b"\x1b[O");
    received_by(&package, "Alpha", &got);
    terminal.focus(true).unwrap();
    got.extend(b"\x1b[I");
    received_by(&package, "Alpha", &got);
    terminal.resize(ROWS - 1, COLS).unwrap();
    ready_at(&mut terminal, "Alpha", ATTENTION, "28 120");

    terminal.send("\x07").unwrap();
    listed_with(&terminal, ATTENTION, "Alpha");
    got.extend(b"\x1b[O");
    received_by(&package, "Alpha", &got);
    // The host loses focus before the Escape that cancels, which the
    // focus report after it lets the monitor read as a key.
    terminal.focus(false).unwrap();
    terminal.send("\x1b\x1b[O").unwrap();
    drawer_closed(&terminal);
    terminal.resize(ROWS, COLS).unwrap();
    ready_at(&mut terminal, "Alpha", ATTENTION, "29 120");
    terminal.focus(true).unwrap();
    got.extend(b"\x1b[I");
    received_by(&package, "Alpha", &got);
    ready_at(&mut terminal, "Alpha", ACKNOWLEDGED, "29 120");

    report_state(&package, "Alpha", "done");
    top_row_is(&mut terminal, &controlled("Alpha", ATTENTION));
    terminal.focus(false).unwrap();
    got.extend(b"\x1b[O");
    received_by(&package, "Alpha", &got);
    terminal.send("\x07").unwrap();
    listed_with(&terminal, ATTENTION, "Alpha");
    terminal.send("\x1b\x1b[O").unwrap();
    drawer_closed(&terminal);
    terminal.send("\x02").unwrap();
    shows_row(&mut terminal, "Exit the monitor");
    terminal.focus(true).unwrap();
    terminal.send(ESCAPE).unwrap();
    got.extend(b"\x1b[I");
    received_by(&package, "Alpha", &got);
    terminal.resize(ROWS - 1, COLS).unwrap();
    ready_at(&mut terminal, "Alpha", ATTENTION, "28 120");
    terminal.resize(ROWS, COLS).unwrap();
    ready_at(&mut terminal, "Alpha", ATTENTION, "29 120");
    terminal.send("\x07").unwrap();
    listed_with(&terminal, ATTENTION, "Alpha");
    // Focus is coalesced (owner decision on #114): only once Alpha has
    // received focus out was the Focus before it answered, so the Escape's
    // focus in is a change still to send.
    got.extend(b"\x1b[O");
    received_by(&package, "Alpha", &got);
    terminal.send(ESCAPE).unwrap();
    got.extend(b"\x1b[I");
    received_by(&package, "Alpha", &got);
    ready_at(&mut terminal, "Alpha", ACKNOWLEDGED, "29 120");

    report_state(&package, "Alpha", "blocked");
    top_row_is(&mut terminal, &controlled("Alpha", ATTENTION));
    emit(&package, "Alpha", &numbered(1..=40));
    let live = controlled("Alpha", ATTENTION);
    frame_rows(&terminal, &live, &[(29, "line40")]);
    terminal.send(WHEEL_UP).unwrap();
    let scrolled = |label: &str| {
        session_top_row(
            usize::from(COLS),
            label,
            &[ATTENTION, "History", SESSIONS_HINT],
        )
    };
    frame_rows(&terminal, &scrolled("Alpha"), &[(29, "line39")]);
    terminal.send("\x07").unwrap();
    listed_with(&terminal, ATTENTION, "Alpha");
    got.extend(b"\x1b[O");
    received_by(&package, "Alpha", &got);
    terminal.send(ESCAPE).unwrap();
    got.extend(b"\x1b[I");
    received_by(&package, "Alpha", &got);
    retitle(&package, "Alpha", "Alpha scrolled");
    frame_rows(&terminal, &scrolled("Alpha scrolled"), &[(29, "line39")]);
    terminal.send(WHEEL_DOWN).unwrap();
    let acknowledged = controlled("Alpha scrolled", ACKNOWLEDGED);
    frame_rows(&terminal, &acknowledged, &[(29, "line40")]);

    report_state(&package, "Alpha", "idle");
    top_row_is(&mut terminal, &controlled("Alpha scrolled", ATTENTION));
    terminal.resize(3, COLS).unwrap();
    top_row_is(&mut terminal, &format!("{:<120}", "Terminal too small"));
    // Read before the resize, so the monitor takes Ctrl+F while too small:
    // keys sent just before a resize may be read after it (#1107).
    let monitor = monitor_process(&package).0;
    read_alone(&mut terminal, monitor, b"\x06");
    terminal.resize(ROWS - 2, COLS).unwrap();
    ready_at(&mut terminal, "Alpha scrolled", ACKNOWLEDGED, "27 120");

    report_state(&package, "Alpha", "done");
    top_row_is(&mut terminal, &controlled("Alpha scrolled", ATTENTION));
    terminal.send(WHEEL_UP).unwrap();
    let history = session_top_row(
        usize::from(COLS),
        "Alpha scrolled",
        &[ATTENTION, "History", SESSIONS_HINT],
    );
    top_row_is(&mut terminal, &history);
    terminal.send("\x06").unwrap();
    top_row_is(&mut terminal, &controlled("Alpha scrolled", ACKNOWLEDGED));
    terminal.send("\x1dx").unwrap();
    assert_released(&package, &mut terminal, 0);
    received_by(&package, "Alpha", &got);
    finish_sessions(&package, "finish");
    package.assert_clean();
}

/// Waits until the host has heard exactly `reports`, in order, besides
/// the monitor's titles and the bells its own toasts ring (#115).
fn host_heard(terminal: &mut Terminal, reports: &[&[u8]]) {
    let expected: Vec<_> = reports.iter().map(|report| told(report)).collect();
    let reports = |signals: &[HostSignal]| {
        let reports = from_monitor(signals)
            .iter()
            .filter(|signal| matches!(signal, HostSignal::Osc7501(_)));
        reports.eq(&expected)
    };
    terminal
        .wait_for_host_signals(|signals| reports(signals))
        .unwrap_or_else(|_| {
            panic!(
                "expected {expected:?}, heard {:?}",
                monitor_signals(terminal)
            )
        });
}

/// NOT-04 (Contract and Monitor), against real daemons: the host hears the
/// monitor's own root OSC 7501 reports with their exact bytes, `working`
/// at the start with nothing pending, `blocked` with `kind=question` when
/// Alpha first needs attention, nothing more while Beta needs it too or
/// once Beta is acknowledged, `working` once Alpha is acknowledged as well,
/// `blocked` again when Alpha needs attention again, and `working` once
/// Alpha's daemon is killed, its disconnected row no longer counting; then,
/// on exit, the root clear. Each report follows the frame that showed its
/// change, so a later frame proves no report was due. No session report or
/// bell is forwarded, and nothing repeats while the monitor idles. The
/// host's title (#1504) is saved first, counts each change, Beta's too, and
/// comes back last. With the bell saved off in the preferences file, Beta's
/// toast rings no bell either (#115; #849, which made the bell a saved
/// choice).
#[test]
fn the_host_hears_the_attention_state_once_per_change_and_the_clear_on_exit() {
    let package = Package::new();
    without_first_run_toast(&package);
    let silent = format!("{SUPPRESSED}bell = false\n");
    fs::write(preferences_file(&package), silent).unwrap();
    let mut terminal = outer(&package, "c2 monitor");
    opened(&mut terminal);
    host_heard(&mut terminal, &[WORKING]);
    let alpha = kept(&package, &watched("Alpha"), "finish");
    ready_at(&mut terminal, "Alpha", RUNNING, "29 120");
    kept(&package, &watched("Beta"), "finish");
    report_state(&package, "Alpha", "idle");
    top_row_is(&mut terminal, &controlled("Alpha", ATTENTION));
    host_heard(&mut terminal, &[WORKING, BLOCKED]);
    // Cancelling the large drawer would acknowledge Alpha, so Ctrl+F closes it.
    report_state(&package, "Beta", "idle");
    emit(&package, "Beta", b"\x07");
    terminal.send("\x07").unwrap();
    listed_with(&terminal, ATTENTION, "Beta");
    terminal.send("\x06").unwrap();
    ready_at(&mut terminal, "Beta", ACKNOWLEDGED, "29 120");
    terminal.send("\x07").unwrap();
    listed_with(&terminal, ATTENTION, "Alpha");
    let mut heard = vec![
        title_pushed(),
        told(WORKING),
        title_set(0),
        told(BLOCKED),
        title_set(1),
        title_set(2),
        title_set(1),
    ];
    assert_eq!(monitor_signals(&terminal), heard);
    assert_eq!(terminal.title(), Some(own_title(1)));
    terminal.send("\x06").unwrap();
    ready_at(&mut terminal, "Alpha", ACKNOWLEDGED, "29 120");
    host_heard(&mut terminal, &[WORKING, BLOCKED, WORKING]);
    report_state(&package, "Alpha", "done");
    host_heard(&mut terminal, &[WORKING, BLOCKED, WORKING, BLOCKED]);
    kill(Pid::from_raw(daemon_of(&package, &alpha)), Signal::SIGKILL).unwrap();
    host_heard(
        &mut terminal,
        &[WORKING, BLOCKED, WORKING, BLOCKED, WORKING],
    );
    glance(&mut terminal, "Disconnected", "Alpha");
    terminal.send("\x1dx").unwrap();
    assert_released(&package, &mut terminal, 0);
    heard.extend([
        told(WORKING),
        title_set(0),
        told(BLOCKED),
        title_set(1),
        told(WORKING),
        title_set(0),
        told(CLEAR),
        title_set(0),
        title_popped(),
    ]);
    assert_eq!(monitor_signals(&terminal), heard);
    listed_as(
        &package,
        "Beta",
        &json!({"lifecycle": "detached", "attachments": 0, "controlled": false}),
    );
    finish_sessions(&package, "finish");
    package.assert_clean();
}

/// NOT-04 and TRM-02 (Monitor), on a host without a title stack: the host's
/// title counts the session that needs attention and never becomes the
/// session's own, changed while the monitor shows it; the host ignores the
/// push and the pop, so after exit it keeps the monitor's title without a
/// count (#1504).
#[test]
fn not_04_a_host_without_a_title_stack_keeps_the_title_without_a_count() {
    let package = Package::new();
    without_first_run_toast(&package);
    kept(&package, &watched("Alpha"), "finish");
    let options = climon2_test_term::Options {
        title_stack: false,
        ..climon2_test_term::Options::default()
    };
    let command = titled("c2 monitor");
    let bash = Path::new("/bin/bash");
    let mut terminal = support::outer_with(&package, bash, &command, (ROWS, COLS), options);
    ready_at(&mut terminal, "Alpha", RUNNING, "29 120");
    retitle(&package, "Alpha", "Alpha again");
    top_row_is(&mut terminal, &controlled("Alpha again", RUNNING));
    let titled = |count| move |signals: &[HostSignal]| signals.last() == Some(&title_set(count));
    terminal.wait_for_host_signals(titled(0)).unwrap();
    assert_eq!(terminal.title(), Some(own_title(0)));
    report_state(&package, "Alpha", "idle");
    top_row_is(&mut terminal, &controlled("Alpha again", ATTENTION));
    let counted = |signals: &[HostSignal]| signals.contains(&title_set(1));
    terminal.wait_for_host_signals(counted).unwrap();
    assert_eq!(terminal.title(), Some(own_title(1)));
    terminal.send("\x1dx").unwrap();
    support::assert_released(&package, &mut terminal, 0);
    assert_only_own_oscs(&terminal);
    assert_host_reports(&terminal, true);
    assert_eq!(terminal.title(), Some(own_title(0)));
    finish_sessions(&package, "finish");
    package.assert_clean();
}

/// A needs-attention toast for `label`, which carries no key hint since
/// #851.
fn attention_toast(label: &str) -> Vec<String> {
    toast(label.chars().count() + 4, label, None)
}
/// The toast that follows a full toast queue (owner decision on #115).
const MORE: &str = "More events occurred. Check sessions list";

/// A toast (#115) as the host shows it, `width` cells wide: a border
/// around `label` and any `hint`, each after one blank cell and padded to
/// the border. One cell per character.
fn toast(width: usize, label: &str, hint: Option<&str>) -> Vec<String> {
    let inner = width - 4;
    let border = "─".repeat(width - 2);
    let text = std::iter::once(label)
        .chain(hint)
        .map(|text| format!("│ {text:<inner$} │"));
    std::iter::once(format!("╭{border}╮"))
        .chain(text)
        .chain([format!("╰{border}╯")])
        .collect()
}

/// Waits until a whole frame shows `toast` whole in the host's bottom-right
/// corner, its border yellow as attention's is, while `also` holds of the
/// screen.
fn toast_shown_with(terminal: &Terminal, toast: &[String], also: impl Fn(&str) -> bool) {
    toast_coloured(terminal, toast, AnsiColor::Yellow, also);
}

/// Waits until a whole frame shows `toast` whole in the host's bottom-right
/// corner, its border `colour`, while `also` holds of the screen (TST-08).
fn toast_coloured(
    terminal: &Terminal,
    toast: &[String],
    colour: AnsiColor,
    also: impl Fn(&str) -> bool,
) {
    whole_frame_shows(terminal, &toast.join("\n"), |screen| {
        let lines: Vec<_> = screen.lines().collect();
        let bottom = &lines[lines.len() - toast.len()..];
        let drawn = bottom
            .iter()
            .zip(toast)
            .all(|(line, row)| line.ends_with(row.as_str()));
        let corner = terminal.cells(lines.len() - 1).last().cloned();
        let coloured = corner.is_some_and(|cell| cell.foreground == Color::Ansi(colour));
        drawn && coloured && also(screen)
    });
}

/// Waits until a whole frame shows `toast` whole in the host's bottom-right
/// corner, its border yellow.
fn toast_shown(terminal: &Terminal, toast: &[String]) {
    toast_shown_with(terminal, toast, |_| true);
}

/// Waits until a whole frame shows no toast: not even the last cells of
/// its border, which erases clockwise, ending with its left side.
fn no_toast(terminal: &Terminal) {
    whole_frame_shows(terminal, "no toast", |screen| {
        !screen.contains(['╭', '╮', '╰', '╯', '─', '│'])
    });
}

/// The bells the host heard.
fn bells(terminal: &Terminal) -> usize {
    let signals = terminal.host_signals();
    signals
        .iter()
        .filter(|signal| **signal == HostSignal::Bell)
        .count()
}

/// Waits until the host has heard `count` bells.
fn rang(terminal: &mut Terminal, count: usize) {
    let counted = |signals: &[HostSignal]| {
        let bells = signals.iter().filter(|signal| **signal == HostSignal::Bell);
        bells.count() == count
    };
    terminal
        .wait_for_host_signals(counted)
        .unwrap_or_else(|_| panic!("{count} bells never rang: {:?}", terminal.host_signals()));
}

/// A left click on the host's bottom-right cell, where a toast shows, on a
/// host `rows` by `cols`.
fn click_toast(terminal: &mut Terminal, (rows, cols): (u16, u16)) {
    click(terminal, usize::from(rows) - 1, usize::from(cols) - 1);
}

/// Has the [`watched`] session `title` write `bytes`, then waits until it
/// has.
fn emitted(package: &Package, title: &str, bytes: &[u8]) {
    emit(package, title, bytes);
    let pending = package.isolation.home().join(format!("{title}.mode"));
    let reached = climon2_test_term::give_up::poll_for(|| (!pending.exists()).then_some(()));
    assert!(reached.is_some(), "{title} never wrote its bytes");
}

/// A wire Title changed frame.
const TITLE_CHANGED: u8 = 0x42;

/// A wire Status changed of `state` for attention episode `episode`,
/// changed `second` seconds into the minute.
fn episode_status(state: &str, episode: u64, second: u32) -> Act {
    let status =
        json!({"state": state, "changed_at": utc(second), "episode_id": episode.to_string()});
    Act::Send(STATUS_CHANGED, json!({ "status": status }))
}

/// NOT-01 (Monitor) and NOT-02 (Monitor: the queue), with fake daemons, and
/// INP-05 (Monitor: toast clicks): a final outcome the first Initial
/// metadata already knew never toasts (owner decision on #115), while
/// attention pending at startup toasts once, with the Ctrl+F hint. A
/// burst of six attention episodes from one session, each under a new
/// title, shows E1, E2 and E3, then, without a hint, `More events
/// occurred. Check sessions list` in place of E4 to E6: the queue holds
/// three toasts (owner decision on #115). A final outcome learned after its
/// session was seen running toasts once, without a hint, and disappears by
/// itself. Clicking a toast dismisses it at once, never selecting,
/// acquiring or acknowledging: the selection, its control and its pending
/// attention stay. Opening the large drawer and the key bindings screen toasts
/// nothing again: the pending episodes were toasted. One bell rings as each
/// attention or final toast's full title is first shown, five in all; the
/// overflow toast, bright black, never rings, and the failed final's
/// border is red (TST-06, TST-08). Pending's toast begins
/// while the host is still reading the monitor's startup output: its hold
/// and bell wait for its title to be written (owner decision on #115,
/// 2026-11-17), so it is seen however slowly the host reads.
#[test]
fn toasts_announce_each_episode_and_final_once_and_queue_three_then_more() {
    let package = Package::new();
    without_first_run_toast(&package);
    // The acquisition initial selection starts is never granted, nor timed
    // out while the test runs.
    limits_config(&package, json!({"deadlines": {"operation_ms": 120_000}}));
    let home = package.isolation.home().to_owned();
    let (go, end) = (home.join("burst.go"), home.join("end.go"));
    let ear = Ear::default();
    let created = "2026-01-01T00:00:00.000Z";
    let start = |suffix: u8, answer: Answer| {
        FakeDaemon::start(&package, fake_id(suffix), created, answer, &ear)
    };
    let known = with_status(
        "known",
        wire_status("completed", &utc(1)),
        Some(exited(0)),
        vec![],
    );
    let pending = with_status(
        "pending",
        wire_status("needs_attention", &utc(2)),
        None,
        vec![],
    );
    let mut burst = vec![Act::Await(go.clone())];
    for episode in 1..=6u32 {
        if episode > 1 {
            burst.push(episode_status(
                "acknowledged",
                (episode - 1).into(),
                2 * episode,
            ));
        }
        burst.push(Act::Send(
            TITLE_CHANGED,
            json!({"title": format!("E{episode}")}),
        ));
        burst.push(episode_status(
            "needs_attention",
            episode.into(),
            2 * episode + 1,
        ));
    }
    burst.push(Act::Await(end.clone()));
    let failed = json!({"state": "failed", "changed_at": utc(30), "episode_id": null});
    burst.push(Act::Send(
        COMMAND_FINAL,
        json!({"command_result": exited(1), "status": failed}),
    ));
    let later = with_status("later", wire_status("running", &utc(3)), None, burst);
    let daemons = [start(0xe1, known), start(0xe2, pending), start(0xe3, later)];
    let mut terminal = outer(&package, "c2 monitor");
    let top = session_top_row(
        usize::from(COLS),
        "pending",
        &[ATTENTION, "Acquiring", SESSIONS_HINT],
    );
    toast_shown_with(&terminal, &attention_toast("pending"), |screen| {
        screen.lines().next() == Some(top.as_str())
    });
    rang(&mut terminal, 1);
    click_toast(&mut terminal, (ROWS, COLS));
    no_toast(&terminal);
    top_row_is(&mut terminal, &top);

    fs::write(&go, b"").unwrap();
    for label in ["E1", "E2", "E3"] {
        toast_shown(&terminal, &attention_toast(label));
        click_toast(&mut terminal, (ROWS, COLS));
    }
    toast_coloured(
        &terminal,
        &toast(45, MORE, None),
        AnsiColor::BrightBlack,
        |_| true,
    );
    click_toast(&mut terminal, (ROWS, COLS));
    no_toast(&terminal);
    rang(&mut terminal, 4);

    terminal.send("\x07").unwrap();
    listed_with(&terminal, ATTENTION, "E6");
    // A toast the menu brought would begin with the frame that opened it
    // and ring once its title showed: no toast shows, four bells stay
    // four, and the fifth is E6's.
    terminal.send("p").unwrap();
    searching(&terminal, "p");
    terminal.send(ESCAPE).unwrap();
    drawer_closed(&terminal);
    terminal.send("\x02").unwrap();
    shows_row(&mut terminal, "Exit the monitor");
    terminal.send(ESCAPE).unwrap();
    frame_lacks(&terminal, "Exit the monitor");
    assert_eq!(bells(&terminal), 4);
    no_toast(&terminal);
    top_row_is(&mut terminal, &top);

    fs::write(&end, b"").unwrap();
    toast_coloured(&terminal, &toast(6, "E6", None), AnsiColor::Red, |_| true);
    rang(&mut terminal, 5);
    no_toast(&terminal);
    terminal.send("\x07").unwrap();
    listed_with(&terminal, "Failed (exit 1)", "E6");
    listed_with(&terminal, "Succeeded", "known");
    terminal.send(ESCAPE).unwrap();
    drawer_closed(&terminal);
    terminal.send("\x1dx").unwrap();
    assert_released(&package, &mut terminal, 0);
    assert_eq!(bells(&terminal), 5);
    drop(daemons);
    package.assert_clean();
}

/// STA-06 (Monitor), CTL-03 (Monitor: notification cases), NOT-02
/// (Monitor: shape, ellipsis, resize and bell) and TRM-03 (Monitor: toast
/// resize case), through real daemons: Beta's OSC 9;4 progress and an
/// incomplete OSC 99 chunk request nothing and toast nothing; its OSC 9
/// text notification needs attention and toasts once, bottom-right in
/// yellow, `Beta` above the Ctrl+F hint, ringing one bell. Resized to
/// 80x25 under it, the toast is 32 cells, 40% of the host, the hint ending
/// in `…`, with no second bell. While that episode is pending, an OSC 777
/// notify and a complete OSC 99 notification toast nothing more. Once
/// Ctrl+F has acknowledged Beta, dismissing its toast, Done, selected and
/// viewed, exits 3: a final outcome learned while viewed never toasts, not
/// even once a menu opens (NOT-01). With Alpha selected again, Beta's OSC 777 notify is a new episode and toasts once
/// more; prefix+x exits at once while it draws.
#[test]
fn notifications_toast_once_per_episode_and_progress_never_does() {
    let package = Package::new();
    without_first_run_toast(&package);
    let mut terminal = outer(&package, "c2 monitor");
    opened(&mut terminal);
    kept(&package, &watched("Alpha"), "finish");
    ready_at(&mut terminal, "Alpha", RUNNING, "29 120");
    kept(&package, &watched("Beta"), "finish");
    glance(&mut terminal, RUNNING, "Beta");

    emitted(
        &package,
        "Beta",
        b"\x1b]9;4;1;50\x1b\\\x1b]99;i=1:d=0;part\x1b\\",
    );
    retitle(&package, "Beta", "Beta 2");
    glance(&mut terminal, RUNNING, "Beta 2");
    assert_eq!(bells(&terminal), 0);
    no_toast(&terminal);

    emit(&package, "Beta", b"\x1b]9;Build finished\x07");
    toast_shown(&terminal, &attention_toast("Beta 2"));
    rang(&mut terminal, 1);
    terminal.resize(25, 80).unwrap();
    let narrow = attention_toast("Beta 2");
    toast_shown(&terminal, &narrow);
    terminal.resize(ROWS, COLS).unwrap();
    emitted(
        &package,
        "Beta",
        b"\x1b]777;notify;Again;Still\x1b\\\x1b]99;;Hello\x1b\\",
    );
    retitle(&package, "Beta", "Beta 3");
    glance(&mut terminal, ATTENTION, "Beta 3");
    terminal.send("\x06").unwrap();
    ready_at(&mut terminal, "Beta 3", ACKNOWLEDGED, "29 120");
    no_toast(&terminal);
    assert_eq!(bells(&terminal), 1);

    // Running on any clock. Without the report, a release archive's daemon
    // would see the title change and soon request attention (`settled`).
    kept(&package, &working(&stepped("Done", &["exit 3"])), "finish");
    glance(&mut terminal, RUNNING, "Done");
    terminal.send("\x07Done\r").unwrap();
    top_row_is(&mut terminal, &controlled("Done", RUNNING));
    step(&package, "Done", 1);
    let ended = session_top_row(
        usize::from(COLS),
        "Done",
        &["Failed (exit 3)", READ_ONLY, SESSIONS_HINT],
    );
    top_row_is(&mut terminal, &ended);
    glance(&mut terminal, "Failed (exit 3)", "Done");
    assert_eq!(bells(&terminal), 1);
    no_toast(&terminal);

    terminal.send("\x07Alpha\r").unwrap();
    top_row_is(&mut terminal, &controlled("Alpha", RUNNING));
    emit(&package, "Beta", b"\x1b]777;notify;Done;All good\x1b\\");
    toast_shown(&terminal, &attention_toast("Beta 3"));
    rang(&mut terminal, 2);
    terminal.send("\x1dx").unwrap();
    assert_released(&package, &mut terminal, 0);
    assert_eq!(bells(&terminal), 2);
    finish_sessions(&package, "finish");
    package.assert_clean();
}

/// TST-08, CHR-11 and INP-05 (Monitor, #1485; hooked monitor only): a toast
/// over a dialog keeps the host's own background and its border's own
/// colour, while the cells round it are half way to black; a click on it
/// dismisses it and leaves the dialog open. The interface's clock stands
/// still while the toast is looked at, so it stays however long that takes.
#[test]
fn tst_08_a_toast_over_the_backdrop_is_not_darkened() {
    const GRAY: &[(usize, [u8; 3])] = &[(256, [200, 200, 200]), (257, [100, 100, 100])];
    if archive() {
        return;
    }
    let package = Package::new();
    without_first_run_toast(&package);
    let config = fs::read_to_string(config_file(&package)).unwrap();
    let still = config.replacen("[tui]", "[tui]\nanimations = false", 1);
    fs::write(config_file(&package), still).unwrap();
    kept(&package, &watched("Alpha"), "finish");
    let file = package.isolation.home().join("interface-clock");
    let clock = StillClock::stopped(file.clone());
    let hook = format!("CLIMON2_MONITOR_INTERFACE_CLOCK={}", quote(&file));
    let command = titled(&format!("COLORTERM=truecolor {hook} c2 monitor"));
    let options = climon2_test_term::Options {
        colours: GRAY,
        ..climon2_test_term::Options::default()
    };
    let bash = Path::new("/bin/bash");
    let mut terminal = support::outer_with(&package, bash, &command, (ROWS, COLS), options);
    let mut from = 0;
    let live = controlled("Alpha", RUNNING);
    moving(Some(&clock), &mut from, &terminal, |screen| {
        screen.lines().next() == Some(live.as_str())
    });
    kept(&package, &watched("Beta"), "finish");
    terminal.send("\x0c").unwrap();
    let dialog = |screen: &str| screen.contains("A relay is a program on another");
    moving(Some(&clock), &mut from, &terminal, dialog);
    emit(&package, "Beta", b"\x1b]9;over\x07");
    let wanted = attention_toast("Beta");
    let border = wanted[0].clone();
    moving(Some(&clock), &mut from, &terminal, |screen| {
        screen.contains(&border) && screen.contains(wanted[2].as_str())
    });
    toast_shown_with(&terminal, &wanted, dialog);
    let (last, left) = (
        usize::from(ROWS) - 1,
        usize::from(COLS) - wanted[0].chars().count(),
    );
    let half = Color::Rgb(50, 50, 50);
    let background = |row: usize, column: usize| terminal.cells(row)[column].background;
    for (row, column) in [(last - 3, left), (last, left - 1), (1, 0), (last, 0)] {
        assert_eq!(background(row, column), half, "{row}, {column}");
    }
    for row in last - 2..=last {
        for column in left..usize::from(COLS) {
            assert_eq!(background(row, column), Color::Default, "{row}, {column}");
        }
    }
    click_toast(&mut terminal, (ROWS, COLS));
    moving(Some(&clock), &mut from, &terminal, |screen| {
        !screen.contains(&border)
    });
    whole_frame_shows(&terminal, "the dialog still open", dialog);
    click(&mut terminal, last, 0);
    moving(Some(&clock), &mut from, &terminal, |screen| !dialog(screen));
    terminal.send("\x1dx").unwrap();
    support::assert_released(&package, &mut terminal, 0);
    finish_sessions(&package, "finish");
    package.assert_clean();
}

/// FOC-01 (Monitor: toast cases), NOT-01 (Monitor: a menu makes suppressed
/// attention eligible) and INP-05 (Monitor: toast cases), through real
/// daemons: Alpha, selected and viewed, needs attention without a toast.
/// Opening the large drawer makes that never-toasted episode eligible: its
/// toast draws over the menu. Cancelling the large drawer defers Alpha's
/// acknowledgement, but the toast covering Alpha's canvas, then Beta's and
/// Gamma's queued behind it, stop it counting as viewed: once the monitor
/// shows the SIZE Alpha wrote after a later host resize, Alpha still needs
/// attention, and it is acknowledged only once no toast covers it. With
/// Delta's toast covering Alpha, typed keys still reach Alpha, and a drag
/// Alpha's press began before the toast appeared keeps going to Alpha over
/// the toast, through its release. A new click on the toast only dismisses
/// it: Alpha receives nothing for it, Delta is neither selected, acquired
/// nor acknowledged.
#[test]
fn a_covering_toast_stops_viewing_while_keys_and_drags_still_reach_the_session() {
    let package = Package::new();
    without_first_run_toast(&package);
    let mut terminal = outer(&package, "c2 monitor");
    opened(&mut terminal);
    kept(&package, &watched("Alpha"), "finish");
    ready_at(&mut terminal, "Alpha", RUNNING, "29 120");
    for name in ["Beta", "Gamma", "Delta"] {
        kept(&package, &watched(name), "finish");
    }
    // No large drawer before Alpha's attention: cancelling one would defer an
    // acknowledgement that could meet it.
    report_state(&package, "Alpha", "idle");
    top_row_is(&mut terminal, &controlled("Alpha", ATTENTION));
    retitle(&package, "Alpha", "Alpha 2");
    top_row_is(&mut terminal, &controlled("Alpha 2", ATTENTION));
    assert_eq!(bells(&terminal), 0);
    no_toast(&terminal);

    terminal.send("\x07").unwrap();
    toast_shown_with(&terminal, &attention_toast("Alpha 2"), |screen| {
        listed_row(screen, "Needs attention Alpha 2")
    });
    terminal.send(ESCAPE).unwrap();
    for name in ["Beta", "Gamma"] {
        emit(&package, name, b"\x1b]9;queued\x07");
    }
    drawer_closed(&terminal);
    terminal.resize(ROWS - 1, COLS).unwrap();
    ready_at(&mut terminal, "Alpha 2", ATTENTION, "28 120");
    rang(&mut terminal, 3);
    whole_frame_shows(&terminal, "Alpha acknowledged once uncovered", |screen| {
        let top = controlled("Alpha 2", ACKNOWLEDGED);
        screen.lines().next() == Some(top.as_str()) && !screen.contains(['╭', '╰', '│'])
    });
    terminal.resize(ROWS, COLS).unwrap();
    ready_at(&mut terminal, "Alpha 2", ACKNOWLEDGED, "29 120");

    set_modes(
        &package,
        &terminal,
        "Alpha",
        b"\x1b[?1002h\x1b[?1006h",
        "M1",
    );
    terminal.send("\x1b[<0;10;10M").unwrap();
    let mut expected = b"\x1b[<0;10;9M".to_vec();
    received_by(&package, "Alpha", &expected);
    emit(&package, "Delta", b"\x1b]9;covering\x07");
    toast_shown(&terminal, &attention_toast("Delta"));
    terminal.send("k\x1b[<32;115;28M\x1b[<0;115;28m").unwrap();
    expected.extend(b"k\x1b[<32;115;27M\x1b[<0;115;27m");
    received_by(&package, "Alpha", &expected);
    terminal.send("\x1b[<0;115;28M\x1b[<0;115;28m").unwrap();
    no_toast(&terminal);
    terminal.send("m").unwrap();
    expected.extend(b"m");
    received_by(&package, "Alpha", &expected);
    rang(&mut terminal, 4);
    top_row_is(&mut terminal, &controlled("Alpha 2", RUNNING));
    glance(&mut terminal, ATTENTION, "Delta");
    let detached = json!({"lifecycle": "detached", "attachments": 0, "controlled": false});
    listed_as(&package, "Delta", &detached);
    terminal.send("\x1dx").unwrap();
    assert_released(&package, &mut terminal, 0);
    finish_sessions(&package, "finish");
    package.assert_clean();
}

/// CFG-01 (Monitor: hints and bell): with `tui.show_key_hints` false and
/// the bell saved off in the preferences file, no implicit hint shows anywhere and no bell rings,
/// while every binding works and toasts and host attention reports go on:
/// the empty state shows no hint and no first-run toast shows by
/// itself; the selected session's top row and the large drawer show no hint or
/// footer; the take control screen another client's takeover leaves shows no
/// takeover hint, yet the take-control key acquires; Beta's notification
/// toasts as three rows, `Beta` alone, with no bell, while the host hears
/// that attention is pending; Ctrl+F jumps to Beta and prefix+x exits.
#[test]
fn without_key_hints_or_bell_no_hint_shows_and_no_bell_rings() {
    let package = Package::new();
    fs::write(config_file(&package), QUIET).unwrap();
    fs::write(
        preferences_file(&package),
        "version = 1\nbell = false\nchrome = false\n",
    )
    .unwrap();
    let mut terminal = outer(&package, "c2 monitor");
    let quiet = centred_below(&unselected_bar(COLS, false), ROWS, COLS, &[EMPTY]);
    shows(&mut terminal, &quiet);
    let alpha = kept(&package, &watched("Alpha"), "finish");
    let plain = |label: &str, status: &str, control: &str| {
        session_top_row(usize::from(COLS), label, &[status, control])
    };
    whole_frame_shows(&terminal, "Alpha ready, without a hint", |screen| {
        let mut rows = screen.lines();
        rows.next() == Some(plain("Alpha", RUNNING, CONTROLLING).as_str())
            && rows
                .nth(1)
                .is_some_and(|row| row.starts_with("SIZE 29 120"))
    });
    kept(&package, &watched("Beta"), "finish");
    terminal.send("\x07").unwrap();
    let rows = [(RUNNING, "Beta"), (RUNNING, "Alpha")];
    drawer_shows(&terminal, ("", None), &rows, &[FIRST + 1]);
    terminal.send(ESCAPE).unwrap();
    drawer_closed(&terminal);

    let other = attach(&package, &alpha);
    let screen = centred_below(
        &plain("Alpha", RUNNING, NOT_CONTROLLING),
        ROWS,
        COLS,
        &[VIEWED_ELSEWHERE],
    );
    shows(&mut terminal, &screen);
    terminal.send("t").unwrap();
    whole_frame_shows(&terminal, "Alpha taken back", |screen| {
        screen.lines().next() == Some(plain("Alpha", RUNNING, CONTROLLING).as_str())
    });

    emit(&package, "Beta", b"\x1b]9;Build finished\x07");
    toast_shown(&terminal, &toast(8, "Beta", None));
    host_heard(&mut terminal, &[WORKING, BLOCKED]);
    terminal.send("\x06").unwrap();
    whole_frame_shows(&terminal, "Beta acknowledged", |screen| {
        screen.lines().next() == Some(plain("Beta", ACKNOWLEDGED, CONTROLLING).as_str())
    });
    terminal.send("\x1dx").unwrap();
    assert_released(&package, &mut terminal, 0);
    assert_eq!(bells(&terminal), 0);
    detach(other);
    finish_sessions(&package, "finish");
    package.assert_clean();
}

/// Has the selected [`watched`] session `title` write `report`, then
/// `marker`, and waits until the monitor shows it with `status` in its top
/// row: the daemon read the report before the marker, so the status shown
/// with the marker follows it.
fn reported(
    terminal: &mut Terminal,
    package: &Package,
    title: &str,
    report: &[u8],
    marker: &str,
    status: &str,
) {
    set_modes(package, terminal, title, report, marker);
    top_row_is(terminal, &controlled(title, status));
}

/// STA-01, STA-03, STA-04 and STA-05 (Monitor: representative sequences
/// through a real daemon) and INP-01 (Monitor: uppercase J and a pasted
/// Ctrl+F are literal): Seq, the initial selection, reports root
/// `working` (Running), then `idle` (Needs attention), then `working`,
/// which changes nothing shown while attention is pending. Prefix then J,
/// and a pasted Ctrl+F, reach Seq as its input, never jumping to Other,
/// which needs attention too, and that accepted input clears Seq's
/// attention: Running. `blocked` needs attention again, and Enter on Seq
/// acknowledges it; `done` after the acknowledgement needs attention again,
/// a new episode; `error` and `clear` leave it pending, as do the OSC 133
/// prompt, command and finish boundaries; after `working`, typed input
/// clears it again.
#[test]
fn representative_status_sequences_show_the_right_row_states() {
    let package = Package::new();
    without_first_run_toast(&package);
    let mut terminal = outer(&package, "c2 monitor");
    opened(&mut terminal);
    kept(&package, &watched("Seq"), "finish");
    ready_at(&mut terminal, "Seq", RUNNING, "29 120");
    kept(&package, &watched("Other"), "finish");
    // The host hears that Other needs attention, without the large drawer,
    // whose cancelling would acknowledge Seq.
    report_state(&package, "Other", "idle");
    host_heard(&mut terminal, &[WORKING, BLOCKED]);
    let osc = |state: &str| format!("\x1b]7501;state={state}\x1b\\").into_bytes();
    reported(
        &mut terminal,
        &package,
        "Seq",
        &osc("idle"),
        "M1",
        ATTENTION,
    );
    reported(
        &mut terminal,
        &package,
        "Seq",
        &osc("working"),
        "M2",
        ATTENTION,
    );
    terminal.send("\x1dJ").unwrap();
    terminal.paste("\x06").unwrap();
    received_by(&package, "Seq", b"\x1dJ\x06");
    top_row_is(&mut terminal, &controlled("Seq", RUNNING));

    reported(
        &mut terminal,
        &package,
        "Seq",
        &osc("blocked"),
        "M3",
        ATTENTION,
    );
    terminal.send("\x07").unwrap();
    enter_on(&mut terminal, "Seq");
    top_row_is(&mut terminal, &controlled("Seq", ACKNOWLEDGED));
    reported(
        &mut terminal,
        &package,
        "Seq",
        &osc("done"),
        "M4",
        ATTENTION,
    );
    reported(
        &mut terminal,
        &package,
        "Seq",
        &osc("error"),
        "M5",
        ATTENTION,
    );
    reported(
        &mut terminal,
        &package,
        "Seq",
        &osc("clear"),
        "M6",
        ATTENTION,
    );
    let boundaries = b"\x1b]133;A\x07\x1b]133;B\x07\x1b]133;C\x07\x1b]133;D;0\x07";
    reported(&mut terminal, &package, "Seq", boundaries, "M7", ATTENTION);
    reported(
        &mut terminal,
        &package,
        "Seq",
        &osc("working"),
        "M8",
        ATTENTION,
    );
    terminal.send("z").unwrap();
    received_by(&package, "Seq", b"\x1dJ\x06z");
    top_row_is(&mut terminal, &controlled("Seq", RUNNING));
    terminal.send("\x1dx").unwrap();
    assert_released(&package, &mut terminal, 0);
    finish_sessions(&package, "finish");
    package.assert_clean();
}

/// A host wide enough for a fake session's label and its error slot.
const WIDE: u16 = 200;

/// An idle fake session titled `title`, served until the monitor leaves.
fn idle(title: &str) -> Answer {
    with_status(title, wire_status("idle", &utc(1)), None, Vec::new())
}

/// Every client the fakes heard Open from, in order.
fn served(ear: &Ear) -> Vec<&'static str> {
    heard(ear, Heard::Served)
}

/// Waits, within a bound, until `ear` has heard `count` Opens.
fn until_served(ear: &Ear, count: usize) {
    climon2_test_term::give_up::until(|gave_up| {
        if served(ear).len() >= count {
            return Some(());
        }
        assert!(!gave_up, "served only {:?}", served(ear));
        None
    });
}

/// DSC-02 (Monitor) and LIM-06 (Monitor, start case; #120): with one start
/// slot and `scheduling.newer_start_burst` at 1, four sessions whose starts
/// all stall (their daemons never answer Open, so each start lasts its
/// `deadlines.start_ms`) start newest first, except that after each newer
/// start the oldest waiting one has its turn: 4, 1, 3, 2 by creation.
/// Every session is started, none capped or left out, and while the starts
/// stall the large drawer opens and lists them and prefix+x exits at once.
#[test]
fn stalled_newer_starts_give_the_oldest_session_its_turn_while_the_monitor_responds() {
    let package = Package::new();
    without_first_run_toast(&package);
    limits_config(
        &package,
        json!({
            "scheduling": {"starts": 1, "newer_start_burst": 1},
            "deadlines": {"start_ms": 1000},
            "retry": {"initial_ms": 3_600_000, "cap_ms": 3_600_000},
        }),
    );
    let never = package.isolation.home().join("never");
    let ear = Ear::default();
    let ids = [0xe1, 0xe2, 0xe3, 0xe4].map(fake_id);
    let fakes: Vec<_> = (1..)
        .zip(ids)
        .map(|(second, id)| {
            let stalls = Turns::answer(vec![vec![Act::Await(never.clone())]]);
            let created = format!("2026-01-01T00:00:0{second}.000Z");
            FakeDaemon::start(&package, id, &created, stalls, &ear)
        })
        .collect();
    let mut terminal = outer(&package, "c2 monitor");
    until_served(&ear, 1);
    terminal.send("\x07").unwrap();
    // The list cuts each fake's ID: count their rows.
    whole_frame_shows(&terminal, "every session listed", |screen| {
        let rows = drawer_rows(screen);
        let fakes = rows.iter().filter(|row| row.contains(" fake 0d5c"));
        fakes.count() == ids.len()
    });
    terminal.send(ESCAPE).unwrap();
    drawer_closed(&terminal);
    // Each start began once the one before it failed, so after the k-th
    // Open is served, moving the clients' clock a start deadline on fails
    // that start alone, and the next one begins (#1608).
    for started in 1..=4 {
        until_served(&ear, started);
        package.client_clock().set(1001 * started as u64);
    }
    assert_eq!(served(&ear), [ids[3], ids[0], ids[2], ids[1]]);
    // Exit once the last start has failed: no connection is left whose
    // departure shutdown could not confirm (#118), so exit is clean.
    terminal.send("\x07").unwrap();
    // The list cuts each fake's ID: every fake's row says Unavailable.
    whole_frame_shows(&terminal, "every start failed", |screen| {
        let rows = drawer_rows(screen);
        let failed = rows
            .iter()
            .filter(|row| row.starts_with("Unavailable fake"));
        failed.count() == ids.len()
    });
    terminal.send("\x1dx").unwrap();
    assert_released(&package, &mut terminal, 0);
    drop(fakes);
    package.assert_clean();
}

/// Has the dynamic loader's blocked open of the FIFO `library` return, as
/// often as it is opened again, until `terminal` shows `shown`.
fn unstall(terminal: &Terminal, library: &Path, shown: &str) {
    use std::os::unix::fs::OpenOptionsExt;
    let reached = climon2_test_term::give_up::poll_for(|| {
        if terminal.screen().contains(shown) {
            return Some(());
        }
        // A reader waiting in open lets this writer in; closing it at once
        // gives the reader end of file. With no reader it fails at once.
        let _ = fs::OpenOptions::new()
            .write(true)
            .custom_flags(libc::O_NONBLOCK)
            .open(library);
        None
    });
    assert!(reached.is_some(), "{shown} never shown");
}

/// DSC-02 (Monitor, Fault: one release stalled), the Linux amendment (a
/// load that never returns is a native fault: load workers have no
/// deadline, the system loader serializes loading) and the owner decision
/// on `deadlines.load_ms` (#120): release 0.0.98's library is a FIFO, so
/// the dynamic loader's open of it does not return. Its session, the
/// newest, stays Starting and, once selected, says `library loading
/// slowly`; the load is never aborted. Meanwhile the monitor stays
/// responsive (the large drawer lists and selects, prefix+x exits) and the
/// client of the release already loaded keeps working: its status change
/// still arrives. A session created during the stall starts once the open
/// returns, when the stalled release is refused and its session
/// Unavailable. On glibc the stalled loader also holds up every new thread
/// (its TLS lock), so no new client or discovery probe can start until then:
/// an open owner question on #120.
#[test]
fn a_stalled_release_load_is_reported_and_never_holds_up_the_monitor() {
    const STALLED: &str = "0.0.98";
    let package = Package::private();
    without_first_run_toast(&package);
    limits_config(
        &package,
        json!({
            "deadlines": {"load_ms": 1000, "operation_ms": 300_000},
            "retry": {"initial_ms": 3_600_000, "cap_ms": 3_600_000},
        }),
    );
    let folder = package.executable_home().join(STALLED);
    fs::create_dir_all(&folder).unwrap();
    let library = folder.join(support::LIBRARY);
    let mode = nix::sys::stat::Mode::S_IRUSR | nix::sys::stat::Mode::S_IWUSR;
    nix::unistd::mkfifo(&library, mode).unwrap();
    let ear = Ear::default();
    let [loaded, stalled, older] = [0xf1, 0xf2, 0xf3].map(fake_id);
    let change = package.isolation.home().join("loaded.change");
    let changes = with_status(
        "Loaded",
        wire_status("idle", &utc(1)),
        None,
        vec![
            Act::Hold(change.clone()),
            Act::Send(
                STATUS_CHANGED,
                json!({"status": wire_status("running", &utc(10))}),
            ),
        ],
    );
    let mut fakes = vec![FakeDaemon::start(
        &package,
        loaded,
        "2026-01-01T00:00:02.000Z",
        changes,
        &ear,
    )];
    let mut terminal = outer_sized(&package, "c2 monitor", WIDE);
    top_row_starts(&terminal, "Loaded ");
    fakes.push(FakeDaemon::of(
        &package,
        (stalled, STALLED),
        "2026-01-01T00:00:03.000Z",
        idle("Stalled"),
        &ear,
    ));
    terminal.send("\x07").unwrap();
    enter_on(&mut terminal, stalled);
    let slowly = format!("fake {stalled} | library loading slowly ");
    top_row_starts(&terminal, &slowly);
    fakes.push(FakeDaemon::start(
        &package,
        older,
        "2026-01-01T00:00:01.000Z",
        idle("Older"),
        &ear,
    ));
    fs::write(&change, b"").unwrap();
    terminal.send("\x07").unwrap();
    listed_with(&terminal, RUNNING, "Loaded");
    listed_with(&terminal, "Starting", &format!("fake {stalled}"));
    terminal.send(ESCAPE).unwrap();
    drawer_closed(&terminal);
    top_row_starts(&terminal, &slowly);
    unstall(&terminal, &library, "Unavailable");
    terminal.send("\x07").unwrap();
    listed_with(&terminal, STATUS, "Older");
    terminal.send(ESCAPE).unwrap();
    drawer_closed(&terminal);
    terminal.send("\x1dx").unwrap();
    support::assert_released(&package, &mut terminal, 0);
    drop(fakes);
    package.assert_clean();
}

/// What one client instance reserves by default: its library's share of
/// `memory.client_bytes` (3,407,872 bytes), and its owner's 2 MiB stack.
/// The release needs no workers (#1222).
const INSTANCE: u64 = 3_407_872 + 2_097_152;
/// The monitor's parser and one release's 64 MiB reservation.
const RELEASE_AND_PARSER: u64 = 2_097_152 + 67_108_864;

/// LIM-04 (Monitor, Fault: memory), relaxed qualification's raised
/// reservation, and the Awaiting resources rows of #120 (confirmed
/// not-connected scenario; derived Enter scenario): with
/// `memory.total_bytes` holding the parser, the release's qualified 64 MiB
/// (raised from a configured 1 MiB) and exactly two instances, two
/// sessions start and a third, arriving later, is resource-blocked. It is
/// listed as `Awaiting resources` among the not-connected rows; Enter
/// selects it read-only, with no terminal content, its condition and what
/// is short, and acquires nothing. Once one session ends its reservation is
/// freed and the blocked session is admitted: as its client opens the
/// monitor, which has it selected, sends one Acquire with no key pressed
/// (#1963).
#[test]
fn a_resource_blocked_session_awaits_resources_until_capacity_is_freed() {
    let package = Package::new();
    without_first_run_toast(&package);
    limits_config(
        &package,
        json!({
            "memory": {
                "total_bytes": RELEASE_AND_PARSER + 2 * INSTANCE,
                "history_bytes_total": 16_777_216,
            },
            "resources": {"release_bytes": 1_048_576},
            "deadlines": {"operation_ms": 300_000},
            "retry": {"admission_ms": 100},
        }),
    );
    let ear = Ear::default();
    let [alpha, beta, gamma] = [0xa7, 0xa8, 0xa9].map(fake_id);
    let go = package.isolation.home().join("alpha.go");
    let ends = with_status(
        "Alpha",
        wire_status("idle", &utc(2)),
        None,
        vec![
            Act::Hold(go.clone()),
            Act::Send(
                COMMAND_FINAL,
                json!({"command_result": exited(0), "status": null}),
            ),
        ],
    );
    let mut fakes = vec![
        FakeDaemon::start(&package, alpha, "2026-01-01T00:00:02.000Z", ends, &ear),
        FakeDaemon::start(
            &package,
            beta,
            "2026-01-01T00:00:01.000Z",
            idle("Beta"),
            &ear,
        ),
    ];
    let mut terminal = outer_sized(&package, "c2 monitor", WIDE);
    top_row_starts(&terminal, "Alpha ");
    let watched = Turns::answer(vec![vec![
        opened_selecting(true, false),
        initial_metadata("Gamma", Some(wire_status("idle", &utc(3))), None),
    ]]);
    fakes.push(FakeDaemon::start(
        &package,
        gamma,
        "2026-01-01T00:00:03.000Z",
        watched,
        &ear,
    ));
    terminal.send("\x07").unwrap();
    let awaiting = "Awaiting resources";
    let (gamma_row, beta_row) = (format!("{awaiting} fake {gamma}"), format!("{STATUS} Beta"));
    // The order is read from the frame the wait ended on (#1170).
    let screen = whole_frame_found(&terminal, "Alpha, Beta and Gamma listed", |screen| {
        let listed = listed_row(screen, &gamma_row)
            && listed_row(screen, &beta_row)
            && screen.contains("Alpha");
        listed.then(|| screen.to_owned())
    });
    let at = |text: &str| screen.find(text).unwrap();
    assert!(
        at("Alpha") < at(awaiting) && at("Beta") < at(awaiting),
        "{screen}"
    );
    enter_on(&mut terminal, gamma);
    let short = "not enough memory: 5505024 bytes needed, 0 bytes available";
    let top = session_top_row(
        usize::from(WIDE),
        &format!("fake {gamma} | {short}"),
        &[awaiting, "", SESSIONS_HINT],
    );
    shows(
        &mut terminal,
        &centred_below(&top, ROWS, WIDE, &[NO_CONTENT, awaiting]),
    );
    assert!(served(&ear).iter().all(|id| *id != gamma));
    fs::write(&go, b"").unwrap();
    let top = session_top_row(
        usize::from(WIDE),
        "Gamma",
        &[STATUS, "Acquiring", SESSIONS_HINT],
    );
    shows(&mut terminal, &centred_below(&top, ROWS, WIDE, &[]));
    terminal.send("\x1dx").unwrap();
    support::assert_released(&package, &mut terminal, 0);
    // The daemon has heard everything once the monitor has left.
    let asked = requests_by_turn(&ear, gamma).concat();
    let acquires = asked.iter().filter(|request| **request == ACQUIRE).count();
    assert_eq!(acquires, 1, "{asked:?}");
    drop(fakes);
    package.assert_clean();
}

/// LIM-01 (Monitor; #1222): with `resources.max_workers_per_client` at
/// zero the release, which needs no workers, gets its client.
#[test]
fn a_release_without_workers_is_admitted_where_none_is_allowed() {
    let package = Package::new();
    without_first_run_toast(&package);
    limits_config(
        &package,
        json!({"resources": {"max_workers_per_client": 0}}),
    );
    let ear = Ear::default();
    let id = fake_id(0xb6);
    let created = "2026-01-01T00:00:01.000Z";
    let fake = FakeDaemon::start(&package, id, created, idle("Steady"), &ear);
    let mut terminal = outer_sized(&package, "c2 monitor", WIDE);
    top_row_starts(&terminal, "Steady ");
    terminal.send("\x1dx").unwrap();
    support::assert_released(&package, &mut terminal, 0);
    drop(fake);
    package.assert_clean();
}

/// Relaxed qualification and LIM-01 (Monitor, Fault; #120; hooked library
/// only): with `resources.max_workers_per_client` at zero, below the one
/// worker a library with the `worker` fault needs, the session is rejected
/// explicitly and for good before any client is created (no library log),
/// never by raising the limit.
#[test]
fn too_many_qualified_workers_is_an_explicit_rejection_before_any_create() {
    if archive() {
        return;
    }
    let package = Package::new();
    without_first_run_toast(&package);
    limits_config(
        &package,
        json!({"resources": {"max_workers_per_client": 0}}),
    );
    let ear = Ear::default();
    let id = fake_id(0xb7);
    let fake = FakeDaemon::start(
        &package,
        id,
        "2026-01-01T00:00:01.000Z",
        idle("Never"),
        &ear,
    );
    let hooked = "CLIMON2_LIBRARY_FAULT=worker c2 monitor";
    let mut terminal = outer_sized(&package, hooked, WIDE);
    whole_frame_shows(&terminal, "the row", |screen| {
        screen.contains("No session selected.")
    });
    terminal.send("\x07").unwrap();
    enter_on(&mut terminal, id);
    let why = "the release needs 1 worker threads for each client; \
               monitor.limits.resources.max_workers_per_client allows 0";
    top_row_starts(
        &terminal,
        &format!("fake {id} | the release needs 1 worker"),
    );
    whole_frame_shows(&terminal, "not reconnecting", |screen| {
        screen.contains(&format!("Not reconnecting: {why}"))
    });
    assert!(library_logs(&package, id).is_empty());
    assert!(served(&ear).is_empty());
    terminal.send("\x1dx").unwrap();
    support::assert_released(&package, &mut terminal, 0);
    drop(fake);
    package.assert_clean();
}

/// LIM-04 (Monitor, Fault: operating-system limits; #120): admission keeps
/// descriptors within the process's soft descriptor limit less
/// `resources.descriptor_headroom` (64). With the limit at 100, the
/// release's 12 and two clients' 12 each fill it: two sessions start and a
/// third is resource-blocked, saying so. Raising the running monitor's
/// limit to exactly 112 admits it, and the monitor, which has it selected,
/// asks for control of it as its client opens (#1963). The monitor raises its own soft limit at its start
/// (#1256), so the test lowers it to 100 once two sessions have started.
#[cfg(target_os = "linux")]
#[test]
fn the_operating_system_descriptor_limit_bounds_admission_until_it_rises() {
    let package = Package::new();
    without_first_run_toast(&package);
    limits_config(
        &package,
        json!({
            "deadlines": {"operation_ms": 300_000},
            "retry": {"admission_ms": 100},
        }),
    );
    let ear = Ear::default();
    let [one, two, three] = [0xc1, 0xc2, 0xc3].map(fake_id);
    let mut fakes = vec![
        FakeDaemon::start(&package, one, "2026-01-01T00:00:01.000Z", idle("One"), &ear),
        FakeDaemon::start(&package, two, "2026-01-01T00:00:02.000Z", idle("Two"), &ear),
    ];
    let mut terminal = outer_sized(&package, "c2 monitor", WIDE);
    top_row_starts(&terminal, "One ");
    terminal.send("\x07").unwrap();
    listed_with(&terminal, STATUS, "One");
    listed_with(&terminal, STATUS, "Two");
    let (pid, _) = monitor_process(&package);
    soft_descriptor_limit(pid, 100);
    fakes.push(FakeDaemon::start(
        &package,
        three,
        "2026-01-01T00:00:03.000Z",
        idle("Three"),
        &ear,
    ));
    listed_with(&terminal, "Awaiting resources", &format!("fake {three}"));
    enter_on(&mut terminal, three);
    let short = "not enough file descriptors: 12 needed, 0 available";
    top_row_starts(&terminal, &format!("fake {three} | {short}"));
    soft_descriptor_limit(pid, 112);
    let top = session_top_row(
        usize::from(WIDE),
        "Three",
        &[STATUS, "Acquiring", SESSIONS_HINT],
    );
    shows(&mut terminal, &centred_below(&top, ROWS, WIDE, &[]));
    terminal.send("\x1dx").unwrap();
    support::assert_released(&package, &mut terminal, 0);
    drop(fakes);
    package.assert_clean();
}

/// Sets process `pid`'s soft descriptor limit to `soft`, keeping its hard
/// one.
#[cfg(target_os = "linux")]
fn soft_descriptor_limit(pid: i32, soft: u64) {
    let mut limit = libc::rlimit {
        rlim_cur: 0,
        rlim_max: 0,
    };
    // SAFETY: prlimit reads the process's limit into `limit` only.
    assert_eq!(
        unsafe { libc::prlimit(pid, libc::RLIMIT_NOFILE, std::ptr::null(), &mut limit) },
        0
    );
    limit.rlim_cur = soft;
    // SAFETY: prlimit sets only the process's soft limit, keeping its hard one.
    assert_eq!(
        unsafe { libc::prlimit(pid, libc::RLIMIT_NOFILE, &limit, std::ptr::null_mut()) },
        0
    );
}

/// Forward Delete, as a host sends it (`CSI 3 ~`).
const DELETE: &str = "\x1b[3~";
/// The Delete confirmation's offer for a session not known to be over, and
/// for one final or gone (#117).
const TERMINATE: &str = "Terminate and remove";
const REMOVE: &str = "Remove";
/// The Delete confirmation's buttons as they read focused.
const CANCEL_FOCUSED: &str = "[ Cancel ]";
const TERMINATE_FOCUSED: &str = "[ Terminate and remove ]";
const REMOVE_FOCUSED: &str = "[ Remove ]";

/// The Delete confirmation's four lines inside its box for `label`,
/// `status` and `offer`, as `label` and `status` would show if they were
/// the widest (#117). Every status has a space each side (#848, #1473).
fn confirmation(label: &str, status: &str, offer: &str) -> [String; 4] {
    let buttons = format!("[ Cancel ] [ {offer} ]");
    let padded = format!(" {status} ");
    let status = padded.as_str();
    let width = [label, status, &buttons]
        .iter()
        .map(|line| line.chars().count())
        .max()
        .unwrap();
    [label, status, "", buttons.as_str()].map(|line| format!(" {line:<width$} "))
}

/// Waits until a whole frame shows the Delete confirmation, titled, for
/// `label` with `status` (any status when `None`) offering `offer`, with
/// the button `focused` reversed.
fn asks(terminal: &Terminal, (label, status): (&str, Option<&str>), offer: &str, focused: &str) {
    let lines = confirmation(label, status.unwrap_or_default(), offer);
    let reversed = |screen: &str| {
        let rows: Vec<_> = screen.lines().collect();
        let at = rows.windows(5).position(|window| {
            window[0].contains(" Delete session ")
                && window[1].contains(lines[0].as_str())
                && status.is_none_or(|_| window[2].contains(lines[1].as_str()))
                && window[4].contains(lines[3].as_str())
        })?;
        let row = rows[at + 4];
        let start = row[..row.find(lines[3].as_str())?].chars().count();
        let width = lines[3].chars().count();
        let cells = terminal.cells(at + 4);
        let text: String = cells[start..start + width]
            .iter()
            .filter(|cell| cell.rendition.inverse)
            .map(|cell| cell.text.as_str())
            .collect();
        Some(text)
    };
    let what = format!("{} focused on {focused}", lines[3]);
    whole_frame_shows(terminal, &what, |screen| {
        reversed(screen).as_deref() == Some(focused)
    });
}

/// Sets a hooked daemon's status `clock` to `millis` whole, and waits
/// until its daemon has read it (its `.ack`); a release archive's daemons
/// have no such clock.
fn set_clock(clock: &Path, millis: u64) {
    let staged = clock.with_extension("new");
    fs::write(&staged, millis.to_string()).unwrap();
    fs::rename(staged, clock).unwrap();
    if archive() {
        return;
    }
    let mut ack = clock.as_os_str().to_owned();
    ack.push(".ack");
    let reached = climon2_test_term::give_up::poll_for(|| {
        (fs::read_to_string(&ack).ok().as_deref().map(str::trim) == Some(&millis.to_string()))
            .then_some(())
    });
    assert!(reached.is_some(), "the daemon never read its clock");
}

/// Waits until a whole frame shows no Delete confirmation.
fn not_asking(terminal: &Terminal) {
    frame_lacks(terminal, "Delete session");
}

/// DEL-01 (Monitor: default Cancel, nothing sent on cancel, no input
/// leaking out of the dialog, the confirmed session's identity), DEL-02
/// (Monitor: removal only after definitive termination, a gone session only
/// removed, run-local dismissal against rediscovery, a fallback selection
/// that takes control, nothing deleted beyond normal daemon cleanup) and
/// #116's owner decision (a gone session's Delete offers Remove), against
/// real daemons. Bravo, the newer, is the initial selection. Delete on it
/// asks with Cancel focused, hiding the search's cursor; keys, a paste and
/// a click inside the dialog
/// decide nothing, and Enter then cancels back to the large drawer: Bravo is
/// still running, and once the large drawer closes the first thing it receives
/// is what is typed then. Confirmed, Bravo is killed and its row removed;
/// the selection falls to Alpha, now at Bravo's place, which the monitor
/// now shows and so takes control of (owner decision, 2026-12-22). Alpha's daemon killed and proven gone,
/// Delete offers only Remove, which removes its row though its stale
/// metadata stays: two later discovery passes, which list new sessions,
/// never list it again. Bravo's library logs stay.
#[test]
fn delete_terminates_or_removes_only_the_confirmed_session() {
    let package = Package::new();
    without_first_run_toast(&package);
    let alpha = kept(&package, &watched("Alpha"), "finish");
    let bravo = kept(&package, &watched("Bravo"), "finish");
    let mut terminal = outer(&package, "c2 monitor");
    ready_at(&mut terminal, "Bravo", RUNNING, "29 120");
    terminal.send("\x07").unwrap();
    listed_with(&terminal, RUNNING, "Alpha");
    terminal.send(DELETE).unwrap();
    let bravo_running = ("Bravo", Some(RUNNING));
    asks(&terminal, bravo_running, TERMINATE, CANCEL_FOCUSED);
    // The dialog hides the search's cursor.
    assert!(!terminal.modes().cursor_visible);
    terminal
        .send("xy\x1b[A\x1b[200~pasted \r\x1b[201~")
        .unwrap();
    click(&mut terminal, 14, 60);
    terminal.send("\t\t").unwrap();
    asks(&terminal, bravo_running, TERMINATE, CANCEL_FOCUSED);
    terminal.send("\r").unwrap();
    not_asking(&terminal);
    listed_with(&terminal, RUNNING, "Bravo");
    assert!(terminal.modes().cursor_visible);
    terminal.send(ESCAPE).unwrap();
    drawer_closed(&terminal);
    terminal.send("after").unwrap();
    received_by(&package, "Bravo", b"after");

    terminal.send("\x07").unwrap();
    listed_with(&terminal, RUNNING, "Bravo");
    terminal.send(DELETE).unwrap();
    asks(&terminal, bravo_running, TERMINATE, CANCEL_FOCUSED);
    terminal.send("\t").unwrap();
    asks(&terminal, bravo_running, TERMINATE, TERMINATE_FOCUSED);
    terminal.send("\r").unwrap();
    whole_frame_shows(&terminal, "Bravo removed", |screen| {
        !screen.contains("Bravo") && listed_row(screen, &format!("{RUNNING} Alpha"))
    });
    let sessions = package.isolation.climon2_home().join("sessions");
    assert!(!sessions.join(format!("{bravo}.pty")).exists());
    assert!(!library_logs(&package, &bravo).is_empty());
    terminal.send(ESCAPE).unwrap();
    ready_at(&mut terminal, "Alpha", RUNNING, "29 120");

    kill(Pid::from_raw(daemon_of(&package, &alpha)), Signal::SIGKILL).unwrap();
    whole_frame_shows(&terminal, "Alpha gone", |screen| {
        screen
            .lines()
            .next()
            .is_some_and(|top| top_says(top, &format!("Alpha | {GONE}")))
    });
    terminal.send("\x07").unwrap();
    terminal.send(DELETE).unwrap();
    asks(&terminal, ("Alpha", None), REMOVE, CANCEL_FOCUSED);
    terminal.send("\x1b[C").unwrap();
    asks(&terminal, ("Alpha", None), REMOVE, REMOVE_FOCUSED);
    terminal.send("\r").unwrap();
    whole_frame_shows(&terminal, "Alpha removed", |screen| {
        !screen.contains("Alpha") && support::drawer::large(screen).is_some()
    });
    terminal.send(ESCAPE).unwrap();
    shows(&mut terminal, &empty_monitor(ROWS, COLS, &[EMPTY]));
    assert!(sessions.join(format!("{alpha}.pty")).exists());
    for later in ["Charlie", "Delta"] {
        kept(&package, &watched(later), "finish");
        terminal.send("\x07").unwrap();
        listed_with(&terminal, RUNNING, later);
        terminal.send(ESCAPE).unwrap();
        drawer_closed(&terminal);
    }
    terminal.send("\x07").unwrap();
    listed_with(&terminal, RUNNING, "Delta");
    assert!(!terminal.screen().contains("Alpha"));
    terminal.send("\x1dx").unwrap();
    assert_released(&package, &mut terminal, 0);
    // A real listing reclaims the killed daemon's stale metadata.
    package.list();
    finish_sessions(&package, "finish");
    package.assert_clean();
}

/// INP-01 and NOT-03 (Monitor, Delete-dialog cases; owner decision on
/// #117) and the confirmed scenario that cancelling Delete never
/// acknowledges attention, against real daemons. Calm, the newer, is the
/// initial selection, which acknowledges nothing, and comes to need
/// attention under the open large drawer. Inside Delete's dialog on Calm,
/// Ctrl+G and Ctrl+B do nothing (Tab moves the focus as before, and no
/// key introduction shows), and Escape cancels back to the large drawer with
/// Calm still needing attention. Once Asking needs attention too, its
/// daemon's clock moved past Calm's,
/// Ctrl+F inside the dialog on Calm cancels it and jumps to Asking,
/// acknowledging it once viewed, while Calm still needs attention; inside
/// the dialog again, prefix+x exits the monitor, and Calm was never killed.
#[test]
fn inside_the_delete_dialog_ctrl_f_cancels_and_jumps_and_prefix_x_exits() {
    let package = Package::new();
    without_first_run_toast(&package);
    // A release archive's daemons have no clock hook: there Asking reads
    // the real clock, on which its attention comes later than Calm's.
    let asking_clock = clock(&package, None);
    let hooked = (!archive()).then_some(asking_clock.as_path());
    kept_on(&package, &watched("Asking"), "finish", hooked);
    kept(&package, &watched("Calm"), "finish");
    let mut terminal = outer(&package, "c2 monitor");
    ready_at(&mut terminal, "Calm", RUNNING, "29 120");
    terminal.send("\x07").unwrap();
    listed_with(&terminal, RUNNING, "Asking");
    report_state(&package, "Calm", "idle");
    listed_with(&terminal, ATTENTION, "Calm");
    highlight_on(&mut terminal, "Calm");
    terminal.send(DELETE).unwrap();
    let calm = ("Calm", Some(ATTENTION));
    asks(&terminal, calm, TERMINATE, CANCEL_FOCUSED);
    terminal.send("\x07\t").unwrap();
    asks(&terminal, calm, TERMINATE, TERMINATE_FOCUSED);
    terminal.send("\x02\t").unwrap();
    asks(&terminal, calm, TERMINATE, CANCEL_FOCUSED);
    assert!(!terminal.screen().contains("Exit the monitor"));
    terminal.send(ESCAPE).unwrap();
    not_asking(&terminal);
    listed_with(&terminal, ATTENTION, "Calm");

    // Asking's attention is the newer.
    set_clock(&asking_clock, T0 + 10_000);
    report_state(&package, "Asking", "idle");
    listed_with(&terminal, ATTENTION, "Asking");
    highlight_on(&mut terminal, "Calm");
    terminal.send(DELETE).unwrap();
    asks(&terminal, calm, TERMINATE, CANCEL_FOCUSED);
    terminal.send("\x06").unwrap();
    ready_at(&mut terminal, "Asking", ACKNOWLEDGED, "29 120");
    terminal.send("\x07").unwrap();
    listed_with(&terminal, ATTENTION, "Calm");
    highlight_on(&mut terminal, "Calm");
    terminal.send(DELETE).unwrap();
    asks(&terminal, calm, TERMINATE, CANCEL_FOCUSED);
    terminal.send("\x1dx").unwrap();
    assert_released(&package, &mut terminal, 0);
    let detached =
        serde_json::json!({"lifecycle": "detached", "attachments": 0, "controlled": false});
    listed_as(&package, "Calm", &detached);
    finish_sessions(&package, "finish");
    package.assert_clean();
}

/// How many times fake `id` heard `what`.
fn times_heard(ear: &Ear, id: &str, what: Heard) -> usize {
    heard(ear, what)
        .into_iter()
        .filter(|heard_by| *heard_by == id)
        .count()
}

/// Waits until fake `id` has heard `what` at least `count` times.
fn until_heard(ear: &Ear, id: &str, what: Heard, count: usize) {
    let reached = climon2_test_term::give_up::poll_for(|| {
        (times_heard(ear, id, what) >= count).then_some(())
    });
    assert!(reached.is_some(), "{id} never heard {what:?}");
}

/// Opens the large drawer until it lists `label` with `status`, then opens it
/// again, so that it opens with a highlight.
fn listed_on_reopening(terminal: &mut Terminal, status: &str, label: &str) {
    terminal.send("\x07").unwrap();
    listed_with(terminal, status, label);
    terminal.send(ESCAPE).unwrap();
    drawer_closed(terminal);
    terminal.send("\x07").unwrap();
    listed_with(terminal, status, label);
}

/// Waits until a whole frame's top row starts with `start`.
fn top_row_starts(terminal: &Terminal, start: &str) {
    whole_frame_shows(terminal, start, |screen| {
        screen
            .lines()
            .next()
            .is_some_and(|top| top_says(top, start))
    });
}

/// A fake session's turn: its Open answered without `status-v1` or
/// `focus-v1`, which a turn-taking fake does not advertise, titled `title`,
/// then `after`.
fn titled_turn(title: &str, after: Vec<Act>) -> Vec<Act> {
    let mut acts = vec![
        opened_selecting(false, false),
        initial_metadata(title, None, None),
    ];
    acts.extend(after);
    acts
}

/// DEL-01 (Fault: a repeated Delete deduplicated, other sessions usable)
/// and DEL-02 (Fault: a rejected Kill keeps the row and its error), against
/// a fake daemon holding its Kill's answer. Once confirmed, Held shows
/// Terminating, and Delete on it again opens nothing: the keys after it
/// reach the search. Meanwhile Other, a real session, still takes typed
/// keys. The Kill refused, Held is back to its status, its top row's error
/// slot says why once selected, and Delete may ask again. The fake heard
/// one Kill.
#[test]
fn a_held_kill_is_sent_once_and_a_refused_one_keeps_its_row_with_why() {
    const HELD: &str = "0d5c0000-0000-4000-8000-0000000000e1";
    let package = Package::new();
    without_first_run_toast(&package);
    let home = package.isolation.home();
    let refused = json!({
        "request_id": "$open", "outcome": "rejected", "result": null,
        "error": {"code": "invalid_state", "message": "refused by the fake"},
    });
    let kills = vec![
        Act::Await(home.join("refuse")),
        Act::Send(RESPONSE, refused),
    ];
    // The real session first, as its daemon wants a private sessions
    // directory.
    kept(&package, &watched("Other"), "finish");
    let ear = Ear::default();
    let fake = FakeDaemon::start(
        &package,
        HELD,
        "2020-01-01T00:00:00.000Z",
        Turns::killing(vec![titled_turn("Held", Vec::new())], kills),
        &ear,
    );
    let mut terminal = outer(&package, "c2 monitor");
    ready_at(&mut terminal, "Other", RUNNING, "29 120");
    terminal.send("\x07").unwrap();
    highlight_on(&mut terminal, "Held");
    terminal.send(DELETE).unwrap();
    let held = ("Held", Some("Unavailable"));
    asks(&terminal, held, TERMINATE, CANCEL_FOCUSED);
    terminal.send("\t").unwrap();
    asks(&terminal, held, TERMINATE, TERMINATE_FOCUSED);
    terminal.send("\r").unwrap();
    listed_with(&terminal, "Terminating", "Held");
    until_heard(&ear, HELD, Heard::Kill, 1);
    terminal.send(format!("{DELETE}zz")).unwrap();
    searching(&terminal, "zz");
    assert!(!terminal.screen().contains("Delete session"));
    terminal.send("\x7f\x7f").unwrap();
    listed_with(&terminal, "Terminating", "Held");
    terminal.send(ESCAPE).unwrap();
    drawer_closed(&terminal);
    terminal.send("still").unwrap();
    received_by(&package, "Other", b"still");

    fs::write(home.join("refuse"), b"").unwrap();
    terminal.send("\x07").unwrap();
    listed_with(&terminal, "Unavailable", "Held");
    enter_on(&mut terminal, "Held");
    top_row_starts(&terminal, "Held | Termination refused: refused by the fake");
    terminal.send("\x07").unwrap();
    terminal.send(DELETE).unwrap();
    asks(&terminal, held, TERMINATE, CANCEL_FOCUSED);
    terminal.send(ESCAPE).unwrap();
    not_asking(&terminal);
    terminal.send("\x1dx").unwrap();
    assert_released(&package, &mut terminal, 0);
    assert_eq!(times_heard(&ear, HELD, Heard::Kill), 1);
    drop(fake);
    finish_sessions(&package, "finish");
    package.assert_clean();
}

/// DEL-02 (Fault: a lost Kill answer never replayed, only the passive
/// client learning the outcome, cleanup before dismissal, dismissal
/// against rediscovery, a fallback selection that takes control), against
/// fake daemons. Lost, selected, is confirmed: its fake hangs up its Kill's
/// own connection unanswered, so the row stays Terminating and its top
/// row's error slot says the termination was not confirmed. Its passive
/// client then hears the command's final result: the monitor asks it to
/// stop, and while its Leave is unanswered the row stays. Once answered,
/// the row is removed and the selection falls to Next, which the monitor now
/// shows and so asks to control: it was sent one Acquire (owner decision,
/// 2026-12-22). Lost's daemon, still answering,
/// is probed by two more discovery passes and never listed or served again.
#[test]
fn a_lost_kill_is_never_sent_again_and_removal_waits_for_the_outcome_and_cleanup() {
    const LOST: &str = "0d5c0000-0000-4000-8000-0000000000e2";
    const NEXT: &str = "0d5c0000-0000-4000-8000-0000000000e3";
    let package = Package::new();
    without_first_run_toast(&package);
    let home = package.isolation.home();
    let ended = json!({"command_result": {"kind": "signal", "number": 9, "name": "SIGKILL"}, "status": null});
    let lost_acts = titled_turn(
        "Lost",
        vec![
            Act::Await(home.join("final")),
            Act::Send(COMMAND_FINAL, ended),
            Act::HoldLeave(home.join("leave")),
        ],
    );
    let ear = Ear::default();
    let lost = FakeDaemon::start(
        &package,
        LOST,
        "2020-01-01T00:00:01.000Z",
        Turns::killing(vec![lost_acts], vec![Act::Close]),
        &ear,
    );
    let next = FakeDaemon::start(
        &package,
        NEXT,
        "2020-01-01T00:00:02.000Z",
        Turns::answer(vec![titled_turn("Next", Vec::new())]),
        &ear,
    );
    let mut terminal = outer(&package, "c2 monitor");
    listed_on_reopening(&mut terminal, "Unavailable", "Next");
    enter_on(&mut terminal, "Lost");
    top_row_starts(&terminal, "Lost ");
    terminal.send("\x07").unwrap();
    terminal.send(DELETE).unwrap();
    let asked = ("Lost", Some("Unavailable"));
    asks(&terminal, asked, TERMINATE, CANCEL_FOCUSED);
    terminal.send("\x1b[C").unwrap();
    asks(&terminal, asked, TERMINATE, TERMINATE_FOCUSED);
    terminal.send("\r").unwrap();
    listed_with(&terminal, "Terminating", "Lost");
    terminal.send(ESCAPE).unwrap();
    top_row_starts(&terminal, "Lost | Termination not confirmed: ");

    fs::write(home.join("final"), b"").unwrap();
    until_heard(&ear, LOST, Heard::Request(LEAVE), 1);
    terminal.send("\x07").unwrap();
    listed_with(&terminal, "Terminating", "Lost");
    fs::write(home.join("leave"), b"").unwrap();
    whole_frame_shows(&terminal, "Lost removed", |screen| {
        !screen.contains("Lost") && listed_row(screen, "Unavailable Next")
    });
    terminal.send(ESCAPE).unwrap();
    // Nothing but the top row: a toast about Lost, if one shows, has come
    // and gone.
    whole_frame_shows(&terminal, "control of Next asked for", |screen| {
        let mut lines = screen.lines();
        let top = lines.next().unwrap_or_default();
        let asked = top.starts_with("Next ") && top.contains("Acquiring");
        asked && lines.all(|line| line.trim().is_empty())
    });
    let probed = times_heard(&ear, LOST, Heard::Connected);
    until_heard(&ear, LOST, Heard::Connected, probed + 2);
    terminal.send("\x07").unwrap();
    listed_with(&terminal, "Unavailable", "Next");
    assert!(!terminal.screen().contains("Lost"));
    terminal.send("\x1dx").unwrap();
    assert_released(&package, &mut terminal, 0);
    assert_eq!(times_heard(&ear, LOST, Heard::Kill), 1);
    assert_eq!(times_heard(&ear, LOST, Heard::Served), 1);
    assert_eq!(requests_by_turn(&ear, NEXT), [vec![ACQUIRE, LEAVE]]);
    drop((lost, next));
    package.assert_clean();
}

/// DEL-01 (Monitor and Fault: the session finishing while asked switches
/// the offer to Remove for the same session, through a reorder) and DEL-02
/// (Fault: an already-final session's local cleanup before dismissal),
/// against fake daemons. Asked on Ending with Terminate and remove
/// focused, Ending's command ends: the dialog offers Remove for Ending,
/// now Succeeded and listed first, its focus kept. Confirmed, no Kill is
/// sent; Ending shows Removing while its Leave is unanswered, and is
/// removed once it is answered. Stay is left alone.
#[test]
fn a_session_ending_while_asked_is_only_removed_after_its_cleanup() {
    const ENDING: &str = "0d5c0000-0000-4000-8000-0000000000e4";
    const STAY: &str = "0d5c0000-0000-4000-8000-0000000000e5";
    let package = Package::new();
    without_first_run_toast(&package);
    let home = package.isolation.home();
    let ending_acts = titled_turn(
        "Ending",
        vec![
            Act::Await(home.join("end")),
            Act::Send(
                COMMAND_FINAL,
                json!({"command_result": exited(0), "status": null}),
            ),
            Act::HoldLeave(home.join("leave")),
        ],
    );
    let ear = Ear::default();
    let ending = FakeDaemon::start(
        &package,
        ENDING,
        "2020-01-01T00:00:01.000Z",
        Turns::answer(vec![ending_acts]),
        &ear,
    );
    let stay = FakeDaemon::start(
        &package,
        STAY,
        "2020-01-01T00:00:02.000Z",
        Turns::answer(vec![titled_turn("Stay", Vec::new())]),
        &ear,
    );
    let mut terminal = outer(&package, "c2 monitor");
    listed_on_reopening(&mut terminal, "Unavailable", "Stay");
    highlight_on(&mut terminal, "Ending");
    terminal.send(DELETE).unwrap();
    let asked = ("Ending", Some("Unavailable"));
    asks(&terminal, asked, TERMINATE, CANCEL_FOCUSED);
    terminal.send("\t").unwrap();
    asks(&terminal, asked, TERMINATE, TERMINATE_FOCUSED);
    fs::write(home.join("end"), b"").unwrap();
    asks(
        &terminal,
        ("Ending", Some("Succeeded")),
        REMOVE,
        REMOVE_FOCUSED,
    );
    whole_frame_shows(&terminal, "Ending first", |screen| {
        let rows = drawer_rows(screen);
        rows.first()
            .is_some_and(|row| row.starts_with("Succeeded Ending"))
    });
    terminal.send("\r").unwrap();
    listed_with(&terminal, "Removing", "Ending");
    until_heard(&ear, ENDING, Heard::Request(LEAVE), 1);
    listed_with(&terminal, "Removing", "Ending");
    fs::write(home.join("leave"), b"").unwrap();
    whole_frame_shows(&terminal, "Ending removed", |screen| {
        !screen.contains("Ending") && listed_row(screen, "Unavailable Stay")
    });
    terminal.send("\x1dx").unwrap();
    assert_released(&package, &mut terminal, 0);
    assert_eq!(times_heard(&ear, ENDING, Heard::Kill), 0);
    assert_eq!(requests_by_turn(&ear, STAY), [vec![LEAVE]]);
    drop((ending, stay));
    package.assert_clean();
}

/// DEL-01 (Fault: the dialog keeps its session's identity): a Delete
/// dialog on a session whose client never connected closes, retargeting
/// nothing, once discovery proves that session gone and drops its row;
/// keys typed then reach the large drawer's search. EXT-02 (Monitor, Fault;
/// #118): the dropped row's client is still waiting for its Open when
/// prefix+x asks it to leave, and the held daemon never answers, so its
/// cleanup is unconfirmed at the shutdown deadline and the monitor
/// fail-stops with the climon2 error code, naming that session. With test
/// hooks the deadline runs on a clock the test moves (#1935): it stands
/// still until only the held client is waited for, and again a millisecond
/// past the deadline, inside the grace the client supervisor has to report
/// in, so the diagnostic is the supervisor's however slow the machine is.
#[test]
fn a_dialog_whose_row_is_dropped_closes_without_retargeting() {
    const HELD: &str = "0d5c0000-0000-4000-8000-0000000000e6";
    const STAY: &str = "0d5c0000-0000-4000-8000-0000000000e7";
    let package = Package::new();
    without_first_run_toast(&package);
    // The held client's start outlasts the test and its shutdown. In a
    // release archive, whose clock is real, the shutdown deadline leaves a
    // loaded host time to finish everything else.
    limits_config(
        &package,
        serde_json::json!({"deadlines": {"start_ms": 120_000, "shutdown_ms": 10_000}}),
    );
    let ear = Ear::default();
    let held = FakeDaemon::start(
        &package,
        HELD,
        "2020-01-01T00:00:01.000Z",
        Answer::Held(HELD),
        &ear,
    );
    let stay = FakeDaemon::start(
        &package,
        STAY,
        "2020-01-01T00:00:02.000Z",
        Turns::answer(vec![titled_turn("Stay", Vec::new())]),
        &ear,
    );
    let file = package.isolation.home().join("shutdown-clock");
    let clock = (!archive()).then(|| StillClock::stopped(file.clone()));
    let hook = format!("CLIMON2_MONITOR_SHUTDOWN_CLOCK={}", quote(&file));
    let mut terminal = outer(&package, &format!("{hook} c2 monitor"));
    listed_on_reopening(&mut terminal, "Unavailable", "Stay");
    let label = format!("fake {HELD}");
    highlight_on(&mut terminal, &label);
    terminal.send(DELETE).unwrap();
    asks(
        &terminal,
        (&label, Some("Starting")),
        TERMINATE,
        CANCEL_FOCUSED,
    );
    // Its metadata now names a socket nobody serves: its daemon is gone.
    fake_metadata(
        &package,
        HELD,
        "2020-01-01T00:00:01.000Z",
        &package.isolation.home().join("gone.sock"),
    );
    whole_frame_shows(&terminal, "the dialog closed with its row", |screen| {
        !screen.contains(HELD) && !screen.contains("Delete session")
    });
    terminal.send("st").unwrap();
    searching(&terminal, "st");
    listed_with(&terminal, "Unavailable", "Stay");
    terminal.send("\x1dx").unwrap();
    if let Some(clock) = clock {
        terminal
            .wait_for_text("Exiting: waiting for 1 session")
            .unwrap();
        clock.set(10_001);
    }
    assert_diagnosed_after_release(
        &mut terminal,
        &format!(
            "climon2: error: monitor shutdown unconfirmed: session {HELD}: no terminal \
             evidence, handles not released, run not returned, not destroyed, thread not \
             joined (logs: "
        ),
    );
    assert_released(&package, &mut terminal, 125);
    assert_eq!(times_heard(&ear, HELD, Heard::Kill), 0);
    drop((held, stay));
    package.assert_clean();
}

/// A fake daemon whose client opens, titled `title`, then `after`.
fn opening(title: &str, after: Vec<Act>) -> Answer {
    let mut acts = vec![
        opened_selecting(false, false),
        initial_metadata(title, None, None),
    ];
    acts.extend(after);
    Turns::answer(vec![acts])
}

/// The general log's evidence record for session `id` (#118).
fn evidence(package: &Package, id: &str) -> String {
    let log = monitor_log(package);
    let prefix = format!("client shutdown evidence session={id} ");
    let line = log.lines().find(|line| line.contains(&prefix));
    let line = line.unwrap_or_else(|| panic!("no evidence for {id} in {log}"));
    line[line.find(&prefix).unwrap() + prefix.len()..].to_owned()
}

/// EXT-01 (Monitor; #118), EXT-03 (Monitor: orderly exit) and EXT-04
/// (Monitor: no inherited status): prefix+x leaves a passive client (a
/// fake daemon's) and a controlling one (a real session the initial
/// selection acquired) on one shutdown path. Each kind of evidence is
/// recorded on its own for each: the daemon's acceptance of the Leave,
/// closure, the client outcome, worker cleanup, handle release, destroy
/// and the owner thread's join. The fake daemon heard nothing but the
/// Leave after Open; the controlled session's Leave detached its
/// attachment. The exit is 0, with the host restored and cleared and
/// nothing printed, though the session's command never exits 0.
#[test]
fn exit_leaves_every_client_and_records_each_kind_of_evidence_alone() {
    const PASSIVE: &str = "0d5c0000-0000-4000-8000-0000000000e1";
    let package = Package::new();
    without_first_run_toast(&package);
    let attached = kept(&package, &recorder("Keys"), "finish");
    let ear = Ear::default();
    let fake = FakeDaemon::start(
        &package,
        PASSIVE,
        "2099-01-01T00:00:00.000Z",
        opening("Passive", Vec::new()),
        &ear,
    );
    let mut terminal = outer(&package, "c2 monitor");
    record(&mut terminal, "Keys", COLS);
    until_served(&ear, 1);
    terminal.send("\x1dx").unwrap();
    terminal.wait_for_text("OUTER-DONE=0").unwrap();
    assert!(!written(&mut terminal).contains("climon2: error"));
    assert_released(&package, &mut terminal, 0);
    assert_eq!(requests_by_turn(&ear, PASSIVE), [[LEAVE]]);
    let confirmed = |detached: bool| {
        format!(
            "leave=Some(Confirmed) detached=Some({detached}) closed=Some(true) \
             failed=Some(false) ended_by_relay=Some(false) workers=Some(true) released=true \
             destroyed=Some(true) joined=true"
        )
    };
    assert_eq!(evidence(&package, PASSIVE), confirmed(false));
    assert_eq!(evidence(&package, &attached), confirmed(true));
    assert!(monitor_log(&package).contains("monitor stopped status=0"));
    drop(fake);
    finish_sessions(&package, "finish");
    package.assert_clean();
}

/// EXT-04 (Monitor, Fault; #2143): the daemon drops a client, and the
/// monitor is told to quit before the client has read that. The hooked
/// library's `hold-receive:` fault keeps the client on the record before
/// the end of its stream until the monitor's shutdown waits for it, so no
/// timing decides the order. No Leave was sent and the daemon has ended the
/// connection, so nothing is left to confirm: the exit is 0 and prints
/// nothing, and the log still says that the client failed and that its
/// Leave was not required, never that it was confirmed. Release archives
/// have no test hooks, so this runs only on the workspace's hooked build.
#[test]
fn a_client_dropped_before_the_monitor_quits_does_not_fail_the_exit() {
    const DROPPED: &str = "0d5c0000-0000-4000-8000-0000000000e4";
    if archive() {
        return;
    }
    let package = Package::new();
    without_first_run_toast(&package);
    let home = package.isolation.home();
    let (hold, drops) = (home.join("hold"), home.join("drops"));
    let ear = Ear::default();
    let acts = vec![
        Act::Await(drops.clone()),
        Act::Send(TITLE_CHANGED, json!({"title": "Dropping"})),
        Act::Close,
    ];
    let fake = FakeDaemon::start(
        &package,
        DROPPED,
        "2099-01-01T00:00:00.000Z",
        opening("Dropped", acts),
        &ear,
    );
    let fault = format!("CLIMON2_LIBRARY_FAULT=hold-receive:{}", quote(&hold));
    let mut terminal = outer(&package, &format!("{fault} c2 monitor"));
    terminal.send("\x07").unwrap();
    shows_row(&mut terminal, "Dropped");
    fs::write(&hold, b"").unwrap();
    fs::write(&drops, b"").unwrap();
    give_up::wait_for("the daemon to hang up", || {
        (!heard(&ear, Heard::HungUp).is_empty()).then_some(())
    });
    give_up::wait_for("the client held before it reads the close", || {
        let logs = library_logs(&package, DROPPED);
        let held = |log: &PathBuf| {
            fs::read_to_string(log).is_ok_and(|log| log.contains("test hook: receive held"))
        };
        logs.iter().any(held).then_some(())
    });
    terminal.send("\x1dx").unwrap();
    terminal
        .wait_for_text("Exiting: waiting for 1 session")
        .unwrap();
    fs::remove_file(&hold).unwrap();
    terminal.wait_for_bytes(DONE).unwrap();
    let said = written(&mut terminal);
    assert!(!said.contains("climon2: error"), "{said}");
    assert_released(&package, &mut terminal, 0);
    assert_eq!(requests_by_turn(&ear, DROPPED), [Vec::<u8>::new()]);
    assert_eq!(
        evidence(&package, DROPPED),
        "leave=Some(NotRequired) detached=Some(false) closed=Some(true) failed=Some(true) \
         ended_by_relay=Some(false) workers=Some(true) released=true destroyed=Some(true) \
         joined=true"
    );
    drop(fake);
    package.assert_clean();
}

/// What the monitor logs once it found its shutdown deadline not yet passed
/// `at` milliseconds into a shutdown on a clock standing still.
fn shutdown_kept(at: u64) -> String {
    format!("test hook: shutdown kept at {at} ms on a clock standing still")
}

/// EXT-02 (Monitor, Fault; #118) and LIB-06 (Monitor, Fault: a stall
/// beyond the cleanup budget): a daemon that never answers the Leave, with
/// `deadlines.leave_ms` far beyond a four-second `deadlines.shutdown_ms`,
/// stalls its client's shutdown. The monitor shows `Exiting: waiting for 1
/// session`, reads and discards repeated prefix+x and catchable signals
/// (none restarts the deadline, changes the status or reaches the shell),
/// does not give up before the deadline, then restores and clears the
/// host and fail-stops with the climon2 error code and one diagnostic
/// naming the session and exactly what is unconfirmed: no join, release or
/// destroy is claimed. With test hooks the deadline runs on a clock the
/// test moves (#1224): exits repeated a millisecond before the deadline are
/// read while the clock stands still, and it ends a millisecond past the
/// deadline. A release archive has no such clock: there the exit is not
/// repeated, and the scenario only waits for the fail-stop; not giving up
/// early belongs to the release-timing suite (#1820).
#[test]
fn a_stalled_leave_fail_stops_at_the_deadline_however_often_exit_is_repeated() {
    const HELD: &str = "0d5c0000-0000-4000-8000-0000000000e2";
    let package = Package::new();
    without_first_run_toast(&package);
    limits_config(
        &package,
        json!({"deadlines": {
            "leave_ms": 600_000, "shutdown_ms": 4000, "final_host_ms": 60_000,
        }}),
    );
    let ear = Ear::default();
    let fake = FakeDaemon::start(
        &package,
        HELD,
        "2099-01-01T00:00:00.000Z",
        opening("Held", vec![Act::Unanswered]),
        &ear,
    );
    let file = package.isolation.home().join("shutdown-clock");
    let clock = (!archive()).then(|| StillClock::stopped(file.clone()));
    let hook = format!("CLIMON2_MONITOR_SHUTDOWN_CLOCK={}", quote(&file));
    let mut terminal = outer(&package, &format!("{hook} c2 monitor"));
    until_served(&ear, 1);
    climon2_test_term::release_timing::mark("stalled leave exit asked");
    terminal.send("\x1dx").unwrap();
    if let Some(clock) = clock {
        repeated_to_the_deadline(&package, &mut terminal, &clock);
    } else {
        // The release-timing suite holds that the fail-stop came no sooner
        // than 4 s between these marks (#1820).
        terminal.wait_for_bytes(DONE).unwrap();
        climon2_test_term::release_timing::mark("stalled leave exited");
    }
    assert_diagnosed_after_release(
        &mut terminal,
        &format!(
            "climon2: error: monitor shutdown unconfirmed: session {HELD}: no terminal \
             evidence, handles not released, run not returned, not destroyed, thread not \
             joined (logs: "
        ),
    );
    assert_released(&package, &mut terminal, 125);
    assert_eq!(requests_by_turn(&ear, HELD), [[LEAVE]]);
    assert_eq!(
        evidence(&package, HELD),
        "leave=None detached=None closed=None failed=None ended_by_relay=None workers=None \
         released=false destroyed=None joined=false"
    );
    drop(fake);
    package.assert_clean();
}

/// Repeats the exit of a monitor whose four-second shutdown runs on
/// `clock` twice, a millisecond before its deadline, then moves the clock a
/// millisecond past the deadline and waits for its end.
fn repeated_to_the_deadline(package: &Package, terminal: &mut Terminal, clock: &StillClock) {
    terminal
        .wait_for_text("Exiting: waiting for 1 session")
        .unwrap();
    let monitor = monitor_process(package).0;
    let repeat = |terminal: &mut Terminal| {
        for signal in [Signal::SIGTERM, Signal::SIGINT, Signal::SIGHUP] {
            kill(Pid::from_raw(monitor), signal).unwrap();
        }
        read_alone(terminal, monitor, b"\x1dx");
    };
    clock.set(3999);
    let kept = |at| monitor_log(package).contains(&shutdown_kept(at));
    let ended = |terminal: &Terminal| contains(&terminal.received(), DONE);
    give_up::wait_for("the deadline checked before it", || {
        assert!(!ended(terminal), "the monitor gave up before its deadline");
        kept(3999).then_some(())
    });
    // The second read comes after the exit screen's own look at the clock.
    repeat(terminal);
    repeat(terminal);
    clock.set(4001);
    give_up::wait_for("the fail-stop at the deadline", || {
        assert!(!kept(4001), "a repeated exit restarted the deadline");
        ended(terminal).then_some(())
    });
}

/// EXT-02 and LIB-06 (Monitor, Fault; #118; hooked library only): a
/// client whose worker cleanup outlives `deadlines.cleanup_ms`
/// (`stall-cleanup`) leaves with its Leave confirmed, but its run reports
/// cleanup incomplete and destroy stays busy: the monitor never claims the
/// worker joined or kills it, and fail-stops, restoring and clearing the
/// host first, with the climon2 error code and one diagnostic naming the
/// session, the worker cleanup and the destroy.
#[test]
fn unconfirmed_worker_cleanup_fail_stops_without_claiming_it() {
    const STUCK: &str = "0d5c0000-0000-4000-8000-0000000000e3";
    if archive() {
        return;
    }
    let package = Package::new();
    without_first_run_toast(&package);
    limits_config(&package, json!({"deadlines": {"cleanup_ms": 200}}));
    let ear = Ear::default();
    let fake = FakeDaemon::start(
        &package,
        STUCK,
        "2099-01-01T00:00:00.000Z",
        opening("Stuck", Vec::new()),
        &ear,
    );
    let mut terminal = outer(&package, "CLIMON2_LIBRARY_FAULT=stall-cleanup c2 monitor");
    until_served(&ear, 1);
    terminal.send("\x1dx").unwrap();
    assert_diagnosed_after_release(
        &mut terminal,
        &format!(
            "climon2: error: monitor shutdown unconfirmed: session {STUCK}: worker cleanup \
             unconfirmed: worker cleanup incomplete, not destroyed: busy: run, workers, \
             handles or deliveries are still outstanding (logs: "
        ),
    );
    assert_released(&package, &mut terminal, 125);
    assert_eq!(requests_by_turn(&ear, STUCK), [[LEAVE]]);
    assert_eq!(
        evidence(&package, STUCK),
        "leave=Some(Confirmed) detached=Some(false) closed=Some(true) failed=Some(false) \
         ended_by_relay=Some(false) workers=Some(false) released=true destroyed=Some(false) \
         joined=true"
    );
    drop(fake);
    package.assert_clean();
}

/// EXT-02 (Monitor, Fault; #118; hooked monitor only): a discovery pass
/// that never ends (`CLIMON2_MONITOR_FAULT=discovery`) is never joined or
/// claimed: at the half-second shutdown deadline the monitor restores and
/// clears the host and fail-stops with the climon2 error code and one
/// diagnostic naming the unfinished pass. The deadline runs on a clock the
/// test moves (#1935): a millisecond past the tick the pass is waited for,
/// inside the grace the client supervisor has to report in, so the pass
/// alone is named however slow the machine is.
#[test]
fn debug_hook_stalled_discovery_fail_stops_at_the_deadline() {
    if archive() {
        return;
    }
    let package = Package::new();
    without_first_run_toast(&package);
    limits_config(&package, json!({"deadlines": {"shutdown_ms": 500}}));
    let clock = StillClock::stopped(package.isolation.home().join("shutdown-clock"));
    let hooks = format!(
        "CLIMON2_MONITOR_FAULT=discovery CLIMON2_MONITOR_SHUTDOWN_CLOCK={}",
        quote(clock.file())
    );
    let mut terminal = outer(&package, &format!("{hooks} c2 monitor"));
    terminal.wait_for_text("Connecting to 0 sessions").unwrap();
    terminal.send("\x1dx").unwrap();
    terminal
        .wait_for_text("Exiting: waiting for 0 sessions")
        .unwrap();
    clock.set(521);
    assert_diagnosed_after_release(
        &mut terminal,
        "climon2: error: monitor shutdown unconfirmed: discovery pass unfinished (logs: ",
    );
    assert_released(&package, &mut terminal, 125);
    package.assert_clean();
}

/// EXT-03 (Fault; #118; hooked monitor only): host restoration that never
/// finishes (`CLIMON2_MONITOR_FAULT=release`) ends the whole process with
/// the climon2 error code once `deadlines.final_host_ms` has passed,
/// never described as a restored host: the general log says the final host
/// restoration was unfinished, and nothing claims the monitor stopped.
/// The allowance runs on the interface's clock, which stands still: a
/// millisecond short of it the process still runs, and once the clock
/// reaches it the process ends.
#[test]
fn debug_hook_unfinished_host_restoration_fails_after_the_final_host_allowance() {
    if archive() {
        return;
    }
    let package = Package::new();
    without_first_run_toast(&package);
    limits_config(&package, json!({"deadlines": {"final_host_ms": 300}}));
    let file = package.isolation.home().join("interface-clock");
    let clock = StillClock::stopped(file.clone());
    let hook = format!("CLIMON2_MONITOR_INTERFACE_CLOCK={}", quote(&file));
    let mut terminal = outer(
        &package,
        &format!("{hook} CLIMON2_MONITOR_FAULT=release c2 monitor"),
    );
    // Frames come only as the clock moves: the first may be painted
    // before discovery ends, so the clock moves a tenth of a second at a
    // time until the empty roster shows.
    let mut from = 0;
    moving(Some(&clock), &mut from, &terminal, |screen| {
        screen.contains(EMPTY)
    });
    terminal.wait_for_text(EMPTY).unwrap();
    terminal.send("\x1dx").unwrap();
    let kept = |at: u64| format!("test hook: final host kept at {at} ms on a clock standing still");
    give_up::wait_for("the final host phase", || {
        monitor_log(&package).contains(&kept(from)).then_some(())
    });
    clock.set(from + 299);
    give_up::wait_for("the final host phase at 299 ms", || {
        monitor_log(&package)
            .contains(&kept(from + 299))
            .then_some(())
    });
    assert!(
        !contains(&terminal.received(), b"OUTER-DONE="),
        "ended early"
    );
    clock.set(from + 300);
    terminal.wait_for_bytes(b"OUTER-DONE=125").unwrap();
    assert!(terminal.modes().alternate_screen, "never restored");
    let home = package.isolation.home();
    assert_ne!(
        fs::read(home.join("after")).unwrap(),
        fs::read(home.join("before")).unwrap(),
        "termios never restored"
    );
    end_unrestored(&mut terminal);
    let log = monitor_log(&package);
    assert!(
        log.contains("final host restoration unfinished within_ms=300"),
        "{log}"
    );
    assert!(!log.contains("monitor stopped"), "{log}");
    package.assert_clean();
}

/// Ends the outer shell after a monitor that left the host unrestored,
/// possibly with the terminal's shared open-file description still
/// non-blocking (`O_NONBLOCK`). The shell's `read` then either waits for the
/// typed line, or has already failed with `EAGAIN` (macOS's bash 3.2) and
/// the shell has printed an empty `TYPED=` and exited. On macOS the exited
/// session leader revokes the terminal, so typing then fails with `EIO`
/// (#419); nothing else may fail it.
fn end_unrestored(terminal: &mut Terminal) {
    if let Err(sent) = terminal.send("plain words\n") {
        let revoked = cfg!(target_os = "macos")
            && sent
                .to_string()
                .contains(&format!("(os error {})", libc::EIO));
        assert!(revoked, "typing the line failed: {sent}");
        if let Err(waited) = terminal.wait_for_text("TYPED=") {
            panic!("typing the line failed: {sent}\nand the shell never ended its read: {waited}");
        }
    }
    assert_eq!(terminal.wait_exit().unwrap(), 0);
}

/// LIB-06 (Monitor, Fault; #118; hooked library only): a native crash in
/// the client library (`abort:receive`, as the client handles its
/// daemon's first frame), run in this disposable monitor process, ends the
/// whole monitor: the shell reports the abort (128 + SIGABRT), and nothing
/// promises the host was restored.
#[test]
fn a_native_abort_in_a_client_library_ends_the_whole_monitor() {
    const CRASH: &str = "0d5c0000-0000-4000-8000-0000000000e4";
    if archive() {
        return;
    }
    let package = Package::new();
    without_first_run_toast(&package);
    let ear = Ear::default();
    let fake = FakeDaemon::start(
        &package,
        CRASH,
        "2099-01-01T00:00:00.000Z",
        opening("Crash", Vec::new()),
        &ear,
    );
    let mut terminal = outer(
        &package,
        "ulimit -c 0; CLIMON2_LIBRARY_FAULT=abort:receive c2 monitor",
    );
    terminal.wait_for_bytes(b"OUTER-DONE=134").unwrap();
    assert!(!monitor_log(&package).contains("monitor stopped"));
    end_unrestored(&mut terminal);
    drop(fake);
    package.assert_clean();
}
