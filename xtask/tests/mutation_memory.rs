#![cfg(target_os = "linux")]

//! One mutant's test program once grew to 35 GB, under the runner's own limit of 40 GB, and
//! took the whole PC's memory (#2037). `tools/test-mutation.py` must end a run of tests that
//! holds more than its limit, name the mutant and what held the memory, and never count an
//! unmutated run it ends as a mutant caught.

#[path = "../../crates/climon2-test-term/src/give_up.rs"]
mod give_up;

use give_up::wait_for;
use std::{
    fs,
    os::unix::{fs::PermissionsExt, process::CommandExt},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
};

/// A stand-in for Cargo. A build passes at once. A test run starts the processes that
/// `MUTATION_MEMORY_HELD` lists, by the MiB each holds, and waits until all hold it. A
/// process listed after `apart` has a session of its own and a parent that has exited, as
/// `climon2-daemon` has. Then the run passes where `MUTATION_MEMORY_END` is `pass`, and
/// otherwise waits forever, as only the runner may end it. `held` gets each process's ID
/// before it holds anything, as the runner may end it as soon as it does.
const CARGO: &str = r#"
import os
from pathlib import Path
import signal
import subprocess
import sys

HOLD = """
import os, signal, sys
with open("held", "a") as file:
    file.write(f"{os.getpid()}\\n")
memory = b"x" * (int(sys.argv[1]) << 20)
print("holding", flush=True)
signal.pause()
"""
if "--no-run" in sys.argv:
    raise SystemExit(0)
with open("runs", "a") as file:
    file.write(" ".join(sys.argv[1:]) + "\n")
os.environ["CARGO_PKG_NAME"] = "example"
for mebibytes in os.environ["MUTATION_MEMORY_HELD"].split():
    apart = mebibytes.startswith("apart:")
    command = [sys.executable, "-c", HOLD, mebibytes.removeprefix("apart:")]
    if apart and os.fork():
        os.wait()
        continue
    holder = subprocess.Popen(command, stdout=subprocess.PIPE, start_new_session=apart)
    holder.stdout.readline()
    if apart:
        os._exit(0)
if os.environ["MUTATION_MEMORY_END"] == "pass":
    raise SystemExit(0)
signal.pause()
"#;

/// The limit the tests give the runner, in MiB: several times what a stand-in process
/// needs for itself.
const LIMIT: &str = "128";

/// The exit status of a run ended for its memory.
const OUT_OF_MEMORY: i32 = 137;

/// Where the mutator puts a worker overlay holding one private mutated source.
const OVERLAY: &str = "target/mutation-workers/run-proof/worker-0";

const SOURCE: &str = "crates/example/src/lib.rs";

/// A workspace whose crate has a mutant in the worker's overlay, on its second line.
struct Fixture {
    temp: tempfile::TempDir,
}

/// How a run of the runner ended.
struct Run {
    code: Option<i32>,
    output: String,
    /// Each test run's `cargo` arguments.
    tested: Vec<String>,
    /// The processes that held memory.
    holders: Vec<String>,
}

/// A runner that was started. Dropped before it has ended, as when the test gives up on it,
/// it shows what the runner printed and kills its group.
struct Runner<'a> {
    child: Child,
    output: &'a Path,
}

impl Drop for Runner<'_> {
    fn drop(&mut self) {
        if let Ok(None) = self.child.try_wait() {
            let printed = fs::read_to_string(self.output).unwrap_or_default();
            eprintln!("the runner had not ended: {printed}");
            let group = libc::pid_t::try_from(self.child.id()).unwrap();
            // SAFETY: `kill` takes no pointer, and the group is the child's own.
            unsafe { libc::kill(-group, libc::SIGKILL) };
        }
    }
}

