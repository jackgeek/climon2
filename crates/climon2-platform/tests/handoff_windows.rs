//! #321: the CLI's spawn-and-wait hand-off on Windows, by the launcher's
//! rules (docs/for-humans/windows/lifecycle.md, "Hand-offs"). Each test hosts this test
//! binary in a pseudoconsole of the pinned ConPTY as the waiter, which hands
//! off to the same binary as its child; the child plays one role.
#![cfg(windows)]
use climon2_platform::handoff;
use climon2_test_term::{Terminal, give_up};
use portable_pty::CommandBuilder;
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicU32, Ordering},
};
use windows_sys::Win32::Foundation::CloseHandle;
use windows_sys::Win32::System::Console::{
    CTRL_BREAK_EVENT, CTRL_C_EVENT, CTRL_CLOSE_EVENT, FreeConsole, GenerateConsoleCtrlEvent,
    SetConsoleCtrlHandler,
};
use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_TERMINATE, TerminateProcess};

const ROLE: &str = "CLIMON2_HANDOFF_ROLE";
const FOLDER: &str = "CLIMON2_HANDOFF_FOLDER";

/// The waiter's or the child's role when a test hosts this binary; as an
/// ordinary test it does nothing.
#[test]
fn climon2_handoff_role() {
    let Some(role) = env::var(ROLE).ok() else {
        return;
    };
    let folder = PathBuf::from(env::var_os(FOLDER).expect("a folder"));
    let mut words = role.split_whitespace();
    let status = match words.next() {
        Some("waiter") => waiter(&folder, words.collect::<Vec<_>>().join(" ")),
        Some("missing") => missing(&folder),
        Some("status") => words.next().unwrap().parse::<u32>().unwrap(),
        Some("ctrl") => ctrl(&folder),
        Some("linger") => linger(&folder),
        Some("brief") => brief(&folder),
        other => panic!("unknown role {other:?}"),
    };
    std::process::exit(status as i32);
}

fn role(role: &str, folder: &Path) -> Command {
    let mut command = Command::new(env::current_exe().unwrap());
    command
        .args(climon2_test_term::fixture_args("climon2_handoff_role"))
        .env(ROLE, role)
        .env(FOLDER, folder);
    command
}

/// Hands off to a child playing `child`; returns only if it cannot.
fn waiter(folder: &Path, child: String) -> u32 {
    let error = handoff::replace(role(&child, folder));
    fs::write(folder.join("error"), error.to_string()).unwrap();
    125
}

/// A hand-off to no program returns why.
fn missing(folder: &Path) -> u32 {
    let error = handoff::replace(Command::new(folder.join("no-such-program.exe")));
    fs::write(folder.join("error"), format!("{:?}", error.kind())).unwrap();
    0
}

static SEEN: AtomicU32 = AtomicU32::new(0);

unsafe extern "system" fn count(event: u32) -> i32 {
    SEEN.fetch_or(1 << event, Ordering::SeqCst);
    1
}

/// Raises Ctrl+C and Ctrl+Break on its console, and exits 42 once both
/// reached it: a waiter that did not handle them would end at once, with
/// the console's status. That the waiter waits out neither, as it would a
/// close, is `handoff.windows.rs`'s own unit test, on a clock it moves.
fn ctrl(folder: &Path) -> u32 {
    let both = (1 << CTRL_C_EVENT) | (1 << CTRL_BREAK_EVENT);
    // SAFETY: a handler routine that lives as long as the process, and
    // events for every process on this console.
    unsafe {
        SetConsoleCtrlHandler(Some(count), 1);
        GenerateConsoleCtrlEvent(CTRL_C_EVENT, 0);
        GenerateConsoleCtrlEvent(CTRL_BREAK_EVENT, 0);
    }
    let seen = give_up::wait_for("Ctrl+C and Ctrl+Break", || {
        let seen = SEEN.load(Ordering::SeqCst);
        (seen == both).then_some(seen)
    });
    fs::write(folder.join("seen"), seen.to_string()).unwrap();
    42
}

/// Leaves its console, so no console event reaches it, and runs until it is
/// ended, after writing its process ID to `ready`.
fn linger(folder: &Path) -> u32 {
    // SAFETY: no arguments.
    unsafe { FreeConsole() };
    say_ready(folder, &std::process::id().to_string());
    until_ended()
}

