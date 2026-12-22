#![cfg(unix)]

#[path = "../../crates/climon2-test-term/src/give_up.rs"]
mod give_up;

use give_up::wait_for;
use std::{
    ffi::OsString,
    fs,
    os::unix::{fs::PermissionsExt, process::CommandExt},
    path::{Path, PathBuf},
    process::{Child, Command, ExitStatus, Stdio},
};

/// The timeout of a stage or suite that must end within it: minutes, which no machine is
/// slow enough to use up (#1191).
const MINUTES: f64 = 600.0;

/// What `attempt` proves with a short timeout, in seconds. A timeout runs from Cargo's
/// start, and a loaded machine can use it up before Cargo has come to the test the timeout
/// is meant to cut. Such an attempt proves nothing and gives None, and the next has a
/// longer one, so a slow machine only makes the test slow (#1191). The longest leaves a
/// fixture that outlasts it twice within the give-up limit.
fn with_a_short_timeout<T>(attempt: impl FnMut(f64) -> Option<T>) -> T {
    [3.0, 12.0, 48.0, 96.0]
        .into_iter()
        .find_map(attempt)
        .expect("every attempt was cut before it came to what the test is about")
}

struct Fixture {
    directory: tempfile::TempDir,
    /// How many test programs each suite runs at once (`CLIMON2_TEST_JOBS`); None for
    /// `cargo test`'s one at a time.
    at_once: Option<&'static str>,
    /// How many tests each test program runs at once (`RUST_TEST_THREADS`).
    threads: &'static str,
}

/// The thread counts a report is tried with. With one, libtest prints a test's name as the
/// test starts and its result once it ends, with whatever the test printed between them, and
/// never warns that a test runs long (#1192).
const THREADS: [&str; 2] = ["1", "4"];

impl Fixture {
    fn new(test: &str) -> Self {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        fs::create_dir(root.join("src")).unwrap();
        fs::write(
            root.join("Cargo.toml"),
            "[package]\nname = \"load-fixture\"\nversion = \"0.0.0\"\nedition = \"2024\"\n[workspace]\n",
        )
        .unwrap();
        fs::write(
            root.join("Cargo.lock"),
            "version = 4\n[[package]]\nname = \"load-fixture\"\nversion = \"0.0.0\"\n",
        )
        .unwrap();
        fs::write(root.join("src/lib.rs"), test).unwrap();
        Self {
            directory,
            at_once: None,
            threads: "4",
        }
    }

    fn at_once(mut self, jobs: Option<&'static str>) -> Self {
        self.at_once = jobs;
        self
    }

    fn threads(mut self, threads: &'static str) -> Self {
        self.threads = threads;
        self
    }

    fn root(&self) -> &Path {
        self.directory.path()
    }

    fn command(&self, workers: usize, rounds: usize, timeout_factor: &str) -> Command {
        self.configure(Command::new(python()), workers, rounds, timeout_factor)
    }

    /// Gives `command`, which runs Python, the measurement script and its arguments.
    fn configure(
        &self,
        mut command: Command,
        workers: usize,
        rounds: usize,
        timeout_factor: &str,
    ) -> Command {
        let script = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .join("tools/check-mutation-load.py");
        let forbidden = self.root().join("forbidden-target");
        // As `test-mutation.py` measures them: none unless a test wrote its own.
        let stages = self.root().join("stage-timeouts.json");
        if !stages.exists() {
            fs::write(&stages, "{}").unwrap();
        }
        command
            .arg(script)
            .arg(self.root())
            .arg(env!("CARGO"))
            .args(["--workers", &workers.to_string()])
            .args(["--rounds", &rounds.to_string()])
            .args(["--timeout-factor", timeout_factor])
            .arg("--stage-timeouts")
            .arg(stages)
            .env("CARGO_TARGET_DIR", &forbidden)
            .env("CARGO_BUILD_TARGET_DIR", &forbidden)
            .env("CARGO_BUILD_BUILD_DIR", &forbidden)
            .env("RUST_TEST_THREADS", self.threads)
            .env_remove("CLIMON2_TEST_JOBS");
        if let Some(jobs) = self.at_once {
            command.env("CLIMON2_TEST_JOBS", jobs);
        }
        command
    }

    /// Measures with a timeout far beyond any fixture suite's duration under load.
    fn measure(&self, workers: usize, rounds: usize) -> (bool, String) {
        self.measure_with_timeout_factor(workers, rounds, "1000")
    }

    fn measure_with_timeout_factor(
        &self,
        workers: usize,
        rounds: usize,
        timeout_factor: &str,
    ) -> (bool, String) {
        let output = self.root().join("output");
        let mut measurement = spawn(&mut self.command(workers, rounds, timeout_factor), &output);
        let status = measurement.ended();
        (status.success(), fs::read_to_string(output).unwrap())
    }

    /// Everything a measurement leaves in the workspace's target directory.
    fn target_entries(&self) -> Vec<String> {
        let mut entries: Vec<_> = fs::read_dir(self.root().join("target"))
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        entries.sort();
        entries
    }

