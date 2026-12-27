//! `cargo xtask page-tests`: the Page layer of the web monitor's scenarios
//! (docs/for-humans/behaviour/web-monitor/acceptance.md): Playwright's tests
//! in `crates/climon2-e2e/browser`, in real browsers, against the page that
//! the packaged web monitor serves.
//!
//! It fetches the pinned tools (`page_tools.rs`), builds the programs with their
//! test hooks as the end-to-end tests do, installs them into a folder of
//! their own, and runs Playwright on the pinned Node. The tests start
//! `c2 web` from that folder themselves.
use crate::page_tools::{self, System, playwright, results, succeed, target};
use std::{
    env,
    ffi::OsString,
    fs, io,
    path::{Path, PathBuf},
    process::Command,
};

/// The version the programs are installed as.
const VERSION: &str = env!("CARGO_PKG_VERSION");
/// The build of every program with its test hooks: a package built alone
/// has none of another's.
const BUILD: &[&str] = &["test", "--workspace", "--locked", "--no-run"];

/// The program of the blanket checks that end every scenario, which the
/// build leaves beside the others. It is a test tool and is not installed.
const BLANKET: &str = "climon2-blanket";
/// The terminal in which a scenario runs a command such as `c2 web pair`:
/// a test tool as the last is.
const TERMINAL: &str = "climon2-page-terminal";
/// The impostor stand-in, which a scenario has answer at a web monitor's
/// address while that one is stopped, or as a hostile site: a test tool
/// as the last two are.
const IMPOSTOR: &str = "climon2-page-impostor";
/// The transport stand-in, which gives a scenario's web monitor a public
/// address over HTTPS: a test tool as the last three are.
const TRANSPORT: &str = "climon2-page-transport";
/// The monitor library's terminal model, with which a scenario compares
/// what the page draws: a test tool as the last four are.
const MODEL: &str = "climon2-page-model";

/// Runs the page tests, passing `args` on to `playwright test`.
pub(crate) fn run(root: &Path, args: &[OsString]) -> io::Result<()> {
    let system = supported(env::consts::OS, env::consts::ARCH)?;
    let tools = provided(root)?;
    let target = target(root, env::var_os("CARGO_TARGET_DIR"));
    succeed(Command::new(env!("CARGO")).args(BUILD).current_dir(root))?;
    let installed = tempfile::Builder::new()
        .prefix("page-tests-")
        .tempdir_in(&target)?;
    let home = installed.path().join("executable home");
    let payload = climon2_install::Payload::from_siblings(&target.join("debug"), VERSION)?;
    climon2_install::install(&payload, &home)?;
    let results = results(&target, env::var_os("CLIMON2_TEST_EVIDENCE"));
    fs::create_dir_all(&results)?;
    let built = target.join("debug");
    let mut command = playwright(root, &tools, system, &results);
    succeed(tested(&mut command, &home, &built, args))
}

/// The folder of the pinned tools, which it fetches the first time.
pub(crate) fn provided(root: &Path) -> io::Result<PathBuf> {
    let system = supported(env::consts::OS, env::consts::ARCH)?;
    let target = target(root, env::var_os("CARGO_TARGET_DIR"));
    page_tools::provide(system, &target.join("page-tools"))
}

/// The system of this machine, which all three browsers are pinned for. Any
/// other is refused.
fn supported(os: &str, arch: &str) -> io::Result<System> {
    if let Some(System::Linux) = System::of(os, arch) {
        return Ok(System::Linux);
    }
    Err(io::Error::other(format!(
        "page tests run on x86_64 GNU/Linux only, not on {os} {arch}"
    )))
}

/// Adds to the test run `command` its arguments `args`, the programs
/// installed in `home` and the test tools of the folder `built`.
fn tested<'a>(
    command: &'a mut Command,
    home: &Path,
    built: &Path,
    args: &[OsString],
) -> &'a mut Command {
    command
        .args(args)
        .env("CLIMON2_PAGE_PROGRAMS", home)
        .env("CLIMON2_PAGE_BLANKET", built.join(BLANKET))
        .env("CLIMON2_PAGE_TERMINAL", built.join(TERMINAL))
        .env("CLIMON2_PAGE_IMPOSTOR", built.join(IMPOSTOR))
        .env("CLIMON2_PAGE_TRANSPORT", built.join(TRANSPORT))
        .env("CLIMON2_PAGE_MODEL", built.join(MODEL))
        // The second-release fixture, which a scenario installs as an upgrade.
        .env("CLIMON2_PAGE_BUILT", built)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_platform_with_pinned_tools_is_supported() {
        assert!(supported("linux", "x86_64").is_ok());
        for (os, arch) in [("linux", "aarch64"), ("windows", "x86_64")] {
            let error = supported(os, arch).unwrap_err().to_string();
            assert!(error.ends_with(&format!("{os} {arch}")), "{error}");
        }
    }

    /// The tests find the installed programs and the test tools by the
    /// paths named to them.
    #[test]
    fn the_tests_are_given_the_programs_the_tools_and_the_arguments() {
        let mut command = Command::new("node");
        let args = ["--project".into(), "firefox".into()];
        tested(
            &mut command,
            Path::new("/home"),
            Path::new("/w/target/debug"),
            &args,
        );
        let given: Vec<_> = command.get_args().collect();
        assert_eq!(given, ["--project", "firefox"]);
        let named: Vec<_> = command
            .get_envs()
            .map(|(name, value)| (name.to_str().unwrap(), value.unwrap().to_str().unwrap()))
            .collect();
        for expected in [
            ("CLIMON2_PAGE_PROGRAMS", "/home"),
            ("CLIMON2_PAGE_BLANKET", "/w/target/debug/climon2-blanket"),
            (
                "CLIMON2_PAGE_TERMINAL",
                "/w/target/debug/climon2-page-terminal",
            ),
            (
                "CLIMON2_PAGE_IMPOSTOR",
                "/w/target/debug/climon2-page-impostor",
            ),
            (
                "CLIMON2_PAGE_TRANSPORT",
                "/w/target/debug/climon2-page-transport",
            ),
            ("CLIMON2_PAGE_MODEL", "/w/target/debug/climon2-page-model"),
            ("CLIMON2_PAGE_BUILT", "/w/target/debug"),
        ] {
            assert!(named.contains(&expected), "{named:?}");
        }
    }
}
