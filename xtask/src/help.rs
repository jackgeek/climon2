//! `cargo xtask`'s help: an overview of every command that fits one screen, and a
//! details page for each command (`cargo xtask help <command>`).
use std::ffi::OsString;

/// One command of the dispatcher.
struct Command {
    name: &'static str,
    /// Each form's usage and one-line summary, as the overview lists them.
    forms: &'static [(&'static str, &'static str)],
    /// The details page's paragraphs.
    details: &'static [&'static str],
}

/// Commands listed under one heading of the overview.
struct Group {
    title: &'static str,
    commands: &'static [Command],
}

/// The overview's usage column: a longer usage puts its summary on the next line.
const USAGE_COLUMN: usize = 34;

const USAGE: &str = "\
Usage: cargo xtask <command> [<flag>...]
       cargo xtask help <command>";

const FOOTER: &str = "\n
Each command but clear-test-tmp runs, on Unix, in its own test directory in /tmp.
Windows builds no check, page-tests, tooling-probe or release-check.
Run cargo xtask help <command> for a command's details.";

const PLATFORM_MUTANTS: &str = "\
The gates fail when a mutant of a platform file (`.unix.rs`, `.linux.rs`, `.macos.rs`,
`.windows.rs`) is on a line no test reaches, as for a survivor; any other file's uncovered
mutants are skipped. A platform file is a runner's own by its suffix (Linux owns `.unix.rs`)
or its line in native-sources.txt.";

