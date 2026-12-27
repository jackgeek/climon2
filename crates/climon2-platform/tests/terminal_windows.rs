//! #321: the client's console on Windows (docs/for-humans/windows/lifecycle.md,
//! "Client console"), at the terminal seam. Each test hosts this test binary
//! as a console program in a pseudoconsole of the pinned ConPTY, under one of
//! the harness's host models, Windows Terminal or VS Code, and the program
//! plays one role: it uses the seam as the client does and reports what its
//! console did to a file. No test waits on a timer: each waits for an effect
//! with `give_up::wait_for`.
#![cfg(windows)]
use climon2_core::session::Input;
use climon2_platform::{
    terminal::{self, Bridged, LineInput, Prompt, RawModeGuard, Signals, Utf8Output},
    waiting,
};
use climon2_test_term::{
    HostModel, HostSettings, Key, Modifiers, Options, Terminal,
    give_up::{until, wait_for},
};
use portable_pty::CommandBuilder;
use std::{
    env, fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::Duration,
};
use windows_sys::Win32::System::Console::{
    CTRL_BREAK_EVENT, CTRL_C_EVENT, GenerateConsoleCtrlEvent, GetConsoleCP, GetConsoleMode,
    GetConsoleOutputCP, GetStdHandle, INPUT_RECORD, KEY_EVENT, PeekConsoleInputW, STD_INPUT_HANDLE,
    STD_OUTPUT_HANDLE, SetConsoleCP, SetConsoleMode, SetConsoleOutputCP,
};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, TerminateProcess};

const TIMEOUT: Duration = Duration::from_secs(300);
const ROLE: &str = "CLIMON2_CONSOLE_ROLE";
const REPORT: &str = "CLIMON2_CONSOLE_REPORT";
/// A code page that is not UTF-8, so restoring it shows.
const OEM_US: u32 = 437;

/// The role this binary plays when a test hosts it; as an ordinary test it
/// does nothing.
#[test]
fn climon2_console_role() {
    let Some(role) = env::var_os(ROLE) else {
        return;
    };
    let report = PathBuf::from(env::var_os(REPORT).expect("a report path"));
    let status = match role.to_str().expect("a role") {
        "raw" => raw(&report),
        "panic" => panicked(&report),
        "keys" => keys(&report),
        "resize" => resize(&report),
        "output" => output(&report),
        "ttys" => ttys(&report),
        "tty" => tty(),
        "signals" => signals(&report),
        "close" => close(&report),
        "shell" => shell(&report),
        "prompt" => prompt(&report),
        "answer" => answer(&report),
        "interrupt" => interrupt(&report),
        "stall" => stall(&report),
        "discard" => discard(&report),
        "line" => line(&report),
        "utf8" => utf8(&report),
        other => panic!("unknown role {other}"),
    };
    std::process::exit(status);
}

/// This binary hosted in a pseudoconsole of 30 rows and 100 columns,
/// playing `role`, and the file it reports to.
fn hosted(role: &str) -> (Terminal, Report) {
    hosted_by(role, HostModel::WindowsTerminal)
}

/// [`hosted`], under the host model `model`.
fn hosted_by(role: &str, model: HostModel) -> (Terminal, Report) {
    let report = Report::new();
    let mut command = CommandBuilder::new(env::current_exe().unwrap());
    command.args(climon2_test_term::fixture_args("climon2_console_role"));
    command.env(ROLE, role);
    command.env(REPORT, report.path());
    let settings = HostSettings {
        model,
        ..HostSettings::default()
    };
    let terminal = Terminal::spawn_hosted(command, 30, 100, Options::default(), settings);
    (terminal.unwrap(), report)
}

struct Report(tempfile::TempDir);

impl Report {
    fn new() -> Self {
        Self(tempfile::tempdir().unwrap())
    }

    fn path(&self) -> PathBuf {
        self.0.path().join("report")
    }

    /// The report, once the program has written it.
    fn read(&self, terminal: &Terminal) -> String {
        until(|gave_up| {
            let report = fs::read_to_string(self.path()).ok();
            assert!(!gave_up || report.is_some(), "{}", self.missing(terminal));
            report
        })
    }

    /// What a test whose program never reports fails with: each read the
    /// program noted (`note_reads`), and its screen, which shows its panic
    /// if it had one.
    fn missing(&self, terminal: &Terminal) -> String {
        let reads = fs::read_to_string(self.path().with_extension("reads"));
        format!(
            "gave up waiting for the program's report\nITS READS: {}\nITS SCREEN:\n{}",
            reads.as_deref().unwrap_or("none noted"),
            terminal.screen()
        )
    }

    /// Whether the program has said it is ready, in a file beside the report.
    fn wait_ready(&self, _terminal: &Terminal) {
        self.wait_beside("ready");
    }

    /// Waits until a file named `extension` beside the report exists.
    fn wait_beside(&self, extension: &str) {
        let marker = self.path().with_extension(extension);
        wait_for(extension, || marker.exists().then_some(()));
    }

