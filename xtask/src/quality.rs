use crate::{
    coverage::Coverage,
    kept_builds,
    mutation_plan::{ChangedItem, Changes, changed_items},
    mutation_record,
    mutation_slice::Selection,
    platform_file,
};
use std::{
    collections::{BTreeSet, HashMap},
    env,
    ffi::{OsStr, OsString},
    fs,
    io::{self, Read},
    ops::RangeInclusive,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    thread,
    time::{Duration, Instant},
};

const CRAPPER: &str = "6fd92c4c9bcc56efb64a2f8743d5a2993bcfd42d";
/// The owner's fork of unclebob/mutator: upstream a5a0cb80 plus its Windows fixes. A typed
/// test command's `$NAME` is expanded past cmd.exe, a timed-out command's tree is killed,
/// worker trees past the 260-character path limit are deleted, and a mutant of a CRLF
/// source is written byte for byte.
const MUTATOR: &str = "dcecab972e101ac31d264053897e26a17acf0bbb";
/// Each pinned quality tool, the repository it is cloned from, and its revision.
const TOOLS: [(&str, &str, &str); 2] = [
    (
        "crapper",
        "https://github.com/unclebob/crapper.git",
        CRAPPER,
    ),
    (
        "mutator",
        "https://github.com/jackgeek/mutator.git",
        MUTATOR,
    ),
];
const LLVM_COV: &str = "0.9.1";
/// Full-host mutation workers, and so the suites the mutation-load measurement runs at once.
/// 8. On Linux each worker runs 8 test programs at once ([`usual_test_programs`]): on the
/// owner's PC, held to 16 of the 32 CPUs, 8 such workers ran 2.4 times as many mutants in
/// half an hour as 2 workers of 12 programs, and 12 workers, or 12 programs each, ran no
/// more (#1563, docs/for-humans/quality-runners.md, "Raising the Linux gate's load").
/// Local gates have it too since #1568 held each program's timeout to its unmutated
/// twin's run under the same load, so their load round passes at it.
const MUTATION_WORKERS: &str = "8";
/// Caps the native gate's workers, which otherwise number the CPUs up to 16. Windows-only
/// CRAP and mutation run on the development VM while Windows support is built
/// (docs/for-humans/windows/quality.md, "Running the gate locally"), and 16 workers'
/// builds do not fit in its memory.
const NATIVE_WORKERS_VARIABLE: &str = "CLIMON2_NATIVE_MUTATION_WORKERS";
/// Caps the host gates' workers (`cargo xtask check` and `cargo xtask mutate`), which
/// otherwise number `MUTATION_WORKERS`. The owner's Linux runner shares its PC with the
/// Windows VM (docs/for-humans/quality-runners.md, "Sharing the PC").
const HOST_WORKERS_VARIABLE: &str = "CLIMON2_MUTATION_WORKERS";
/// Limits each mutation worker's Cargo to this many build jobs and test threads, which
/// otherwise number the CPUs. It applies to the stage-timeout measurement too, so the
/// timeouts fit the workers. The owner's runners set it so that two gates sharing a PC
/// do not starve each other's timing tests (docs/for-humans/quality-runners.md,
/// "Sharing the PC").
const WORKER_JOBS_VARIABLE: &str = "CLIMON2_MUTATION_WORKER_JOBS";
/// How many test programs each of the gate's own runs of the suite has running at once
/// (`tools/parallel-tests.py`), where `cargo test` runs one at a time. The suite's
/// programs mostly wait on the processes they start: one at a time, its 300 programs
/// took eleven minutes on a 32-CPU machine that stayed idle, and 8 at a time took 89 s.
/// At 16 it took 67 s, but one coverage run in three then failed a test that ran out
/// of time.
/// Unset, [`usual_test_programs`] gives it; where this is `0`, `cargo test` runs the suite.
const GATE_TEST_JOBS_VARIABLE: &str = "CLIMON2_GATE_TEST_JOBS";
/// The same for each mutation worker, and so for the stage-timeout measurement and the
/// load rounds, which must run the tests as the workers do. Unset, [`usual_test_programs`]
/// gives it.
const WORKER_TEST_JOBS_VARIABLE: &str = "CLIMON2_MUTATION_WORKER_TEST_JOBS";
/// Rounds of the full gate's mutation-load measurement (`cargo xtask check --full`).
const MUTATION_LOAD_ROUNDS: &str = "5";
/// Rounds of the ticket gate's mutation-load measurement (`cargo xtask check`).
const TICKET_MUTATION_LOAD_ROUNDS: &str = "1";
/// A mutant's test run times out, counting as killed, after this multiple of the baseline run;
/// each earlier test stage likewise after this multiple of its own baseline run.
/// `tools/test-mutation.py` ends the tests of a mutant's run after this multiple of the suite's
/// unloaded run, so that it, not the mutator, kills a hung run with every process the run
/// started (#401).
const MUTATION_TIMEOUT_FACTOR: &str = "10";
/// The mutator's own timeout for a mutant's whole run, its builds included, in unloaded
/// unmutated runs. `tools/test-mutation.py` ends a hung test after the factor above, which
/// builds do not count against, so this one must leave them room: a run it ends in a build,
/// or in a test that builds left too little time, proves nothing (#2174).
const MUTATOR_LIMIT_FACTOR: &str = "20";
/// Each earlier test stage's timeout, and the suite's, measured before the load rounds that
/// rehearse the stages and read by the mutation workers.
const STAGE_TIMEOUTS: &str = "target/mutation-stage-timeouts.json";
/// Owner-set maximum CRAP score for every shipped function (#21, amended to 5).
pub(crate) const CRAP_THRESHOLD: &str = "5";
pub(crate) const SHIPPED: &[&str] = &[
    "crates/climon2-launcher/src",
    "crates/climon2-core/src",
    "crates/climon2-platform/src",
    "crates/climon2-cli/src",
    "crates/climon2-config/src",
    "crates/climon2-discovery/src",
    "crates/climon2-daemon/src",
    "crates/climon2-client/src",
    "crates/climon2-install/src",
    "crates/climon2-monitor/src",
    "crates/climon2-monitor-tui/src",
    "crates/climon2-tui-look/src",
    "crates/climon2-embed/src",
    "crates/climon2-relay/src",
    "crates/climon2-web/src",
    "crates/climon2-vt/src",
    "crates/climon2-link/src",
];
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Scope {
    /// `cargo xtask check`: changed functions of host source, after one round of mutation load.
    Ticket,
    /// `cargo xtask check --full`: changed host source files, after five rounds of mutation load.
    Full,
    /// `cargo xtask mutate`: changed functions of host source.
    Host,
    /// `cargo xtask mutate --native-only`: changed functions of only host-exclusive native source.
    Native,
}

impl Scope {
    fn select(self, sources: Vec<PathBuf>) -> Vec<PathBuf> {
        sources
            .into_iter()
            .filter(|path| self.keeps(path))
            .collect()
    }

    fn keeps(self, path: &Path) -> bool {
        self != Self::Native || native_source_os(path).is_some()
    }

    fn workers(self) -> io::Result<String> {
        self.workers_capped(env::var_os(self.workers_variable()))
    }

    /// The variable that caps this gate's mutation workers.
    fn workers_variable(self) -> &'static str {
        match self {
            Self::Native => NATIVE_WORKERS_VARIABLE,
            Self::Ticket | Self::Full | Self::Host => HOST_WORKERS_VARIABLE,
        }
    }

    /// The gate's workers: `cap` when it is given; otherwise 8 for the host gates and the
    /// CPUs up to 16 for the native gate.
    fn workers_capped(self, cap: Option<OsString>) -> io::Result<String> {
        match (self, cap) {
            (_, Some(cap)) => cap
                .to_str()
                .and_then(|text| text.parse::<u16>().ok())
                .filter(|&count| count > 0)
                .map(|count| count.to_string())
                .ok_or_else(|| {
                    io::Error::new(
                        io::ErrorKind::InvalidInput,
                        format!(
                            "{} must be a positive whole number, not {cap:?}",
                            self.workers_variable()
                        ),
                    )
                }),
            (Self::Ticket | Self::Full | Self::Host, None) => Ok(MUTATION_WORKERS.to_owned()),
            (Self::Native, None) => Ok(std::thread::available_parallelism()?
                .get()
                .min(16)
                .to_string()),
        }
    }

    /// Rounds of the mutation-load measurement required before mutation, if any.
    fn load_rounds(self) -> Option<&'static str> {
        match self {
            Self::Ticket => Some(TICKET_MUTATION_LOAD_ROUNDS),
            Self::Full => Some(MUTATION_LOAD_ROUNDS),
            Self::Host | Self::Native => None,
        }
    }

    /// Changed sources to mutate without `--mutate-all`, since `CLIMON2_MUTATION_BASE`.
    fn changed_targets(self, root: &Path) -> io::Result<Vec<Target>> {
        let base = mutation_base();
        // Only the full gate mutates whole changed files (#445). In the own-hardware gates a
        // changed test also selects the functions it names, so a weakened test cannot pass (#449).
        let mut targets = if self == Self::Full {
            Target::whole(changed_sources(root, &base)?)
        } else {
            function_targets(root, &base, self != Self::Ticket)?
        };
        targets.retain(|target| self.keeps(&target.path));
        Ok(targets)
    }

    /// What the gate says when it has no file to mutate. The native gate that selects changes
    /// gets this far only with a changed native source, which CRAP has scored, so it says that
    /// source's changes select nothing, not that there is none (#451).
    fn nothing_to_mutate(self, selection: Selection) -> String {
        if self == Self::Native && !selection.whole_files() {
            return "The changed native Rust source selects nothing to mutate.".to_owned();
        }
        selection.nothing_to_mutate()
    }

    /// Whether the native gate has a selected native source to qualify: one it mutates, or,
    /// when it selects changes, any changed one, which CRAP scores even when its changes
    /// select no mutant (#449).
    fn qualifies(self, root: &Path, selection: Selection, targets: &[Target]) -> io::Result<bool> {
        Ok(!targets.is_empty()
            || (!selection.whole_files()
                && !self
                    .select(changed_sources(root, &mutation_base())?)
                    .is_empty()))
    }
}

/// The base that changes are measured from. Upstream --changed reads only git status and
/// cannot limit itself to shipped crates.
fn mutation_base() -> OsString {
    env::var_os("CLIMON2_MUTATION_BASE").unwrap_or_else(|| "HEAD".into())
}

/// One file's mutation selection: changed items, or the whole file when `items` is `None`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Target {
    path: PathBuf,
    items: Option<Vec<ChangedItem>>,
}

impl Target {
    fn whole(paths: Vec<PathBuf>) -> Vec<Self> {
        paths
            .into_iter()
            .map(|path| Self { path, items: None })
            .collect()
    }

    /// The changed items' lines, or `None` for a whole file.
    fn lines(&self) -> Option<BTreeSet<usize>> {
        let items = self.items.as_ref()?;
        Some(
            items
                .iter()
                .flat_map(|item| item.lines.iter().cloned().flatten())
                .collect(),
        )
    }
}

fn line_count(root: &Path, path: &Path) -> io::Result<usize> {
    Ok(fs::read_to_string(root.join(path))?.lines().count())
}

/// A target of the single run and its mutants, before coverage drops the uncovered ones.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Planned {
    target: Target,
    /// The lines holding the target's selected mutation sites, which the run mutates (its
    /// `--file-lines`), or `None` to mutate the whole file.
    lines: Option<BTreeSet<usize>>,
    /// Mutants the run makes in this file.
    mutants: usize,
}

/// The single mutator run, so the full-workspace baseline runs once.
#[derive(Debug, Eq, PartialEq)]
pub(crate) struct RunPlan {
    /// The targets with a selected mutation site.
    targets: Vec<Planned>,
}

/// `sites` gives the line of each of a file's mutation sites. A target of changed items is
/// mutated on the lines that hold its own selected sites, and is dropped without one. A whole
/// file is kept even without one, so that no scan can drop it unseen. The mutator takes each
/// file's own lines in one run, so the full-workspace baseline still runs once and no file
/// mutates a line only another file selected (#445 follow-up; until the mutator took each
/// file's lines, the run mutated their union in every file).
fn run_plan(
    targets: Vec<Target>,
    mut sites: impl FnMut(&Target) -> io::Result<Vec<usize>>,
) -> io::Result<RunPlan> {
    let mut planned = Vec::new();
    for target in targets {
        let found = sites(&target)?;
        let Some(lines) = target.lines() else {
            planned.push(Planned {
                mutants: found.len(),
                lines: None,
                target,
            });
            continue;
        };
        let own: Vec<usize> = found
            .into_iter()
            .filter(|line| lines.contains(line))
            .collect();
        if own.is_empty() {
            continue;
        }
        planned.push(Planned {
            mutants: own.len(),
            lines: Some(own.into_iter().collect()),
            target,
        });
    }
    Ok(RunPlan { targets: planned })
}

/// The line of each mutation site in each target's whole file, from one run of the mutator's
/// own scan, which runs no tests.
fn scanned_sites(root: &Path, targets: &[Target]) -> io::Result<HashMap<PathBuf, Vec<usize>>> {
    if targets.is_empty() {
        return Ok(HashMap::new());
    }
    let scanned = output(
        tool(root, "mutator")
            .args(["--scan", "--no-coverage"])
            .args(targets.iter().map(|target| &target.path)),
    )?;
    let scan = String::from_utf8_lossy(&scanned.stdout);
    targets
        .iter()
        .map(|target| Ok((target.path.clone(), scan_lines(&scan, &target.path)?)))
        .collect()
}

/// A run plan for `targets`, from one scan of their files.
fn scanned_plan(root: &Path, targets: Vec<Target>) -> io::Result<RunPlan> {
    let mut sites = scanned_sites(root, &targets)?;
    run_plan(targets, |target| {
        Ok(sites.remove(&target.path).unwrap_or_default())
    })
}

/// Each site's line in a mutator scan of `path`. A site line starts with a mark, `*` when its
/// function changed since the mutator's last snapshot, otherwise a space. The scan's header
/// names the file as the mutator does, with either separator, and relative or absolute
/// (#449 review 2); its site lines name it the same way. Fails unless the scan has a header
/// for `path` and as many of its site lines as the header counts, so that a path the mutator
/// names differently cannot pass as a file without sites.
fn scan_lines(scan: &str, path: &Path) -> io::Result<Vec<usize>> {
    Ok(scan_sites(scan, path)?
        .into_iter()
        .map(|site| site.line)
        .collect())
}

/// Each site of `path` in a mutator scan, as `scan_lines` reads them. A site line is
/// `<mark> <path>:<line> <description>[ uncovered]  [<form>]`, ` uncovered` only in a scan
/// given coverage.
fn scan_sites(scan: &str, path: &Path) -> io::Result<Vec<platform_file::Site>> {
    let path = path.display().to_string();
    // The pinned mutator writes "Scan: N mutation sites in <path>" for every file it scans,
    // even for 0 or 1 site (`format_scan` in its `report.py`); the singular is accepted too.
    let headers: Vec<(&str, &str)> = scan
        .lines()
        .filter_map(|line| {
            let header = line.strip_prefix("Scan: ")?;
            header
                .split_once(" mutation sites in ")
                .or_else(|| header.split_once(" mutation site in "))
        })
        .filter(|(_, scanned)| same_file(scanned, &path))
        .collect();
    // Prefer the header that spells the path exactly, should another only end with it.
    let Some((count, scanned)) = headers
        .iter()
        .find(|(_, scanned)| *scanned == path)
        .or(headers.first())
    else {
        return Err(io::Error::other(format!(
            "mutator scan has no \"Scan: N mutation sites in {path}\" header; \
             it names the file differently from the gate"
        )));
    };
    let prefix = format!(" {scanned}:");
    let sites = scan
        .lines()
        .filter_map(|line| {
            line.strip_prefix([' ', '*'])
                .and_then(|line| line.strip_prefix(&prefix))
        })
        .map(|rest| scan_site(&path, rest))
        .collect::<io::Result<Vec<_>>>()?;
    match count.parse::<usize>() {
        Ok(count) if count == sites.len() => Ok(sites),
        _ => Err(io::Error::other(format!(
            "mutator scan counts {count} mutation sites in {path} but lists {}",
            sites.len()
        ))),
    }
}

/// One site of `path` from the rest of its scan line, after `<path>:`.
fn scan_site(path: &str, rest: &str) -> io::Result<platform_file::Site> {
    let (line, described) = rest.split_once(' ').unwrap_or((rest, ""));
    let line = line
        .parse()
        .map_err(|error| io::Error::other(format!("mutator scan: {rest}: {error}")))?;
    let described = described
        .rsplit_once("  [")
        .map_or(described, |(text, _)| text);
    let (description, uncovered) = match described.strip_suffix(" uncovered") {
        Some(description) => (description, true),
        None => (described, false),
    };
    Ok(platform_file::Site {
        line,
        text: format!("{path}:{line} {description}"),
        uncovered,
    })
}

/// Whether the mutator's `scanned` path is the gate's relative `path`: the same once both
/// use `/`, and on Windows either case, or an absolute form ending with it.
fn same_file(scanned: &str, path: &str) -> bool {
    let normal = |text: &str| {
        let text = text.replace('\\', "/");
        if cfg!(windows) {
            text.to_lowercase()
        } else {
            text
        }
    };
    let (scanned, path) = (normal(scanned), normal(path));
    scanned == path || scanned.ends_with(&format!("/{path}"))
}

pub(crate) fn run(command: &mut Command) -> io::Result<()> {
    eprintln!("> {command:?}");
    let status = command.status()?;
    if status.success() {
        Ok(())
    } else {
        Err(io::Error::other(format!(
            "{command:?} failed with {status}"
        )))
    }
}

pub(crate) fn output(command: &mut Command) -> io::Result<Output> {
    let output = command.output()?;
    checked(command, output)
}

/// How long one inspection or compiler run of a release check (nm, readelf,
/// codesign, lipo, clang or cc on one small file) may take before it is killed.
pub(crate) const TOOL_TIMEOUT: Duration = Duration::from_secs(60);

/// Like `output`, with null stdin, but a command still running at `timeout` is
/// killed and reaped, and fails naming its process, so no tool hangs a check.
pub(crate) fn output_within(command: &mut Command, timeout: Duration) -> io::Result<Output> {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let stdout = drain(child.stdout.take().expect("piped stdout"));
    let stderr = drain(child.stderr.take().expect("piped stderr"));
    let deadline = Instant::now() + timeout;
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            child.wait()?;
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                format!(
                    "{command:?} (pid {}) did not exit within {timeout:?}; killed and reaped",
                    child.id()
                ),
            ));
        }
        thread::sleep(Duration::from_millis(10));
    };
    let output = Output {
        status,
        stdout: stdout.join().expect("stdout reader")?,
        stderr: stderr.join().expect("stderr reader")?,
    };
    checked(command, output)
}

fn drain(mut pipe: impl Read + Send + 'static) -> thread::JoinHandle<io::Result<Vec<u8>>> {
    thread::spawn(move || {
        let mut bytes = Vec::new();
        pipe.read_to_end(&mut bytes).map(|_| bytes)
    })
}