const GROUPS: &[Group] = &[
    Group {
        title: "Gates and tests",
        commands: &[
            Command {
                name: "check",
                forms: &[(
                    "check [--full] [--mutate-all] [--print-mutation-plan]",
                    "The ticket gate: test's checks, coverage, crapper, mutation",
                )],
                details: &[
                    "\
check runs test's checks, append-only fixtures, tooling proofs, coverage, crapper,
mutation-load measurement and mutation. It runs the workspace tests in its coverage run and
again, built without coverage, before it mutates, so it leaves out test's own run of them.",
                    "\
check is the ticket gate: 1 load round, then mutation of what changed since the merge base of
CLIMON2_MUTATION_BASE (default HEAD) and HEAD:
- the functions, consts and statics added or changed;
- the functions in the same file that name a changed struct, enum, const, static or type;
- for a changed import, the functions naming it;
- whole files: new files, and files with a changed glob import, item macro, trait signature,
  associated type or union, or an unparsable base.",
                    "\
One mutator run takes every file with a selected site, so the workspace baseline runs once;
each changed file's --file-lines are the lines holding its own selected sites (from mutator
--scan).",
                    "\
Flags:
- --full is the full gate, run before a feature branch merges to main with
  CLIMON2_MUTATION_BASE=origin/main: 5 load rounds, then mutation of whole files changed
  since that merge base.
- --mutate-all mutates every shipped file.
- --print-mutation-plan prints the selection and exits.",
                    "\
Each load round runs a workspace suite for every mutation worker at once (2 on Linux, 8
elsewhere) before mutating, even with nothing to mutate. Logs remain in target/flake-logs.",
                    PLATFORM_MUTANTS,
                    "\
On macOS check is the source checks and the native-only gate (mutate --native-only), and
nothing more, with or without --full. Windows builds no check.",
                ],
            },
            Command {
                name: "mutate",
                forms: &[(
                    "mutate [--native-only] [--mutate-all|--mutate-slice <0-9>]",
                    "Coverage, crapper and mutation of shipped source",
                )],
                details: &[
                    "\
mutate runs coverage, crapper and mutation checks on shipped source, mutating what check would
and also the functions a changed test names, or the whole file when it names none. It skips
check's load rounds.",
                    "\
Flags:
- --native-only excludes shared source; CI qualifies only host-exclusive implementations.
  On macOS and Windows mutate gates only with --native-only.
- --mutate-all mutates every shipped file.
- --mutate-slice <k> mutates the whole shipped files in slice k of 10, chosen by a hash of
  each file's path; main mutates the next slice on each squash-merge.",
                    PLATFORM_MUTANTS,
                    "\
On Windows it tests only what builds there, after the sentinel and a probe that a killed
process keeps its coverage.",
                ],
            },
            Command {
                name: "page-gate",
                forms: &[(
                    "page-gate",
                    "The gate of the page's logic and types, and its tests' clock",
                )],
                details: &[
                    "\
page-gate is the part of check and mutate that covers the web monitor's page: the TypeScript
under crates/climon2-web/page/src, but the drawing files that page/drawing.txt lists. It runs
the page's unit tests with coverage and fails on a CRAP score above the limit or a mutant
that survives. It mutates all the logic each time, on every runner that gates shared source.",
                    "\
Before that, ESLint reads the page's unit tests and the page tests, and fails on a real clock
or timer in one. Then TypeScript checks the types of the page, its unit tests, its build.ts
and the page tests, strictly. ESLint also fails on a comment in any of them that turns this
check off: @ts-ignore, @ts-expect-error or @ts-nocheck.",
                    "\
Each part first proves, on a fixture, that it refuses what it should. The command needs
setup-quality, and the network the first time, for StrykerJS, ESLint and
TypeScript.",
                ],
            },
            Command {
                name: "test",
                forms: &[(
                    "test [--workspace]",
                    "ShellCheck, fmt, clippy and the workspace tests",
                )],
                details: &[
                    "\
test runs ShellCheck, then fmt, clippy and workspace tests, including packaged acceptance and
the platform_files test of where platform code lives. Before the workspace tests it checks
that xtask's tests compile in a build of xtask alone, and runs the monitor terminal
interface's build test alone, against its plain binary.",
                    "\
- On macOS it runs, after the same checks, what CI runs there: the climon2-platform package,
  the launcher's and the installer's tests, the native layout test, and the smoke test and
  platform scenarios (on CLIMON2_E2E_ARCHIVE where set).
- On Windows it runs what CI runs there and no workspace checks: the Platform job's lint and
  tests, the dist's tests, and the smoke test and platform scenarios (on CLIMON2_E2E_ARCHIVE
  where set).
- test --workspace runs the whole workspace's tests on every system, as main's full runs do.",
                ],
            },
            Command {
                name: "page-tests",
                forms: &[(
                    "page-tests [<playwright argument>...]",
                    "Test the web monitor's page in real browsers",
                )],
                details: &[
                    "\
page-tests builds the programs with their test hooks and runs the Playwright tests of
crates/climon2-e2e/browser against the page that c2 web serves, in Chromium, Firefox and
WebKit. The first run downloads Node, Playwright and the browsers, pinned in
pins/page-tests.txt, into target/page-tools.",
                    "\
Arguments go to `playwright test`: page-tests --project chromium runs one browser,
page-tests -g clock the tests whose title matches.",
                    "It runs on x86_64 GNU/Linux only. Windows builds no page-tests.",
                ],
            },
            Command {
                name: "page-smoke",
                forms: &[(
                    "page-smoke --archive <zip>",
                    "Test the Windows web monitor in Chromium",
                )],
                details: &[
                    "\
page-smoke installs a Windows release zip into a folder of its own and runs the tests of
crates/climon2-e2e/browser/tests that have @windows in their title against it, in Chromium.
It downloads the tools as page-tests does, and builds the harness's own.",
                    "It runs on x86_64 Windows only.",
                ],
            },
            Command {
                name: "page-build",
                forms: &[(
                    "page-build <dir> [--same-as <dir>]",
                    "Build the web monitor's page and compare it",
                )],
                details: &["\
page-build builds the page as climon2-web's build does, on any system that builds it, and
leaves the files the web monitor serves in <dir>, which it replaces. With --same-as it fails
unless the other folder holds the same files byte for byte, and names each that differs."],
            },
        ],
    },
    Group {
        title: "Quality tools",
        commands: &[
            Command {
                name: "setup-quality",
                forms: &[("setup-quality", "Install the pinned quality tools")],
                details: &[
                    "setup-quality installs the pinned Python quality tools and cargo-llvm-cov.",
                ],
            },
            Command {
                name: "mutation-probe",
                forms: &[(
                    "mutation-probe",
                    "Prove the mutator kills and spares as it should",
                )],
                details: &["\
mutation-probe runs the sentinel, whose one checked mutant must be killed and one unchecked
mutant survive, then checks real-binary worker isolation."],
            },
            Command {
                name: "tooling-probe",
                forms: &[(
                    "tooling-probe",
                    "Prove coverage, complexity and mutation gates",
                )],
                details: &["\
tooling-probe proves staged coverage, complexity counting and covered mutation gates.
Windows builds no tooling-probe."],
            },
            Command {
                name: "uncovered-platform-mutants",
                forms: &[(
                    "uncovered-platform-mutants",
                    "List platform-file mutants no test reaches",
                )],
                details: &["\
uncovered-platform-mutants is a worklist: it measures coverage of `cargo test -p
climon2-platform` alone and prints every mutant of this system's own platform files, those
its suffix names, that no test reaches. It leaves out the launcher's and the installer's
files, which keep their own tests. It fails nothing it finds."],
            },
            Command {
                name: "fixtures-check",
                forms: &[(
                    "fixtures-check",
                    "Refuse edits to existing metadata goldens",
                )],
                details: &["\
fixtures-check refuses any historical or uncommitted edit/deletion of an existing metadata
golden."],
            },
        ],
    },
    Group {
        title: "Release",
        commands: &[
            Command {
                name: "dist",
                forms: &[("dist", "Build verified release artifacts in target/dist")],
                details: &["\
dist builds verified universal macOS release artifacts (arm64 host), x86_64 GNU/Linux
artifacts or the x86_64 Windows zip in target/dist. Cross-architecture execution of the same
final archive is enforced in CI."],
            },
            Command {
                name: "install",
                forms: &[(
                    "install [--dir <directory>]",
                    "Build production artifacts and install them",
                )],
                details: &["\
install builds verified production artifacts and runs their installer (optional --dir) on
every dist host; it leaves PATH and shell start-up files alone and prints the PATH entry to
add."],
            },
            Command {
                name: "release-check",
                forms: &[("release-check", "Prove per-package releases are sound")],
                details: &["\
release-check proves per-package releases exclude hooks and preserve test binaries.
Windows builds no release-check."],
            },
            Command {
                name: "measure",
                forms: &[(
                    "measure --archive <archive> --out <directory> [<flag>...]",
                    "Run the PERF-01 matrix on a candidate archive",
                )],
                details: &["\
measure runs the PERF-01 matrix on an exact candidate archive (climon2-measure; see its
README): a missed target is a failed Measure case in the report, not a failed command.
--with-browser also measures the web monitor's page in Chromium, with the page tests' tools."],
            },
            Command {
                name: "release-timing",
                forms: &[(
                    "release-timing --archive <archive>",
                    "Check real-time bounds on a release archive",
                )],
                details: &[
                    "\
release-timing runs, against an exact release archive, each scenario of this system that holds
a real-time bound only a release archive can show, and fails unless every bound holds
(xtask/src/release_timing/bounds.rs).",
                    "It reads the real clock: run it only on a quiet machine.",
                ],
            },
            Command {
                name: "qualify",
                forms: &[
                    ("qualify run ...", "Write this platform's evidence records"),
                    ("qualify verdict ...", "Judge every platform's records"),
                    (
                        "qualify candidate ...",
                        "Name a final tag's latest release candidate",
                    ),
                ],
                details: &[
                    "\
qualify run --platform <linux-x86_64|macos-arm64|macos-x86_64|windows-x86_64>
    --archive <archive> --out <directory> [--measure <directory>] [--manual <file>]
    [--provenance <text>] [--candidate <version> --candidate-sha256 <sha256>]
  writes one platform's evidence records (#122) for every acceptance-matrix case on this
  native host, from the packaged tests against the exact candidate archive, every workspace
  test, the platform's Measure reports and the manual records; a failed case is a record, not
  a failure.",
                    "\
qualify verdict --evidence <directory> --out <directory> [--dispositions <file>] [--tag <tag>]
  judges every platform's records with the owner's recorded dispositions and fails unless the
  release may be published; --tag of a release candidate publishes without the Windows
  manual checklist.",
                    "\
qualify candidate --tag <tag> --releases <file>
  names a final tag's latest release candidate, whose checklist records count, and fails
  unless the tag differs from it only in the version stamp and qualification/.",
                ],
            },
        ],
    },
    Group {
        title: "Housekeeping",
        commands: &[
            Command {
                name: "clear-test-tmp",
                forms: &[(
                    "clear-test-tmp",
                    "Remove what test runs left in temporary folders",
                )],
                details: &[
                    "\
clear-test-tmp removes what test runs left in this account's temporary folders and is not in
use: /tmp and $TMPDIR on Unix, %TEMP% and the stale %LOCALAPPDATA%\\c2t test folders on
Windows.",
                    "\
Each command but clear-test-tmp runs, on Unix, with its own test directory in /tmp, named to
its tests in CLIMON2_TEST_TMP and TMPDIR, and removes it when it ends, however its tests
ended.",
                ],
            },
            Command {
                name: "help",
                forms: &[(
                    "help [<command>]",
                    "This overview, or one command's details",
                )],
                details: &["\
help prints this overview, as do cargo xtask with no arguments and cargo xtask --help.
help <command> prints that command's details."],
            },
        ],
    },
];

/// The page `args` ask for: `Ok` for the overview or a command's details, `Err` for
/// help on a command there is none of; `None` when they ask for no help.
pub(crate) fn request(args: &[OsString]) -> Option<Result<String, String>> {
    match args {
        [] => Some(Ok(overview())),
        [flag] => asks_for_the_overview(flag).then(|| Ok(overview())),
        [command, name] => (command == "help").then(|| command_page(name)),
        _ => None,
    }
}

fn asks_for_the_overview(flag: &OsString) -> bool {
    flag == "--help" || flag == "help"
}

/// `help <name>`: the command's details, or the error that there is no such command.
fn command_page(name: &OsString) -> Result<String, String> {
    name.to_str().and_then(details).ok_or_else(|| {
        format!(
            "xtask: error: unknown command {}\n\n{}",
            name.to_string_lossy(),
            overview()
        )
    })
}

/// Every command with its flags and a one-line summary, in groups.
pub(crate) fn overview() -> String {
    let mut text = String::from(USAGE);
    for group in GROUPS {
        text.push_str("\n\n");
        text.push_str(group.title);
        for command in group.commands {
            for (usage, summary) in command.forms {
                text.push_str(&form_line(usage, summary));
            }
        }
    }
    text + FOOTER
}

fn form_line(usage: &str, summary: &str) -> String {
    if usage.len() <= USAGE_COLUMN {
        format!("\n  {usage:<USAGE_COLUMN$}  {summary}")
    } else {
        format!("\n  {usage}\n  {:USAGE_COLUMN$}  {summary}", "")
    }
}

/// `name`'s details page: its usage, then its paragraphs.
fn details(name: &str) -> Option<String> {
    let command = GROUPS
        .iter()
        .flat_map(|group| group.commands)
        .find(|command| command.name == name)?;
    let usages: Vec<_> = command.forms.iter().map(|(usage, _)| *usage).collect();
    Some(format!(
        "Usage: cargo xtask {}\n\n{}",
        usages.join("\n       cargo xtask "),
        command.details.join("\n\n")
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    fn page(args: &[&str]) -> Option<Result<String, String>> {
        request(&args.iter().map(OsString::from).collect::<Vec<_>>())
    }

    /// Each command the dispatcher in main.rs compares its first argument with.
    fn dispatched() -> BTreeSet<&'static str> {
        let source = include_str!("main.rs");
        let dispatcher = &source[source.find("fn main()").unwrap()..];
        let dispatcher = &dispatcher[..dispatcher.find("#[cfg(test)]").unwrap()];
        let mut names = BTreeSet::new();
        for line in dispatcher.lines() {
            for operator in ["== [\"", "== \"", "!= \""] {
                for (at, _) in line.match_indices(operator) {
                    let left = line[..at]
                        .trim_end()
                        .rsplit([' ', '(', '|'])
                        .next()
                        .unwrap();
                    let name = line[at + operator.len()..].split('"').next().unwrap();
                    if (left.contains("command") || left.starts_with("args"))
                        && !name.starts_with('-')
                    {
                        names.insert(name);
                    }
                }
            }
        }
        names
    }

    fn names() -> BTreeSet<&'static str> {
        GROUPS
            .iter()
            .flat_map(|group| group.commands)
            .map(|command| command.name)
            .collect()
    }

    #[test]
    fn every_dispatched_command_is_in_the_overview_with_a_details_page() {
        let mut dispatched = dispatched();
        assert!(dispatched.len() >= 15, "{dispatched:?}");
        dispatched.insert("help");
        assert_eq!(dispatched, names());
        let overview = overview();
        for name in names() {
            assert!(
                overview.contains(&format!("\n  {name} "))
                    || overview.contains(&format!("\n  {name}\n")),
                "{name} is not in the overview"
            );
            let page = details(name).unwrap();
            assert!(
                page.starts_with(&format!("Usage: cargo xtask {name}")),
                "{page}"
            );
        }
    }

    #[test]
    fn the_qualify_page_names_every_subcommand_and_flag_qualify_accepts() {
        let overview = overview();
        let page = details("qualify").unwrap();
        for form in crate::qualify::USAGE.split(" | ") {
            let subcommand: Vec<_> = form.split(' ').take(2).collect();
            let subcommand = subcommand.join(" ");
            assert!(
                overview.contains(&format!("\n  {subcommand} ...")),
                "{subcommand}"
            );
            for flag in form
                .split([' ', '[', ']'])
                .filter(|word| word.starts_with("--"))
            {
                assert!(page.contains(flag), "{flag}");
            }
        }
    }

    #[test]
    fn the_overview_fits_a_screen_and_every_line_fits_100_columns() {
        let overview = overview();
        assert!(overview.lines().count() <= 40, "{overview}");
        let mut pages = vec![overview];
        pages.extend(names().into_iter().map(|name| details(name).unwrap()));
        pages.push(page(&["help", "nothing"]).unwrap().unwrap_err());
        for page in pages {
            for line in page.lines() {
                assert!(line.chars().count() < 100, "{line}");
            }
        }
    }

    #[test]
    fn help_takes_no_arguments_help_or_a_command_name() {
        assert_eq!(page(&[]), Some(Ok(overview())));
        assert_eq!(page(&["--help"]), Some(Ok(overview())));
        assert_eq!(page(&["help"]), Some(Ok(overview())));
        assert_eq!(page(&["help", "dist"]), Some(Ok(details("dist").unwrap())));
        assert_eq!(
            page(&["help", "nothing"]),
            Some(Err(format!(
                "xtask: error: unknown command nothing\n\n{}",
                overview()
            )))
        );
        for args in [
            &["dist"][..],
            &["dist", "--help"],
            &["help", "dist", "more"],
            &["--help", "dist"],
            &["helps", "dist"],
        ] {
            assert_eq!(page(args), None, "{args:?}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn help_on_a_name_that_is_not_unicode_is_an_error() {
        use std::os::unix::ffi::OsStringExt;
        let name = OsString::from_vec(vec![0xff]);
        let answer = request(&[OsString::from("help"), name]).unwrap();
        assert!(
            answer
                .unwrap_err()
                .starts_with("xtask: error: unknown command \u{fffd}\n\n")
        );
    }

    #[test]
    fn a_details_page_is_its_usage_then_its_paragraphs() {
        assert_eq!(
            details("release-timing").unwrap(),
            "\
Usage: cargo xtask release-timing --archive <archive>

release-timing runs, against an exact release archive, each scenario of this system that holds
a real-time bound only a release archive can show, and fails unless every bound holds
(xtask/src/release_timing/bounds.rs).

It reads the real clock: run it only on a quiet machine."
        );
        assert!(details("qualify").unwrap().starts_with(
            "\
Usage: cargo xtask qualify run ...
       cargo xtask qualify verdict ...
       cargo xtask qualify candidate ...

qualify run --platform"
        ));
        assert_eq!(details("nothing"), None);
    }

    #[test]
    fn the_overview_lists_each_form_beside_its_summary() {
        assert_eq!(overview(), include_str!("help/overview.txt").trim_end());
    }
}
