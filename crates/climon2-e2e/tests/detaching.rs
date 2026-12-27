//! #2213: detaching while a session's screen is still being restored, with
//! a real session daemon, `c2 attach` and the terminal monitor.
//!
//! The session's command opens a synchronized update and never ends it, and
//! the clock that would end it for the daemon stands still, so a client is
//! granted control and its restoration cannot start until the test moves
//! that clock.
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use climon2_test_term::{Terminal, give_up, hook_clock::StillClock};
use support::{
    Package,
    library::archive,
    remote::{enter, finish, kept_hooked, local_monitor, received_by, sessions, shows},
};

/// When the daemon ends a synchronized update that its command left open.
const UPDATE_ENDS: u64 = 150;

/// A session titled Alpha whose restorations wait for the clock it returns
/// with its id. It appends every byte it receives to `$HOME/Alpha.got` and
/// ends once `$HOME/finish` exists.
fn unrestored(package: &Package) -> (String, StillClock) {
    let timers = StillClock::stopped(package.isolation.home().join("timers-clock"));
    let script = "printf '\\033]7501;state=working\\033\\\\\\033]2;Alpha\\007'; \
         stty raw -echo; cat </dev/tty >\"$HOME/Alpha.got\" & \
         printf 'ALPHA-SCREEN\\033[?2026h'; : >\"$HOME/open\"; \
         until [ -e \"$HOME/finish\" ]; do sleep 0.05; done; kill $!";
    let hooks = [("CLIMON2_DAEMON_TIMERS_CLOCK", timers.file())];
    let id = kept_hooked(package, &[], script, &hooks, 0);
    let open = package.isolation.home().join("open");
    give_up::wait_for("the update to be open", || open.exists().then_some(()));
    (id, timers)
}

/// Ends the session. What its daemon waits for as it ends passes only as
/// the clock moves, a second at each look.
fn ends(package: &Package, timers: &StillClock) {
    finish(package);
    let mut millis = UPDATE_ENDS;
    give_up::wait_for("the session to end", || {
        millis += 1_000;
        timers.set(millis);
        sessions(package).is_empty().then_some(())
    });
}

fn attach(package: &Package, id: &str) -> Terminal {
    let mut command = package.command("c2");
    command.args(["attach", id]);
    Terminal::spawn(command, 24, 80).unwrap()
}

/// The client leaves with status 0 at the first press, before it was shown
/// anything of the session, and no key typed with the detach reaches the
/// command. The next client's key does.
#[test]
fn detaching_from_c2_attach_before_the_screen_is_restored_leaves_at_once() {
    if archive() {
        return;
    }
    let package = Package::new();
    let (id, timers) = unrestored(&package);
    let mut attached = attach(&package, &id);
    attached.wait_for_input_ready().unwrap();
    attached.send(b"before\x1ddafter").unwrap();
    assert_eq!(attached.wait_exit().unwrap(), 0, "{}", attached.screen());
    shows(
        &mut attached,
        &format!("climon2: detached from session {id}"),
    );
    let screen = attached.screen();
    assert!(!screen.contains("ALPHA-SCREEN"), "restored:\n{screen}");

    timers.set(UPDATE_ENDS);
    let mut attached = attach(&package, &id);
    shows(&mut attached, "ALPHA-SCREEN");
    give_up::wait_for("the client to be ready", || {
        let logs = package.logs().into_iter();
        let ready =
            |path| std::fs::read_to_string(path).is_ok_and(|log| log.contains("client ready"));
        logs.into_iter().any(ready).then_some(())
    });
    attached.send(b"k").unwrap();
    received_by(&package, "Alpha", b"k");
    support::detach(&mut attached, &id);
    ends(&package, &timers);
}

/// The monitor's own commands never waited for the restoration: Exit typed
/// while the session restores leaves the monitor with status 0, and so does
/// one whose prefix was typed then and whose key comes once it is ready.
#[test]
fn the_monitor_exits_while_its_session_is_restored() {
    if archive() {
        return;
    }
    for ready_between in [false, true] {
        let package = Package::new();
        let (_, timers) = unrestored(&package);
        let mut monitor = local_monitor(&package);
        enter(&mut monitor, "Alpha");
        shows(&mut monitor, "Restoring");
        if ready_between {
            monitor.send(b"\x1d").unwrap();
            shows(&mut monitor, "prefix…");
            timers.set(UPDATE_ENDS);
            shows(&mut monitor, "Controlling");
            monitor.send(b"x").unwrap();
        } else {
            monitor.send(b"\x1dx").unwrap();
        }
        assert_eq!(monitor.wait_exit().unwrap(), 0, "{}", monitor.screen());
        received_by(&package, "Alpha", b"");
        ends(&package, &timers);
    }
}
