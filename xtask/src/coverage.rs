//! Coverage runs that keep counters from processes that exec or are killed.
//!
//! The CLI execs into its client, and readiness failures SIGKILL daemons, so
//! profiles written only at exit undercount or truncate. LLVM continuous mode
//! (`%c`) maps the counters into the profile file; the `%m` merge pool gives one
//! file per binary, so PID reuse cannot collide. Darwin requires the profile
//! sections to be page aligned for continuous mode (16 KiB covers arm64 too).
//! ELF and COFF instead need runtime counter relocation: without it Linux and
//! Windows binaries ignore `%c`, and a process ended by SIGKILL or
//! `TerminateProcess` loses its counters.
//!
//! Continuous mode has a price: every counted region writes to the mapped file.
//! On Windows the terminal model's tests took 104 seconds with it and 4 without,
//! at any number of test threads. A test run of packages that start no program
//! (`SELF_CONTAINED`) needs none of the above, as each of its test binaries ends
//! by returning, so its profile is written at exit instead.
//!
//! Build scripts are never instrumented. llvm-cov's compiler wrapper instruments
//! any crate whose name is on its list, and the list holds every workspace
//! target's name: `climon2-fixtures`' build script puts `build_script_build`
//! there, which is the crate name of every package's build script. Instrumented,
//! a dependency's build script ran in continuous mode while the build ran, and on
//! hosted macOS curve25519-dalek's crashed with SIGSEGV (#1098). Reports leave
//! build scripts out anyway, so their counters were never wanted.
use crate::quality::{coverage_command, output, run};
use std::{
    io,
    path::{Path, PathBuf},
    process::Command,
};

const SECTIONS: [&str; 3] = ["__llvm_prf_cnts", "__llvm_prf_data", "__llvm_prf_bits"];
const PROFILE: &str = "climon2-%c%m.profraw";
/// The profile of a run whose every process ends by returning: written at exit, in a
/// merge pool of its own.
const AT_EXIT: &str = "climon2-exit-%m.profraw";
/// llvm-cov's wrapper instruments the crates this variable names (cargo-llvm-cov 0.9.1,
/// `src/wrapper.rs`).
const INSTRUMENTED: &str = "__CARGO_LLVM_COV_RUSTC_WRAPPER_CRATE_NAMES";
/// The crate name rustc gives every package's build script.
const BUILD_SCRIPT: &str = "build_script_build";
/// The packages whose tests start no program: nothing they run execs or is killed.
const SELF_CONTAINED: &[&str] = &["climon2-core", "climon2-link", "climon2-vt"];

/// Whether `selection`, `cargo test` arguments, names packages and only self-contained
/// ones. The whole workspace names none.
fn self_contained(selection: &[&str]) -> bool {
    let mut packages = selection
        .windows(2)
        .filter(|pair| pair[0] == "-p")
        .map(|pair| pair[1])
        .peekable();
    packages.peek().is_some() && packages.all(|package| SELF_CONTAINED.contains(&package))
}

pub(crate) struct Coverage {
    root: PathBuf,
    build: PathBuf,
    environment: Vec<(String, String)>,
}

fn parse_environment(text: &str) -> Vec<(String, String)> {
    text.lines()
        .filter_map(|line| line.split_once('='))
        .map(|(key, value)| {
            let value = value
                .strip_prefix('\'')
                .and_then(|value| value.strip_suffix('\''))
                .unwrap_or(value);
            (key.to_owned(), value.to_owned())
        })
        .collect()
}

fn continuous_profile(environment: &mut [(String, String)]) -> io::Result<String> {
    let (_, value) = environment
        .iter_mut()
        .find(|(key, _)| key == "LLVM_PROFILE_FILE")
        .ok_or_else(|| io::Error::other("llvm-cov did not supply its profile filename"))?;
    let directory = Path::new(value.as_str())
        .parent()
        .ok_or_else(|| io::Error::other("llvm-cov profile filename has no directory"))?;
    *value = directory.join(PROFILE).to_string_lossy().into_owned();
    Ok(value.clone())
}

/// Takes build scripts off the wrapper's list of crates to instrument.
fn uninstrumented_build_scripts(environment: &mut [(String, String)]) {
    for (_, names) in environment
        .iter_mut()
        .filter(|(key, _)| key == INSTRUMENTED)
    {
        *names = names
            .split(',')
            .filter(|name| *name != BUILD_SCRIPT)
            .collect::<Vec<_>>()
            .join(",");
    }
}

/// The coverage build's RUSTFLAGS, which replace the configured ones: on
/// Windows they keep the static C runtime every Windows build links
/// (`.cargo/config.toml`).
fn aligned_sections() -> String {
    if cfg!(windows) {
        return "-Cllvm-args=-runtime-counter-relocation -Ctarget-feature=+crt-static".to_owned();
    }
    if cfg!(target_os = "linux") {
        return "-Cllvm-args=-runtime-counter-relocation".to_owned();
    }
    SECTIONS
        .iter()
        .map(|section| format!("-Clink-arg=-Wl,-sectalign,__DATA,{section},0x4000"))
        .collect::<Vec<_>>()
        .join(" ")
}

