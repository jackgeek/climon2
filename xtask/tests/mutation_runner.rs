#![cfg(unix)]

use std::{
    collections::BTreeMap,
    fs,
    os::unix::{fs::PermissionsExt, process::CommandExt},
    path::{Path, PathBuf},
    process::{Command, ExitStatus, Stdio},
    thread,
    time::{Duration, Instant},
};

/// A stand-in for Cargo: journals each call by stage, sleeps `MUTATION_RUNNER_SLEEP_<stage>`
/// seconds in a test run (never in a `--no-run` build), fails `MUTATION_RUNNER_FAILURE` (a
/// stage, or `build-<stage>` for its build) and
/// hangs `MUTATION_RUNNER_HANG` after recording its process ID. As `parallel-tests.py`
/// does for real test programs, it notes `MUTATION_RUNNER_PROGRAM_TIMES` where it is asked
/// for the programs' times, and journals, beside the calls, the program timeouts each call
/// was given.
const CARGO: &str = r#"#!/bin/sh
printf '%s\n' "${CLIMON2_TEST_PROGRAM_TIMEOUTS-none}" >> "$MUTATION_RUNNER_JOURNAL.limits"
if [ -n "$CLIMON2_TEST_PROGRAM_TIMES" ] && [ -n "$MUTATION_RUNNER_PROGRAM_TIMES" ]; then
    printf '%s' "$MUTATION_RUNNER_PROGRAM_TIMES" > "$CLIMON2_TEST_PROGRAM_TIMES"
fi
if [ "$MUTATION_RUNNER_OVERLAY" = yes ]; then
    test -f target/mutation-tests/cache-proof || exit 99
    printf 'private worker' > target/mutation-tests/cache-proof
fi
case " $* " in
    *" --lib "*) stage=unit ;;
    *" --test "*) stage=integration ;;
    *) stage=full ;;
esac
case " $* " in
    *" --no-run "*)
        printf 'build-%s %s\n' "$stage" "$*" >> "$MUTATION_RUNNER_JOURNAL"
        if [ "build-$stage" = "$MUTATION_RUNNER_FAILURE" ]; then exit 1; fi
        exit 0
        ;;
esac
printf '%s %s\n' "$stage" "$*" >> "$MUTATION_RUNNER_JOURNAL"
printf '%s %s\n' "$stage" "${CLIMON2_TEST_UNIT_BUDGET-none}" >> "$MUTATION_RUNNER_JOURNAL.budget"
if [ "$stage" = "$MUTATION_RUNNER_HANG" ]; then
    printf '%s' $$ > "$MUTATION_RUNNER_JOURNAL.hung"
    exec sleep 600
fi
eval "seconds=\${MUTATION_RUNNER_SLEEP_$stage:-0}"
sleep "$seconds"
if [ "$stage" = "$MUTATION_RUNNER_FAILURE" ]; then exit 1; fi
"#;

/// Where the mutator puts a worker overlay holding one private mutated source.
const OVERLAY: &str = "target/mutation-workers/run-proof/worker-0";

/// A scratch root with the warm build workers copy, a stand-in Cargo and its journal.
struct Fixture {
    temp: tempfile::TempDir,
    /// Extra environment for the runner, such as stage durations.
    environment: Vec<(String, String)>,
}

