//! Control follows showing (ADR 0019; #1310) through the packaged monitor,
//! real client libraries and real session daemons: CTL-02, CTL-04 and
//! CTL-08 to CTL-10 at the Monitor layer. Switching away yields the session
//! left. Whenever the monitor comes to show a session it takes control of
//! it, whoever controls it: when its user chooses it and when the
//! selection falls to it. A monitor that loses control to another client
//! takes nothing back by itself. A promotion for a session not shown is
//! yielded at once, and a session daemon that does not offer `yield-v1`
//! keeps the earlier behaviour.
//! Nothing here waits on real time: each step waits for its effect.
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use climon2_test_term::{Terminal, give_up};
use nix::{
    sys::signal::{Signal, kill},
    unistd::Pid,
};
use serde_json::{Value, json};
use std::{fs, path::Path, process::Command};
use support::{
    Package,
    pair::lists,
    remote::{
        TAKE_CONTROL, VIEWED_ELSEWHERE, enter, finish, kept, local_monitor, ordinary,
        past_restoration, received_by, sessions_until, shows, watched, watched_without,
    },
};

const NO_CONTENT: &str = "No terminal content is available.";
/// The capability family a session daemon here may withhold.
const YIELD: &str = "yield-v1";

/// What the session daemon says of a session no client is attached to.
fn free() -> Value {
    json!({"lifecycle": "detached", "attachments": 0, "controlled": false})
}

/// What the session daemon says of a session its one attachment controls.
fn controlled() -> Value {
    json!({"lifecycle": "attached", "attachments": 1, "controlled": true})
}

/// Waits until the daemon of session `id` reports `expected` as its state.
fn state_is(package: &Package, id: &str, expected: &Value) {
    let state = || {
        let listed = package.list();
        let session = listed.iter().find(|session| session["session_id"] == id);
        session.map(|session| session["state"].clone())
    };
    if give_up::poll_for(|| (state().as_ref() == Some(expected)).then_some(())).is_none() {
        panic!("{id} is {:?}, not {expected}", state());
    }
}

/// `c2 attach` to the [`watched`] session `id` in a terminal of its own,
/// once it shows the session at that terminal's size: it controls it.
fn attach(package: &Package, id: &str) -> Terminal {
    let mut command = package.command("c2");
    command.args(["attach", id]);
    let mut terminal = Terminal::spawn(command, 24, 80).unwrap();
    terminal.wait_for_text("SIZE 24 80").unwrap();
    terminal
}

/// Exits `monitor` with its exit key, and waits for it.
fn leave(mut monitor: Terminal) {
    monitor.send("\x1dx").unwrap();
    assert_eq!(monitor.wait_exit().unwrap(), 0, "{}", monitor.screen());
}

/// Ends every session of `package` and waits until none is left.
fn finished(package: &Package) {
    finish(package);
    sessions_until(package, <[String]>::is_empty);
    package.assert_clean();
}

/// Selects `title` in `monitor` and waits until it takes keys
/// ([`ready`]).
fn controls(package: &Package, monitor: &mut Terminal, title: &str, text: &str) {
    enter(monitor, title);
    ready(package, monitor, title, text);
}

/// The [`watched`] session's own line for the size the monitor gives it:
/// the host of [`local_monitor`] less its top row.
const SIZED: &str = "SIZE 27 110";

/// Waits until `monitor` controls the [`watched`] session `title` and
/// keys typed now reach it. The session shows `text`, new to it, as live
/// output, so a restoration is applied; it shows its line for the
/// monitor's size, so the restoration the grant's resize brought is the
/// one applied; and the top row says Controlling, which it says only once
/// that restoration's Ready is accepted.
fn ready(package: &Package, monitor: &mut Terminal, title: &str, text: &str) {
    past_restoration(package, monitor, title, text);
    give_up::until(|gave_up| {
        let screen = monitor.screen();
        let top = screen.lines().next().unwrap_or_default();
        let controlling = top.starts_with(title) && top.contains("Controlling");
        if controlling && screen.contains(SIZED) {
            return Some(());
        }
        assert!(!gave_up, "{title} never ready:\n{screen}");
        None
    });
}