/// A finished command's output, or its failure with its diagnostics.
fn checked(command: &Command, output: Output) -> io::Result<Output> {
    if output.status.success() {
        Ok(output)
    } else {
        Err(io::Error::other(format!(
            "{command:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        )))
    }
}

fn tool_root(root: &Path) -> PathBuf {
    root.join(".metrics/tools")
}

fn verify_checkout(path: &Path, revision: &str) -> io::Result<()> {
    let head = output(
        Command::new("git")
            .arg("-C")
            .arg(path)
            .args(["rev-parse", "HEAD"]),
    )?;
    if String::from_utf8_lossy(&head.stdout).trim() != revision {
        return Err(io::Error::other(format!(
            "{} must be pinned to {revision}",
            path.display()
        )));
    }
    run(Command::new("git")
        .arg("-C")
        .arg(path)
        .args(["diff", "--exit-code", "HEAD"]))
}

/// Checks out `repository` at `revision` in `destination`: a clone where there is none, and
/// otherwise the revision fetched into the checkout an earlier setup left, which a newer pin
/// moves on. A checkout with changes of its own is not moved, and fails the check.
fn pinned_checkout(destination: &Path, repository: &str, revision: &str) -> io::Result<()> {
    let git = || {
        let mut command = Command::new("git");
        command.arg("-C").arg(destination);
        command
    };
    if !destination.try_exists()? {
        run(Command::new("git")
            .args(["clone", "--quiet", "--no-checkout", repository])
            .arg(destination))?;
    } else if verify_checkout(destination, revision).is_ok() {
        return Ok(());
    } else {
        run(git().args(["fetch", "--quiet", "origin"]))?;
    }
    run(git().args(["checkout", "--quiet", "--detach", revision]))?;
    verify_checkout(destination, revision)
}

pub fn setup(root: &Path) -> io::Result<()> {
    let tools = tool_root(root);
    fs::create_dir_all(&tools)?;
    for (name, repository, revision) in TOOLS {
        pinned_checkout(&tools.join(name), repository, revision)?;
    }
    let python = env::var_os("CLIMON2_QUALITY_PYTHON").unwrap_or_else(|| "python3".into());
    run(Command::new(&python).args([
        "-c",
        "import sys; assert sys.version_info >= (3, 11), 'quality tools need Python >=3.11; set CLIMON2_QUALITY_PYTHON'",
    ]))?;
    let environment = tools.join("venv");
    if !environment.try_exists()? {
        run(Command::new(python).args(["-m", "venv"]).arg(&environment))?;
    }
    run(Command::new(venv_python(root))
        .args(["-m", "pip", "install", "--disable-pip-version-check", "-r"])
        .arg(root.join("tools/quality-requirements.txt"))
        .arg(tools.join("crapper"))
        .arg(tools.join("mutator")))?;
    let installed = Command::new(env!("CARGO"))
        .args(["llvm-cov", "--version"])
        .output()?;
    if !installed.status.success() {
        run(Command::new(env!("CARGO")).args([
            "install",
            "cargo-llvm-cov",
            "--version",
            LLVM_COV,
            "--locked",
        ]))?;
    }
    verify_llvm_cov()
}

fn verify_llvm_cov() -> io::Result<()> {
    let version = output(Command::new(env!("CARGO")).args(["llvm-cov", "--version"]))?;
    let expected = format!("cargo-llvm-cov {LLVM_COV}");
    if String::from_utf8_lossy(&version.stdout).trim() != expected {
        return Err(io::Error::other(format!(
            "expected {expected}; install it with cargo install cargo-llvm-cov --version {LLVM_COV} --locked --force"
        )));
    }
    Ok(())
}

/// Fails unless the pinned quality tools are installed; run once before using [`tool`].
fn verify_tools(root: &Path) -> io::Result<()> {
    let tools = tool_root(root);
    if !venv_python(root).is_file() {
        return Err(io::Error::other(
            "quality tools are missing; run cargo xtask setup-quality",
        ));
    }
    for (package, _, revision) in TOOLS {
        verify_checkout(&tools.join(package), revision)?;
    }
    Ok(())
}

/// The pinned tools' Python, in the virtual environment's layout on this platform.
fn venv_python(root: &Path) -> PathBuf {
    let environment = tool_root(root).join("venv");
    if cfg!(windows) {
        environment.join("Scripts").join("python.exe")
    } else {
        environment.join("bin").join("python")
    }
}

fn tool(root: &Path, name: &str) -> Command {
    let mut command = Command::new(venv_python(root));
    command.args(["-m", name]).current_dir(root);
    command
}

/// Each mutation build owns its relative target; inherited build paths must not re-share it.
fn own_targets(command: &mut Command) -> &mut Command {
    command
        .env_remove("CARGO_TARGET_DIR")
        .env_remove("CARGO_BUILD_TARGET_DIR")
        .env_remove("CARGO_BUILD_BUILD_DIR")
}

fn mutation_command(root: &Path) -> io::Result<Command> {
    let mut command = tool(root, "mutator");
    own_targets(&mut command)
        .args(["--test-command", &test_command(&venv_python(root))?])
        .args(["--timeout-factor", MUTATOR_LIMIT_FACTOR]);
    Ok(command)
}

/// The mutator's typed test command, with the Python path already in it, so no shell
/// (sh, or cmd.exe on Windows) is left to expand a variable. Both shells keep a
/// double-quoted path whole unless it holds a character they expand there.
fn test_command(python: &Path) -> io::Result<String> {
    let python = python.to_string_lossy();
    if python.contains(['"', '$', '`', '%']) {
        return Err(io::Error::other(format!(
            "the quality tools' Python path cannot be quoted for a shell: {python}"
        )));
    }
    Ok(format!(r#""{python}" tools/test-mutation.py"#))
}

/// The suite the gate runs on macOS and Windows (#1662, #1663, #1613 points 1, 4 and 15):
/// what each one's Platform job runs. The `climon2-platform` package's tests alone cover and
/// judge its platform files; the installer's and the launcher's own tests cover theirs. Each
/// run comes after the builds its tests need ([`crate::mutant_runs::needed_builds`]): the
/// launcher first, as the installer's Unix tests install the `c2` its run builds. A mutant's
/// own package's runs still come first in its build (`tools/test-mutation.py`), so a mutant
/// of the installer dies before the long runs.
pub(crate) const PLATFORM_SUITE: &[&[&str]] = &[
    &["-p", "climon2-launcher"],
    &["-p", "climon2-install"],
    &["-p", "climon2-platform"],
];

/// The suite the gate of the system `os` runs, as `cargo test` argument lists: the whole
/// workspace on Linux, and on macOS and Windows what their Platform jobs run.
pub(crate) fn suite(os: &str) -> &'static [&'static [&'static str]] {
    if os == "linux" {
        &[&["--workspace"]]
    } else {
        PLATFORM_SUITE
    }
}

/// How many test programs run at once: `given`, the variable's value, or else `usual`.
/// None, for `cargo test`'s one at a time, where that is `0`.
fn test_jobs(given: Option<OsString>, usual: String) -> Option<OsString> {
    let jobs = given.unwrap_or_else(|| usual.into());
    (jobs != "0").then_some(jobs)
}

/// The usual test programs at once on `os` with `cpus` CPUs, as the gate's own runs of
/// the suite and as each of its `workers` mutation workers. On Linux 16 and 8 each,
/// measured on the owner's 32-CPU PC with the gate held to 16 CPUs (#1563): its tests
/// now wait on clocks they control, so a test that fails under this load gets its own
/// ticket. Elsewhere a quarter of the CPUs, and three quarters shared among the
/// workers, at least one each (#1147): the owner's Intel MacBook has 16, for 4 and 12.
fn usual_test_programs(os: &str, cpus: usize, workers: &str) -> (u16, u16) {
    if os == "linux" {
        return (16, 8);
    }
    let share = |part: usize| u16::try_from(cpus * part / 4).unwrap_or(u16::MAX).max(1);
    (share(1), shared_test_jobs(workers, share(3)))
}

/// [`usual_test_programs`] on this machine, as one CPU where its CPUs cannot be counted.
fn usual_here(workers: &str) -> (u16, u16) {
    let cpus = thread::available_parallelism().map_or(1, |cpus| cpus.get());
    usual_test_programs(env::consts::OS, cpus, workers)
}

/// A command that takes `cargo test`'s arguments and runs those tests for the gate
/// itself: several test programs at once, as [`GATE_TEST_JOBS_VARIABLE`] says.
pub(crate) fn cargo_test(root: &Path) -> io::Result<Command> {
    let usual = usual_here("1").0.to_string();
    let jobs = test_jobs(env::var_os(GATE_TEST_JOBS_VARIABLE), usual);
    cargo_test_at_once(root, jobs)
}

fn cargo_test_at_once(root: &Path, jobs: Option<OsString>) -> io::Result<Command> {
    let Some(jobs) = jobs else {
        let mut command = Command::new(env!("CARGO"));
        command.arg("test");
        return Ok(command);
    };
    let python = venv_python(root);
    if !python.is_file() {
        return Err(io::Error::other(
            "quality tools are missing; run cargo xtask setup-quality",
        ));
    }
    let mut command = Command::new(python);
    command
        .arg(root.join("tools/parallel-tests.py"))
        .arg(env!("CARGO"))
        .arg(jobs);
    Ok(command)
}

/// The flags `.cargo/config.toml` gives Windows builds. A worker's folder lies inside the
/// workspace, so Cargo finds that file there and again in the workspace itself, and joins
/// the two lists. To Cargo the doubled flags are others, so it built every crate of a copied
/// build again (#2168). `RUSTFLAGS` replaces both lists, in the warm build and the workers.
const WINDOWS_RUSTFLAGS: &str = "-C target-feature=+crt-static";

/// Names the suite of `os` to the quality scripts when it is only part of the workspace;
/// without it they test the whole workspace. It also applies the worker job limit, and
/// says how many test programs a worker runs at once.
fn suite_environment<'a>(command: &'a mut Command, os: &str, workers: &str) -> &'a mut Command {
    let jobs = test_jobs(
        env::var_os(WORKER_TEST_JOBS_VARIABLE),
        usual_here(workers).1.to_string(),
    );
    worker_test_jobs(command, jobs);
    let suite = suite(os);
    if suite != [["--workspace"]] {
        command.env(
            "CLIMON2_MUTATION_SUITE",
            serde_json::to_string(suite).expect("the suite serializes"),
        );
    }
    if os == "windows" {
        command.env("RUSTFLAGS", WINDOWS_RUSTFLAGS);
    }
    worker_limits(command, env::var_os(WORKER_JOBS_VARIABLE))
}

/// Cargo and libtest read their limits from the environment, which the mutator passes on
/// to every worker. Workers build without debug info: each has its own target folder,
/// which with debug info nears 8.4 GB on Windows, and the gate's workers together filled
/// the owner's VM's disk.
/// Workers keep no failed tests' evidence (#158): a mutant that fails a
/// test is the gate working, and its evidence would bury a real failure's.
fn worker_limits(command: &mut Command, jobs: Option<OsString>) -> &mut Command {
    command
        .env("CARGO_PROFILE_DEV_DEBUG", "0")
        .env_remove("CLIMON2_TEST_EVIDENCE");
    if let Some(jobs) = jobs {
        command
            .env("CARGO_BUILD_JOBS", &jobs)
            .env("RUST_TEST_THREADS", &jobs);
    }
    command
}

/// Each of `workers` workers' share of `total` test programs at once, at least one.
fn shared_test_jobs(workers: &str, total: u16) -> u16 {
    let workers = workers.parse::<u16>().unwrap_or(u16::MAX).max(1);
    (total / workers).max(1)
}

/// Tells a quality script how many test programs each of its test runs has running at
/// once, or with None that `cargo test` runs them.
fn worker_test_jobs(command: &mut Command, jobs: Option<OsString>) -> &mut Command {
    match jobs {
        Some(jobs) => command.env("CLIMON2_TEST_JOBS", jobs),
        None => command.env_remove("CLIMON2_TEST_JOBS"),
    }
}

fn changed_sources(root: &Path, base: &OsStr) -> io::Result<Vec<PathBuf>> {
    let (_, files) = changed_files(root, base)?;
    let paths: BTreeSet<_> = files.into_iter().map(|(path, _)| path).collect();
    Ok(paths.into_iter().collect())
}

/// A changed source and its path at the base, which is `None` when the file is new.
type ChangedFile = (PathBuf, Option<PathBuf>);

/// Changed shipped sources since the merge base of `base` and `HEAD`, each with its base
/// path unless git reports it as new.
/// Renames compare against their old path; added, copied and untracked files are new.
fn changed_files(root: &Path, base: &OsStr) -> io::Result<(String, Vec<ChangedFile>)> {
    let commit = output(
        Command::new("git")
            .current_dir(root)
            .args(["rev-parse", "--verify", "--end-of-options"])
            .arg(format!("{}^{{commit}}", base.to_string_lossy())),
    )?;
    let commit = String::from_utf8(commit.stdout).map_err(io::Error::other)?;
    // A base that moved on after the branch point must not bring in its own changes.
    let merge_base =
        output(
            Command::new("git")
                .current_dir(root)
                .args(["merge-base", commit.trim(), "HEAD"]),
        )?;
    let commit = String::from_utf8(merge_base.stdout)
        .map_err(io::Error::other)?
        .trim()
        .to_owned();
    let changed = output(
        Command::new("git")
            .current_dir(root)
            .args(["diff", "--name-status", "-z", "-M", "--diff-filter=ACMR"])
            .arg(&commit)
            .arg("--")
            .args(SHIPPED),
    )?;
    let untracked = output(
        Command::new("git")
            .current_dir(root)
            .args(["ls-files", "--others", "--exclude-standard", "-z", "--"])
            .args(SHIPPED),
    )?;
    let mut files = name_status(&changed.stdout)?;
    for path in nul_separated(&untracked.stdout)? {
        files.push((path, None));
    }
    files.retain(|(path, _)| is_active_source(root, path));
    files.sort();
    Ok((commit, files))
}

/// `git diff --name-status -z` records as (path, base path).
fn name_status(bytes: &[u8]) -> io::Result<Vec<ChangedFile>> {
    let mut fields = nul_separated(bytes)?.into_iter();
    let mut files = Vec::new();
    while let Some(status) = fields.next() {
        let status = status.to_string_lossy().into_owned();
        let first = fields
            .next()
            .ok_or_else(|| io::Error::other("truncated git diff"))?;
        let file = match status.chars().next() {
            Some('M') => (first.clone(), Some(first)),
            Some('R') => {
                let new = fields
                    .next()
                    .ok_or_else(|| io::Error::other("truncated rename"))?;
                renamed(new, first)
            }
            Some('C') => (
                fields
                    .next()
                    .ok_or_else(|| io::Error::other("truncated copy"))?,
                None,
            ),
            _ => (first, None),
        };
        files.push(file);
    }
    Ok(files)
}

/// A renamed file compared against its old path, unless the rename moves it into a platform
/// file, or to a suffix another runner owns: the file is new to its runner, which has never
/// judged its mutants, so it is selected whole (#1631).
fn renamed(new: PathBuf, old: PathBuf) -> ChangedFile {
    let owner = crate::platform_file::owner(&new);
    if owner.is_some() && owner != crate::platform_file::owner(&old) {
        (new, None)
    } else {
        (new, Some(old))
    }
}

fn nul_separated(bytes: &[u8]) -> io::Result<Vec<PathBuf>> {
    bytes
        .split(|byte| *byte == 0)
        .filter(|path| !path.is_empty())
        .map(|path| {
            Ok(PathBuf::from(
                std::str::from_utf8(path).map_err(io::Error::other)?,
            ))
        })
        .collect()
}

/// The selection of the ticket gate and the own-hardware gates: each changed file's changed
/// items. New files are whole, and so is a file whose changes `changed_items` marks whole.
/// With `tests_select`, a file's changed tests also select the functions they name.
fn function_targets(root: &Path, base: &OsStr, tests_select: bool) -> io::Result<Vec<Target>> {
    let (commit, files) = changed_files(root, base)?;
    let mut targets = Vec::new();
    for (path, base_path) in files {
        let items = match base_path {
            None => None,
            Some(base_path) => select(
                file_changes(root, &commit, &base_path, &path)?,
                tests_select,
            ),
        };
        if items.as_ref().is_none_or(|items| !items.is_empty()) {
            targets.push(Target { path, items });
        }
    }
    Ok(targets)
}

/// One file's selection, `None` for the whole file. With `tests_select`, changed tests also
/// select the functions they name, and the whole file when they name none (#449).
fn select(changes: Changes, tests_select: bool) -> Option<Vec<ChangedItem>> {
    if changes.whole {
        return None;
    }
    let mut items = changes.items;
    if tests_select && let Some(tested) = changes.tested {
        if tested.is_empty() {
            return None;
        }
        for item in tested {
            if !items.contains(&item) {
                items.push(item);
            }
        }
        items.sort_by_key(|item| item.lines.first().map(|lines| *lines.start()));
    }
    Some(items)
}

fn file_changes(root: &Path, commit: &str, base_path: &Path, path: &Path) -> io::Result<Changes> {
    let base = output(
        Command::new("git")
            .current_dir(root)
            .args(["cat-file", "-p"])
            .arg(format!("{commit}:{}", base_path.display())),
    )?;
    changed_items(
        &String::from_utf8_lossy(&base.stdout),
        &fs::read_to_string(root.join(path))?,
    )
    .map_err(|error| io::Error::other(format!("{}: {error}", path.display())))
}

fn shipped_sources(root: &Path) -> io::Result<Vec<PathBuf>> {
    let sources = output(
        Command::new("git")
            .current_dir(root)
            .args([
                "ls-files",
                "--cached",
                "--others",
                "--exclude-standard",
                "-z",
                "--",
            ])
            .args(SHIPPED),
    )?;
    source_paths(root, &[sources.stdout])
}

/// The runner whose own source `path` is: a platform file's by its suffix (`.unix.rs` is
/// Linux's, #1613 point 5), a launcher or installer file's by its line in
/// `native-sources.txt`; None for shared source.
pub(crate) fn native_source_os(path: &Path) -> Option<&'static str> {
    platform_file::owner(path).or_else(|| registered_os(path))
}

fn registered_os(path: &Path) -> Option<&'static str> {
    // The hosted selector reads this same registry before requesting a native runner.
    include_str!("native-sources.txt").lines().find_map(|line| {
        let (os, file) = line
            .split_once(' ')
            .expect("OS and path in native-sources.txt");
        (path == Path::new(file)).then_some(os)
    })
}

fn native_source_is_active(path: &Path) -> bool {
    native_source_os(path).is_none_or(|os| os == env::consts::OS)
}

fn source_paths(root: &Path, outputs: &[Vec<u8>]) -> io::Result<Vec<PathBuf>> {
    let mut paths = BTreeSet::new();
    for bytes in outputs {
        for path in nul_separated(bytes)? {
            if is_active_source(root, &path) {
                paths.insert(path);
            }
        }
    }
    Ok(paths.into_iter().collect())
}

fn is_active_source(root: &Path, path: &Path) -> bool {
    path.extension().is_some_and(|extension| extension == "rs")
        && root.join(path).is_file()
        && native_source_is_active(path)
        && !is_test_module(path)
}

/// Whether `path` is a test-only module file under a crate's `src/`: a
/// `tests.rs`, a one-platform test file `<source>.<os>.tests.rs` (#1586
/// point 11, #1672), or any file in a `tests/` folder below `src/`. Each is
/// test code, as an inline `mod tests` is, which the crapper does not score
/// either (#518).
fn is_test_module(path: &Path) -> bool {
    let below_src: Vec<_> = path
        .components()
        .map(|component| component.as_os_str())
        .skip_while(|component| *component != "src")
        .skip(1)
        .collect();
    below_src.split_last().is_some_and(|(file, folders)| {
        *file == "tests.rs"
            || is_platform_tests(&file.to_string_lossy())
            || folders.iter().any(|folder| *folder == "tests")
    })
}

/// Whether the file `name` is `<source>.<os>.tests.rs`: a platform file's
/// name with `.tests` before `.rs`.
fn is_platform_tests(name: &str) -> bool {
    name.strip_suffix(".tests.rs")
        .is_some_and(|stem| platform_file::is_platform_file(Path::new(&format!("{stem}.rs"))))
}

fn verify_native_coverage(root: &Path, report: &Path) -> io::Result<()> {
    for file in fs::read_to_string(report)?
        .lines()
        .filter_map(|line| line.strip_prefix("SF:"))
    {
        let path = Path::new(file);
        let relative = path.strip_prefix(root).unwrap_or(path);
        // macOS compiles `.unix.rs` files that only Linux scores (#1613 point 8).
        let compiled = platform_file::compiled_on(relative, env::consts::OS)
            .unwrap_or_else(|| native_source_is_active(relative));
        if !compiled {
            return Err(io::Error::other(format!(
                "compiled native source would escape quality gates: {}",
                relative.display()
            )));
        }
    }
    Ok(())
}

fn mutation_targets(root: &Path, selection: Selection, scope: Scope) -> io::Result<Vec<Target>> {
    if !selection.whole_files() {
        return scope.changed_targets(root);
    }
    let sources = scope.select(shipped_sources(root)?);
    // The shipped sources are workspace-relative paths.
    Ok(Target::whole(
        sources
            .into_iter()
            .filter(|path| selection.keeps(path))
            .collect(),
    ))
}

/// What the gate would mutate: each target, its line counts and mutants, and the single run.
/// Mutants are counted before coverage, which drops those on lines no test runs.
fn plan_text(
    root: &Path,
    selection: Selection,
    targets: &[Target],
    run: &RunPlan,
) -> io::Result<String> {
    if targets.is_empty() {
        return Ok(format!("{}\n", selection.nothing_to_mutate()));
    }
    let mut text = String::new();
    for target in targets {
        let total = line_count(root, &target.path)?;
        let path = target.path.display();
        let planned = run
            .targets
            .iter()
            .find(|planned| planned.target.path == target.path);
        let mutants = match planned {
            None => "no mutants".to_owned(),
            Some(planned) => format!("{} mutants", planned.mutants),
        };
        let (Some(items), Some(lines)) = (&target.items, target.lines()) else {
            text += &format!("{path}: whole file, {total} lines, {mutants}\n");
            continue;
        };
        text += &format!(
            "{path}: {} changed items, {} of {total} lines, {mutants}\n",
            items.len(),
            lines.len()
        );
        for item in items {
            let spans: Vec<_> = item.lines.iter().map(span).collect();
            text += &format!("  {}  lines {}\n", item.name, spans.join(","));
        }
    }
    let files = run.targets.len();
    let mutants: usize = run.targets.iter().map(|planned| planned.mutants).sum();
    let scoped = run.targets.iter().any(|planned| planned.lines.is_some());
    text += &match () {
        _ if files == 0 => {
            "No selected line holds a mutation site; nothing to mutate.\n".to_owned()
        }
        _ if !scoped => {
            format!("One mutator run over {files} files, {mutants} mutants, whole files.\n")
        }
        _ => format!(
            "One mutator run over {files} files, {mutants} mutants, each changed file on the \
             lines holding its own selected mutation sites.\n"
        ),
    };
    Ok(text)
}

fn span(lines: &RangeInclusive<usize>) -> String {
    if lines.start() == lines.end() {
        lines.start().to_string()
    } else {
        format!("{}-{}", lines.start(), lines.end())
    }
}

/// Prints what the gate would mutate, without running anything else.
pub fn plan(root: &Path, selection: Selection, scope: Scope) -> io::Result<()> {
    let targets = mutation_targets(root, selection, scope)?;
    if !targets.is_empty() {
        verify_tools(root)?;
    }
    let run = scanned_plan(root, targets.clone())?;
    print!("{}", plan_text(root, selection, &targets, &run)?);
    Ok(())
}

/// Whether the system `os` runs the gate of `scope`: macOS and Windows gate only their own
/// platform files (#1662, #1663). Their suite is what their Platform
/// jobs run, which cannot judge shared source.
fn gates_on(os: &str, scope: Scope) -> io::Result<()> {
    if os != "linux" && scope != Scope::Native {
        return Err(io::Error::other(format!(
            "{os} gates only its own platform files: run `cargo xtask mutate --native-only`"
        )));
    }
    Ok(())
}

pub fn check(root: &Path, selection: Selection, scope: Scope) -> io::Result<()> {
    if gates_the_page(env::consts::OS, scope) {
        // First: it takes seconds, and the Rust gate can take hours.
        check_page(root, scope)?;
    }
    check_as(env::consts::OS, root, selection, scope)
}

/// The part of the gate that covers the web monitor's page, with the workers of `scope`.
pub(crate) fn check_page(root: &Path, scope: Scope) -> io::Result<()> {
    verify_tools(root)?;
    let crapper = || tool(root, "crapper");
    crate::page_gate::check(root, crapper, CRAP_THRESHOLD, &scope.workers()?)
}

/// Whether the gate of the system `os` covers the web monitor's page: Linux's, as all
/// other shared source.
fn gates_the_page(os: &str, scope: Scope) -> bool {
    os == "linux" && scope != Scope::Native
}

/// [`check`] as the system `os` runs it: `os` decides which scopes it gates, its suite and
/// how it measures. The sources it reads and their coverage stay those of this system, whose
/// compiler builds them. The gate's tests give `os`, to check each system's gate anywhere.
fn check_as(os: &str, root: &Path, selection: Selection, scope: Scope) -> io::Result<()> {
    gates_on(os, scope)?;
    let sources = shipped_sources(root)?;
    let scored: Vec<_> = scope
        .select(sources.clone())
        .into_iter()
        .filter(|path| selection.scores(path))
        .collect();
    let targets = mutation_targets(root, selection, scope)?;
    if scope == Scope::Native && !scope.qualifies(root, selection, &targets)? {
        eprintln!("No selected native Rust source to qualify; shared source is checked locally.");
        return Ok(());
    }
    verify_llvm_cov()?;
    verify_tools(root)?;
    let running = env::current_exe().ok();
    for line in kept_builds::trim(root, os, running.as_deref()) {
        eprintln!("Kept builds: {line}.");
    }
    if scope == Scope::Native && os == "windows" {
        // The Windows tooling has no history behind it (docs/for-humans/windows/quality.md): prove
        // mutants really run and killed processes keep coverage before trusting either.
        sentinel(root)?;
        killed_coverage_probe(root)?;
    }
    let report = coverage_report(root, suite(os))?;
    verify_native_coverage(root, &report)?;
    run(tool(root, "crapper")
        .args(["--use-existing-coverage", "--threshold", CRAP_THRESHOLD])
        .args(&scored))?;
    let workers = scope.workers()?;
    let stage_timeouts = root.join(STAGE_TIMEOUTS);
    if !baseline_measures(os, scope) {
        // Unloaded and warm: before the load rounds that rehearse them and any mutation worker.
        let paths: Vec<_> = targets.iter().map(|target| &target.path).collect();
        run(suite_environment(
            own_targets(&mut python_script(root, "test-mutation.py")),
            os,
            &workers,
        )
        .arg(MUTATION_TIMEOUT_FACTOR)
        .arg(&stage_timeouts)
        .args(paths))?;
    }
    if let Some(rounds) = scope.load_rounds() {
        // Its suites run as the workers do, in their environment.
        run(suite_environment(
            own_targets(&mut python_script(root, "check-mutation-load.py")),
            os,
            &workers,
        )
        .args([
            "--workers",
            &workers,
            "--rounds",
            rounds,
            "--timeout-factor",
            MUTATION_TIMEOUT_FACTOR,
            "--stage-timeouts",
        ])
        .arg(&stage_timeouts))?;
    }
    if targets.is_empty() {
        eprintln!("{}", scope.nothing_to_mutate(selection));
        return Ok(());
    }
    let run = scanned_plan(root, targets.clone())?;
    eprint!("{}", plan_text(root, selection, &targets, &run)?);
    if run.targets.is_empty() {
        return Ok(());
    }
    verify_worker_baseline(root, os, &sources, &workers, &run)?;
    let uncovered = uncovered_platform_mutants(root, &run, &report)?;
    for mutant in &uncovered {
        eprintln!("{mutant}");
    }
    let mutated = mutate(root, os, &workers, run, scope, &stage_timeouts);
    if !uncovered.is_empty() {
        eprintln!(
            "{} mutants of platform files are on lines no test reaches; each must be \
             reached by the climon2-platform package's tests (#1613 point 10)",
            uncovered.len()
        );
    }
    mutated?;
    match uncovered.len() {
        0 => Ok(()),
        count => Err(io::Error::other(format!(
            "{count} uncovered mutants of platform files"
        ))),
    }
}

/// The mutants of the run's platform files on lines the coverage `report` shows no test
/// reaching, as `UNCOVERED path:line description` (#1613 points 10 to 13). Those of any other
/// file are skipped as before.
fn uncovered_platform_mutants(
    root: &Path,
    run: &RunPlan,
    report: &Path,
) -> io::Result<Vec<String>> {
    let files: Vec<_> = run
        .targets
        .iter()
        .filter(|planned| platform_file::is_platform_file(&planned.target.path))
        .map(|planned| (planned.target.path.as_path(), planned.lines.as_ref()))
        .collect();
    uncovered_mutants(root, &files, report)
}

/// The mutants of `files`, each on its own lines when given, on lines the coverage `report`
/// shows no test reaching, from one mutator scan given that coverage.
fn uncovered_mutants(
    root: &Path,
    files: &[(&Path, Option<&BTreeSet<usize>>)],
    report: &Path,
) -> io::Result<Vec<String>> {
    if files.is_empty() {
        return Ok(Vec::new());
    }
    let reported = platform_file::reported_files(root, &fs::read_to_string(report)?);
    let scanned = output(
        tool(root, "mutator")
            .args(["--scan", "--use-existing-coverage"])
            .args(files.iter().map(|(path, _)| path)),
    )?;
    let scan = String::from_utf8_lossy(&scanned.stdout);
    let mut uncovered = Vec::new();
    for &(path, lines) in files {
        let sites = scan_sites(&scan, path)?;
        uncovered.extend(platform_file::uncovered(
            &sites,
            lines,
            reported.contains(path),
        ));
    }
    Ok(uncovered)
}

/// The coverage report of one instrumented run of `suite`, where the mutator and crapper
/// read it, in place of any earlier one.
fn coverage_report(root: &Path, suite: &[&[&str]]) -> io::Result<PathBuf> {
    let report = root.join("target/coverage/rust/lcov.info");
    fs::create_dir_all(report.parent().expect("report directory"))?;
    if report.try_exists()? {
        fs::remove_file(&report)?;
    }
    let coverage = Coverage::prepare(root, &root.join("target/coverage-build"))?;
    for selection in suite {
        run(&mut coverage.test(cargo_test(root)?, selection))?;
    }
    coverage.report(&report)?;
    if fs::metadata(&report)?.len() == 0 {
        return Err(io::Error::other("coverage report is empty"));
    }
    Ok(report)
}

/// The `climon2-platform` package alone, which judges and covers a platform file (#1613
/// points 1 and 15).
const PLATFORM_PACKAGE: &[&[&str]] = &[&["-p", "climon2-platform"]];

/// `cargo xtask uncovered-platform-mutants`: prints each mutant of this system's own platform
/// files that no test of the `climon2-platform` package alone
/// reaches (#1613 point 16). A worklist: what it finds fails nothing. Its coverage run
/// replaces the gate's report.
pub fn uncovered_platform_worklist(root: &Path) -> io::Result<()> {
    let files: Vec<PathBuf> = shipped_sources(root)?
        .into_iter()
        .filter(|path| worklisted(path, env::consts::OS))
        .collect();
    if files.is_empty() {
        println!("No platform file of this system to list.");
        return Ok(());
    }
    verify_llvm_cov()?;
    verify_tools(root)?;
    let report = coverage_report(root, PLATFORM_PACKAGE)?;
    let whole: Vec<_> = files.iter().map(|path| (path.as_path(), None)).collect();
    let uncovered = uncovered_mutants(root, &whole, &report)?;
    for mutant in &uncovered {
        println!("{mutant}");
    }
    println!(
        "{} uncovered mutants in {} platform files under `cargo test -p climon2-platform` alone.",
        uncovered.len(),
        files.len()
    );
    Ok(())
}

/// Whether the worklist on `os` lists `path`: a platform file `os` owns by its suffix. A
/// listed launcher or installer file has none, and keeps its own package's tests.
fn worklisted(path: &Path, os: &str) -> bool {
    platform_file::owner(path) == Some(os)
}

/// Whether the mutator's own run of the unmutated suite, which it makes unloaded before
/// its workers start, measures the stage timeouts, so that the gate does not run the
/// suite once more only to time it. It does where the suite is named, which leaves no
/// earlier stage to time, and no load round rehearses the timeouts before the mutator
/// starts.
fn baseline_measures(os: &str, scope: Scope) -> bool {
    suite(os) != [["--workspace"]] && scope.load_rounds().is_none()
}

/// Names the stage timeouts file to the mutator `mutation`, whose workers apply it, and
/// has its own run of the suite write that file where no earlier run did. The workers are
/// told the timeout factor too: a test program that outlives its timeout is held to that
/// factor times its twin's run in the unchanged build, under the same load (#1568).
fn timed<'a>(
    mutation: &'a mut Command,
    os: &str,
    scope: Scope,
    stage_timeouts: &Path,
) -> &'a mut Command {
    mutation
        .env("CLIMON2_MUTATION_STAGE_TIMEOUTS", stage_timeouts)
        .env("CLIMON2_MUTATION_TIMEOUT_FACTOR", MUTATION_TIMEOUT_FACTOR)
        .env("CLIMON2_MUTATION_LIMIT_FACTOR", MUTATOR_LIMIT_FACTOR);
    if baseline_measures(os, scope) {
        mutation.env("CLIMON2_MUTATION_MEASURE", MUTATION_TIMEOUT_FACTOR);
    }
    mutation
}

