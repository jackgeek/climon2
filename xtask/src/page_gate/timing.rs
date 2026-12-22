//! The test timing rules of `AGENTS.md` ("Tests use no real timers") for the
//! web monitor's TypeScript tests, as `cargo test -p xtask --test
//! test_timing` holds the Rust tests to them. ESLint reads the page's unit
//! tests and the Page tests with their harness;
//! `tools/page-gate/eslint.config.js` holds the rules. There is no list of
//! allowed faults, and no comment turns a rule off.
use serde_json::Value;
use std::{
    fs, io,
    path::{Path, PathBuf},
    process::{Command, Output},
};

/// The Page tests, their harness and Playwright's configuration.
const PAGE_TESTS: &str = "crates/climon2-e2e/browser";
/// The page's unit tests. The folder comes with the page's first logic.
const UNIT_TESTS: &str = "crates/climon2-web/page/tests";
/// Test code with every kind of fault, in the folders of the real tests.
const FIXTURE: &str = "xtask/tests/fixtures/page-timing";
/// What a comment of the fixture names its line's faults after.
const MARK: &str = "fault: ";
/// ESLint's status when it could not read the tests or its own rules.
const BROKEN: i32 = 2;

/// A fault: where it is, its rule's name, and what the rule says.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
struct Fault {
    file: PathBuf,
    line: u64,
    rule: String,
    message: String,
}

/// Fails if a test of the page uses real time, and unless ESLint first finds
/// each fault of the fixture and no other. `eslint` runs it in a folder with
/// the gate's rules.
pub(super) fn check(root: &Path, eslint: impl Fn(&Path) -> Command) -> io::Result<()> {
    let fixture = root.join(FIXTURE);
    prove(&marked(&fixture)?, &faults(&fixture, &eslint)?)?;
    let found = faults(root, &eslint)?;
    if found.is_empty() {
        eprintln!("The web monitor's page: its tests use no real time.");
        return Ok(());
    }
    Err(io::Error::other(format!(
        "the web monitor's page: its tests use real time:\n{}",
        listed(&found)
    )))
}

fn listed(faults: &[Fault]) -> String {
    let line = |fault: &Fault| {
        let file = fault.file.display();
        format!("{file}:{} {}: {}", fault.line, fault.rule, fault.message)
    };
    faults.iter().map(line).collect::<Vec<_>>().join("\n")
}

/// Fails unless `found` has the faults that the fixture's comments name, at
/// their lines, and no other.
fn prove(marked: &[Fault], found: &[Fault]) -> io::Result<()> {
    let places = |faults: &[Fault]| {
        let place = |fault: &Fault| (fault.file.clone(), fault.line, fault.rule.clone());
        let mut places: Vec<_> = faults.iter().map(place).collect();
        places.sort();
        places
    };
    if !marked.is_empty() && places(marked) == places(found) {
        eprintln!("Verified that ESLint finds each kind of real time in a test.");
        return Ok(());
    }
    Err(io::Error::other(format!(
        "ESLint's rules prove nothing: the comments of {FIXTURE} name\n{}\nand it found\n{}",
        listed(marked),
        listed(found)
    )))
}

/// The faults that the comments of the fixture name, each at its own line.
fn marked(fixture: &Path) -> io::Result<Vec<Fault>> {
    let mut files = Vec::new();
    for folder in [PAGE_TESTS, UNIT_TESTS] {
        super::scripts(fixture, Path::new(folder), &mut files)?;
    }
    let mut faults = Vec::new();
    for file in files {
        let text = fs::read_to_string(fixture.join(&file))?;
        for (line, text) in (1..).zip(text.lines()) {
            let rules = text.split_once(MARK).map_or("", |(_, rules)| rules);
            faults.extend(
                rules
                    .split(' ')
                    .filter(|rule| !rule.is_empty())
                    .map(|rule| Fault {
                        file: file.clone(),
                        line,
                        rule: rule.to_owned(),
                        message: String::new(),
                    }),
            );
        }
    }
    Ok(faults)
}

