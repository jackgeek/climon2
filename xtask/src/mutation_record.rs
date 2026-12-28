//! Holds the mutator's kills to the runs that made them (#1886).
//!
//! The mutator counts a mutant as killed when its test command fails, whatever failed: a
//! copy of the warm build that failed, or a script that never started, looked the same as
//! a failed test. So each mutant's run of `tools/test-mutation.py` writes a file of its
//! own in the folder `CLIMON2_MUTATION_RECORD` names, which says how the run went, and
//! the gate takes a kill only from a run that says a build or test of the mutant failed.
//! It checks for that proof, not for a noted failure, so a run that could not even say it
//! failed is caught too.

use std::{collections::BTreeMap, fs, io, path::Path};

/// The variable that names the folder to the script.
pub(crate) const VARIABLE: &str = "CLIMON2_MUTATION_RECORD";
/// The folder, relative to the workspace.
pub(crate) const FOLDER: &str = "target/mutation-record";

/// The file in it that holds the mutator's limit on a mutant's whole run, in seconds.
const LIMIT: &str = "limit";

/// How many of the runs that are no proof a report names.
const NAMED: usize = 20;

/// An empty folder at `folder`, without an earlier gate's files.
pub(crate) fn prepare(folder: &Path) -> io::Result<()> {
    match fs::remove_dir_all(folder) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    fs::create_dir_all(folder)
}

/// Fails, saying why, unless every run recorded in `folder` came to an end in its stages,
/// and every mutant `log`, the mutator's output, reports killed has a run that a build or
/// test ended.
pub(crate) fn verify(folder: &Path, log: &str) -> io::Result<()> {
    let mut kills: BTreeMap<String, usize> = BTreeMap::new();
    let (mut failed, mut skipped) = (Vec::new(), 0);
    let limit = fs::read_to_string(folder.join(LIMIT)).ok();
    let limit = limit.and_then(|text| text.trim().parse().ok());
    for entry in fs::read_dir(folder)? {
        let path = entry?.path();
        if path.extension().is_none_or(|extension| extension != "run") {
            continue;
        }
        let text = String::from_utf8_lossy(&fs::read(&path)?).into_owned();
        let mutant = text.lines().next().unwrap_or("a mutant");
        let end = text.lines().last().unwrap_or("nothing");
        match end.split_once(' ').unwrap_or((end, "")) {
            ("passed", _) => {}
            ("killed", _) => *kills.entry(file_of(mutant)).or_default() += 1,
            // The mutator's own timeout ended the script while the mutant's tests ran, as a
            // stage's timeout would have: a hung test is a failed one. Where builds had used
            // up the time the test was given, it may only have been slow (#2174).
            ("running", what) if what.starts_with("test ") && had_its_time(&text, limit) => {
                *kills.entry(file_of(mutant)).or_default() += 1;
            }
            ("skipped", _) => skipped += 1,
            ("failed", reason) => failed.push(format!("{mutant}: {reason}")),
            _ => failed.push(format!(
                "{mutant}: its run was ended while `{end}`{}",
                taken(&text, limit)
            )),
        }
    }
    failed.sort();
    if failed.is_empty() {
        failed = unproven(log, &kills);
    }
    if failed.is_empty() && skipped == 0 {
        return Ok(());
    }
    let mut report = format!(
        "{} mutation runs failed outside a build or test of the mutant, so the mutator's \
         results are no proof and are left out:",
        failed.len()
    );
    for line in failed.iter().take(NAMED) {
        report.push_str(&format!("\n  {line}"));
    }
    if failed.len() > NAMED {
        report.push_str(&format!("\n  and {} more", failed.len() - NAMED));
    }
    if skipped > 0 {
        report.push_str(&format!("\n{skipped} later mutants were not run"));
    }
    Err(io::Error::other(report))
}

/// Whether the test that the run `text` was in had all the time it was given when the mutator
/// ended the run at `limit`; so taken where either was not noted.
fn had_its_time(text: &str, limit: Option<f64>) -> bool {
    match (noted(text, "at "), noted(text, "given "), limit) {
        (Some(began), Some(given), Some(limit)) => began + given <= limit,
        _ => true,
    }
}

/// The number the last line of the run `text` that starts with `name` holds.
fn noted(text: &str, name: &str) -> Option<f64> {
    let mut lines = text.lines().rev();
    lines.find_map(|line| line.strip_prefix(name)?.parse().ok())
}

