//! What the Web layer's scenarios share on Windows (#1433), under the names
//! they use on macOS and Linux (`tests/support/mod.rs`), so that each
//! scenario is written once. The rest of the suites has its Windows forms
//! in `climon2-cli/tests`.
use climon2_test_term::{Isolation, Package as Product, Terminal, process_command};
use portable_pty::CommandBuilder;
use serde_json::Value;
use std::{
    cell::RefCell,
    env, io,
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
#[path = "../support/view.rs"]
pub mod view;

/// What `tests/support/library.rs` says of the product under test.
pub mod library {
    /// Whether it is an exact release archive's, which has no test hooks.
    pub fn archive() -> bool {
        std::env::var_os("CLIMON2_E2E_ARCHIVE").is_some()
    }
}

/// What `tests/support/remote.rs` says of the sessions that a test watches
/// and steers.
pub mod remote {
    use super::{Package, library::archive, scripted_with};
    use climon2_test_term::controlled_pwsh;
    use std::{fs, path::Path, process::Stdio};

    /// What a [`watched`] session runs. It ends too once its script is gone
    /// with the test's home, as a failed test leaves it.
    const WATCHED: &str = r#"param($Name, $Dir)
$e = [char]27; $b = [char]7
[Console]::TreatControlCAsInput = $true
[Console]::Write("$e]7501;state=working$e\$e]2;$Name$b")
$p = ''; $w = ''
while ((Test-Path $PSCommandPath) -and -not (Test-Path "$Dir\finish")) {
    $s = "$([Console]::WindowHeight) $([Console]::WindowWidth)"
    if ($s -ne $p) { [Console]::Write("$e[2;1HSIZE $s$e[K"); $p = $s }
    $r = ''
    try { $r = [IO.File]::ReadAllText("$Dir\$Name.state") } catch {}
    if ($r -and $r -ne $w) { [Console]::Write("$e]7501;state=$r$e\"); $w = $r }
    Start-Sleep -Milliseconds 50
}
"#;

    /// A kept session on `package`'s machine titled `title` that reports
    /// `working`, shows its size on its second row as `SIZE <rows> <cols>`
    /// and reports the state that [`report_state`] gives it, until
    /// [`finish`]. Its ID.
    pub fn watched(package: &Package, title: &str) -> String {
        climon2_test_term::blanket::web::session_text(title);
        let home = package.isolation.home();
        let script = home.join("watched.ps1");
        fs::write(&script, WATCHED).unwrap();
        let clock = home.join("clock-0");
        fs::write(&clock, "1800000000000").unwrap();
        let hooks = [("CLIMON2_DAEMON_CLOCK", clock.as_path())];
        let pwsh = controlled_pwsh().expect("PowerShell 7");
        let text = |path: &Path| path.to_str().expect("a path in UTF-8").to_owned();
        let (pwsh, script, home) = (text(&pwsh), text(&script), text(home));
        let mut args = vec!["exec", "--detached", &pwsh, "-NoLogo", "-NoProfile"];
        args.extend(["-ExecutionPolicy", "Bypass", "-File", &script, title, &home]);
        let hooks = if archive() { &[][..] } else { &hooks[..] };
        let output = scripted_with(package, "c2", &args, Stdio::piped(), hooks);
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        String::from_utf8(output.stdout).unwrap().trim().to_owned()
    }

    /// The IDs of the sessions `c2 list` shows on `package`'s machine.
    pub fn listed(package: &Package) -> Vec<String> {
        let sessions = package.list();
        sessions
            .iter()
            .map(|session| session["session_id"].as_str().expect("an ID").to_owned())
            .collect()
    }

    /// Waits until `done` holds of the IDs of `package`'s sessions.
    pub fn sessions_until(package: &Package, done: impl Fn(&[String]) -> bool) {
        climon2_test_term::give_up::wait_for("the sessions", || {
            done(&listed(package)).then_some(())
        });
    }

    /// Has the [`watched`] session `title` report `state`.
    pub fn report_state(package: &Package, title: &str, state: &str) {
        let home = package.isolation.home();
        let staged = home.join(format!("{title}.state.new"));
        fs::write(&staged, state).unwrap();
        fs::rename(staged, home.join(format!("{title}.state"))).unwrap();
    }

    /// Ends every [`watched`] session.
    pub fn finish(package: &Package) {
        fs::write(package.isolation.home().join("finish"), b"").unwrap();
    }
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
}

impl Package {
    pub fn new() -> Self {
        let mut shared = INSTALLED
            .lock()
            .unwrap_or_else(|failed| failed.into_inner());
        let installed = shared.upgrade().unwrap_or_else(|| Arc::new(Product::new()));
        *shared = Arc::downgrade(&installed);
        Self {
            isolation: Isolation::new(),
            installed,
        }
    }

    /// The sessions `c2 list --json` reports.
    pub fn list(&self) -> Vec<Value> {
        let output = scripted(self, "c2", &["list", "--json"]);
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        serde_json::from_slice(&output.stdout).expect("a list of sessions")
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

    /// `executable` in the test's home, with the product first on `PATH`.
    pub fn command(&self, executable: impl AsRef<std::ffi::OsStr>) -> CommandBuilder {
        let mut command = self.isolation.command(executable);
        let path = command.get_env("PATH").expect("a PATH").to_owned();
        let folders = [self.executable_home()].into_iter();
        let folders = folders.chain(env::split_paths(&path));
        command.env("PATH", env::join_paths(folders).expect("a PATH"));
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
