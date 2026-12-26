//! What the Web layer's scenarios share on Windows (#1433), under the names
//! they use on macOS and Linux (`tests/support/mod.rs`), so that each
//! scenario is written once. The rest of the suites has its Windows forms
//! in `climon2-cli/tests`.
use climon2_test_term::{Isolation, Package as Product, Terminal, process_command};
use portable_pty::CommandBuilder;
use std::{
    cell::RefCell,
    env, io,
    path::PathBuf,
    process::{Output, Stdio},
    sync::{Arc, Mutex, Weak},
};

/// The Web layer: the file that macOS and Linux use.
#[path = "../support/web.rs"]
pub mod web;

/// What `tests/support/library.rs` says of the product under test.
pub mod library {
    /// Whether it is an exact release archive's, which has no test hooks.
    pub fn archive() -> bool {
        std::env::var_os("CLIMON2_E2E_ARCHIVE").is_some()
    }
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

    pub fn executable_home(&self) -> PathBuf {
        self.installed.folder.clone()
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
    let isolated = package.command(launcher);
    let mut cli = process_command(package.executable_home().join(launcher))
        .args(args)
        .env_clear()
        .envs(isolated.iter_full_env_as_str())
        .current_dir(package.isolation.home())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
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