/// How long what the run `text` did last had taken when the mutator ended it at `limit`, in
/// seconds from the run's start: nothing where the run or the baseline did not note it. The
/// ended script could not say so itself (#2168).
fn taken(text: &str, limit: Option<f64>) -> String {
    let began = noted(text, "at ");
    let (Some(began), Some(limit)) = (began, limit) else {
        return String::new();
    };
    format!(
        ", which began {began:.0} s into the run and had taken about {:.0} s at the mutator's \
         limit of {limit:.0} s for the whole run",
        (limit - began).max(0.0)
    )
}

/// What to say of the mutants whose tests were stopped for the memory they held, of the runs
/// recorded in `folder`: each mutant, and what held it. None where there is none. They count
/// as killed, but a test that takes memory without end is worth finding (#2037).
pub(crate) fn stopped_for_memory(folder: &Path) -> io::Result<Option<String>> {
    let mut stopped = Vec::new();
    for entry in fs::read_dir(folder)? {
        let text = String::from_utf8_lossy(&fs::read(entry?.path())?).into_owned();
        let mutant = text.lines().next().unwrap_or_default();
        let held = text.lines().filter_map(|line| line.strip_prefix("memory "));
        stopped.extend(held.map(|held| format!("\n  {mutant}: {held}")));
    }
    stopped.sort();
    Ok((!stopped.is_empty()).then(|| {
        format!(
            "{} mutants were stopped for memory, and count as killed:{}",
            stopped.len(),
            stopped.concat()
        )
    }))
}

/// The files of which `log` reports more mutants killed than `kills` holds.
fn unproven(log: &str, kills: &BTreeMap<String, usize>) -> Vec<String> {
    let mut reported: BTreeMap<String, usize> = BTreeMap::new();
    for mutant in log.lines().filter_map(|line| line.strip_prefix("KILLED ")) {
        *reported.entry(file_of(mutant)).or_default() += 1;
    }
    reported
        .into_iter()
        .filter_map(|(file, count)| {
            let proven = kills.get(&file).copied().unwrap_or(0);
            (count > proven).then(|| {
                format!("{file}: {count} mutants reported killed, {proven} by a build or test")
            })
        })
        .collect()
}

