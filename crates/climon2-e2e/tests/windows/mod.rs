//! What the Web layer's scenarios share on Windows (#1433), under the names
//! they use on macOS and Linux (`tests/support/mod.rs`), so that each
//! scenario is written once. The rest of the suites has its Windows forms
//! in `climon2-cli/tests`.
use climon2_test_term::{
    Isolation, Package as Product, SESSION_PROGRAM, Terminal, hook_clock::StillClock,
    process_command,
};
use portable_pty::CommandBuilder;
use serde_json::Value;
use std::{
    cell::RefCell,
    env, fs, io,
    path::{Path, PathBuf},
    process::{Output, Stdio},
    sync::{Arc, Mutex, Weak},
};

/// The Web layer: the file that macOS and Linux use.
#[path = "../support/web.rs"]
pub mod web;

/// What the scenarios of notifications share (#1439): the files that macOS
/// and Linux use, and what those need of their own here.
#[path = "../support/looks.rs"]
pub mod looks;
pub mod notifications;
#[path = "../support/push.rs"]
pub mod push;
#[path = "../support/scene.rs"]
pub mod scene;

/// What `tests/support/library.rs` says of the product under test.
pub mod library {
    use climon2_fixtures::second_release;

    /// This build's version, which the package installs.
    pub const VERSION: &str = env!("CARGO_PKG_VERSION");

    /// Whether it is an exact release archive's, which has no test hooks.
    pub fn archive() -> bool {
        std::env::var_os("CLIMON2_E2E_ARCHIVE").is_some()
    }

    /// Installs the second-release fixture as the current version, 0.0.97.
    pub fn install_second_release(package: &super::Package) {
        install_as(package, second_release::VERSION);
    }

    /// Installs the second-release fixture as the current version, `version`.
    pub fn install_as(package: &super::Package, version: &str) {
        let test = std::env::current_exe().expect("this test binary");
        let programs = test.ancestors().nth(2).expect("Cargo's folder");
        let daemon = programs.join(format!("{}.exe", second_release::DAEMON));
        let library = second_release::library(programs);
        for built in [&daemon, &library] {
            assert!(
                built.is_file(),
                "missing {}; build the fixture first (cargo build -p climon2-second-release)",
                built.display()
            );
        }
        package.installed.install_beside(version, &daemon, &library);
        package.installed.make_current(version);
    }
}

/// What stands in the way of a new executable on macOS and Linux, where a
/// program started by another thread may hold it open (`forker.rs`). Windows
/// starts no program that way, so nothing is done here.
pub mod forker {
    pub struct Forker;

    impl Forker {
        pub fn start() -> Self {
            Self
        }

        pub fn stop(&mut self) {}
    }
}

/// The sessions a test watches and steers, the page that shows them, the
/// drawer a monitor picks them from, and what stands between a session and
/// its clients: the files that macOS and Linux use.
#[path = "../support/between.rs"]
pub mod between;
#[path = "../support/drawer.rs"]
pub mod drawer;
#[path = "../support/falling.rs"]
pub mod falling;
#[path = "../support/frozen.rs"]
pub mod frozen;
#[path = "../support/pair.rs"]
pub mod pair;
#[path = "../support/remote.rs"]
pub mod remote;
#[path = "../support/restart.rs"]
pub mod restart;
#[path = "../support/session_daemon.rs"]
pub mod session_daemon;
#[path = "../support/view.rs"]
pub mod view;

/// What those sessions run here.
pub mod programs;