impl Fixture {
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let baseline = temp.path().join("target/mutation-tests");
        fs::create_dir_all(&baseline).unwrap();
        fs::write(baseline.join("cache-proof"), "unchanged baseline").unwrap();
        let staged = temp.path().join("cargo.staged");
        fs::write(&staged, CARGO).unwrap();
        // Only an external `cp` opens the executable for writing, so no fork inherits a
        // write descriptor for it (ETXTBSY).
        let copied = Command::new("cp")
            .arg(&staged)
            .arg(temp.path().join("cargo"))
            .status()
            .unwrap();
        assert!(copied.success());
        fs::set_permissions(temp.path().join("cargo"), fs::Permissions::from_mode(0o755)).unwrap();
        Self {
            temp,
            environment: Vec::new(),
        }
    }

    fn with(mut self, name: &str, value: &str) -> Self {
        self.environment.push((name.to_owned(), value.to_owned()));
        self
    }

    fn root(&self) -> &Path {
        self.temp.path()
    }

    fn journal(&self) -> PathBuf {
        self.root().join("calls")
    }

    /// Writes a crate with a library and the integration test `terminal` under `workspace`.
    fn add_crate(&self, workspace: &Path, name: &str) {
        let package = workspace.join("crates").join(name);
        fs::create_dir_all(package.join("src")).unwrap();
        fs::create_dir_all(package.join("tests")).unwrap();
        fs::write(package.join("src/lib.rs"), "").unwrap();
        fs::write(package.join("Cargo.toml"), "").unwrap();
        fs::write(package.join("tests/terminal.rs"), "").unwrap();
    }

    /// A workspace holding one crate at `relative`, such as [`OVERLAY`].
    fn workspace(&self, relative: &str) -> PathBuf {
        let workspace = self.root().join(relative);
        self.add_crate(&workspace, "example");
        workspace
    }

    /// Hand-written stage timeouts, as a measurement would write them.
    fn timeouts(self, timeouts: &[(&str, f64)]) -> Self {
        let path = self.root().join("stage-timeouts.json");
        let entries: BTreeMap<_, _> = timeouts.iter().copied().collect();
        fs::write(&path, serde_json::to_string(&entries).unwrap()).unwrap();
        let path = path.to_str().unwrap().to_owned();
        self.with("CLIMON2_MUTATION_STAGE_TIMEOUTS", &path)
    }

    fn command(&self, arguments: &[&str], directory: &Path) -> Command {
        let script = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .join("tools/test-mutation.py");
        let mut command = Command::new(
            std::env::var_os("CLIMON2_QUALITY_PYTHON").unwrap_or_else(|| "python3".into()),
        );
        // A gate runs these tests inside a mutation baseline, whose runner settings reach
        // every test program: its stage timeouts, its programs' timeouts (#1174), its suite,
        // its timings file and its test jobs. Only the settings a test gives may reach the
        // runner it starts.
        for (name, _) in std::env::vars_os() {
            if name.to_string_lossy().starts_with("CLIMON2_") {
                command.env_remove(name);
            }
        }
        command
            .arg(script)
            .args(arguments)
            .current_dir(directory)
            .env("CLIMON2_MUTATION_CARGO", self.root().join("cargo"))
            .env("MUTATION_RUNNER_JOURNAL", self.journal())
            .envs(self.environment.iter().cloned());
        command
    }

    /// Runs a mutant's stages in `workspace` as the mutator does: in a process group of its
    /// own, which a stage timeout kills.
    fn run(&self, workspace: &Path) -> Run {
        let overlay = if workspace.ends_with(OVERLAY) {
            "yes"
        } else {
            "no"
        };
        let mut command = self.command(&[], workspace);
        command.env("MUTATION_RUNNER_OVERLAY", overlay);
        let run = self.finish(command);
        assert_eq!(
            fs::read_to_string(self.root().join("target/mutation-tests/cache-proof")).unwrap(),
            "unchanged baseline",
            "a worker modified the baseline cache"
        );
        run
    }

    /// Measures the stage timeouts of `sources` in the root with `factor`.
    fn measure(&self, factor: &str, sources: &[&str]) -> (Run, PathBuf) {
        let timeouts = self.root().join("measured.json");
        let cargo = self.root().join("cargo");
        let mut arguments = vec![
            self.root().to_str().unwrap(),
            cargo.to_str().unwrap(),
            factor,
            timeouts.to_str().unwrap(),
        ];
        arguments.extend(sources);
        let run = self.finish(self.command(&arguments, self.root()));
        (run, timeouts)
    }

    /// Runs `command` in a process group of its own, bounded by a deadline.
    fn finish(&self, mut command: Command) -> Run {
        let output = self.root().join("output");
        let file = fs::File::create(&output).unwrap();
        let started = Instant::now();
        let mut child = command
            .process_group(0)
            .stdout(Stdio::from(file.try_clone().unwrap()))
            .stderr(Stdio::from(file))
            .spawn()
            .unwrap();
        let deadline = started + Duration::from_secs(60);
        let status = loop {
            if let Some(status) = child.try_wait().unwrap() {
                break status;
            }
            if Instant::now() >= deadline {
                kill_group(&child.id().to_string());
                child.wait().unwrap();
                panic!("runner timed out: {}", fs::read_to_string(&output).unwrap());
            }
            thread::sleep(Duration::from_millis(20));
        };
        let seconds = started.elapsed().as_secs_f64();
        let calls = fs::read_to_string(self.journal())
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect();
        Run {
            status,
            seconds,
            output: fs::read_to_string(output).unwrap(),
            calls,
        }
    }

    /// Waits for the stage that hung to be gone; kills its group and fails at the deadline.
    fn assert_hung_stage_gone(&self) {
        let pid = fs::read_to_string(self.journal().with_extension("hung")).unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        while process_exists(&pid) {
            if Instant::now() >= deadline {
                kill_group(&pid);
                panic!("the hung stage {pid} outlived its run");
            }
            thread::sleep(Duration::from_millis(20));
        }
    }
}