impl Fixture {
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        fs::create_dir_all(root.join("target/mutation-tests")).unwrap();
        fs::create_dir(root.join("record")).unwrap();
        for (workspace, text) in [
            (root.to_owned(), "one\ntwo\n"),
            (root.join(OVERLAY), "one\nmutant\n"),
        ] {
            let source = workspace.join(SOURCE);
            fs::create_dir_all(source.parent().unwrap()).unwrap();
            fs::write(source, text).unwrap();
            fs::write(workspace.join("crates/example/Cargo.toml"), "").unwrap();
        }
        fs::write(root.join("cargo.py"), CARGO).unwrap();
        // The shell reads the script, so a fork that still holds it open for writing cannot
        // stop it from starting (ETXTBSY).
        let cargo = root.join("cargo");
        let text = format!(
            "#!/bin/sh\nexec '{}' '{}' \"$@\"\n",
            python().display(),
            root.join("cargo.py").display()
        );
        fs::write(root.join("cargo.staged"), text).unwrap();
        let copied = Command::new("cp")
            .arg(root.join("cargo.staged"))
            .arg(&cargo)
            .status()
            .unwrap();
        assert!(copied.success());
        fs::set_permissions(&cargo, fs::Permissions::from_mode(0o755)).unwrap();
        Self { temp }
    }

    fn root(&self) -> &Path {
        self.temp.path()
    }

    /// Runs the runner in `workspace` with `arguments`, its tests holding `held`.
    fn run(&self, workspace: &Path, arguments: &[&str], held: &str, end: &str) -> Run {
        let script = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .join("tools/test-mutation.py");
        let mut command = Command::new(python());
        // A gate's own settings reach these tests too, and must not reach their runner.
        for (name, _) in std::env::vars_os() {
            if name.to_string_lossy().starts_with("CLIMON2_") {
                command.env_remove(name);
            }
        }
        let output = self.root().join("output");
        let file = fs::File::create(&output).unwrap();
        let child = command
            .arg(script)
            .args(arguments)
            .current_dir(workspace)
            .env("CLIMON2_MUTATION_CARGO", self.root().join("cargo"))
            .env("CLIMON2_MUTATION_RECORD", self.root().join("record"))
            .env("CLIMON2_MUTATION_MEMORY_LIMIT", LIMIT)
            .env("MUTATION_MEMORY_HELD", held)
            .env("MUTATION_MEMORY_END", end)
            .process_group(0)
            .stdout(Stdio::from(file.try_clone().unwrap()))
            .stderr(Stdio::from(file))
            .spawn()
            .unwrap();
        let mut runner = Runner {
            child,
            output: &output,
        };
        let status = wait_for("the runner's end", || runner.child.try_wait().unwrap());
        let lines = |name: &str| {
            let text = fs::read_to_string(workspace.join(name)).unwrap_or_default();
            text.lines().map(str::to_owned).collect()
        };
        Run {
            code: status.code(),
            output: fs::read_to_string(&output).unwrap(),
            tested: lines("runs"),
            holders: lines("held"),
        }
    }

    /// The lines of each run the runner recorded for the gate.
    fn records(&self) -> Vec<Vec<String>> {
        fs::read_dir(self.root().join("record"))
            .unwrap()
            .map(|entry| fs::read_to_string(entry.unwrap().path()).unwrap())
            .map(|text| text.lines().map(str::to_owned).collect())
            .collect()
    }
}

fn python() -> PathBuf {
    std::env::var_os("CLIMON2_QUALITY_PYTHON")
        .unwrap_or_else(|| "python3".into())
        .into()
}

/// The limit holds for all of a run's processes together, a daemon with no parent among
/// them, however little each holds. The mutant is caught by the stage that was running, no
/// later one runs, and the runner's report and the gate's record both name the mutant and
/// what held the memory.
#[test]
fn a_mutant_whose_tests_pass_the_memory_limit_is_caught_and_named() {
    for held in ["256", "64 64 apart:64"] {
        let fixture = Fixture::new();
        let run = fixture.run(&fixture.root().join(OVERLAY), &[], held, "wait");
        assert_eq!(run.code, Some(OUT_OF_MEMORY), "{held}: {}", run.output);
        assert_eq!(run.tested.len(), 1, "{held}: {:?}", run.tested);
        assert!(run.tested[0].contains("--lib"), "{held}: {:?}", run.tested);
        let named = format!("Stopped for memory: {SOURCE}:2: its tests held ");
        assert!(run.output.contains(&named), "{held}: {}", run.output);
        assert!(run.output.contains("over the limit of 128 MiB"));

        let [record] = &fixture.records()[..] else {
            panic!("{held}: not one record: {:?}", fixture.records());
        };
        assert_eq!(record[0], format!("{SOURCE}:2"));
        assert_eq!(record.last().unwrap(), "killed test --lib exit 137");
        let note = &record[record.len() - 2];
        assert!(note.starts_with("memory its tests held "), "{note}");
        // The largest process, by its size, name and the package whose test started it.
        assert!(note.contains(" MiB python"), "{note}");
        assert!(note.contains("(tests of example)"), "{note}");

        assert!(!run.holders.is_empty());
        for pid in run.holders {
            // Killed, but whoever adopted it may not have reaped it yet.
            wait_for("a process that held memory to be gone", || {
                (!Path::new("/proc").join(&pid).exists()).then_some(())
            });
        }
    }
}

