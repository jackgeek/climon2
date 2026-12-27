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
//! that poses as one: `climon2-blanket pose` on macOS and Linux, and on
//! Windows this test binary, run once more.

#[cfg(unix)]
#[allow(dead_code)]
mod support;
#[cfg(windows)]
#[allow(dead_code)]
#[path = "windows/mod.rs"]
mod support;

use climon2_test_term::{
    blanket,
    web::{STOP, WebMonitor},
};
use std::{
    fs,
    io::Write as _,
    panic::{AssertUnwindSafe, catch_unwind},
    path::{Path, PathBuf},
};
use support::{
    Package,
    remote::{finish, watched, watched_named},
    web::{c2, pair, started},
};

#[cfg(windows)]
climon2_test_term::console_interrupter!();
#[cfg(windows)]
climon2_test_term::outside_relay!();
#[cfg(windows)]
climon2_test_term::session_program!(support::programs::run);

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
    #[cfg(unix)]
    let pose = {
        let blanket = climon2_test_term::bin_path("climon2-blanket");
        let mut pose = package.isolation.command(blanket);
        pose.args(["pose", printed, address]);
        pose
    };
    #[cfg(windows)]
    let pose = windows::pose(package, printed, address);
    WebMonitor::start(&package.isolation, &pose).expect("the stand-in poses")
}

/// Lets others than its user at what is at `path`, as the mode `loose` does
/// on macOS and Linux. Gives why the scenario then fails.
#[cfg(unix)]
fn loosened(path: &Path, loose: u32) -> String {
    set(path, loose);
    format!(
        "the web monitor keeps what is not its user's alone: {} has mode {loose:o}, which \
         lets others than its user in",
        path.display()
    )
}
#[cfg(windows)]
use windows::loosened;

/// Makes what is at `path` its user's alone again, as the mode `was` does on
/// macOS and Linux.
#[cfg(unix)]
fn set(path: &Path, was: u32) {
    use std::os::unix::fs::PermissionsExt as _;
    fs::set_permissions(path, fs::Permissions::from_mode(was)).unwrap();
}
#[cfg(windows)]
use windows::set;

/// A file at `path` with `text`, as the web monitor makes its own.
fn keeps(path: &Path, text: &str) {
    let mut file = climon2_platform::private::create_private_file(path).unwrap();
    file.write_all(text.as_bytes()).unwrap();
}

/// A scenario that pairs a browser, signs in and looks at a session ends
/// well, with every check made: the web monitor holds the browser's
/// connection and its own listeners, its home holds the session's title
/// where the session's daemon keeps it, and neither the pairing code nor
/// the title is anywhere else.
#[test]
fn a_scenario_that_leaves_nothing_behind_ends_well() {
    if climon2_test_term::rerun_outside() {
        return;
    }
    let package = Package::new();
    let title = "Quillfeather";
    watched_named(&package, title);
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
    web.stopped();
    finish(&package);
}

/// The search of the home: a pairing code that the run used, written to
/// the web monitor's log, fails the scenario when its home ends.
#[test]
fn a_secret_in_a_log_fails_the_scenario() {
    if climon2_test_term::rerun_outside() {
        return;
    }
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
    if climon2_test_term::rerun_outside() {
        return;
    }
    let package = Package::new();
    let title = "Marrowfield";
    watched(&package, title);
    let web = started(&package, "");
    let file = package
        .isolation
        .climon2_home()
        .join("web")
        .join("recent.json");
    // As the web monitor keeps a file, which the harness checks first.
    keeps(&file, &format!("{{\"title\":\"{title}\"}}"));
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
    if climon2_test_term::rerun_outside() {
        return;
    }
    let package = Package::new();
    blanket::web::pairing_code("W3RT 9PLK");
    blanket::web::session_text("Tanglewood");
    for (printed, what) in [
        ("c2 web: pairing code W3RT 9PLK", "a pairing code"),
        ("c2 web: showing Tanglewood", "session text"),
    ] {
        let said = format!("{what} the run used is in the web monitor's terminal output");
        let stopped = posed(&package, printed, "127.0.0.1:0");
        assert_eq!(fails(|| drop(stopped.stop(STOP.0))), said);
        let left = posed(&package, printed, "127.0.0.1:0");
        assert_eq!(fails(|| drop(left)), said);
    }
    let clean = posed(&package, "c2 web: listening", "127.0.0.1:0");
    let stopped = clean.stop(STOP.0);
    let said = String::from_utf8(stopped.stdout).unwrap();
    // The test binary that poses on Windows says that it runs a test too.
    #[cfg(windows)]
    let said = said
        .lines()
        .rfind(|line| line.starts_with("c2 web"))
        .unwrap();
    assert_eq!(said.trim_end(), "c2 web: listening");
}

