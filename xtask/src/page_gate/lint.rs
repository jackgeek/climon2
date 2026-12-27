//! The rules that ESLint holds the web monitor's TypeScript to:
//!
//! - No comment turns the type check off (#2041), in any part whose types
//!   the gate checks ([`super::types`]).
//! - The page's unit tests, and the Page tests with their harness, use no real
//!   time (`AGENTS.md`, "Tests use no real timers"), as `cargo test -p xtask
//!   --test test_timing` holds the Rust tests to it.
//! - A Page test takes its browser offline by a helper, which ends the page's
//!   connection first (#2574): Chromium may otherwise hold back the end of it
//!   for a minute.
//!
//! `tools/page-gate/eslint.config.js` holds the rules. There is no list of
//! allowed faults, and no comment turns a rule off.
use super::{
    faults::{Fault, listed, marked, prove},
    types::PARTS,
};
use serde_json::Value;
use std::{
    io,
    path::Path,
    process::{Command, Output},
};

/// Code with every kind of fault, in the folders of the real parts.
const FIXTURE: &str = "xtask/tests/fixtures/page-lint";
/// ESLint's status when it could not read the code or its own rules.
const BROKEN: i32 = 2;

/// Fails if the tree breaks a rule, and unless ESLint first finds each fault
/// of the fixture and no other. `eslint` runs it in a folder with the gate's
/// rules.
pub(super) fn check(root: &Path, eslint: impl Fn(&Path) -> Command) -> io::Result<()> {
    let fixture = root.join(FIXTURE);
    let marked = marked(&fixture, &["crates"])?;
    prove(FIXTURE, &marked, &faults(&fixture, &eslint)?)?;
    eprintln!(
        "Verified that ESLint finds real time in a test, a type check turned off and a test that goes offline first."
    );
    let found = faults(root, &eslint)?;
    if found.is_empty() {
        eprintln!("The web monitor's page: it breaks no rule of ESLint's.");
        return Ok(());
    }
    Err(io::Error::other(format!(
        "the web monitor's page: it breaks these rules:\n{}",
        listed(&found)
    )))
}

/// What ESLint finds in the parts below `root`. It fails if one is missing.
fn faults(root: &Path, eslint: impl Fn(&Path) -> Command) -> io::Result<Vec<Fault>> {
    let report = eslint(root)
        .args(["--format", "json"])
        .args(PARTS.map(|(_, reads)| reads))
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

/// The rule that `message` is of, and what it says. A rule of our own on
/// time or on going offline is an option of `no-restricted-syntax` and starts its message with its
/// name.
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
    use std::fs;

    /// The table of #1449: each of its kinds is among the fixture's faults,
    /// which the gate requires ESLint to find.
    #[test]
    fn the_fixture_marks_a_fault_of_every_kind() {
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join(FIXTURE);
        let marked = marked(&fixture, &["crates"]).unwrap();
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
                "offline-first",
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

    /// #2041: each comment that turns the type check off, as a line and as a
    /// block, in every part.
    #[test]
    fn the_fixture_turns_the_type_check_off_in_every_way_in_every_part() {
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join(FIXTURE);
        let marked = marked(&fixture, &["crates"]).unwrap();
        for (_, reads) in PARTS {
            let off = marked.iter().filter(|fault| {
                fault.file.starts_with(reads) && fault.rule == "gate/type-check-off"
            });
            let lines: Vec<_> = off
                .map(|fault| {
                    let text = fs::read_to_string(fixture.join(&fault.file)).unwrap();
                    let line = usize::try_from(fault.line).unwrap();
                    text.lines().nth(line - 1).unwrap().to_owned()
                })
                .collect();
            for word in ["ignore", "expect-error", "nocheck"] {
                for comment in [format!("// @ts-{word} "), format!("/* @ts-{word} */")] {
                    assert!(
                        lines.iter().any(|line| line.starts_with(&comment)),
                        "{comment} in {reads}: {lines:?}"
                    );
                }
            }
        }
    }

    #[cfg(unix)]
    mod with_a_stand_in {
        use super::*;
        use serde_json::json;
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
                { "filePath": "/w/c.ts", "messages": [{ "message": "File ignored" }] },
            ]);
            let faults = reported(Path::new("/w"), &output(1, &report.to_string())).unwrap();
            assert_eq!(
                listed(&faults),
                "a.ts:7 sleep: wait: move\n\
                 a.ts:7 playwright/no-wait-for-timeout: Unexpected: use\n\
                 a.ts:7 eslint: Parsing error\n\
                 c.ts:0 eslint: File ignored"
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
            let folder = "crates/climon2-e2e/browser";
            fs::create_dir_all(fixture.join(folder)).unwrap();
            let spec = format!("{folder}/a.spec.ts");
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