    /// Makes a file named `extension` beside the report, for the program.
    fn mark(&self, extension: &str) {
        fs::write(self.path().with_extension(extension), b"").unwrap();
    }
}

/// Waits until the test has made a file named `extension` beside `report`.
fn wait_beside(report: &Path, extension: &str) {
    let marker = report.with_extension(extension);
    wait_for(extension, || marker.exists().then_some(()));
}

fn write_report(report: &Path, text: &str) {
    let written = report.with_extension("written");
    fs::write(&written, text).unwrap();
    fs::rename(written, report).unwrap();
}

/// Notes every read so far beside `report`, for a test whose report never
/// comes.
fn note_reads(report: &Path, reads: &[Vec<u8>]) {
    let shown: Vec<_> = reads
        .iter()
        .map(|read| format!("\"{}\"", read.escape_ascii()))
        .collect();
    fs::write(report.with_extension("reads"), shown.join(" ")).unwrap();
}

fn say_ready(report: &Path) {
    fs::write(report.with_extension("ready"), b"").unwrap();
}

/// The console's input mode, output mode and both code pages.
fn console_state() -> [u32; 4] {
    let (mut input, mut output) = (0, 0);
    // SAFETY: the standard handles; each call writes one u32.
    unsafe {
        GetConsoleMode(GetStdHandle(STD_INPUT_HANDLE), &mut input);
        GetConsoleMode(GetStdHandle(STD_OUTPUT_HANDLE), &mut output);
        [input, output, GetConsoleCP(), GetConsoleOutputCP()]
    }
}

/// Starts from code pages that are not UTF-8.
fn oem_code_pages() {
    // SAFETY: code pages only.
    unsafe {
        SetConsoleCP(OEM_US);
        SetConsoleOutputCP(OEM_US);
    }
}

fn raw(report: &Path) -> i32 {
    oem_code_pages();
    let before = console_state();
    let input = terminal::input().unwrap();
    let guard = RawModeGuard::new(&input).unwrap();
    let during = console_state();
    let second = RawModeGuard::new(&input)
        .err()
        .map(|error| error.to_string());
    drop(guard);
    let after = console_state();
    write_report(
        report,
        &format!("{before:?}|{during:?}|{second:?}|{after:?}"),
    );
    0
}

fn panicked(report: &Path) -> i32 {
    oem_code_pages();
    let before = console_state();
    let input = terminal::input().unwrap();
    let caught = std::panic::catch_unwind(|| {
        let _guard = RawModeGuard::new(&input).unwrap();
        // The guard is never dropped: only the panic hook restores.
        std::mem::forget(_guard);
        panic!("raw-mode panic");
    });
    let after = console_state();
    write_report(report, &format!("{}|{before:?}|{after:?}", caught.is_err()));
    0
}

/// Raw input through the bridged console, until a `.` arrives.
fn keys(report: &Path) -> i32 {
    let input = terminal::input().unwrap();
    let _raw = RawModeGuard::new(&input).unwrap();
    let mut console = Bridged::new(input).unwrap();
    say_ready(report);
    // Input waits in several chunks before the first read, so each must be
    // signalled: nothing is read until the test has typed it all.
    wait_beside(report, "typed");
    let mut reads: Vec<Vec<u8>> = Vec::new();
    while !reads.concat().ends_with(b".") {
        let read = read_ready(&mut console);
        assert_ne!(read, [0u8; 0], "the console hung up");
        reads.push(read);
        note_reads(report, &reads);
    }
    write_report(report, &format!("{:?}", reads.concat()));
    0
}

/// One read, once the input's wait slot is ready; nothing means a hang-up.
/// Input that waits unsignalled fails.
fn read_ready(console: &mut Bridged) -> Vec<u8> {
    loop {
        let ready = waiting::wait(&mut [console.watch_input()], TIMEOUT).unwrap();
        assert_eq!(ready, 1, "input was never signalled");
        let mut bytes = [0u8; 64];
        match console.read(&mut bytes) {
            Ok(count) => return bytes[..count].to_vec(),
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {}
            Err(error) => panic!("{error}"),
        }
    }
}

/// The starting size, then the size after the first resize.
fn resize(report: &Path) -> i32 {
    let input = terminal::input().unwrap();
    let initial = terminal::size(&input).unwrap();
    let signals = Signals::client().unwrap();
    let _raw = RawModeGuard::new(&input).unwrap();
    let console = Bridged::new(input).unwrap();
    assert!(!signals.take_resize());
    say_ready(report);
    wait_for("a resize", || signals.take_resize().then_some(()));
    let resized = console.size().unwrap();
    write_report(report, &format!("{initial:?}|{resized:?}"));
    0
}