/// A run within the limit is judged by its tests alone.
#[test]
fn a_run_within_the_memory_limit_passes() {
    let fixture = Fixture::new();
    let run = fixture.run(&fixture.root().join(OVERLAY), &[], "16", "pass");
    assert_eq!(run.code, Some(0), "{}", run.output);
    assert!(!run.output.contains("Stopped for memory"), "{}", run.output);
    let records = fixture.records();
    assert_eq!(records[0].last().unwrap(), "passed", "{records:?}");
}

/// The unmutated code's own runs, the mutator's baseline and the measurement of the
/// timeouts, fail and say that no mutant is to blame; they record nothing as caught.
#[test]
fn an_unmutated_run_that_passes_the_memory_limit_fails_and_catches_nothing() {
    let fixture = Fixture::new();
    let root = fixture.root().to_str().unwrap();
    let cargo = fixture.root().join("cargo");
    let measured = fixture.root().join("measured.json");
    let measurement = [
        root,
        cargo.to_str().unwrap(),
        "10",
        measured.to_str().unwrap(),
        SOURCE,
    ];
    for arguments in [&[][..], &measurement[..]] {
        let run = fixture.run(fixture.root(), arguments, "256", "wait");
        assert!(!matches!(run.code, Some(0) | None), "{}", run.output);
        let named = "Stopped for memory: the unmutated code: its tests held ";
        assert!(run.output.contains(named), "{}", run.output);
        assert_eq!(fixture.records(), Vec::<Vec<String>>::new());
        assert!(!measured.exists());
    }
}

/// Asks the runner's own `Memory` about a process that holds 64 MiB and has forked eight
/// more: what each holds, added up, is far over the limit, but they hold it together.
const FORKED: &str = r#"
import importlib.util
import os
import signal
import sys

spec = importlib.util.spec_from_file_location("test_mutation", sys.argv[1])
runner = importlib.util.module_from_spec(spec)
spec.loader.exec_module(runner)
ready, told = os.pipe()
if os.fork() == 0:
    memory = b"x" * (64 << 20)
    for _ in range(8):
        if os.fork() == 0:
            break
    os.write(told, b".")
    signal.pause()
try:
    for _ in range(9):
        os.read(ready, 1)
    started = runner.belonging(runner.processes(), os.getpid(), ())
    print("processes", len(started))
    print("added up", sum(map(runner.whole_memory, started)) > int(os.environ[runner.MEMORY_LIMIT]))
    memory = runner.Memory()
    print("over", any([memory.over() for _ in range(runner.MEMORY_ROUNDS)]), memory.passed)
finally:
    runner.adopt_orphans()
    runner.sweep([])
"#;

/// A healthy test may fork hundreds of processes from one of 30 MB. They share that memory
/// until one writes to it, so it counts once.
#[test]
fn memory_that_forked_processes_share_counts_once() {
    let script = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .join("tools/test-mutation.py");
    let run = Command::new(python())
        .args(["-c", FORKED])
        .arg(script)
        .env("CLIMON2_MUTATION_MEMORY_LIMIT", LIMIT)
        .env_remove("CLIMON2_MUTATION_CLOCK")
        .output()
        .unwrap();
    let output = String::from_utf8_lossy(&run.stdout);
    assert_eq!(
        output,
        "processes 9\nadded up True\nover False None\n",
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
}
