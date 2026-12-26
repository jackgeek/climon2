//! `cargo xtask measure`: the PERF-01 measurement (#121) of an exact
//! candidate archive, run by the test-only `climon2-measure` harness built
//! in release mode. A missed target is a failed Measure case in its report,
//! not a failed command; only a harness error is.

use crate::page_tests;
use std::{
    ffi::OsString,
    io,
    path::{Path, PathBuf},
    process::Command,
};

/// Asks for the web monitor's cases that a real browser measures.
const WITH_BROWSER: &str = "--with-browser";

/// The harness's flags for `args`: [`WITH_BROWSER`] becomes `--browser` and
/// the folder of the page tests' pinned tools, which `provided` gives.
fn flags(
    args: &[OsString],
    provided: impl FnOnce() -> io::Result<PathBuf>,
) -> io::Result<Vec<OsString>> {
    let given = args.iter().filter(|arg| *arg != WITH_BROWSER);
    let mut flags: Vec<OsString> = given.cloned().collect();
    if flags.len() < args.len() {
        flags.extend(["--browser".into(), provided()?.into()]);
    }
    Ok(flags)
}

/// Cargo running the harness's `run` with `args`.
fn command(cargo: &str, root: &Path, args: &[OsString]) -> Command {
    let mut command = Command::new(cargo);
    command
        .args([
            "run",
            "--release",
            "--locked",
            "-p",
            "climon2-measure",
            "--",
            "run",
        ])
        .args(args)
        .current_dir(root);
    command
}

pub(crate) fn run(root: &Path, args: &[OsString]) -> io::Result<()> {
    let args = flags(args, || page_tests::provided(root))?;
    let status = command(env!("CARGO"), root, &args).status()?;
    if status.success() {
        Ok(())
    } else {
        Err(io::Error::other(format!(
            "climon2-measure failed with {status}"
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The browser's tools are fetched only for a run that asks for them,
    /// and one that cannot have them fails.
    #[test]
    fn a_browser_is_provided_only_when_asked_for() {
        let args = |args: &[&str]| args.iter().map(OsString::from).collect::<Vec<_>>();
        let plain = args(&["--archive", "a"]);
        let never = || unreachable!("no browser was asked for");
        assert_eq!(flags(&plain, never).unwrap(), plain);
        let asked = args(&["--with-browser", "--archive", "a"]);
        let tools = || Ok(PathBuf::from("/t"));
        let expected = args(&["--archive", "a", "--browser", "/t"]);
        assert_eq!(flags(&asked, tools).unwrap(), expected);
        assert!(flags(&asked, || Err(io::ErrorKind::Unsupported.into())).is_err());
    }

    /// The harness's flags pass through unchanged, after a locked release
    /// build of the harness, from the workspace root.
    #[test]
    fn measure_runs_the_release_harness_with_the_given_flags() {
        let args: Vec<OsString> = ["--archive", "a.tar.gz", "--out", "o", "--seconds", "5"]
            .map(OsString::from)
            .to_vec();
        let command = command("cargo", Path::new("/w"), &args);
        assert_eq!(command.get_program(), "cargo");
        assert_eq!(
            command.get_args().collect::<Vec<_>>(),
            [
                "run",
                "--release",
                "--locked",
                "-p",
                "climon2-measure",
                "--",
                "run",
                "--archive",
                "a.tar.gz",
                "--out",
                "o",
                "--seconds",
                "5",
            ]
        );
        assert_eq!(command.get_current_dir(), Some(Path::new("/w")));
    }
}