/// What ESLint finds in the tests of the page below `root`.
fn faults(root: &Path, eslint: impl Fn(&Path) -> Command) -> io::Result<Vec<Fault>> {
    // ESLint fails if a folder it is given is missing or has no script.
    let unit_tests = Some(UNIT_TESTS).filter(|folder| root.join(folder).exists());
    let report = eslint(root)
        .args(["--format", "json", PAGE_TESTS])
        .args(unit_tests)
        .output()?;
    reported(root, &report)
}

/// The faults of ESLint's `report`, by path below `root`. A warning is one
/// too: it is a comment that tries to turn a rule off.
fn reported(root: &Path, report: &Output) -> io::Result<Vec<Fault>> {
    let malformed = || {
        let printed = String::from_utf8_lossy(&report.stderr);
        io::Error::other(format!("ESLint failed with {}: {printed}", report.status))
    };
    if report.status.code().is_none_or(|code| code >= BROKEN) {
        return Err(malformed());
    }
    let files: Vec<Value> = serde_json::from_slice(&report.stdout).map_err(|_| malformed())?;
    let mut faults = Vec::new();
    for file in &files {
        let path = Path::new(file["filePath"].as_str().ok_or_else(malformed)?);
        for message in file["messages"].as_array().ok_or_else(malformed)? {
            let (rule, text) = named(message);
            faults.push(Fault {
                file: path.strip_prefix(root).unwrap_or(path).to_owned(),
                line: message["line"].as_u64().unwrap_or(0),
                rule: rule.to_owned(),
                message: text.to_owned(),
            });
        }
    }
    Ok(faults)
}