struct Run {
    status: ExitStatus,
    seconds: f64,
    output: String,
    calls: Vec<String>,
}

impl Run {
    /// Each call's stage, in order.
    fn stages(&self) -> Vec<&str> {
        self.calls
            .iter()
            .map(|line| line.split_once(' ').unwrap().0)
            .collect()
    }
}

fn process_exists(pid: &str) -> bool {
    Command::new("kill")
        .args(["-0", pid])
        .stderr(Stdio::null())
        .status()
        .unwrap()
        .success()
}

fn kill_group(pid: &str) {
    Command::new("kill")
        .args(["-KILL", "--", &format!("-{pid}")])
        .stderr(Stdio::null())
        .status()
        .unwrap();
}

#[test]
fn killed_mutants_stop_without_running_unrelated_tests() {
    for (failure, stages) in [
        ("unit", vec!["unit"]),
        ("integration", vec!["unit", "integration"]),
    ] {
        let fixture = Fixture::new().with("MUTATION_RUNNER_FAILURE", failure);
        let run = fixture.run(&fixture.workspace(OVERLAY));
        assert_eq!(run.status.code(), Some(1), "{}", run.output);
        assert_eq!(run.stages(), stages);
    }
}

#[test]
fn surviving_fast_tests_always_reach_the_full_workspace() {
    for failure in ["", "full"] {
        let fixture = Fixture::new().with("MUTATION_RUNNER_FAILURE", failure);
        let run = fixture.run(&fixture.workspace(OVERLAY));
        assert_eq!(run.status.success(), failure.is_empty());
        assert_eq!(run.calls.len(), 3, "{:?}", run.calls);
        assert!(run.calls[0].starts_with("unit "));
        assert!(run.calls[1].starts_with("integration "));
        assert!(run.calls[1].ends_with("--test terminal"));
        assert_eq!(
            run.calls[2],
            "full test --workspace --locked --target-dir target/mutation-tests"
        );
    }
}

/// Gate speed-up (2026-12-02): where `CLIMON2_TEST_JOBS` gives a number, each stage's
/// tests go through `parallel-tests.py`, which has Cargo list the test programs under a
/// test runner (`--config`) and runs that many at once. The stages, their order and what
/// kills a mutant stay as they are, and builds still go straight to Cargo.
#[test]
fn stages_run_their_test_programs_at_once_where_told_how_many() {
    for (failure, stages) in [
        ("", vec!["unit", "integration", "full"]),
        ("integration", vec!["unit", "integration"]),
    ] {
        let fixture = Fixture::new()
            .with("CLIMON2_TEST_JOBS", "3")
            .with("MUTATION_RUNNER_FAILURE", failure)
            .timeouts(&[("--lib", 600.0), ("suite", 600.0)]);
        let run = fixture.run(&fixture.workspace(OVERLAY));
        assert_eq!(run.status.success(), failure.is_empty(), "{}", run.output);
        let (builds, tests): (Vec<_>, Vec<_>) = run
            .calls
            .iter()
            .partition(|call| call.starts_with("build-"));
        let tested: Vec<_> = tests
            .iter()
            .map(|call| call.split_once(' ').unwrap().0)
            .collect();
        assert_eq!(tested, stages, "{:?}", run.calls);
        for call in tests {
            assert!(call.contains(" --config target."), "{call}");
            assert!(call.contains("record-test-program.py"), "{call}");
        }
        for call in builds {
            assert!(!call.contains("--config"), "{call}");
        }
    }
}

