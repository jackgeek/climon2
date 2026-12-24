//! #317, `WIN-03`: starting the daemon on Windows (docs/for-humans/windows/lifecycle.md,
//! "Starting the daemon"). cargo puts every test in a job that refuses breakaway, so each
//! test runs a starter outside it through the relay (`climon2_test_term::Outside`), in the
//! jobs the test names. The starter is this test binary in a fixture role: it starts the
//! daemon, this binary again in another role, stops it, and prints what it saw.
#![cfg(windows)]

use climon2_platform::daemon::{self, Readiness, ReadinessWriter};
use climon2_test_term::{JobShape, Outside, fixture_args, give_up};
use std::{
    io::{self, Read},
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    process::Command,
};
use windows_sys::Win32::{
    Foundation::{
        ERROR_INVALID_HANDLE, FALSE, GetHandleInformation, HANDLE_FLAG_INHERIT,
        SetHandleInformation, TRUE,
    },
    System::{
        JobObjects::IsProcessInJob,
        Threading::{
            GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
        },
    },
};

climon2_test_term::outside_relay!();

const MODE: &str = "CLIMON2_DAEMON_FIXTURE";
const READINESS: &str = "CLIMON2_READINESS_FIXTURE_FD";
const STARTER: &str = "CLIMON2_DAEMON_STARTER";

/// Whether the handle `handle` would pass to a program this process starts.
fn inheritable(handle: std::os::windows::io::RawHandle) -> bool {
    let mut flags = 0u32;
    // The handle is open; the call writes one u32.
    assert_ne!(unsafe { GetHandleInformation(handle, &mut flags) }, 0);
    flags & HANDLE_FLAG_INHERIT != 0
}

/// The daemon's role: it adopts its readiness pipe and answers as its mode
/// says, then stays until it is ended. It checks that it got only the
/// variables its starter set and that nothing it starts inherits the pipe.
#[test]
#[ignore = "owned subprocess fixture"]
fn owned_daemon_fixture() {
    let number: u32 = std::env::var(READINESS).unwrap().parse().unwrap();
    // The starter gave this process the pipe and nothing else owns it.
    let mut writer = unsafe { ReadinessWriter::from_inherited(number) }.unwrap();
    assert!(
        !inheritable(number as usize as _),
        "the pipe stays inheritable"
    );
    assert!(
        std::env::var_os("PATH").is_none(),
        "an inherited environment"
    );
    match std::env::var(MODE).unwrap().as_str() {
        "ready" => writer.send(&Readiness::Ready).unwrap(),
        "fail" => writer
            .send(&Readiness::Failed {
                code: 126,
                message: "cannot run command".into(),
            })
            .unwrap(),
        other => panic!("unknown mode {other:?}"),
    }
    loop {
        std::thread::park();
    }
}

/// The starter's role: starts a daemon in the mode `CLIMON2_DAEMON_STARTER`
/// names and prints one line for each thing it saw: how the start went,
/// the reply, whether the ready daemon is in any job, and its exit status
/// once stopped. The start's five seconds stand still: no mode is about them,
/// and a daemon a loaded machine starts late still answers (#2113).
#[test]
#[ignore = "owned subprocess fixture"]
fn owned_starter_fixture() {
    let mode = std::env::var(STARTER).unwrap();
    let mut command = Command::new(std::env::current_exe().unwrap());
    command
        .args(fixture_args("owned_daemon_fixture"))
        .env_clear()
        .env(MODE, &mode);
    let (startup, clock) = give_up::daemon_startup();
    command.env(startup, clock);
    let pending = match daemon::spawn(command, |command, number| {
        command.env(READINESS, number.to_string());
    }) {
        Ok(pending) => pending,
        Err(error) => {
            println!("spawn: {error}");
            return;
        }
    };
    let pid = pending.id();
    println!("spawn: started");
    // Opening by PID has no preconditions.
    let raw = unsafe {
        OpenProcess(
            PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
            FALSE,
            pid,
        )
    };
    assert!(!raw.is_null());
    // A new handle nothing else owns.
    let process = unsafe { OwnedHandle::from_raw_handle(raw) };
    println!("reply: {:?}", pending.wait_ready(&[]));
    let mut in_job = TRUE;
    // The handle is open; the call writes one BOOL.
    assert_ne!(
        unsafe { IsProcessInJob(process.as_raw_handle(), std::ptr::null_mut(), &mut in_job) },
        0
    );
    println!("in a job: {}", in_job == TRUE);
    daemon::stop(pid);
    let mut status = 0u32;
    // The handle is open; the call writes one u32.
    assert_ne!(
        unsafe { GetExitCodeProcess(process.as_raw_handle(), &mut status) },
        0
    );
    println!("status: {status}");
    // A daemon already gone is left alone.
    daemon::stop(pid);
}