    fn logs(&self) -> Vec<PathBuf> {
        let runs = fs::read_dir(self.root().join("target/flake-logs")).unwrap();
        runs.flat_map(|run| fs::read_dir(run.unwrap().path()).unwrap())
            .map(|entry| entry.unwrap().path())
            .collect()
    }
}

fn python() -> OsString {
    std::env::var_os("CLIMON2_QUALITY_PYTHON").unwrap_or_else(|| "python3".into())
}

/// A measurement that was started. Dropped before it has ended, as when its test gives up
/// on it, it shows what the measurement printed and sends it SIGTERM, which has it kill its
/// suites and remove its worker builds.
struct Measurement {
    child: Child,
    output: PathBuf,
}

impl Measurement {
    fn running(&mut self) -> bool {
        self.child.try_wait().unwrap().is_none()
    }

    fn ended(&mut self) -> ExitStatus {
        wait_for("the measurement's end", || self.child.try_wait().unwrap())
    }

    fn signal(&self, name: &str) {
        signal(
            &format!("os.kill(pid, signal.{name})"),
            &self.child.id().to_string(),
        );
    }

    /// SIGKILLs the measurement's process group, then reaps the measurement.
    fn kill_group(&mut self) {
        signal(
            "os.killpg(pid, signal.SIGKILL)",
            &self.child.id().to_string(),
        );
        self.child.wait().unwrap();
    }
}

impl Drop for Measurement {
    fn drop(&mut self) {
        if let Ok(None) = self.child.try_wait() {
            let printed = fs::read_to_string(&self.output).unwrap_or_default();
            eprintln!("the measurement had not ended: {printed}");
            self.signal("SIGTERM");
        }
    }
}

/// Starts a measurement in a process group of its own. Its suites start sessions of their
/// own, so signals to that group reach only the measurement.
fn spawn(command: &mut Command, output: &Path) -> Measurement {
    let file = fs::File::create(output).unwrap();
    let child = command
        .process_group(0)
        .stdout(Stdio::from(file.try_clone().unwrap()))
        .stderr(Stdio::from(file))
        .spawn()
        .unwrap();
    Measurement {
        child,
        output: output.to_owned(),
    }
}

/// Runs the Python `action` with `pid` bound, unless that process (group) is already gone.
fn signal(action: &str, pid: &str) {
    let script = format!(
        "import os, signal, sys\npid = int(sys.argv[1])\ntry:\n    {action}\nexcept ProcessLookupError:\n    pass"
    );
    let status = Command::new(python())
        .args(["-c", &script])
        .arg(pid)
        .status()
        .unwrap();
    assert!(status.success());
}

fn process_exists(pid: &str) -> bool {
    Command::new(python())
        .args(["-c", "import os, sys\nos.kill(int(sys.argv[1]), 0)"])
        .arg(pid)
        .stderr(Stdio::null())
        .status()
        .unwrap()
        .success()
}

/// Waits for each process to exit.
fn assert_exited(pids: &[String]) {
    wait_for("the suites' processes to exit", || {
        (!pids.iter().any(|pid| process_exists(pid))).then_some(())
    });
}

/// Fixture tests that block in every worker, recording their suite's process group.
const BLOCKED: &str = r#"
#[test]
fn blocked_under_load() {
    use std::{fs, thread, time::Duration};
    let root = std::env::current_dir().unwrap();
    let executable = std::env::current_exe().unwrap();
    let worker = executable.ancestors().nth(3).unwrap().file_name().unwrap();
    if worker == "mutation-tests" {
        return;
    }
    // Cargo leads its suite's session, so Cargo's process ID names the suite's process group.
    let recording = root.join(worker).with_extension("suite");
    fs::write(&recording, std::os::unix::process::parent_id().to_string()).unwrap();
    fs::create_dir_all(root.join("suites")).unwrap();
    fs::rename(recording, root.join("suites").join(worker)).unwrap();
    // Past the give-up limit of the test that interrupts it.
    thread::sleep(Duration::from_secs(600));
    panic!("the measurement was not interrupted");
}
"#;

/// Starts `measurement` of the `BLOCKED` fixture with two workers and waits until both
/// block. Returns the measurement and its suites' process groups.
fn start_blocked(fixture: &Fixture, mut command: Command) -> (Measurement, Vec<String>) {
    let output = fixture.root().join("blocked-output");
    let mut measurement = spawn(&mut command, &output);
    let suites = fixture.root().join("suites");
    wait_for("both workers to block", || {
        let blocked = fs::read_dir(&suites).map_or(0, Iterator::count) == 2;
        assert!(
            blocked || measurement.running(),
            "both workers did not start: {}",
            fs::read_to_string(&output).unwrap()
        );
        blocked.then_some(())
    });
    let groups = fs::read_dir(&suites)
        .unwrap()
        .map(|entry| fs::read_to_string(entry.unwrap().path()).unwrap())
        .collect();
    (measurement, groups)
}

