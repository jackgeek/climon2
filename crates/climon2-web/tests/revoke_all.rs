//! #1357 (spec #1300): `revoke --all` of the web monitor's executable, run
//! as a program in a test home beside a web monitor that the test itself
//! started and holds. The scenarios (WREV-02, WCMD-05 and WCMD-06 of the
//! acceptance documents) run through `c2 web` in a package
//! (`climon2-e2e`, `tests/web_revoke_all.rs`); these tests hold the
//! executable's own promises: what it removes, when it stops a web
//! monitor, its exit statuses and what it prints. Every expectation is
//! written from resolution #1142, items 14 and 15.
//!
//! The one process a test here lets the command stop is the web monitor
//! that this test started, in this test's own home.
#![cfg(unix)]

#[allow(dead_code)]
mod installed;

use climon2_test_term::{Isolation, give_up, web::WebMonitor};
use installed::WEB;
use nix::sys::signal::Signal;
use std::{
    fs,
    os::unix::{fs::PermissionsExt, process::ExitStatusExt},
    path::{Path, PathBuf},
    process::Output,
    thread,
};

/// The files the command removes from a home's `web` folder.
const REMOVED: [&str; 4] = [
    "browsers.json",
    "passkeys.json",
    "subscriptions.json",
    "notification.key",
];

const SAID_REMOVED: &str = "Every paired browser is revoked. Every passkey and notification \
                            subscription is removed, and the notification key with them.\n";

/// A web monitor in `home`, on a free port.
fn started(home: &Isolation) -> WebMonitor {
    let config = |port: u16| format!("[web]\nport = {port}\n");
    WebMonitor::start_on_free_port(home, &home.command(&*WEB), config)
        .unwrap_or_else(|refused| panic!("the web monitor did not start: {refused:?}"))
}

/// What the executable left when it ran with `args` in `home`, with `env`
/// set, and ended without serving.
fn ran(home: &Isolation, args: &[&str], env: &[(&str, &Path)]) -> Output {
    let mut command = home.command(&*WEB);
    command.args(args);
    for (name, value) in env {
        command.env(name, value);
    }
    match WebMonitor::start(home, &command) {
        Ok(_) => panic!("a web monitor started"),
        Err(ended) => ended,
    }
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8(bytes.to_vec()).unwrap()
}

/// The home's `web` folder, with every file the command removes in it,
/// and the web preferences file beside it.
fn filled(home: &Isolation) -> PathBuf {
    let folder = home.climon2_home().join("web");
    fs::create_dir_all(&folder).unwrap();
    // As the web monitor makes it: for its user alone.
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o700)).unwrap();
    for file in REMOVED {
        let file = folder.join(file);
        fs::write(&file, "{}").unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).unwrap();
    }
    fs::write(home.climon2_home().join("web-preferences.toml"), "").unwrap();
    folder
}

/// Which of the files the command removes are in `folder`.
fn left(folder: &Path) -> Vec<&'static str> {
    let there = REMOVED
        .into_iter()
        .filter(|file| folder.join(file).exists());
    there.collect()
}

/// Moves the clock of a command, in `file`, to `millis` past its start.
fn move_to(file: &Path, millis: u64) {
    let written = file.with_extension("new");
    fs::write(&written, millis.to_string()).expect("write the clock");
    fs::rename(&written, file).expect("replace the clock");
}

/// Waits until the command whose clock is in `file` has ended a wait at
/// `millis` and waits on.
fn waits_at(file: &Path, millis: u64) {
    let acknowledged = PathBuf::from(format!("{}.ack", file.display()));
    let what = format!("the command to wait on at {millis} ms");
    give_up::wait_for(&what, || {
        let read = fs::read_to_string(&acknowledged).ok();
        (read == Some(millis.to_string())).then_some(())
    });
}