/// Gate speed-up (2026-12-02): the measurement writes each test program's own timeout
/// beside the stage timeouts, the factor times its longest run and at least ten seconds,
/// and a mutant's run gives its test runs those, so that a hung program ends at its own
/// timeout and not at its stage's. A measurement that timed no program leaves none, not
/// the last one's.
#[test]
fn each_test_programs_timeout_is_measured_and_given_to_a_mutants_runs() {
    let times = r#"{"example tests/terminal.rs": 2.5, "example unittests src/lib.rs": 0.1}"#;
    let fixture = Fixture::new().with("MUTATION_RUNNER_PROGRAM_TIMES", times);
    fixture.add_crate(fixture.root(), "example");
    let (run, timeouts) = fixture.measure("10", &["crates/example/src/lib.rs"]);
    assert!(run.status.success(), "{}", run.output);
    let programs = PathBuf::from(format!("{}.programs", timeouts.display()));
    let measured: BTreeMap<String, f64> =
        serde_json::from_str(&fs::read_to_string(&programs).unwrap()).unwrap();
    let expected = [
        ("example tests/terminal.rs".to_owned(), 25.0),
        ("example unittests src/lib.rs".to_owned(), 10.0),
    ];
    assert_eq!(measured, BTreeMap::from(expected));

    let limits = || {
        let given = fs::read_to_string(fixture.journal().with_extension("limits")).unwrap();
        fs::remove_file(fixture.journal().with_extension("limits")).unwrap();
        given.lines().map(str::to_owned).collect::<Vec<_>>()
    };
    // The measurement itself runs under no program timeout.
    assert!(limits().iter().all(|limit| limit == "none"));
    let mutant = Fixture {
        temp: fixture.temp,
        environment: vec![(
            "CLIMON2_MUTATION_STAGE_TIMEOUTS".to_owned(),
            timeouts.to_str().unwrap().to_owned(),
        )],
    };
    let run = mutant.run(&mutant.workspace(OVERLAY));
    assert!(run.status.success(), "{}", run.output);
    let given = fs::read_to_string(mutant.journal().with_extension("limits")).unwrap();
    let tests: Vec<_> = given.lines().filter(|limit| *limit != "none").collect();
    assert_eq!(tests.len(), 3, "{given}");
    for limit in tests {
        assert_eq!(Path::new(limit), programs.canonicalize().unwrap());
    }

    // A later measurement that times no program leaves no timeouts behind.
    let (run, _) = mutant.measure("10", &["crates/example/src/lib.rs"]);
    assert!(run.status.success(), "{}", run.output);
    assert!(!programs.exists());
}

/// Where only part of the workspace builds, `CLIMON2_MUTATION_SUITE` names the suite's runs.
/// A mutant runs those that name its own package first, so its own tests can kill it before
/// any other crate's run; the rest keep the suite's order, and so does the unmutated root.
#[test]
fn a_named_suite_runs_the_mutated_packages_tests_first() {
    const SUITE: &str = r#"[["-p","first"],["-p","example","--lib"],["-p","last","-p","example","--test","terminal"],["-p","last"]]"#;
    let arguments =
        |selection: &str| format!("test {selection} --locked --target-dir target/mutation-tests");
    let fixture = Fixture::new().with("CLIMON2_MUTATION_SUITE", SUITE);
    let run = fixture.run(&fixture.workspace(OVERLAY));
    assert!(run.status.success(), "{}", run.output);
    assert_eq!(
        run.calls,
        [
            format!("unit {}", arguments("-p example --lib")),
            format!(
                "integration {}",
                arguments("-p last -p example --test terminal")
            ),
            format!("full {}", arguments("-p first")),
            format!("full {}", arguments("-p last")),
        ]
    );

    let fixture = Fixture::new()
        .with("CLIMON2_MUTATION_SUITE", SUITE)
        .with("MUTATION_RUNNER_FAILURE", "unit");
    let run = fixture.run(&fixture.workspace(OVERLAY));
    assert_eq!(run.status.code(), Some(1), "{}", run.output);
    assert_eq!(run.stages(), ["unit"]);

    let fixture = Fixture::new().with("CLIMON2_MUTATION_SUITE", SUITE);
    let run = fixture.run(&fixture.workspace("workspace"));
    assert!(run.status.success(), "{}", run.output);
    assert_eq!(run.stages(), ["full", "unit", "integration", "full"]);
}