#[test]
fn clean_workspace_passes_and_keeps_each_run_log() {
    let fixture = Fixture::new(
        r#"
#[test]
fn clean_fixture() {
    use std::{fs, thread, time::{Duration, Instant}};
    let executable = std::env::current_exe().unwrap();
    let build = executable.ancestors().nth(3).unwrap();
    let worker = build.file_name().unwrap().to_str().unwrap();
    if worker == "mutation-tests" {
        return;
    }
    let previous = fs::read_to_string(build.join("warm-proof")).unwrap();
    assert!(previous == "warm seed" || previous == worker, "{previous}");
    fs::write(build.join("warm-proof"), worker).unwrap();
    let round_file = build.join("round");
    let round = if round_file.exists() {
        fs::read_to_string(&round_file).unwrap().parse::<usize>().unwrap() + 1
    } else {
        1
    };
    fs::write(&round_file, round.to_string()).unwrap();
    let arrivals = std::env::current_dir().unwrap().join(
        format!("{}-round-{round}", build.parent().unwrap().file_name().unwrap().to_str().unwrap())
    );
    fs::create_dir_all(&arrivals).unwrap();
    fs::write(arrivals.join(worker), "").unwrap();
    // Past the give-up limit of the test that runs this.
    let deadline = Instant::now() + Duration::from_secs(600);
    while fs::read_dir(&arrivals).unwrap().count() != 2 {
        assert!(Instant::now() < deadline, "the two workers did not overlap");
        thread::sleep(Duration::from_millis(10));
    }
}
"#,
    );
    let warm = fixture.root().join("target/mutation-tests");
    fs::create_dir_all(&warm).unwrap();
    fs::write(warm.join("warm-proof"), "warm seed").unwrap();
    let (success, output) = fixture.measure(2, 2);
    assert!(success, "{output}");
    for round in ["1/2", "2/2"] {
        // Whatever the round took, the report says it in seconds.
        seconds_after(&output, &format!("round {round}: 0/2 suites failed in "));
    }
    let logs = fixture.logs();
    assert_eq!(logs.len(), 6, "{logs:?}");
    for log in logs
        .iter()
        .filter(|log| log.file_name().unwrap() != "warm.log")
    {
        let text = fs::read_to_string(log).unwrap();
        assert!(text.contains("test clean_fixture ... ok"), "{text}");
        assert!(!text.contains("Compiling load-fixture"), "{text}");
        assert!(text.contains("exit=0"), "{text}");
    }
    assert_eq!(
        fs::read_to_string(warm.join("warm-proof")).unwrap(),
        "warm seed"
    );
    assert!(
        !warm.join("round").exists(),
        "workers shared the warm build"
    );
    assert!(!fixture.root().join("forbidden-target").exists());
    let (success, output) = fixture.measure(2, 2);
    assert!(success, "{output}");
    assert_eq!(
        fixture.logs().len(),
        12,
        "a later check discarded earlier logs"
    );
}

/// Fixture library code: whether this test binary runs in a worker's copy of the warm build.
const UNDER_LOAD: &str = r#"
pub fn under_load() -> bool {
    let executable = std::env::current_exe().unwrap();
    let build = executable.ancestors().nth(3).unwrap();
    build.file_name().unwrap().to_str().unwrap().starts_with("worker-")
}
"#;

/// Also where each suite runs several test programs at once (gate speed-up, 2026-12-02):
/// the report names the same tests and targets.
#[test]
fn load_sensitive_failures_are_named_concisely_without_retrying() {
    for threads in THREADS {
        for at_once in [None, Some("3")] {
            load_sensitive_failures_are_named(at_once, threads);
        }
    }
}

fn load_sensitive_failures_are_named(at_once: Option<&'static str>, threads: &'static str) {
    // The first failure prints past libtest's capture, as a test's child process does, and
    // leaves its line open.
    let fixture = Fixture::new(&format!(
        "{UNDER_LOAD}\
         #[test]\nfn first_failure() {{\n\
             std::io::Write::write_all(&mut std::io::stdout(), b\"one line\\nand more \").unwrap();\n\
             assert!(!under_load(), \"first defect\");\n\
         }}\n\
         #[test]\nfn second_failure() {{ assert!(!under_load(), \"second defect\"); }}\n\
         #[test]\n#[should_panic]\nfn third_failure() {{ assert!(under_load()); }}\n\
         #[test]\nfn passing_neighbor() {{}}\n"
    ))
    .at_once(at_once)
    .threads(threads);
    fs::create_dir(fixture.root().join("tests")).unwrap();
    fs::write(
        fixture.root().join("tests/other.rs"),
        "#[test]\nfn integration_failure() { assert!(!load_fixture::under_load(), \"integration defect\"); }\n",
    )
    .unwrap();
    fs::write(
        fixture.root().join("tests/crash.rs"),
        "#[test]\nfn crashing_test() { if load_fixture::under_load() { std::process::abort(); } }\n",
    )
    .unwrap();
    let (success, output) = fixture.measure(2, 3);
    assert!(!success, "{output}");
    for name in [
        "first_failure",
        "second_failure",
        "third_failure",
        "integration_failure",
        "--test crash",
    ] {
        assert!(output.contains(name), "missing {name}: {output}");
    }
    assert_eq!(output.matches("third_failure").count(), 1, "{output}");
    assert!(
        !output.contains("passing_neighbor"),
        "the report reproduced passing output: {output}"
    );
    let logs = fixture.logs();
    let mut names: Vec<_> = logs
        .iter()
        .map(|log| log.file_name().unwrap().to_str().unwrap())
        .collect();
    names.sort();
    assert_eq!(
        names,
        [
            "baseline.log",
            "r1-worker-1.log",
            "r1-worker-2.log",
            "warm.log"
        ],
        "a failing round must not be retried"
    );
    for log in logs.iter().filter(|log| {
        log.file_name()
            .unwrap()
            .to_str()
            .unwrap()
            .starts_with("r1-")
    }) {
        let text = fs::read_to_string(log).unwrap();
        assert!(text.contains("first defect"), "{text}");
        assert!(text.contains("second defect"), "{text}");
        assert!(text.contains("integration defect"), "{text}");
        assert!(text.contains("SIGABRT"), "{text}");
        assert!(output.contains(&log.display().to_string()), "{output}");
    }
    assert_eq!(fixture.target_entries(), ["flake-logs", "mutation-tests"]);
}

