//! #317: the session's terminal on Windows. A command runs in a pseudoconsole
//! of the pinned ConPTY and in the session job; output ends with a broken
//! pipe once the released pseudoconsole has no process left; the leader's
//! handle reports its full exit status even while a background process keeps
//! the console; and hang-up closes the pseudoconsole and ends the job.
#![cfg(windows)]
use climon2_core::exit::ExitStatus;
use climon2_platform::{
    pty::{self, Clock, Hosted, Start, Startup},
    runtime::{self, SocketStream},
    waiting::{Interest, Watch},
};
use climon2_test_term::{end_process, give_up};
use std::{
    ffi::{OsStr, OsString},
    fs, io,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    path::Path,
    process::Command,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{STILL_ACTIVE, TRUE},
    System::{
        Console::SetConsoleCtrlHandler,
        Threading::{GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION},
    },
};

/// `0xC000013A`, `STATUS_CONTROL_C_EXIT`: how a console process ends on
/// Ctrl+C or a close event.
const CONTROL_C_EXIT: u32 = 0xC000_013A;

/// The start waits on no clock on Windows.
struct Unused;

impl Clock for Unused {
    fn now(&self) -> Instant {
        unreachable!("Windows confirms no start")
    }

    fn look_again(&self, _period: Duration) {
        unreachable!("Windows confirms no start")
    }
}

/// `argv`, resolved as the daemon resolves a session's command, started in
/// a pseudoconsole of the pinned ConPTY, as the daemon starts it.
fn start(argv: &[&str]) -> Hosted {
    let folder = climon2_test_term::ConPty::pinned().unwrap().folder();
    let arguments: Vec<OsString> = argv[1..].iter().map(OsString::from).collect();
    let cwd = std::env::temp_dir();
    let start = Start {
        command: OsStr::new(argv[0]),
        arguments: &arguments,
        cwd: &cwd,
        rows: 24,
        cols: 80,
        helper: Command::new(folder.join("climon2-daemon.exe")),
    };
    let startup = Startup::bind(Path::new("unused"), "id", climon2_platform::clock::epoch());
    Hosted::start(start, startup.unwrap(), &Unused).unwrap()
}

/// Output read until `done` holds for it, or a read fails; the read that
/// stopped it is returned too. Each look reads all there is.
/// The output up to the first read after which `done` holds, the read's
/// end, or all of it once the session ends or the wait gives up. Reads take
/// a few bytes at a time and stop as soon as `done` holds, so the text never
/// runs on into what the pseudoconsole writes as it closes after the
/// command ends (`?1004l`, `?9001l`).
fn read_until(hosted: &Hosted, done: impl Fn(&str) -> bool) -> (String, io::Result<usize>) {
    let mut text = Vec::new();
    give_up::until(|gave_up| {
        loop {
            let mut buffer = [0u8; 7];
            let read = hosted.read(&mut buffer);
            if let Ok(count) = read {
                text.extend_from_slice(&buffer[..count]);
            }
            let shown = String::from_utf8_lossy(&text).into_owned();
            let waiting = matches!(&read, Err(error) if error.kind() == io::ErrorKind::WouldBlock);
            if done(&shown) || read.is_err() && !waiting {
                return Some((shown, read));
            }
            if waiting {
                return gave_up.then_some((shown, read));
            }
        }
    })
}

fn exit_status(hosted: &mut Hosted) -> ExitStatus {
    give_up::wait_for("the leader's end", || hosted.try_wait().unwrap())
}

#[test]
fn output_ends_with_a_broken_pipe_and_the_leader_reports_its_full_status() {
    let mut hosted = start(&["cmd", "/d", "/c", "echo hello& exit -1073741510"]);
    assert_ne!(hosted.pid(), 0);
    let (text, end) = read_until(&hosted, |_| false);
    assert!(text.contains("hello"), "{text:?}");
    let error = end.unwrap_err();
    assert!(pty::output_ended(&error), "{error:?}");
    // The end repeats, as Unix EIO does.
    assert!(pty::output_ended(&hosted.read(&mut [0u8; 4]).unwrap_err()));
    assert_eq!(
        exit_status(&mut hosted),
        ExitStatus::Command(CONTROL_C_EXIT)
    );
}

