#![cfg(unix)]

#[path = "../../crates/climon2-test-term/src/give_up.rs"]
mod give_up;

use give_up::wait_for;
use std::{
    collections::BTreeMap,
    fs,
    io::Write,
    os::unix::{
        fs::{OpenOptionsExt, PermissionsExt},
        process::CommandExt,
    },
    path::{Path, PathBuf},
    process::{Child, Command, ExitStatus, Stdio},
};

/// A stand-in for Cargo: journals each call by stage, sleeps `MUTATION_RUNNER_SLEEP_<stage>`
/// seconds in a test run (never in a `--no-run` build), fails `MUTATION_RUNNER_FAILURE` (a
/// stage, or `build-<stage>` for its build),
/// hangs `MUTATION_RUNNER_HANG` after recording its process ID and holds `MUTATION_RUNNER_HOLD`
/// until a line comes through the pipe `MUTATION_RUNNER_RELEASE`. As `parallel-tests.py`
/// does for real test programs, it notes `MUTATION_RUNNER_PROGRAM_TIMES` where it is asked
/// for the programs' times, and journals, beside the calls, the program timeouts and the
/// twins each call was given.
const CARGO: &str = r#"#!/bin/sh
printf '%s\n' "${CLIMON2_TEST_PROGRAM_TIMEOUTS-none}" >> "$MUTATION_RUNNER_JOURNAL.limits"
printf '%s\n' "${CLIMON2_TEST_TWIN-none}" >> "$MUTATION_RUNNER_JOURNAL.twins"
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
        if [ "build-$stage" = "$MUTATION_RUNNER_FAILURE" ]; then
            echo 'error: could not compile `example` (lib) due to 1 previous error'
            exit 101
        fi
        exit 0
        ;;
esac
printf '%s %s\n' "$stage" "$*" >> "$MUTATION_RUNNER_JOURNAL"
printf '%s %s\n' "$stage" "${CLIMON2_TEST_UNIT_BUDGET-none}" >> "$MUTATION_RUNNER_JOURNAL.budget"
if [ "$stage" = "$MUTATION_RUNNER_HANG" ]; then
    printf '%s' $$ > "$MUTATION_RUNNER_JOURNAL.hung"
    exec sleep 600
fi
if [ "$stage" = "$MUTATION_RUNNER_HOLD" ]; then
    read -r _ < "$MUTATION_RUNNER_RELEASE"
fi
eval "seconds=\${MUTATION_RUNNER_SLEEP_$stage:-0}"
sleep "$seconds"
if [ "$stage" = "$MUTATION_RUNNER_FAILURE" ]; then exit 1; fi
"#;

/// Where the mutator puts a worker overlay holding one private mutated source.
const OVERLAY: &str = "target/mutation-workers/run-proof/worker-0";

/// Where that worker's build is between two mutants' runs.
const KEPT: &str = "target/mutation-workers/run-proof/kept-worker-0/build";

/// The timeout of a stage that must end within it: minutes, which no machine is slow
/// enough to use up (#1191).
const MINUTES: f64 = 600.0;

