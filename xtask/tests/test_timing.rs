//! The test timing rules of `AGENTS.md` ("A test may be slow but must never
//! fail for being slow"), checked on the source of every test: the same
//! tree always gets the same verdict, whatever the machine's load.
//!
//! 1. A sleep is a fault unless it is in the body of a `loop` or `while`,
//!    where it is the pause of a polled condition.
//! 2. Real time (`.elapsed()`, `Instant::now()`, `SystemTime::now()`, or a
//!    local bound to one) compared with a bound is a fault unless the bound
//!    is a give-up limit of at least 60 s. A lower bound that an `assert!`
//!    holds true is no fault.
//! 3. The timeout of a waiting call (`recv_timeout` and its like) outside a
//!    `loop` or `while` is at least 60 s.
//! 4. A function that uses its own parameter as such a bound or timeout is
//!    a helper that waits, and every call to it passes at least 60 s.
//!
//! A limit this cannot work out is a fault of its own kind, `unresolved`.
//!
//! Test code written before the check breaks these rules, so the baseline
//! beside this file allows each file its count for each rule. A count may
//! only go down: more faults than the baseline fail, and so do fewer, until
//! the baseline is lowered. Write it afresh with
//!
//! ```sh
//! CLIMON2_TEST_TIMING_BASELINE=write cargo test -p xtask --test test_timing
//! ```

#[path = "support/sources.rs"]
mod sources;
#[path = "support/timing.rs"]
mod timing;

use sources::repository;
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};
use timing::{Rule, Source, Violation, violations};

/// Set to write the baseline from the tree as it stands.
const REGENERATE: &str = "CLIMON2_TEST_TIMING_BASELINE";
const BASELINE: &str = "xtask/tests/test_timing_baseline.txt";
const HEADER: &str = "\
# The timing faults each test file may still have, as `<file> <rule> <count>`.
# `cargo test -p xtask --test test_timing` fails when a file has more than
# its count, and when it has fewer: then lower the count, or write this file
# afresh with
#   CLIMON2_TEST_TIMING_BASELINE=write cargo test -p xtask --test test_timing
# A count never goes up: mend the test. xtask/tests/test_timing.rs has the rules.
";

/// Every folder under `folder`, in a stable order.
fn folders(folder: &Path) -> Vec<PathBuf> {
    let entries = std::fs::read_dir(folder).expect("read folder");
    let mut found: Vec<PathBuf> = entries
        .map(|entry| entry.expect("folder entry").path())
        .filter(|path| path.is_dir())
        .collect();
    found.sort();
    found
}

/// Adds every Rust file under `folder` to `sources`.
fn rust_files(folder: &Path, sources: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    for entry in entries {
        let path = entry.expect("source entry").path();
        if path.is_dir() {
            rust_files(&path, sources);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            sources.push(path);
        }
    }
}

/// The sources of the crate in `folder`: its `src` and its `tests`.
fn crate_sources(repository: &Path, folder: &Path) -> Vec<Source> {
    let mut files = Vec::new();
    rust_files(&folder.join("src"), &mut files);
    rust_files(&folder.join("tests"), &mut files);
    files.sort();
    files
        .iter()
        .map(|file| {
            let relative = file.strip_prefix(repository).expect("a repository file");
            Source {
                path: relative.to_string_lossy().replace('\\', "/"),
                text: std::fs::read_to_string(file).expect("read source"),
            }
        })
        .collect()
}

/// Every timing fault in the repository's test code.
fn repository_violations() -> Vec<Violation> {
    let repository = repository();
    let mut crates = folders(&repository.join("crates"));
    crates.push(repository.join("xtask"));
    crates
        .iter()
        .flat_map(|folder| violations(&crate_sources(&repository, folder)))
        .collect()
}

fn counts(found: &[Violation]) -> BTreeMap<(String, Rule), usize> {
    let mut counts = BTreeMap::new();
    for violation in found {
        *counts
            .entry((violation.path.clone(), violation.rule))
            .or_default() += 1;
    }
    counts
}

/// The baseline that allows exactly `found`.
fn baseline(found: &[Violation]) -> String {
    let mut text = HEADER.to_owned();
    for ((path, rule), count) in counts(found) {
        text.push_str(&format!("{path} {} {count}\n", rule.name()));
    }
    text
}