/// The file in `mutant`, a path, `:`, a line number and perhaps a description.
fn file_of(mutant: &str) -> String {
    let mutant = mutant.trim_start();
    let end = mutant.find(".rs:").map_or(mutant.len(), |at| at + 3);
    mutant[..end].replace('\\', "/")
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOG: &str = "KILLED    crates/a/src/lib.rs:3 + -> -\n\
                       KILLED    crates/a/src/lib.rs:9 1 -> 0\n\
                       SURVIVED  crates/b/src/lib.rs:2 true -> false\n";

    /// What [`verify`] says of `runs`, each a run's file, and [`LOG`].
    fn verdict(runs: &[&str]) -> Result<(), String> {
        let folder = tempfile::tempdir().unwrap();
        for (number, run) in runs.iter().enumerate() {
            fs::write(folder.path().join(format!("{number}.run")), run).unwrap();
        }
        fs::write(folder.path().join("failed"), "").unwrap();
        verify(folder.path(), LOG).map_err(|error| error.to_string())
    }

    const BUILD: &str = "crates/a/src/lib.rs:3\npreparing\nkilled build --lib exit 101\n";
    const TEST: &str = "crates/a/src/lib.rs:9\npreparing\nkilled test --lib exit 124\n";
    const SURVIVOR: &str = "crates/b/src/lib.rs:2\npreparing\npassed\n";

    #[test]
    fn kills_that_a_build_or_test_made_are_proven() {
        verdict(&[BUILD, TEST, SURVIVOR]).unwrap();
        // The mutator's own timeout ended the script while a test hung.
        let hung = "crates/a/src/lib.rs:9\npreparing\nrunning test --workspace\n";
        verdict(&[BUILD, hung, SURVIVOR]).unwrap();
    }

    #[test]
    fn a_run_that_failed_outside_its_stages_is_named_with_its_reason() {
        let failed = "crates/a/src/lib.rs:9\nrunning copy warm build\nfailed cp: no room\n";
        let skipped = "crates/b/src/lib.rs:2\nskipped another mutant's run failed\n";
        let error = verdict(&[BUILD, failed, skipped]).unwrap_err();
        assert!(
            error.contains("crates/a/src/lib.rs:9: cp: no room"),
            "{error}"
        );
        assert!(error.contains("1 later mutants were not run"), "{error}");
    }

    #[test]
    fn a_run_cut_short_outside_its_tests_is_no_proof() {
        for doing in [
            "running copy warm build",
            "running build --lib",
            "preparing",
        ] {
            let cut = format!("crates/a/src/lib.rs:9\n{doing}\n");
            let error = verdict(&[BUILD, &cut, SURVIVOR]).unwrap_err();
            assert!(error.contains(&format!("while `{doing}`")), "{error}");
        }
        verdict(&[BUILD, TEST, ""]).unwrap_err();
    }

    /// #2168: the report says how long the build had taken, and what the limit was.
    #[test]
    fn a_run_ended_in_its_build_is_reported_with_the_builds_time_and_the_limit() {
        let folder = tempfile::tempdir().unwrap();
        fs::write(folder.path().join("limit"), "379.0").unwrap();
        let cut = "crates/a/src/lib.rs:9\npreparing\nat 0.1\nrunning copy warm build\n\
                   at 45.2\nrunning build --lib\n";
        fs::write(folder.path().join("1.run"), cut).unwrap();
        let error = verify(folder.path(), "").unwrap_err().to_string();
        assert!(
            error.contains(
                "crates/a/src/lib.rs:9: its run was ended while `running build --lib`, which \
                 began 45 s into the run and had taken about 334 s at the mutator's limit of \
                 379 s for the whole run"
            ),
            "{error}"
        );
    }

    /// #2174: a run's limit covers its builds, so a slow one can leave a test too little time.
    #[test]
    fn a_test_ended_because_builds_used_up_its_time_is_no_kill() {
        for (began, proven) in [(100.0, true), (100.1, false)] {
            let folder = tempfile::tempdir().unwrap();
            fs::write(folder.path().join("limit"), "400.0").unwrap();
            let ended =
                format!("crates/a/src/lib.rs:9\nat {began}\ngiven 300.0\nrunning test --lib\n");
            fs::write(folder.path().join("1.run"), ended).unwrap();
            let verdict = verify(folder.path(), "KILLED    crates/a/src/lib.rs:9 1 -> 0\n");
            assert_eq!(verdict.is_ok(), proven, "{verdict:?}");
        }
    }

    /// A script that never started, or could not write, leaves no file.
    #[test]
    fn a_reported_kill_with_no_run_is_no_proof() {
        let error = verdict(&[BUILD, SURVIVOR]).unwrap_err();
        assert!(
            error.contains("crates/a/src/lib.rs: 2 mutants reported killed, 1 by a build or test"),
            "{error}"
        );
    }

    /// #2037: such a run is a kill like any other, and the log names its mutant.
    #[test]
    fn mutants_stopped_for_memory_are_kills_and_are_named() {
        let folder = tempfile::tempdir().unwrap();
        fs::write(folder.path().join("failed"), "").unwrap();
        fs::write(folder.path().join("1.run"), BUILD).unwrap();
        assert_eq!(stopped_for_memory(folder.path()).unwrap(), None);

        let stopped = "crates/a/src/lib.rs:9\nrunning test --lib\nmemory its tests held 9 MiB\n\
                       killed test --lib exit 137\n";
        verdict(&[BUILD, stopped, SURVIVOR]).unwrap();
        fs::write(folder.path().join("2.run"), stopped).unwrap();
        let earlier = stopped.replace(":9", ":3");
        fs::write(folder.path().join("3.run"), earlier).unwrap();
        assert_eq!(
            stopped_for_memory(folder.path()).unwrap().unwrap(),
            "2 mutants were stopped for memory, and count as killed:\n  \
             crates/a/src/lib.rs:3: its tests held 9 MiB\n  \
             crates/a/src/lib.rs:9: its tests held 9 MiB"
        );
    }

    #[test]
    fn an_earlier_gates_runs_are_removed() {
        let folder = tempfile::tempdir().unwrap();
        let record = folder.path().join("target/record");
        prepare(&record).unwrap();
        fs::write(record.join("old.run"), TEST).unwrap();
        prepare(&record).unwrap();
        assert_eq!(fs::read_dir(&record).unwrap().count(), 0);
    }
}