#[test]
fn the_next_measurement_removes_worker_builds_a_killed_one_left_even_if_it_cannot_build() {
    let fixture = Fixture::new(BLOCKED);
    let (mut measurement, suites) = start_blocked(&fixture, fixture.command(2, 1, "1000"));
    measurement.kill_group();
    // Nothing is left to stop suites in sessions of their own after SIGKILL.
    for suite in &suites {
        signal("os.killpg(pid, signal.SIGKILL)", suite);
    }
    assert_exited(&suites);
    fs::write(
        fixture.root().join("src/lib.rs"),
        "compile_error!(\"work in progress\");\n",
    )
    .unwrap();
    let (success, output) = fixture.measure(2, 1);
    assert!(!success, "{output}");
    assert_eq!(
        fixture.target_entries(),
        ["flake-logs", "mutation-tests"],
        "worker builds from the killed measurement remain"
    );
}

#[test]
fn a_terminated_measurement_stops_its_suites_and_removes_their_worker_builds() {
    let fixture = Fixture::new(BLOCKED);
    let (mut measurement, suites) = start_blocked(&fixture, fixture.command(2, 1, "1000"));
    measurement.signal("SIGTERM");
    let status = measurement.ended();
    // Like a shell, 128 + SIGTERM.
    assert_eq!(status.code(), Some(143));
    assert_exited(&suites);
    assert_eq!(fixture.target_entries(), ["flake-logs", "mutation-tests"]);
}

#[test]
fn a_measurement_started_under_nohup_survives_a_hangup() {
    let fixture = Fixture::new(BLOCKED);
    // nohup's effect, SIGHUP ignored across exec, without nohup itself: macOS's nohup
    // fails ("can't detach from console") under a launchd daemon such as the CI runner.
    let mut nohup = Command::new("/bin/sh");
    nohup.args(["-c", "trap '' HUP; exec \"$@\"", "sh"]);
    nohup.arg(python());
    let (mut measurement, suites) = start_blocked(&fixture, fixture.configure(nohup, 2, 1, "1000"));
    measurement.signal("SIGHUP");
    // Sent once the hangup was, SIGTERM ends the measurement with 143 only if the
    // hangup did not end it first, with 129: Python runs pending handlers in signal order.
    measurement.signal("SIGTERM");
    let status = measurement.ended();
    assert_exited(&suites);
    assert_eq!(
        status.code(),
        Some(143),
        "a hangup ended a measurement started under nohup: {status:?}"
    );
}

#[test]
fn a_workspace_that_fails_unloaded_stops_before_loading_workers() {
    for (source, failure, expected) in [
        (
            "compile_error!(\"broken fixture build\");\n",
            "broken fixture build",
            &["warm.log"][..],
        ),
        (
            "#[test]\nfn unloaded_defect() { panic!(\"fails without load\"); }\n",
            "unloaded_defect",
            &["baseline.log", "warm.log"],
        ),
    ] {
        let fixture = Fixture::new(source);
        let (success, output) = fixture.measure(2, 2);
        assert!(!success, "{output}");
        assert!(output.contains(failure), "{output}");
        let mut logs: Vec<_> = fixture
            .logs()
            .iter()
            .map(|log| log.file_name().unwrap().to_str().unwrap().to_owned())
            .collect();
        logs.sort();
        assert_eq!(logs, expected, "{output}");
    }
}

/// The mutator counts a run that outlives its timeout as a killed mutant, hiding survivors.
#[test]
fn a_suite_outliving_the_mutation_timeout_is_killed_and_names_its_stuck_test() {
    for threads in THREADS {
        a_suite_outliving_the_mutation_timeout_names_its_stuck_test(threads);
    }
}