/// The counts a baseline allows.
fn allowed(baseline: &str) -> BTreeMap<(String, Rule), usize> {
    let lines = baseline
        .lines()
        .filter(|line| !line.starts_with('#') && !line.trim().is_empty());
    lines
        .map(|line| {
            let parts: Vec<&str> = line.split_whitespace().collect();
            let [path, rule, count] = parts[..] else {
                panic!("baseline line {line:?} is not `<file> <rule> <count>`");
            };
            let rule = Rule::ALL.into_iter().find(|known| known.name() == rule);
            let rule = rule.unwrap_or_else(|| panic!("baseline line {line:?} names no rule"));
            let count = count.parse().expect("a baseline count");
            ((path.to_owned(), rule), count)
        })
        .collect()
}

/// What `found` and the baseline disagree on: a file with more faults of a
/// rule than its count, each fault named, and a file with fewer.
fn ratchet(found: &[Violation], baseline: &str) -> Vec<String> {
    let (found_counts, allowed) = (counts(found), allowed(baseline));
    let mut keys: Vec<&(String, Rule)> = found_counts.keys().chain(allowed.keys()).collect();
    keys.sort();
    keys.dedup();
    keys.into_iter()
        .filter_map(|key| {
            let has = found_counts.get(key).copied().unwrap_or(0);
            let allows = allowed.get(key).copied().unwrap_or(0);
            let (path, rule) = key;
            let counted = format!(
                "{path}: {} has {has}, the baseline allows {allows}",
                rule.name()
            );
            match has.cmp(&allows) {
                std::cmp::Ordering::Equal => None,
                std::cmp::Ordering::Less => Some(format!("{counted}: lower the baseline to {has}")),
                std::cmp::Ordering::Greater => Some(format!(
                    "{counted}. AGENTS.md: {}{}",
                    rule.sentence(),
                    named(found, key)
                )),
            }
        })
        .collect()
}

/// Each fault of one file and rule, a line apiece.
fn named(found: &[Violation], (path, rule): &(String, Rule)) -> String {
    found
        .iter()
        .filter(|violation| violation.path == *path && violation.rule == *rule)
        .map(|violation| format!("\n  {path}:{}: {}", violation.line, violation.detail))
        .collect()
}

#[test]
fn test_code_keeps_the_timing_rules_or_its_baseline() {
    let found = repository_violations();
    let file = repository().join(BASELINE);
    if std::env::var_os(REGENERATE).is_some() {
        std::fs::write(&file, baseline(&found)).expect("write the baseline");
        return;
    }
    let allowed = std::fs::read_to_string(&file).expect("read the baseline");
    let problems = ratchet(&found, &allowed);
    assert!(
        problems.is_empty(),
        "test timing rules (xtask/tests/test_timing.rs):\n{}",
        problems.join("\n")
    );
}

/// The faults in one crate made of `files`, each as `path:line rule`.
fn faults(files: &[(&str, &str)]) -> Vec<String> {
    let sources: Vec<Source> = files
        .iter()
        .map(|(path, text)| Source {
            path: (*path).to_owned(),
            text: (*text).to_owned(),
        })
        .collect();
    violations(&sources)
        .iter()
        .map(|fault| format!("{}:{} {}", fault.path, fault.line, fault.rule.name()))
        .collect()
}

/// One fault found by hand, for the ratchet's tests.
fn fault(path: &str, line: usize, rule: Rule) -> Violation {
    Violation {
        path: path.to_owned(),
        line,
        rule,
        detail: "a fault".to_owned(),
    }
}

#[test]
fn sleep_guard_names_each_sleep_outside_a_polling_loop() {
    let source = r#"
        use std::thread::{self, sleep};
        fn paced() {
            thread::sleep(PAUSE);
            std::thread::sleep(PAUSE);
            sleep(PAUSE);
            for _ in 0..3 {
                sleep(PAUSE);
            }
            assert!({ sleep(PAUSE); true });
        }
        fn polled() {
            loop {
                if done() { break; }
                thread::sleep(PAUSE);
            }
            while !done() {
                sleep(PAUSE);
            }
            while { sleep(PAUSE); !done() } {}
            loop {
                fn nested() { sleep(PAUSE); }
            }
        }
    "#;
    assert_eq!(
        faults(&[("crates/a/tests/paced.rs", source)]),
        [
            "crates/a/tests/paced.rs:4 sleep",
            "crates/a/tests/paced.rs:5 sleep",
            "crates/a/tests/paced.rs:6 sleep",
            "crates/a/tests/paced.rs:8 sleep",
            "crates/a/tests/paced.rs:10 sleep",
            "crates/a/tests/paced.rs:20 sleep",
            "crates/a/tests/paced.rs:22 sleep",
        ]
    );
}