/// Types `keys` in `monitor` and waits until the [`watched`] session
/// `title` has received exactly `expected`. A failure shows what the
/// monitor showed.
fn types(package: &Package, monitor: &mut Terminal, keys: &str, (title, expected): (&str, &[u8])) {
    monitor.send(keys).unwrap();
    let path = package.isolation.home().join(format!("{title}.got"));
    give_up::until(|gave_up| {
        let got = fs::read(&path).unwrap_or_default();
        if got == expected {
            return Some(());
        }
        let got = got.escape_ascii().to_string();
        assert!(!gave_up, "{title} received {got:?}:\n{}", monitor.screen());
        None
    });
}

/// CTL-02 (Monitor): choosing Beta yields Alpha, which its daemon then
/// reports with no attachment and no controller, and keys reach only the
/// session shown. Choosing Alpha again takes control of it. Another client
/// then controls Beta and leaves it: choosing Beta takes control of it all
/// the same, because its user chose it (owner decision, 2026-12-22).
#[test]
fn ctl_02_switching_away_yields_and_choosing_again_takes_control() {
    let package = Package::new();
    let alpha = watched(&package, "Alpha");
    let beta = watched(&package, "Beta");
    let mut monitor = local_monitor(&package);
    controls(&package, &mut monitor, "Alpha", "one");
    types(&package, &mut monitor, "a", ("Alpha", b"a"));
    state_is(&package, &alpha, &controlled());

    controls(&package, &mut monitor, "Beta", "two");
    state_is(&package, &alpha, &free());
    state_is(&package, &beta, &controlled());
    types(&package, &mut monitor, "b", ("Beta", b"b"));

    controls(&package, &mut monitor, "Alpha", "three");
    state_is(&package, &alpha, &controlled());
    state_is(&package, &beta, &free());
    types(&package, &mut monitor, "c", ("Alpha", b"ac"));

    let mut other = attach(&package, &beta);
    support::detach(&mut other, &beta);
    state_is(&package, &beta, &free());
    controls(&package, &mut monitor, "Beta", "four");
    state_is(&package, &alpha, &free());
    state_is(&package, &beta, &controlled());
    types(&package, &mut monitor, "d", ("Beta", b"bd"));
    received_by(&package, "Alpha", b"ac");

    leave(monitor);
    finished(&package);
}

/// CTL-09 (Monitor): while another client controls the session the
/// monitor yielded, choosing it again takes control of it from that
/// client, as choosing any session does: the last takeover wins. The
/// other client shows that the session is viewed elsewhere, and the keys
/// go to the monitor's.
#[test]
fn ctl_09_choosing_a_session_another_client_controls_takes_control_of_it() {
    let package = Package::new();
    let alpha = watched(&package, "Alpha");
    watched(&package, "Beta");
    let mut monitor = local_monitor(&package);
    controls(&package, &mut monitor, "Alpha", "one");
    controls(&package, &mut monitor, "Beta", "two");
    state_is(&package, &alpha, &free());

    let mut other = attach(&package, &alpha);
    state_is(&package, &alpha, &controlled());
    controls(&package, &mut monitor, "Alpha", "three");
    shows(&mut other, VIEWED_ELSEWHERE);
    types(&package, &mut monitor, "m", ("Alpha", b"m"));

    support::detach(&mut other, &alpha);
    state_is(&package, &alpha, &controlled());
    leave(monitor);
    finished(&package);
}

/// Deletes the running session `title` in `monitor`: its row, the one
/// match of a search for it, is highlighted, the Delete key asks, and
/// Terminate and remove is confirmed. Returns once its row is gone, which
/// leaves only the search for it, and closes the drawer.
fn deletes(monitor: &mut Terminal, title: &str) {
    monitor.send("\x07").unwrap();
    monitor.send(title).unwrap();
    lists(monitor, &[&["Running", title]]);
    monitor.send("\x1b[B\x1b[3~").unwrap();
    shows(monitor, "Delete session");
    monitor.send("\t").unwrap();
    shows(monitor, "[ Terminate and remove ]");
    monitor.send("\r").unwrap();
    give_up::until(|gave_up| {
        let screen = monitor.screen();
        let listed = |row: &str| row.contains("Running") && row.contains(title);
        if !screen.contains("Delete session") && !screen.lines().any(listed) {
            return Some(());
        }
        assert!(!gave_up, "{title} never removed:\n{screen}");
        None
    });
    // A lone Escape is told from a sequence by the focus report after it.
    monitor.send("\x1b\x1b[I").unwrap();
}