fn a_suite_outliving_the_mutation_timeout_names_its_stuck_test(threads: &'static str) {
    let source = format!(
        r#"{UNDER_LOAD}
/// libtest's own warning about a test running over 60 seconds, without the wait. With one
/// test thread it gives none.
fn warn_running_long(name: &str) {{
    use std::io::Write;
    if std::env::var("RUST_TEST_THREADS").unwrap() == "1" {{
        return;
    }}
    writeln!(std::io::stdout(), "\ntest {{name}} has been running for over 60 seconds").unwrap();
}}

/// What several test threads can leave when their tests print past libtest's capture: a
/// warning after a line left open, and another test's output inside a result line.
fn overlap() {{
    if std::env::var("RUST_TEST_THREADS").unwrap() == "1" {{
        return;
    }}
    let text = "left open test overlapped_stuck has been running for over 60 seconds\n\
                test overlapped_done has been running for over 60 seconds\n\
                test overlapped_done - should panic ... so far ok\nok\n";
    std::io::Write::write_all(&mut std::io::stdout(), text.as_bytes()).unwrap();
}}
// One test thread runs the tests by name, so this one before the one that hangs.
#[test]
fn finished_slowly() {{
    if under_load() {{
        warn_running_long("finished_slowly");
        overlap();
        std::io::Write::write_all(&mut std::io::stdout(), b"one line\nand more ").unwrap();
    }}
}}

#[test]
fn hung_under_load() {{
    if !under_load() {{
        return;
    }}
    warn_running_long("hung_under_load");
    // What a test prints is no result, whatever it says.
    std::io::Write::write_all(&mut std::io::stdout(), b"so far ok\n").unwrap();
    let pid = std::env::current_dir().unwrap().join("hung.pid");
    std::fs::write(pid, std::process::id().to_string()).unwrap();
    std::thread::sleep(std::time::Duration::from_secs(600));
}}
"#
    );
    // The timeout is the factor times the unloaded run, so the factor grows as a short
    // timeout would, until the test has hung before its suite is cut.
    let (fixture, success, output, hung) = with_a_short_timeout(|factor| {
        let fixture = Fixture::new(&source).threads(threads);
        let (success, output) = fixture.measure_with_timeout_factor(1, 2, &factor.to_string());
        let hung = fs::read_to_string(fixture.root().join("hung.pid")).unwrap_or_default();
        (!hung.is_empty()).then_some((fixture, success, output, hung))
    });
    assert!(!success, "{output}");
    assert!(output.contains("mutation timeout"), "{output}");
    assert!(output.contains("hung_under_load"), "{output}");
    assert_eq!(
        output.contains("overlapped_stuck"),
        threads != "1",
        "{output}"
    );
    assert!(
        !output.contains("finished_slowly") && !output.contains("overlapped_done"),
        "a test that passed was reported as stuck: {output}"
    );
    let logs = fixture.logs();
    let cut = logs
        .iter()
        .find(|log| log.file_name().unwrap() == "r1-worker-1.log")
        .unwrap();
    assert!(output.contains(&cut.display().to_string()), "{output}");
    assert!(
        !logs
            .iter()
            .any(|log| log.file_name().unwrap() == "r2-worker-1.log"),
        "{logs:?}"
    );
    assert_exited(&[hung]);
}

/// Fixture tests that record, per worker, which test ran in which order, so a log of the
/// stages each load suite ran can be read back: `unit` is the library test, `slow` the
/// integration test. Under load the library test runs `UNIT_UNDER_LOAD` and the integration
/// test sleeps for `SLOW_SECONDS`; unloaded both return at once.
const STAGED: &str = r#"
pub fn under_load() -> bool {
    let executable = std::env::current_exe().unwrap();
    let build = executable.ancestors().nth(3).unwrap();
    build.file_name().unwrap().to_str().unwrap().starts_with("worker-")
}

/// Appends `test` to this worker's order file.
pub fn record(test: &str) {
    use std::io::Write;
    let executable = std::env::current_exe().unwrap();
    let worker = executable.ancestors().nth(3).unwrap().file_name().unwrap();
    let order = std::env::current_dir().unwrap().join("order").join(worker);
    std::fs::create_dir_all(order.parent().unwrap()).unwrap();
    let mut file = std::fs::OpenOptions::new().create(true).append(true).open(order).unwrap();
    // In one write, so a suite that is killed never leaves half a line.
    file.write_all(format!("{test}\n").as_bytes()).unwrap();
}

#[test]
fn unit() {
    if !under_load() {
        return;
    }
    record("unit");
    UNIT_UNDER_LOAD
}
"#;

const SLOW: &str = "#[test]\nfn slow() {\n    if !load_fixture::under_load() {\n        return;\n    }\n    load_fixture::record(\"slow\");\n    std::thread::sleep(std::time::Duration::from_secs_f64(SLOW_SECONDS));\n}\n";

/// A fixture of the two tests, with hand-written stage timeouts for `--lib` and
/// `--test slow`, with the suite's timeout, which is no stage here but the limit of each
/// suite's whole run.
struct Staged {
    /// What the library test does under load.
    unit: &'static str,
    /// How long the integration test takes under load.
    slow_seconds: f64,
    library_timeout: f64,
    suite_timeout: f64,
}