#[test]
fn bound_guard_names_each_bound_on_real_time_under_a_give_up_limit() {
    let source = r#"
        const GIVE_UP: Duration = Duration::from_secs(300);
        const SOON: Duration = Duration::from_secs(5);
        fn asserted() {
            let started = Instant::now();
            assert!(started.elapsed() < SOON, "too slow");
            assert!(started.elapsed() <= Duration::from_millis(59_999));
            assert!(SOON > started.elapsed());
            assert!(Duration::from_secs(3) >= started.elapsed());
            let took = started.elapsed();
            assert!(took >= SOON && took < SOON + SOON);
            assert!(started.elapsed().as_millis() < 500);
            assert!(SystemTime::now() < written + SOON);
        }
        fn allowed() {
            let started = Instant::now();
            assert!(started.elapsed() < GIVE_UP);
            assert!(started.elapsed() < Duration::from_secs(60));
            assert!(started.elapsed() >= SOON);
            assert!(SOON <= started.elapsed(), "ended early");
            assert!(ready() || started.elapsed() > SOON);
            assert!(clock.elapsed_ticks() < 5);
            assert!(count < 5 && SOON < GIVE_UP);
        }
        fn branched() {
            let started = Instant::now();
            if started.elapsed() > SOON {
                panic!("gave up");
            }
            while started.elapsed() < SOON {}
            let late = started.elapsed() >= SOON;
            assert!(!(started.elapsed() >= SOON));
            if started.elapsed() > GIVE_UP {
                panic!("hung");
            }
            assert!(done(), "late: {}", started.elapsed() > SOON);
        }
    "#;
    assert_eq!(
        faults(&[("crates/a/tests/bound.rs", source)]),
        [
            "crates/a/tests/bound.rs:6 bound",
            "crates/a/tests/bound.rs:7 bound",
            "crates/a/tests/bound.rs:8 bound",
            "crates/a/tests/bound.rs:9 bound",
            "crates/a/tests/bound.rs:11 bound",
            "crates/a/tests/bound.rs:12 unresolved",
            "crates/a/tests/bound.rs:13 unresolved",
            "crates/a/tests/bound.rs:27 bound",
            "crates/a/tests/bound.rs:30 bound",
            "crates/a/tests/bound.rs:31 bound",
            "crates/a/tests/bound.rs:32 bound",
            "crates/a/tests/bound.rs:36 bound",
        ]
    );
}

#[test]
fn bound_guard_holds_a_deadline_to_the_give_up_limit() {
    let source = r#"
        const GIVE_UP: Duration = Duration::from_secs(300);
        fn short() {
            let deadline = Instant::now() + Duration::from_secs(20);
            while !done() {
                assert!(Instant::now() < deadline, "never done");
            }
            loop {
                if std::time::Instant::now() >= deadline {
                    panic!("never done");
                }
            }
            let started = Instant::now();
            assert!(Instant::now() < started + Duration::from_secs(2));
            let now = Instant::now();
            assert!(now < deadline);
            assert!(deadline > Instant::now());
        }
        fn long() {
            let deadline = Instant::now() + GIVE_UP;
            while Instant::now() < deadline {}
            if Instant::now() > deadline {
                panic!("hung");
            }
            assert!(Instant::now() >= short_deadline());
            let until = Instant::now().checked_add(2 * GIVE_UP).unwrap();
            assert!(Instant::now() < until);
        }
        fn instants_in_order(clock: &Clock) {
            let before = Instant::now();
            let now = clock.now();
            assert!(before <= now && now <= Instant::now());
        }
        fn unread(&self) {
            assert!(Instant::now() < self.deadline);
            let deadline = after(GIVE_UP);
            if Instant::now() >= deadline {}
        }
    "#;
    assert_eq!(
        faults(&[("crates/a/tests/deadline.rs", source)]),
        [
            "crates/a/tests/deadline.rs:6 bound",
            "crates/a/tests/deadline.rs:9 bound",
            "crates/a/tests/deadline.rs:14 bound",
            "crates/a/tests/deadline.rs:16 bound",
            "crates/a/tests/deadline.rs:17 bound",
            "crates/a/tests/deadline.rs:35 unresolved",
            "crates/a/tests/deadline.rs:37 unresolved",
        ]
    );
}

