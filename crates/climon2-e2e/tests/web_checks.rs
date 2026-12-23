//! #1335 (spec #1300, Testing Decisions): the two blanket checks that the
//! harness makes after every Web scenario, whatever it was about, and the
//! third, which #1365 added at this layer: all that a web monitor keeps is
//! its user's alone. No scenario calls them: a web monitor's ending and
//! its home's ending make them. Each test here leaves a secret, a piece of
//! session text, a socket that reaches beyond the machine or a file that
//! others may open where the check must find it, and the scenario's
//! ending must fail, saying where it was.
//!
//! What the packaged web monitor cannot be made to do, a stand-in does
//! that poses as one (`climon2-blanket pose`).
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use climon2_test_term::{bin_path, blanket, web::WebMonitor};
use nix::sys::signal::Signal;
use std::{
    fs,
    os::unix::fs::PermissionsExt,
    panic::{AssertUnwindSafe, catch_unwind},
    path::{Path, PathBuf},
};
use support::{
    Package,
    remote::{finish, watched},
    web::{c2, pair, started},
};

/// What the ending `end` of a scenario fails with.
fn fails(end: impl FnOnce()) -> String {
    let failure = catch_unwind(AssertUnwindSafe(end)).expect_err("the scenario's ending fails");
    let said = failure.downcast_ref::<String>().cloned();
    said.unwrap_or_else(|| (*failure.downcast_ref::<&str>().expect("a message")).to_owned())
}

/// Every file of the folder `folder`, at any depth.
fn files(folder: &Path) -> Vec<PathBuf> {
    let entries = fs::read_dir(folder).into_iter().flatten();
    entries
        .flat_map(|entry| {
            let path = entry.unwrap().path();
            if path.is_dir() {
                files(&path)
            } else {
                vec![path]
            }
        })
        .collect()
}

/// A stand-in for a web monitor in `package`'s home that prints `printed`
/// and listens at `address`.
fn posed(package: &Package, printed: &str, address: &str) -> WebMonitor {
    let mut pose = package.isolation.command(bin_path("climon2-blanket"));
    pose.args(["pose", printed, address]);
    WebMonitor::start(&package.isolation, &pose).expect("the stand-in poses")
}

/// A scenario that pairs a browser, signs in and looks at a session ends
/// well, with every check made: the web monitor holds the browser's
/// connection and its own listeners, its home holds the session's title
/// where the session's daemon keeps it, and neither the pairing code nor
/// the title is anywhere else.
#[test]
fn a_scenario_that_leaves_nothing_behind_ends_well() {
    let package = Package::new();
    let title = "Quillfeather";
    watched(&package, title);
    let web = started(&package, "");
    let browser = pair(&package, &web, "Phone");
    // A web view's connection, which the web monitor holds as it is checked.
    let _view = browser.view();
    let home = package.isolation.climon2_home();
    let kept: Vec<_> = files(&home.join("sessions"))
        .into_iter()
        .filter(|file| {
            fs::read(file).is_ok_and(|bytes| {
                bytes
                    .windows(title.len())
                    .any(|held| held == title.as_bytes())
            })
        })
        .collect();
    assert!(!kept.is_empty(), "the session's own files hold its title");
    assert!(blanket::web::ran_in(&home));

    web.check_contacts();
    let stopped = web.stop(Signal::SIGTERM);
    assert_eq!(stopped.status.code(), Some(143), "{stopped:?}");
    finish(&package);
}

/// The search of the home: a pairing code that the run used, written to
/// the web monitor's log, fails the scenario when its home ends.
#[test]
fn a_secret_in_a_log_fails_the_scenario() {
    let package = Package::new();
    let web = started(&package, "");
    let log = web.log_file();
    pair(&package, &web, "Phone");
    let code = "K7QM 2XHD";
    blanket::web::pairing_code(code);
    let mut logged = fs::read_to_string(&log).unwrap();
    logged.push_str("2030-01-01T12:00:00Z INFO pairing code k7qm2xhd entered\n");
    fs::write(&log, logged).unwrap();
    drop(web);

    let failure = fails(|| drop(package));
    let place = format!("a pairing code the run used is in {}", log.display());
    assert_eq!(failure, place);
}

/// The search of the home: a session's title in a file of the home that is
/// not the session's own fails the scenario.
#[test]
fn session_text_in_a_file_of_the_home_fails_the_scenario() {
    let package = Package::new();
    let title = "Marrowfield";
    watched(&package, title);
    let web = started(&package, "");
    let file = package.isolation.climon2_home().join("web/recent.json");
    fs::write(&file, format!("{{\"title\":\"{title}\"}}")).unwrap();
    // As the web monitor keeps a file, which the harness checks first.
    fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).unwrap();
    drop(web);
    finish(&package);

    let failure = fails(|| drop(package));
    let place = format!("session text the run used is in {}", file.display());
    assert_eq!(failure, place);
}