/// Both tests pass, and every stage has minutes.
const PASSING: Staged = Staged {
    unit: "",
    slow_seconds: 0.0,
    library_timeout: MINUTES,
    suite_timeout: MINUTES,
};

impl Staged {
    fn fixture(&self) -> Fixture {
        let fixture = Fixture::new(&STAGED.replace("UNIT_UNDER_LOAD", self.unit));
        fs::create_dir(fixture.root().join("tests")).unwrap();
        let slow = SLOW.replace("SLOW_SECONDS", &format!("{:.1}", self.slow_seconds));
        fs::write(fixture.root().join("tests/slow.rs"), slow).unwrap();
        fs::write(
            fixture.root().join("stage-timeouts.json"),
            format!(
                r#"{{"--lib": {:.1}, "--test slow": {MINUTES:.1}, "suite": {:.1}}}"#,
                self.library_timeout, self.suite_timeout
            ),
        )
        .unwrap();
        fixture
    }
}

/// The order in which each worker's suite ran its tests.
fn orders(fixture: &Fixture) -> Vec<String> {
    let mut orders: Vec<_> = fs::read_dir(fixture.root().join("order"))
        .map(|entries| {
            entries
                .map(|entry| fs::read_to_string(entry.unwrap().path()).unwrap())
                .collect()
        })
        .unwrap_or_default();
    orders.sort();
    orders
}

/// Gate speed-up (#73, 2026-11-16): each load suite rehearses a mutant's run. It runs the
/// library stage, then each target crate's integration stage, each under its own stage
/// timeout, then the full workspace under the mutator's timeout, which may be longer than
/// any stage timeout. The suite's timeout, which a mutant's run keeps within the mutator's,
/// is no stage.
#[test]
fn each_load_suite_runs_the_workers_stages_in_order_under_their_own_timeouts() {
    // The integration test takes longer than the library stage may, so it passes only where
    // the library stage's timeout is that stage's alone.
    let (fixture, success, output) = with_a_short_timeout(|library_timeout| {
        let fixture = Staged {
            slow_seconds: library_timeout + 1.0,
            library_timeout,
            ..PASSING
        }
        .fixture();
        let (success, output) = fixture.measure(2, 1);
        let reached = orders(&fixture)
            .iter()
            .filter(|order| order.contains("slow"))
            .count();
        (reached == 2).then_some((fixture, success, output))
    });
    assert!(success, "{output}");
    assert!(!output.contains("`suite`"), "{output}");
    assert_eq!(
        orders(&fixture),
        ["unit\nslow\nunit\nslow\n", "unit\nslow\nunit\nslow\n"],
        "{output}"
    );
}

/// Gate speed-up (owner decision, 2026-12-02): the stage timeouts hold the suite's, which
/// `test-mutation.py` measured in an unloaded run of the suite just before. The load
/// measurement takes that as the mutation timeout and makes no unloaded run of its own:
/// it used to run the suite once more only to time it. A suite whose whole run, stages
/// and all, outlives it is killed at it, as a mutant's run is.
#[test]
fn the_measured_suite_timeout_is_the_mutation_timeout_and_no_unloaded_run_is_made() {
    let fixture = PASSING.fixture();
    let (success, output) = fixture.measure(1, 1);
    assert!(success, "{output}");
    assert!(
        output.contains("The mutation timeout is 600.0s, from the stage timeouts"),
        "{output}"
    );
    assert!(!output.contains("Unloaded baseline"), "{output}");
    let names = |fixture: &Fixture| {
        let mut names: Vec<_> = fixture
            .logs()
            .iter()
            .map(|log| log.file_name().unwrap().to_str().unwrap().to_owned())
            .collect();
        names.sort();
        names
    };
    assert_eq!(names(&fixture), ["r1-worker-1.log", "warm.log"]);

    // Under load the integration test takes twice the suite's timeout.
    let (fixture, success, output, report) = with_a_short_timeout(|suite_timeout| {
        let fixture = Staged {
            slow_seconds: 2.0 * suite_timeout,
            suite_timeout,
            ..PASSING
        }
        .fixture();
        let (success, output) = fixture.measure(1, 1);
        let report = format!("the {suite_timeout:.1}s mutation timeout");
        let reached = orders(&fixture).iter().any(|order| order.contains("slow"));
        reached.then_some((fixture, success, output, report))
    });
    assert!(!success, "{output}");
    assert!(output.contains(&report), "{output}");
    assert_eq!(orders(&fixture), ["unit\nslow\n"], "{output}");
}

/// The programs' timeouts as a measurement would write them: two seconds for the
/// integration test `slow`, minutes for the library's.
const SLOW_IN_TWO_SECONDS: &str =
    r#"{"load-fixture tests/slow.rs": 2.0, "load-fixture unittests src/lib.rs": 600.0}"#;