#[test]
fn timeout_guard_names_each_short_timeout_outside_a_polling_loop() {
    let source = r#"
        const GIVE_UP: Duration = Duration::from_secs(300);
        const WAIT: Duration = Duration::from_secs(20);
        fn short(stream: &TcpStream) {
            events.recv_timeout(WAIT).unwrap();
            stream.set_read_timeout(Some(Duration::from_millis(300))).unwrap();
            stream.set_write_timeout(Some(WAIT)).unwrap();
            TcpStream::connect_timeout(&address, WAIT).unwrap();
            condition.wait_timeout(guard, WAIT).unwrap();
            condition.wait_timeout_while(guard, WAIT, |ready| !*ready).unwrap();
            thread::park_timeout(WAIT);
            for _ in 0..3 {
                events.recv_timeout(WAIT).unwrap();
            }
            events.recv_timeout(self.wait).unwrap();
        }
        fn long(stream: &TcpStream) {
            events.recv_timeout(GIVE_UP).unwrap();
            stream.set_read_timeout(Some(2 * GIVE_UP)).unwrap();
            stream.set_read_timeout(None).unwrap();
            condition.wait_timeout_while(guard, GIVE_UP, |ready| !*ready).unwrap();
            let deadline = Instant::now() + GIVE_UP;
            events.recv_timeout(deadline - Instant::now()).unwrap();
            events.recv_timeout(deadline.saturating_duration_since(Instant::now()));
        }
        fn polled() {
            loop {
                if events.recv_timeout(Duration::from_millis(10)).is_ok() { break; }
            }
            while events.recv_timeout(WAIT).is_err() {
                stream.set_read_timeout(Some(WAIT)).unwrap();
            }
        }
    "#;
    assert_eq!(
        faults(&[("crates/a/tests/timeout.rs", source)]),
        [
            "crates/a/tests/timeout.rs:5 timeout",
            "crates/a/tests/timeout.rs:6 timeout",
            "crates/a/tests/timeout.rs:7 timeout",
            "crates/a/tests/timeout.rs:8 timeout",
            "crates/a/tests/timeout.rs:9 timeout",
            "crates/a/tests/timeout.rs:10 timeout",
            "crates/a/tests/timeout.rs:11 timeout",
            "crates/a/tests/timeout.rs:13 timeout",
            "crates/a/tests/timeout.rs:15 unresolved",
            "crates/a/tests/timeout.rs:30 timeout",
        ]
    );
}

#[test]
fn helper_guard_names_each_short_limit_handed_to_a_helper_that_waits() {
    let helpers = r#"
        pub const GIVE_UP: Duration = Duration::from_secs(300);
        pub fn wait_for(what: &str, limit: Duration) {
            let deadline = Instant::now() + limit;
            while !seen(what) {
                assert!(Instant::now() < deadline, "{what} never seen");
            }
        }
        pub fn wait_until(deadline: Instant) {
            while Instant::now() < deadline {}
        }
        pub fn settled(limit: Duration) {
            wait_for("settled", limit * 2);
        }
        impl Events {
            pub fn next(&self, timeout: Duration) -> Event {
                self.events.recv_timeout(timeout).unwrap()
            }
        }
        pub fn label(what: &str, width: usize) {}
    "#;
    let callers = r#"
        const SHORT: Duration = Duration::from_secs(5);
        #[test]
        fn calls() {
            wait_for("ready", SHORT);
            support::wait_for("ready", GIVE_UP);
            wait_for("ready", limit_from_the_environment());
            wait_until(Instant::now() + SHORT);
            wait_until(Instant::now() + support::GIVE_UP);
            settled(SHORT);
            settled(GIVE_UP);
            events.next(Duration::from_secs(1));
            events.next(GIVE_UP);
            label("ready", 5);
            wait_for(SHORT);
        }
        fn next(count: usize) -> usize { count + 1 }
        fn local_name() {
            next(5);
        }
    "#;
    let other = r#"
        fn calls() {
            events.next(Duration::from_secs(2));
            next(Duration::from_secs(2));
            settled(Duration::from_secs(2));
        }
        fn settled(limit: Duration) {}
    "#;
    assert_eq!(
        faults(&[
            ("crates/a/tests/support/mod.rs", helpers),
            ("crates/a/tests/callers.rs", callers),
            ("crates/a/tests/other.rs", other),
        ]),
        [
            "crates/a/tests/callers.rs:5 helper",
            "crates/a/tests/callers.rs:7 unresolved",
            "crates/a/tests/callers.rs:8 helper",
            "crates/a/tests/callers.rs:10 helper",
            "crates/a/tests/callers.rs:12 helper",
            "crates/a/tests/other.rs:3 helper",
        ]
    );
}

