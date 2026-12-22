//! A mutant's tests can start a daemon that leaves their session and outlives its parent,
//! as `climon2-daemon` does. Such a daemon once held the mutator's output pipe after a run
//! ended, so the mutator waited for it for hours (#401). `tools/test-mutation.py` must end
//! a hung run at its timeout, and either way leave no process behind.

#[path = "../../crates/climon2-test-term/src/give_up.rs"]
mod give_up;

use give_up::wait_for;
use std::{
    env, fs,
    io::Read,
    path::{Path, PathBuf},
    process::{Child, Command, ExitStatus, Stdio},
    sync::mpsc,
    thread,
};

/// Set for the stand-in daemon, which then never ends by itself.
const STAND_IN: &str = "MUTATION_CLEANUP_STAND_IN";

/// The variable that names the runner's hook clock file (`tools/test-mutation.py`).
const CLOCK: &str = "CLIMON2_MUTATION_CLOCK";

/// A stand-in for Cargo. Its test run starts the stand-in daemon through a process that
/// exits at once, so the daemon has no live parent; on Unix the daemon leads a session of
/// its own and keeps the run's output, as `climon2-daemon` keeps its stderr. Then the run
/// hangs when `MUTATION_CLEANUP_MODE` is `hang`. When it is `reap`, the run kills the
/// daemon and fails unless it is gone within five seconds, as `climon2-fixtures`' leak
/// tests wait for the orphans they kill. Otherwise the run passes. Each test run records
/// its temporary-folder variables in `temp.txt`, and a run that hangs writes `hanging`
/// once it has started the daemon, then waits forever.
const CARGO: &str = r#"
import os
from pathlib import Path
import signal
import subprocess
import sys
import time

if "--no-run" in sys.argv:
    raise SystemExit(0)
if sys.argv[1:] != ["start"]:
    Path("temp.txt").write_text(
        "\n".join(os.environ.get(name, "") for name in ["TMPDIR", "TMP", "TEMP", "CLIMON2_TEST_TMP"])
    )
if sys.argv[1:] == ["start"]:
    if os.name == "nt":
        options = {"creationflags": 0x00000008 | 0x00000200}  # DETACHED_PROCESS, new group
    else:
        options = {"start_new_session": True}
    daemon = subprocess.Popen(
        [os.environ["MUTATION_CLEANUP_DAEMON"], "--exact", "stand_in_daemon", "--ignored"],
        **options,
    )
    Path("daemon.pid").write_text(str(daemon.pid))
    raise SystemExit(0)
subprocess.run([sys.executable, __file__, "start"], check=True)
if os.environ["MUTATION_CLEANUP_MODE"] == "hang":
    Path("hanging").write_text("")
    while True:
        time.sleep(3600)
if os.environ["MUTATION_CLEANUP_MODE"] == "reap":
    daemon = int(Path("daemon.pid").read_text())
    os.kill(daemon, signal.SIGKILL)
    deadline = time.monotonic() + 5
    while True:
        try:
            # Succeeds for a zombie, as Rust's `kill(pid, None)` does.
            os.kill(daemon, 0)
        except ProcessLookupError:
            break
        if time.monotonic() > deadline:
            raise SystemExit(f"killed orphan {daemon} survived")
        time.sleep(0.01)
"#;

/// Not a test: the stand-in daemon, a copy of this binary, run with `STAND_IN` set.
#[test]
#[ignore = "the stand-in daemon that the tests below start"]
fn stand_in_daemon() {
    if env::var_os(STAND_IN).is_some() {
        loop {
            thread::park();
        }
    }
}

fn python() -> PathBuf {
    env::var_os("CLIMON2_QUALITY_PYTHON")
        .unwrap_or_else(|| if cfg!(windows) { "python" } else { "python3" }.into())
        .into()
}

