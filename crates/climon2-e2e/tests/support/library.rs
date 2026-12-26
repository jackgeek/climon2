//! The Library layer's harness: the installed client library, loaded by the
//! `climon2-library-host` fixture through the shared validated loader and the
//! frozen C ABI only.

use super::{CLIENT_CLOCK, LIBRARY, Package, hooked, run_installer_with};
use climon2_core::layout::ExecutableHome;
use climon2_embed::load::{self, Load};
use climon2_fixtures::second_release;
use climon2_test_term::{
    bin_path, copy_executable, hook_clock::StillClock, output, output_of_run, process_command,
    release_timing,
};
use serde_json::Value;
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicUsize, Ordering},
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

/// The host loading `version`'s library from `package`, with a cleared
/// environment; instrumented builds keep their profile, and a scenario the
/// release-timing suite runs keeps its address, so the host marks the
/// library's calls (#1820).
///
/// The clock its libraries set and check their limits on stands still, a
/// clock of this host's own: no limit, a daemon's hello's among them, runs
/// out because the machine is slow (#2167). A scenario that needs one to run
/// out moves that clock from inside the host (`hold_past`, `pause`
/// and `library_clock`). A release archive's library has no
/// such clock, so its host is given none.
pub fn host(package: &Package, version: &str, directory: &Path) -> Command {
    host_at(
        &bin_path("climon2-library-host"),
        package,
        version,
        directory,
    )
}

/// `host`, run from a copy of the host executable at `executable`.
pub fn host_at(executable: &Path, package: &Package, version: &str, directory: &Path) -> Command {
    let mut command = process_command(executable);
    command
        .arg(home(package).path())
        .arg(version)
        .current_dir(directory)
        .env_clear();
    for kept in ["LLVM_PROFILE_FILE", release_timing::VARIABLE] {
        if let Some(value) = std::env::var_os(kept) {
            command.env(kept, value);
        }
    }
    if !archive() {
        command.env(CLIENT_CLOCK, still_clock(package).file());
    }
    command
}

/// A clock standing still in a file no other host of `package` has.
fn still_clock(package: &Package) -> StillClock {
    static HOSTS: AtomicUsize = AtomicUsize::new(0);
    let host = HOSTS.fetch_add(1, Ordering::Relaxed);
    let file = package
        .isolation
        .home()
        .join(format!("library-clock-{host}"));
    StillClock::stopped(file)
}

/// The host's one JSON report. It must exit successfully and nothing, neither
/// the library nor the loader, may write to its standard error.
pub fn observe(mut host: Command) -> Value {
    let output = output(&mut host);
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

/// Whether this process holds still the clock of a client library it loads
/// itself. A library reads its clock's file from its process's environment,
/// which a [`Package`] sets only for the commands it starts, so a test that
/// loads one by itself would run its limits on real time (#2461). A release
/// archive's library has no such clock.
pub fn holds_client_clock() -> bool {
    archive() || std::env::var_os(CLIENT_CLOCK).is_some()
}

/// For a test that loads the client library into its own process: whether
/// to go on in this one, since it [holds that clock](holds_client_clock).
/// If not, the test has been run, to its successful end, in a process of
/// its own that does. `test` is its name, as `--exact` takes it.
pub fn alone(test: &str) -> bool {
    if holds_client_clock() {
        return true;
    }
    let folder = tempfile::tempdir().unwrap();
    let clock = StillClock::stopped(folder.path().join("client-clock"));
    let mut command = process_command(std::env::current_exe().unwrap());
    command
        .args(["--exact", test, "--nocapture"])
        .env(CLIENT_CLOCK, clock.file());
    let ended = output_of_run(&mut command);
    let said = String::from_utf8_lossy(&ended.stdout);
    let failed = String::from_utf8_lossy(&ended.stderr);
    assert!(ended.status.success(), "{test}:\n{said}\n{failed}");
    assert!(said.contains("1 passed"), "{test} did not run:\n{said}");
    false
}

/// The loader of the client libraries in `executables`, for a test that
/// loads them into this process, which [holds their clock](holds_client_clock).
/// Every test here gets its loader from this file
/// (`xtask/tests/conventions.rs`).
pub fn loader(executables: ExecutableHome) -> Load {
    assert!(
        holds_client_clock(),
        "a client library loaded here would run on real time: run the test `alone`"
    );
    load::loader(executables)
}

/// The loader of a monitor that connects to no session of its own machine,
/// so loads no client library: a relay's sessions come over its link.
pub fn no_library() -> Load {
    Box::new(|version| panic!("the client library of {version} is loaded after all"))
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
    let mut command = host(package, VERSION, package.isolation.home());
    command.arg(name).arg(input.to_string());
    command
}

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
/// are the private behaviour the Fault case relies on. It does have the
/// hook clock, which is no fault (#2167).
pub fn install_second_release(package: &Package) {
    let (daemon, library) = second_release_artifacts();
    let bytes = fs::read(&library).unwrap();
    assert!(
        !hooked(&bytes),
        "{} carries the test-hook marker",
        library.display()
    );
    install_release(package, second_release::VERSION, &daemon, &library);
}