/// Gate speed-up (2026-12-02): workers run each test program under its own measured
/// timeout, so the load suites do too. #1568: a program past its timeout is held to ten
/// times its twin's run in the warm build, as in a worker. One that load makes ten times
/// slower than that twin would be a killed mutant in a worker; here it fails the
/// measurement, named.
#[test]
fn a_program_that_outlives_its_own_timeout_under_load_fails_the_measurement() {
    let fixture = Staged {
        slow_seconds: 6.0,
        ..PASSING
    }
    .fixture()
    .at_once(Some("2"));
    fs::write(
        fixture.root().join("stage-timeouts.json.programs"),
        SLOW_IN_TWO_SECONDS,
    )
    .unwrap();
    // Unloaded, in the warm build, the twin returns at once.
    let (success, output) = fixture.measure_with_timeout_factor(1, 1, "10");
    assert!(!success, "{output}");
    assert!(output.contains("--test slow"), "{output}");
    let logs = fixture.logs();
    let suite = logs
        .iter()
        .find(|log| log.file_name().unwrap() == "r1-worker-1.log")
        .unwrap();
    let text = fs::read_to_string(suite).unwrap();
    for said in [
        "`load-fixture tests/slow.rs` outlived its 2.0s program timeout, so its unmutated twin \
         ran under the same load: it took ",
        "Killed `load-fixture tests/slow.rs`: it outlived its 2.0s program timeout",
    ] {
        assert!(text.contains(said), "{said}: {text}");
    }
}

/// #1568: a program that load alone pushes past its timeout, measured unloaded, is as slow
/// as its twin in the warm build, which runs under the same load. Held to ten times the
/// twin's run, it passes, and the measurement names it as held: load came that close to
/// killing a mutant.
#[test]
fn a_program_its_twin_shows_load_alone_slowed_passes_the_measurement_named_as_held() {
    let fixture = PASSING.fixture().at_once(Some("2"));
    // Slow in every build, the warm one too.
    let slow =
        "#[test]\nfn slow() {\n    std::thread::sleep(std::time::Duration::from_secs(3));\n}\n";
    fs::write(fixture.root().join("tests/slow.rs"), slow).unwrap();
    fs::write(
        fixture.root().join("stage-timeouts.json.programs"),
        SLOW_IN_TWO_SECONDS,
    )
    .unwrap();
    let (success, output) = fixture.measure_with_timeout_factor(1, 1, "10");
    assert!(success, "{output}");
    assert!(
        output.contains(
            "Programs held past their timeouts for their twins (suites):\n    1  \
             load-fixture tests/slow.rs\n"
        ),
        "{output}"
    );
}

/// The owner kept the load measurement so a load-sensitive run cannot pass as a killed mutant:
/// a stage that fails, or outlives its stage timeout, under load fails the measurement, and
/// that suite runs no later stage.
#[test]
fn a_load_stage_that_fails_or_outlives_its_stage_timeout_fails_the_measurement() {
    let failing = Staged {
        unit: "panic!(\"unit defect under load\");",
        ..PASSING
    }
    .fixture();
    let (success, output) = failing.measure(1, 1);
    assert_library_stage_failed(&failing, success, &output, "    1  unit");

    // Sleeps past any timeout an attempt gives it, and the suite's.
    let (hanging, success, output) = with_a_short_timeout(|library_timeout| {
        let fixture = Staged {
            unit: "std::thread::sleep(std::time::Duration::from_secs(900));",
            library_timeout,
            ..PASSING
        }
        .fixture();
        let (success, output) = fixture.measure(1, 1);
        let reached = orders(&fixture).iter().any(|order| order.contains("unit"));
        reached.then_some((fixture, success, output))
    });
    assert_library_stage_failed(&hanging, success, &output, "`--lib` stage timeout");
}

/// The measurement of `fixture` failed in the library stage, said `expected` and named the
/// suite's log, and the suite ran no later stage.
fn assert_library_stage_failed(fixture: &Fixture, success: bool, output: &str, expected: &str) {
    assert!(!success, "{output}");
    assert!(output.contains(expected), "{output}");
    assert!(output.contains("--lib"), "{output}");
    assert_eq!(orders(fixture), ["unit\n"], "{output}");
    let logs = fixture.logs();
    let suite = logs
        .iter()
        .find(|log| log.file_name().unwrap() == "r1-worker-1.log")
        .unwrap();
    assert!(output.contains(&suite.display().to_string()), "{output}");
}

/// Each option is required: a measurement without one is a usage error, not a crash.
#[test]
fn every_option_is_required() {
    let fixture = Fixture::new("");
    for option in [
        "--workers",
        "--rounds",
        "--timeout-factor",
        "--stage-timeouts",
    ] {
        let command = fixture.command(1, 1, "10");
        let arguments: Vec<_> = command
            .get_args()
            .map(|argument| argument.to_owned())
            .collect();
        let position = arguments
            .iter()
            .position(|argument| argument == option)
            .unwrap();
        let mut without = Command::new(python());
        without
            .args(&arguments[..position])
            .args(&arguments[position + 2..])
            .stderr(Stdio::piped());
        let output = without.output().unwrap();
        assert_eq!(output.status.code(), Some(2), "{option}");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains(option),
            "{option}"
        );
    }
}

