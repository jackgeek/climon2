//! The types of the web monitor's TypeScript (#1927). Bun builds the page and
//! runs its tests without looking at a type, so TypeScript's own compiler
//! checks them here, strictly, and writes nothing. Each part is checked as
//! where it runs has it: the page has a browser and nothing of Bun, and
//! `build.ts` has Bun and no document. `tools/page-gate/types` holds the
//! configurations.
use super::faults::{Fault, listed, marked, prove};
use std::{
    io,
    path::Path,
    process::{Command, Output},
    thread,
};

/// The parts: each one's configuration, and the folder or file it reads.
pub(super) const PARTS: [(&str, &str); 4] = [
    ("page.json", "crates/climon2-web/page/src"),
    ("unit-tests.json", "crates/climon2-web/page/tests"),
    ("build.json", "crates/climon2-web/page/build.ts"),
    ("page-tests.json", "crates/climon2-e2e/browser"),
];
/// A type error in each part, in the folders of the real ones.
pub(super) const FIXTURE: &str = "xtask/tests/fixtures/page-types";

/// Fails if a type of the tree is wrong, and unless the compiler first finds
/// each error of the fixture and no other. `root` holds the fixture.
/// `proof` and `tree` are the fixture and the tree laid out beside their
/// packages and the configurations, and `compiler` runs in a folder.
pub(super) fn check(
    root: &Path,
    proof: &Path,
    tree: &Path,
    compiler: impl Fn(&Path) -> Command,
) -> io::Result<()> {
    let marked = marked(&root.join(FIXTURE), &["crates"])?;
    // The packages' own declarations are checked with the tree.
    let of_fixture = |folder: &Path| {
        let mut command = compiler(folder);
        command.arg("--skipLibCheck");
        command
    };
    prove(FIXTURE, &marked, &faults(proof, of_fixture)?)?;
    eprintln!("Verified that TypeScript finds a type error in each part of the page's code.");
    let found = faults(tree, compiler)?;
    if found.is_empty() {
        eprintln!("The web monitor's page: its types are right.");
        return Ok(());
    }
    Err(io::Error::other(format!(
        "the web monitor's page: its types are wrong:\n{}",
        listed(&found)
    )))
}

/// The type errors of every part that `tree` has, in order, each once: a
/// part also reads what it imports of another. The parts are checked at the
/// same time.
fn faults(tree: &Path, compiler: impl Fn(&Path) -> Command) -> io::Result<Vec<Fault>> {
    // The page has no unit tests until it has logic.
    let present = PARTS.iter().filter(|(_, reads)| tree.join(reads).exists());
    let commands = present.map(|(configuration, _)| {
        let mut command = compiler(tree);
        command.args(["--pretty", "false", "--project", configuration]);
        command
    });
    let commands: Vec<_> = commands.collect();
    let reports: Vec<_> = thread::scope(|scope| {
        let start = |mut command: Command| scope.spawn(move || command.output());
        let running: Vec<_> = commands.into_iter().map(start).collect();
        let ended = running.into_iter().map(|run| run.join());
        ended.collect()
    });
    let mut faults = Vec::new();
    for report in reports {
        let report = report.map_err(|_| io::Error::other("a type check panicked"))??;
        faults.extend(reported(&report)?);
    }
    faults.sort();
    faults.dedup();
    Ok(faults)
}

/// The errors of one run of the compiler. A run that failed and named none
/// checked nothing.
fn reported(report: &Output) -> io::Result<Vec<Fault>> {
    let printed = String::from_utf8_lossy(&report.stdout);
    let faults: Vec<_> = printed.lines().filter_map(error).collect();
    if report.status.success() != faults.is_empty() {
        return Err(io::Error::other(format!(
            "TypeScript failed with {}: {printed}{}",
            report.status,
            String::from_utf8_lossy(&report.stderr)
        )));
    }
    Ok(faults)
}