/// A workspace whose warm build holds the stand-in daemon's executable, and a Cargo that
/// starts it.
struct Fixture {
    temp: tempfile::TempDir,
    cargo: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let build = temp.path().join("workspace/target/mutation-tests");
        fs::create_dir_all(&build).unwrap();
        fs::copy(
            env::current_exe().unwrap(),
            build.join(format!("stand-in-daemon{}", env::consts::EXE_SUFFIX)),
        )
        .unwrap();
        let script = temp.path().join("cargo.py");
        fs::write(&script, CARGO).unwrap();
        let cargo = cargo_running(&script);
        Self { temp, cargo }
    }

    fn workspace(&self) -> PathBuf {
        self.temp.path().join("workspace")
    }

    /// A mutant's run in `mode`, under `timeouts` when given, with its output piped as the
    /// mutator pipes it.
    fn run(&self, mode: &str, timeouts: Option<&str>) -> Run {
        self.run_with(mode, timeouts, |_| {}, || {})
    }

    /// As [`Fixture::run`], with `configure` applied to the runner's command, and `during`
    /// called once the runner has started.
    fn run_with(
        &self,
        mode: &str,
        timeouts: Option<&str>,
        configure: impl FnOnce(&mut Command),
        during: impl FnOnce(),
    ) -> Run {
        let script = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .join("tools/test-mutation.py");
        let daemon = self.workspace().join(format!(
            "target/mutation-tests/stand-in-daemon{}",
            env::consts::EXE_SUFFIX
        ));
        let mut command = Command::new(python());
        command
            .arg(script)
            .current_dir(self.workspace())
            .env("CLIMON2_MUTATION_CARGO", &self.cargo)
            .env("MUTATION_CLEANUP_DAEMON", daemon)
            .env("MUTATION_CLEANUP_MODE", mode)
            .env(STAND_IN, "1")
            .env_remove("CLIMON2_MUTATION_SUITE")
            .env_remove("CLIMON2_MUTATION_STAGE_TIMEOUTS")
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if let Some(timeouts) = timeouts {
            let path = self.temp.path().join("stage-timeouts.json");
            fs::write(&path, timeouts).unwrap();
            command.env("CLIMON2_MUTATION_STAGE_TIMEOUTS", path);
        }
        in_own_group(&mut command);
        command.env_remove(CLOCK);
        configure(&mut command);
        let mut runner = Started(command.spawn().unwrap());
        let output = drain(&mut runner.0);
        during();
        let status = wait_for("the run's end", || runner.0.try_wait().unwrap());
        let daemon = Daemon(fs::read_to_string(self.workspace().join("daemon.pid")).unwrap());
        // The run sweeps the daemon before it ends; the system may take a moment to remove it.
        wait_for(
            &format!("the stand-in daemon {} to be gone", daemon.0),
            || (!exists(&daemon.0)).then_some(()),
        );
        // The mutator reads until every holder of its pipe has closed it.
        let output = wait_for("every holder of the run's output to close it", || {
            output.try_recv().ok()
        });
        Run { status, output }
    }

    /// The hook clock file of a run that [`Fixture::set_clock`] moves.
    fn clock(&self) -> PathBuf {
        self.temp.path().join("clock")
    }

    /// From now on, the clock of a run whose hook names [`Fixture::clock`] stands `millis`
    /// milliseconds past its origin. The file holds that all at once: no reading finds it
    /// half written, and a rename that a reader holding the file blocks on Windows is tried
    /// again.
    fn set_clock(&self, millis: u64) {
        let written = self.clock().with_extension("new");
        wait_for("the clock's file to be written", || {
            fs::write(&written, format!("={millis}")).ok()?;
            fs::rename(&written, self.clock()).ok()
        });
    }
}

struct Run {
    status: ExitStatus,
    output: String,
}

/// A process the test started, killed when the test ends however it ends.
struct Started(Child);