#[test]
fn the_leaders_end_is_known_while_a_background_process_keeps_the_console() {
    let mut hosted = start(&[
        "cmd",
        "/d",
        "/c",
        "start /b ping -n 6 127.0.0.1 >nul & exit 3",
    ]);
    assert_eq!(exit_status(&mut hosted), ExitStatus::Command(3));
    // `ping` still holds the console, so the output has not ended.
    let (_, read) = read_until(&hosted, |_| true);
    assert!(!matches!(read, Err(error) if pty::output_ended(&error)));
}

/// Reads what the command wrote so far, and says whether it was anything.
fn drained(hosted: &Hosted) -> bool {
    let mut buffer = [0u8; 512];
    let mut any = false;
    while let Ok(1..) = hosted.read(&mut buffer) {
        any = true;
    }
    any
}

/// One wait covers the console and the caller's sockets (#1926): it ends once
/// either has something. Without a timeout, a wait that missed what it
/// watches would never end; one may end early, for what came before.
#[test]
fn a_wait_ends_on_output_or_on_another_socket() {
    let mut hosted = start(&["cmd", "/d", "/q", "/k", "prompt $g"]);
    let _ = read_until(&hosted, |text| text.contains('>'));
    drained(&hosted);
    let folder = tempfile::tempdir_in(runtime::temp_root()).unwrap();
    let path = folder.path().join("s.sock");
    let listener = runtime::bind(&path).unwrap();
    listener.set_nonblocking(true).unwrap();
    let watched = || vec![Watch::new(&listener, Interest::Read)];
    let _client = SocketStream::connect(&path).unwrap();
    while listener.accept().is_err() {
        hosted.wait(watched(), Duration::MAX);
    }
    drained(&hosted);
    hosted.write(b"echo hello\r").unwrap();
    while !drained(&hosted) {
        hosted.wait(watched(), Duration::MAX);
    }
}

/// The leader's end ends a wait though its console goes on, held by a
/// background process, so no output tells of it. It came after the caller
/// looked and before the wait began, when it interrupts nothing (#1926).
#[test]
fn the_leaders_end_just_before_a_wait_ends_it() {
    let mut hosted = start(&[
        "cmd",
        "/d",
        "/q",
        "/k",
        "prompt $g & start /b ping -n 600 127.0.0.1 >nul",
    ]);
    let _ = read_until(&hosted, |text| text.contains('>'));
    // Takes what the output raised.
    hosted.wait(Vec::new(), Duration::ZERO);
    drained(&hosted);
    assert_eq!(hosted.try_wait().unwrap(), None);
    end_process(hosted.pid());
    hosted.wait(Vec::new(), Duration::MAX);
    assert_eq!(hosted.try_wait().unwrap(), Some(ExitStatus::Command(1)));
}

/// The command inherits this process's environment, the session's, and
/// the session's terminal is set before it starts.
#[test]
fn the_session_terminal_is_set_before_the_command_starts() {
    let hosted = start(&[
        "cmd",
        "/d",
        "/c",
        "echo [%PATHEXT%][%CLIMON2_SESSION_TERMINAL%]",
    ]);
    let pathext = std::env::var("PATHEXT").unwrap();
    let (text, _) = read_until(&hosted, |text| text.contains("]["));
    let terminal = text
        .split_once(&format!("[{pathext}]["))
        .map(|(_, rest)| rest);
    assert!(
        terminal.is_some_and(|rest| !rest.starts_with(']') && !rest.starts_with('%')),
        "{text:?}"
    );
}