#[test]
fn a_limit_resolves_through_constants_arithmetic_and_locals() {
    let shared = r#"
        pub const SECOND: Duration = Duration::from_secs(1);
        pub const MINUTES: u64 = 2;
        pub const LONG: Duration = Duration::from_secs(MINUTES * 60);
        const TIMEOUT: u64 = 13;
        pub const ITSELF: Duration = ITSELF;
    "#;
    let source = r#"
        const TIMEOUT: Duration = Duration::from_millis(120_000);
        const TWICE: Duration = Duration::from_secs(1);
        fn resolved(events: &Receiver<()>) {
            events.recv_timeout(TIMEOUT);
            events.recv_timeout(support::LONG);
            events.recv_timeout(60 * SECOND);
            events.recv_timeout(LONG / 2);
            events.recv_timeout(Duration::from_secs_f64(59.5) + SECOND);
            events.recv_timeout(Duration::from_micros(60_000_000));
            events.recv_timeout(Duration::from_nanos(60_000_000_000));
            events.recv_timeout(Duration::MAX);
            let wait = LONG - SECOND;
            events.recv_timeout(wait);
            events.recv_timeout((TIMEOUT));
        }
        fn short(events: &Receiver<()>) {
            events.recv_timeout(59 * SECOND);
            events.recv_timeout(LONG / 3);
            events.recv_timeout(Duration::ZERO);
            let wait = SECOND;
            {
                let wait = LONG;
            }
            events.recv_timeout(wait);
            events.recv_timeout(TWICE);
        }
        fn unresolved(events: &Receiver<()>) {
            events.recv_timeout(ELSEWHERE);
            events.recv_timeout(ITSELF);
            events.recv_timeout(Duration::from_secs(seconds()));
            events.recv_timeout(SECOND * SECOND);
            events.recv_timeout(|| LONG);
            let (wait, _) = (LONG, 0);
            events.recv_timeout(wait);
            let wait = LONG;
            let poll = |wait| events.recv_timeout(wait);
            events.recv_timeout(Duration::from_weeks(1));
            events.recv_timeout(LONG / SECOND);
            events.recv_timeout(LONG + 60);
        }
        static SETTLE: Duration = Duration::from_secs(90);
        impl Fixture {
            const PATIENCE: Duration = Duration::from_secs(3);
        }
        trait Waits {
            fn patient(&self, events: &Receiver<()>) {
                events.recv_timeout(SETTLE);
                events.recv_timeout(Self::PATIENCE);
                events.recv_timeout(SETTLE.saturating_sub(Duration::from_secs(40)));
                events.recv_timeout(SETTLE.checked_add(SETTLE).expect("a sum"));
                events.recv_timeout(SETTLE.mul_f64(2.0));
            }
        }
        mod other {
            const TWICE: Duration = Duration::from_secs(600);
        }
    "#;
    assert_eq!(
        faults(&[
            ("crates/a/tests/support/mod.rs", shared),
            ("crates/a/tests/limits.rs", source),
        ]),
        [
            "crates/a/tests/limits.rs:18 timeout",
            "crates/a/tests/limits.rs:19 timeout",
            "crates/a/tests/limits.rs:20 timeout",
            "crates/a/tests/limits.rs:25 timeout",
            "crates/a/tests/limits.rs:26 timeout",
            "crates/a/tests/limits.rs:29 unresolved",
            "crates/a/tests/limits.rs:30 unresolved",
            "crates/a/tests/limits.rs:31 unresolved",
            "crates/a/tests/limits.rs:32 unresolved",
            "crates/a/tests/limits.rs:33 unresolved",
            "crates/a/tests/limits.rs:35 unresolved",
            "crates/a/tests/limits.rs:37 unresolved",
            "crates/a/tests/limits.rs:38 unresolved",
            "crates/a/tests/limits.rs:39 unresolved",
            "crates/a/tests/limits.rs:40 unresolved",
            "crates/a/tests/limits.rs:49 timeout",
            "crates/a/tests/limits.rs:50 timeout",
            "crates/a/tests/limits.rs:52 unresolved",
        ]
    );
}

