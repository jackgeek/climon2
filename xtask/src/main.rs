// Off Unix only the source check, the native-only gate, dist and install are built
// (docs/for-humans/windows/quality.md), so the release tooling they share goes unused.
#![cfg_attr(not(unix), allow(dead_code))]
use std::{
    env,
    ffi::OsString,
    io,
    path::Path,
    process::{Command, ExitCode},
};

mod coverage;
#[cfg(unix)]
mod dist;
#[cfg(windows)]
#[path = "windows_dist.rs"]
mod dist;
mod fixtures;
#[cfg(test)]
#[path = "../../crates/climon2-test-term/src/give_up.rs"]
mod give_up;
#[cfg(unix)]
mod library;
mod measure;
mod mutant_runs;
mod mutation_plan;
mod mutation_slice;
// Only the Windows dist reads PE files; the reader's tests run everywhere.
#[cfg_attr(unix, allow(dead_code))]
mod pe;
mod platform_file;
mod qualify;
mod quality;
mod release;
mod release_timing;
mod test_tmp;

use mutation_slice::{Selection, Slice};

const HELP: &str = "\
Usage: cargo xtask <check [--full] [--mutate-all] [--print-mutation-plan]|test [--workspace]|dist|install [--dir <directory>]|fixtures-check|setup-quality|mutation-probe|uncovered-platform-mutants|tooling-probe|release-check|clear-test-tmp|mutate [--native-only] [--mutate-all|--mutate-slice <0-9>]|measure --archive <archive> --out <directory> [<flag>...]|release-timing --archive <archive>|qualify run ...|qualify verdict ...|qualify candidate ...>