impl Drop for Started {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// The stand-in daemon's process ID, its process killed when the test ends if it is still
/// there.
struct Daemon(String);

impl Drop for Daemon {
    fn drop(&mut self) {
        if exists(&self.0) {
            terminate(&self.0);
        }
    }
}

/// Reads the child's stdout and stderr to their ends, on threads, and sends both once done.
fn drain(child: &mut Child) -> mpsc::Receiver<String> {
    let (sender, receiver) = mpsc::channel();
    let mut stdout = child.stdout.take().unwrap();
    let mut stderr = child.stderr.take().unwrap();
    thread::spawn(move || {
        let errors = thread::spawn(move || {
            let mut text = String::new();
            let _ = stderr.read_to_string(&mut text);
            text
        });
        let mut text = String::new();
        let _ = stdout.read_to_string(&mut text);
        let _ = sender.send(text + &errors.join().unwrap());
    });
    receiver
}

#[cfg(unix)]
fn in_own_group(command: &mut Command) {
    use std::os::unix::process::CommandExt;
    command.process_group(0);
}

#[cfg(windows)]
fn in_own_group(command: &mut Command) {
    use std::os::windows::process::CommandExt;
    command.creation_flags(0x0000_0200); // CREATE_NEW_PROCESS_GROUP
}

/// An executable beside the Python `script` that runs it with its arguments.
#[cfg(unix)]
fn cargo_running(script: &Path) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let cargo = script.with_extension("");
    let staged = script.with_extension("staged");
    let text = format!(
        "#!/bin/sh\nexec \"{}\" \"{}\" \"$@\"\n",
        python().display(),
        script.display()
    );
    fs::write(&staged, text).unwrap();
    fs::set_permissions(&staged, fs::Permissions::from_mode(0o755)).unwrap();
    // Only an external `cp` opens the executable for writing, so no fork inherits a write
    // descriptor for it (ETXTBSY).
    assert!(
        Command::new("cp")
            .arg(&staged)
            .arg(&cargo)
            .status()
            .unwrap()
            .success()
    );
    cargo
}

/// A batch file beside the Python `script` that runs it with its arguments.
#[cfg(windows)]
fn cargo_running(script: &Path) -> PathBuf {
    let cargo = script.with_extension("cmd");
    let text = format!(
        "@\"{}\" \"{}\" %*\r\n",
        python().display(),
        script.display()
    );
    fs::write(&cargo, text).unwrap();
    cargo
}

#[cfg(unix)]
fn exists(pid: &str) -> bool {
    let status = Command::new("ps")
        .args(["-o", "stat=", "-p", pid])
        .output()
        .unwrap();
    // A killed process may stay a zombie until its new parent reaps it.
    status.status.success()
        && !String::from_utf8_lossy(&status.stdout)
            .trim()
            .starts_with('Z')
}

#[cfg(unix)]
fn terminate(pid: &str) {
    Command::new("kill").args(["-KILL", pid]).status().unwrap();
}

#[cfg(windows)]
fn exists(pid: &str) -> bool {
    let listing = Command::new("tasklist")
        .args(["/FI", &format!("PID eq {pid}"), "/NH", "/FO", "CSV"])
        .output()
        .unwrap();
    String::from_utf8_lossy(&listing.stdout).contains(&format!("\"{pid}\""))
}

#[cfg(windows)]
fn terminate(pid: &str) {
    Command::new("taskkill")
        .args(["/F", "/PID", pid])
        .status()
        .unwrap();
}