/// One origin: a web monitor that holds a socket which reaches beyond the
/// machine fails the scenario, when it is stopped and when the test leaves
/// it running.
#[test]
fn a_web_monitor_that_reaches_beyond_the_machine_fails_the_scenario() {
    if climon2_test_term::rerun_outside() {
        return;
    }
    let package = Package::new();
    for address in ["0.0.0.0:0", "127.0.0.1:0"] {
        let stopped = posed(&package, "c2 web: listening", address);
        let left = posed(&package, "c2 web: listening", address);
        if address == "127.0.0.1:0" {
            stopped.stop(STOP.0);
            drop(left);
            continue;
        }
        let said = |port: u16| {
            format!(
                "the web monitor holds a socket at 0.0.0.0:{port}, which is not a loopback address"
            )
        };
        let port = stopped.port();
        assert_eq!(fails(|| drop(stopped.stop(STOP.0))), said(port));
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
    if climon2_test_term::rerun_outside() {
        return;
    }
    let package = Package::new();
    let home = package.isolation.climon2_home();
    let web = started(&package, "");
    pair(&package, &web, "Phone");
    let socket = web.state().socket.clone();
    let log = web.log_file();
    // A file that the web monitor is not known to keep, made as it makes
    // its own: nothing is wrong with it yet.
    let later = home.join("web").join("later.json");
    keeps(&later, "{}");
    web.check_kept();
    web.stopped();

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
        let said = loosened(&place, loose);
        assert_eq!(fails(|| drop(stopped.stop(STOP.0))), said);
        set(&place, was);
        let left = WebMonitor::start(&package.isolation, &c2(&package, &["web"])).unwrap();
        let said = loosened(&place, loose);
        assert_eq!(fails(|| drop(left)), said);
        set(&place, was);
    }
    // The socket itself, while its web monitor runs. On Windows it has the
    // access list of its folder, and no tool of the system's changes it.
    #[cfg(unix)]
    {
        let web = WebMonitor::start(&package.isolation, &c2(&package, &["web"])).unwrap();
        let socket = web.state().socket.clone();
        let said = loosened(&socket, 0o770);
        assert_eq!(fails(|| drop(web)), said);
    }
}

/// What these tests need of their own on Windows.
#[cfg(windows)]
mod windows {
    use super::{Package, keeps};
    use climon2_platform::private;
    use climon2_test_term::{
        fixture_args,
        web::{Kept, state_file},
    };
    use portable_pty::CommandBuilder;
    use std::{
        env, fs,
        net::TcpListener,
        path::{Path, PathBuf},
        process::Command,
        thread,
    };

    /// Set in the copies of this test binary that pose: what to print, and
    /// where to listen.
    const PRINTS: &str = "CLIMON2_TEST_POSE_PRINTS";
    const LISTENS: &str = "CLIMON2_TEST_POSE_LISTENS";
    /// Set in the one that is the web monitor, and not its launcher.
    const SERVES: &str = "CLIMON2_TEST_POSE_SERVES";

    /// The command that poses as a web monitor in `package`'s home.
    pub fn pose(package: &Package, printed: &str, address: &str) -> CommandBuilder {
        let mut pose = package.isolation.command(env::current_exe().unwrap());
        pose.args(fixture_args("windows::poses"));
        pose.env(PRINTS, printed);
        pose.env(LISTENS, address);
        pose
    }

    /// In a copy that [`pose`] started: a launcher, which starts the web
    /// monitor and waits for it, as the packaged one does. Run as an ordinary
    /// test it does nothing.
    #[test]
    fn poses() {
        let (Ok(printed), Ok(address)) = (env::var(PRINTS), env::var(LISTENS)) else {
            return;
        };
        if env::var_os(SERVES).is_none() {
            let mut web = Command::new(env::current_exe().unwrap());
            web.args(env::args_os().skip(1)).env(SERVES, "1");
            let ended = web.status().unwrap();
            std::process::exit(ended.code().unwrap());
        }
        let listener = TcpListener::bind(address).unwrap();
        let home = PathBuf::from(env::var_os("CLIMON2_HOME").unwrap());
        let file = state_file(&home);
        private::private_directory(file.parent().unwrap()).unwrap();
        let _ = fs::remove_file(&file);
        println!("{printed}");
        let state = serde_json::json!({
            "addresses": [],
            "pid": std::process::id(),
            "port": listener.local_addr().unwrap().port(),
            "since": 0,
            "socket": "",
            "started": 0,
            "version": "",
        });
        keeps(&file, &state.to_string());
        loop {
            thread::park();
        }
    }

    /// Lets everyone read what is at `path`. Gives why the scenario then
    /// fails.
    pub fn loosened(path: &Path, _mode: u32) -> String {
        icacls(path, &["/grant", "*S-1-1-0:R"]);
        let kept = Kept::at(path).unwrap();
        let exposed = kept.exposed().expect("everyone may read it");
        assert!(exposed.contains(";;;WD)"), "{exposed}");
        format!("the web monitor keeps what is not its user's alone: {exposed}")
    }

    /// Makes what is at `path` its user's alone again. The system's own tool
    /// takes a user off an access list but leaves the list marked, so the
    /// file or the folder is made anew, with what it held.
    pub fn set(path: &Path, _mode: u32) {
        if path.is_dir() {
            let aside = path.with_extension("aside");
            fs::rename(path, &aside).unwrap();
            private::private_directory(path).unwrap();
            for held in fs::read_dir(&aside).unwrap() {
                let held = held.unwrap();
                fs::rename(held.path(), path.join(held.file_name())).unwrap();
            }
            fs::remove_dir(aside).unwrap();
        } else {
            let held = fs::read_to_string(path).unwrap();
            fs::remove_file(path).unwrap();
            keeps(path, &held);
        }
        assert_eq!(Kept::at(path).unwrap().exposed(), None);
    }

    fn icacls(path: &Path, change: &[&str]) {
        let done = Command::new("icacls.exe").arg(path).args(change).output();
        let done = done.expect("icacls runs");
        assert!(done.status.success(), "{done:?}");
    }
}