check runs test's checks, append-only fixtures, tooling proofs, coverage, crapper, mutation-load
measurement and mutation. It runs the workspace tests in its coverage run and again, built
without coverage, before it mutates, so it leaves out test's own run of them.
check is the ticket gate: 1 load round, then mutation of only the functions, consts and statics
added or changed since the merge base of CLIMON2_MUTATION_BASE (default HEAD) and HEAD, and of
the functions in the same file that name a changed struct, enum, const, static or type;
a changed import selects the functions naming it; new files are mutated whole, as are files
with a changed glob import, item macro, trait signature, associated type or union, or an
unparsable base. One mutator run takes every file with a selected site, so the
workspace baseline runs once; each changed file's --file-lines are the lines holding its own
selected sites (from mutator --scan).
On macOS check is the source checks and the native-only gate (mutate --native-only), and
nothing more, with or without --full. On macOS and Windows mutate gates only with --native-only.
check --full is the full gate, run before a feature branch merges to main with
CLIMON2_MUTATION_BASE=origin/main: 5 load rounds, then mutation of whole files changed
since that merge base.
--mutate-all mutates every shipped file; --print-mutation-plan prints the selection and exits.
test runs ShellCheck, then fmt, clippy and workspace tests, including packaged acceptance and
the platform_files test of where platform code lives. On macOS it runs, after the same checks,
what CI runs there: the climon2-platform package, the launcher's and the installer's tests, the
native layout test, and the smoke test and platform scenarios (on CLIMON2_E2E_ARCHIVE where set).
On Windows it runs what CI runs there and no workspace checks: the Platform job's lint and
tests, the dist's tests, and the smoke test and platform scenarios (on CLIMON2_E2E_ARCHIVE where
set). test --workspace runs the whole workspace's tests on every system, as main's full runs do.
Before the workspace tests it checks that xtask's tests compile in a build of xtask alone, and
runs the monitor terminal interface's build test alone, against its plain binary.
setup-quality installs the pinned Python quality tools and cargo-llvm-cov.
mutation-probe runs the sentinel, whose one checked mutant must be killed and one unchecked
mutant survive, then checks real-binary worker isolation.
tooling-probe proves staged coverage, complexity counting and covered mutation gates.
release-check proves per-package releases exclude hooks and preserve test binaries.
dist builds verified universal macOS release artifacts (arm64 host), x86_64 GNU/Linux artifacts
or the x86_64 Windows zip in target/dist.
install builds verified production artifacts and runs their installer (optional --dir) on
every dist host; it leaves PATH and shell start-up files alone and prints the PATH entry to add.
fixtures-check refuses any historical or uncommitted edit/deletion of an existing metadata golden.
mutate runs coverage, crapper and mutation checks on shipped source, mutating what check would
and also the functions a changed test names, or the whole file when it names none.
measure runs the PERF-01 matrix on an exact candidate archive (climon2-measure; see its README):
a missed target is a failed Measure case in the report, not a failed command.
release-timing runs, against an exact release archive, each scenario of this system that holds a
real-time bound only a release archive can show, and fails unless every bound holds
(xtask/src/release_timing/bounds.rs). It reads the real clock: run it only on a quiet machine.
qualify run writes one platform's evidence records (#122) for every acceptance-matrix case on this
native host, from the packaged tests against the exact candidate archive, every workspace test,
the platform's Measure reports and the manual records; a failed case is a record, not a failure.
qualify verdict judges every platform's records with the owner's recorded dispositions and fails
unless the release may be published; --tag of a release candidate publishes without the Windows
manual checklist.
qualify candidate names a final tag's latest release candidate, whose checklist records count,
and fails unless the tag differs from it only in the version stamp and qualification/.
The gates fail when a mutant of a platform file (`.unix.rs`, `.linux.rs`, `.macos.rs`,
`.windows.rs`) is on a line no test reaches, as for a survivor; any other file's uncovered
mutants are skipped. A platform file is a runner's own by its suffix (Linux owns `.unix.rs`)
or its line in native-sources.txt.
uncovered-platform-mutants is a worklist: it measures coverage of `cargo test -p
climon2-platform` alone and prints every mutant of this system's own platform files, registry
files included but not the launcher's or the installer's, that no test reaches. It fails
nothing it finds.
mutate --native-only excludes shared source; CI qualifies only host-exclusive implementations.
mutate --mutate-slice <k> mutates the whole shipped files in slice k of 10, chosen by a hash of
each file's path; main mutates the next slice on each squash-merge.
On Windows it tests only what builds there, after the sentinel and a probe that a killed
process keeps its coverage. Windows builds no check, tooling-probe or release-check.
Each load round runs a workspace suite for every mutation worker at once (2 on Linux, 8
elsewhere) before mutating, even with nothing to mutate;
mutate skips it. Logs remain in target/flake-logs.
Each command but clear-test-tmp runs, on Unix, with its own test directory in /tmp, named to
its tests in CLIMON2_TEST_TMP and TMPDIR, and removes it when it ends, however its tests ended.
clear-test-tmp removes what test runs left in this account's temporary folders and is not in use:
/tmp and $TMPDIR on Unix, %TEMP% and the stale %LOCALAPPDATA%\\c2t test folders on Windows.
Cross-architecture execution of the same final archive is enforced in CI.";

fn main() -> ExitCode {
    let args: Vec<_> = env::args_os().skip(1).collect();
    if args.is_empty() || args == ["--help"] {
        println!("{HELP}");
        return ExitCode::SUCCESS;
    }
    if args == ["clear-test-tmp"] {
        return exit_code(test_tmp::clear());
    }
    let _run = match test_tmp::enter() {
        Ok(run) => run,
        Err(error) => return exit_code(Err(error)),
    };
    let result = if let Some(result) = unix_command(&args) {
        result
    } else if let Some(workspace) = test_options(&args) {
        test(workspace)
    } else if args == ["dist"] {
        dist::run(workspace_root())
    } else if args == ["install"] {
        dist::install(workspace_root(), &[])
    } else if args.len() == 3 && args[0] == "install" && args[1] == "--dir" && !args[2].is_empty() {
        dist::install(workspace_root(), &args[1..])
    } else if args == ["setup-quality"] {
        quality::setup(workspace_root())
    } else if args == ["mutation-probe"] {
        quality::mutation_probe(workspace_root())
    } else if args.first().is_some_and(|command| command == "measure") {
        measure::run(workspace_root(), &args[1..])
    } else if args
        .first()
        .is_some_and(|command| command == "release-timing")
    {
        release_timing::run(workspace_root(), &args[1..])
    } else if args.first().is_some_and(|command| command == "qualify") {
        qualify::run(workspace_root(), &args[1..])
    } else if args == ["uncovered-platform-mutants"] {
        quality::uncovered_platform_worklist(workspace_root())
    } else if args == ["fixtures-check"] {
        fixtures::check(workspace_root())
    } else if let Some((selection, scope)) = mutate_options(&args) {
        quality::check(workspace_root(), selection, scope)
    } else {
        eprintln!("xtask: error: unknown arguments\n\n{HELP}");
        return ExitCode::from(2);
    };
    exit_code(result)
}