/// The error that `line` of the compiler's output starts, as
/// `a.ts(7,3): error TS2322: Type ...`. An indented line explains the one
/// before it.
fn error(line: &str) -> Option<Fault> {
    let (place, error) = line.split_once("): error ")?;
    let (file, position) = place.rsplit_once('(')?;
    let (row, _) = position.split_once(',')?;
    let (rule, message) = error.split_once(": ")?;
    Some(Fault {
        file: file.into(),
        line: row.parse().ok()?,
        rule: rule.to_owned(),
        message: message.to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// #1927: a type error in each part, so the proof shows that each part is
    /// read.
    #[test]
    fn the_fixture_marks_an_error_in_every_part() {
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join(FIXTURE);
        let marked = marked(&fixture, &["crates"]).unwrap();
        for (_, reads) in PARTS {
            assert!(
                marked.iter().any(|fault| fault.file.starts_with(reads)),
                "{reads}"
            );
        }
    }

    /// The page tests run on the Playwright and the axe-core of
    /// `pins/page-tests.txt`, and the page's build on the Bun of `pins/bun.txt`: the types are theirs.
    #[test]
    fn the_types_are_those_of_the_pinned_versions() {
        let packages = include_str!("../../../tools/page-gate/package.json");
        let packages: serde_json::Value = serde_json::from_str(packages).unwrap();
        let version = |name: &str| packages["dependencies"][name].as_str().unwrap().to_owned();
        let tests = include_str!("../../../pins/page-tests.txt");
        let archive = format!("/test-{}.tgz ", version("@playwright/test"));
        assert!(tests.contains(&archive), "{archive}");
        let engine = format!("/axe-core-{}.tgz ", version("axe-core"));
        assert!(tests.contains(&engine), "{engine}");
        let node = version("@types/node");
        let major = node.split('.').next().unwrap();
        assert!(tests.contains(&format!("/node-v{major}.")), "{node}");
        let bun = format!("version {}", version("bun-types"));
        assert!(
            super::super::BUN_PIN.lines().any(|line| line == bun),
            "{bun}"
        );
    }

    #[cfg(unix)]
    mod with_a_stand_in {
        use super::*;
        use std::{fs, os::unix::process::ExitStatusExt, process::ExitStatus};

        fn output(code: i32, printed: &str) -> Output {
            Output {
                status: ExitStatus::from_raw(code << 8),
                stdout: printed.into(),
                stderr: b"why".to_vec(),
            }
        }

        #[test]
        fn each_error_is_a_fault_at_its_line() {
            let printed = "a(b).ts(7,3): error TS2322: Type 'number': no.\n  \
                           Because (1,2): of this.\nb.ts(12,1): error TS7006: Implicit.\n";
            assert_eq!(
                listed(&reported(&output(2, printed)).unwrap()),
                "a(b).ts:7 TS2322: Type 'number': no.\nb.ts:12 TS7006: Implicit."
            );
            assert_eq!(reported(&output(0, "")).unwrap(), []);
        }

        #[test]
        fn a_run_that_checked_nothing_is_no_pass() {
            for (code, printed) in [
                (1, ""),
                (2, "error TS18003: No inputs were found."),
                (0, "a.ts(7,3): error TS2322: Type."),
            ] {
                let error = reported(&output(code, printed)).unwrap_err().to_string();
                assert!(error.contains(printed) && error.contains("why"), "{error}");
            }
        }

        /// The gate fails when the compiler finds an error in the tree, and
        /// names it once, whichever parts read it. The stand-in for the
        /// compiler prints what the folder it runs in holds.
        #[test]
        fn an_error_in_the_tree_fails_the_check() {
            let root = tempfile::tempdir().unwrap();
            let [proof, tree] = ["proof", "tree"].map(|name| root.path().join(name));
            let page = "crates/climon2-web/page/src";
            let fixture = root.path().join(FIXTURE).join(page);
            for folder in [&fixture, &proof.join(page), &tree.join(page)] {
                fs::create_dir_all(folder).unwrap();
            }
            fs::create_dir_all(tree.join("crates/climon2-web/page/tests")).unwrap();
            fs::write(fixture.join("a.ts"), "x; // fault: TS1\n").unwrap();
            let error = format!("{page}/a.ts(1,1): error TS1: no\n");
            fs::write(proof.join("errors"), &error).unwrap();
            let checked = |errors: &str| {
                fs::write(tree.join("errors"), errors).unwrap();
                check(root.path(), &proof, &tree, |folder| {
                    let mut command = Command::new("sh");
                    command.current_dir(folder);
                    // The arguments that the check adds go unread.
                    command.args(["-c", "cat errors; test ! -s errors", "sh"]);
                    command
                })
            };
            checked("").unwrap();
            let refused = checked(&error).unwrap_err().to_string();
            let named = format!("{page}/a.ts:1 TS1: no");
            assert_eq!(refused.matches(&named).count(), 1, "{refused}");
        }
    }
}