/// CTL-02 (Monitor): when the row selected goes away the selection
/// falls to another session, which the monitor now shows, so it takes
/// control of it: of a session it yielded, and of one another client
/// controls, which then shows that the session is viewed elsewhere (owner
/// decision, 2026-12-22).
#[test]
fn ctl_02_a_selection_that_falls_to_a_session_takes_control_of_it() {
    let package = Package::new();
    let alpha = watched(&package, "Alpha");
    watched(&package, "Beta");
    let mut monitor = local_monitor(&package);
    controls(&package, &mut monitor, "Alpha", "one");
    controls(&package, &mut monitor, "Beta", "two");
    state_is(&package, &alpha, &free());
    deletes(&mut monitor, "Beta");
    ready(&package, &mut monitor, "Alpha", "three");
    state_is(&package, &alpha, &controlled());
    types(&package, &mut monitor, "a", ("Alpha", b"a"));

    watched(&package, "Gamma");
    controls(&package, &mut monitor, "Gamma", "four");
    state_is(&package, &alpha, &free());
    let mut other = attach(&package, &alpha);
    state_is(&package, &alpha, &controlled());
    deletes(&mut monitor, "Gamma");
    ready(&package, &mut monitor, "Alpha", "five");
    shows(&mut other, VIEWED_ELSEWHERE);
    types(&package, &mut monitor, "m", ("Alpha", b"am"));

    support::detach(&mut other, &alpha);
    state_is(&package, &alpha, &controlled());
    leave(monitor);
    finished(&package);
}

/// Whether `monitor`'s top row says it controls `title`.
fn controlling(monitor: &Terminal, title: &str) -> bool {
    let screen = monitor.screen();
    let top = screen.lines().next().unwrap_or_default();
    top.starts_with(title) && top.contains("Controlling")
}

/// CTL-09 (Monitor): two monitors show the same session. The one whose
/// user chose it last controls it. The other shows that the session is
/// viewed elsewhere and takes nothing back by itself, whatever the session
/// prints and whatever is typed: losing control to another client is never
/// a reason to take it back, so the two settle. The take-control key in
/// the monitor that lost it takes it again, and then that one keeps it.
#[test]
fn ctl_09_two_monitors_showing_one_session_settle() {
    let package = Package::new();
    let alpha = watched(&package, "Alpha");
    let both = json!({"lifecycle": "attached", "attachments": 2, "controlled": true});
    let mut first = local_monitor(&package);
    controls(&package, &mut first, "Alpha", "one");
    // Initial selection took Alpha first, so the Enter may still be on its
    // way; the key arrives only after it (`support::remote::settled`).
    types(&package, &mut first, "f", ("Alpha", b"f"));
    let mut second = local_monitor(&package);
    controls(&package, &mut second, "Alpha", "two");
    shows(&mut first, VIEWED_ELSEWHERE);
    state_is(&package, &alpha, &both);

    first.send("x").unwrap();
    types(&package, &mut second, "a", ("Alpha", b"fa"));
    past_restoration(&package, &mut second, "Alpha", "three");
    types(&package, &mut second, "b", ("Alpha", b"fab"));
    assert!(controlling(&second, "Alpha"), "{}", second.screen());
    let lost = first.screen();
    assert!(lost.contains(VIEWED_ELSEWHERE), "{lost}");
    assert!(!lost.contains("three"), "{lost}");

    first.send(TAKE_CONTROL).unwrap();
    ready(&package, &mut first, "Alpha", "four");
    shows(&mut second, VIEWED_ELSEWHERE);
    second.send("y").unwrap();
    types(&package, &mut first, "c", ("Alpha", b"fabc"));
    past_restoration(&package, &mut first, "Alpha", "five");
    types(&package, &mut first, "d", ("Alpha", b"fabcd"));
    assert!(controlling(&first, "Alpha"), "{}", first.screen());
    let lost = second.screen();
    assert!(lost.contains(VIEWED_ELSEWHERE), "{lost}");
    assert!(!lost.contains("five"), "{lost}");
    state_is(&package, &alpha, &both);

    leave(first);
    leave(second);
    finished(&package);
}