/// The search of the terminal output: a web monitor that printed a secret
/// or a session's text fails the scenario, when it is stopped and when the
/// test leaves it running.
#[test]
fn a_secret_or_session_text_in_the_terminal_output_fails_the_scenario() {
    let package = Package::new();
    blanket::web::pairing_code("W3RT 9PLK");
    blanket::web::session_text("Tanglewood");
    for (printed, what) in [
        ("c2 web: pairing code W3RT 9PLK", "a pairing code"),
        ("c2 web: showing Tanglewood", "session text"),
    ] {
        let said = format!("{what} the run used is in the web monitor's terminal output");
        let stopped = posed(&package, printed, "127.0.0.1:0");
        assert_eq!(fails(|| drop(stopped.stop(Signal::SIGTERM))), said);
        let left = posed(&package, printed, "127.0.0.1:0");
        assert_eq!(fails(|| drop(left)), said);
    }
    let clean = posed(&package, "c2 web: listening", "127.0.0.1:0");
    let stopped = clean.stop(Signal::SIGTERM);
    assert_eq!(stopped.stdout, b"c2 web: listening\n");
}

/// One origin: a web monitor that holds a socket which reaches beyond the
/// machine fails the scenario, when it is stopped and when the test leaves
/// it running.
#[test]
fn a_web_monitor_that_reaches_beyond_the_machine_fails_the_scenario() {
    let package = Package::new();
    for address in ["0.0.0.0:0", "127.0.0.1:0"] {
        let stopped = posed(&package, "c2 web: listening", address);
        let left = posed(&package, "c2 web: listening", address);
        if address == "127.0.0.1:0" {
            stopped.stop(Signal::SIGTERM);
            drop(left);
            continue;
        }
        let said = |port: u16| {
            format!(
                "the web monitor holds a socket at 0.0.0.0:{port}, which is not a loopback address"
            )
        };
        let port = stopped.port();
        assert_eq!(fails(|| drop(stopped.stop(Signal::SIGTERM))), said(port));
        let port = left.port();
        assert_eq!(fails(|| drop(left)), said(port));
    }
}

/// The user's alone (#1365; WREV-07, WCMD-07): a web monitor that keeps a
/// file, a folder or its command socket's folder with any permission for
/// others than its user fails the scenario, when it is stopped and when
/// the test leaves it running, and the failure names what it was. The
/// file is found by listing, so one that no scenario knows of fails it
/// too.
#[test]
fn what_others_than_the_user_may_open_fails_the_scenario() {
    let package = Package::new();
    let home = package.isolation.climon2_home();
    let set = |path: &Path, mode: u32| {
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
    };
    let said = |path: &Path, mode: u32| {
        format!(
            "the web monitor keeps what is not its user's alone: {} has mode {mode:o}, which \
             lets others than its user in",
            path.display()
        )
    };
    let web = started(&package, "");
    pair(&package, &web, "Phone");
    let socket = web.state().socket.clone();
    let log = web.log_file();
    // A file that the web monitor is not known to keep, made as it makes
    // its own: nothing is wrong with it yet.
    let later = home.join("web/later.json");
    fs::write(&later, "{}").unwrap();
    set(&later, 0o600);
    web.check_kept();
    web.stop(Signal::SIGTERM);

    for (place, was, loose) in [
        (home.join("web"), 0o700, 0o750),
        (home.join("web/browsers.json"), 0o600, 0o604),
        (home.join("web/browsers.lock"), 0o600, 0o620),
        (home.join("web/web.lock"), 0o600, 0o640),
        (later, 0o600, 0o644),
        (log, 0o600, 0o640),
        (socket.parent().unwrap().to_owned(), 0o700, 0o701),
    ] {
        // The folder is as it must be while the web monitor starts.
        let stopped = WebMonitor::start(&package.isolation, &c2(&package, &["web"])).unwrap();
        set(&place, loose);
        assert_eq!(
            fails(|| drop(stopped.stop(Signal::SIGTERM))),
            said(&place, loose)
        );
        set(&place, was);
        let left = WebMonitor::start(&package.isolation, &c2(&package, &["web"])).unwrap();
        set(&place, loose);
        assert_eq!(fails(|| drop(left)), said(&place, loose));
        set(&place, was);
    }
    // The socket itself, while its web monitor runs.
    let web = WebMonitor::start(&package.isolation, &c2(&package, &["web"])).unwrap();
    let socket = web.state().socket.clone();
    set(&socket, 0o770);
    assert_eq!(fails(|| drop(web)), said(&socket, 0o770));
}