#[test]
fn input_and_a_resize_reach_the_command() {
    let mut hosted = start(&["cmd", "/d", "/k", "prompt $g"]);
    let _ = read_until(&hosted, |text| text.contains('>'));
    hosted.resize(30, 100).unwrap();
    assert_eq!(hosted.write(b"mode con\r").unwrap(), 9);
    let (text, _) = read_until(&hosted, |text| text.contains("100"));
    assert!(text.contains("100"), "{text:?}");
    hosted.write(b"exit 7\r").unwrap();
    assert_eq!(exit_status(&mut hosted), ExitStatus::Command(7));
    hosted.finish().unwrap();
}

/// An inherited "ignore Ctrl+C" would reach the command, which would then
/// ignore it; starting clears it.
#[test]
fn ctrl_c_interrupts_the_command_though_this_process_ignored_it() {
    // Ignoring Ctrl+C in this process reads nothing.
    assert_ne!(unsafe { SetConsoleCtrlHandler(None, TRUE) }, 0);
    let mut hosted = start(&["ping", "-n", "30", "127.0.0.1"]);
    let _ = read_until(&hosted, |text| text.contains("127.0.0.1:"));
    hosted.write(&[0x03]).unwrap();
    assert_eq!(
        exit_status(&mut hosted),
        ExitStatus::Command(CONTROL_C_EXIT)
    );
}

#[test]
fn hang_up_closes_the_console_then_ends_the_job_with_the_leaders_status() {
    let mut hosted = start(&["cmd", "/d", "/k"]);
    let _ = read_until(&hosted, |text| text.contains('>'));
    hosted.hang_up().unwrap();
    // A closed pseudoconsole has nothing to resize, and closing it again
    // does nothing.
    hosted.resize(30, 100).unwrap();
    hosted.hang_up().unwrap();
    let ended = ExitStatus::Command(CONTROL_C_EXIT);
    assert_eq!(hosted.end_hangup().unwrap(), ended);
    assert_eq!(hosted.try_wait().unwrap(), Some(ended));
    let refused = give_up::wait_for("input refused after hang-up", || hosted.write(b"x").err());
    assert!(pty::output_ended(&refused), "{refused:?}");
}

/// What a PowerShell command prints after `label`, up to the line's end.
fn reported(text: &str, label: &str) -> String {
    let start = text
        .find(label)
        .unwrap_or_else(|| panic!("no {label}: {text:?}"))
        + label.len();
    text[start..]
        .chars()
        .take_while(char::is_ascii_alphanumeric)
        .collect()
}

/// The job lets a process leave it (so a nested `c2 exec` can start its own
/// daemon), and kills a process left in it, one that has its own hidden
/// console and so never sees the close event, when its last handle closes.
#[test]
fn the_session_job_allows_breakaway_and_kills_what_is_left_on_close() {
    let script = std::env::temp_dir().join(format!("climon2-job-{}.ps1", std::process::id()));
    fs::write(&script, JOB_PROBE).unwrap();
    let hosted = start(&[
        "powershell",
        "-NoLogo",
        "-NoProfile",
        "-ExecutionPolicy",
        "Bypass",
        "-File",
        script.to_str().unwrap(),
    ]);
    let (text, _) = read_until(&hosted, |text| {
        text.split_once("CHILD=")
            .is_some_and(|(_, pid)| pid.contains('\n'))
    });
    let _ = fs::remove_file(&script);
    assert_eq!(reported(&text, "BREAKAWAY="), "0", "{text:?}");
    let pid: u32 = reported(&text, "CHILD=").parse().unwrap();
    // Opening by PID has no preconditions; the handle keeps the PID ours.
    let child = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    assert!(!child.is_null());
    let child = unsafe { OwnedHandle::from_raw_handle(child) };
    let ended = || {
        let mut code = 0u32;
        // The handle is open with PROCESS_QUERY_LIMITED_INFORMATION.
        assert_ne!(
            unsafe { GetExitCodeProcess(child.as_raw_handle(), &mut code) },
            0
        );
        code != STILL_ACTIVE as u32
    };
    assert!(!ended());
    drop(hosted);
    give_up::wait_for("the job to end the child", || ended().then_some(()));
}