/// The process of session `id`'s daemon, from its metadata.
fn daemon_of(package: &Package, id: &str) -> Pid {
    let sessions = package.isolation.climon2_home().join("sessions");
    let metadata = fs::read(sessions.join(format!("{id}.pty"))).unwrap();
    let metadata: Value = serde_json::from_slice(&metadata).unwrap();
    Pid::from_raw(i32::try_from(metadata["daemon_pid"].as_i64().unwrap()).unwrap())
}

/// Stops `pid`, and returns once it no longer runs.
fn stopped(pid: Pid) {
    kill(pid, Signal::SIGSTOP).unwrap();
    give_up::wait_for("the process to stop", || {
        let output = Command::new("/bin/ps")
            .args(["-o", "stat=", "-p", &pid.to_string()])
            .output()
            .unwrap();
        let state = String::from_utf8_lossy(&output.stdout);
        state.trim().starts_with('T').then_some(())
    });
}

/// CTL-09 (Monitor, Fault), a switch away and back before the Yield is
/// answered: Alpha's daemon is stopped while the monitor leaves Alpha and
/// returns to it, so neither request is answered meanwhile. The monitor
/// holds nothing of Alpha at once: it shows no content of it and delivers
/// no key. Once the daemon runs again it serves the Yield, then the Take
/// control that follows its answer, and the monitor controls Alpha in a
/// new control period.
#[test]
fn ctl_09_a_switch_away_and_back_before_the_yield_is_answered_takes_control() {
    let package = Package::new();
    let alpha = watched(&package, "Alpha");
    watched(&package, "Beta");
    let mut monitor = local_monitor(&package);
    controls(&package, &mut monitor, "Alpha", "one");
    types(&package, &mut monitor, "a", ("Alpha", b"a"));

    let daemon = daemon_of(&package, &alpha);
    stopped(daemon);
    controls(&package, &mut monitor, "Beta", "two");
    enter(&mut monitor, "Alpha");
    give_up::wait_for("Alpha awaited, with none of its content", || {
        let screen = monitor.screen();
        (!screen.contains("one") && !screen.contains("two")).then_some(())
    });
    monitor.send("k").unwrap();
    kill(daemon, Signal::SIGCONT).unwrap();

    ready(&package, &mut monitor, "Alpha", "three");
    state_is(&package, &alpha, &controlled());
    types(&package, &mut monitor, "c", ("Alpha", b"ac"));
    leave(monitor);
    finished(&package);
}

/// CTL-09 with CTL-02 (Monitor, Fault), a switch away and back while
/// Alpha's client has no room for the Yield: Alpha's daemon is stopped, and
/// keys are typed until one is refused for want of room. Leaving Alpha then
/// yields nothing yet, so its daemon still counts the monitor as its
/// controller, and an Acquire from the controller would bring no
/// restoration. The user returns meanwhile. Once the daemon runs again the
/// Yield goes first and the Take control after its answer: the monitor
/// controls Alpha, and a key typed then reaches it, after those that had
/// room.
#[test]
fn ctl_09_a_switch_away_and_back_with_no_room_for_the_yield_takes_control() {
    let package = Package::new();
    let alpha = watched(&package, "Alpha");
    watched(&package, "Beta");
    let mut monitor = local_monitor(&package);
    controls(&package, &mut monitor, "Alpha", "one");
    types(&package, &mut monitor, "a", ("Alpha", b"a"));

    let daemon = daemon_of(&package, &alpha);
    stopped(daemon);
    give_up::wait_for("a key with no room", || {
        monitor.send("k").unwrap();
        monitor.screen().contains("Input not sent").then_some(())
    });
    controls(&package, &mut monitor, "Beta", "two");
    enter(&mut monitor, "Alpha");
    give_up::wait_for("Alpha awaited, with none of its content", || {
        let screen = monitor.screen();
        let top = screen.lines().next().unwrap_or_default();
        let awaited = top.starts_with("Alpha") && top.contains("Acquiring");
        (awaited && !screen.contains("one")).then_some(())
    });
    kill(daemon, Signal::SIGCONT).unwrap();

    ready(&package, &mut monitor, "Alpha", "three");
    state_is(&package, &alpha, &controlled());
    monitor.send("c").unwrap();
    let path = package.isolation.home().join("Alpha.got");
    let got = give_up::wait_for("the key typed last", || {
        fs::read(&path).ok().filter(|got| got.ends_with(b"c"))
    });
    let keys = got
        .strip_prefix(b"a")
        .and_then(|got| got.strip_suffix(b"c"));
    let keys = keys.expect("the first and the last key once each");
    assert!(!keys.is_empty() && keys.iter().all(|key| *key == b'k'));
    leave(monitor);
    finished(&package);
}