fn exit_code(result: io::Result<()>) -> ExitCode {
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("xtask: error: {error}");
            ExitCode::FAILURE
        }
    }
}

/// The commands that need the Unix release tooling: the gate, its tooling
/// proofs and the per-package release check.
#[cfg(unix)]
fn unix_command(args: &[OsString]) -> Option<io::Result<()>> {
    Some(if let Some(options) = CheckOptions::parse(args) {
        check(options)
    } else if args == ["tooling-probe"] {
        quality::tooling_probe(workspace_root())
    } else if args == ["release-check"] {
        release::unix::check(workspace_root())
    } else {
        return None;
    })
}

#[cfg(not(unix))]
fn unix_command(_: &[OsString]) -> Option<io::Result<()>> {
    None
}

/// `test [--workspace]`: whether the whole workspace's tests run on every system.
fn test_options(args: &[OsString]) -> Option<bool> {
    match args {
        [command] if command == "test" => Some(false),
        [command, flag] if command == "test" && flag == "--workspace" => Some(true),
        _ => None,
    }
}

/// `mutate [--native-only] [--mutate-all|--mutate-slice <k>]`, in that order.
fn mutate_options(args: &[OsString]) -> Option<(Selection, quality::Scope)> {
    let args: Vec<_> = args.iter().map(|arg| arg.to_str()).collect::<Option<_>>()?;
    let (command, mut rest) = args.split_first()?;
    if *command != "mutate" {
        return None;
    }
    let scope = if rest.first() == Some(&"--native-only") {
        rest = &rest[1..];
        quality::Scope::Native
    } else {
        quality::Scope::Host
    };
    let selection = match rest {
        [] => Selection::Changed,
        ["--mutate-all"] => Selection::All,
        ["--mutate-slice", slice] => Selection::Slice(Slice::parse(slice)?),
        _ => return None,
    };
    Some((selection, scope))
}

fn workspace_root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask is inside the workspace")
}

/// `check [--full] [--mutate-all] [--print-mutation-plan]`, each flag at most once.
#[cfg(unix)]
#[derive(Debug, Default, Eq, PartialEq)]
struct CheckOptions {
    full: bool,
    all: bool,
    print: bool,
}

#[cfg(unix)]
impl CheckOptions {
    fn parse(args: &[OsString]) -> Option<Self> {
        let (command, flags) = args.split_first()?;
        if command != "check" {
            return None;
        }
        let mut options = Self::default();
        for flag in flags {
            let slot = match flag.to_str()? {
                "--full" => &mut options.full,
                "--mutate-all" => &mut options.all,
                "--print-mutation-plan" => &mut options.print,
                _ => return None,
            };
            if *slot {
                return None;
            }
            *slot = true;
        }
        Some(options)
    }

    fn selection(&self) -> Selection {
        if self.all {
            Selection::All
        } else {
            Selection::Changed
        }
    }

    /// The gate's scope on the system `os`: on macOS and Windows always the native-only
    /// gate over its own platform files (#1612 point 19, #1662, #1663), whatever `--full`
    /// says.
    fn scope(&self, os: &str) -> quality::Scope {
        if matches!(os, "macos" | "windows") {
            quality::Scope::Native
        } else if self.full {
            quality::Scope::Full
        } else {
            quality::Scope::Ticket
        }
    }
}