/// Tells the mutator `mutation`, whose workers read it, the test runs chosen for the
/// mutants of each of `paths` that has its own (`crate::mutant_runs`); the others keep the
/// suite.
fn chosen_runs<'a, 'p>(
    mutation: &'a mut Command,
    paths: impl IntoIterator<Item = &'p Path>,
) -> &'a mut Command {
    match crate::mutant_runs::told_here(paths) {
        Some(runs) => mutation.env("CLIMON2_MUTATION_RUNS", runs),
        None => mutation.env_remove("CLIMON2_MUTATION_RUNS"),
    }
}

/// One mutator run for every target, so the full-workspace baseline runs once.
/// Its workers apply `stage_timeouts`, measured for at least every target.
fn mutate(
    root: &Path,
    os: &str,
    workers: &str,
    run_plan: RunPlan,
    scope: Scope,
    stage_timeouts: &Path,
) -> io::Result<()> {
    clear_mutation_history(root)?;
    let record = root.join(mutation_record::FOLDER);
    mutation_record::prepare(&record)?;
    let mut mutation = mutation_command(root)?;
    mutation.env(mutation_record::VARIABLE, &record);
    let paths = run_plan
        .targets
        .iter()
        .map(|planned| planned.target.path.as_path());
    chosen_runs(&mut mutation, paths);
    suite_environment(timed(&mut mutation, os, scope, stage_timeouts), os, workers).args([
        "--use-existing-coverage",
        "--mutate-all",
        "--max-workers",
        workers,
    ]);
    for planned in &run_plan.targets {
        if let Some(lines) = &planned.lines {
            let mut file_lines = planned.target.path.clone().into_os_string();
            file_lines.push(format!("={}", joined(lines)));
            mutation.arg("--file-lines").arg(file_lines);
        }
    }
    mutation.args(
        run_plan
            .targets
            .into_iter()
            .map(|planned| planned.target.path),
    );
    eprintln!("> {mutation:?}");
    // The mutator prints its results when it ends. They are shown once they are proven.
    let ended = mutation.stderr(Stdio::inherit()).output()?;
    let log = String::from_utf8_lossy(&ended.stdout);
    if let Some(stopped) = mutation_record::stopped_for_memory(&record)? {
        println!("{stopped}");
    }
    if let Err(error) = mutation_record::verify(&record, &log) {
        // Nor may a later run of the mutator carry them forward.
        clear_mutation_history(root)?;
        return Err(error);
    }
    print!("{log}");
    if ended.status.success() {
        return Ok(());
    }
    Err(io::Error::other(format!(
        "{mutation:?} failed with {}",
        ended.status
    )))
}

/// Removes the mutator's per-file history, so no outcome of an earlier run is carried forward and
/// the result depends only on this run.
fn clear_mutation_history(root: &Path) -> io::Result<()> {
    match fs::remove_dir_all(root.join(".metrics/mutate")) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

fn joined(lines: &BTreeSet<usize>) -> String {
    lines
        .iter()
        .map(usize::to_string)
        .collect::<Vec<_>>()
        .join(",")
}

/// A repository quality script, run by the pinned tools' Python with the workspace and Cargo.
fn python_script(root: &Path, script: &str) -> Command {
    let mut command = Command::new(venv_python(root));
    command
        .arg(root.join("tools").join(script))
        .arg(root)
        .arg(env!("CARGO"))
        .current_dir(root);
    command
}

fn verify_worker_baseline(
    root: &Path,
    os: &str,
    sources: &[PathBuf],
    workers: &str,
    run_plan: &RunPlan,
) -> io::Result<()> {
    let mut check = python_script(root, "check-mutation-workspace.py");
    run(warming(
        suite_environment(own_targets(&mut check), os, workers),
        os,
        workers,
        run_plan,
    )
    .args(sources))
}

/// On Windows, where a worker's build is kept from one gate to the next or starts from
/// nothing, has `check` make the build of each worker that `run_plan` will use before the
/// mutator starts. The mutator's limit on a mutant's run is taken from a run in a warm
/// build, and a build from nothing would count against it (#2168).
fn warming<'a>(
    check: &'a mut Command,
    os: &str,
    workers: &str,
    run_plan: &RunPlan,
) -> &'a mut Command {
    // The mutator takes one file at a time, with a worker for each mutant up to the cap.
    let most = run_plan.targets.iter().map(|planned| planned.mutants).max();
    let used = most.unwrap_or(0).min(workers.parse().unwrap_or(usize::MAX));
    if os != "windows" || used == 0 {
        return check.env_remove("CLIMON2_MUTATION_WARM");
    }
    let paths = || run_plan.targets.iter().map(|planned| &*planned.target.path);
    let sources: Vec<_> = paths().map(crate::mutant_runs::slashed).collect();
    let asked = serde_json::json!({ "workers": used, "sources": sources });
    chosen_runs(check, paths()).env("CLIMON2_MUTATION_WARM", asked.to_string())
}