/// What the starter printed, run in `jobs` (outermost first) for a daemon in `mode`.
fn started(mode: &str, jobs: &[JobShape]) -> String {
    let outside = Outside::new(std::env::current_exe().unwrap())
        .args(fixture_args("owned_starter_fixture"))
        .env(STARTER, mode);
    let finished = jobs
        .iter()
        .fold(outside, |outside, shape| outside.job(*shape))
        .run()
        .unwrap();
    assert!(
        finished.status == 0 && finished.stdout.contains("1 passed"),
        "{finished:?}"
    );
    finished.stdout
}

/// `WIN-03`: started in no job, the daemon starts, answers, is in no job,
/// and once stopped has ended with the status of a daemon ended early.
#[test]
fn outside_every_job_a_daemon_starts_answers_and_stops() {
    let printed = started("ready", &[]);
    assert!(printed.contains("spawn: started\n"), "{printed}");
    assert!(printed.contains("reply: Ok(Ready)\n"), "{printed}");
    assert!(printed.contains("in a job: false\n"), "{printed}");
    assert!(printed.contains("status: 125\n"), "{printed}");
}

/// `WIN-03`: from a job that allows breakaway, the daemon leaves it.
#[test]
fn from_a_job_that_allows_breakaway_the_daemon_leaves_it() {
    let printed = started("ready", &[JobShape::AllowsBreakaway]);
    assert!(printed.contains("reply: Ok(Ready)\n"), "{printed}");
    assert!(printed.contains("in a job: false\n"), "{printed}");
}

/// `WIN-03`: from a job that refuses breakaway, the start fails and says
/// why.
#[test]
fn from_a_job_that_refuses_breakaway_the_start_is_refused() {
    let printed = started("ready", &[JobShape::RefusesBreakaway]);
    assert!(
        printed.contains("spawn: the session daemon cannot leave the job this command runs in: "),
        "{printed}"
    );
}

/// `WIN-03`: breakaway leaves the innermost job and each job around it
/// that allows breakaway, so a daemon still in an outer job that refuses it
/// is refused and ended before it runs.
#[test]
fn a_daemon_still_in_a_job_after_breakaway_is_refused() {
    let printed = started(
        "ready",
        &[JobShape::RefusesBreakaway, JobShape::AllowsBreakaway],
    );
    assert!(
        printed.contains("spawn: the session daemon cannot leave the job this command runs in\n"),
        "{printed}"
    );
}

/// A failure the daemon reports arrives whole, and the daemon is ended.
#[test]
fn a_reported_failure_arrives_and_ends_the_daemon() {
    let printed = started("fail", &[]);
    assert!(
        printed.contains(r#"reply: Ok(Failed { code: 126, message: "cannot run command" })"#),
        "{printed}"
    );
    assert!(printed.contains("status: 125\n"), "{printed}");
}

/// The inherited readiness pipe is adopted and made uninheritable; a value
/// that names no open handle is refused.
#[test]
fn an_inherited_readiness_pipe_is_adopted_and_no_longer_inherited() {
    let (mut reader, writer) = io::pipe().unwrap();
    let writer = OwnedHandle::from(writer);
    // The write end is open.
    assert_ne!(
        unsafe {
            SetHandleInformation(
                writer.as_raw_handle(),
                HANDLE_FLAG_INHERIT,
                HANDLE_FLAG_INHERIT,
            )
        },
        0
    );
    let raw = writer.as_raw_handle();
    let number = u32::try_from(raw as usize).unwrap();
    std::mem::forget(writer);
    // `number` is the open write end, which nothing else owns now.
    let mut adopted = unsafe { ReadinessWriter::from_inherited(number) }.unwrap();
    assert!(!inheritable(raw));
    adopted.send(&Readiness::Ready).unwrap();
    drop(adopted);
    let mut reply = Vec::new();
    reader.read_to_end(&mut reply).unwrap();
    assert_eq!(reply, b"R");

    // No handle this process holds has so high a value.
    let refused = unsafe { ReadinessWriter::from_inherited(0x7fff_fff0) };
    assert_eq!(
        refused.err().and_then(|error| error.raw_os_error()),
        Some(ERROR_INVALID_HANDLE as i32)
    );
}