/// #401: a run that hangs ends at the suite's timeout, counts as killed, and takes the
/// detached daemon its tests started with it. The run's clock stands still until the
/// stage hangs, so all three seconds are left for it however slow the machine (#1722);
/// then the test moves the clock to the timeout, which alone ends the run.
#[test]
fn a_hung_run_ends_at_its_timeout_with_every_process_it_started() {
    let fixture = Fixture::new();
    fixture.set_clock(0);
    let run = fixture.run_with(
        "hang",
        Some(r#"{"suite": 3.0}"#),
        |command| {
            command.env(CLOCK, fixture.clock());
        },
        || {
            let hanging = fixture.workspace().join("hanging");
            wait_for("the stage to hang", || hanging.exists().then_some(()));
            fixture.set_clock(3_000);
        },
    );
    assert_eq!(run.status.code(), Some(124), "{}", run.output);
    assert!(
        run.output
            .contains("`--workspace` outlived its 3.0s stage timeout"),
        "{}",
        run.output
    );
}

/// #401: a run whose tests pass but leave a detached daemon behind passes, with the daemon
/// gone; with no stage timeouts, as the gate's own probes run, too.
#[test]
fn a_passing_run_leaves_no_process_behind() {
    for timeouts in [Some(r#"{"suite": 60.0}"#), None] {
        let fixture = Fixture::new();
        let run = fixture.run("pass", timeouts);
        assert!(run.status.success(), "{timeouts:?}: {}", run.output);
    }
}

/// #401: a test may kill a process it orphaned and wait until it is gone, as
/// `climon2-fixtures`' leak tests do. On Linux the script adopts orphans, so it must reap
/// them while the tests run, or the killed orphan stays a zombie and the test fails; with
/// no stage timeouts, as the gate's measurement runs, too.
#[cfg(unix)]
#[test]
fn an_orphan_the_tests_kill_is_reaped_while_they_run() {
    for timeouts in [Some(r#"{"suite": 60.0}"#), None] {
        let run = Fixture::new().run("reap", timeouts);
        assert!(run.status.success(), "{timeouts:?}: {}", run.output);
    }
}

/// #415: the tests get a temporary folder of their own, yet barely longer than the
/// caller's, as tests that bind a socket under it have a 107-byte budget for its path
/// (the Windows runtime tests need the caller's own folder plus at most 6 bytes). #978:
/// it is their test run's directory too, where a test build puts its runtime directories,
/// so those go with it.
#[test]
fn the_tests_private_temporary_folder_is_at_most_four_bytes_longer_than_the_callers() {
    let fixture = Fixture::new();
    let caller = fixture.temp.path().join("caller-temp");
    fs::create_dir(&caller).unwrap();
    let run = fixture.run_with(
        "pass",
        None,
        |command| {
            for name in ["TMPDIR", "TMP", "TEMP"] {
                command.env(name, &caller);
            }
        },
        || {},
    );
    assert!(run.status.success(), "{}", run.output);

    let recorded = fs::read_to_string(fixture.workspace().join("temp.txt")).unwrap();
    let names: Vec<_> = recorded.lines().collect();
    assert_eq!(names.len(), 4, "{recorded}");
    assert!(names.iter().all(|name| *name == names[0]), "{recorded}");
    let private = Path::new(names[0]);
    assert_eq!(private.parent(), Some(caller.as_path()), "{recorded}");
    let added = private.as_os_str().len() - caller.as_os_str().len();
    assert!(added <= 4, "{} adds {added} bytes", private.display());
    assert!(!private.exists(), "{} outlived the run", private.display());
}

/// A Linux process's name is whatever bytes its executable's file name held, so a sweep
/// must survive one that is not UTF-8, as a process on the gate's machine once had.
#[cfg(target_os = "linux")]
#[test]
fn a_process_whose_name_is_not_utf8_leaves_the_sweep_intact() {
    use std::os::unix::ffi::OsStrExt;
    let fixture = Fixture::new();
    let link = fixture
        .temp
        .path()
        .join(std::ffi::OsStr::from_bytes(b"name-\xff"));
    std::os::unix::fs::symlink(env::current_exe().unwrap(), &link).unwrap();
    let bystander = Started(
        Command::new(&link)
            .args(["--exact", "stand_in_daemon", "--ignored"])
            .env(STAND_IN, "1")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    );
    renamed(bystander.0.id());

    let run = fixture.run("pass", None);
    assert!(run.status.success(), "{}", run.output);
}

/// Waits until the exec of process `pid` has given it its name that is not UTF-8. `spawn`
/// returns once the child's exec has let go of the parent's memory, which the kernel does
/// before it renames the child, so a first read can still find the forked test thread's
/// name.
#[cfg(target_os = "linux")]
fn renamed(pid: u32) {
    wait_for("the bystander's exec to rename it", || {
        let name = fs::read(format!("/proc/{pid}/comm")).unwrap();
        name.contains(&0xff).then_some(())
    });
}
