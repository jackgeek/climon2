//! `tools/parallel-tests.py` against a real Cargo and a small workspace: it must run what
//! `cargo test` runs, as Cargo runs it, only several test programs at once.
#![cfg(unix)]

#[path = "../../crates/climon2-test-term/src/give_up.rs"]
mod give_up;

use give_up::wait_for;
use std::{
    fs,
    os::unix::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    thread,
    time::{Duration, Instant},
};

/// Only a hung fixture reaches this: every wait here ends on its event.
const GIVE_UP: Duration = Duration::from_secs(300);

/// A test that notes its start in `$FIXTURE_NOTES/<name>`, then waits for the file
/// `$FIXTURE_NOTES/<awaited>` where `FIXTURE_AWAIT_<name>` names one, and fails where
/// `FIXTURE_FAIL` names it. It also checks that it runs as Cargo runs a test program.
fn noting_test(name: &str) -> String {
    format!(
        r#"
#[test]
fn {name}() {{
    use std::{{env, fs, path::Path, thread, time::{{Duration, Instant}}}};
    let notes = env::var("FIXTURE_NOTES").unwrap();
    assert_eq!(env::current_dir().unwrap(), Path::new(env!("CARGO_MANIFEST_DIR")));
    assert_eq!(env::var("CARGO_MANIFEST_DIR").unwrap(), env!("CARGO_MANIFEST_DIR"));
    assert_eq!(env::var("CARGO_PKG_NAME").unwrap(), env!("CARGO_PKG_NAME"));
    assert!(env::var_os("CARGO").is_some());
    assert_eq!(env::var_os("CLIMON2_TEST_JOBS"), None);
    assert_eq!(env::var_os("CLIMON2_TESTS_ABANDON"), None);
    assert_eq!(env::var_os("CLIMON2_TEST_PROGRAM_TIMES"), None);
    assert_eq!(env::var_os("CLIMON2_TEST_PROGRAM_TIMEOUTS"), None);
    assert_eq!(env::var_os("CLIMON2_TEST_UNIT_BUDGET"), None);
    assert_eq!(env::args().nth(1).as_deref(), Some("--test-threads=1"));
    fs::write(Path::new(&notes).join("{name}"), std::process::id().to_string()).unwrap();
    if let Ok(awaited) = env::var("FIXTURE_AWAIT_{name}") {{
        let started = Instant::now();
        while !Path::new(&notes).join(&awaited).exists() {{
            assert!(started.elapsed() < Duration::from_secs(300), "{{awaited}} never came");
            thread::sleep(Duration::from_millis(5));
        }}
    }}
    assert_ne!(env::var("FIXTURE_FAIL").as_deref(), Ok("{name}"), "told to fail");
}}
"#
    )
}

/// A workspace of two packages, `first` and `second`. Cargo starts their test programs in
/// this order: `first`'s unit tests (`first_unit`), its integration test (`first_meet`),
/// `second`'s unit tests (`second_unit`) and its integration test (`second_meet`); then
/// `first`'s one documentation test.
struct Workspace {
    temp: tempfile::TempDir,
}

