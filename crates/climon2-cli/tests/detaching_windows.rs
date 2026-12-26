//! #2213 on Windows: detaching from `c2 attach` while the session's screen
//! is still being restored, as `climon2-e2e`'s `detaching` shows it on Linux
//! and macOS.
//!
//! The session's command opens a synchronized update and never ends it, and
//! the clock that would end it for the daemon stands still, so a client is
//! granted control and its restoration cannot start until the test moves
//! that clock.
#![cfg(windows)]
// Each test binary uses part of it.
#[allow(dead_code)]
mod support;

use climon2_test_term::{Terminal, fixture_args, give_up, hook_clock::StillClock};
use portable_pty::CommandBuilder;
use std::{
    env, fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::Command,
};
use support::{Home, Package};
use windows_sys::Win32::System::Console::{GetStdHandle, STD_INPUT_HANDLE, SetConsoleMode};

climon2_test_term::outside_relay!();

/// The variable that makes this test program a session's command: the folder
/// it meets the test in.
const MEETING: &str = "CLIMON2_DETACHING_MEETING";
/// When the daemon ends a synchronized update that its command left open.
const UPDATE_ENDS: u64 = 150;
/// The last key the command reads.
const LAST: u8 = b'q';

/// The session's command: it opens a synchronized update, appends each key
/// it receives to `got`, and ends at [`LAST`].
#[test]
#[ignore = "owned subprocess fixture"]
fn recording_command() {
    let Some(meeting) = env::var_os(MEETING).map(PathBuf::from) else {
        return;
    };
    // Keys one by one, with no echo: neither call takes a pointer.
    assert_ne!(
        unsafe { SetConsoleMode(GetStdHandle(STD_INPUT_HANDLE), 0) },
        0
    );
    print!("ALPHA-SCREEN\x1b[?2026h");
    std::io::stdout().flush().unwrap();
    fs::write(meeting.join("open"), b"").unwrap();
    let mut got = fs::File::create(meeting.join("got")).unwrap();
    for key in std::io::stdin().lock().bytes() {
        let key = key.unwrap();
        got.write_all(&[key]).unwrap();
        if key == LAST {
            break;
        }
    }
    std::process::exit(0);
}

/// `c2 attach <id>`, whose client's clock stands still, so none of its
/// limits on a restoration runs out while the test holds one.
fn attach(package: &Package, home: &Home, id: &str) -> Terminal {
    let mut command = CommandBuilder::new(package.launcher());
    climon2_test_term::outside_any_session(&mut command);
    command.args(["attach", id]);
    command.env("CLIMON2_HOME", home.home());
    command.env("LOCALAPPDATA", home.local());
    let clock = StillClock::stopped(home.0.path().join("client-clock"));
    command.env("CLIMON2_CLIENT_CLOCK", clock.file());
    Terminal::spawn(command, 24, 80).unwrap()
}

/// How many times the logs of `home` hold `line`.
fn logged(home: &Home, line: &str) -> usize {
    home.logs().matches(line).count()
}

/// The client leaves with status 0 and the reattach hint.
fn leaves(home: &Home, terminal: &mut Terminal, id: &str) {
    assert_eq!(
        terminal.wait_exit().unwrap(),
        0,
        "{}\nLOGS:\n{}",
        terminal.screen(),
        home.logs()
    );
    let hint = format!("climon2: detached from session {id}");
    support::wait(terminal, home, &hint);
}

/// The client leaves with status 0 at the first press, before it was shown
/// anything of the session, and no key typed with the detach reaches the
/// command. The next client's key does.
#[test]
fn detaching_before_the_screen_is_restored_leaves_at_once() {
    if env::var_os("CLIMON2_E2E_ARCHIVE").is_some() || climon2_test_term::rerun_outside() {
        return;
    }
    let (package, home) = (Package::new(), Home::new());
    let meeting: &Path = home.0.path();
    let timers = StillClock::stopped(meeting.join("timers"));
    // The daemon's restoration deadline stands still too.
    let clock = meeting.join("clock");
    fs::write(&clock, "1800000000000").unwrap();
    let mut exec = Command::new(package.launcher());
    let started = climon2_test_term::process_outside_any_session(&mut exec)
        .args(["exec", "--detached", "--"])
        .arg(env::current_exe().unwrap())
        .args(fixture_args("recording_command"))
        .env("CLIMON2_HOME", home.home())
        .env("LOCALAPPDATA", home.local())
        .env("CLIMON2_DAEMON_CLOCK", &clock)
        .env("CLIMON2_DAEMON_TIMERS_CLOCK", timers.file())
        .env(MEETING, meeting)
        .output()
        .unwrap();
    assert!(started.status.success(), "{started:?}\n{}", home.logs());
    let id = String::from_utf8(started.stdout).unwrap().trim().to_owned();
    give_up::wait_for("the update to be open", || {
        meeting.join("open").exists().then_some(())
    });

    let mut attached = attach(&package, &home, &id);
    // At rest on its standing clock: however long this test takes, the
    // client does not give up on the restoration.
    give_up::wait_for("the attached client to be at rest", || {
        let rests = logged(&home, "rested at 0 ms on a clock standing still") > 0;
        (rests && logged(&home, "client attached") == 1).then_some(())
    });
    attached.send(b"before\x1ddafter").unwrap();
    leaves(&home, &mut attached, &id);
    let screen = attached.screen();
    assert!(!screen.contains("ALPHA-SCREEN"), "restored:\n{screen}");
    assert_eq!(logged(&home, "client ready"), 0, "{}", home.logs());

    timers.set(UPDATE_ENDS);
    let mut attached = attach(&package, &home, &id);
    support::wait(&mut attached, &home, "ALPHA-SCREEN");
    give_up::wait_for("the client to be ready", || {
        (logged(&home, "client ready") == 1).then_some(())
    });
    attached.send([LAST]).unwrap();
    assert_eq!(attached.wait_exit().unwrap(), 0, "{}", attached.screen());
    assert_eq!(fs::read(meeting.join("got")).unwrap(), [LAST]);
}