#[test]
fn only_test_code_is_held_to_the_rules() {
    let shipped = r#"
        const WAIT: Duration = Duration::from_secs(1);
        fn shipped() {
            thread::sleep(WAIT);
            events.recv_timeout(WAIT);
        }
        mod inner {
            #[cfg(test)]
            mod checks {
                fn paced() { sleep(super::super::WAIT); }
            }
            #[cfg(not(test))]
            mod real {
                fn paced() { sleep(WAIT); }
            }
        }
        #[cfg(test)]
        mod tests {
            use super::*;
            #[test]
            fn paced() {
                thread::sleep(WAIT);
                events.recv_timeout(WAIT);
            }
        }
    "#;
    assert_eq!(
        faults(&[
            ("crates/a/src/lib.rs", shipped),
            (
                "crates/a/src/records/tests/replay.rs",
                "fn paced() { sleep(WAIT); }"
            ),
        ]),
        [
            "crates/a/src/lib.rs:10 sleep",
            "crates/a/src/lib.rs:22 sleep",
            "crates/a/src/lib.rs:23 timeout",
            "crates/a/src/records/tests/replay.rs:1 sleep",
        ]
    );
}

#[test]
fn a_fault_says_what_it_found() {
    let source = r#"
        fn waits(events: &Receiver<()>, started: Instant) {
            events.recv_timeout(Duration::from_millis(2800));
            assert!(started.elapsed() < budget());
        }
    "#;
    let sources = [Source {
        path: "crates/a/tests/said.rs".to_owned(),
        text: source.to_owned(),
    }];
    let details: Vec<String> = violations(&sources)
        .into_iter()
        .map(|fault| fault.detail)
        .collect();
    assert_eq!(
        details,
        [
            "the timeout `Duration::from_millis(2800)` of `recv_timeout` is 2.8 s",
            "the bound `budget()` cannot be worked out",
        ]
    );
}

#[test]
fn ratchet_names_each_fault_of_a_file_with_more_than_its_baseline() {
    let found = [
        fault("crates/a/tests/a.rs", 4, Rule::Sleep),
        fault("crates/a/tests/a.rs", 9, Rule::Sleep),
        fault("crates/a/tests/a.rs", 12, Rule::Bound),
        fault("crates/a/tests/b.rs", 3, Rule::Timeout),
    ];
    let allowed = "# a comment\n\ncrates/a/tests/a.rs sleep 1\ncrates/a/tests/a.rs bound 1\n";
    assert_eq!(
        ratchet(&found, allowed),
        [
            format!(
                "crates/a/tests/a.rs: sleep has 2, the baseline allows 1. AGENTS.md: {}\
                 \n  crates/a/tests/a.rs:4: a fault\n  crates/a/tests/a.rs:9: a fault",
                Rule::Sleep.sentence()
            ),
            format!(
                "crates/a/tests/b.rs: timeout has 1, the baseline allows 0. AGENTS.md: {}\
                 \n  crates/a/tests/b.rs:3: a fault",
                Rule::Timeout.sentence()
            ),
        ]
    );
    assert!(
        Rule::Sleep
            .sentence()
            .starts_with("\"Pace a test by events, not by sleeps.\"")
    );
}

#[test]
fn ratchet_asks_for_a_lower_baseline_when_a_file_has_fewer() {
    let found = [fault("crates/a/tests/a.rs", 4, Rule::Sleep)];
    let allowed = "crates/a/tests/a.rs sleep 3\ncrates/a/tests/gone.rs helper 2\n";
    assert_eq!(
        ratchet(&found, allowed),
        [
            "crates/a/tests/a.rs: sleep has 1, the baseline allows 3: lower the baseline to 1",
            "crates/a/tests/gone.rs: helper has 0, the baseline allows 2: lower the baseline to 0",
        ]
    );
}

#[test]
fn a_written_baseline_allows_exactly_what_was_found() {
    let found = [
        fault("crates/a/tests/a.rs", 4, Rule::Sleep),
        fault("crates/a/tests/a.rs", 9, Rule::Sleep),
        fault("crates/a/tests/a.rs", 12, Rule::Unresolved),
    ];
    let written = baseline(&found);
    assert_eq!(
        written.strip_prefix(HEADER),
        Some("crates/a/tests/a.rs sleep 2\ncrates/a/tests/a.rs unresolved 1\n")
    );
    assert_eq!(ratchet(&found, &written), Vec::<String>::new());
}

#[test]
fn each_rule_quotes_a_sentence_agents_md_has() {
    let agents = std::fs::read_to_string(repository().join("AGENTS.md")).unwrap();
    let agents = agents.split_whitespace().collect::<Vec<_>>().join(" ");
    for rule in Rule::ALL {
        let quoted = rule
            .sentence()
            .split('"')
            .nth(1)
            .expect("a quoted sentence");
        assert!(agents.contains(quoted), "{}: {quoted}", rule.name());
    }
}