#[cfg(unix)]
fn check(options: CheckOptions) -> io::Result<()> {
    let scope = options.scope(env::consts::OS);
    if options.print {
        return quality::plan(workspace_root(), options.selection(), scope);
    }
    if scope == quality::Scope::Native {
        // macOS: the source checks and the native-only gate, no more (#1612 point 19).
        source_checks()?;
        return quality::check(workspace_root(), options.selection(), scope);
    }
    fixtures::check(workspace_root())?;
    // No workspace tests here: the gate's coverage run is `cargo test --workspace
    // --locked` too, and its stage-timeout measurement, or with nothing to mutate its
    // load measurement, runs the suite once more built without coverage.
    source_checks()?;
    quality::probe(workspace_root())?;
    quality::tooling_probe(workspace_root())?;
    quality::check(workspace_root(), options.selection(), scope)
}

/// The Cargo steps of `cargo xtask test` before its workspace tests, which the gate
/// (`cargo xtask check`) runs too.
const SOURCE_STEPS: [&[&str]; 4] = [
    &["fmt", "--all", "--", "--check"],
    &[
        "clippy",
        "--workspace",
        "--all-targets",
        "--locked",
        "--",
        "-D",
        "warnings",
    ],
    // A build of the whole workspace gives xtask's tests every feature that
    // another package turns on, so only a build of xtask alone shows that
    // its own manifest turns on what they need (#1264).
    &["check", "-p", "xtask", "--tests", "--locked"],
    // Alone, the monitor's terminal interface builds its binary without
    // test hooks; workspace tests that follow in the same build rebuild
    // the hooked sibling in its place.
    &[
        "test",
        "-p",
        "climon2-monitor-tui",
        "--locked",
        "--test",
        "build",
    ],
];
/// `cargo xtask test`'s own run of the workspace tests, its last step. It runs every
/// test program even after one fails, so one run reports every failure (#1103).
const WORKSPACE_TESTS: &[&str] = &["test", "--workspace", "--locked", "--no-fail-fast"];

/// `cargo xtask test`'s runs of tests on macOS (#1612 point 18, #1662): what the checks
/// run there for a change that affects macOS, in the Release artifact, Platform, Smoke and
/// Scenarios jobs. Here the end-to-end tests run on the workspace's own build, unless
/// `CLIMON2_E2E_ARCHIVE` names an archive, so that build comes before them.
const MACOS_TESTS: &[&[&str]] = &[
    &[
        "test",
        "--locked",
        "-p",
        "climon2-platform",
        "-p",
        "climon2-launcher",
        "-p",
        "climon2-install",
        "--no-fail-fast",
    ],
    &[
        "test",
        "--locked",
        "-p",
        "climon2-core",
        "--test",
        "native_layout",
        "--no-fail-fast",
    ],
    &["test", "--workspace", "--locked", "--no-run"],
    &[
        "test",
        "--locked",
        "-p",
        "climon2-e2e",
        "--test",
        "smoke_macos",
        "--no-fail-fast",
    ],
    &[
        "test",
        "--locked",
        "-p",
        "climon2-e2e",
        "--test",
        "scenarios_macos",
        "--no-fail-fast",
    ],
];