impl Workspace {
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        fs::write(
            root.join("Cargo.toml"),
            "[workspace]\nmembers = [\"first\", \"second\"]\nresolver = \"3\"\n",
        )
        .unwrap();
        for name in ["first", "second"] {
            let package = root.join(name);
            fs::create_dir_all(package.join("src")).unwrap();
            fs::create_dir_all(package.join("tests")).unwrap();
            fs::write(
                package.join("Cargo.toml"),
                format!("[package]\nname = \"{name}\"\nversion = \"1.2.3\"\nedition = \"2024\"\n"),
            )
            .unwrap();
            let documented = "/// ```\n/// assert_eq!(first::one(), 1);\n/// ```\n";
            let library = format!(
                "{}pub fn one() -> u8 {{ 1 }}\n#[cfg(test)]\nmod tests {{ {} }}\n",
                if name == "first" { documented } else { "" },
                noting_test(&format!("{name}_unit"))
            );
            fs::write(package.join("src/lib.rs"), library).unwrap();
            fs::write(
                package.join("tests/meet.rs"),
                noting_test(&format!("{name}_meet")),
            )
            .unwrap();
        }
        fs::create_dir(root.join("notes")).unwrap();
        Self { temp }
    }

    fn notes(&self) -> PathBuf {
        self.temp.path().join("notes")
    }

    fn noted(&self, name: &str) -> bool {
        self.notes().join(name).exists()
    }

    /// `parallel-tests.py` on this workspace with `jobs` programs at once and
    /// `arguments` for Cargo, in a build and environment of its own.
    fn command(&self, jobs: &str, arguments: &[&str]) -> Command {
        self.command_of(&script(), "1", jobs, arguments)
    }

    /// [`Workspace::command`] with `script` for `parallel-tests.py`, each program running
    /// its tests on `threads` threads.
    fn command_of(&self, script: &Path, threads: &str, jobs: &str, arguments: &[&str]) -> Command {
        let mut command = Command::new(
            std::env::var_os("CLIMON2_QUALITY_PYTHON").unwrap_or_else(|| "python3".into()),
        );
        command
            .arg(script)
            .arg(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()))
            .arg(jobs)
            .args(["--workspace", "--offline"])
            .args(arguments)
            .args(["--", &format!("--test-threads={threads}")])
            .current_dir(self.temp.path())
            .env("FIXTURE_NOTES", self.notes())
            // What the quality scripts set, which no test program may see.
            .env("CLIMON2_TEST_JOBS", jobs)
            .env_remove("CLIMON2_TESTS_ABANDON")
            .env_remove("CLIMON2_TEST_PROGRAM_TIMES")
            .env_remove("CLIMON2_TEST_PROGRAM_TIMEOUTS")
            .env_remove("CLIMON2_TEST_UNIT_BUDGET")
            .env_remove("FIXTURE_FAIL");
        // A gate's coverage run builds instrumented, into its own folder.
        for inherited in [
            "CARGO_BUILD_BUILD_DIR",
            "CARGO_BUILD_TARGET_DIR",
            "CARGO_ENCODED_RUSTFLAGS",
            "CARGO_TARGET_DIR",
            "LLVM_PROFILE_FILE",
            "RUSTC_WORKSPACE_WRAPPER",
            "RUSTC_WRAPPER",
            "RUSTFLAGS",
        ] {
            command.env_remove(inherited);
        }
        command
    }
}

fn script() -> PathBuf {
    let xtask = Path::new(env!("CARGO_MANIFEST_DIR"));
    xtask.parent().unwrap().join("tools/parallel-tests.py")
}