pub fn probe(root: &Path) -> io::Result<()> {
    let scratch = probe_workspace(root)?;
    let observations = scratch.path().join("observations");
    let forbidden = scratch.path().join("shared-target-must-not-be-used");
    verify_tools(root)?;
    let mut command = mutation_command(root)?;
    command
        .current_dir(scratch.path())
        .env("CLIMON2_MUTATION_OBSERVATIONS", &observations)
        .env("CARGO_TARGET_DIR", &forbidden)
        .env("CARGO_BUILD_TARGET_DIR", &forbidden)
        .args([
            "--no-coverage",
            "--mutate-all",
            "--max-workers",
            "2",
            "core/src/lib.rs",
        ]);
    run(&mut command)?;
    if forbidden.try_exists()? {
        return Err(io::Error::other("inherited target directory was used"));
    }
    audit_observations(&observations)
}

fn probe_workspace(root: &Path) -> io::Result<tempfile::TempDir> {
    let scratch = fixture_workspace(
        root,
        "mutation-isolation",
        &[
            "Cargo.toml",
            "Cargo.lock",
            "core/Cargo.toml",
            "core/src/lib.rs",
            "cli/Cargo.toml",
            "cli/src/main.rs",
            "cli/tests/binary.rs",
        ],
    )?;
    fs::create_dir(scratch.path().join("observations"))?;
    Ok(scratch)
}

/// A scratch copy of `files` of the fixture workspace `fixture`, with the mutation test
/// runner, under `target/` (out of `tests/`, where the mutator would skip every source).
fn fixture_workspace(root: &Path, fixture: &str, files: &[&str]) -> io::Result<tempfile::TempDir> {
    fs::create_dir_all(root.join("target"))?;
    let scratch = tempfile::Builder::new()
        .prefix(&format!("{fixture}-"))
        .tempdir_in(root.join("target"))?;
    for relative in files {
        let destination = scratch.path().join(relative);
        fs::create_dir_all(destination.parent().expect("fixture parent"))?;
        fs::copy(
            root.join("xtask/tests/fixtures")
                .join(fixture)
                .join(relative),
            destination,
        )?;
    }
    fs::create_dir(scratch.path().join("tools"))?;
    fs::copy(
        root.join("tools/test-mutation.py"),
        scratch.path().join("tools/test-mutation.py"),
    )?;
    Ok(scratch)
}

/// `cargo xtask mutation-probe`: the sentinel, then real-binary worker isolation.
pub fn mutation_probe(root: &Path) -> io::Result<()> {
    sentinel(root)?;
    probe(root)
}

/// The sentinel's site log: its checked mutant killed and its unchecked one surviving.
const SENTINEL_OUTCOMES: [&str; 2] = [
    "KILLED    src/lib.rs:6 + -> -",
    "SURVIVED  src/lib.rs:10 + -> -",
];

/// Fails unless the mutator, through the gate's own test command, kills the one mutant the
/// sentinel fixture's test checks and lets the unchecked one survive. A mutant that cannot
/// start counts as killed, so a gate whose tests never ran would otherwise pass.
pub fn sentinel(root: &Path) -> io::Result<()> {
    verify_tools(root)?;
    let scratch = fixture_workspace(
        root,
        "mutation-sentinel",
        &[
            "Cargo.toml",
            "Cargo.lock",
            "src/lib.rs",
            "tests/sentinel.rs",
        ],
    )?;
    let mut command = mutation_command(root)?;
    let output = command
        .current_dir(scratch.path())
        .args([
            "--no-coverage",
            "--mutate-all",
            "--max-workers",
            "2",
            "src/lib.rs",
        ])
        .output()?;
    sentinel_verdict(
        output.status.code(),
        &String::from_utf8_lossy(&output.stdout),
    )
    .map_err(|error| {
        io::Error::other(format!(
            "{error}\n{command:?}\n{}",
            String::from_utf8_lossy(&output.stderr)
        ))
    })?;
    eprintln!(
        "Verified the sentinel: its checked mutant was killed and its unchecked one survived."
    );
    Ok(())
}

/// The mutator reports a survivor with status 3; the site log must name exactly the
/// sentinel's two outcomes.
fn sentinel_verdict(status: Option<i32>, log: &str) -> io::Result<()> {
    let outcomes: Vec<_> = log
        .lines()
        .filter(|line| line.contains("src/lib.rs:"))
        .collect();
    if status == Some(3) && outcomes == SENTINEL_OUTCOMES {
        return Ok(());
    }
    Err(io::Error::other(format!(
        "the sentinel must end with status 3 and {SENTINEL_OUTCOMES:?}; got status {status:?} and {outcomes:?}"
    )))
}

fn audit_observations(observations: &Path) -> io::Result<()> {
    let mut variants = BTreeSet::new();
    for entry in fs::read_dir(observations)? {
        let text = fs::read_to_string(entry?.path())?;
        variants.insert(verify_observation(&text)?);
    }
    if variants.len() != 7 {
        return Err(io::Error::other(format!(
            "expected baseline and six observed variants, got {variants:?}"
        )));
    }
    eprintln!("Verified baseline and all six real-binary variants with isolated worker targets.");
    Ok(())
}

pub(crate) fn coverage_command(root: &Path, build: &Path) -> Command {
    let mut command = Command::new(env!("CARGO"));
    command
        .current_dir(root)
        .env_remove("CARGO_TARGET_DIR")
        .env_remove("CARGO_BUILD_TARGET_DIR")
        .env_remove("CARGO_BUILD_BUILD_DIR")
        .env("CARGO_LLVM_COV_TARGET_DIR", build)
        .env("CARGO_LLVM_COV_BUILD_DIR", build)
        .arg("llvm-cov");
    command
}

/// Fails unless a process killed mid-run (`TerminateProcess` on Windows, SIGKILL elsewhere)
/// keeps its coverage counters: the mutation-isolation fixture's instrumented CLI counts its
/// probe once and is killed, and that count must reach the report. Tests often end the
/// daemon that way.
pub fn killed_coverage_probe(root: &Path) -> io::Result<()> {
    let scratch = probe_workspace(root)?;
    let workspace = scratch.path();
    let build = workspace.join("target/instrumented");
    let coverage = Coverage::prepare(workspace, &build)?;
    run(coverage
        .cargo()
        .args(["build", "--locked", "--package", "isolation-cli"]))?;
    let binary = build
        .join("debug")
        .join(format!("isolation-cli{}", env::consts::EXE_SUFFIX));
    prove_killed_profile(&binary, coverage.profile())?;
    let report = workspace.join("target/coverage/rust/lcov.info");
    fs::create_dir_all(report.parent().expect("report directory"))?;
    coverage.report(&report)?;
    let count = staged_count(&report)?;
    if count != 1 {
        return Err(io::Error::other(format!(
            "a killed instrumented process must keep its one coverage hit, got {count}"
        )));
    }
    eprintln!("Verified that a killed process keeps its coverage counters.");
    Ok(())
}

fn staged_count(report: &Path) -> io::Result<u64> {
    let text = fs::read_to_string(report)?;
    let rows: Vec<_> = text
        .lines()
        .filter(|line| line.starts_with("FNDA:") && line.contains("staged_probe"))
        .collect();
    if rows.is_empty() {
        return Err(io::Error::other(
            "staged probe function missing from coverage",
        ));
    }
    rows.into_iter()
        .map(|row| {
            row.trim_start_matches("FNDA:")
                .split(',')
                .next()
                .unwrap()
                .parse::<u64>()
                .map_err(io::Error::other)
        })
        .sum()
}

/// #31/#33: installer-built binaries contribute coverage and the pinned gates reject defects.
#[cfg(unix)]
pub fn tooling_probe(root: &Path) -> io::Result<()> {
    verify_llvm_cov()?;
    verify_tools(root)?;
    let scratch = probe_workspace(root)?;
    let workspace = scratch.path();
    let build = workspace.join("target/instrumented");
    let observations = workspace.join("observations");
    let coverage = Coverage::prepare(workspace, &build)?;
    run(coverage
        .cargo()
        .env("CLIMON2_MUTATION_OBSERVATIONS", &observations)
        .args(["test", "--workspace", "--locked", "--no-fail-fast"]))?;
    let report = workspace.join("target/coverage/rust/lcov.info");
    fs::create_dir_all(report.parent().unwrap())?;
    let export = || coverage.report(&report);
    export()?;
    if staged_count(&report)? != 0 {
        return Err(io::Error::other(
            "staged-only function unexpectedly covered before staged execution",
        ));
    }
    let staged = install_instrumented_probe(workspace, &build)?;
    let profile = coverage.profile();
    let result = output(
        Command::new(staged.join(env!("CARGO_PKG_VERSION")).join("climon2-cli"))
            .arg("--staged-probe")
            .env("LLVM_PROFILE_FILE", profile),
    )?;
    if result.stdout != b"42\n" {
        return Err(io::Error::other(
            "staged binary returned the wrong observation",
        ));
    }
    let exec = output(
        Command::new(staged.join(env!("CARGO_PKG_VERSION")).join("climon2-cli"))
            .arg("--staged-exec")
            .env("LLVM_PROFILE_FILE", profile),
    )?;
    if exec.stdout != b"42\n" {
        return Err(io::Error::other(
            "exec-replaced staged binary returned the wrong observation",
        ));
    }
    prove_killed_profile(
        &staged.join(env!("CARGO_PKG_VERSION")).join("climon2-cli"),
        profile,
    )?;
    export()?;
    let count = staged_count(&report)?;
    if count != 3 {
        return Err(io::Error::other(format!(
            "normal, exec-replaced and killed staged runs must contribute three coverage hits, got {count}"
        )));
    }
    prove_crapper(root, workspace)?;
    prove_covered_mutations(root, workspace, &observations)?;
    eprintln!(
        "Verified installer-built coverage, ? complexity, threshold {CRAP_THRESHOLD} rejection, and changed/full covered mutations."
    );
    Ok(())
}

/// Runs the instrumented probe `binary` until it has counted its probe, then kills it
/// (SIGKILL; `TerminateProcess` on Windows), so its counters reach `profile` only if they
/// were written as they changed.
fn prove_killed_profile(binary: &Path, profile: &str) -> io::Result<()> {
    use std::{
        io::{BufRead, BufReader},
        process::Stdio,
    };
    let mut child = Command::new(binary)
        .arg("--staged-kill")
        .env("LLVM_PROFILE_FILE", profile)
        .stdout(Stdio::piped())
        .spawn()?;
    let mut line = String::new();
    let observation =
        BufReader::new(child.stdout.take().expect("piped output")).read_line(&mut line);
    child.kill()?;
    child.wait()?;
    observation?;
    if line != "42\n" {
        return Err(io::Error::other(
            "killed staged binary returned the wrong observation",
        ));
    }
    Ok(())
}

#[cfg(unix)]
fn install_instrumented_probe(workspace: &Path, build: &Path) -> io::Result<PathBuf> {
    let payload = workspace.join("payload");
    fs::create_dir(&payload)?;
    fs::copy(build.join("debug/isolation-cli"), payload.join("c2"))?;
    for name in climon2_install::version_files() {
        let path = climon2_install::cargo_output(&payload, &name);
        fs::create_dir_all(path.parent().expect("payload file directory"))?;
        fs::copy(build.join("debug/isolation-cli"), path)?;
    }
    let payload = climon2_install::Payload::from_siblings(&payload, env!("CARGO_PKG_VERSION"))?;
    let destination = workspace.join("installed");
    climon2_install::install(&payload, &destination)?;
    Ok(destination)
}

#[cfg(unix)]
fn prove_crapper(root: &Path, workspace: &Path) -> io::Result<()> {
    run(tool(root, "crapper").current_dir(workspace).args([
        "--use-existing-coverage",
        "--threshold",
        CRAP_THRESHOLD,
        "core/src/lib.rs",
    ]))?;
    let metrics = fs::read_to_string(workspace.join(".metrics/crap.edn"))?;
    let question = metrics
        .lines()
        .find(|line| line.contains(":name \"question_probe\""))
        .ok_or_else(|| io::Error::other("question probe absent from CRAP metrics"))?;
    if !question.contains(":complexity 2, :coverage 100.0, :crap 2.0") {
        return Err(io::Error::other(format!(
            "? must count as a covered branch: {question}"
        )));
    }
    for (fixture, name, score) in [
        (
            "over-limit.rs",
            "over_limit",
            ":complexity 3, :coverage 0.0, :crap 12.0",
        ),
        (
            "between-limits.rs",
            "between_limits",
            ":complexity 2, :coverage 0.0, :crap 6.0",
        ),
    ] {
        prove_rejection(root, workspace, fixture, name, score)?;
    }
    Ok(())
}

#[cfg(unix)]
fn prove_rejection(
    root: &Path,
    workspace: &Path,
    fixture: &str,
    name: &str,
    score: &str,
) -> io::Result<()> {
    let excessive = workspace.join(fixture);
    fs::copy(root.join("xtask/tests/fixtures").join(fixture), &excessive)?;
    let rejected = tool(root, "crapper")
        .current_dir(workspace)
        .args(["--use-existing-coverage", "--threshold", CRAP_THRESHOLD])
        .arg(&excessive)
        .output()?;
    if rejected.status.code() != Some(2) {
        return Err(io::Error::other(format!(
            "threshold {CRAP_THRESHOLD} accepted {name} ({score}): {rejected:?}"
        )));
    }
    let metrics = fs::read_to_string(workspace.join(".metrics/crap.edn"))?;
    if !metrics
        .lines()
        .any(|line| line.contains(&format!(":name \"{name}\"")) && line.contains(score))
    {
        return Err(io::Error::other(format!(
            "threshold failure did not score {name} as {score}: {metrics}"
        )));
    }
    fs::remove_file(excessive)
}

