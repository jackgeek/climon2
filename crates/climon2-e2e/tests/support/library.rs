//! The Library layer's harness: the installed client library, loaded by the
//! `climon2-library-host` fixture through the shared validated loader and the
//! frozen C ABI only.

use super::{LIBRARY, Package, TIMEOUT, run_installer_with};
use climon2_core::layout::ExecutableHome;
use climon2_fixtures::second_release;
use climon2_test_term::{bin_path, copy_executable, output_within, process_command};
use serde_json::Value;
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};

/// `sizeof(cm1_record)` on every supported target.
pub const RECORD: u64 = size_of::<climon2_core::native::Record>() as u64;
/// What one record costs the event allowance before the bytes it owns: its
/// `cm1_record` and the library's own copy of it, each charged
/// `sizeof(cm1_record)` (owner decision 4 on #93: both copies a delivered
/// record holds).
pub const CHARGE: u64 = 2 * RECORD;
/// The descriptors one instance holds before any connection: its
/// notification descriptor and its waker, an `eventfd` each on Linux and a
/// pipe's two ends each on macOS.
#[cfg(target_os = "linux")]
pub const INSTANCE_DESCRIPTORS: u64 = 2;
#[cfg(target_os = "macos")]
pub const INSTANCE_DESCRIPTORS: u64 = 4;

/// This build's version, whose library the package installs.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The package's executable home, canonical as the monitor resolves it.
pub fn home(package: &Package) -> ExecutableHome {
    ExecutableHome::new(&package.executable_home().canonicalize().unwrap()).unwrap()
}

/// `version`'s library in `home`, by absolute path.
pub fn library(home: &ExecutableHome, version: &str) -> PathBuf {
    home.client_library(&version.parse().unwrap())
}

/// The host loading `version`'s library from `home`, with a cleared
/// environment; instrumented builds keep their profile.
pub fn host(home: &ExecutableHome, version: &str, directory: &Path) -> Command {
    host_at(&bin_path("climon2-library-host"), home, version, directory)
}

/// `host`, run from a copy of the host executable at `executable`.
pub fn host_at(
    executable: &Path,
    home: &ExecutableHome,
    version: &str,
    directory: &Path,
) -> Command {
    let mut command = process_command(executable);
    command
        .arg(home.path())
        .arg(version)
        .current_dir(directory)
        .env_clear();
    if let Some(profile) = std::env::var_os("LLVM_PROFILE_FILE") {
        command.env("LLVM_PROFILE_FILE", profile);
    }
    command
}

/// The host's one JSON report. It must exit successfully and nothing, neither
/// the library nor the loader, may write to its standard error.
pub fn observe(host: Command) -> Value {
    observe_within(host, TIMEOUT)
}

/// [`observe`], within `bound`: for a host whose steps also wait on what
/// the test does outside it (#102).
pub fn observe_within(mut host: Command, bound: Duration) -> Value {
    let output = output_within(&mut host, bound);
    assert!(output.status.success(), "{output:?}");
    assert!(
        output.stderr.is_empty(),
        "library or loader wrote: {output:?}"
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

/// Whether the library under test is an exact release archive's, which has
/// no test hooks.
pub fn archive() -> bool {
    std::env::var_os("CLIMON2_E2E_ARCHIVE").is_some()
}

/// One host scenario over the installed library, with `fault` selecting the
/// hooked library's `CLIMON2_LIBRARY_FAULT`.
pub fn scenario(package: &Package, name: &str, input: &Value, fault: Option<&str>) -> Value {
    let mut command = scenario_command(package, name, input);
    if let Some(fault) = fault {
        command.env("CLIMON2_LIBRARY_FAULT", fault);
    }
    observe(command)
}

/// The host running scenario `name` with `input` over the installed
/// library.
pub fn scenario_command(package: &Package, name: &str, input: &Value) -> Command {
    let mut command = host(&home(package), VERSION, package.isolation.home());
    command.arg(name).arg(input.to_string());
    command
}

/// What every test-hooks build contains, and the second-release fixture's
/// library must not.
const HOOK_MARKER: &[u8] = b"CLIMON2_TEST_HOOKS_ENABLED";

/// Packages a release as a release archive lays it out, the launcher and a
/// version folder of the installed release's executables with `daemon` and
/// `library` instead of its own, and installs it as `version` with the real
/// installer, which keeps the installed release and points `current` at the
/// new one.
///
/// Nothing here writes an executable from the test's process, which another
/// test thread may fork while it writes (#1594): [`copy_executable`] stages
/// each file, and the second-release fixture's installer, a process of its
/// own, installs them over the live executable home. A test runs this under
/// a [`Forker`](super::forker::Forker) until the release has run, so a
/// write that moves back into its process fails fast.
pub fn install_release(package: &Package, version: &str, daemon: &Path, library: &Path) {
    let installed = package.executable_home();
    let staged = package.isolation.home().join(format!("release {version}"));
    let folder = staged.join(version);
    fs::create_dir_all(&folder).unwrap();
    copy_executable(&installed.join("c2"), &staged.join("c2"));
    copy_executable(
        &bin_path(second_release::INSTALLER),
        &staged.join("install"),
    );
    for name in climon2_install::version_files() {
        let source = match name.as_str() {
            LIBRARY => library.to_owned(),
            "climon2-daemon" => daemon.to_owned(),
            _ => installed.join(VERSION).join(&name),
        };
        copy_executable(&source, &folder.join(&name));
    }
    run_installer_with(&staged, &installed, &["--as", version]);
}

/// The second-release fixture's daemon and library, as Cargo built them.
pub fn second_release_artifacts() -> (PathBuf, PathBuf) {
    let daemon = bin_path(second_release::DAEMON);
    (
        daemon.clone(),
        second_release::library(daemon.parent().unwrap()),
    )
}

/// Installs the second-release fixture as release 0.0.97, after checking
/// that its library carries no test-hook marker: its missing fault points
/// are the private behaviour the Fault case relies on.
pub fn install_second_release(package: &Package) {
    let (daemon, library) = second_release_artifacts();
    let bytes = fs::read(&library).unwrap();
    assert!(
        !bytes
            .windows(HOOK_MARKER.len())
            .any(|window| window == HOOK_MARKER),
        "{} carries the test-hook marker",
        library.display()
    );
    install_release(package, second_release::VERSION, &daemon, &library);
}