/// What `attempt` proves with a short stage timeout, in seconds. A timeout runs from its
/// stage's start, and a loaded machine can use it up before the stage has come to what the
/// test is about. Such an attempt proves nothing and gives None, and the next has four times
/// as long, so a slow machine only makes the test slow (#1191).
fn with_a_short_timeout<T>(attempt: impl FnMut(f64) -> Option<T>) -> T {
    [2.0, 8.0, 32.0, 128.0]
        .into_iter()
        .find_map(attempt)
        .expect("every attempt was cut before it came to what the test is about")
}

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

    /// Holds the stage `stage` of every run until [`Fixture::run_releasing`] releases it.
    fn holding(self, stage: &str) -> Self {
        let release = self.release();
        let made = Command::new("mkfifo").arg(&release).status().unwrap();
        assert!(made.success());
        let release = release.to_str().unwrap().to_owned();
        self.with("MUTATION_RUNNER_HOLD", stage)
            .with("MUTATION_RUNNER_RELEASE", &release)
    }

    /// The pipe through which a held stage is released.
    fn release(&self) -> PathBuf {
        self.root().join("release")
    }

    /// [`Fixture::run`], releasing the held stage once it waits: only after the runner
    /// has started it and had every chance to end it.
    fn run_releasing(&self, workspace: &Path) -> Run {
        let release = self.release();
        let command = self.command(&[], workspace);
        self.finish_with(command, || {
            // Opens only while the held stage waits on the pipe: never before, and never
            // once the runner has ended it.
            let waiting = fs::OpenOptions::new()
                .write(true)
                .custom_flags(libc::O_NONBLOCK)
                .open(&release);
            if let Ok(mut pipe) = waiting {
                // The stage ended between the open and the write.
                let _ = pipe.write_all(b"release\n");
            }
        })
    }

    /// Runs `command` in a process group of its own, which is killed if the test gives up
    /// on it.
    fn finish(&self, command: Command) -> Run {
        self.finish_with(command, || {})
    }

    /// [`Fixture::finish`], calling `meanwhile` each time it looks for the runner's end.
    fn finish_with(&self, mut command: Command, mut meanwhile: impl FnMut()) -> Run {
        let output = self.root().join("output");
        let file = fs::File::create(&output).unwrap();
        let child = command
            .process_group(0)
            .stdout(Stdio::from(file.try_clone().unwrap()))
            .stderr(Stdio::from(file))
            .spawn()
            .unwrap();
        let mut runner = Runner {
            child,
            output: &output,
        };
        let status = wait_for("the runner's end", || {
            meanwhile();
            runner.child.try_wait().unwrap()
        });
        let calls = fs::read_to_string(self.journal())
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect();
        Run {
            status,
            output: fs::read_to_string(&output).unwrap(),
            calls,
        }
    }

    /// The process ID of the stage that hung, or None where none came to hang.
    fn hung_stage(&self) -> Option<String> {
        fs::read_to_string(self.journal().with_extension("hung"))
            .ok()
            .filter(|pid| !pid.is_empty())
    }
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
            kill_group(&self.child.id().to_string());
        }
    }
}