/// With no web monitor, by the verb's name or its shortcut, the files are
/// removed and nothing else is,
/// the command says so and succeeds. In a home with nothing to remove it
/// does the same. A name beside `--all` is a usage error that removes
/// nothing.
#[test]
fn revoke_all_removes_the_files_with_no_web_monitor() {
    let home = Isolation::new();
    let said = format!("{SAID_REMOVED}No web monitor is running.\n");
    for args in [["revoke", "--all"], ["r", "--all"]] {
        let folder = filled(&home);
        let done = ran(&home, &args, &[]);
        assert_eq!(done.status.code(), Some(0), "{args:?}: {done:?}");
        assert_eq!(text(&done.stdout), said, "{args:?}");
        assert_eq!(text(&done.stderr), "", "{args:?}");
        assert_eq!(left(&folder), [] as [&str; 0], "{args:?}");
        assert!(home.climon2_home().join("web-preferences.toml").exists());
    }
    let again = ran(&home, &["revoke", "--all"], &[]);
    assert_eq!(again.status.code(), Some(0), "{again:?}");
    assert_eq!(text(&again.stdout), said);

    let folder = filled(&home);
    let refused = ran(&home, &["revoke", "--all", "Phone"], &[]);
    assert_eq!(refused.status.code(), Some(2), "{refused:?}");
    assert_eq!(left(&folder), REMOVED);
}

/// WCMD-05 (C14-15): a web monitor that is kept from answering is not
/// stopped at 4,999 ms on the command's clock, which the test moves, and
/// is killed at 5,000 ms. The files are gone before the command waits at
/// all. The command names the process it killed, says that a session it
/// controlled may have ended with it, and succeeds. Run again, it finds
/// no web monitor, and a new web monitor starts in the home.
#[test]
fn revoke_all_kills_a_web_monitor_that_does_not_confirm_at_5_seconds_and_not_before() {
    let home = Isolation::new();
    let mut web = started(&home);
    let folder = filled(&home);
    let scratch = tempfile::tempdir().unwrap();
    let clock = scratch.path().join("clock");
    move_to(&clock, 0);
    web.signal(Signal::SIGSTOP);
    let hook = [("CLIMON2_WEB_CLOCK", clock.as_path())];
    let done = thread::scope(|scope| {
        let command = scope.spawn(|| ran(&home, &["revoke", "--all"], &hook));
        waits_at(&clock, 0);
        assert_eq!(left(&folder), [] as [&str; 0], "the files go first");
        move_to(&clock, 4_999);
        waits_at(&clock, 4_999);
        assert!(web.runs(), "not before the 5 seconds are over");
        move_to(&clock, 5_000);
        command.join().expect("the command")
    });
    let pid = web.pid();
    assert_eq!(done.status.code(), Some(0), "{done:?}");
    assert_eq!(
        text(&done.stdout),
        format!(
            "{SAID_REMOVED}The web monitor did not confirm, so its process ({pid}) was killed. \
             A session that it controlled may have ended with it.\n"
        )
    );
    assert_eq!(text(&done.stderr), "");
    let ended = web.ended();
    assert_eq!(ended.status.signal(), Some(Signal::SIGKILL as i32));
    assert!(home.climon2_home().join("web-preferences.toml").exists());

    let again = ran(&home, &["revoke", "--all"], &[]);
    assert_eq!(again.status.code(), Some(0), "{again:?}");
    assert_eq!(
        text(&again.stdout),
        format!("{SAID_REMOVED}No web monitor is running.\n")
    );
    let next = started(&home);
    assert_eq!(next.stop(Signal::SIGTERM).status.code(), Some(143));
}

/// WCMD-06 (W12): a command that states another build than the web
/// monitor's has its `revoke --all` confirmed, and the web monitor runs
/// on: it is not stopped for being another version. Its `list` is
/// refused, naming the version that runs.
#[test]
fn revoke_all_from_another_build_is_confirmed_and_stops_nothing() {
    let home = Isolation::new();
    let mut web = started(&home);
    let folder = filled(&home);
    let other = [("CLIMON2_WEB_COMMAND_BUILD", Path::new("fedcba9876543210"))];
    let done = ran(&home, &["revoke", "--all"], &other);
    assert_eq!(done.status.code(), Some(0), "{done:?}");
    assert_eq!(
        text(&done.stdout),
        format!(
            "{SAID_REMOVED}The web monitor closed every web view and ended any pairing code.\n"
        )
    );
    assert_eq!(text(&done.stderr), "");
    assert_eq!(left(&folder), [] as [&str; 0]);
    assert!(web.runs());

    let listed = ran(&home, &["list"], &other);
    assert_eq!(listed.status.code(), Some(125), "{listed:?}");
    let version = env!("CARGO_PKG_VERSION");
    let refusal = text(&listed.stderr);
    let names = format!("the web monitor that runs is version \"{version}\" of climon2");
    assert!(refusal.contains(&names), "{refusal}");
    assert!(web.runs());
    assert_eq!(web.stop(Signal::SIGTERM).status.code(), Some(143));
}