/// The command of a session that runs the program `script`, one of
/// [`programs`], and the variable that says so.
pub fn program(script: &str) -> (Vec<String>, Option<(&'static str, &Path)>) {
    let named = (SESSION_PROGRAM, Path::new(script));
    (climon2_test_term::session_command(), Some(named))
}

/// Whether the status bar or drawer title `top` starts with the session
/// label `label`, after the `machine: ` a remote session's label takes.
pub fn names(top: &str, label: &str) -> bool {
    let remote = top
        .split_once(": ")
        .is_some_and(|(machine, rest)| !machine.contains(' ') && rest.starts_with(label));
    top.starts_with(label) || remote
}

/// `c2 kill <id>` from a script: silent and status 0, which it returns
/// only once the session has ended and is cleaned up.
pub fn kill_session(package: &Package, id: &str) {
    let output = scripted(package, "c2", &["kill", id]);
    let said = (output.stdout.as_slice(), output.stderr.as_slice());
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(said, (&b""[..], &b""[..]));
}

/// Explicit detach: the escape prefix, Ctrl+], and then `d`, sent once.
/// Then status 0 and the reattach hint.
pub fn detach(terminal: &mut Terminal, id: &str) {
    terminal.send(b"\x1dd").unwrap();
    assert_eq!(terminal.wait_exit().unwrap(), 0, "{}", terminal.screen());
    let hint = format!("climon2: detached from session {id}");
    terminal.wait_for_text(&hint).unwrap();
}

/// The installed product that the tests which run now share.
static INSTALLED: Mutex<Weak<Product>> = Mutex::new(Weak::new());

/// The installed product, and a home of its own to run it in.
pub struct Package {
    pub isolation: Isolation,
    installed: Arc<Product>,
    /// The clients' clock, which stands still: no session's start,
    /// operation or result fails because a loaded machine answered late.
    client_clock: StillClock,
}

impl Package {
    pub fn new() -> Self {
        let mut shared = INSTALLED
            .lock()
            .unwrap_or_else(|failed| failed.into_inner());
        let installed = shared.upgrade().unwrap_or_else(|| Arc::new(Product::new()));
        *shared = Arc::downgrade(&installed);
        Self::of(installed)
    }

    /// As [`Self::new`], with an installed product of its own.
    pub fn private() -> Self {
        Self::of(Arc::new(Product::new()))
    }

    fn of(installed: Arc<Product>) -> Self {
        let isolation = Isolation::new();
        Self {
            client_clock: StillClock::stopped(isolation.home().join("client-clock")),
            isolation,
            installed,
        }
    }

    /// The sessions `c2 list --json` reports.
    pub fn list(&self) -> Vec<Value> {
        let output = scripted(self, "c2", &["list", "--json"]);
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        serde_json::from_slice(&output.stdout).expect("a list of sessions")
    }

    /// The general logs of the home, and those of its sessions.
    pub fn logs(&self) -> Vec<PathBuf> {
        let mut folders = vec![self.isolation.climon2_home().join("logs")];
        let mut files = Vec::new();
        while let Some(folder) = folders.pop() {
            for entry in fs::read_dir(folder).into_iter().flatten() {
                let path = entry.expect("a log").path();
                let to = if path.is_dir() {
                    &mut folders
                } else {
                    &mut files
                };
                to.push(path);
            }
        }
        files
    }

    pub fn executable_home(&self) -> PathBuf {
        self.installed.folder.clone()
    }

    /// Holds that every session has ended, and then what
    /// [`Isolation::assert_clean`] does.
    pub fn assert_clean(&self) {
        climon2_test_term::give_up::wait_for("every session to end", || {
            remote::listed(self).is_empty().then_some(())
        });
        self.isolation.assert_clean();
    }

    /// `executable` in the test's home, with the product first on `PATH`. A
    /// launcher named alone is the product's, by its whole path: Windows
    /// looks a program up beside the test binary and on the test's own
    /// `PATH`, and not on the one that the command is given.
    pub fn command(&self, executable: impl AsRef<std::ffi::OsStr>) -> CommandBuilder {
        let installed = self.executable_home().join(executable.as_ref());
        let installed = installed.with_extension(env::consts::EXE_EXTENSION);
        let mut command = if installed.is_file() {
            self.isolation.command(installed)
        } else {
            self.isolation.command(executable)
        };
        let path = command.get_env("PATH").expect("a PATH").to_owned();
        let folders = [self.executable_home()].into_iter();
        let folders = folders.chain(env::split_paths(&path));
        command.env("PATH", env::join_paths(folders).expect("a PATH"));
        // A release archive's clients have no test hooks.
        if !library::archive() {
            command.env("CLIMON2_CLIENT_CLOCK", self.client_clock.file());
        }
        command
    }
}

/// What `find` finds on `terminal`'s screen, waited for until it finds
/// something, from the very screen the wait ended on.
pub fn found<T>(terminal: &mut Terminal, find: impl Fn(&str) -> Option<T>) -> io::Result<T> {
    let found = RefCell::new(None);
    terminal.wait_for_screen(|screen| {
        found.replace(find(screen));
        found.borrow().is_some()
    })?;
    Ok(found
        .into_inner()
        .expect("the wait ends on a screen with something found"))
}

/// `<launcher> <args>` as a script runs it: with no input, and its output
/// into pipes. One that still runs at the give-up is ended, and the test
/// fails.
pub fn scripted(package: &Package, launcher: &str, args: &[&str]) -> Output {
    scripted_with(package, launcher, args, Stdio::piped(), &[])
}

/// As [`scripted`], with stdout going to `stdout` and with `env` set over
/// the isolated environment for the CLI and everything it starts.
pub fn scripted_with(
    package: &Package,
    launcher: &str,
    args: &[&str],
    stdout: Stdio,
    env: &[(&str, &Path)],
) -> Output {
    let isolated = package.command(launcher);
    let mut cli = process_command(package.executable_home().join(launcher))
        .args(args)
        .env_clear()
        .envs(isolated.iter_full_env_as_str())
        .envs(env.iter().copied())
        .current_dir(package.isolation.home())
        .stdin(Stdio::null())
        .stdout(stdout)
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    if climon2_test_term::give_up::poll_for(|| cli.try_wait().unwrap()).is_none() {
        cli.kill().unwrap();
        cli.wait().unwrap();
        panic!("{launcher} {args:?} was still running when its wait was given up");
    }
    cli.wait_with_output().unwrap()
}