/// Much output, ending with a character split between two writes, then the
/// end of the bridge and of the program at once.
fn output(report: &Path) -> i32 {
    let input = terminal::input().unwrap();
    let _raw = RawModeGuard::new(&input).unwrap();
    let mut console = Bridged::new(input).unwrap();
    let mut text = Vec::new();
    for line in 0..4000 {
        text.extend(format!("line {line:04} {}\r\n", "x".repeat(60)).as_bytes());
    }
    write_all(&mut console, &text);
    write_all(&mut console, b"END-\xc3");
    write_all(&mut console, b"\xa9!\r\n");
    write_report(report, "written");
    drop(console);
    // Ends at once, as the CLI ends itself: no output thread outlives this.
    // SAFETY: this process's own pseudo-handle.
    unsafe { TerminateProcess(GetCurrentProcess(), 0) };
    0
}

/// Writes all of `bytes`, each time once the output's wait slot is ready.
/// Room that is never signalled fails.
fn write_all(console: &mut Bridged, mut bytes: &[u8]) {
    while !bytes.is_empty() {
        let ready = waiting::wait(&mut [console.watch_output()], TIMEOUT).unwrap();
        assert_eq!(ready, 1, "room was never signalled");
        match console.write(bytes) {
            Ok(count) => bytes = &bytes[count..],
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {}
            Err(error) => panic!("{error}"),
        }
    }
}

/// Whether a terminal is required and found with stdout redirected, with
/// stdin redirected and with neither, each in a child of its own.
fn ttys(report: &Path) -> i32 {
    let child = |stdin: Stdio, stdout: Stdio| {
        let status = Command::new(env::current_exe().unwrap())
            .args(climon2_test_term::fixture_args("climon2_console_role"))
            .env(ROLE, "tty")
            .stdin(stdin)
            .stdout(stdout)
            .status()
            .unwrap();
        status.code().unwrap()
    };
    let found = [
        child(Stdio::inherit(), Stdio::piped()),
        child(Stdio::piped(), Stdio::inherit()),
        child(Stdio::inherit(), Stdio::inherit()),
    ];
    write_report(report, &format!("{found:?}"));
    0
}

/// 1 when a terminal is required and found, plus 2 when stdin is a console
/// input.
fn tty() -> i32 {
    i32::from(terminal::require_ttys().is_ok()) + 2 * i32::from(terminal::input().is_ok())
}

/// Ctrl+Break is a break, taken once, and no termination (#326); Ctrl+C is
/// SIGINT and no break.
fn signals(report: &Path) -> i32 {
    let signals = Signals::client().unwrap();
    let before = signals.take_break();
    // SAFETY: events for every process on this console, which is this one.
    unsafe { GenerateConsoleCtrlEvent(CTRL_BREAK_EVENT, 0) };
    let broke = wait_for("Ctrl+Break", || signals.take_break().then_some(true));
    let after_break = signals.termination_signal();
    let again = signals.take_break();
    unsafe { GenerateConsoleCtrlEvent(CTRL_C_EVENT, 0) };
    wait_for("Ctrl+C", || signals.termination_signal());
    let after_c = signals.termination_signal();
    let c_broke = signals.take_break();
    write_report(
        report,
        &format!("{before}|{broke}|{again}|{after_break:?}|{after_c:?}|{c_broke}"),
    );
    130
}

/// Ends as the client does once the console has closed.
fn close(report: &Path) -> i32 {
    let signals = Signals::client().unwrap();
    say_ready(report);
    let signal = wait_for("the console to close", || signals.termination_signal());
    write_report(report, &signal.to_string());
    128 + signal as i32
}

/// The shell a client runs under: starts this binary as the client, in the
/// `close` role on the same console, and waits for it, as `pwsh` waits for
/// `c2 exec`. The VS Code model ends the shell itself when it closes, so
/// only a client under a shell shows what the close does to a client.
fn shell(report: &Path) -> i32 {
    let status = Command::new(env::current_exe().unwrap())
        .args(climon2_test_term::fixture_args("climon2_console_role"))
        .env(ROLE, "close")
        .env(REPORT, report)
        .status()
        .unwrap();
    status.code().unwrap()
}

/// Parses `[a, b, c, d]`.
fn state(text: &str) -> [u32; 4] {
    let numbers: Vec<u32> = text
        .trim_matches(['[', ']'])
        .split(", ")
        .map(|number| number.parse().unwrap())
        .collect();
    numbers.try_into().unwrap()
}

const PROCESSED_INPUT: u32 = 0x1;
const LINE_INPUT: u32 = 0x2;
const ECHO_INPUT: u32 = 0x4;
const WINDOW_INPUT: u32 = 0x8;
const QUICK_EDIT: u32 = 0x40;
const EXTENDED_FLAGS: u32 = 0x80;
const VT_INPUT: u32 = 0x200;
const VT_PROCESSING: u32 = 0x4;
const NO_AUTO_RETURN: u32 = 0x8;