fn text(output: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

/// Gate speed-up (2026-12-02): the test programs run at once, not one after another. Each
/// integration test here ends only when the other has started, so one at a time they
/// would never end. Everything `cargo test` runs still runs, the documentation test
/// included, each program as Cargo starts it (the fixture's tests check their folder,
/// environment and arguments), and its output is printed under Cargo's `Running` line.
#[test]
fn test_programs_run_at_once_as_cargo_runs_them_and_documentation_tests_still_run() {
    let workspace = Workspace::new();
    let output = workspace
        .command("4", &[])
        .env("FIXTURE_AWAIT_first_meet", "second_meet")
        .env("FIXTURE_AWAIT_second_meet", "first_meet")
        .output()
        .unwrap();
    let text = text(&output);
    assert!(output.status.success(), "{text}");
    for name in ["first_unit", "first_meet", "second_unit", "second_meet"] {
        assert!(workspace.noted(name), "{name}: {text}");
        assert!(text.contains(&format!("{name} ... ok")), "{text}");
    }
    assert!(text.contains("Doc-tests first"), "{text}");
    assert!(
        text.contains("test first/src/lib.rs - one (line 1) ... ok"),
        "{text}"
    );
    let running = text
        .lines()
        .filter(|line| line.trim_start().starts_with("Running "))
        .count();
    assert_eq!(running, 4, "{text}");
    assert!(
        text.contains("Running unittests src/lib.rs (target/debug/deps/first-"),
        "{text}"
    );
    assert!(text.contains("Ran 4 test programs, 4 at a time"), "{text}");
}

/// A failed program fails the run with Cargo's status and is named as Cargo names it, and
/// no further program starts: unless `--no-fail-fast` asks for every program.
#[test]
fn a_failed_program_fails_the_run_and_stops_it_unless_told_to_go_on() {
    for (extra, later_ran) in [(&[][..], false), (&["--no-fail-fast"][..], true)] {
        let workspace = Workspace::new();
        let output = workspace
            .command("1", extra)
            .env("FIXTURE_FAIL", "first_meet")
            .output()
            .unwrap();
        let text = text(&output);
        assert_eq!(output.status.code(), Some(101), "{text}");
        assert!(text.contains("first_meet ... FAILED"), "{text}");
        assert!(
            text.contains("error: test failed, to rerun pass `-p first --test meet`"),
            "{text}"
        );
        assert!(workspace.noted("first_unit"), "{text}");
        assert_eq!(workspace.noted("second_unit"), later_ran, "{text}");
        assert_eq!(workspace.noted("second_meet"), later_ran, "{text}");
    }
    let workspace = Workspace::new();
    let output = workspace
        .command("1", &[])
        .env("FIXTURE_FAIL", "second_unit")
        .output()
        .unwrap();
    let text = text(&output);
    assert_eq!(output.status.code(), Some(101), "{text}");
    assert!(
        text.contains("error: test failed, to rerun pass `-p second --lib`"),
        "{text}"
    );
}

/// A build that fails, or `--no-run`, never starts a test program; the status is Cargo's.
#[test]
fn a_failed_build_and_a_build_alone_start_no_program() {
    let workspace = Workspace::new();
    let built = workspace.command("2", &["--no-run"]).output().unwrap();
    assert!(built.status.success(), "{}", text(&built));
    assert!(!workspace.noted("first_unit"));

    fs::write(
        workspace.temp.path().join("second/src/lib.rs"),
        "not rust\n",
    )
    .unwrap();
    let broken = workspace.command("2", &[]).output().unwrap();
    assert_eq!(broken.status.code(), Some(101), "{}", text(&broken));
    assert!(!workspace.noted("first_unit"), "{}", text(&broken));
}

/// A mutant's run sets `CLIMON2_TESTS_ABANDON`: the run then ends at the first failed
/// program, without waiting for the programs still running, which its caller ends.
#[test]
fn an_abandoning_run_ends_at_the_first_failure_while_other_programs_still_run() {
    let workspace = Workspace::new();
    let mut child = workspace
        .command("4", &[])
        .env("CLIMON2_TESTS_ABANDON", "1")
        // Waits for a test that never runs: only its caller ends it.
        .env("FIXTURE_AWAIT_second_meet", "nothing")
        .env("FIXTURE_AWAIT_first_unit", "second_meet")
        .env("FIXTURE_FAIL", "first_unit")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .unwrap();
    let group = child.id().to_string();
    let started = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        if started.elapsed() > GIVE_UP {
            Command::new("kill")
                .args(["-KILL", "--", &format!("-{group}")])
                .status()
                .unwrap();
            panic!("the run waited for the program that hangs");
        }
        thread::sleep(Duration::from_millis(10));
    };
    let hung = fs::read_to_string(workspace.notes().join("second_meet")).unwrap();
    let alive = Command::new("kill")
        .args(["-0", &hung])
        .status()
        .unwrap()
        .success();
    Command::new("kill")
        .args(["-KILL", "--", &format!("-{group}")])
        .status()
        .unwrap();
    assert_eq!(status.code(), Some(101));
    assert!(
        alive,
        "the hung program was gone before its caller ended it"
    );
}

