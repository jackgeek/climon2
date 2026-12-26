//! `cargo xtask page-tests`: the Page layer of the web monitor's scenarios
//! (docs/for-humans/behaviour/web-monitor/acceptance.md): Playwright's tests
//! in `crates/climon2-e2e/browser`, in real browsers, against the page that
//! the packaged web monitor serves.
//!
//! It fetches the pinned tools ([`tools`]), builds the programs with their
//! test hooks as the end-to-end tests do, installs them into a folder of
//! their own, and runs Playwright on the pinned Node. The tests start
//! `c2 web` from that folder themselves.
mod tools;

use std::{
    env,
    ffi::OsString,
    fs, io,
    path::{Path, PathBuf},
    process::Command,
};

/// `pins/page-tests.txt`.
const PINS: &str = include_str!("../../pins/page-tests.txt");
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
    let tools = provided(root)?;
    let target = target(root, env::var_os("CARGO_TARGET_DIR"));
    succeed(Command::new(env!("CARGO")).args(BUILD).current_dir(root))?;
    let installed = tempfile::Builder::new()
        .prefix("page-tests-")
        .tempdir_in(&target)?;
    let home = installed.path().join("executable home");
    let payload = climon2_install::Payload::from_siblings(&target.join("debug"), VERSION)?;
    climon2_install::install(&payload, &home)?;
    let results = env::var_os("CLIMON2_TEST_EVIDENCE")
        .map_or_else(|| target.join("page-tests"), PathBuf::from)
        .join("browser");
    fs::create_dir_all(&results)?;
    let built = target.join("debug");
    succeed(&mut playwright(root, &tools, &home, &built, &results, args))
}

/// The folder of the pinned tools, which it fetches the first time.
pub(crate) fn provided(root: &Path) -> io::Result<PathBuf> {
    supported(env::consts::OS, env::consts::ARCH)?;
    let target = target(root, env::var_os("CARGO_TARGET_DIR"));
    tools::provide(PINS, &target.join("page-tools"), tools::download)
}

/// Refuses a machine the tools are not pinned for.
fn supported(os: &str, arch: &str) -> io::Result<()> {
    if (os, arch) == ("linux", "x86_64") {
        return Ok(());
    }
    Err(io::Error::other(format!(
        "page tests run on x86_64 GNU/Linux only, not on {os} {arch}"
    )))
}

/// Cargo's target folder, which `named` overrides as `CARGO_TARGET_DIR` does.
fn target(root: &Path, named: Option<OsString>) -> PathBuf {
    root.join(named.unwrap_or_else(|| "target".into()))
}

/// Playwright's test run with `args`, on the pinned Node, with `tools`'s
/// browsers, the programs installed in `home` and the test tools of the
/// folder `built`. What it leaves of a failed test goes to `results`.
fn playwright(
    root: &Path,
    tools: &Path,
    home: &Path,
    built: &Path,
    results: &Path,
    args: &[OsString],
) -> Command {
    let modules = tools.join("node_modules");
    let mut command = Command::new(tools.join("node/bin/node"));
    command
        .arg(modules.join("@playwright/test/cli.js"))
        .arg("test")
        .args(args)
        .current_dir(root.join("crates/climon2-e2e/browser"))
        // The tests are not below the tools, so their imports find
        // Playwright here.
        .env("NODE_PATH", modules)
        .env("PLAYWRIGHT_BROWSERS_PATH", tools.join("browsers"))
        // The builds that are pinned, whatever Linux this is.
        .env("PLAYWRIGHT_HOST_PLATFORM_OVERRIDE", "ubuntu24.04-x64")
        .env("CLIMON2_PAGE_PROGRAMS", home)
        .env("CLIMON2_PAGE_BLANKET", built.join(BLANKET))
        .env("CLIMON2_PAGE_TERMINAL", built.join(TERMINAL))
        .env("CLIMON2_PAGE_IMPOSTOR", built.join(IMPOSTOR))
        .env("CLIMON2_PAGE_TRANSPORT", built.join(TRANSPORT))
        .env("CLIMON2_PAGE_MODEL", built.join(MODEL))
        // The second-release fixture, which a scenario installs as an upgrade.
        .env("CLIMON2_PAGE_BUILT", built)
        .env("CLIMON2_PAGE_RESULTS", results);
    command
}

/// Runs `command` to its end, its output on this terminal, and fails unless
/// it succeeds.
fn succeed(command: &mut Command) -> io::Result<()> {
    let program = command.get_program().to_owned();
    let named =
        |error: io::Error| io::Error::new(error.kind(), format!("{}: {error}", program.display()));
    let status = command.status().map_err(named)?;
    if status.success() {
        return Ok(());
    }
    Err(named(io::Error::other(format!("failed with {status}"))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_platform_with_pinned_tools_is_supported() {
        assert!(supported("linux", "x86_64").is_ok());
        for (os, arch) in [("linux", "aarch64"), ("macos", "x86_64")] {
            let error = supported(os, arch).unwrap_err().to_string();
            assert!(error.ends_with(&format!("{os} {arch}")), "{error}");
        }
    }

    #[test]
    fn the_target_folder_is_cargos() {
        let root = Path::new("/w");
        assert_eq!(target(root, None), Path::new("/w/target"));
        assert_eq!(target(root, Some("other".into())), Path::new("/w/other"));
        assert_eq!(target(root, Some("/t".into())), Path::new("/t"));
    }

    /// Nothing but the pinned tools is run or found: Node by its whole path,
    /// and Playwright and the browsers by the folders named to it.
    #[test]
    fn playwright_runs_on_the_pinned_tools_with_the_given_arguments() {
        let command = playwright(
            Path::new("/w"),
            Path::new("/t"),
            Path::new("/home"),
            Path::new("/w/target/debug"),
            Path::new("/results"),
            &["--project".into(), "firefox".into()],
        );
        assert_eq!(command.get_program(), "/t/node/bin/node");
        let args: Vec<_> = command.get_args().collect();
        let cli = "/t/node_modules/@playwright/test/cli.js";
        assert_eq!(args, [cli, "test", "--project", "firefox"]);
        let named: Vec<_> = command
            .get_envs()
            .map(|(name, value)| (name.to_str().unwrap(), value.unwrap().to_str().unwrap()))
            .collect();
        for expected in [
            ("NODE_PATH", "/t/node_modules"),
            ("PLAYWRIGHT_BROWSERS_PATH", "/t/browsers"),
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
            ("CLIMON2_PAGE_RESULTS", "/results"),
        ] {
            assert!(named.contains(&expected), "{named:?}");
        }
    }

    #[test]
    fn a_command_that_fails_or_does_not_start_is_an_error_that_names_it() {
        assert!(succeed(&mut Command::new("true")).is_ok());
        for program in ["false", "/nonexistent/program"] {
            let error = succeed(&mut Command::new(program)).unwrap_err();
            assert!(error.to_string().starts_with(program), "{error}");
        }
    }
}