#[cfg(unix)]
fn prove_covered_mutations(root: &Path, workspace: &Path, observations: &Path) -> io::Result<()> {
    run(Command::new("git")
        .current_dir(workspace)
        .args(["init", "--quiet"]))?;
    run(Command::new("git").current_dir(workspace).args([
        "add",
        "Cargo.toml",
        "Cargo.lock",
        "core",
        "cli",
    ]))?;
    run(Command::new("git").current_dir(workspace).args([
        "-c",
        "user.name=Quality fixture",
        "-c",
        "user.email=fixture@example.invalid",
        "-c",
        "commit.gpgsign=false",
        "commit",
        "--quiet",
        "--no-verify",
        "-m",
        "quality baseline",
    ]))?;
    let source = workspace.join("core/src/lib.rs");
    let mut text = fs::read_to_string(&source)?;
    text.push('\n');
    fs::write(source, text)?;
    for mode in ["--changed", "--mutate-all"] {
        run(mutation_command(root)?
            .current_dir(workspace)
            .env("CLIMON2_MUTATION_OBSERVATIONS", observations)
            .args([
                "--use-existing-coverage",
                mode,
                "--max-workers",
                "2",
                "core/src/lib.rs",
            ]))?;
        audit_observations(observations)?;
        for entry in fs::read_dir(observations)? {
            fs::remove_file(entry?.path())?;
        }
    }
    Ok(())
}
fn verify_observation(text: &str) -> io::Result<&'static str> {
    let parts: Vec<_> = text.split("\n---\n").collect();
    if parts.len() != 3 {
        return Err(io::Error::other("malformed mutation observation"));
    }
    let source = parts[0];
    let (variant, expected, code) = if source.contains("value >= 0") {
        (
            ">=",
            "[true, true, true, false] [None, Some(1), Some(2)]\n",
            "125",
        )
    } else if source.contains("value > 1") {
        (
            "zero-to-one",
            "[false, false, true, false] [None, Some(1), Some(2)]\n",
            "125",
        )
    } else if source.contains(" || ") {
        (
            "or",
            "[true, true, true, true] [None, Some(1), Some(2)]\n",
            "125",
        )
    } else if source.contains("value <= 10") {
        (
            "<=",
            "[false, true, true, true] [None, Some(1), Some(2)]\n",
            "125",
        )
    } else if source.contains("value? - 1") {
        ("subtract", "", "101")
    } else if source.contains("value? + 0") {
        (
            "one-to-zero",
            "[false, true, true, false] [None, Some(0), Some(1)]\n",
            "125",
        )
    } else if source.contains("value > 0 && value < 10") && source.contains("value? + 1") {
        (
            "baseline",
            "[false, true, true, false] [None, Some(1), Some(2)]\n",
            "125",
        )
    } else {
        return Err(io::Error::other("unknown probe source variant"));
    };
    if parts[1] != expected || parts[2] != code {
        return Err(io::Error::other(format!(
            "worker executed the wrong binary for {variant}: output={:?}, exit={}",
            parts[1], parts[2]
        )));
    }
    Ok(variant)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn linux_gates_the_page_with_all_shared_source() {
        for scope in [Scope::Ticket, Scope::Full, Scope::Host] {
            assert!(gates_the_page("linux", scope), "{scope:?}");
            assert!(!gates_the_page("macos", scope), "{scope:?}");
        }
        assert!(!gates_the_page("linux", Scope::Native));
    }

    /// #1662, #1663: macOS and Windows run only the native-only gate; Linux runs any.
    #[test]
    fn macos_and_windows_gate_only_their_own_platform_files() {
        for scope in [Scope::Ticket, Scope::Full, Scope::Host, Scope::Native] {
            assert!(gates_on("linux", scope).is_ok(), "{scope:?}");
            for os in ["macos", "windows"] {
                let gated = gates_on(os, scope);
                assert_eq!(gated.is_ok(), scope == Scope::Native, "{os} {scope:?}");
                if let Err(error) = gated {
                    assert!(error.to_string().starts_with(os), "{error}");
                }
            }
        }
    }

    /// #1613 points 1, 4 and 15: macOS's and Windows's gate suite is their Platform
    /// jobs' packages.
    #[test]
    fn the_platform_suite_is_the_platform_package_the_launcher_and_the_installer() {
        assert_eq!(
            PLATFORM_SUITE,
            [
                &["-p", "climon2-launcher"][..],
                &["-p", "climon2-install"],
                &["-p", "climon2-platform"],
            ]
        );
        assert_eq!(suite("macos"), PLATFORM_SUITE);
        assert_eq!(suite("windows"), PLATFORM_SUITE);
        assert_eq!(suite("linux"), [&["--workspace"][..]]);
    }

    /// Each run of the macOS and Windows suite comes after the builds its tests need: the
    /// coverage run and the mutator's baseline run the suite in its order, and a run of
    /// the installer before the launcher's build fails its test of the installed `c2`.
    #[test]
    fn each_platform_suite_run_comes_after_the_builds_its_tests_need() {
        let named = |selection: &[&str]| -> Vec<String> {
            selection
                .windows(2)
                .filter(|pair| pair[0] == "-p")
                .map(|pair| pair[1].to_owned())
                .collect()
        };
        let mut built: Vec<String> = Vec::new();
        for selection in PLATFORM_SUITE {
            for package in named(selection) {
                for need in crate::mutant_runs::needed_builds(&package) {
                    for needed in named(need) {
                        assert!(
                            built.contains(&needed),
                            "{package}'s tests need {needed} built before them"
                        );
                    }
                }
            }
            built.extend(named(selection));
        }
        assert!(!crate::mutant_runs::needed_builds("climon2-install").is_empty());
    }

    /// The mutator's site log and summary for the sentinel, as it prints them.
    fn sentinel_log(checked: &str, unchecked: &str) -> String {
        format!(
            "{checked:<9} src/lib.rs:6 + -> -\n{unchecked:<9} src/lib.rs:10 + -> -\n\
             Function  Namespace          Killed  Survived\n"
        )
    }

    #[test]
    fn the_sentinel_passes_only_with_its_checked_mutant_killed_and_its_unchecked_one_alive() {
        sentinel_verdict(Some(3), &sentinel_log("KILLED", "SURVIVED")).unwrap();
        // Every mutant failing to start scores as killed, and the run as a pass.
        let error = sentinel_verdict(Some(0), &sentinel_log("KILLED", "KILLED")).unwrap_err();
        assert!(error.to_string().contains("got status Some(0)"), "{error}");
        sentinel_verdict(Some(3), &sentinel_log("SURVIVED", "SURVIVED")).unwrap_err();
        sentinel_verdict(Some(3), "SURVIVED  src/lib.rs:10 + -> -\n").unwrap_err();
        sentinel_verdict(Some(2), "").unwrap_err();
    }

    #[test]
    fn the_test_command_names_the_python_path_itself() {
        assert_eq!(
            test_command(Path::new("/work/.metrics/tools/venv/bin/python")).unwrap(),
            r#""/work/.metrics/tools/venv/bin/python" tools/test-mutation.py"#
        );
        assert_eq!(
            test_command(Path::new(
                r"D:\a\climon2\.metrics\tools\venv\Scripts\python.exe"
            ))
            .unwrap(),
            r#""D:\a\climon2\.metrics\tools\venv\Scripts\python.exe" tools/test-mutation.py"#
        );
        for path in [
            "/a$HOME/python",
            "/a\"b/python",
            r"C:\%TEMP%\python.exe",
            "/a`x`/python",
        ] {
            test_command(Path::new(path)).unwrap_err();
        }
    }

    #[cfg(unix)]
    #[test]
    #[ignore = "owned subprocess fixture"]
    fn owned_load_gate_fixture() {
        let root = env::var_os("CLIMON2_LOAD_GATE_FIXTURE").unwrap();
        let scope = match env::var("LOAD_GATE_SCOPE").unwrap().as_str() {
            "ticket" => Scope::Ticket,
            "full" => Scope::Full,
            "host" => Scope::Host,
            "native" => Scope::Native,
            "worklist" => {
                return uncovered_platform_worklist(Path::new(&root)).unwrap();
            }
            other => panic!("unknown load-gate scope {other}"),
        };
        let os = env::var("LOAD_GATE_OS").unwrap();
        check_as(&os, Path::new(&root), Selection::Changed, scope).unwrap();
    }

    /// Only an external `cp` ever opens the script for writing. A write
    /// descriptor held here could be inherited by a concurrent test's fork
    /// until its exec, and executing the script would then fail with ETXTBSY.
    #[cfg(unix)]
    fn executable(path: &Path, text: &str) {
        use std::os::unix::fs::PermissionsExt;
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let staged = path.with_extension("staged");
        fs::write(&staged, text).unwrap();
        let copied = Command::new("cp").arg(&staged).arg(path).status().unwrap();
        assert!(copied.success(), "cp {}: {copied}", path.display());
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    }

    /// A `quality::check` run whose git, coverage and Python quality tools are controlled.
    #[cfg(unix)]
    #[derive(Default)]
    struct Gate {
        scope: &'static str,
        load_fails: bool,
        /// The mutant's copy of the warm build fails, which the mutator reports as a kill.
        copy_fails: bool,
        changed: bool,
        /// A three-line shipped source the diff adds, mutated whole beside the changed one.
        added: bool,
        /// The added source's path, `crates/climon2-core/src/added.rs` unless given.
        added_path: Option<String>,
        /// The changed source's base text; by default its one function returns another value.
        base: Option<&'static str>,
    }

    #[cfg(unix)]
    struct GateRun {
        success: bool,
        output: String,
        /// Each quality tool started, in order, with its arguments.
        events: Vec<String>,
        /// Each test-building tool started, with the build environment it was given.
        environments: Vec<String>,
        /// Whether the mutator's saved results are still there.
        history: bool,
    }

    #[cfg(unix)]
    impl GateRun {
        fn started(&self, tool: &str) -> Option<usize> {
            self.events
                .iter()
                .position(|event| event.split(' ').next() == Some(tool))
        }

        /// The value a quality tool was given for `option`.
        fn option(&self, tool: &str, option: &str) -> &str {
            let event = &self.events[self.started(tool).unwrap()];
            let mut arguments = event.split(' ');
            arguments.find(|argument| *argument == option).unwrap();
            arguments.next().unwrap()
        }
    }

    /// The gate as Linux runs it, the one system that gates every scope, wherever the
    /// test itself runs.
    #[cfg(unix)]
    fn run_gate(gate: Gate) -> GateRun {
        run_gate_as("linux", gate)
    }

    #[cfg(unix)]
    fn run_gate_as(os: &str, gate: Gate) -> GateRun {
        use std::process::{Child, Stdio};
        /// The gate fixture's process. Dropped before it has ended, as when the test gives
        /// up on it, it shows what the gate printed and kills it.
        struct Running<'a> {
            child: Child,
            output: &'a Path,
        }
        impl Drop for Running<'_> {
            fn drop(&mut self) {
                if let Ok(None) = self.child.try_wait() {
                    let printed = fs::read_to_string(self.output).unwrap_or_default();
                    eprintln!("the gate fixture had not ended: {printed}");
                    let _ = self.child.kill();
                    let _ = self.child.wait();
                }
            }
        }
        let scratch = tempfile::tempdir().unwrap();
        let root = scratch.path();
        let source = if gate.scope == "native" {
            format!("crates/climon2-platform/src/process.{}.rs", env::consts::OS)
        } else {
            "crates/climon2-core/src/lib.rs".to_owned()
        };
        fs::create_dir_all(root.join(&source).parent().unwrap()).unwrap();
        fs::write(root.join(&source), "pub fn changed() -> u8 { 1 }\n").unwrap();
        let added = if gate.added {
            let added = gate
                .added_path
                .unwrap_or_else(|| "crates/climon2-core/src/added.rs".to_owned());
            fs::create_dir_all(root.join(&added).parent().unwrap()).unwrap();
            fs::write(root.join(&added), "pub fn added() -> u8 {\n    1\n}\n").unwrap();
            added
        } else {
            String::new()
        };
        fs::write(
            root.join("Cargo.toml"),
            format!(
                "[package]\nname = \"gate-fixture\"\nversion = \"0.0.0\"\nedition = \"2024\"\n\
             [lib]\npath = \"{source}\"\n[workspace]\n"
            ),
        )
        .unwrap();
        fs::write(
            root.join("Cargo.lock"),
            "version = 4\n[[package]]\nname = \"gate-fixture\"\nversion = \"0.0.0\"\n",
        )
        .unwrap();
        executable(
            &root.join("bin/git"),
            &format!(
                "#!/bin/sh\ncase \"$*\" in\n\
             *crapper*rev-parse*) echo {CRAPPER}; echo verify >> \"$CLIMON2_LOAD_GATE_FIXTURE/events\" ;;\n\
             *mutator*rev-parse*) echo {MUTATOR} ;;\n\
             *'rev-parse --verify'*) echo fixture ;;\n\
             *merge-base*) echo fixture ;;\n\
             *'ls-files --cached'*) printf '%s\\0' \"$LOAD_GATE_SOURCE\" $LOAD_GATE_ADDED ;;\n\
             *'diff --name-status'*) if [ \"$LOAD_GATE_CHANGED\" = yes ]; then printf 'M\\0%s\\0' \"$LOAD_GATE_SOURCE\"; fi; \
             if [ -n \"$LOAD_GATE_ADDED\" ]; then printf 'A\\0%s\\0' \"$LOAD_GATE_ADDED\"; fi ;;\n\
             *'cat-file'*) printf '%s\\n' \"$LOAD_GATE_BASE\" ;;\n\
             esac\n"
            ),
        );
        executable(
            &root.join("bin/cargo-llvm-cov"),
            r#"#!/bin/sh
case "$2" in
    --version) echo 'cargo-llvm-cov 0.9.1' ;;
    show-env) echo "LLVM_PROFILE_FILE='$CLIMON2_LOAD_GATE_FIXTURE/target/profile.profraw'" ;;
    report)
        for last do :; done
        printf 'SF:%s\nDA:1,1\nend_of_record\n' "$LOAD_GATE_SOURCE" > "$last"
        if [ -n "$LOAD_GATE_ADDED" ]; then
            printf 'SF:%s\nDA:1,1\nDA:3,0\nend_of_record\n' "$LOAD_GATE_ADDED" >> "$last"
        fi
        ;;
esac
"#,
        );
        executable(
            &root.join(".metrics/tools/venv/bin/python"),
            r#"#!/bin/sh
events="$CLIMON2_LOAD_GATE_FIXTURE/events"
# The build environment each tool starts its Cargo runs in.
build_environment() {
    printf '%s debug=%s jobs=%s threads=%s evidence=%s target=%s\n' "$1" \
        "${CARGO_PROFILE_DEV_DEBUG-unset}" "${CARGO_BUILD_JOBS-unset}" \
        "${RUST_TEST_THREADS-unset}" "${CLIMON2_TEST_EVIDENCE-unset}" \
        "${CARGO_TARGET_DIR-unset}" >> "$CLIMON2_LOAD_GATE_FIXTURE/environments"
}
case "$*" in
    *check-mutation-load.py*)
        build_environment load
        shift
        printf 'load %s\n' "$*" >> "$events"
        if [ "$LOAD_GATE_FAIL" = yes ]; then
            echo 'test flaky_fixture ... FAILED' >&2
            exit 1
        fi
        ;;
    *check-mutation-workspace.py*) echo baseline >> "$events" ;;
    *'-m crapper'*)
        shift 2
        printf 'crapper %s\n' "$*" >> "$events"
        ;;
    *'-m mutator --scan'*)
        for path do
            case "$path" in
                *.rs)
                    printf 'scan %s\n' "$path" >> "$events"
                    printf 'Scan: 2 mutation sites in %s\n' "$path"
                    for site in 1 3; do
                        # With coverage, a site on a line the report shows no hit on is uncovered.
                        mark=
                        case "$*" in
                            *--use-existing-coverage*)
                                grep -q "^DA:$site,[1-9]" target/coverage/rust/lcov.info || mark=' uncovered' ;;
                        esac
                        printf '  %s:%s + -> -%s  [defn/f]\n' "$path" "$site" "$mark"
                    done
                    ;;
            esac
        done
        ;;
    *'-m mutator'*)
        build_environment mutation
        if [ -e .metrics/mutate ]; then echo stale-history >> "$events"; fi
        printf 'mutation-stage-timeouts %s\n' "$CLIMON2_MUTATION_STAGE_TIMEOUTS" >> "$events"
        shift 2
        printf 'mutation %s\n' "$*" >> "$events"
        mkdir -p .metrics/mutate
        echo "KILLED    $LOAD_GATE_SOURCE:1 1 -> 0"
        if [ "$LOAD_GATE_COPY_FAILS" = yes ]; then
            end='failed cp: no room'
        else
            end='killed test --lib exit 137'
        fi
        printf '%s:1\nmemory its tests held 9 MiB\n%s\n' "$LOAD_GATE_SOURCE" "$end" > "$CLIMON2_MUTATION_RECORD/one.run"
        ;;
    *test-mutation.py*)
        build_environment stages
        shift 3
        printf 'stages %s\n' "$*" >> "$events"
        ;;