/// CTL-04 (Monitor): Promoted is controlled by another client, which then
/// detaches, so its daemon promotes the monitor's passive connection. The
/// monitor is showing Other, so it yields Promoted at once: its daemon
/// reports it with no attachment. Other keeps the selection and the keys.
/// Choosing Promoted later takes control of it, as choosing any session
/// does.
#[test]
fn ctl_04_a_promotion_for_a_session_not_shown_is_yielded_at_once() {
    let package = Package::new();
    watched(&package, "Other");
    let promoted = watched(&package, "Promoted");
    let mut monitor = local_monitor(&package);
    controls(&package, &mut monitor, "Other", "one");
    let mut client = attach(&package, &promoted);
    past_restoration(&package, &mut client, "Promoted", "LIVE-attach");
    state_is(&package, &promoted, &controlled());

    support::detach(&mut client, &promoted);
    state_is(&package, &promoted, &free());
    types(&package, &mut monitor, "o", ("Other", b"o"));

    controls(&package, &mut monitor, "Promoted", "two");
    state_is(&package, &promoted, &controlled());
    types(&package, &mut monitor, "p", ("Promoted", b"p"));
    received_by(&package, "Other", b"o");
    leave(monitor);
    finished(&package);
}

/// CTL-08 (Monitor): the monitor is the only attachment of an ordinary
/// session and then of a kept one. Each, once left, runs on with no
/// attachment and no controller, and its row still follows its status.
/// The monitor's exit ends neither.
#[test]
fn ctl_08_a_session_left_with_no_attachment_runs_on_and_outlives_the_monitor() {
    let package = Package::new();
    let plain = ordinary(&package, "Plain");
    let stays = watched(&package, "Stays");
    let mut monitor = local_monitor(&package);
    controls(&package, &mut monitor, "Plain", "one");
    state_is(&package, &plain, &controlled());
    controls(&package, &mut monitor, "Stays", "two");
    state_is(&package, &plain, &free());

    support::remote::report_state(&package, "Plain", "blocked:kind=question");
    monitor.send("\x07").unwrap();
    monitor.send("Plain").unwrap();
    lists(&mut monitor, &[&["Needs attention", "Plain"]]);
    monitor.send("\x1b[B").unwrap();
    monitor.send("\r").unwrap();
    ready(&package, &mut monitor, "Plain", "three");
    state_is(&package, &plain, &controlled());
    state_is(&package, &stays, &free());
    controls(&package, &mut monitor, "Stays", "four");
    state_is(&package, &plain, &free());
    leave(monitor);
    sessions_until(&package, |sessions| sessions.len() == 2);
    state_is(&package, &plain, &free());
    let mut client = attach(&package, &plain);
    past_restoration(&package, &mut client, "Plain", "five");
    support::detach(&mut client, &plain);
    finished(&package);
}

/// A kept session that shows `RUNS` on its second row, as the read-only
/// history tab covers the first, and once `$HOME/<name>` exists shows
/// `LATER` on its next row and ends.
fn ending(package: &Package, title: &str, name: &str) -> String {
    let script = format!(
        "printf '\\033]7501;state=working\\033\\\\'; printf '\\033]2;{title}\\007\\r\\nRUNS'; \
         until [ -e \"$HOME/{name}\" ]; do sleep 0.05; done; printf '\\r\\nLATER'"
    );
    kept(package, &script)
}