/// `cargo xtask test`'s runs on Windows (#1612 point 18, #1663): what the checks run there
/// for a change that affects Windows, in the Windows dist, Platform, Smoke and Scenarios
/// jobs, the Platform job's lint first. The whole workspace does not build on Windows, so
/// its clippy and tests are not among them. Here the smoke test and the scenarios run on
/// this build's programs, unless `CLIMON2_E2E_ARCHIVE` names an archive, so test builds of
/// the packages that make them come first, as the Windows test job builds them.
const WINDOWS_TESTS: &[&[&str]] = &[
    &[
        "clippy",
        "--locked",
        "-p",
        "climon2-platform",
        "-p",
        "climon2-launcher",
        "-p",
        "climon2-install",
        "--all-targets",
        "--",
        "-D",
        "warnings",
    ],
    &[
        "test",
        "--locked",
        "-p",
        "xtask",
        "--bin",
        "xtask",
        "--no-fail-fast",
        "--",
        "pe::",
        "dist::",
    ],
    &[
        "test",
        "--locked",
        "-p",
        "xtask",
        "--test",
        "dist",
        "--test",
        "install",
        "--test",
        "workflows",
        "--no-fail-fast",
    ],
    &[
        "test",
        "--locked",
        "-p",
        "climon2-platform",
        "-p",
        "climon2-launcher",
        "-p",
        "climon2-install",
        "--no-fail-fast",
    ],
    &[
        "test",
        "--locked",
        "-p",
        "climon2-daemon",
        "--test",
        "windows",
        "--no-run",
    ],
    &[
        "test",
        "--locked",
        "-p",
        "climon2-client",
        "--test",
        "library_windows",
        "--no-run",
    ],
    &[
        "test",
        "--locked",
        "-p",
        "climon2-monitor-tui",
        "-p",
        "climon2-relay",
        "--no-run",
    ],
    &["build", "--locked", "-p", "climon2-second-release"],
    &[
        "test",
        "--locked",
        "-p",
        "climon2-cli",
        "--test",
        "smoke_windows",
        "--no-fail-fast",
    ],
    &[
        "test",
        "--locked",
        "-p",
        "climon2-cli",
        "--test",
        "scenarios_windows",
        "--test",
        "scenarios_windows_relays",
        "--no-fail-fast",
    ],
];

/// The test runs of `cargo xtask test` on the system `os`, or of `cargo xtask test
/// --workspace` where `workspace`: the whole workspace, except on macOS and Windows
/// without the flag.
fn test_runs(os: &str, workspace: bool) -> &'static [&'static [&'static str]] {
    const WHOLE: &[&[&str]] = &[WORKSPACE_TESTS];
    match (os, workspace) {
        ("macos", false) => MACOS_TESTS,
        ("windows", false) => WINDOWS_TESTS,
        _ => WHOLE,
    }
}

/// Whether `cargo xtask test` runs the workspace's source checks first: everywhere but on
/// Windows without `--workspace`, where the workspace's clippy cannot build and the
/// Platform job's own lint is among [`WINDOWS_TESTS`].
fn checks_sources(os: &str, workspace: bool) -> bool {
    os != "windows" || workspace
}

fn test(workspace: bool) -> io::Result<()> {
    let os = env::consts::OS;
    if checks_sources(os, workspace) {
        source_checks()?;
    }
    cargo_steps(test_runs(os, workspace))
}

/// What `cargo xtask test` checks before its workspace tests: ShellCheck,
/// then [`SOURCE_STEPS`].
fn source_checks() -> io::Result<()> {
    let root = workspace_root();
    quality::run(Command::new("shellcheck").arg(root.join("install.sh")))?;
    cargo_steps(&SOURCE_STEPS)
}

/// Runs each of `steps`, a Cargo command's arguments, in order.
fn cargo_steps(steps: &[&[&str]]) -> io::Result<()> {
    let root = workspace_root();
    for args in steps.iter().copied() {
        eprintln!("> cargo {}", args.join(" "));
        let status = Command::new(env!("CARGO"))
            .args(args)
            .current_dir(root)
            .status()?;
        if !status.success() {
            return Err(io::Error::other(format!(
                "cargo {} failed with {status}",
                args.join(" ")
            )));
        }
    }
    Ok(())
}

#[cfg(test)]
mod mutate_tests {
    use super::*;
    use mutation_slice::SLICES;
    use quality::Scope::{Host, Native};

    fn parse(args: &[&str]) -> Option<(Selection, quality::Scope)> {
        mutate_options(&args.iter().map(OsString::from).collect::<Vec<_>>())
    }