#[test]
fn raw_mode_sets_the_agreed_modes_and_utf8_and_restores_them() {
    let (mut terminal, report) = hosted("raw");
    let text = report.read(&terminal);
    let [before, during, second, after]: [&str; 4] =
        text.split('|').collect::<Vec<_>>().try_into().unwrap();
    let (before, during, after) = (state(before), state(during), state(after));
    assert_eq!(before[2..], [OEM_US, OEM_US], "{text}");
    let cooked = PROCESSED_INPUT | LINE_INPUT | ECHO_INPUT | QUICK_EDIT;
    assert_eq!(
        during[0],
        (before[0] & !cooked) | VT_INPUT | WINDOW_INPUT | EXTENDED_FLAGS,
        "{text}"
    );
    assert_eq!(
        during[1],
        before[1] | VT_PROCESSING | NO_AUTO_RETURN,
        "{text}"
    );
    assert_eq!(during[2..], [65001, 65001], "{text}");
    assert_eq!(second, "Some(\"raw terminal already owned\")");
    assert_eq!(after, before, "{text}");
    assert_eq!(terminal.wait_exit().unwrap(), 0);
}

#[test]
fn a_panic_in_raw_mode_restores_the_console() {
    let (mut terminal, report) = hosted("panic");
    let text = report.read(&terminal);
    let [caught, before, after]: [&str; 3] =
        text.split('|').collect::<Vec<_>>().try_into().unwrap();
    assert_eq!(caught, "true");
    assert_eq!(state(after), state(before), "{text}");
    assert_eq!(terminal.wait_exit().unwrap(), 0);
}

/// Keys arrive once each, as typed: key-up records and modifier keys type
/// nothing, Ctrl+C is byte 0x03, and characters beyond ASCII, a surrogate
/// pair among them, arrive as UTF-8.
#[test]
fn only_key_down_characters_arrive_as_utf8() {
    only_key_down_characters_arrive_as_utf8_under(HostModel::WindowsTerminal);
}

/// The same under the VS Code model, which sends every key as plain VT
/// bytes (#325).
#[test]
fn only_key_down_characters_arrive_as_utf8_under_vs_code() {
    only_key_down_characters_arrive_as_utf8_under(HostModel::VsCode);
}

fn only_key_down_characters_arrive_as_utf8_under(model: HostModel) {
    let (mut terminal, report) = hosted_by("keys", model);
    report.wait_ready(&terminal);
    // More records than one read takes.
    let many = "x".repeat(150);
    terminal.send(&many).unwrap();
    terminal.type_text("aB").unwrap();
    terminal.press(Key::Char('c'), Modifiers::CTRL).unwrap();
    terminal.press(Key::Enter, Modifiers::NONE).unwrap();
    terminal.send("é😀".as_bytes()).unwrap();
    terminal.type_text(".").unwrap();
    report.mark("typed");
    let mut expected = many.into_bytes();
    expected.extend(b"aB\x03\r");
    expected.extend("é😀.".as_bytes());
    assert_eq!(report.read(&terminal), format!("{expected:?}"));
    assert_eq!(terminal.wait_exit().unwrap(), 0);
}

/// `WIN-04`'s key table, and the bytes xterm sends for each key with the
/// cursor keys in normal mode.
const KEY_TABLE: &[(Key, Modifiers, &[u8])] = &[
    (Key::Up, Modifiers::NONE, b"\x1b[A"),
    (Key::Down, Modifiers::NONE, b"\x1b[B"),
    (Key::Right, Modifiers::NONE, b"\x1b[C"),
    (Key::Left, Modifiers::NONE, b"\x1b[D"),
    (Key::Home, Modifiers::NONE, b"\x1b[H"),
    (Key::End, Modifiers::NONE, b"\x1b[F"),
    (Key::F(1), Modifiers::NONE, b"\x1bOP"),
    (Key::F(4), Modifiers::NONE, b"\x1bOS"),
    (Key::F(5), Modifiers::NONE, b"\x1b[15~"),
    (Key::F(12), Modifiers::NONE, b"\x1b[24~"),
    (Key::Char('x'), Modifiers::ALT, b"\x1bx"),
    (Key::Right, Modifiers::CTRL, b"\x1b[1;5C"),
    (Key::Char('a'), Modifiers::CTRL, b"\x01"),
    (Key::Char('c'), Modifiers::CTRL, b"\x03"),
];

/// `WIN-04`: every key of the table, pressed in the model's encoding,
/// reaches a client's raw, bridged console as the bytes xterm sends for
/// it, Ctrl+C as `0x03`.
fn the_key_table_arrives_as_the_expected_bytes(model: HostModel) {
    let (mut terminal, report) = hosted_by("keys", model);
    report.wait_ready(&terminal);
    let mut expected = Vec::new();
    for &(key, modifiers, bytes) in KEY_TABLE {
        terminal.press(key, modifiers).unwrap();
        expected.extend_from_slice(bytes);
    }
    terminal.type_text(".").unwrap();
    expected.push(b'.');
    report.mark("typed");
    assert_eq!(report.read(&terminal), format!("{expected:?}"));
    assert_eq!(terminal.wait_exit().unwrap(), 0);
}

#[test]
fn the_key_table_arrives_as_the_expected_bytes_under_windows_terminal() {
    the_key_table_arrives_as_the_expected_bytes(HostModel::WindowsTerminal);
}