struct Run {
    status: ExitStatus,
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

/// Gives every stage in the measured `timeouts` minutes: the stand-in Cargo's stages are
/// measured at next to nothing, so a mutant's whole run would have two seconds.
fn allow_minutes(timeouts: &Path) {
    let mut entries: BTreeMap<String, f64> =
        serde_json::from_str(&fs::read_to_string(timeouts).unwrap()).unwrap();
    entries.values_mut().for_each(|timeout| *timeout = MINUTES);
    fs::write(timeouts, serde_json::to_string(&entries).unwrap()).unwrap();
}

/// The timeout, in seconds, at which the runner's report says it cut a stage.
fn timeout_named(output: &str) -> f64 {
    let (_, rest) = output
        .split_once("` outlived its ")
        .unwrap_or_else(|| panic!("no stage was cut: {output}"));
    rest.split_once("s stage timeout")
        .unwrap()
        .0
        .parse()
        .unwrap()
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
            .timeouts(&[("--lib", MINUTES), ("suite", MINUTES)]);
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
    allow_minutes(&timeouts);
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

/// #1568: at the gate's load a stage outlived its timeout, measured unloaded, while Cargo
/// waited for a lock, and test programs outlived theirs. Where each test program has a
/// timeout of its own, a stage has none: the programs' timeouts bound it, and a program
/// that outlives one is held to its unmutated twin's run, which a mutant's test runs are
/// told where to find (the same folders in the gate's unchanged build) with the timeout
/// factor. Only the run's deadline, the suite's timeout, still bounds the whole run.
#[test]
fn where_programs_have_timeouts_a_stage_has_none_and_its_programs_have_twins() {
    let fixture = Fixture::new()
        .with("CLIMON2_TEST_JOBS", "3")
        .with("CLIMON2_MUTATION_TIMEOUT_FACTOR", "10")
        // Outlives the library stage's timeout, which would kill it.
        .with("MUTATION_RUNNER_SLEEP_unit", "3")
        .timeouts(&[("--lib", 2.0), ("suite", MINUTES)]);
    let programs = fixture.root().join("stage-timeouts.json.programs");
    fs::write(&programs, r#"{"example unittests src/lib.rs": 600.0}"#).unwrap();
    let workspace = fixture.workspace(OVERLAY);
    let run = fixture.run(&workspace);
    assert!(run.status.success(), "{}", run.output);
    let twins = fs::read_to_string(fixture.journal().with_extension("twins")).unwrap();
    let given: Vec<_> = twins.lines().filter(|twin| *twin != "none").collect();
    assert_eq!(given.len(), 3, "{twins}");
    for twin in given {
        let twin: serde_json::Value = serde_json::from_str(twin).unwrap();
        let expected = serde_json::json!({
            "factor": 10.0,
            "builds": [[real(&workspace), real(fixture.root())]],
        });
        assert_eq!(twin, expected);
    }

    // Without the programs' timeouts the stage keeps its own, and no twin is named.
    fs::remove_file(&programs).unwrap();
    fs::remove_file(fixture.journal().with_extension("twins")).unwrap();
    let run = fixture.run(&workspace);
    assert!(!run.status.success(), "{}", run.output);
    assert!(
        run.output.contains("outlived its 2.0s stage timeout"),
        "{}",
        run.output
    );
    let twins = fs::read_to_string(fixture.journal().with_extension("twins")).unwrap();
    assert!(twins.lines().all(|twin| twin == "none"), "{twins}");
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

/// #1623: where `CLIMON2_MUTATION_RUNS` gives the mutated file runs of its own, its mutant
/// runs those alone: no earlier stage and no other run of the suite, named or not. A
/// mutant of a file it does not name keeps today's stages.
#[test]
fn a_mutant_of_a_suffixed_file_runs_the_platform_package_tests_and_no_other() {
    const PLATFORM_FILE: &str = "crates/climon2-platform/src/host_name.linux.rs";
    let runs = format!(r#"{{"{PLATFORM_FILE}":[["-p","climon2-platform"]]}}"#);
    let platform_workspace = |fixture: &Fixture| {
        let workspace = fixture.root().join(OVERLAY);
        let package = workspace.join("crates/climon2-platform");
        fs::create_dir_all(package.join("src")).unwrap();
        fs::create_dir_all(package.join("tests")).unwrap();
        fs::write(package.join("Cargo.toml"), "").unwrap();
        fs::write(workspace.join(PLATFORM_FILE), "").unwrap();
        fs::write(package.join("tests/host_name_linux.rs"), "").unwrap();
        workspace
    };
    let only = ["full test -p climon2-platform --locked --target-dir target/mutation-tests"];
    for suite in [
        None,
        Some(r#"[["-p","first"],["-p","climon2-platform","--lib"]]"#),
    ] {
        let mut fixture = Fixture::new().with("CLIMON2_MUTATION_RUNS", &runs);
        if let Some(suite) = suite {
            fixture = fixture.with("CLIMON2_MUTATION_SUITE", suite);
        }
        let run = fixture.run(&platform_workspace(&fixture));
        assert!(run.status.success(), "{}", run.output);
        assert_eq!(run.calls, only, "suite {suite:?}");
    }

    let fixture = Fixture::new()
        .with("CLIMON2_MUTATION_RUNS", &runs)
        .with("MUTATION_RUNNER_FAILURE", "full");
    let run = fixture.run(&platform_workspace(&fixture));
    assert_eq!(run.status.code(), Some(1), "{}", run.output);
    assert_eq!(run.calls, only);

    let fixture = Fixture::new().with("CLIMON2_MUTATION_RUNS", &runs);
    let run = fixture.run(&fixture.workspace(OVERLAY));
    assert!(run.status.success(), "{}", run.output);
    assert_eq!(run.stages(), ["unit", "integration", "full"]);
}

/// `CLIMON2_MUTATION_TIMINGS` names a file that gets a line for each stage's build and one for
/// its tests, with the worker, the mutated source, the stage and its exit status, after one
/// for the worker's copy of the warm build.
#[test]
fn each_stage_notes_its_build_and_tests_in_the_timings_file() {
    let fixture = Fixture::new()
        .with("MUTATION_RUNNER_FAILURE", "integration")
        .timeouts(&[("--lib", MINUTES), ("--test terminal", MINUTES)]);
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
            line("warm build", "copy", "0"),
            line("--lib", "build", "0"),
            line("--lib", "test", "0"),
            line("--test terminal", "build", "0"),
            line("--test terminal", "test", "1"),
        ]
    );
    assert!(noted.iter().all(|fields| fields[4].parse::<f64>().is_ok()));
}

impl Fixture {
    /// Runs a mutant whose second line differs from the original's, and returns the run and
    /// the lines it recorded for the gate.
    fn recorded(self) -> (Run, Vec<String>) {
        self.recorded_keeping(|| {})
    }

    /// [`Fixture::recorded`], calling `look` before the fixture's folder goes.
    fn recorded_keeping(self, look: impl FnOnce()) -> (Run, Vec<String>) {
        let record = self.root().join("record");
        fs::create_dir_all(&record).unwrap();
        let fixture = self.with("CLIMON2_MUTATION_RECORD", record.to_str().unwrap());
        fixture.add_crate(fixture.root(), "example");
        let workspace = fixture.workspace(OVERLAY);
        let source = "crates/example/src/lib.rs";
        fs::write(fixture.root().join(source), "one\ntwo\n").unwrap();
        fs::write(workspace.join(source), "one\nmutant\n").unwrap();
        let run = fixture.finish(fixture.command(&[], &workspace));
        let files: Vec<_> = fs::read_dir(&record)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|path| path.extension().is_some_and(|extension| extension == "run"))
            .collect();
        assert_eq!(files.len(), 1, "{}", run.output);
        let lines = fs::read_to_string(&files[0]).unwrap();
        assert!(record.join("failed").exists() || !lines.contains("\nfailed "));
        look();
        (run, lines.lines().map(str::to_owned).collect())
    }

    /// Puts a program in the place of `cp`: `link`, a program there is.
    fn with_cp(self, link: &Path) -> Self {
        let tools = self.root().join("tools");
        fs::create_dir(&tools).unwrap();
        std::os::unix::fs::symlink(link, tools.join("cp")).unwrap();
        let path = format!("{}:{}", tools.display(), std::env::var("PATH").unwrap());
        self.with("PATH", &path)
    }
}

/// #1886: the mutator takes any failure of the runner as a kill, so each mutant's run
/// records how it ended, and only a stage's build or tests can kill it.
#[test]
fn a_mutants_run_records_the_stage_that_killed_it_or_that_none_did() {
    let timed = [("--lib", MINUTES), ("--test terminal", MINUTES)];
    for (failure, end) in [
        ("none", "passed"),
        ("build-unit", "killed build --lib exit 101"),
        ("integration", "killed test --test terminal exit 1"),
    ] {
        let fixture = Fixture::new()
            .with("MUTATION_RUNNER_FAILURE", failure)
            .timeouts(&timed);
        let (run, lines) = fixture.recorded();
        assert_eq!(run.status.success(), failure == "none", "{}", run.output);
        assert_eq!(lines[0], "crates/example/src/lib.rs:2");
        assert_eq!(lines.last().unwrap(), end, "{lines:?}");
    }
}

/// #1886: a failure before, between or in a stage that is no failed build or test is
/// recorded with its reason, never as a kill.
#[test]
fn a_run_that_fails_outside_its_stages_records_the_reason() {
    // Before the stages: the copy of the warm build.
    let (run, lines) = Fixture::new().with_cp(false_program()).recorded();
    assert!(!run.status.success(), "{}", run.output);
    assert!(run.stages().is_empty(), "{}", run.output);
    let end = lines.last().unwrap();
    assert!(end.starts_with("failed ") && end.contains("'cp'"), "{end}");
    // Between them: a stage's result cannot be noted.
    let (run, lines) = Fixture::new()
        .with("CLIMON2_MUTATION_TIMINGS", "/no/such/folder/timings")
        .with("MUTATION_RUNNER_FAILURE", "unit")
        .timeouts(&[("--lib", MINUTES)])
        .recorded();
    assert!(!run.status.success(), "{}", run.output);
    let end = lines.last().unwrap();
    assert!(end.starts_with("failed FileNotFoundError"), "{end}");
    // In one: its Cargo cannot start.
    let (run, lines) = Fixture::new()
        .with("CLIMON2_MUTATION_CARGO", "/no/such/cargo")
        .recorded();
    assert!(!run.status.success(), "{}", run.output);
    let end = lines.last().unwrap();
    assert!(
        end.starts_with("failed FileNotFoundError") && end.contains("/no/such/cargo"),
        "{end}"
    );
}

/// #1886: once a run has failed outside its stages the gate has failed, so later ones end
/// at once, and record that they ran nothing.
#[test]
fn a_run_after_a_failed_one_runs_nothing() {
    let fixture = Fixture::new();
    fs::create_dir(fixture.root().join("record")).unwrap();
    fs::write(fixture.root().join("record/failed"), "").unwrap();
    let (run, lines) = fixture.recorded();
    assert!(!run.status.success(), "{}", run.output);
    assert!(run.stages().is_empty(), "{}", run.output);
    assert!(lines.last().unwrap().starts_with("skipped "), "{lines:?}");
}

/// A stand-in for `cp` that has every file of the warm build's `tmp` vanish, and another
/// appear, while the real one copies. The real one's report of each copy fills a pipe that
/// is read only once they are gone, so a copy that takes `tmp` has read its names by then
/// and always finds files missing, however fast or slow the machine.
const VANISHING: &str = r#"#!/usr/bin/env python3
import os, shutil, subprocess, sys
from pathlib import Path

here = str(Path(sys.argv[0]).parent)
path = [folder for folder in os.environ["PATH"].split(":") if folder != here]
real = shutil.which("cp", path=":".join(path))
copy = subprocess.Popen([real, "-v", *sys.argv[1:]], stdout=subprocess.PIPE)
copy.stdout.read(1)
scratch = Path(os.environ["VANISHING"])
for file in list(scratch.iterdir()):
    file.unlink()
(scratch / "appeared").write_text("new")
copy.stdout.read()
sys.exit(copy.wait())
"#;

/// #1886: the twins of other mutants' test programs make and remove folders in the warm
/// build's `tmp` while a worker copies it. `cp` fails on a file that vanishes under it, so
/// the copy leaves `tmp` out; a worker's own is there, and empty.
#[test]
fn files_that_come_and_go_in_the_warm_builds_tmp_do_not_reach_the_copy() {
    let fixture = Fixture::new();
    let scratch = fixture.root().join("target/mutation-tests/tmp");
    fs::create_dir(&scratch).unwrap();
    for number in 0..400 {
        // Long names, so that the report of them is more than a pipe holds.
        fs::write(scratch.join(format!("{number:0200}")), "x").unwrap();
    }
    let stand_in = fixture.root().join("vanishing");
    let staged = fixture.root().join("vanishing.staged");
    fs::write(&staged, VANISHING).unwrap();
    // As the stand-in Cargo, never opened for writing here (ETXTBSY).
    let copied = Command::new("cp")
        .args([&staged, &stand_in])
        .status()
        .unwrap();
    assert!(copied.success());
    fs::set_permissions(&stand_in, fs::Permissions::from_mode(0o755)).unwrap();
    let root = fixture.root().to_owned();
    let fixture = fixture
        .with("VANISHING", scratch.to_str().unwrap())
        .with_cp(&stand_in);
    let (run, lines) = fixture.recorded_keeping(|| {
        let copy = root.join(KEPT);
        assert_eq!(
            fs::read_to_string(copy.join("cache-proof")).unwrap(),
            "unchanged baseline"
        );
        assert_eq!(fs::read_dir(copy.join("tmp")).unwrap().count(), 0);
        // They did come and go while the copy ran.
        assert_eq!(fs::read_dir(&scratch).unwrap().count(), 1);
    });
    assert!(run.status.success(), "{}", run.output);
    assert_eq!(lines.last().unwrap(), "passed");
}

/// A program that does nothing but fail.
fn false_program() -> &'static Path {
    ["/bin/false", "/usr/bin/false"]
        .into_iter()
        .map(Path::new)
        .find(|path| path.exists())
        .unwrap()
}

/// A copy of the warm build that fails ends the run before any stage, so the timings file
/// notes its status (#1878).
#[test]
fn a_failed_copy_of_the_warm_build_is_noted_and_runs_no_stage() {
    let fixture = Fixture::new().with_cp(false_program());
    let timings = fixture.root().join("timings.tsv");
    let fixture = fixture.with("CLIMON2_MUTATION_TIMINGS", timings.to_str().unwrap());
    let run = fixture.finish(fixture.command(&[], &fixture.workspace(OVERLAY)));
    assert!(!run.status.success(), "{}", run.output);
    assert!(run.stages().is_empty(), "{}", run.output);
    let noted = fs::read_to_string(timings).unwrap();
    let fields: Vec<_> = noted.trim_end().split('\t').collect();
    assert_eq!(
        fields[1..5],
        [
            "worker-0",
            "crates/example/src/lib.rs",
            "warm build",
            "copy"
        ]
    );
    assert_eq!(fields[6], "1");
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
        .timeouts(&[("--lib", MINUTES), ("--test terminal", MINUTES)]);
    let run = fixture.run(&fixture.workspace("workspace"));
    assert_eq!(run.status.code(), Some(1));
    assert_eq!(
        run.calls,
        ["full test --workspace --locked --target-dir target/mutation-tests"]
    );
}

/// #1750: under the load of a shared machine, the mutator's baseline failed because an
/// unchanged e2e program outlived its 10 s program timeout, measured unloaded. The
/// baseline's code is unchanged, so it is slow at worst: where `parallel-tests.py` runs its
/// programs, no stage timeout, run deadline or program timeout holds it, and only that
/// script's limit of a hung program ends it. Here the suite's timeout is nothing at all, and the full workspace is held until
/// the runner has had the chance to end it: the baseline still passes, and its programs
/// are given no timeouts and no twins. A mutant's run, under the same timeouts, is ended.
#[test]
fn the_unmutated_baseline_is_held_to_no_timeout_however_slow() {
    let fixture = Fixture::new()
        .with("CLIMON2_TEST_JOBS", "3")
        .with("CLIMON2_MUTATION_TIMEOUT_FACTOR", "10")
        .timeouts(&[("--lib", 0.0), ("--test terminal", 0.0), ("suite", 0.0)])
        .holding("full");
    let programs = fixture.root().join("stage-timeouts.json.programs");
    fs::write(&programs, r#"{"example tests/terminal.rs": 0.0}"#).unwrap();
    let run = fixture.run_releasing(&fixture.workspace("workspace"));
    assert!(run.status.success(), "{}", run.output);
    // Its one call: no build of its own first, as a stage held to a timeout has.
    assert_eq!(run.stages(), ["full"], "{}", run.output);
    for given in ["limits", "twins"] {
        let journal = fs::read_to_string(fixture.journal().with_extension(given)).unwrap();
        assert!(
            journal.lines().all(|line| line == "none"),
            "{given}: {journal}"
        );
    }

    // Never released, the full workspace ends only at the run's deadline.
    let run = fixture.run(&fixture.workspace(OVERLAY));
    assert_eq!(run.status.code(), Some(124), "{}", run.output);
    assert!(
        run.output.contains("outlived its 0.0s stage timeout"),
        "{}",
        run.output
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
    for (hung, timed, selection, stages) in [
        ("unit", "--lib", "--lib", vec!["build-unit", "unit"]),
        (
            "integration",
            "--test terminal",
            "--test terminal",
            vec!["build-unit", "unit", "build-integration", "integration"],
        ),
        (
            "full",
            "suite",
            "--workspace",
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
        // Only the stage that hangs has a short timeout. The attempt counts once that stage
        // has hung; the suite's timeout covers the earlier stages too.
        let (run, limit, pid) = with_a_short_timeout(|limit| {
            let mut timeouts =
                BTreeMap::from(["--lib", "--test terminal", "suite"].map(|stage| (stage, MINUTES)));
            timeouts.insert(timed, limit);
            let timeouts: Vec<_> = timeouts.into_iter().collect();
            let fixture = Fixture::new()
                .with("MUTATION_RUNNER_HANG", hung)
                .timeouts(&timeouts);
            let run = fixture.run(&fixture.workspace(OVERLAY));
            let pid = fixture.hung_stage()?;
            Some((run, limit, pid))
        });
        assert_eq!(run.status.code(), Some(124), "{hung}: {}", run.output);
        assert_eq!(run.stages(), stages, "{hung}");
        // No bound on real time, which a loaded machine stretches: the stage timeout's
        // report shows the runner cut the hung stage, which would otherwise sleep far past
        // the test's give-up limit, and at which timeout. A stage with a timeout of its own
        // is cut at that one; the suite's run at what is left of the suite's.
        let report = format!("Killed this run: `{selection}` outlived its ");
        assert!(run.output.contains(&report), "{hung}: {}", run.output);
        let cut_at = timeout_named(&run.output);
        if timed == "suite" {
            assert!(cut_at <= limit, "{hung}: cut at {cut_at}s: {}", run.output);
        } else {
            let own = format!("{report}{limit:.1}s stage timeout");
            assert!(run.output.contains(&own), "{hung}: {}", run.output);
        }
        wait_for("the hung stage to be gone", || {
            (!process_exists(&pid)).then_some(())
        });
    }
}

/// Stages that finish within their own timeouts pass on, and the full workspace, bounded only
/// by the suite's timeout for the whole run, may run longer than any stage timeout. The
/// earlier stages take half their timeout each, so together they outlast either one's.
#[test]
fn slow_passing_stages_reach_the_full_workspace_which_keeps_the_mutators_timeout() {
    let run = with_a_short_timeout(|limit| {
        let half = (limit / 2.0).to_string();
        let fixture = Fixture::new()
            .with("MUTATION_RUNNER_SLEEP_unit", &half)
            .with("MUTATION_RUNNER_SLEEP_integration", &half)
            .with("MUTATION_RUNNER_SLEEP_full", &(limit + 1.0).to_string())
            .timeouts(&[
                ("--lib", limit),
                ("--test terminal", limit),
                ("suite", MINUTES),
            ]);
        let run = fixture.run(&fixture.workspace(OVERLAY));
        run.stages().contains(&"full").then_some(run)
    });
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
    allow_minutes(&timeouts);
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
        .timeouts(&[
            ("--lib", MINUTES),
            ("--test terminal", MINUTES),
            ("suite", 3.0),
        ]);
    let run = fixture.run(&fixture.workspace(OVERLAY));
    assert_eq!(run.status.code(), Some(124), "{}", run.output);
    // Every earlier stage's own timeout is minutes long: one cut at less than the suite's
    // three seconds was cut by the suite's timeout, counted from the start of the run.
    assert!(timeout_named(&run.output) <= 3.0, "{}", run.output);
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
        .timeouts(&[("--lib", MINUTES)]);
    let run = fixture.run(&fixture.workspace(OVERLAY));
    assert_eq!(run.status.code(), Some(101), "{}", run.output);
    assert_eq!(run.stages(), ["build-unit"]);
}

/// A path as the runner sees it: macOS's `/tmp` is a link to `/private/tmp`, and
/// the runner names folders by their real path.
fn real(path: &std::path::Path) -> String {
    fs::canonicalize(path).unwrap().to_str().unwrap().to_owned()
}