/// `CLIMON2_MUTATION_TIMINGS` names a file that gets a line for each stage's build and one for
/// its tests, with the worker, the mutated source, the stage and its exit status.
#[test]
fn each_stage_notes_its_build_and_tests_in_the_timings_file() {
    let fixture = Fixture::new()
        .with("MUTATION_RUNNER_FAILURE", "integration")
        .timeouts(&[("--lib", 30.0), ("--test terminal", 30.0)]);
    let timings = fixture.root().join("timings.tsv");
    let fixture = fixture.with("CLIMON2_MUTATION_TIMINGS", timings.to_str().unwrap());
    let run = fixture.run(&fixture.workspace(OVERLAY));
    assert_eq!(run.status.code(), Some(1), "{}", run.output);
    let noted: Vec<Vec<String>> = fs::read_to_string(timings)
        .unwrap()
        .lines()
        .map(|line| line.split('\t').skip(1).map(str::to_owned).collect())
        .collect();
    let line = |stage: &str, phase: &str, status: &str| {
        let fields = [
            "worker-0",
            "crates/example/src/lib.rs",
            stage,
            phase,
            status,
        ];
        fields.map(str::to_owned).to_vec()
    };
    let without_seconds: Vec<Vec<String>> = noted
        .iter()
        .map(|fields| [&fields[..4], &fields[5..]].concat())
        .collect();
    assert_eq!(
        without_seconds,
        [
            line("--lib", "build", "0"),
            line("--lib", "test", "0"),
            line("--test terminal", "build", "0"),
            line("--test terminal", "test", "1"),
        ]
    );
    assert!(noted.iter().all(|fields| fields[4].parse::<f64>().is_ok()));
}

/// A worker with no warm build keeps the suite's order: a later run may need what an earlier
/// one builds.
#[test]
fn a_cold_worker_keeps_the_named_suites_order() {
    let fixture = Fixture::new().with(
        "CLIMON2_MUTATION_SUITE",
        r#"[["-p","first"],["-p","example","--lib"]]"#,
    );
    fs::remove_dir_all(fixture.root().join("target/mutation-tests")).unwrap();
    let workspace = fixture.workspace(OVERLAY);
    let run = fixture.finish(fixture.command(&[], &workspace));
    assert!(run.status.success(), "{}", run.output);
    assert_eq!(run.stages(), ["full", "unit"]);
}

/// The mutator's baseline runs in the unmutated root: only the full workspace, so the
/// mutator's timeout for the whole command stays ten times that run.
#[test]
fn the_unmutated_baseline_still_runs_the_full_workspace() {
    let fixture = Fixture::new()
        .with("MUTATION_RUNNER_FAILURE", "full")
        .timeouts(&[("--lib", 2.0), ("--test terminal", 2.0)]);
    let run = fixture.run(&fixture.workspace("workspace"));
    assert_eq!(run.status.code(), Some(1));
    assert_eq!(
        run.calls,
        ["full test --workspace --locked --target-dir target/mutation-tests"]
    );
}

/// Only a worker of a mutation run is an overlay; any other workspace, even a worker-named
/// one elsewhere under the mutation workers, is unmutated and runs only the full workspace.
#[test]
fn only_a_mutation_runs_worker_is_a_mutant_overlay() {
    for relative in [
        "target/mutation-workers/other/worker-0",
        "target/elsewhere/run-proof/worker-0",
        "target/mutation-workers/run-proof/helper",
    ] {
        let fixture = Fixture::new();
        let run = fixture.run(&fixture.workspace(relative));
        assert!(run.status.success(), "{relative}: {}", run.output);
        assert_eq!(run.stages(), ["full"], "{relative}");
    }
}

/// A worker whose copy of the warm build fails stops before running any test, rather than
/// judge the mutant on a partial build.
#[test]
fn a_failed_warm_build_copy_stops_the_worker() {
    let fixture = Fixture::new();
    let unreadable = fixture.root().join("target/mutation-tests/unreadable");
    fs::write(&unreadable, "").unwrap();
    fs::set_permissions(&unreadable, fs::Permissions::from_mode(0o000)).unwrap();
    let run = fixture.run(&fixture.workspace(OVERLAY));
    assert!(!run.status.success(), "{}", run.output);
    assert_eq!(run.calls, Vec::<String>::new());
}