esac
"#,
        );
        // What tests left in the warm build, which a gate removes before it builds.
        fs::create_dir_all(root.join("target/mutation-tests/tmp")).unwrap();
        fs::write(root.join("target/mutation-tests/tmp/left"), "").unwrap();
        // An earlier run's outcomes, which the mutator would carry forward into this one.
        fs::create_dir_all(root.join(".metrics/mutate")).unwrap();
        fs::write(root.join(".metrics/mutate/history.edn"), "{}\n").unwrap();
        let output = root.join("output");
        let file = fs::File::create(&output).unwrap();
        let mut path = vec![root.join("bin")];
        path.extend(env::split_paths(&env::var_os("PATH").unwrap()));
        let child = Command::new(env::current_exe().unwrap())
            .args([
                "--ignored",
                "--exact",
                "quality::tests::owned_load_gate_fixture",
                "--nocapture",
            ])
            .env("CLIMON2_LOAD_GATE_FIXTURE", root)
            .env("LOAD_GATE_OS", os)
            .env("LOAD_GATE_SCOPE", gate.scope)
            .env("LOAD_GATE_SOURCE", &source)
            .env("LOAD_GATE_ADDED", &added)
            .env(
                "LOAD_GATE_BASE",
                gate.base.unwrap_or("pub fn changed() -> u8 { 0 }"),
            )
            .env("LOAD_GATE_CHANGED", if gate.changed { "yes" } else { "no" })
            .env("LOAD_GATE_FAIL", if gate.load_fails { "yes" } else { "no" })
            .env(
                "LOAD_GATE_COPY_FAILS",
                if gate.copy_fails { "yes" } else { "no" },
            )
            .env("PATH", env::join_paths(path).unwrap())
            .env_remove("CLIMON2_MUTATION_BASE")
            .env("CLIMON2_MUTATION_WORKER_JOBS", "3")
            .env("CLIMON2_TEST_EVIDENCE", root.join("evidence"))
            .env("CARGO_TARGET_DIR", root.join("shared-target"))
            .stdout(Stdio::from(file.try_clone().unwrap()))
            .stderr(Stdio::from(file))
            .spawn()
            .unwrap();
        let mut running = Running {
            child,
            output: &output,
        };
        let status = crate::give_up::wait_for("the gate fixture's end", || {
            running.child.try_wait().unwrap()
        });
        drop(running);
        let lines = |name| {
            fs::read_to_string(root.join(name))
                .unwrap_or_default()
                .lines()
                .map(str::to_owned)
                .collect()
        };
        GateRun {
            success: status.success(),
            output: fs::read_to_string(output).unwrap(),
            events: lines("events"),
            environments: lines("environments"),
            history: root.join(".metrics/mutate").exists(),
        }
    }

    #[cfg(unix)]
    #[test]
    fn complete_qualification_measures_load_with_mutations_workers_before_mutating() {
        let run = run_gate(Gate {
            scope: "full",
            load_fails: false,
            copy_fails: false,
            changed: true,
            added: false,
            added_path: None,
            base: None,
        });
        assert!(run.success, "{}", run.output);
        let load = run.started("load").unwrap();
        assert!(load < run.started("mutation").unwrap(), "{:?}", run.events);
        assert_eq!(
            run.option("load", "--workers"),
            run.option("mutation", "--max-workers")
        );
        assert_eq!(
            run.option("load", "--timeout-factor"),
            MUTATION_TIMEOUT_FACTOR
        );
    }

    /// The load rounds time each stage's whole `cargo test`, build included, so they hold
    /// only when the stages build what the measurement and the workers built. Built with
    /// debug info, unlike the workers, the warm build's proc-macros shared xtask's debug
    /// build of syn, so `--lib`, which leaves xtask out, rebuilt the whole graph in each
    /// load worker within its stage timeout.
    #[cfg(unix)]
    #[test]
    fn the_load_rounds_build_in_the_mutation_workers_environment() {
        let run = run_gate(Gate {
            scope: "ticket",
            changed: true,
            ..Gate::default()
        });
        assert!(run.success, "{}", run.output);
        let worker = "debug=0 jobs=3 threads=3 evidence=unset target=unset";
        assert_eq!(
            run.environments,
            [
                format!("stages {worker}"),
                format!("load {worker}"),
                format!("mutation {worker}"),
            ],
            "{:?}",
            run.events
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_failed_load_measurement_prevents_mutation() {
        let run = run_gate(Gate {
            scope: "full",
            load_fails: true,
            copy_fails: false,
            changed: true,
            added: false,
            added_path: None,
            base: None,
        });
        assert!(!run.success, "{}", run.output);
        assert!(run.output.contains("flaky_fixture"), "{}", run.output);
        assert_eq!(run.started("mutation"), None, "{:?}", run.events);
    }

    #[cfg(unix)]
    #[test]
    fn complete_qualification_measures_load_even_without_mutation_candidates() {
        let run = run_gate(Gate {
            scope: "full",
            load_fails: true,
            copy_fails: false,
            changed: false,
            added: false,
            added_path: None,
            base: None,
        });
        assert!(!run.success, "{}", run.output);
        assert!(run.output.contains("flaky_fixture"), "{}", run.output);
        let run = run_gate(Gate {
            scope: "full",
            load_fails: false,
            copy_fails: false,
            changed: false,
            added: false,
            added_path: None,
            base: None,
        });
        assert!(run.success, "{}", run.output);
        assert!(run.started("load").is_some(), "{:?}", run.events);
        assert_eq!(run.started("mutation"), None, "{:?}", run.events);
    }

    /// #135 owner decision: only `cargo xtask check` measures load; `mutate` stays incremental.
    #[cfg(unix)]
    #[test]
    fn mutate_does_not_measure_load() {
        for scope in ["host", "native"] {
            let run = run_gate(Gate {
                scope,
                load_fails: true,
                copy_fails: false,
                changed: true,
                added: false,
                added_path: None,
                base: None,
            });
            assert!(run.success, "{scope}: {}", run.output);
            assert_eq!(run.started("load"), None, "{scope}: {:?}", run.events);
            assert!(
                run.started("mutation").is_some(),
                "{scope}: {:?}",
                run.events
            );
        }
    }

    /// #1878: a gate says what it removed from the builds it keeps, before it builds.
    #[cfg(unix)]
    #[test]
    fn a_gate_trims_the_builds_it_keeps_before_it_builds() {
        for (os, scope) in [("linux", "host"), ("macos", "native")] {
            let run = run_gate_as(
                os,
                Gate {
                    scope,
                    changed: true,
                    ..Gate::default()
                },
            );
            assert!(run.success, "{os}: {}", run.output);
            let said = "Kept builds: removed target/mutation-tests/tmp: tests left it.";
            let trimmed = run.output.find(said);
            let coverage = run.output.find("CARGO_LLVM_COV_BUILD_DIR");
            assert!(trimmed.is_some(), "{os}: {}", run.output);
            assert!(trimmed < coverage, "{os}: {}", run.output);
        }
    }

    /// #1886: the mutator counts any failure of its test command as a kill. On every system
    /// the gate shows a kill only where a build or test made it; for any other failure it
    /// fails with the reason, shows no kill and leaves no result for a later run.
    #[cfg(unix)]
    #[test]
    fn a_kill_no_build_or_test_made_fails_the_gate() {
        for (os, scope) in [("linux", "host"), ("macos", "native")] {
            for copy_fails in [false, true] {
                let run = run_gate_as(
                    os,
                    Gate {
                        scope,
                        copy_fails,
                        changed: true,
                        ..Gate::default()
                    },
                );
                assert!(run.started("mutation").is_some(), "{os}: {:?}", run.events);
                assert_eq!(run.success, !copy_fails, "{os}: {}", run.output);
                assert_eq!(run.history, !copy_fails, "{os}: {}", run.output);
                assert_eq!(
                    run.output.contains("KILLED"),
                    !copy_fails,
                    "{os}: {}",
                    run.output
                );
                assert_eq!(
                    run.output.contains(":1: cp: no room"),
                    copy_fails,
                    "{os}: {}",
                    run.output
                );
                // #2037: which tests took memory without end shows either way.
                assert!(
                    run.output.contains(".rs:1: its tests held 9 MiB"),
                    "{os}: {}",
                    run.output
                );
            }
        }
    }

    /// 2026-11-13 owner decision: the full gate keeps five load rounds and whole-file mutation.
    #[cfg(unix)]
    #[test]
    fn the_full_gate_measures_five_rounds_and_mutates_whole_changed_files() {
        let run = run_gate(Gate {
            scope: "full",
            load_fails: false,
            copy_fails: false,
            changed: true,
            added: false,
            added_path: None,
            base: None,
        });
        assert!(run.success, "{}", run.output);
        assert_eq!(run.option("load", "--rounds"), "5");
        let mutation = &run.events[run.started("mutation").unwrap()];
        assert!(!mutation.contains("--lines"), "{mutation}");
        assert!(!mutation.contains("--file-lines"), "{mutation}");
        assert!(
            mutation.ends_with(" crates/climon2-core/src/lib.rs"),
            "{mutation}"
        );
    }

    /// 2026-11-13 owner decision: the ticket gate measures one round and mutates changed functions.
    #[cfg(unix)]
    #[test]
    fn the_ticket_gate_measures_one_round_and_mutates_only_changed_function_lines() {
        let run = run_gate(Gate {
            scope: "ticket",
            load_fails: false,
            copy_fails: false,
            changed: true,
            added: false,
            added_path: None,
            base: None,
        });
        assert!(run.success, "{}", run.output);
        assert_eq!(run.option("load", "--rounds"), "1");
        assert!(
            run.started("load") < run.started("mutation"),
            "{:?}",
            run.events
        );
        assert_eq!(
            run.option("mutation", "--file-lines"),
            "crates/climon2-core/src/lib.rs=1"
        );
        let run = run_gate(Gate {
            scope: "ticket",
            load_fails: false,
            copy_fails: false,
            changed: false,
            added: false,
            added_path: None,
            base: None,
        });
        assert!(run.success, "{}", run.output);
        assert_eq!(run.option("load", "--rounds"), "1");
        assert_eq!(run.started("mutation"), None, "{:?}", run.events);
    }

    /// Review 7 and 8: one mutator run (one workspace baseline) takes every target, each changed
    /// file with the lines holding its own selected sites and a new file whole; the quality tools
    /// are verified once.
    /// #445: `cargo xtask mutate` selects as the ticket gate does, mutates a new file whole,
    /// and prints each file's selection and mutants.
    #[cfg(unix)]
    #[test]
    fn the_ticket_and_host_gates_mutate_every_target_in_one_run_after_one_tool_check() {
        for scope in ["ticket", "host"] {
            let run = run_gate(Gate {
                scope,
                changed: true,
                added: true,
                added_path: None,
                ..Gate::default()
            });
            assert!(run.success, "{scope}: {}", run.output);
            let checks = run.events.iter().filter(|event| *event == "verify").count();
            assert_eq!(checks, 1, "{scope}: {:?}", run.events);
            let mutations: Vec<_> = run
                .events
                .iter()
                .filter(|event| event.starts_with("mutation "))
                .collect();
            assert_eq!(mutations.len(), 1, "{scope}: {:?}", run.events);
            assert_eq!(
                run.option("mutation", "--file-lines"),
                "crates/climon2-core/src/lib.rs=1",
                "{scope}"
            );
            let file_lines = mutations[0].matches("--file-lines").count();
            assert_eq!(file_lines, 1, "{scope}: {}", mutations[0]);
            assert!(
                !mutations[0].contains("--lines"),
                "{scope}: {}",
                mutations[0]
            );
            assert!(
                mutations[0]
                    .ends_with(" crates/climon2-core/src/added.rs crates/climon2-core/src/lib.rs"),
                "{scope}: {}",
                mutations[0]
            );
            assert!(
                run.output.contains(
                    "crates/climon2-core/src/added.rs: whole file, 3 lines, 2 mutants\n\
                     crates/climon2-core/src/lib.rs: 1 changed items, 1 of 1 lines, \
                     1 mutants\n  changed  lines 1\n"
                ),
                "{scope}: {}",
                run.output
            );
        }
    }

    /// #1613 points 10 and 13: a mutant of a platform file on a line no test reaches fails
    /// the gate, as a survivor does; the same mutant in a neutral file is skipped, as before.
    #[cfg(unix)]
    #[test]
    fn an_unreached_mutant_fails_the_gate_in_a_platform_file_and_not_in_a_neutral_one() {
        let platform = format!("crates/climon2-platform/src/fixture.{}.rs", env::consts::OS);
        for (added, fails) in [
            (platform.clone(), true),
            ("crates/climon2-core/src/added.rs".to_owned(), false),
        ] {
            let run = run_gate(Gate {
                scope: "ticket",
                changed: true,
                added: true,
                added_path: Some(added.clone()),
                ..Gate::default()
            });
            assert_eq!(!run.success, fails, "{added}: {}", run.output);
            let named = run.output.contains(&format!("UNCOVERED {added}:3 + -> -"));
            assert_eq!(named, fails, "{added}: {}", run.output);
            assert!(
                !run.output.contains(&format!("{added}:1 ")),
                "{}",
                run.output
            );
            // The mutation still runs, so its survivors are reported with the uncovered mutants.
            assert!(
                run.started("mutation").is_some(),
                "{added}: {:?}",
                run.events
            );
        }
    }

    /// #1613 point 16: the worklist names a platform file's unreached mutant, from coverage of
    /// the climon2-platform package alone, and still exits 0; it lists no neutral file.
    #[cfg(unix)]
    #[test]
    fn the_worklist_lists_an_unreached_platform_mutant_and_succeeds() {
        let platform = format!("crates/climon2-platform/src/fixture.{}.rs", env::consts::OS);
        let run = run_gate(Gate {
            scope: "worklist",
            added: true,
            added_path: Some(platform.clone()),
            ..Gate::default()
        });
        assert!(run.success, "{}", run.output);
        assert!(
            run.output
                .contains(&format!("UNCOVERED {platform}:3 + -> -\n")),
            "{}",
            run.output
        );
        assert!(
            !run.output.contains("UNCOVERED crates/climon2-core"),
            "{}",
            run.output
        );
        assert!(
            run.output
                .contains("\"-p\" \"climon2-platform\" \"--locked\""),
            "{}",
            run.output
        );
        assert!(
            run.output
                .contains("1 uncovered mutants in 1 platform files"),
            "{}",
            run.output
        );
        assert_eq!(run.started("mutation"), None, "{:?}", run.events);
    }

    /// #1662, #1866: macOS's gate refuses shared source before it starts any tool, and gates
    /// its own platform files with its Platform job's packages, whose timeouts the mutator's
    /// own run measures.
    #[cfg(unix)]
    #[test]
    fn the_macos_gate_refuses_shared_source_and_runs_its_platform_suite() {
        let gate = |scope| Gate {
            scope,
            changed: true,
            ..Gate::default()
        };
        for scope in ["ticket", "full", "host"] {
            let run = run_gate_as("macos", gate(scope));
            assert!(!run.success, "{scope}: {}", run.output);
            assert!(
                run.output.contains("macos gates only its own platform"),
                "{scope}: {}",
                run.output
            );
            assert!(run.events.is_empty(), "{scope}: {:?}", run.events);
        }
        let run = run_gate_as("macos", gate("native"));
        assert!(run.success, "{}", run.output);
        for package in ["climon2-launcher", "climon2-install", "climon2-platform"] {
            let tests = format!("\"-p\" \"{package}\" \"--locked\"");
            assert!(run.output.contains(&tests), "{package}: {}", run.output);
        }
        let whole_workspace = "\"--workspace\" \"--locked\"";
        assert!(!run.output.contains(whole_workspace), "{}", run.output);
        assert_eq!(run.started("stages"), None, "{:?}", run.events);
        assert!(run.started("mutation").is_some(), "{:?}", run.events);
    }

    /// #449 review: the native gate qualifies a changed native file whose changes select no
    /// mutant: CRAP still scores it, and nothing is mutated.
    #[cfg(unix)]
    #[test]
    fn the_native_gate_scores_a_changed_file_that_selects_no_mutant() {
        let run = run_gate(Gate {
            scope: "native",
            changed: true,
            base: Some("// Only a comment differs.\npub fn changed() -> u8 { 1 }"),
            ..Gate::default()
        });
        assert!(run.success, "{}", run.output);
        let crapper = &run.events[run.started("crapper").unwrap()];
        assert!(crapper.ends_with(".rs"), "{crapper}");
        assert_eq!(run.started("mutation"), None, "{:?}", run.events);
        // #451: it says the changed source selects nothing, not that none changed.
        let said = "The changed native Rust source selects nothing to mutate.\n";
        assert!(run.output.contains(said), "{}", run.output);
        assert!(!run.output.contains("No changed shipped"), "{}", run.output);
        let run = run_gate(Gate {
            scope: "native",
            ..Gate::default()
        });
        assert!(run.success, "{}", run.output);
        assert_eq!(run.started("crapper"), None, "{:?}", run.events);
    }

    /// #445 owner decision: the own-hardware gates mutate only the changed functions' lines.
    #[cfg(unix)]
    #[test]
    fn the_host_and_native_gates_mutate_only_changed_function_lines() {
        for scope in ["host", "native"] {
            let run = run_gate(Gate {
                scope,
                changed: true,
                ..Gate::default()
            });
            assert!(run.success, "{scope}: {}", run.output);
            // The native gate's changed file is this system's platform file.
            let file_lines = run.option("mutation", "--file-lines");
            assert!(
                file_lines.starts_with("crates/") && file_lines.ends_with(".rs=1"),
                "{scope}: {file_lines}"
            );
        }
    }

    /// #185 follow-up: gate results depend only on the current run, so every mutation run starts
    /// without the history an earlier run in the same worktree left behind.
    #[cfg(unix)]
    #[test]
    fn every_mutation_run_starts_without_an_earlier_runs_history() {
        for scope in ["ticket", "full", "host", "native"] {
            let run = run_gate(Gate {
                scope,
                changed: true,
                ..Gate::default()
            });
            assert!(run.success, "{scope}: {}", run.output);
            assert!(
                run.started("mutation").is_some(),
                "{scope}: {:?}",
                run.events
            );
            assert_eq!(
                run.started("stale-history"),
                None,
                "{scope}: {:?}",
                run.events
            );
        }
    }

    /// Gate speed-up (#73, 2026-11-16): each target's earlier test stages are timed once with
    /// the mutator's timeout factor, after coverage and before anything loads the host; the load
    /// rounds rehearse those stage timeouts and the mutator's workers apply them.
    #[cfg(unix)]
    #[test]
    fn stage_timeouts_are_measured_once_before_load_and_used_by_load_and_mutation() {
        for scope in ["ticket", "full", "host", "native"] {
            let run = run_gate(Gate {
                scope,
                changed: true,
                added: scope == "ticket",
                ..Gate::default()
            });
            assert!(run.success, "{scope}: {}", run.output);
            let stages = run.started("stages").unwrap();
            let measurements = run
                .events
                .iter()
                .filter(|event| event.starts_with("stages "));
            assert_eq!(measurements.count(), 1, "{:?}", run.events);
            // `stages TIMEOUT_FACTOR STAGE_TIMEOUTS SOURCE...`
            let measured: Vec<_> = run.events[stages].split(' ').skip(1).collect();
            assert_eq!(measured[0], MUTATION_TIMEOUT_FACTOR);
            // The mutator ends a run only after its tests have had their time (#2174).
            assert_eq!(
                run.option("mutation", "--timeout-factor"),
                MUTATOR_LIMIT_FACTOR
            );
            let file = measured[1];
            assert!(
                file.ends_with("target/mutation-stage-timeouts.json"),
                "{file}"
            );
            if let Some(load) = run.started("load") {
                assert!(stages < load, "{:?}", run.events);
                assert_eq!(run.option("load", "--stage-timeouts"), file);
            } else {
                assert!(matches!(scope, "host" | "native"), "{scope}");
            }
            assert!(
                stages < run.started("baseline").unwrap(),
                "{:?}",
                run.events
            );
            let mutation = run.started("mutation").unwrap();
            assert_eq!(
                run.events[mutation - 1],
                format!("mutation-stage-timeouts {file}")
            );
            // The paths the run mutates, not the `--file-lines` values that name them too.
            let mutated: Vec<_> = run.events[mutation]
                .split(' ')
                .filter(|word| word.starts_with("crates/") && !word.contains('='))
                .collect();
            assert_eq!(measured[2..], mutated[..], "{:?}", run.events);
        }
        // Without a target, load still rehearses the full workspace with no earlier stage.
        let run = run_gate(Gate {
            scope: "ticket",
            ..Gate::default()
        });
        assert!(run.success, "{}", run.output);
        let stages = run.started("stages").unwrap();
        assert_eq!(run.events[stages].split(' ').count(), 3, "{:?}", run.events);
        assert!(stages < run.started("load").unwrap(), "{:?}", run.events);
    }

    /// #21 isolation amendment: a reported kill cannot stand in for the selected binary.
    #[test]
    fn observation_audit_rejects_a_paired_workers_executable() {
        let source = "value > 1 && value < 10; Some(value? + 1)";
        let wrong = format!(
            "{source}\n---\n[true, true, true, false] [None, Some(1), Some(2)]\n\n---\n125"
        );
        assert!(
            verify_observation(&wrong)
                .unwrap_err()
                .to_string()
                .contains("wrong binary")
        );
    }

    /// #31: audit both observable output and status; incomplete evidence is a failure.
    #[test]
    fn observation_audit_accepts_the_actual_variant_and_rejects_bad_records() {
        let correct = "value > 1 && value < 10; Some(value? + 1)\n---\n[false, false, true, false] [None, Some(1), Some(2)]\n\n---\n125";
        assert_eq!(verify_observation(correct).unwrap(), "zero-to-one");
        assert!(verify_observation("truncated").is_err());
        assert!(verify_observation("unknown\n---\n\n---\n0").is_err());
    }

    /// #75 bounded tool runs: a tool still running at its deadline is killed
    /// and reaped, and the run fails naming its process instead of hanging.
    #[cfg(unix)]
    #[test]
    fn output_within_kills_and_reaps_a_tool_that_outlives_its_deadline() {
        let error = output_within(Command::new("sleep").arg("600"), Duration::from_secs(1))
            .unwrap_err()
            .to_string();
        assert!(
            error.ends_with("did not exit within 1s; killed and reaped"),
            "{error}"
        );
        let pid: libc::pid_t = error
            .split_once("(pid ")
            .and_then(|(_, rest)| rest.split_once(')'))
            .map(|(pid, _)| pid.parse().unwrap())
            .unwrap();
        // SAFETY: signal 0 only asks whether the process still exists.
        assert_eq!(unsafe { libc::kill(pid, 0) }, -1, "the tool survives");
        assert_eq!(io::Error::last_os_error().raw_os_error(), Some(libc::ESRCH));
    }

    /// #75 bounded tool runs: a tool that finishes in time yields its output,
    /// and one that fails reports its diagnostics.
    #[cfg(unix)]
    #[test]
    fn output_within_returns_a_finished_tools_output_or_its_failure() {
        let timeout = Duration::from_secs(60);
        let output = output_within(Command::new("echo").arg("listed"), timeout).unwrap();
        assert_eq!(output.stdout, b"listed\n");
        let error = output_within(
            Command::new("sh").args(["-c", "echo diagnosis >&2; exit 3"]),
            timeout,
        )
        .unwrap_err();
        assert!(error.to_string().ends_with(": diagnosis\n"), "{error}");
    }

    fn commit(root: &Path) {
        run(Command::new("git").current_dir(root).args(["add", "."])).unwrap();
        run(Command::new("git").current_dir(root).args([
            "-c",
            "user.name=Mutation selection fixture",
            "-c",
            "user.email=fixture@example.invalid",
            "-c",
            "commit.gpgsign=false",
            "commit",
            "--no-verify",
            "--quiet",
            "-m",
            "selection fixture",
        ]))
        .unwrap();
    }

    /// #21 PR gate: committed changes count, and test-only sources never enter shipped gates.
    #[test]
    fn changed_selection_covers_committed_diff_and_untracked_shipped_source_only() {
        let scratch = tempfile::tempdir().unwrap();
        let root = scratch.path();
        run(Command::new("git")
            .current_dir(root)
            .args(["init", "--quiet"]))
        .unwrap();
        let cli = Path::new("crates/climon2-cli/src/lib.rs");
        let core = Path::new("crates/climon2-core/src/lib.rs");
        let test_only = Path::new("xtask/src/main.rs");
        for path in [cli, core, test_only] {
            fs::create_dir_all(root.join(path).parent().unwrap()).unwrap();
        }
        fs::write(root.join(cli), "baseline").unwrap();
        fs::write(root.join(test_only), "baseline").unwrap();
        commit(root);
        let base = output(
            Command::new("git")
                .current_dir(root)
                .args(["rev-parse", "HEAD"]),
        )
        .unwrap();
        let base = String::from_utf8(base.stdout).unwrap();
        fs::write(root.join(cli), "committed change").unwrap();
        fs::write(root.join(test_only), "test-only change").unwrap();
        commit(root);
        fs::write(root.join(core), "untracked shipped source").unwrap();

        assert_eq!(
            changed_sources(root, OsStr::new(base.trim())).unwrap(),
            vec![cli.to_owned(), core.to_owned()]
        );
        assert_eq!(
            changed_sources(root, OsStr::new("HEAD")).unwrap(),
            vec![core.to_owned()]
        );
        assert!(changed_sources(root, OsStr::new("missing-base")).is_err());
    }

    fn git(root: &Path, args: &[&str]) {
        run(Command::new("git").current_dir(root).args(args)).unwrap();
    }

    /// Ticket gate: functions changed since the base, compared through renames; new files whole.
    #[test]
    fn ticket_selection_scopes_changed_functions_through_renames_and_keeps_new_files_whole() {
        let scratch = tempfile::tempdir().unwrap();
        let root = scratch.path();
        git(root, &["init", "--quiet"]);
        let edited = "crates/climon2-cli/src/lib.rs";
        let renamed = "crates/climon2-core/src/old.rs";
        let comment = "crates/climon2-vt/src/lib.rs";
        let base_source = "pub fn kept() -> u8 {\n    1\n}\n\npub fn edited() -> u8 {\n    2\n}\n";
        for path in [edited, renamed, comment] {
            fs::create_dir_all(root.join(path).parent().unwrap()).unwrap();
            fs::write(root.join(path), base_source).unwrap();
        }
        commit(root);
        let changed = base_source.replace("    2", "    3");
        fs::write(root.join(edited), &changed).unwrap();
        git(root, &["mv", renamed, "crates/climon2-core/src/new.rs"]);
        fs::write(root.join("crates/climon2-core/src/new.rs"), &changed).unwrap();
        fs::write(
            root.join(comment),
            format!("// Only a comment.\n{base_source}"),
        )
        .unwrap();
        commit(root);
        let untracked = "crates/climon2-daemon/src/lib.rs";
        fs::create_dir_all(root.join(untracked).parent().unwrap()).unwrap();
        fs::write(root.join(untracked), "pub fn fresh() {}\n").unwrap();

        let edited_function = Some(vec![ChangedItem {
            name: "edited".to_owned(),
            lines: vec![5..=7],
        }]);
        assert_eq!(
            function_targets(root, OsStr::new("HEAD~1"), false).unwrap(),
            vec![
                Target {
                    path: edited.into(),
                    items: edited_function.clone(),
                },
                Target {
                    path: "crates/climon2-core/src/new.rs".into(),
                    items: edited_function,
                },
                Target {
                    path: untracked.into(),
                    items: None,
                },
            ]
        );
        assert_eq!(
            function_targets(root, OsStr::new("HEAD"), false)
                .unwrap()
                .iter()
                .map(|target| target.items.clone())
                .collect::<Vec<_>>(),
            vec![None]
        );
    }

    /// #1631: a file renamed into a platform file, or to a suffix another runner owns, is new
    /// to the runner that owns it and is selected whole; any other rename is compared with its
    /// old path.
    #[test]
    fn a_rename_into_a_platform_file_is_new_and_any_other_rename_keeps_its_base() {
        let records = [
            (
                "crates/p/src/seam/windows.rs",
                "crates/p/src/seam.windows.rs",
            ),
            ("crates/p/src/old.rs", "crates/p/src/new.rs"),
            ("crates/p/src/a.unix.rs", "crates/p/src/b.unix.rs"),
            ("crates/p/src/a.unix.rs", "crates/p/src/a.linux.rs"),
            ("crates/p/src/c.unix.rs", "crates/p/src/c.macos.rs"),
            ("crates/p/src/d.windows.rs", "crates/p/src/d.rs"),
        ];
        let mut bytes = Vec::new();
        for (old, new) in records {
            bytes.extend_from_slice(format!("R100\0{old}\0{new}\0").as_bytes());
        }
        let kept = |old: &str, new: &str| (PathBuf::from(new), Some(PathBuf::from(old)));
        assert_eq!(
            name_status(&bytes).unwrap(),
            vec![
                ("crates/p/src/seam.windows.rs".into(), None),
                kept("crates/p/src/old.rs", "crates/p/src/new.rs"),
                kept("crates/p/src/a.unix.rs", "crates/p/src/b.unix.rs"),
                // Linux owns both, and has judged the file's mutants already.
                kept("crates/p/src/a.unix.rs", "crates/p/src/a.linux.rs"),
                ("crates/p/src/c.macos.rs".into(), None),
                kept("crates/p/src/d.windows.rs", "crates/p/src/d.rs"),
            ]
        );
    }

    /// #1631: a seam moved byte for byte into this runner's platform file is mutated whole,
    /// and a neutral file moved byte for byte selects nothing.
    #[test]
    fn an_unedited_move_into_a_platform_file_selects_the_whole_file() {
        let scratch = tempfile::tempdir().unwrap();
        let root = scratch.path();
        git(root, &["init", "--quiet"]);
        let os = match env::consts::OS {
            "macos" => "macos",
            "windows" => "windows",
            _ => "linux",
        };
        let folder = format!("crates/climon2-platform/src/seam/{os}.rs");
        let neutral = "crates/climon2-core/src/old.rs";
        let source = "pub fn kept() -> u8 {\n    1\n}\n";
        for path in [folder.as_str(), neutral] {
            fs::create_dir_all(root.join(path).parent().unwrap()).unwrap();
            fs::write(root.join(path), source).unwrap();
        }
        commit(root);
        let suffixed = format!("crates/climon2-platform/src/seam.{os}.rs");
        git(root, &["mv", &folder, &suffixed]);
        git(root, &["mv", neutral, "crates/climon2-core/src/new.rs"]);
        commit(root);

        assert_eq!(
            function_targets(root, OsStr::new("HEAD~1"), false).unwrap(),
            vec![Target {
                path: suffixed.into(),
                items: None,
            }]
        );
    }

    /// #449 owner decision: in the own-hardware gates a changed test selects the functions its
    /// body names, or the whole file when it names none. Every gate mutates whole a file with a
    /// changed glob import or a base that is not Rust.
    #[test]
    fn changed_tests_globs_and_unparsable_bases_select_as_the_gate_requires() {
        let scratch = tempfile::tempdir().unwrap();
        let root = scratch.path();
        git(root, &["init", "--quiet"]);
        let tested = "crates/climon2-cli/src/lib.rs";
        let imports = "crates/climon2-core/src/lib.rs";
        let both = "crates/climon2-daemon/src/lib.rs";
        let silent = "crates/climon2-install/src/lib.rs";
        let broken = "crates/climon2-vt/src/lib.rs";
        let source = "pub fn f() -> u8 {\n    1\n}\npub fn g() -> u8 {\n    2\n}\n";
        let test = |body: &str| {
            format!("#[cfg(test)]\nmod tests {{\n    #[test]\n    fn t() {{ {body} }}\n}}\n")
        };
        let base = format!("{source}{}", test("assert_eq!(super::f(), 1);"));
        for (path, text) in [
            (tested, base.clone()),
            (imports, source.to_owned()),
            (both, base.clone()),
            (silent, format!("{source}{}", test("assert_eq!(1, 2);"))),
            (broken, "pub fn f( {".to_owned()),
        ] {
            fs::create_dir_all(root.join(path).parent().unwrap()).unwrap();
            fs::write(root.join(path), text).unwrap();
        }
        commit(root);
        let changed = |body: &str| format!("{source}{}", test(body));
        fs::write(root.join(tested), changed("assert_eq!(super::f(), 3);")).unwrap();
        fs::write(root.join(imports), format!("use std::fmt::*;\n{source}")).unwrap();
        fs::write(
            root.join(both),
            changed("assert_eq!(super::g(), 2);").replace("    1\n", "    5\n"),
        )
        .unwrap();
        fs::write(root.join(silent), changed("assert_eq!(1, 1);")).unwrap();
        fs::write(root.join(broken), source).unwrap();
        commit(root);

        let target = |path: &str, items: Option<&[(&str, RangeInclusive<usize>)]>| Target {
            path: path.into(),
            items: items.map(|items| {
                items
                    .iter()
                    .map(|(name, lines)| ChangedItem {
                        name: (*name).to_owned(),
                        lines: vec![lines.clone()],
                    })
                    .collect()
            }),
        };
        assert_eq!(
            function_targets(root, OsStr::new("HEAD~1"), true).unwrap(),
            vec![
                target(tested, Some(&[("f", 1..=3)])),
                target(imports, None),
                target(both, Some(&[("f", 1..=3), ("g", 4..=6)])),
                target(silent, None),
                target(broken, None),
            ]
        );
        assert_eq!(
            function_targets(root, OsStr::new("HEAD~1"), false).unwrap(),
            vec![
                target(imports, None),
                target(both, Some(&[("f", 1..=3)])),
                target(broken, None),
            ]
        );
    }

    /// Review 6: a base that moved on after the branch point does not bring in its own changes.
    #[test]
    fn changes_are_measured_from_the_merge_base() {
        let scratch = tempfile::tempdir().unwrap();
        let root = scratch.path();
        git(root, &["init", "--quiet"]);
        let cli = "crates/climon2-cli/src/lib.rs";
        let core = "crates/climon2-core/src/lib.rs";
        for path in [cli, core] {
            fs::create_dir_all(root.join(path).parent().unwrap()).unwrap();
            fs::write(root.join(path), "pub fn f() -> u8 {\n    1\n}\n").unwrap();
        }
        commit(root);
        git(root, &["branch", "branch-point"]);
        fs::write(root.join(core), "pub fn f() -> u8 {\n    2\n}\n").unwrap();
        commit(root);
        git(root, &["branch", "moved-on"]);
        git(root, &["reset", "--quiet", "--hard", "branch-point"]);
        fs::write(root.join(cli), "pub fn f() -> u8 {\n    3\n}\n").unwrap();
        commit(root);

        assert_eq!(
            changed_sources(root, OsStr::new("moved-on")).unwrap(),
            vec![PathBuf::from(cli)]
        );
        assert_eq!(
            function_targets(root, OsStr::new("moved-on"), false)
                .unwrap()
                .into_iter()
                .map(|target| target.path)
                .collect::<Vec<_>>(),
            vec![PathBuf::from(cli)]
        );
    }

    fn scoped(path: &str, lines: RangeInclusive<usize>) -> Target {
        Target {
            path: path.into(),
            items: Some(vec![ChangedItem {
                name: "f".to_owned(),
                lines: vec![lines],
            }]),
        }
    }

    /// Review 7, and #445: each target of changed items is mutated on the lines holding its
    /// own selected sites, and is dropped without any; a whole file is mutated whole. One file's
    /// lines never select another file's sites, so the run passes each file's own lines.
    #[test]
    fn the_single_run_gives_each_file_the_lines_of_its_own_selected_sites() {
        let whole = Target {
            path: "new.rs".into(),
            items: None,
        };
        let sites = |target: &Target| -> io::Result<Vec<usize>> {
            Ok(match target.path.to_str().unwrap() {
                "a.rs" => vec![2, 7, 7, 12],
                "b.rs" => vec![2, 11],
                "c.rs" => vec![20],
                _ => vec![4],
            })
        };
        let plan = run_plan(
            vec![
                scoped("a.rs", 1..=9),
                scoped("b.rs", 10..=12),
                scoped("c.rs", 1..=9),
                whole.clone(),
            ],
            sites,
        )
        .unwrap();
        assert_eq!(
            plan.targets,
            vec![
                Planned {
                    target: scoped("a.rs", 1..=9),
                    lines: Some(BTreeSet::from([2, 7])),
                    mutants: 3,
                },
                // Line 2 is a's, not b's: b mutates only line 11.
                Planned {
                    target: scoped("b.rs", 10..=12),
                    lines: Some(BTreeSet::from([11])),
                    mutants: 1,
                },
                Planned {
                    target: whole.clone(),
                    lines: None,
                    mutants: 1,
                },
            ]
        );
        // #449 review: a whole file is kept even when its scan finds no site.
        let empty = run_plan(vec![whole.clone()], |_| Ok(Vec::new())).unwrap();
        assert_eq!(
            empty.targets,
            vec![Planned {
                target: whole.clone(),
                lines: None,
                mutants: 0,
            }]
        );
        let plan = run_plan(vec![whole.clone()], |_| Ok(vec![1, 1, 5])).unwrap();
        assert_eq!(
            plan.targets,
            vec![Planned {
                target: whole,
                lines: None,
                mutants: 3,
            }]
        );
        assert!(
            run_plan(vec![scoped("c.rs", 1..=9)], sites)
                .unwrap()
                .targets
                .is_empty()
        );
    }

    /// A pin moved to a newer revision moves a checkout an earlier setup left, as the
    /// own-hardware runners keep `.metrics/tools` from one run to the next.
    #[test]
    fn setup_moves_an_existing_tool_checkout_to_a_new_pin() {
        let scratch = tempfile::tempdir().unwrap();
        let upstream = scratch.path().join("upstream");
        fs::create_dir(&upstream).unwrap();
        git(&upstream, &["init", "--quiet"]);
        let commit = |text: &str| {
            fs::write(upstream.join("tool.txt"), text).unwrap();
            git(&upstream, &["add", "tool.txt"]);
            git(
                &upstream,
                &[
                    "-c",
                    "user.name=t",
                    "-c",
                    "user.email=t@t",
                    "commit",
                    "--quiet",
                    "-m",
                    text,
                ],
            );
            let head = Command::new("git")
                .current_dir(&upstream)
                .args(["rev-parse", "HEAD"])
                .output()
                .unwrap();
            String::from_utf8(head.stdout).unwrap().trim().to_owned()
        };
        let old = commit("old");
        git(&upstream, &["branch", "--quiet", "-M", "main"]);
        let repository = upstream.to_str().unwrap();
        let checkout = scratch.path().join("tool");
        pinned_checkout(&checkout, repository, &old).unwrap();
        // The new pin is on a branch other than the default, as a tool's pull request is.
        git(&upstream, &["switch", "--quiet", "-c", "proposed"]);
        let new = commit("new");
        git(&upstream, &["switch", "--quiet", "main"]);

        pinned_checkout(&checkout, repository, &new).unwrap();

        assert_eq!(
            fs::read_to_string(checkout.join("tool.txt")).unwrap(),
            "new"
        );
    }

    /// #449 review: a scan that does not name a target as the gate does, or lists fewer
    /// sites than it counts, fails rather than passing as a file without sites.
    #[test]
    fn a_scan_without_the_targets_header_or_with_missing_sites_fails() {
        let scan = "Scan: 1 mutation sites in C:/work/ba.rs\n  C:/work/ba.rs:4 + -> -  [defn/f]\n";
        let error = scan_lines(scan, Path::new("a.rs")).unwrap_err().to_string();
        assert!(
            error.contains("no \"Scan: N mutation sites in a.rs\" header"),
            "{error}"
        );
        let scan = "Scan: 2 mutation sites in a.rs\n  a.rs:4 + -> -  [defn/f]\n";
        let error = scan_lines(scan, Path::new("a.rs")).unwrap_err().to_string();
        assert!(
            error.contains("counts 2 mutation sites in a.rs but lists 1"),
            "{error}"
        );
        assert_eq!(
            scan_lines("Scan: 0 mutation sites in a.rs\n", Path::new("a.rs")).unwrap(),
            Vec::<usize>::new()
        );
    }

    /// #449 review 3: a header for no or one site is read, in the plural the pinned mutator
    /// writes or in the singular.
    #[test]
    fn a_scan_header_for_no_or_one_site_is_read() {
        for scan in [
            "Scan: 1 mutation sites in a.rs\n  a.rs:3 + -> -  [defn/f]\n",
            "Scan: 1 mutation site in a.rs\n  a.rs:3 + -> -  [defn/f]\n",
        ] {
            assert_eq!(
                scan_lines(scan, Path::new("a.rs")).unwrap(),
                vec![3],
                "{scan}"
            );
        }
        assert_eq!(
            scan_lines("Scan: 0 mutation sites in a.rs\n", Path::new("a.rs")).unwrap(),
            Vec::<usize>::new()
        );
        let error = scan_lines("Scan: 0 mutation sites in b.rs\n", Path::new("a.rs"))
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("no \"Scan: N mutation sites in a.rs\" header"),
            "{error}"
        );
    }

    /// #449 review 2: the mutator may name a target with backslashes, or absolute.
    #[test]
    fn a_scan_naming_the_file_with_backslashes_or_absolute_is_read() {
        let scan = r"Scan: 2 mutation sites in C:\work\crates\core\src\lib.rs
  C:\work\crates\core\src\lib.rs:4 + -> -  [defn/f]
* C:\work\crates\core\src\lib.rs:7 < -> <=  [defn/g]
Scan: 1 mutation sites in crates\core\src\other.rs
  crates\core\src\other.rs:2 + -> -  [defn/h]
";
        assert_eq!(
            scan_lines(scan, Path::new("crates/core/src/lib.rs")).unwrap(),
            vec![4, 7]
        );
        assert_eq!(
            scan_lines(scan, Path::new("crates/core/src/other.rs")).unwrap(),
            vec![2]
        );
    }

    /// #445: a scan's site lines are read for its own file whether or not the mutator marks
    /// the site's function as changed since its last snapshot.
    #[test]
    fn a_scan_gives_each_site_line_of_its_file() {
        let scan = "\
Scan: 3 mutation sites in a.rs
  a.rs:4 + -> -  [defn/f]
Scan: 1 mutation sites in ab.rs
* a.rs:9 < -> <=  [defn/g]
  a.rs:9 1 -> 0  [defn/g]
  ab.rs:5 + -> -  [defn/h]
* marks a function whose text changed since the last snapshot.
";
        assert_eq!(scan_lines(scan, Path::new("a.rs")).unwrap(), vec![4, 9, 9]);
    }

    /// Review 9 and #445: the printed plan names whole-file and item targets, their line
    /// counts, each file's mutants, and the run.
    #[test]
    fn the_plan_lists_each_target_its_mutants_and_the_single_run() {
        let scratch = tempfile::tempdir().unwrap();
        let root = scratch.path();
        fs::write(root.join("new.rs"), "a\nb\nc\n").unwrap();
        fs::write(root.join("old.rs"), "1\n2\n3\n4\n5\n6\n7\n8\n9\n10\n").unwrap();
        fs::write(root.join("dry.rs"), "1\n2\n").unwrap();
        let targets = vec![
            Target {
                path: "new.rs".into(),
                items: None,
            },
            Target {
                path: "old.rs".into(),
                items: Some(vec![
                    ChangedItem {
                        name: "W::f".to_owned(),
                        lines: vec![2..=3, 5..=5],
                    },
                    ChangedItem {
                        name: "LIMIT".to_owned(),
                        lines: vec![9..=9],
                    },
                ]),
            },
            scoped("dry.rs", 2..=2),
        ];
        let run = RunPlan {
            targets: vec![
                Planned {
                    target: targets[0].clone(),
                    lines: None,
                    mutants: 2,
                },
                Planned {
                    target: targets[1].clone(),
                    lines: Some(BTreeSet::from([3, 9])),
                    mutants: 2,
                },
            ],
        };
        assert_eq!(
            plan_text(root, Selection::Changed, &targets, &run).unwrap(),
            "\
new.rs: whole file, 3 lines, 2 mutants
old.rs: 2 changed items, 4 of 10 lines, 2 mutants
  W::f  lines 2-3,5
  LIMIT  lines 9
dry.rs: 1 changed items, 1 of 2 lines, no mutants
  f  lines 2
One mutator run over 2 files, 4 mutants, each changed file on the lines holding its own \
selected mutation sites.
"
        );
        let whole = RunPlan {
            targets: run.targets[..1].to_vec(),
        };
        assert_eq!(
            plan_text(root, Selection::All, &targets[..1], &whole).unwrap(),
            "new.rs: whole file, 3 lines, 2 mutants\n\
             One mutator run over 1 files, 2 mutants, whole files.\n"
        );
        let nothing = RunPlan {
            targets: Vec::new(),
        };
        assert_eq!(
            plan_text(root, Selection::Changed, &targets[2..], &nothing).unwrap(),
            "\
dry.rs: 1 changed items, 1 of 2 lines, no mutants
  f  lines 2
No selected line holds a mutation site; nothing to mutate.
"
        );
        assert_eq!(
            plan_text(root, Selection::Changed, &[], &nothing).unwrap(),
            "No changed shipped Rust source to mutate.\n"
        );
    }

    /// Gate speed-up (2026-12-02): the mutator runs the unmutated suite itself, unloaded,
    /// before its workers start. Where the suite is named, which is on macOS and Windows,
    /// and no load round needs the stage timeouts first, that run is told to write them,
    /// and the gate makes no run of the suite only to time it.
    #[test]
    fn the_mutators_own_run_measures_a_named_suite_no_load_round_rehearses() {
        let systems = ["linux", "macos", "windows"];
        let scopes = [Scope::Ticket, Scope::Full, Scope::Host, Scope::Native];
        for (os, scope) in systems
            .iter()
            .flat_map(|os| scopes.map(|scope| (*os, scope)))
        {
            let measures = os != "linux" && matches!(scope, Scope::Host | Scope::Native);
            assert_eq!(baseline_measures(os, scope), measures, "{os} {scope:?}");
            let mut mutation = Command::new("mutator");
            timed(&mut mutation, os, scope, Path::new("timeouts.json"));
            let set = |name: &str| {
                let found = mutation.get_envs().find(|(key, _)| *key == name);
                found.and_then(|(_, value)| value.map(OsStr::to_owned))
            };
            assert_eq!(
                set("CLIMON2_MUTATION_STAGE_TIMEOUTS"),
                Some("timeouts.json".into()),
                "{os} {scope:?}"
            );
            assert_eq!(
                set("CLIMON2_MUTATION_TIMEOUT_FACTOR"),
                Some(MUTATION_TIMEOUT_FACTOR.into()),
                "{os} {scope:?}"
            );
            assert_eq!(
                set("CLIMON2_MUTATION_MEASURE"),
                measures.then(|| MUTATION_TIMEOUT_FACTOR.into()),
                "{os} {scope:?}"
            );
        }
    }

    /// #2168: the warm build and the workers' copies of it are made with the same flags, those
    /// of every other Windows build.
    #[test]
    fn windows_workers_build_with_the_configured_flags_once() {
        let config =
            fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../.cargo/config.toml"))
                .unwrap();
        let (_, windows) = config
            .split_once("[target.x86_64-pc-windows-msvc]\nrustflags = ")
            .unwrap();
        let configured: Vec<String> =
            serde_json::from_str(windows.lines().next().unwrap()).unwrap();
        assert_eq!(WINDOWS_RUSTFLAGS, configured.join(" "));
        for (os, flags) in [
            ("windows", Some(WINDOWS_RUSTFLAGS)),
            ("linux", None),
            ("macos", None),
        ] {
            let mut command = Command::new("check");
            suite_environment(&mut command, os, "8");
            let given = command
                .get_envs()
                .find(|(name, _)| *name == "RUSTFLAGS")
                .and_then(|(_, value)| value);
            assert_eq!(given, flags.map(OsStr::new), "{os}");
        }
    }

    /// #2168: on Windows the builds of the workers the run will use are made before the
    /// mutator starts: one for each mutant of the file with the most, up to the cap.
    #[test]
    fn the_windows_workers_that_will_run_are_made_warm_before_the_mutator_starts() {
        let planned = |path: &str, mutants| Planned {
            target: Target {
                path: path.into(),
                items: None,
            },
            lines: None,
            mutants,
        };
        let asked = |os: &str, workers: &str, mutants: [usize; 2]| {
            let run_plan = RunPlan {
                targets: vec![
                    planned("crates/a/src/one.rs", mutants[0]),
                    planned("crates/a/src/two.rs", mutants[1]),
                ],
            };
            let mut check = Command::new("check");
            warming(&mut check, os, workers, &run_plan);
            let found = check
                .get_envs()
                .find(|(key, _)| *key == "CLIMON2_MUTATION_WARM");
            let value = found.expect("an inherited value never counts").1?;
            Some(serde_json::from_str::<serde_json::Value>(value.to_str().unwrap()).unwrap())
        };
        let sources = ["crates/a/src/one.rs", "crates/a/src/two.rs"];
        for (workers, mutants, used) in [("8", [2, 7], 7), ("3", [7, 2], 3)] {
            assert_eq!(
                asked("windows", workers, mutants),
                Some(serde_json::json!({ "workers": used, "sources": sources }))
            );
        }
        assert_eq!(asked("windows", "8", [0, 0]), None);
        assert_eq!(asked("linux", "8", [2, 7]), None);
        assert_eq!(asked("macos", "8", [2, 7]), None);
    }

    /// #1623: the mutator's workers are told the runs chosen for the files that have
    /// them, and nothing, not even an inherited value, where no file has.
    #[test]
    fn the_mutator_tells_its_workers_the_runs_chosen_by_file() {
        let value = |paths: &[&str]| {
            let mut mutation = Command::new("mutator");
            chosen_runs(&mut mutation, paths.iter().map(Path::new));
            let found = mutation
                .get_envs()
                .find(|(key, _)| *key == "CLIMON2_MUTATION_RUNS");
            found.map(|(_, value)| value.map(OsStr::to_owned))
        };
        assert_eq!(
            value(&["crates/climon2-platform/src/host_name.unix.rs"]),
            Some(Some(
                r#"{"crates/climon2-platform/src/host_name.unix.rs":[["-p","climon2-platform"]]}"#
                    .into()
            ))
        );
        assert_eq!(value(&["crates/climon2-cli/src/main.rs"]), Some(None));
    }

    /// Gate speed-up (2026-12-02): the gate's own runs of the suite and its workers' start
    /// several test programs at once; told `0`, they leave the programs to `cargo test`,
    /// one at a time. Linux keeps the numbers measured on its 32-CPU runner; macOS and
    /// Windows scale those to their CPUs (#1147).
    #[test]
    fn test_runs_start_several_programs_at_once_unless_told_otherwise() {
        assert_eq!(test_jobs(None, "16".into()), Some("16".into()));
        assert_eq!(test_jobs(Some("3".into()), "16".into()), Some("3".into()));
        assert_eq!(test_jobs(Some("0".into()), "16".into()), None);
        assert_eq!(test_jobs(None, "0".into()), None);
        // (gate's own runs, each worker's), by OS, CPUs and workers. On Linux each worker
        // runs 8 however many there are (#1563); elsewhere the workers share three
        // quarters of the CPUs.
        for (os, cpus, workers, usual) in [
            ("linux", 32, "8", (16, 8)),
            ("linux", 32, "2", (16, 8)),
            ("linux", 4, "1", (16, 8)),
            ("macos", 16, "1", (4, 12)),
            ("macos", 16, "4", (4, 3)),
            ("macos", 12, "1", (3, 9)),
            ("windows", 16, "8", (4, 1)),
            ("windows", 8, "1", (2, 6)),
            ("windows", 2, "1", (1, 1)),
            ("macos", 1, "1", (1, 1)),
        ] {
            assert_eq!(
                usual_test_programs(os, cpus, workers),
                usual,
                "{os} {cpus} {workers}"
            );
        }
        // The workers share the programs, and each runs at least one.
        for (workers, total, each) in [
            ("1", 24, 24),
            ("2", 24, 12),
            ("3", 24, 8),
            ("8", 24, 3),
            ("40", 24, 1),
            ("4", 12, 3),
            ("8", 12, 1),
        ] {
            assert_eq!(shared_test_jobs(workers, total), each, "{workers} {total}");
        }

        let arguments = |command: &Command| {
            let program = command.get_program().to_owned();
            let arguments = command.get_args().map(OsStr::to_owned);
            std::iter::once(program)
                .chain(arguments)
                .collect::<Vec<_>>()
        };
        let root = tempfile::tempdir().unwrap();
        let plain = cargo_test_at_once(root.path(), None).unwrap();
        assert_eq!(arguments(&plain), [env!("CARGO"), "test"]);
        // Without the pinned tools' Python nothing can run the programs at once.
        cargo_test_at_once(root.path(), Some("4".into())).unwrap_err();
        let python = venv_python(root.path());
        fs::create_dir_all(python.parent().unwrap()).unwrap();
        fs::write(&python, "").unwrap();
        let at_once = cargo_test_at_once(root.path(), Some("4".into())).unwrap();
        assert_eq!(
            arguments(&at_once),
            [
                python.as_os_str(),
                root.path().join("tools/parallel-tests.py").as_os_str(),
                OsStr::new(env!("CARGO")),
                OsStr::new("4"),
            ]
        );

        let told = |jobs: Option<&str>| {
            let mut script = Command::new("python");
            worker_test_jobs(&mut script, jobs.map(OsString::from));
            script
                .get_envs()
                .map(|(name, value)| (name.to_owned(), value.map(OsStr::to_owned)))
                .collect::<Vec<_>>()
        };
        let name = OsString::from("CLIMON2_TEST_JOBS");
        assert_eq!(told(Some("8")), [(name.clone(), Some("8".into()))]);
        assert_eq!(told(None), [(name, None)]);
    }

    #[test]
    fn workers_build_without_debug_info_and_a_job_limit_caps_their_cargo() {
        let limits = |jobs: Option<&str>| {
            let mut command = Command::new("cargo");
            worker_limits(&mut command, jobs.map(OsString::from));
            command
                .get_envs()
                .map(|(name, value)| (name.to_owned(), value.map(OsStr::to_owned)))
                .collect::<Vec<_>>()
        };
        let set = |name: &str, value: &str| (OsString::from(name), Some(OsString::from(value)));
        let unset = |name: &str| (OsString::from(name), None);
        assert_eq!(
            limits(None),
            [
                set("CARGO_PROFILE_DEV_DEBUG", "0"),
                unset("CLIMON2_TEST_EVIDENCE"),
            ]
        );
        assert_eq!(
            limits(Some("2")),
            [
                set("CARGO_BUILD_JOBS", "2"),
                set("CARGO_PROFILE_DEV_DEBUG", "0"),
                unset("CLIMON2_TEST_EVIDENCE"),
                set("RUST_TEST_THREADS", "2"),
            ]
        );
    }

    #[test]
    fn each_gate_takes_its_own_worker_cap_and_it_must_be_a_positive_number() {
        let cap = |text: &str| Some(OsString::from(text));
        let cpus = std::thread::available_parallelism().unwrap().get().min(16);
        assert_eq!(
            Scope::Native.workers_capped(None).unwrap(),
            cpus.to_string()
        );
        assert_eq!(Scope::Native.workers_variable(), NATIVE_WORKERS_VARIABLE);
        for scope in [Scope::Ticket, Scope::Full, Scope::Host] {
            assert_eq!(scope.workers_capped(None).unwrap(), "8");
            assert_eq!(scope.workers_variable(), HOST_WORKERS_VARIABLE);
        }
        for scope in [Scope::Ticket, Scope::Full, Scope::Host, Scope::Native] {
            assert_eq!(scope.workers_capped(cap("6")).unwrap(), "6");
            assert_eq!(scope.workers_capped(cap("40")).unwrap(), "40");
            for bad in ["0", "-1", "two", "", " 2"] {
                let error = scope.workers_capped(cap(bad)).unwrap_err();
                assert_eq!(error.kind(), io::ErrorKind::InvalidInput, "{bad:?}");
                assert!(
                    error.to_string().contains(scope.workers_variable()),
                    "{error}"
                );
            }
        }
    }

    /// A test-only module file under `src/` (any `tests.rs`, and anything in
    /// a `tests/` folder below `src/`) is test code, as an inline `mod tests`
    /// is, so neither the crapper nor the mutator is given it (#518). Shipped
    /// files beside them, and ones merely named like tests, still are.
    #[test]
    fn test_only_module_files_under_src_are_not_shipped_sources() {
        let scratch = tempfile::tempdir().unwrap();
        let root = scratch.path();
        run(Command::new("git")
            .current_dir(root)
            .args(["init", "--quiet"]))
        .unwrap();
        let sources = [
            ("crates/climon2-relay/src/records.rs", true),
            ("crates/climon2-relay/src/records/tests/content.rs", false),
            (
                "crates/climon2-relay/src/records/tests/deeper/more.rs",
                false,
            ),
            ("crates/climon2-monitor/src/relayed/tests.rs", false),
            ("crates/climon2-monitor/src/tests.rs", false),
            ("crates/climon2-monitor/src/relayed.rs", true),
            ("crates/climon2-monitor/src/relayed/record.rs", true),
            ("crates/climon2-monitor/src/contests.rs", true),
            ("crates/climon2-monitor/src/latests/x.rs", true),
            ("crates/climon2-monitor/src/tests_support.rs", true),
            // A one-platform test file is test code too (#1672), whichever system runs it.
            (
                "crates/climon2-monitor/src/listing/running.unix.tests.rs",
                false,
            ),
            (
                "crates/climon2-monitor/src/listing/running.windows.tests.rs",
                false,
            ),
            (
                "crates/climon2-monitor-tui/src/preferences.linux.tests.rs",
                false,
            ),
            ("crates/climon2-monitor/src/running.tests.rs", true),
            ("crates/climon2-monitor/src/latests.rs", true),
        ];
        for (path, _) in sources {
            fs::create_dir_all(root.join(path).parent().unwrap()).unwrap();
            fs::write(root.join(path), "pub fn never_called() { if true {} }").unwrap();
        }
        let selected = shipped_sources(root).unwrap();
        for (path, shipped) in sources {
            assert_eq!(selected.contains(&PathBuf::from(path)), shipped, "{path}");
        }
        commit(root);
        for (path, _) in sources {
            fs::write(root.join(path), "pub fn never_called() { if false {} }").unwrap();
        }
        assert_eq!(changed_sources(root, OsStr::new("HEAD")).unwrap(), selected);
    }

    #[test]
    fn native_selection_keeps_uncovered_shared_sources_and_only_the_current_os() {
        let scratch = tempfile::tempdir().unwrap();
        let root = scratch.path();
        run(Command::new("git")
            .current_dir(root)
            .args(["init", "--quiet"]))
        .unwrap();
        let sources = [
            ("crates/climon2-platform/src/process.rs", true),
            (
                "crates/climon2-install/src/platform/linux.rs",
                cfg!(target_os = "linux"),
            ),
            (
                "crates/climon2-install/src/platform/macos.rs",
                cfg!(target_os = "macos"),
            ),
            (
                "crates/climon2-client/src/library.linux.rs",
                cfg!(target_os = "linux"),
            ),
            (
                "crates/climon2-launcher/src/handoff/windows.rs",
                cfg!(windows),
            ),
            ("crates/climon2-install/src/windows.rs", cfg!(windows)),
            (
                "crates/climon2-install/src/user_path/windows.rs",
                cfg!(windows),
            ),
            // A platform file is a runner's own by its suffix, with no registry line (#1624).
            (
                "crates/climon2-platform/src/fixture.linux.rs",
                cfg!(target_os = "linux"),
            ),
            (
                "crates/climon2-platform/src/fixture.macos.rs",
                cfg!(target_os = "macos"),
            ),
            (
                "crates/climon2-platform/src/fixture.windows.rs",
                cfg!(windows),
            ),
        ];
        for (path, _) in sources {
            fs::create_dir_all(root.join(path).parent().unwrap()).unwrap();
            fs::write(root.join(path), "pub fn never_called() { if true {} }").unwrap();
        }
        let selected = shipped_sources(root).unwrap();
        for (path, active) in sources {
            assert_eq!(selected.contains(&PathBuf::from(path)), active, "{path}");
        }
        let native = Scope::Native.select(selected.clone());
        assert_eq!(
            native,
            selected
                .iter()
                .filter(|path| path.as_path() != Path::new("crates/climon2-platform/src/process.rs"))
                .cloned()
                .collect::<Vec<_>>()
        );
        assert_eq!(Scope::Host.select(selected.clone()), selected);
        commit(root);
        for (path, _) in sources {
            fs::write(root.join(path), "pub fn never_called() { if false {} }").unwrap();
        }
        assert_eq!(changed_sources(root, OsStr::new("HEAD")).unwrap(), selected);
        fs::write(
            root.join("crates/climon2-platform/src/process.rs"),
            "shared-only committed change",
        )
        .unwrap();
        commit(root);
        fs::write(
            root.join("crates/climon2-platform/src/process.rs"),
            "another shared-only change",
        )
        .unwrap();
        assert!(
            Scope::Native
                .select(changed_sources(root, OsStr::new("HEAD")).unwrap())
                .is_empty()
        );
        let report = root.join("coverage.info");
        for (path, active) in sources {
            fs::write(
                &report,
                format!("SF:{}\nDA:1,0\n", root.join(path).display()),
            )
            .unwrap();
            assert_eq!(
                verify_native_coverage(root, &report).is_ok(),
                active,
                "{path}"
            );
        }
    }

    #[test]
    fn the_worklist_takes_a_systems_own_platform_files_but_the_launchers_and_installers() {
        for (path, os, listed) in [
            ("crates/climon2-platform/src/a.unix.rs", "linux", true),
            ("crates/climon2-platform/src/a.unix.rs", "macos", false),
            ("crates/climon2-platform/src/a.macos.rs", "macos", true),
            ("crates/climon2-platform/src/a.windows.rs", "linux", false),
            ("crates/climon2-platform/src/a.windows.rs", "windows", true),
            (
                "crates/climon2-install/src/platform/linux.rs",
                "linux",
                false,
            ),
            (
                "crates/climon2-launcher/src/handoff/windows.rs",
                "windows",
                false,
            ),
            ("crates/climon2-platform/src/process.rs", "linux", false),
        ] {
            assert_eq!(worklisted(Path::new(path), os), listed, "{path} on {os}");
        }
    }

    /// Linux scores and mutates a `.unix.rs` file; macOS compiles it but leaves it to Linux,
    /// so it may appear in macOS's coverage report (#1613 points 5 and 8).
    #[test]
    fn a_unix_file_is_linuxs_own_and_may_be_covered_on_macos() {
        let scratch = tempfile::tempdir().unwrap();
        let root = scratch.path();
        run(Command::new("git")
            .current_dir(root)
            .args(["init", "--quiet"]))
        .unwrap();
        let path = "crates/climon2-platform/src/fixture.unix.rs";
        fs::create_dir_all(root.join(path).parent().unwrap()).unwrap();
        fs::write(root.join(path), "pub fn f() {}\n").unwrap();
        let linux = cfg!(target_os = "linux");
        assert_eq!(native_source_os(Path::new(path)), Some("linux"));
        assert_eq!(
            shipped_sources(root)
                .unwrap()
                .contains(&PathBuf::from(path)),
            linux
        );
        let report = root.join("coverage.info");
        fs::write(
            &report,
            format!("SF:{}\nDA:1,0\n", root.join(path).display()),
        )
        .unwrap();
        assert_eq!(verify_native_coverage(root, &report).is_ok(), cfg!(unix));
    }
}