/// Starts a child with `CREATE_BREAKAWAY_FROM_JOB` and prints the error (0 for
/// none), then a hidden `ping` left in the job and its PID.
const JOB_PROBE: &str = r#"
Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;
public static class Climon2Breakaway {
    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    struct StartupInfo { public int cb; public IntPtr r1, desktop, title; public int x, y, w, h, cx, cy, fill, flags; public short show, r2; public IntPtr r3, input, output, error; }
    [StructLayout(LayoutKind.Sequential)]
    struct ProcessInformation { public IntPtr process, thread; public int pid, tid; }
    [DllImport("kernel32.dll", SetLastError = true, CharSet = CharSet.Unicode)]
    static extern bool CreateProcessW(string app, string line, IntPtr pa, IntPtr ta, bool inherit, uint flags, IntPtr env, string dir, ref StartupInfo si, out ProcessInformation pi);
    public static int Probe() {
        var si = new StartupInfo(); si.cb = Marshal.SizeOf(si);
        ProcessInformation pi;
        // CREATE_BREAKAWAY_FROM_JOB | CREATE_NO_WINDOW
        if (!CreateProcessW(null, "cmd.exe /d /c exit", IntPtr.Zero, IntPtr.Zero, false, 0x09000000, IntPtr.Zero, null, ref si, out pi)) {
            return Marshal.GetLastWin32Error();
        }
        return 0;
    }
    public static int Hidden() {
        var si = new StartupInfo(); si.cb = Marshal.SizeOf(si);
        ProcessInformation pi;
        // CREATE_NO_WINDOW: a console of its own, so no close event of ours
        if (!CreateProcessW(null, "ping.exe -n 120 127.0.0.1", IntPtr.Zero, IntPtr.Zero, false, 0x08000000, IntPtr.Zero, null, ref si, out pi)) {
            return -Marshal.GetLastWin32Error();
        }
        return pi.pid;
    }
}
"@
"BREAKAWAY=" + [Climon2Breakaway]::Probe()
"CHILD=" + [Climon2Breakaway]::Hidden()
Start-Sleep 120
"#;

/// #325, `WIN-08`: the pseudoconsole's own start-up negotiation (the window
/// position report request, the device attributes request, focus reporting
/// and win32-input-mode) never reaches the session's output; the command's
/// own output, a focus reporting request among it, does.
#[test]
fn the_start_up_negotiation_never_reaches_the_output() {
    let hosted = start(&["cmd", "/d", "/c", "echo first& echo \x1b[?1004hfocus-on"]);
    let (text, _) = read_until(&hosted, |text| text.contains("focus-on"));
    for sequence in ["\x1b[1t", "\x1b[c", "\x1b[?9001"] {
        assert!(!text.contains(sequence), "{sequence:?} in {text:?}");
    }
    let first = text.find("first").expect(&text);
    assert!(!text[..first].contains("\x1b[?1004h"), "{text:?}");
    assert!(text[first..].contains("\x1b[?1004hfocus-on"), "{text:?}");
}