/// Gate speed-up (#73, 2026-11-16): a test that hangs in an earlier stage kills the mutant at
/// that stage's own timeout, with every process it started, rather than holding the worker
/// until the mutator's timeout for the whole command; later stages never run. A test that
/// hangs in the full workspace kills it at the suite's timeout (#401).
#[test]
fn a_hung_stage_is_killed_with_every_process_it_started_at_its_own_timeout() {
    for (hung, limit, stages) in [
        ("unit", 2.0, vec!["build-unit", "unit"]),
        (
            "integration",
            2.5,
            vec!["build-unit", "unit", "build-integration", "integration"],
        ),
        (
            "full",
            4.0,
            vec![
                "build-unit",
                "unit",
                "build-integration",
                "integration",
                "build-full",
                "full",
            ],
        ),
    ] {
        let fixture = Fixture::new()
            .with("MUTATION_RUNNER_HANG", hung)
            .timeouts(&[("--lib", 2.0), ("--test terminal", 2.5), ("suite", 4.0)]);
        let run = fixture.run(&fixture.workspace(OVERLAY));
        assert!(!run.status.success(), "{hung}: {}", run.output);
        assert_eq!(run.stages(), stages, "{hung}");
        // No upper bound on real time, which a loaded machine stretches: the stage
        // timeout's report shows the runner cut the hung stage, which would otherwise
        // sleep far past the fixture's deadline.
        assert!(
            run.seconds >= limit,
            "{hung}: cut early at {}s",
            run.seconds
        );
        assert!(
            run.output.contains("stage timeout"),
            "{hung}: {}",
            run.output
        );
        fixture.assert_hung_stage_gone();
    }
}

/// Stages that finish within their own timeouts pass on, and the full workspace, bounded only
/// by the suite's timeout for the whole run, may run longer than any stage timeout.
#[test]
fn slow_passing_stages_reach_the_full_workspace_which_keeps_the_mutators_timeout() {
    let fixture = Fixture::new()
        .with("MUTATION_RUNNER_SLEEP_unit", "1")
        .with("MUTATION_RUNNER_SLEEP_integration", "1")
        .with("MUTATION_RUNNER_SLEEP_full", "3")
        .timeouts(&[("--lib", 2.0), ("--test terminal", 2.0), ("suite", 30.0)]);
    let run = fixture.run(&fixture.workspace(OVERLAY));
    assert!(run.status.success(), "{}", run.output);
    assert_eq!(
        run.stages(),
        [
            "build-unit",
            "unit",
            "build-integration",
            "integration",
            "build-full",
            "full"
        ]
    );
    assert_eq!(
        run.calls[5],
        "full test --workspace --locked --target-dir target/mutation-tests"
    );
}

/// Each earlier stage's timeout is the timeout factor times one unloaded run of that stage in
/// the warm build, never under two seconds, and so is the suite's. Stages that sources share
/// are timed once.
#[test]
fn measurement_times_each_earlier_stage_once_in_the_warm_build() {
    let fixture = Fixture::new()
        .with("MUTATION_RUNNER_SLEEP_unit", "0.3")
        .with("MUTATION_RUNNER_SLEEP_full", "0.4");
    fixture.add_crate(fixture.root(), "example");
    fixture.add_crate(fixture.root(), "other");
    fs::write(fixture.root().join("crates/example/src/more.rs"), "").unwrap();
    let (run, timeouts) = fixture.measure(
        "10",
        &[
            "crates/example/src/lib.rs",
            "crates/example/src/more.rs",
            "crates/other/src/lib.rs",
        ],
    );
    assert!(run.status.success(), "{}", run.output);
    assert_eq!(
        run.calls,
        [
            "build-full test --workspace --locked --target-dir target/mutation-tests --no-run",
            "unit test --workspace --locked --target-dir target/mutation-tests --lib",
            "integration test --workspace --locked --target-dir target/mutation-tests --test terminal",
            "full test --workspace --locked --target-dir target/mutation-tests",
        ]
    );
    let timeouts: BTreeMap<String, f64> =
        serde_json::from_str(&fs::read_to_string(timeouts).unwrap()).unwrap();
    assert_eq!(
        timeouts.keys().collect::<Vec<_>>(),
        ["--lib", "--test terminal", "suite"]
    );
    // Each timeout is ten times the run the measurement reports, never under two seconds;
    // the run is at least the stage's sleep. No upper bound on real time, which a loaded
    // machine stretches: a stage that sleeps for none may still take a quarter second there.
    // The report rounds to a tenth of a second, which ten times makes half a second.
    let took = |start: &str| {
        let rest = run.output.split_once(start).expect(start).1;
        let seconds: f64 = rest.split_once("s unloaded").unwrap().0.parse().unwrap();
        seconds
    };
    let measured = |timeout: f64, start: &str| {
        let expected = f64::max(2.0, 10.0 * took(start));
        assert!(
            timeout >= 2.0 && (timeout - expected).abs() <= 0.6,
            "{timeout} for {start}: {}",
            run.output
        );
    };
    let library = timeouts["--lib"];
    assert!(library >= 3.0, "{library}");
    measured(library, "Stage `--lib` took ");
    measured(timeouts["--test terminal"], "Stage `--test terminal` took ");
    let suite = timeouts["suite"];
    assert!(suite >= 4.0, "{suite}");
    measured(suite, "The suite took ");
}