unsafe extern "system" fn end_soon(event: u32) -> i32 {
    if event == CTRL_CLOSE_EVENT {
        let go = PathBuf::from(env::var_os(FOLDER).expect("a folder")).join("go");
        give_up::wait_for("the test to let the child end", || {
            go.exists().then_some(())
        });
        std::process::exit(5);
    }
    1
}

/// Ends with status 5 once its console has closed and the test, which
/// closed it, says `go`: the waiter is still waiting for it then.
fn brief(folder: &Path) -> u32 {
    // SAFETY: a handler routine that lives as long as the process.
    unsafe { SetConsoleCtrlHandler(Some(end_soon), 1) };
    say_ready(folder, "");
    until_ended()
}

/// Runs until something outside ends this process; one that nothing ends
/// gives up as hung, rather than ending early on a slow machine (#1739).
fn until_ended() -> u32 {
    give_up::wait_for("this process to be ended", || None::<u32>)
}

/// Publishes `text` as `ready` in one step: written whole beside it, then
/// named, so the test never reads the file before its text is in it (#1739).
fn say_ready(folder: &Path, text: &str) {
    let part = folder.join("ready.part");
    fs::write(&part, text).unwrap();
    fs::rename(part, folder.join("ready")).unwrap();
}

/// The waiter, hosted in a pseudoconsole, handing off to a child playing
/// `child`, and the folder the two report in.
fn hosted(waiter_role: &str) -> (Terminal, tempfile::TempDir) {
    let folder = tempfile::tempdir().unwrap();
    let mut command = CommandBuilder::new(env::current_exe().unwrap());
    command.args(climon2_test_term::fixture_args("climon2_handoff_role"));
    command.env(ROLE, waiter_role);
    command.env(FOLDER, folder.path());
    (Terminal::spawn(command, 24, 80).unwrap(), folder)
}

/// A process this test ends when it is done with it.
struct Ended(u32);

impl Drop for Ended {
    fn drop(&mut self) {
        // Opening by PID has no preconditions; a new handle, closed here.
        unsafe {
            let process = OpenProcess(PROCESS_TERMINATE, 0, self.0);
            if !process.is_null() {
                TerminateProcess(process, 1);
                CloseHandle(process);
            }
        }
    }
}

/// What the child wrote to `ready` in `folder`, once it has.
fn ready(folder: &Path) -> String {
    let path = folder.join("ready");
    give_up::wait_for(&path.display().to_string(), || {
        fs::read_to_string(&path).ok()
    })
}

#[test]
fn the_waiter_exits_with_the_childs_full_status() {
    for status in [7u32, 259, 0xC000_013A, u32::MAX] {
        let (mut terminal, _folder) = hosted(&format!("waiter status {status}"));
        assert_eq!(terminal.wait_exit().unwrap(), status);
    }
}

#[test]
fn a_child_that_cannot_start_is_the_reason_returned() {
    let (mut terminal, folder) = hosted("missing");
    assert_eq!(terminal.wait_exit().unwrap(), 0);
    assert_eq!(
        fs::read_to_string(folder.path().join("error")).unwrap(),
        "NotFound"
    );
}

#[test]
fn ctrl_c_and_ctrl_break_reach_the_child_not_the_waiter() {
    let (mut terminal, folder) = hosted("waiter ctrl");
    assert_eq!(terminal.wait_exit().unwrap(), 42);
    assert_eq!(
        fs::read_to_string(folder.path().join("seen")).unwrap(),
        "3",
        "the child saw both"
    );
}

#[test]
fn on_close_the_waiter_exits_with_the_childs_status() {
    let (mut terminal, folder) = hosted("waiter brief");
    ready(folder.path());
    terminal.close();
    fs::write(folder.path().join("go"), "").unwrap();
    assert_eq!(terminal.wait_exit().unwrap(), 5);
}

/// The three seconds it waits first are `handoff.windows.rs`'s own unit
/// test, on a clock it moves.
#[test]
fn on_close_the_waiter_gives_up_after_three_seconds() {
    let (mut terminal, folder) = hosted("waiter linger");
    let _child = Ended(ready(folder.path()).parse().unwrap());
    terminal.close();
    assert_eq!(terminal.wait_exit().unwrap(), 129);
}