/// Gate speed-up (2026-12-02): a mutant that made one test program hang held its run for
/// the whole stage's timeout, ten times the run of every program in the stage. Told
/// where, the script notes how long each passing program took, by its package and what it
/// tests, keeping a longer time already noted; and given timeouts by those names, it
/// kills a program that outlives its own, which has then failed, while the others run on.
#[test]
fn each_program_is_timed_and_one_that_outlives_its_own_timeout_is_killed() {
    let workspace = Workspace::new();
    let times = workspace.temp.path().join("times.json");
    fs::write(&times, r#"{"first tests/meet.rs": 5000.0}"#).unwrap();
    let output = workspace
        .command("4", &[])
        .env("CLIMON2_TEST_PROGRAM_TIMES", &times)
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", text(&output));
    let noted: std::collections::BTreeMap<String, f64> =
        serde_json::from_str(&fs::read_to_string(&times).unwrap()).unwrap();
    let names: Vec<_> = noted.keys().map(String::as_str).collect();
    assert_eq!(
        names,
        [
            "first tests/meet.rs",
            "first unittests src/lib.rs",
            "second tests/meet.rs",
            "second unittests src/lib.rs",
        ]
    );
    assert_eq!(
        noted["first tests/meet.rs"], 5000.0,
        "the longer time is kept"
    );
    assert!(noted["second tests/meet.rs"] < 300.0, "{noted:?}");

    let workspace = Workspace::new();
    let timeouts = workspace.temp.path().join("timeouts.json");
    let limits = r#"{"second tests/meet.rs": 1.5, "first tests/meet.rs": 600.0}"#;
    fs::write(&timeouts, limits).unwrap();
    let output = workspace
        .command("4", &["--no-fail-fast"])
        .env("CLIMON2_TEST_PROGRAM_TIMEOUTS", &timeouts)
        // Waits for a test that never runs: only its timeout ends it.
        .env("FIXTURE_AWAIT_second_meet", "nothing")
        .output()
        .unwrap();
    let text = text(&output);
    assert_eq!(output.status.code(), Some(101), "{text}");
    assert!(
        text.contains("Killed `second tests/meet.rs`: it outlived its 1.5s program timeout"),
        "{text}"
    );
    assert!(
        text.contains("error: test failed, to rerun pass `-p second --test meet`"),
        "{text}"
    );
    for passed in ["first_unit", "first_meet", "second_unit"] {
        assert!(text.contains(&format!("{passed} ... ok")), "{text}");
    }
}

/// `parallel-tests.py`, for which the limit of the program `hangs`, 1200 s, has passed once
/// both its hanging tests have begun.
const LIMIT_PASSED: &str = r#"
import importlib.util, os, subprocess, sys, time
spec = importlib.util.spec_from_file_location("parallel_tests", os.environ["FIXTURE_SCRIPT"])
script = importlib.util.module_from_spec(spec)
spec.loader.exec_module(script)
really = subprocess.Popen.wait
def wait(self, timeout=None):
    if timeout != 1200 or "/hangs-" not in self.args[0]:
        return really(self, timeout)
    notes = os.environ["FIXTURE_NOTES"]
    while not all(os.path.exists(f"{notes}/{begun}") for begun in ("b_begun", "d_begun")):
        assert self.poll() is None, "the program ended"
        time.sleep(0.01)
    raise subprocess.TimeoutExpired(self.args, timeout)
subprocess.Popen.wait = wait
sys.exit(script.main(sys.argv[1:]))
"#;

/// The tests of `hangs`. On two threads `b_hangs` and `d_hangs` hold both, so that
/// `e_waits` never starts.
const HANGS: &str = r#"
use std::{env, fs, process::Command, thread};
fn begun(test: &str) -> ! {
    fs::write(format!("{}/{test}_begun", env::var("FIXTURE_NOTES").unwrap()), "").unwrap();
    loop { thread::park() }
}
#[test]
fn a_ends() {}
#[test]
fn b_hangs() {
    let notes = env::var("FIXTURE_NOTES").unwrap();
    let orphan = format!("sleep 1000 & echo $! > {notes}/orphan");
    assert!(Command::new("sh").args(["-c", &orphan]).status().unwrap().success());
    // Its environment is empty, as macOS shows a protected system program's: it is known
    // only by the program's output, which it holds open.
    let cleared = format!("env -i sleep 1000 & echo $! > {notes}/cleared");
    assert!(Command::new("sh").args(["-c", &cleared]).status().unwrap().success());
    // Known only as this program's child: its environment is empty.
    let child = Command::new("sleep").arg("1000").env_clear().spawn().unwrap();
    fs::write(format!("{notes}/child"), child.id().to_string()).unwrap();
    begun("b")
}
#[test]
#[should_panic]
fn c_panics() { panic!("as it should") }
#[test]
fn d_hangs() { begun("d") }
#[test]
fn e_waits() {}
"#;

/// #1269: one hung test program held a gate until the job's own limit, two hours, and the
/// log did not even name it. Without timeouts of their own the programs share one limit. A
/// program that passes it is ended with everything it started, a process whose own starter
/// has ended included; what it wrote is printed, and it is named with the tests that had
/// started and not ended, and no test still to start. The other programs run on.
///
/// #1257: on the MacBook, with System Integrity Protection on, macOS hid the environment
/// of the orphan `sleep`, a protected system program, so the run left it alive. An orphan
/// with no environment is ended too, as it holds the program's output.
#[test]
fn a_program_past_the_limit_is_ended_with_what_it_started_and_names_its_unfinished_tests() {
    let workspace = Workspace::new();
    let root = workspace.temp.path();
    let passed = root.join("limit-passed.py");
    fs::write(&passed, LIMIT_PASSED).unwrap();
    fs::write(root.join("first/tests/hangs.rs"), HANGS).unwrap();
    let passes = "#[test]\nfn f_passes() {}\n";
    fs::write(root.join("second/tests/passes.rs"), passes).unwrap();
    let output = workspace
        .command_of(&passed, "2", "4", &["--test", "hangs", "--test", "passes"])
        .env("FIXTURE_SCRIPT", script())
        .output()
        .unwrap();
    let text = text(&output);
    assert_eq!(output.status.code(), Some(101), "{text}");
    for said in [
        "Killed `first tests/hangs.rs`: it outlived its 1200.0s program timeout\n",
        "Its tests that had started and not ended: b_hangs, d_hangs\n",
        "test a_ends ... ok\n",
        "error: test failed, to rerun pass `-p first --test hangs`",
        "test f_passes ... ok\n",
    ] {
        assert!(text.contains(said), "{said}: {text}");
    }
    for started in ["child", "orphan", "cleared"] {
        let pid = fs::read_to_string(workspace.notes().join(started)).unwrap();
        let gone = || {
            let mut asked = Command::new("kill");
            let asked = asked
                .args(["-0", pid.trim()])
                .stderr(Stdio::null())
                .status();
            (!asked.unwrap().success()).then_some(())
        };
        // Killed, it is gone once its new parent has collected it.
        wait_for(&format!("the end of {started}"), gone);
    }
}

/// Gate speed-up (2026-12-02): one slow unit test sets what every mutant that makes its
/// program wait costs, and twice nobody saw one arrive. Given a budget, the script
/// reports each passing unit-test program that took longer, with its slowest tests; an
/// integration-test program is not a unit-test program, and without a budget nothing is
/// reported.
#[test]
fn a_unit_test_program_over_the_budget_is_reported_with_its_slowest_tests() {
    let workspace = Workspace::new();
    let output = workspace
        .command("4", &[])
        .env("CLIMON2_TEST_UNIT_BUDGET", "0")
        .output()
        .unwrap();
    let said = text(&output);
    assert!(output.status.success(), "{said}");
    let slow: Vec<_> = said
        .lines()
        .filter(|line| line.starts_with("Slow unit tests: "))
        .collect();
    assert_eq!(slow.len(), 2, "{said}");
    for package in ["first", "second"] {
        let start = format!("Slow unit tests: `{package} unittests src/lib.rs` took ");
        let line = slow.iter().find(|line| line.starts_with(&start));
        let line = line.unwrap_or_else(|| panic!("{package}: {said}"));
        let tests = format!("its slowest: tests::{package}_unit 0.");
        assert!(
            line.contains("over the 0.0s a unit-test program may take"),
            "{line}"
        );
        assert!(line.contains(&tests), "{line}");
    }

    let workspace = Workspace::new();
    let output = workspace.command("4", &[]).output().unwrap();
    assert!(!text(&output).contains("Slow unit tests"), "no budget");
    let within = workspace
        .command("4", &[])
        .env("CLIMON2_TEST_UNIT_BUDGET", "600")
        .output()
        .unwrap();
    assert!(!text(&within).contains("Slow unit tests"), "within it");
}

/// `parallel-tests.py`, for which the program timeout of `twin` in the build `build`, 600
/// s, has passed once its test has begun (its listing of its tests is no run). Where `FIXTURE_HANG` is set, the longer timeout
/// its unmutated twin gives it has passed too, once that twin has ended.
const TIMEOUT_PASSED: &str = r#"
import importlib.util, os, subprocess, sys, time
spec = importlib.util.spec_from_file_location("parallel_tests", os.environ["FIXTURE_SCRIPT"])
script = importlib.util.module_from_spec(spec)
spec.loader.exec_module(script)
really = subprocess.Popen.wait
def wait(self, timeout=None):
    mutant = "/build/" in self.args[0] and "/twin-" in self.args[0] and "--list" not in self.args
    if timeout is None or not mutant:
        return really(self, timeout)
    notes = os.environ["FIXTURE_NOTES"]
    if timeout == 600:
        while not os.path.exists(f"{notes}/mutant_begun"):
            if self.poll() is not None:
                return really(self, timeout)
            time.sleep(0.01)
        raise subprocess.TimeoutExpired(self.args, timeout)
    if "FIXTURE_HANG" not in os.environ:
        return really(self, timeout)
    assert os.path.exists(f"{notes}/twin_ran"), "held before its twin ran"
    raise subprocess.TimeoutExpired(self.args, timeout)
subprocess.Popen.wait = wait
sys.exit(script.main(sys.argv[1:]))
"#;

/// A test that passes at once in the unchanged build, `twin-build`, or with
/// `FIXTURE_TWIN_FAILS` fails there. Elsewhere, as the mutant, it waits for its twin to
/// have run, or with `FIXTURE_HANG` for ever.
const TWIN: &str = r#"
use std::{env, fs, path::Path, thread, time::{Duration, Instant}};
#[test]
fn twin() {
    assert_eq!(env::var_os("CLIMON2_TEST_TWIN"), None);
    let notes = env::var("FIXTURE_NOTES").unwrap();
    let notes = Path::new(&notes);
    if env::current_exe().unwrap().to_string_lossy().contains("/twin-build/") {
        fs::write(notes.join("twin_ran"), "").unwrap();
        assert!(env::var_os("FIXTURE_TWIN_FAILS").is_none(), "the twin failed");
        return;
    }
    fs::write(notes.join("mutant_begun"), "").unwrap();
    if env::var_os("FIXTURE_HANG").is_some() {
        loop { thread::park() }
    }
    let started = Instant::now();
    while !notes.join("twin_ran").exists() {
        assert!(started.elapsed() < Duration::from_secs(300), "the twin never ran");
        thread::sleep(Duration::from_millis(5));
    }
}
"#;

/// Runs `first`'s `twin` test program, built into `build`, under a 600 s program timeout
/// that passes as soon as the program has begun, with its twin in `twin-build` where
/// `twin_built`, and `hang` for a mutant that never ends. `environment` goes to the run.
fn run_held(twin_built: bool, hang: bool, environment: &[(&str, &str)]) -> (Workspace, Output) {
    let workspace = Workspace::new();
    let root = workspace.temp.path();
    fs::write(root.join("first/tests/twin.rs"), TWIN).unwrap();
    let passed = root.join("timeout-passed.py");
    fs::write(&passed, TIMEOUT_PASSED).unwrap();
    let build = root.join("build");
    let target = ["--test", "twin", "--target-dir"];
    let built = workspace
        .command(
            "1",
            &[&target[..], &[build.to_str().unwrap(), "--no-run"]].concat(),
        )
        .output()
        .unwrap();
    assert!(built.status.success(), "{}", text(&built));
    if twin_built {
        let copied = Command::new("cp")
            .arg("-a")
            .arg(&build)
            .arg(root.join("twin-build"))
            .status()
            .unwrap();
        assert!(copied.success());
    }
    let timeouts = root.join("timeouts.json");
    fs::write(&timeouts, r#"{"first tests/twin.rs": 600.0}"#).unwrap();
    let twin = serde_json::json!({
        "factor": 10.0,
        "builds": [[build.to_str().unwrap(), root.join("twin-build").to_str().unwrap()]],
    });
    let mut command = workspace.command_of(
        &passed,
        "1",
        "1",
        &[&target[..], &[build.to_str().unwrap()]].concat(),
    );
    command
        .env("FIXTURE_SCRIPT", script())
        .env("CLIMON2_TEST_PROGRAM_TIMEOUTS", &timeouts)
        .env("CLIMON2_TEST_TWIN", twin.to_string());
    if hang {
        command.env("FIXTURE_HANG", "1");
    }
    command.envs(environment.iter().copied());
    let output = command.output().unwrap();
    (workspace, output)
}

/// #1568: at the Linux gate's load a test program can outlive its timeout, measured
/// unloaded, without any fault of the mutant. So a program that outlives its timeout is not
/// failed until its twin, the same program from the unchanged build, has run under the
/// same load: it then has ten times the twin's run, or its own timeout if longer. A mutant
/// that load alone slowed ends within that and passes.
#[test]
fn a_program_past_its_timeout_is_held_to_ten_times_its_unmutated_twins_run() {
    let (_workspace, output) = run_held(true, false, &[]);
    let said = text(&output);
    assert!(output.status.success(), "{said}");
    assert!(
        said.contains(
            "`first tests/twin.rs` outlived its 600.0s program timeout, so its unmutated twin \
             ran under the same load: it took "
        ),
        "{said}"
    );
    assert!(said.contains("test twin ... ok"), "{said}");
}

/// #1568: a mutant that still has not ended once ten times its twin's run has passed is
/// killed and has failed; a program with no twin built is killed at its own timeout, as
/// before.
#[test]
fn a_held_program_that_outlives_its_twins_measure_or_has_no_twin_is_killed() {
    let (workspace, output) = run_held(true, true, &[]);
    let said = text(&output);
    assert_eq!(output.status.code(), Some(101), "{said}");
    assert!(workspace.noted("twin_ran"), "{said}");
    for expected in [
        "so its unmutated twin ran under the same load: it took ",
        "Killed `first tests/twin.rs`: it outlived its 600.0s program timeout",
        "error: test failed, to rerun pass `-p first --test twin`",
    ] {
        assert!(said.contains(expected), "{expected}: {said}");
    }

    let (workspace, output) = run_held(false, true, &[]);
    let said = text(&output);
    assert_eq!(output.status.code(), Some(101), "{said}");
    assert!(!workspace.noted("twin_ran"), "{said}");
    assert!(!said.contains("twin ran"), "{said}");
    assert!(
        said.contains("Killed `first tests/twin.rs`: it outlived its 600.0s program timeout"),
        "{said}"
    );
}

/// #1568: a twin that fails is an unchanged test failing under the same load, so it says
/// nothing of the mutant: the program then has the limit of a hung program, and what the
/// twin wrote is printed after it, where a load round finds it.
#[test]
fn a_program_whose_twin_fails_has_the_limit_of_a_hung_program() {
    let (_workspace, output) = run_held(true, false, &[("FIXTURE_TWIN_FAILS", "1")]);
    let said = text(&output);
    assert!(output.status.success(), "{said}");
    for expected in [
        "so its unmutated twin ran under the same load: it failed after ",
        "which leaves it the 1200.0s limit of a hung program. The twin wrote:\n",
        "the twin failed",
    ] {
        assert!(said.contains(expected), "{expected}: {said}");
    }
}