/// Gate speed-up (2026-12-02): while it times the earlier stages, which hold the unit
/// tests, the measurement asks for each unit-test program over a second to be reported
/// as slow; not while it times the suite, and a mutant's run asks for no report.
#[test]
fn the_measurement_asks_for_slow_unit_test_programs_in_the_earlier_stages_only() {
    let fixture = Fixture::new();
    fixture.add_crate(fixture.root(), "example");
    let (run, timeouts) = fixture.measure("10", &["crates/example/src/lib.rs"]);
    assert!(run.status.success(), "{}", run.output);
    let budgets = fixture.journal().with_extension("budget");
    assert_eq!(
        fs::read_to_string(&budgets).unwrap(),
        "unit 1.0\nintegration 1.0\nfull none\n"
    );
    fs::remove_file(&budgets).unwrap();
    let mutant = Fixture {
        temp: fixture.temp,
        environment: vec![(
            "CLIMON2_MUTATION_STAGE_TIMEOUTS".to_owned(),
            timeouts.to_str().unwrap().to_owned(),
        )],
    };
    let run = mutant.run(&mutant.workspace(OVERLAY));
    assert!(run.status.success(), "{}", run.output);
    assert_eq!(
        fs::read_to_string(&budgets).unwrap(),
        "unit none\nintegration none\nfull none\n"
    );
}

/// With no source to mutate, nothing is timed.
#[test]
fn measurement_without_sources_times_nothing() {
    let fixture = Fixture::new();
    let (run, timeouts) = fixture.measure("10", &[]);
    assert!(run.status.success(), "{}", run.output);
    assert_eq!(
        run.calls,
        ["build-full test --workspace --locked --target-dir target/mutation-tests --no-run"]
    );
    assert_eq!(fs::read_to_string(timeouts).unwrap(), "{}");
}

/// #401: the suite's timeout bounds the whole run, as the mutator's timeout does, so a run
/// that hangs in the full workspace ends before the mutator would kill it with no cleanup.
/// The earlier stages together outlast the suite's timeout, so a run that counted it from
/// the full workspace, or gave it to that stage alone, would reach the full workspace;
/// counted from the start, it ends the run before then, however slow the machine.
#[test]
fn the_suites_timeout_counts_from_the_start_of_the_run() {
    let fixture = Fixture::new()
        .with("MUTATION_RUNNER_SLEEP_unit", "2")
        .with("MUTATION_RUNNER_SLEEP_integration", "2")
        .with("MUTATION_RUNNER_HANG", "full")
        .timeouts(&[("--lib", 10.0), ("--test terminal", 10.0), ("suite", 3.0)]);
    let run = fixture.run(&fixture.workspace(OVERLAY));
    assert_eq!(run.status.code(), Some(124), "{}", run.output);
    assert!(run.seconds >= 3.0, "cut early at {}s", run.seconds);
    assert!(!run.stages().contains(&"full"), "{}", run.output);
}

/// A warm build or stage that fails unmutated has no baseline, so the measurement fails.
#[test]
fn measurement_fails_when_the_unmutated_build_or_a_stage_fails() {
    for failure in ["build-full", "integration"] {
        let fixture = Fixture::new().with("MUTATION_RUNNER_FAILURE", failure);
        fixture.add_crate(fixture.root(), "example");
        let (run, timeouts) = fixture.measure("10", &["crates/example/src/lib.rs"]);
        assert!(!run.status.success(), "{failure}: {}", run.output);
        assert!(!timeouts.exists(), "{failure}");
    }
}

/// A mutant that does not compile is killed by its stage's build, before any test runs.
#[test]
fn a_failed_stage_build_kills_the_mutant_without_running_tests() {
    let fixture = Fixture::new()
        .with("MUTATION_RUNNER_FAILURE", "build-unit")
        .timeouts(&[("--lib", 2.0)]);
    let run = fixture.run(&fixture.workspace(OVERLAY));
    assert_eq!(run.status.code(), Some(1), "{}", run.output);
    assert_eq!(run.stages(), ["build-unit"]);
}