/// Finds the ended session `title` in the session finder and chooses it.
fn chooses_ended(monitor: &mut Terminal, title: &str) {
    monitor.send("\x07").unwrap();
    monitor.send(title).unwrap();
    lists(monitor, &[&["Succeeded", title]]);
    monitor.send("\x1b[B").unwrap();
    monitor.send("\r").unwrap();
    // The centred drawer leaves some of the session's text in sight.
    support::drawer::wait_closed(monitor);
}

/// The session that initial selection took, of those titled `titles`: it
/// shows in the top row.
fn first_shown<'a>(monitor: &Terminal, titles: &[&'a str]) -> &'a str {
    give_up::wait_for("initial selection", || {
        let screen = monitor.screen();
        let top = screen.lines().next().unwrap_or_default();
        titles.iter().copied().find(|title| top.starts_with(title))
    })
}

/// CTL-09 (Monitor, #1913): a session whose command ends while the
/// monitor has yielded it shows its outcome and its last screen, with what
/// it printed after the yield, read-only as any ended session's. A session
/// the monitor never controlled, which ends with it, shows its outcome and
/// no terminal content.
///
/// Initial selection takes control of one session, whichever comes first
/// in row order. Left and Right are alike, so if it took one of them, that
/// is the one shown and yielded, and the other is the one never controlled.
#[test]
fn ctl_09_a_session_that_ends_while_yielded_shows_its_outcome_and_last_screen() {
    let package = Package::new();
    let left = ending(&package, "Left", "end");
    let right = ending(&package, "Right", "end");
    watched(&package, "Beta");
    let mut monitor = local_monitor(&package);
    let first = first_shown(&monitor, &["Left", "Right", "Beta"]);
    let [(yielded, ends), (untouched, never)] = if first == "Right" {
        [("Right", right), ("Left", left)]
    } else {
        [("Left", left), ("Right", right)]
    };
    enter(&mut monitor, yielded);
    shows(&mut monitor, "RUNS");
    state_is(&package, &ends, &controlled());
    controls(&package, &mut monitor, "Beta", "two");
    state_is(&package, &ends, &free());
    state_is(&package, &never, &free());

    fs::write(package.isolation.home().join("end"), b"").unwrap();
    sessions_until(&package, |sessions| sessions.len() == 1);
    chooses_ended(&mut monitor, yielded);
    shows(&mut monitor, "LATER");
    let screen = monitor.screen();
    assert!(screen.contains("RUNS"), "{screen}");
    assert!(!screen.contains(NO_CONTENT), "{screen}");

    chooses_ended(&mut monitor, untouched);
    shows(&mut monitor, NO_CONTENT);
    let screen = monitor.screen();
    assert!(
        !screen.contains("RUNS") && !screen.contains("LATER"),
        "{screen}"
    );
    leave(monitor);
    finished(&package);
}

/// CTL-10 (Monitor, Fault; test build only): Alpha's daemon withholds
/// `yield-v1`. Choosing Beta leaves Alpha controlled by the monitor in the
/// background, as before ADR 0019, and choosing Alpha again shows it with
/// the control it kept. Promoted, withheld too, is promoted to the monitor
/// while it is not shown, and stays controlled in the background.
#[test]
fn ctl_10_a_daemon_without_the_family_keeps_control_in_the_background() {
    if support::library::archive() {
        return;
    }
    let package = Package::new();
    let alpha = watched_without(&package, "Alpha", Path::new(YIELD));
    let promoted = watched_without(&package, "Promoted", Path::new(YIELD));
    let beta = watched(&package, "Beta");
    let mut monitor = local_monitor(&package);
    controls(&package, &mut monitor, "Alpha", "one");
    controls(&package, &mut monitor, "Beta", "two");
    state_is(&package, &alpha, &controlled());
    state_is(&package, &beta, &controlled());

    let mut client = attach(&package, &promoted);
    past_restoration(&package, &mut client, "Promoted", "LIVE-attach");
    support::detach(&mut client, &promoted);
    state_is(&package, &promoted, &controlled());

    controls(&package, &mut monitor, "Alpha", "three");
    state_is(&package, &alpha, &controlled());
    state_is(&package, &beta, &free());
    types(&package, &mut monitor, "a", ("Alpha", b"a"));
    controls(&package, &mut monitor, "Promoted", "four");
    state_is(&package, &alpha, &controlled());
    leave(monitor);
    finished(&package);
}