/// A command's own device attributes request, after the pseudoconsole's.
/// It shows `QUERY`, asks, and shows the first input it reads in hex.
const DEVICE_ATTRIBUTES_PROBE: &str = r#"$signatures = '[DllImport("kernel32.dll")] public static extern System.IntPtr GetStdHandle(int n);
[DllImport("kernel32.dll")] public static extern bool GetConsoleMode(System.IntPtr h, out uint m);
[DllImport("kernel32.dll")] public static extern bool SetConsoleMode(System.IntPtr h, uint m);
[DllImport("kernel32.dll")] public static extern bool ReadFile(System.IntPtr h, byte[] b, uint n, out uint r, System.IntPtr o);'
Add-Type -Name Console -Namespace Climon2 -MemberDefinition $signatures
$in = [Climon2.Console]::GetStdHandle(-10)
$out = [Climon2.Console]::GetStdHandle(-11)
[void][Climon2.Console]::SetConsoleMode($in, 0x200)
$mode = 0
[void][Climon2.Console]::GetConsoleMode($out, [ref]$mode)
[void][Climon2.Console]::SetConsoleMode($out, $mode -bor 4)
[Console]::Write("QUERY$([char]27)[c")
$buffer = [byte[]]::new(64)
$read = 0
[void][Climon2.Console]::ReadFile($in, $buffer, 64, [ref]$read, [IntPtr]::Zero)
'GOT:' + (-join ($buffer[0..($read - 1)] | ForEach-Object { $_.ToString('x2') }))
"#;

/// The pseudoconsole asks for the device attributes as it starts and takes
/// the first answer it reads as its host's. The daemon answers that request
/// itself, so the answer to the command's own request reaches the command,
/// as an app such as Microsoft Edit waits for it.
#[test]
fn the_answer_to_a_commands_device_attributes_request_reaches_it() {
    let mut hosted = start(&[
        "powershell",
        "-NoLogo",
        "-NoProfile",
        "-Command",
        DEVICE_ATTRIBUTES_PROBE,
    ]);
    let (text, _) = read_until(&hosted, |text| {
        text.find("QUERY")
            .is_some_and(|at| text[at..].contains("\x1b[c"))
    });
    assert!(text.contains("QUERY"), "{text:?}");
    hosted.write(b"\x1b[?6c").unwrap();
    let (text, _) = read_until(&hosted, |text| text.contains("GOT:1b5b3f3663"));
    assert!(text.contains("GOT:1b5b3f3663"), "{text:?}");
}

/// A command that fills its output until the host stops reading, then, on
/// its console's close, writes more and exits 9, as vim does with `0x1`.
const CLOSE_WRITER: &str = r#"Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class Closing {
    public delegate bool Handler(uint kind);
    [DllImport("kernel32.dll")] static extern bool SetConsoleCtrlHandler(Handler handler, bool add);
    [DllImport("kernel32.dll")] static extern void ExitProcess(uint code);
    static Handler kept = OnEvent;
    static bool OnEvent(uint kind) {
        if (kind == 2) {
            Console.Out.Write(new string('c', 64 * 1024));
            ExitProcess(9);
        }
        return false;
    }
    public static void Install() { SetConsoleCtrlHandler(kept, true); }
}
'@
[Closing]::Install()
'CLOSE-' + 'WRITER'
while ($true) { [Console]::Out.Write('x' * 4096) }
"#;

/// After a hang-up closes the console the daemon reads no more output, so
/// the output thread drops it: a program that writes as it ends on the close
/// ends with its own status, not the job's at the end of the grace.
#[test]
fn after_a_hang_up_a_program_writing_on_the_close_ends_with_its_own_status() {
    let mut hosted = start(&[
        "powershell",
        "-NoLogo",
        "-NoProfile",
        "-Command",
        CLOSE_WRITER,
    ]);
    let (text, _) = read_until(&hosted, |text| text.contains("CLOSE-WRITER"));
    assert!(text.contains("CLOSE-WRITER"), "{text:?}");
    // Unread from here on, the output fills every queue and the program
    // blocks writing.
    hosted.hang_up().unwrap();
    assert_eq!(exit_status(&mut hosted), ExitStatus::Command(9));
    // The command's end ends a wait even now, whatever `others` there are.
    hosted.wait(Vec::new(), Duration::MAX);
    // Nothing else is left to wait for, and the wait says it waited.
    assert!(hosted.wait_readable(Vec::new(), Duration::ZERO));
    assert_eq!(hosted.end_hangup().unwrap(), ExitStatus::Command(9));
}