/// The rule that `message` is of, and what it says. A rule of our own is an
/// option of `no-restricted-syntax` and starts its message with its name.
/// What is of no rule, such as a script that does not parse, is ESLint's.
fn named(message: &Value) -> (&str, &str) {
    let text = message["message"].as_str().unwrap_or("");
    match message["ruleId"].as_str() {
        Some("no-restricted-syntax") => text.split_once(": ").unwrap_or(("", text)),
        Some(rule) => (rule, text),
        None => ("eslint", text),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn fault(line: u64, rule: &str) -> Fault {
        Fault {
            file: "a.ts".into(),
            line,
            rule: rule.into(),
            message: "what to do".into(),
        }
    }

    /// The table of #1449: each of its kinds is among the fixture's faults,
    /// which the gate requires ESLint to find.
    #[test]
    fn the_fixture_marks_a_fault_of_every_kind() {
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join(FIXTURE);
        let marked = marked(&fixture).unwrap();
        let of = |file: &str| {
            let faults = marked.iter().filter(|fault| fault.file.ends_with(file));
            let mut rules: Vec<_> = faults.map(|fault| fault.rule.as_str()).collect();
            rules.sort_unstable();
            rules.dedup();
            rules
        };
        assert_eq!(
            of("faults.spec.ts"),
            [
                "chosen-limit",
                "eslint",
                "playwright/no-networkidle",
                "playwright/no-slowed-test",
                "playwright/no-wait-for-timeout",
                "real-clock",
                "real-page",
                "sleep",
            ]
        );
        assert_eq!(
            of("faults.test.ts"),
            ["chosen-limit", "real-clock", "sleep"]
        );
        assert_eq!(of("short.config.ts"), ["short-limit"]);
        assert_eq!(of("default.config.ts"), ["short-limit"]);
    }

    #[test]
    fn a_proof_needs_each_marked_fault_at_its_line_and_no_other() {
        let marked = [fault(1, "sleep"), fault(2, "real-clock")];
        let mut found = [fault(2, "real-clock"), fault(1, "sleep")];
        found[0].message = "another text".into();
        prove(&marked, &found).unwrap();
        for wrong in [
            vec![],
            vec![fault(1, "sleep")],
            vec![fault(1, "sleep"), fault(3, "real-clock")],
            vec![fault(1, "sleep"), fault(2, "sleep")],
            [&found[..], &[fault(4, "sleep")]].concat(),
        ] {
            let error = prove(&marked, &wrong).unwrap_err().to_string();
            assert!(error.contains("a.ts:2 real-clock"), "{error}");
        }
        assert!(prove(&[], &[]).is_err(), "a fixture with no fault");
    }

    #[cfg(unix)]
    mod with_a_stand_in {
        use super::*;
        use std::{cell::Cell, os::unix::process::ExitStatusExt, process::ExitStatus};

        fn output(code: i32, printed: &str) -> Output {
            Output {
                status: ExitStatus::from_raw(code << 8),
                stdout: printed.into(),
                stderr: b"why".to_vec(),
            }
        }

        #[test]
        fn each_message_of_the_report_is_a_fault_named_by_its_rule() {
            let message =
                |rule: Value, text: &str| json!({ "ruleId": rule, "line": 7, "message": text });
            let report = json!([
                { "filePath": "/w/a.ts", "messages": [
                    message("no-restricted-syntax".into(), "sleep: wait: move"),
                    message("playwright/no-wait-for-timeout".into(), "Unexpected: use"),
                    message(Value::Null, "Parsing error"),
                ] },
                { "filePath": "/w/b.ts", "messages": [] },
            ]);
            let faults = reported(Path::new("/w"), &output(1, &report.to_string())).unwrap();
            assert_eq!(
                listed(&faults),
                "a.ts:7 sleep: wait: move\n\
                 a.ts:7 playwright/no-wait-for-timeout: Unexpected: use\n\
                 a.ts:7 eslint: Parsing error"
            );
        }

        #[test]
        fn a_run_of_eslint_that_judged_nothing_is_no_pass() {
            for (code, printed) in [(2, "[]"), (0, ""), (0, "{}"), (0, "[{}]")] {
                let error = reported(Path::new("/w"), &output(code, printed)).unwrap_err();
                assert!(error.to_string().contains("why"), "{error}");
            }
            assert_eq!(reported(Path::new("/w"), &output(0, "[]")).unwrap(), []);
        }

        /// The gate fails when ESLint finds a fault in the tree, and names
        /// it. The stand-in for ESLint prints the fixture's marked faults the
        /// first time, and then `tree`.
        #[test]
        fn a_fault_in_the_tree_fails_the_check() {
            let root = tempfile::tempdir().unwrap();
            let fixture = root.path().join(FIXTURE);
            for folder in [PAGE_TESTS, UNIT_TESTS] {
                fs::create_dir_all(fixture.join(folder)).unwrap();
            }
            let spec = format!("{PAGE_TESTS}/a.spec.ts");
            fs::write(fixture.join(&spec), "now(); // fault: real-clock\n").unwrap();
            let report = |folder: &Path| {
                let message = json!({
                    "ruleId": "no-restricted-syntax", "line": 1, "message": "real-clock: no",
                });
                json!([{ "filePath": folder.join(&spec), "messages": [message] }]).to_string()
            };
            let checked = |tree: &str| {
                let runs = Cell::new(0);
                check(root.path(), |folder| {
                    runs.set(runs.get() + 1);
                    let first = runs.get() == 1;
                    let printed = if first {
                        report(folder)
                    } else {
                        tree.to_owned()
                    };
                    // The arguments that the check adds go unread.
                    let mut command = Command::new("sh");
                    command.args(["-c", r#"printf %s "$0""#, &printed]);
                    command
                })
            };
            checked("[]").unwrap();
            let error = checked(&report(root.path())).unwrap_err().to_string();
            assert!(
                error.contains(&format!("{spec}:1 real-clock: no")),
                "{error}"
            );
        }
    }
}