impl Coverage {
    /// Starts a clean coverage session whose builds and profiles live under `build`.
    pub(crate) fn prepare(root: &Path, build: &Path) -> io::Result<Self> {
        run(coverage_command(root, build).args(["clean", "--workspace"]))?;
        let shown = output(coverage_command(root, build).arg("show-env"))?;
        let mut environment =
            parse_environment(&String::from_utf8(shown.stdout).map_err(io::Error::other)?);
        continuous_profile(&mut environment)?;
        uninstrumented_build_scripts(&mut environment);
        environment.push(("RUSTFLAGS".to_owned(), aligned_sections()));
        Ok(Self {
            root: root.to_owned(),
            build: build.to_owned(),
            environment,
        })
    }

    /// The profile pattern for externally started instrumented binaries.
    pub(crate) fn profile(&self) -> &str {
        self.environment
            .iter()
            .find(|(key, _)| key == "LLVM_PROFILE_FILE")
            .map(|(_, value)| value.as_str())
            .expect("prepared coverage has a profile")
    }

    /// A `cargo` command built and run with instrumentation in this session.
    pub(crate) fn cargo(&self) -> Command {
        self.instrumented(Command::new(env!("CARGO")))
    }

    /// `command`, run in this session: what it builds and runs is instrumented.
    fn instrumented(&self, mut command: Command) -> Command {
        command
            .current_dir(&self.root)
            .env_remove("CARGO_BUILD_TARGET_DIR")
            .env_remove("CARGO_BUILD_BUILD_DIR")
            .envs(self.environment.iter().map(|(key, value)| (key, value)))
            .env("CARGO_TARGET_DIR", &self.build)
            .env("CARGO_LLVM_COV_TARGET_DIR", &self.build)
            .env("CARGO_LLVM_COV_BUILD_DIR", &self.build);
        command
    }

    /// The tests of `selection` in this session, run by `runner`, a command that takes
    /// `cargo test`'s arguments (`quality::cargo_test`). Their profile is written at exit
    /// where the selection is self-contained. Every test program runs even after one
    /// fails, so one gate run reports every failure (#1103).
    pub(crate) fn test(&self, runner: Command, selection: &[&str]) -> Command {
        let mut command = self.instrumented(runner);
        if self_contained(selection) {
            command.env(
                "LLVM_PROFILE_FILE",
                Path::new(self.profile()).with_file_name(AT_EXIT),
            );
        }
        command.args(selection).args(["--locked", "--no-fail-fast"]);
        command
    }

    /// Exports every profile written so far as LCOV.
    pub(crate) fn report(&self, lcov: &Path) -> io::Result<()> {
        run(coverage_command(&self.root, &self.build)
            .args(["report", "--lcov", "--output-path"])
            .arg(lcov))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsStr;

    /// What `command` sets `name` to.
    fn set<'a>(command: &'a Command, name: &str) -> Option<&'a OsStr> {
        let mut values = command.get_envs();
        values
            .find(|(key, _)| *key == name)
            .and_then(|(_, value)| value)
    }

    #[test]
    fn no_build_script_is_instrumented() {
        let mut environment = vec![
            (
                "LLVM_PROFILE_FILE".to_owned(),
                "build_script_build".to_owned(),
            ),
            (
                INSTRUMENTED.to_owned(),
                "climon2_fixtures,build_script_build,tui,build_script_build_x".to_owned(),
            ),
        ];
        uninstrumented_build_scripts(&mut environment);
        assert_eq!(
            environment,
            [
                (
                    "LLVM_PROFILE_FILE".to_owned(),
                    "build_script_build".to_owned()
                ),
                (
                    INSTRUMENTED.to_owned(),
                    "climon2_fixtures,tui,build_script_build_x".to_owned()
                ),
            ]
        );
    }

    #[test]
    fn a_run_of_self_contained_packages_alone_writes_its_profile_at_exit() {
        let folder = Path::new("build").join("profiles");
        let continuous = folder.join(PROFILE);
        let coverage = Coverage {
            root: PathBuf::from("root"),
            build: PathBuf::from("build"),
            environment: vec![(
                "LLVM_PROFILE_FILE".to_owned(),
                continuous.to_str().unwrap().to_owned(),
            )],
        };
        let at_exit = folder.join("climon2-exit-%m.profraw");
        let runs: [(&[&str], &Path); 7] = [
            (&["-p", "climon2-core", "-p", "climon2-vt"], &at_exit),
            (&["-p", "climon2-link"], &at_exit),
            (&["-p", "climon2-vt", "--test", "bound"], &at_exit),
            (&["--workspace"], &continuous),
            (&["-p", "climon2-vt", "-p", "climon2-platform"], &continuous),
            (&["-p", "climon2-cli", "--lib"], &continuous),
            (&["climon2-vt", "-p"], &continuous),
        ];
        for (selection, profile) in runs {
            let mut runner = Command::new("cargo");
            runner.arg("test");
            let command = coverage.test(runner, selection);
            assert_eq!(
                set(&command, "LLVM_PROFILE_FILE"),
                Some(profile.as_os_str()),
                "{selection:?}"
            );
            let arguments: Vec<_> = command.get_args().collect();
            let mut expected = vec!["test"];
            expected.extend(selection);
            expected.extend(["--locked", "--no-fail-fast"]);
            assert_eq!(arguments, expected);
        }
    }
}
