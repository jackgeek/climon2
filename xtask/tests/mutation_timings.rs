//! #1878: the mutator prints every result when it ends, so a slow gate's log showed nothing
//! of where the time went. `tools/mutation-timings.py summary` says it from the file
//! `CLIMON2_MUTATION_TIMINGS` names: mutants killed, each worker's time, the slowest stages.

use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

fn python() -> PathBuf {
    env::var_os("CLIMON2_QUALITY_PYTHON")
        .unwrap_or_else(|| if cfg!(windows) { "python" } else { "python3" }.into())
        .into()
}

fn summary(file: &Path) -> String {
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../tools/mutation-timings.py");
    let output = Command::new(python())
        .arg(script)
        .arg("summary")
        .arg(file)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout)
        .unwrap()
        .replace("\r\n", "\n")
}

/// The summary of a file holding `text`.
fn summary_of(text: &str) -> String {
    let directory = tempfile::tempdir().unwrap();
    let file = directory.path().join("timings.tsv");
    fs::write(&file, text).unwrap();
    summary(&file)
}

/// The timings file's line for a stage that ended `end` seconds into the run.
fn line(end: u32, worker: &str, source: &str, stage: &str, phase: &str, took: &str) -> String {
    let (seconds, status) = took.split_once(' ').unwrap();
    let end = 1_700_000_000 + end;
    format!("{end}\t{worker}\t{source}\t{stage}\t{phase}\t{seconds}\t{status}\n")
}

/// The words of the summary's row for `label`.
fn row<'a>(text: &'a str, label: &str) -> Vec<&'a str> {
    text.lines()
        .map(|line| line.split_whitespace().collect::<Vec<_>>())
        .find(|words| words.first() == Some(&label))
        .unwrap_or_else(|| panic!("{label}: {text}"))
}

/// Two workers over 12 minutes. `worker-0` kills a mutant of `a.rs`, changes to `b.rs` and
/// kills two there; `worker-10` runs one slow survivor and has no more to do.
#[test]
fn a_run_is_summarized_as_kills_each_workers_time_and_the_slowest_stages() {
    let text = [
        // The gate's check, the mutator's baseline and an xtask test's own runner are no
        // worker's stages, but the check's copy was made with nothing else running.
        line(0, "climon2", "-", "warm build", "copy", "4.0 0"),
        // One of the gate's own tests, copying its fixture's build.
        line(0, "workspace", "-", "warm build", "copy", "0.0 0"),
        line(0, "climon2", "-", "--workspace", "test", "100.0 0"),
        line(60, "worker-0", "a.rs", "warm build", "copy", "60.0 0"),
        line(120, "worker-0", "a.rs", "--lib", "build", "60.0 0"),
        line(180, "worker-10", "a.rs", "--lib", "build", "180.0 0"),
        line(180, "worker-0", "a.rs", "--lib", "test", "60.0 101"),
        // Two minutes to change files.
        line(330, "worker-0", "b.rs", "kept build", "copy", "30.0 0"),
        line(360, "worker-0", "b.rs", "--lib", "build", "30.0 101"),
        line(480, "worker-10", "a.rs", "--lib", "test", "300.0 0"),
        // The last mutant handed out, at 6 minutes.
        line(420, "worker-0", "b.rs", "--lib", "build", "60.0 0"),
        line(720, "worker-0", "b.rs", "--lib", "test", "300.0 101"),
    ]
    .concat();
    let text = summary_of(&text);
    assert!(
        text.starts_with(
            "Mutation timings: 3 mutants killed in 12.0 min by 2 workers.\n\
             Killed per 5 min: 1 1 1\n"
        ),
        "{text}"
    );
    assert_eq!(
        row(&text, "build"),
        ["build", "test", "copy", "change", "wait", "idle"]
    );
    assert_eq!(
        row(&text, "worker-0"),
        ["worker-0", "2.5", "6.0", "1.5", "2.0", "0.0", "0.0"]
    );
    assert_eq!(
        row(&text, "worker-10"),
        ["worker-10", "3.0", "5.0", "0.0", "0.0", "0.0", "4.0"]
    );
    assert_eq!(
        row(&text, "all"),
        ["all", "5.5", "11.0", "1.5", "2.0", "0.0", "4.0"]
    );
    assert!(
        text.contains("Copying the warm build with no worker running took 4.0 s.\n"),
        "{text}"
    );
    assert!(
        text.contains(
            "The workers copied it 1 times: 60.0 s median, 60.0 s longest.\n\
             The workers brought their own builds back to it 1 times: 30.0 s median, \
             30.0 s longest.\n"
        ),
        "{text}"
    );
    assert!(
        text.contains(
            "The last mutant was handed out at 6.0 min. After that the workers stood idle \
             for 4.0 worker-minutes in all, one for 4.0 min.\n"
        ),
        "{text}"
    );
    let slowest: Vec<_> = text
        .split_once("The 10 slowest stages:\n")
        .unwrap()
        .1
        .lines()
        .collect();
    assert_eq!(slowest.len(), 9, "{text}");
    assert_eq!(
        slowest[0].trim_start(),
        "300.0 s  test  exit 101, ended at 12.0 min, worker-0, b.rs, --lib"
    );
    assert!(!text.contains("WARNING"), "{text}");
}

/// A worker whose copy of the warm build fails runs no test, so the summary counts its
/// mutant apart from the kills.
#[test]
fn a_mutant_whose_copy_failed_is_no_kill() {
    let text = [
        line(10, "worker-0", "a.rs", "warm build", "copy", "10.0 1"),
        line(20, "worker-0", "a.rs", "--lib", "build", "10.0 101"),
    ]
    .concat();
    let text = summary_of(&text);
    assert!(
        text.starts_with("Mutation timings: 1 mutants killed in 0.3 min by 1 workers.\n"),
        "{text}"
    );
    assert!(
        text.contains("WARNING: 1 copies failed. Each ended a mutant's run with no test run"),
        "{text}"
    );
}

#[test]
fn only_the_ten_slowest_stages_are_listed_and_a_long_name_is_cut() {
    let name = "--test attach ".repeat(10);
    let text: String = (1..=12)
        .map(|end| line(end, "worker-0", "a.rs", &name, "test", "1.0 101"))
        .collect();
    let text = summary_of(&text);
    let slowest = text.split_once("slowest stages:\n").unwrap().1;
    assert_eq!(slowest.lines().count(), 10, "{text}");
    assert!(slowest.lines().all(|line| line.ends_with("...")), "{text}");
}

#[test]
fn a_line_cut_short_is_skipped_and_a_run_with_no_stage_says_so() {
    let none = "Mutation timings: no worker's stage was noted.\n";
    let missing = tempfile::tempdir().unwrap().path().join("timings.tsv");
    assert_eq!(summary(&missing), none);
    // The gate was killed mid-write: half a line, and one of words.
    let cut = "1700000000\tworker-0\ta.rs\nend\tworker-0\ta.rs\t--lib\ttest\tsoon\t0\n";
    assert_eq!(summary_of(cut), none);
}