/// Workers and rounds must be at least one and the timeout factor positive: a value one past
/// each limit is a usage error, and the limit itself is accepted. An accepted measurement of a
/// workspace that cannot build fails on that build instead.
#[test]
fn counts_and_the_timeout_factor_are_validated_at_their_limits() {
    let fixture = Fixture::new("compile_error!(\"never builds\");\n");
    for (workers, rounds, timeout_factor, accepted) in [
        ("0", "1", "10", false),
        ("1", "0", "10", false),
        ("1", "1", "0", false),
        ("1", "1", "-1", false),
        ("1", "1", "0.5", true),
    ] {
        let command = fixture.command(1, 1, "10");
        let mut arguments: Vec<_> = command
            .get_args()
            .map(|argument| argument.to_string_lossy().into_owned())
            .collect();
        for (option, value) in [
            ("--workers", workers),
            ("--rounds", rounds),
            ("--timeout-factor", timeout_factor),
        ] {
            let position = arguments
                .iter()
                .position(|argument| argument == option)
                .unwrap();
            arguments[position + 1] = value.to_owned();
        }
        let output = Command::new(python())
            .args(&arguments)
            .env_remove("CARGO_TARGET_DIR")
            .env_remove("CARGO_BUILD_TARGET_DIR")
            .env_remove("CARGO_BUILD_BUILD_DIR")
            .output()
            .unwrap();
        let expected = if accepted { 1 } else { 2 };
        assert_eq!(
            output.status.code(),
            Some(expected),
            "{workers} {rounds} {timeout_factor}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

/// The number of seconds printed right after `prefix` in `output`.
fn seconds_after(output: &str, prefix: &str) -> f64 {
    let start = output
        .find(prefix)
        .unwrap_or_else(|| panic!("{prefix}: {output}"))
        + prefix.len();
    let digits: String = output[start..]
        .chars()
        .take_while(|character| character.is_ascii_digit() || *character == '.')
        .collect();
    digits.parse().unwrap()
}

/// The mutation timeout is the timeout factor times the unloaded baseline run: a baseline
/// that sleeps one second with factor ten gives at least ten seconds, and ten times what the
/// report says the baseline took. No upper bound on either, which a loaded machine stretches.
#[test]
fn the_mutation_timeout_is_the_factor_times_the_unloaded_baseline() {
    let fixture = Fixture::new(&format!(
        "{UNDER_LOAD}#[test]\nfn one_second_unloaded() {{ if !under_load() {{ std::thread::sleep(std::time::Duration::from_secs(1)); }} }}\n"
    ));
    let (success, output) = fixture.measure_with_timeout_factor(1, 1, "10");
    assert!(success, "{output}");
    let timeout = seconds_after(&output, "the mutation timeout is ");
    let baseline = seconds_after(&output, "Unloaded baseline passed in ");
    assert!(baseline >= 1.0 && timeout >= 10.0, "{output}");
    // The report rounds the baseline to a tenth of a second, which ten times makes half a
    // second, and the timeout by half a tenth more.
    assert!((timeout - 10.0 * baseline).abs() <= 0.6, "{output}");
}

/// A worker build that cannot be copied stops the measurement before any round runs.
#[test]
fn a_worker_build_that_cannot_be_copied_fails_the_measurement() {
    let fixture = Fixture::new("");
    let warm = fixture.root().join("target/mutation-tests");
    fs::create_dir_all(&warm).unwrap();
    let unreadable = warm.join("unreadable");
    fs::write(&unreadable, "").unwrap();
    fs::set_permissions(&unreadable, fs::Permissions::from_mode(0o000)).unwrap();
    let (success, output) = fixture.measure(1, 1);
    assert!(!success, "{output}");
    let rounds = fixture
        .logs()
        .iter()
        .filter(|log| {
            log.file_name()
                .unwrap()
                .to_str()
                .unwrap()
                .starts_with("r1-")
        })
        .count();
    assert_eq!(rounds, 0, "{output}");
    assert_eq!(fixture.target_entries(), ["flake-logs", "mutation-tests"]);
}

/// #1568: a twin that fails is the unchanged test failing under load, the finding a load
/// round looks for, so it fails the measurement even though the program it ran for passed.
#[test]
fn a_twin_that_fails_under_load_fails_the_measurement() {
    let fixture = PASSING.fixture().at_once(Some("2"));
    // Slow in a worker's build; in the warm build, where only a twin runs, it fails.
    let slow = "#[test]\nfn slow() {\n    assert!(load_fixture::under_load(), \"twin failure\");\n    \
                std::thread::sleep(std::time::Duration::from_secs(3));\n}\n";
    fs::write(fixture.root().join("tests/slow.rs"), slow).unwrap();
    fs::write(
        fixture.root().join("stage-timeouts.json.programs"),
        SLOW_IN_TWO_SECONDS,
    )
    .unwrap();
    let (success, output) = fixture.measure_with_timeout_factor(1, 1, "10");
    assert!(!success, "{output}");
    assert!(output.contains("1/1 suites failed"), "{output}");
    assert!(output.contains("r1-worker-1.log"), "{output}");
}