    #[test]
    fn mutate_takes_a_scope_then_one_selection() {
        assert_eq!(parse(&["mutate"]), Some((Selection::Changed, Host)));
        assert_eq!(
            parse(&["mutate", "--mutate-all"]),
            Some((Selection::All, Host))
        );
        assert_eq!(
            parse(&["mutate", "--native-only"]),
            Some((Selection::Changed, Native))
        );
        assert_eq!(
            parse(&["mutate", "--native-only", "--mutate-all"]),
            Some((Selection::All, Native))
        );
        for index in 0..SLICES {
            let text = index.to_string();
            let slice = Selection::Slice(Slice::parse(&text).unwrap());
            assert_eq!(
                parse(&["mutate", "--mutate-slice", &text]),
                Some((slice, Host))
            );
            assert_eq!(
                parse(&["mutate", "--native-only", "--mutate-slice", &text]),
                Some((slice, Native))
            );
        }
        for args in [
            &["mutate", "--mutate-slice"][..],
            &["mutate", "--mutate-slice", "10"],
            &["mutate", "--mutate-all", "--mutate-slice", "1"],
            &["mutate", "--mutate-slice", "1", "--native-only"],
            &["mutate", "--mutate-all", "--native-only"],
            &["mutate", "--native-only", "--native-only"],
            &["mutate", "--full"],
            &["check", "--mutate-all"],
        ] {
            assert_eq!(parse(args), None, "{args:?}");
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    /// Gate speed-up (owner decision, 2026-12-02): the gate runs the workspace tests in
    /// its coverage run, which is the same `cargo test` of the same suite, so it makes no
    /// run of its own of them first. `cargo xtask test` still ends with them.
    #[test]
    fn the_gate_leaves_the_workspace_tests_to_its_coverage_run() {
        let whole_workspace = |step: &[&str]| step[0] == "test" && step.contains(&"--workspace");
        assert!(!SOURCE_STEPS.iter().any(|step| whole_workspace(step)));
        assert!(whole_workspace(WORKSPACE_TESTS));
        if cfg!(target_os = "linux") {
            let mut covered = vec!["test"];
            covered.extend(quality::SUITE.iter().flat_map(|selection| selection.iter()));
            covered.extend(["--locked", "--no-fail-fast"]);
            assert_eq!(WORKSPACE_TESTS, covered);
        }
    }

    /// The packages `cargo test` arguments name with `-p`.
    fn packages<'a>(arguments: &[&'a str]) -> Vec<&'a str> {
        let mut named: Vec<_> = arguments
            .windows(2)
            .filter(|pair| pair[0] == "-p")
            .map(|pair| pair[1])
            .collect();
        named.sort_unstable();
        named
    }

    /// #1613 points 1 and 4: on macOS and Windows the gate covers and judges with what
    /// their Platform jobs run, each package on its own, and nothing else.
    #[test]
    fn the_platform_gate_runs_what_the_platform_jobs_run() {
        let mut gate: Vec<_> = quality::PLATFORM_SUITE
            .iter()
            .flat_map(|selection| packages(selection))
            .collect();
        gate.sort_unstable();
        assert_eq!(gate, packages(MACOS_TESTS[0]));
        let windows_platform = WINDOWS_TESTS
            .iter()
            .find(|run| run[0] == "test" && run.contains(&"climon2-platform"))
            .unwrap();
        assert_eq!(gate, packages(windows_platform));
        assert!(
            quality::PLATFORM_SUITE
                .iter()
                .all(|selection| packages(selection).len() == 1)
        );
    }

    #[test]
    fn test_takes_only_the_workspace_flag() {
        let parse =
            |args: &[&str]| test_options(&args.iter().map(OsString::from).collect::<Vec<_>>());
        assert_eq!(parse(&["test"]), Some(false));
        assert_eq!(parse(&["test", "--workspace"]), Some(true));
        for args in [
            &["test", "--full"][..],
            &["test", "--workspace", "--workspace"],
            &["check", "--workspace"],
            &["--workspace", "test"],
        ] {
            assert_eq!(parse(args), None, "{args:?}");
        }
    }

    /// #1612 point 18, #1662, #1663: `cargo xtask test` on a Mac or a Windows machine runs
    /// what CI runs there; with `--workspace`, and on Linux, it runs the whole workspace's
    /// tests.
    #[test]
    fn test_runs_the_whole_workspace_except_on_macos_and_windows_without_the_flag() {
        for (os, workspace) in [
            ("linux", false),
            ("linux", true),
            ("macos", true),
            ("windows", true),
        ] {
            assert_eq!(test_runs(os, workspace), [WORKSPACE_TESTS], "{os}");
        }
        assert_eq!(test_runs("macos", false), MACOS_TESTS);
        assert_eq!(test_runs("windows", false), WINDOWS_TESTS);
        // The end-to-end tests come after the builds they install from.
        for runs in [MACOS_TESTS, WINDOWS_TESTS] {
            let last_build = runs
                .iter()
                .rposition(|run| run.contains(&"--no-run") || run[0] == "build")
                .unwrap();
            let first_e2e = runs
                .iter()
                .position(|run| run.iter().any(|arg| arg.starts_with("smoke_")))
                .unwrap();
            assert!(last_build < first_e2e);
        }
    }

    /// Windows skips the workspace's source checks, whose clippy cannot build there,
    /// unless `--workspace` asks for the whole workspace; it lints the Platform job's
    /// packages first instead.
    #[test]
    fn only_windows_without_the_flag_skips_the_source_checks() {
        assert!(checks_sources("linux", false));
        assert!(checks_sources("macos", false));
        assert!(checks_sources("windows", true));
        assert!(!checks_sources("windows", false));
        assert_eq!(WINDOWS_TESTS[0][0], "clippy");
    }

    /// The command line of each macOS test step in check.yml: the jobs that run on
    /// macOS for a pull request, with the step's `$TESTS` taken from its job.
    fn ci_macos_tests() -> Vec<String> {
        let check = std::fs::read_to_string(workspace_root().join(".github/workflows/check.yml"))
            .unwrap()
            .replace("\r\n", "\n");
        let mut found = Vec::new();
        for name in [
            "linux-dist",
            "macos-platform",
            "macos-smoke",
            "macos-scenarios",
        ] {
            let body = check
                .split(&format!("\n  {name}:\n"))
                .nth(1)
                .unwrap_or_else(|| panic!("no job {name}"));
            let lines: Vec<_> = body
                .lines()
                .take_while(|line| line.is_empty() || line.starts_with("    "))
                .collect();
            let tests = lines
                .iter()
                .find_map(|line| line.trim().strip_prefix("TESTS: "))
                .unwrap_or_default();
            let commands = if name == "macos-scenarios" {
                // Its steps are the smoke job's, by anchor: its own command is the
                // smoke job's with its own `$TESTS`.
                vec!["cargo test --locked -p climon2-e2e --test \"$TESTS\" --no-fail-fast"]
            } else {
                lines
                    .iter()
                    .filter_map(|line| line.trim().strip_prefix("run: "))
                    .filter(|command| command.starts_with("cargo test"))
                    .filter(|command| {
                        // In the shared Unix steps only the macOS ones.
                        name != "linux-dist" || command.contains("native_layout")
                    })
                    .collect()
            };
            found.extend(
                commands
                    .into_iter()
                    .map(|command| command.replace("\"$TESTS\"", tests)),
            );
        }
        found
    }

    #[test]
    fn test_on_macos_runs_what_ci_runs_there() {
        let mut ci = ci_macos_tests();
        let mut here: Vec<_> = MACOS_TESTS
            .iter()
            .map(|run| format!("cargo {}", run.join(" ")))
            .collect();
        ci.sort();
        // CI's build before each archive test is the one build here.
        ci.dedup();
        here.sort();
        assert_eq!(ci, here);
    }

    /// The command line of each Windows test step in check.yml's jobs that run for a pull
    /// request that affects Windows, with `$TESTS` taken from its job.
    fn ci_windows_tests() -> Vec<String> {
        let check = std::fs::read_to_string(workspace_root().join(".github/workflows/check.yml"))
            .unwrap()
            .replace("\r\n", "\n");
        let mut found = Vec::new();
        for name in [
            "windows-dist",
            "windows-platform",
            "windows-smoke",
            "windows-scenarios",
        ] {
            let body = check
                .split(&format!("\n  {name}:\n"))
                .nth(1)
                .unwrap_or_else(|| panic!("no job {name}"));
            let lines: Vec<_> = body
                .lines()
                .take_while(|line| line.is_empty() || line.starts_with("    "))
                .collect();
            let tests = lines
                .iter()
                .find_map(|line| line.trim().strip_prefix("TESTS: "))
                .unwrap_or_default();
            // The scenarios job's steps are the smoke job's, by anchor.
            let steps = if name == "windows-scenarios" {
                let smoke = check.split("\n  windows-smoke:\n").nth(1).unwrap();
                smoke
                    .lines()
                    .take_while(|line| line.is_empty() || line.starts_with("    "))
                    .collect()
            } else {
                lines.clone()
            };
            found.extend(
                steps
                    .iter()
                    // A one-line `run:` or a line of a `run: |` block.
                    .map(|line| line.trim().trim_start_matches("run: "))
                    .filter(|command| {
                        command.starts_with("cargo test")
                            || command.starts_with("cargo clippy")
                            || command.starts_with("cargo build")
                    })
                    .map(|command| command.replace(" $TESTS", &format!(" {tests}"))),
            );
        }
        found
    }

    /// On Windows `cargo xtask test` runs every test, lint and build command CI's Windows
    /// pull request jobs run, and besides them only the test builds that stand in for the
    /// archive those jobs download.
    #[test]
    fn test_on_windows_runs_what_ci_runs_there() {
        let mut ci = ci_windows_tests();
        let mut here: Vec<_> = WINDOWS_TESTS
            .iter()
            .filter(|run| !run.contains(&"--no-run"))
            .map(|run| format!("cargo {}", run.join(" ")))
            .collect();
        ci.sort();
        // Both archive jobs build the second-release fixture; here it is built once.
        ci.dedup();
        here.sort();
        assert_eq!(ci, here);
    }

    fn parse(args: &[&str]) -> Option<CheckOptions> {
        CheckOptions::parse(&args.iter().map(OsString::from).collect::<Vec<_>>())
    }

    /// #1612 point 19: on macOS and Windows `check` is the native-only gate, whatever its
    /// flags.
    #[test]
    fn check_on_macos_and_windows_is_the_native_only_gate() {
        for args in [&["check"][..], &["check", "--full"]] {
            let options = parse(args).unwrap();
            assert_eq!(options.scope("macos"), quality::Scope::Native, "{args:?}");
            assert_eq!(options.scope("windows"), quality::Scope::Native, "{args:?}");
        }
        assert_eq!(
            parse(&["check"]).unwrap().scope("linux"),
            quality::Scope::Ticket
        );
        assert_eq!(
            parse(&["check", "--full"]).unwrap().scope("linux"),
            quality::Scope::Full
        );
    }

    #[test]
    fn check_takes_each_tier_flag_once_in_any_order() {
        assert_eq!(parse(&["check"]), Some(CheckOptions::default()));
        assert_eq!(
            parse(&["check", "--mutate-all", "--full"]),
            Some(CheckOptions {
                full: true,
                all: true,
                print: false,
            })
        );
        assert_eq!(
            parse(&["check", "--print-mutation-plan"]),
            Some(CheckOptions {
                full: false,
                all: false,
                print: true,
            })
        );
        assert_eq!(parse(&["check", "--full", "--full"]), None);
        assert_eq!(parse(&["check", "--fast"]), None);
        assert_eq!(parse(&["mutate", "--full"]), None);
    }
}