#[test]
fn the_key_table_arrives_as_the_expected_bytes_under_vs_code() {
    the_key_table_arrives_as_the_expected_bytes(HostModel::VsCode);
}

/// #2576: a program that never reports fails its test with what it had
/// read and what its screen shows.
#[test]
fn a_missing_report_shows_what_the_program_read_and_its_screen() {
    let (mut terminal, report) = hosted_by("keys", HostModel::VsCode);
    report.wait_ready(&terminal);
    terminal.press(Key::Up, Modifiers::NONE).unwrap();
    terminal.type_text("a").unwrap();
    report.mark("typed");
    // The keys may come in one read or in two, and the program's first line
    // may be shown after them.
    wait_for("the keys and the screen in the message", || {
        let missing = report.missing(&terminal);
        let (reads, screen) = missing.split_once("ITS SCREEN:\n")?;
        let read = reads.replace("\" \"", "").contains(r#""\x1b[Aa""#);
        (read && screen.contains("running 1 test")).then_some(())
    });
    terminal.type_text(".").unwrap();
    report.read(&terminal);
    assert_eq!(terminal.wait_exit().unwrap(), 0);
}

#[test]
fn a_resize_is_seen_with_the_new_window_size() {
    a_resize_is_seen_with_the_new_window_size_under(HostModel::WindowsTerminal);
}

#[test]
fn a_resize_is_seen_with_the_new_window_size_under_vs_code() {
    a_resize_is_seen_with_the_new_window_size_under(HostModel::VsCode);
}

fn a_resize_is_seen_with_the_new_window_size_under(model: HostModel) {
    let (mut terminal, report) = hosted_by("resize", model);
    report.wait_ready(&terminal);
    terminal.resize(20, 70).unwrap();
    assert_eq!(
        report.read(&terminal),
        "TerminalSize { cols: 100, rows: 30 }|TerminalSize { cols: 70, rows: 20 }"
    );
    assert_eq!(terminal.wait_exit().unwrap(), 0);
}

/// Output queued before the bridge ends is all written, and a character
/// split between two writes is shown whole.
#[test]
fn queued_output_is_written_whole_before_the_bridge_ends() {
    let (mut terminal, report) = hosted("output");
    assert_eq!(report.read(&terminal), "written");
    assert_eq!(terminal.wait_exit().unwrap(), 0);
    let screen = terminal.screen();
    assert!(screen.contains("line 3999"), "{screen}");
    assert!(screen.contains("END-é!"), "{screen}");
}

#[test]
fn a_terminal_needs_console_input_and_output() {
    let (mut terminal, report) = hosted("ttys");
    // Stdout redirected: no terminal, though stdin is a console; stdin
    // redirected: neither; both consoles: both.
    assert_eq!(report.read(&terminal), "[2, 0, 3]");
    assert_eq!(terminal.wait_exit().unwrap(), 0);
}

#[test]
fn ctrl_break_is_a_break_and_ctrl_c_is_an_interrupt() {
    let (mut terminal, report) = hosted("signals");
    assert_eq!(
        report.read(&terminal),
        "false|true|false|None|Some(2)|false"
    );
    assert_eq!(terminal.wait_exit().unwrap(), 130);
}

/// The handler keeps the program alive after its console closes until it
/// has ended itself with 129.
#[test]
fn a_closed_console_is_a_hang_up_the_program_outlives() {
    let (mut terminal, report) = hosted("close");
    report.wait_ready(&terminal);
    terminal.close();
    assert_eq!(terminal.wait_exit().unwrap(), 129);
    assert_eq!(report.read(&terminal), "1");
}

/// The VS Code model's close, which closes the pseudoconsole and ends the
/// shell, reaches a client under that shell as a hang-up (#325).
#[test]
fn a_closed_vs_code_console_is_a_hang_up_to_a_client_under_its_shell() {
    let (mut terminal, report) = hosted_by("shell", HostModel::VsCode);
    report.wait_ready(&terminal);
    terminal.close();
    assert_eq!(report.read(&terminal), "1");
}

/// #139: keys typed before a nested-start prompt are discarded; keys typed
/// once it shows come one at a time; Ctrl+Break ends its wait with
/// `STATUS_CONTROL_C_EXIT` instead of ending the program, and dropping it
/// puts the console's modes and code pages back and stops handling console
/// events, so a later Ctrl+C ends the program.
#[test]
fn a_prompt_discards_type_ahead_takes_keys_singly_and_ends_restored_on_ctrl_break() {
    let (mut terminal, report) = hosted("prompt");
    report.wait_ready(&terminal);
    // The program starts its prompt once this Enter waits in its console.
    terminal.type_text("early").unwrap();
    terminal.press(Key::Enter, Modifiers::NONE).unwrap();
    terminal.wait_for_text("PROMPT-SHOWN").unwrap();
    terminal.type_text("yz").unwrap();
    terminal.press(Key::Enter, Modifiers::NONE).unwrap();
    // Ctrl+Break once the prompt has taken every key typed.
    let taken = report.path().with_extension("taken");
    wait_for("the prompt to take Enter", || {
        fs::read_to_string(&taken)
            .ok()
            .filter(|inputs| inputs.contains("Key(13)"))
    });
    terminal.press(Key::Break, Modifiers::CTRL).unwrap();
    assert_eq!(
        report.read(&terminal),
        "[Key(121), Key(122), Key(13), Ended(3221225786)]|true"
    );
    assert_eq!(terminal.wait_exit().unwrap(), 0xC000_013A);
}

/// Waits until an Enter typed before the prompt waits in the console, then
/// takes a prompt's input until its wait ends, writing what it has taken so
/// far to the `.taken` file, and reports it and whether the console came
/// back as it was.
fn prompt(report: &Path) -> i32 {
    oem_code_pages();
    say_ready(report);
    wait_for("Enter typed before the prompt", typed_enter);
    let before = console_state();
    let mut prompt = Prompt::new(terminal::input().unwrap(), terminal::output().unwrap()).unwrap();
    prompt.show("PROMPT-SHOWN\r\n").unwrap();
    let mut inputs = Vec::new();
    loop {
        let input = prompt.read_input().unwrap();
        inputs.push(input);
        fs::write(report.with_extension("taken"), format!("{inputs:?}")).unwrap();
        if matches!(input, Input::Ended(_) | Input::Gone) {
            break;
        }
    }
    drop(prompt);
    let after = console_state();
    write_report(report, &format!("{inputs:?}|{}", before == after));
    // The prompt's handler routine went with it, so Ctrl+C ends the program
    // as it would have before.
    // SAFETY: events for every process on this console, which is this one.
    unsafe { GenerateConsoleCtrlEvent(CTRL_C_EVENT, 0) };
    wait_for("Ctrl+C to end this program", || None::<()>);
    0
}

/// #139: a prompt's answer is what is typed once it shows: keys other than
/// Enter or Ctrl+C are ignored, Enter starts the session, and the console's
/// modes and code pages are back as they were once it is answered.
#[test]
fn a_prompt_answers_start_on_enter_and_restores_the_console() {
    let (mut terminal, report) = hosted("answer");
    terminal.wait_for_text("ANSWER-SHOWN").unwrap();
    terminal.type_text("x").unwrap();
    terminal.press(Key::Enter, Modifiers::NONE).unwrap();
    assert_eq!(report.read(&terminal), "Start|true");
    assert_eq!(terminal.wait_exit().unwrap(), 0);
}

/// Shows a prompt and takes its answer, then reports the answer and whether
/// the console came back as it was.
fn answer(report: &Path) -> i32 {
    oem_code_pages();
    let before = console_state();
    let mut prompt = Prompt::new(terminal::input().unwrap(), terminal::output().unwrap()).unwrap();
    prompt.show("ANSWER-SHOWN\r\n").unwrap();
    let answer = prompt.answer().unwrap();
    let after = console_state();
    write_report(report, &format!("{answer:?}|{}", before == after));
    0
}

/// Whether a key-down record of Enter waits, unread, in the console's
/// input.
fn typed_enter() -> Option<()> {
    let mut records = vec![INPUT_RECORD::default(); 256];
    let mut count = 0u32;
    // SAFETY: the standard input handle; room for 256 records, of which
    // the call writes `count`.
    let peeked = unsafe {
        PeekConsoleInputW(
            GetStdHandle(STD_INPUT_HANDLE),
            records.as_mut_ptr(),
            256,
            &mut count,
        )
    };
    assert_ne!(peeked, 0, "{}", io::Error::last_os_error());
    records.truncate(count as usize);
    records
        .iter()
        .any(|record| {
            // SAFETY: a key record's active member is its key event.
            u32::from(record.EventType) == KEY_EVENT
                && unsafe {
                    record.Event.KeyEvent.bKeyDown != 0
                        && record.Event.KeyEvent.uChar.UnicodeChar == u16::from(b'\r')
                }
        })
        .then_some(())
}

/// A prompt as the monitor's PIN prompt waits (#549): from now on an
/// interrupt ends the program with 130, then it waits for a line typed.
/// Only the interrupt ends it.
fn interrupt(report: &Path) -> i32 {
    terminal::end_on_interrupt(130).unwrap();
    say_ready(report);
    let mut line = String::new();
    let _ = io::stdin().read_line(&mut line);
    wait_for("the interrupt to end this program", || None::<()>);
    0
}

/// A real Ctrl+C, pressed in the host, ends a program waiting at a prompt
/// with 130 once it has asked for that (#549): the default would be
/// `0xC000013A`.
fn ctrl_c_ends_a_waiting_prompt_with_130(model: HostModel) {
    let (mut terminal, report) = hosted_by("interrupt", model);
    report.wait_ready(&terminal);
    terminal.press(Key::Char('c'), Modifiers::CTRL).unwrap();
    assert_eq!(terminal.wait_exit().unwrap(), 130);
}

#[test]
fn ctrl_c_ends_a_waiting_prompt_with_130_under_windows_terminal() {
    ctrl_c_ends_a_waiting_prompt_with_130(HostModel::WindowsTerminal);
}

#[test]
fn ctrl_c_ends_a_waiting_prompt_with_130_under_vs_code() {
    ctrl_c_ends_a_waiting_prompt_with_130(HostModel::VsCode);
}

/// Ctrl+Break ends it with 130 too.
#[test]
fn ctrl_break_ends_a_waiting_prompt_with_130() {
    let (mut terminal, report) = hosted("interrupt");
    report.wait_ready(&terminal);
    terminal.press(Key::Break, Modifiers::CTRL).unwrap();
    assert_eq!(terminal.wait_exit().unwrap(), 130);
}

/// Floods the bridged console once its host has stopped reading, until a
/// write finds no room and is refused rather than waiting; says so in the
/// `.full` file; then writes an end marker as room comes, once the host
/// reads again, and ends the bridge.
fn stall(report: &Path) -> i32 {
    let input = terminal::input().unwrap();
    let _raw = RawModeGuard::new(&input).unwrap();
    let mut console = Bridged::new(input).unwrap();
    say_ready(report);
    wait_beside(report, "stopped");
    let line = format!("{}\r\n", "x".repeat(78));
    loop {
        match console.write(line.as_bytes()) {
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => break,
            Err(error) => panic!("{error}"),
        }
    }
    fs::write(report.with_extension("full"), b"").unwrap();
    write_all(&mut console, b"STALL-END\r\n");
    drop(console);
    write_report(report, "done");
    0
}

/// `LIM-06` on Windows: a host that stops reading stalls only the bridge's
/// output, whose writes are refused, never waited in; once the host reads
/// again, everything queued and written since arrives.
#[test]
fn a_host_that_stops_reading_stalls_only_the_bridges_output() {
    let (mut terminal, report) = hosted("stall");
    report.wait_ready(&terminal);
    terminal.stop_reading();
    report.mark("stopped");
    report.wait_beside("full");
    terminal.resume_reading();
    assert_eq!(report.read(&terminal), "done");
    assert_eq!(terminal.wait_exit().unwrap(), 0);
    let screen = terminal.screen();
    assert!(screen.contains("STALL-END"), "{screen}");
}

/// #139: a hang-up opening the prompt's console (a broken pipe or an
/// invalid handle) answers the prompt as a console gone, as a lost console
/// does while it waits; any other failure is returned.
#[test]
fn a_hang_up_opening_a_prompt_answers_gone() {
    use climon2_core::session::Answer;
    // ERROR_BROKEN_PIPE and ERROR_INVALID_HANDLE.
    for code in [109, 6] {
        let failed = || Err(io::Error::from_raw_os_error(code));
        assert_eq!(
            terminal::ask(failed(), failed(), "text").unwrap(),
            Answer::Gone
        );
    }
    // ERROR_ACCESS_DENIED is no hang-up, so it is returned.
    let denied = terminal::ask(
        Err(io::Error::from_raw_os_error(5)),
        Err(io::Error::from_raw_os_error(5)),
        "text",
    )
    .unwrap_err();
    assert_eq!(denied.raw_os_error(), Some(5));
}

/// #1435: what waits in the console when it is discarded never arrives,
/// and what is typed after it does.
#[test]
fn what_was_typed_before_the_input_is_discarded_never_arrives() {
    let (mut terminal, report) = hosted("discard");
    report.wait_ready(&terminal);
    terminal.type_text("early").unwrap();
    terminal.press(Key::Enter, Modifiers::NONE).unwrap();
    report.wait_beside("discarded");
    terminal.type_text("late.").unwrap();
    assert_eq!(report.read(&terminal), "late.");
    assert_eq!(terminal.wait_exit().unwrap(), 0);
}

/// Discards the input once an Enter waits in it, then reads the console
/// raw until a `.` arrives.
fn discard(report: &Path) -> i32 {
    let input = terminal::input().unwrap();
    let _raw = RawModeGuard::new(&input).unwrap();
    say_ready(report);
    wait_for("Enter typed before", typed_enter);
    terminal::discard_input(&input).unwrap();
    assert_eq!(typed_enter(), None, "it is gone");
    let mut console = Bridged::new(input).unwrap();
    fs::write(report.with_extension("discarded"), b"").unwrap();
    let mut typed = Vec::new();
    while !typed.ends_with(b".") {
        typed.extend(read_ready(&mut console));
    }
    write_report(report, &String::from_utf8(typed).unwrap());
    0
}

/// #1435: the line that answers a question is the one typed after it was
/// asked, corrected as the console lets a line be, with characters beyond
/// ASCII whole. It is shown as it is typed and given once, when Enter ends
/// it. A Ctrl+C before that is an interrupt and ends no line, and Ctrl+Z
/// ends the input, which reads as the console gone.
fn a_line_answers(model: HostModel) {
    let (mut terminal, report) = hosted_by("line", model);
    report.wait_ready(&terminal);
    terminal.type_text("early").unwrap();
    terminal.press(Key::Enter, Modifiers::NONE).unwrap();
    report.wait_beside("asked");
    terminal.press(Key::Char('c'), Modifiers::CTRL).unwrap();
    report.wait_beside("interrupted");
    terminal.type_text("2x").unwrap();
    terminal.press(Key::Backspace, Modifiers::NONE).unwrap();
    terminal.send("é😀".as_bytes()).unwrap();
    terminal.wait_for_text("2é").unwrap();
    report.mark("typed");
    report.wait_beside("unended");
    terminal.press(Key::Enter, Modifiers::NONE).unwrap();
    report.wait_beside("again");
    terminal.press(Key::Char('z'), Modifiers::CTRL).unwrap();
    terminal.press(Key::Enter, Modifiers::NONE).unwrap();
    assert_eq!(report.read(&terminal), "2é😀\r\n||");
    assert_eq!(terminal.wait_exit().unwrap(), 0);
}

#[test]
fn a_line_answers_under_windows_terminal() {
    a_line_answers(HostModel::WindowsTerminal);
}

#[test]
fn a_line_answers_under_vs_code() {
    a_line_answers(HostModel::VsCode);
}

/// Waits for two lines, one after the other, and reports each, with what a
/// read after the first one gives between them.
fn line(report: &Path) -> i32 {
    let signals = Signals::client().unwrap();
    say_ready(report);
    wait_for("Enter typed before", typed_enter);
    let mut first = LineInput::new(terminal::input().unwrap()).unwrap();
    fs::write(report.with_extension("asked"), b"").unwrap();
    wait_for("Ctrl+C", || signals.termination_signal());
    fs::write(report.with_extension("interrupted"), b"").unwrap();
    wait_beside(report, "typed");
    let unended = first.read(&mut [0u8; 8]).unwrap_err();
    assert_eq!(unended.kind(), io::ErrorKind::WouldBlock);
    let waited = waiting::wait(&mut [first.watch_input()], Duration::ZERO);
    assert_eq!(waited.unwrap(), 0, "no line came yet");
    fs::write(report.with_extension("unended"), b"").unwrap();
    let answer = one_line(&mut first);
    let after = first.read(&mut [0u8; 8]).unwrap();
    assert_eq!(after, 0, "it is given once");
    let mut second = LineInput::new(terminal::input().unwrap()).unwrap();
    fs::write(report.with_extension("again"), b"").unwrap();
    let ended = one_line(&mut second);
    write_report(report, &format!("{answer}||{ended}"));
    0
}

/// What the next read of `line` gives, once its wait slot is ready.
fn one_line(line: &mut LineInput) -> String {
    let ready = waiting::wait(&mut [line.watch_input()], TIMEOUT).unwrap();
    assert_eq!(ready, 1, "the line was never signalled");
    let mut bytes = [0u8; 64];
    let count = line.read(&mut bytes).unwrap();
    String::from_utf8(bytes[..count].to_vec()).unwrap()
}

/// #1435: while the guard lives, UTF-8 text written to a console with
/// another code page is shown as that text, and a sequence in it is
/// carried out and not shown. The console's mode and code page are put
/// back after it, and its input is never changed.
#[test]
fn utf8_text_and_sequences_are_shown_while_the_guard_lives() {
    let (mut terminal, report) = hosted("utf8");
    let text = report.read(&terminal);
    let [before, during, after]: [&str; 3] =
        text.split('|').collect::<Vec<_>>().try_into().unwrap();
    let (before, during, after) = (state(before), state(during), state(after));
    assert_eq!(before[1] & VT_PROCESSING, 0, "{text}");
    assert_eq!(before[2..], [OEM_US, OEM_US], "{text}");
    assert_eq!(during[0], before[0], "{text}");
    assert_eq!(during[1], before[1] | VT_PROCESSING, "{text}");
    assert_eq!(during[2..], [OEM_US, 65001], "{text}");
    assert_eq!(after, before, "{text}");
    terminal
        .wait_for_text("B\u{fc}ro \u{2580}\u{2584} end")
        .unwrap();
    assert_eq!(terminal.wait_exit().unwrap(), 0);
}

/// Starts with another code page and no VT processing, and writes text
/// with a colour in it while the guard lives.
fn utf8(report: &Path) -> i32 {
    oem_code_pages();
    // SAFETY: the standard output handle.
    unsafe {
        let output = GetStdHandle(STD_OUTPUT_HANDLE);
        SetConsoleMode(output, console_state()[1] & !VT_PROCESSING);
    }
    let before = console_state();
    let mut output = terminal::output().unwrap();
    let held = Utf8Output::new(&output).unwrap();
    let during = console_state();
    output
        .write_all("B\u{fc}ro \u{1b}[7m\u{2580}\u{2584}\u{1b}[0m end\r\n".as_bytes())
        .unwrap();
    drop(held);
    let after = console_state();
    write_report(report, &format!("{before:?}|{during:?}|{after:?}"));
    0
}
