//! The test timing rules of `AGENTS.md` ("Tests use no real timers"),
//! checked on the source of every test: the same tree always gets the same
//! verdict, whatever the machine's load.
//!
//! 1. `real-time`: test code neither reads the real clock nor sets a real
//!    timer, in any position: `Instant::now`, `SystemTime::now`, the
//!    clock seam's `clock::monotonic` and `clock::wall`, `.elapsed()`, a
//!    sleep, a wait with a timeout. A test that needs time
//!    to pass moves a clock it owns, and one that waits for an effect calls
//!    give-up code.
//! 2. Give-up code, a file named `give_up.rs` among test code, is the one
//!    place real time is allowed, and it is held to three rules.
//!    `give-up-parameter`: no public function takes a `Duration`, an
//!    `Instant` or a `SystemTime`, so no test chooses a short limit.
//!    `give-up-limit`: every bound real time is compared with, and every
//!    timeout of a waiting call outside a poll, is a constant of that file
//!    of at least 60 s. `give-up-sleep`: a sleep is the pause between
//!    polls, inside a `loop` or `while`.
//!
//! 3. `real-time-helper`: test code calls no function of test code whose
//!    body uses real time, itself or through another such call, but
//!    give-up code. Each call counts where it is made, as a call of
//!    `wait_contents` does in `crates/climon2-daemon/tests/lifecycle.rs`.
//!    Calls are resolved by path, `use` and reach, as
//!    `support/timing_helpers.rs` says: a method when called on `self` or
//!    on a local or parameter whose type the source names.
//! 4. `duration-hook`: shipped code reads no environment variable or test
//!    hook into a period. A function that reads the environment and gives
//!    a `Duration` is a fault, and so is a string naming a variable
//!    `*_MS`, `*_MILLIS`, `*_SECS`, `*_SECONDS` or `*_TIMEOUT`, such as
//!    `CLIMON2_DAEMON_NO_PROGRESS_MS`.
//! 5. `shipped-real-clock`: shipped code reads `Instant::now` or
//!    `SystemTime::now`, or sleeps, only inside its clock wrappers, so that
//!    a test can move the time it reads. The wrappers ([`timing::CLOCKS`])
//!    are `climon2_platform::clock::{monotonic, wall, rest}`; the daemon's
//!    `RealClock`, `daemon_clock` and `HookedClock`
//!    (`climon2-daemon/src/status/clock.rs`); the monitor's `System`
//!    (`monitor.rs`) and `Moved` (`hooks.rs`) clocks; the client library's
//!    `now` and `Moved` (`climon2-client/src/library/clock.rs`); the
//!    installer's Windows folder swap's `Real` (`climon2-install/src/swap.rs`);
//!    the launcher's Windows hand-off's `System` (`handoff/windows.rs`); the
//!    platform crate's (`handoff.windows.rs`); the Windows pseudoconsole's
//!    `System` (`climon2-platform/src/pty.windows.rs`); the Windows wait's
//!    `System` (`climon2-platform/src/waiting.windows.rs`); the relay's
//!    `LinkClock` (`climon2-relay/src/wire.rs`); and the CLI's `rest`
//!    (`climon2-cli/src/pace.rs`).
//!
//! One file of test code is exempt from rules 1 and 3, by name
//! ([`timing::HOST_TIMINGS`]): the timing of a real host the harness
//! models, VS Code's 250 ms wait as it closes a tab. It stands for what the
//! host does, not a timer of a test.
//!
//! The functions of test code whose subject is the operating system's
//! own clock are exempt from rules 1 and 3 as well, each by name and with
//! its reason ([`os_clock::OS_CLOCK_SUBJECTS`]): the clock seam's contract
//! suite, and the tests that hold a process's start time or a retry's
//! clock against the system's. No clock a test moves can stand in for the
//! one they check. A call of such a function from any other is still a
//! fault.
//!
//! The release-timing suite is outside the rules, by name
//! ([`RELEASE_TIMING`]): `cargo xtask release-timing` holds the real-time
//! bounds that only a release archive can show, for a release archive has
//! no hooks and no test clock drives it (#1820). It runs each scenario
//! against an archive on quiet hardware, never among the tests, and stamps
//! on its own clock the moments the scenario marks with
//! `climon2_test_term::release_timing::mark`, which reads no clock. The
//! scenarios and their marks are test code like the rest, and so are the
//! suite's own unit tests.
//!
//! Test code is every file under a crate's `tests` folder, every `mod
//! tests` and `cfg(test)` module of a crate's `src`, and all of the `src`
//! of a crate that exists only for tests ([`TEST_SUPPORT`]). Shipped code
//! is the rest of the `src` of every other crate but the tools
//! ([`TOOLS`]): `climon2-measure`, whose job is measuring real time, and
//! `xtask`.
//!
//! Code written before the check breaks these rules, so the baseline
//! beside this file allows each file its count for each rule. A count may
//! only go down: more faults than the baseline fail, and so do fewer, until
//! the baseline is lowered. Write it afresh with
//!
//! ```sh
//! CLIMON2_TEST_TIMING_BASELINE=write cargo test -p xtask --test test_timing
//! ```

#[path = "support/timing_os_clock.rs"]
mod os_clock;
#[path = "support/sources.rs"]
mod sources;
#[path = "support/timing.rs"]
mod timing;
#[path = "support/timing_trees.rs"]
mod trees;

use sources::{TEST_SUPPORT, repository};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};
use timing::{Kind, Rule, Source, Violation, violations};
use trees::{CLOCKED, HELPED, HOOKED, RESOLVED};

/// Set to write the baseline from the tree as it stands.
const REGENERATE: &str = "CLIMON2_TEST_TIMING_BASELINE";
const BASELINE: &str = "xtask/tests/test_timing_baseline.txt";
const HEADER: &str = "\
# The timing faults each file may still have, as `<file> <rule> <count>`.
# `cargo test -p xtask --test test_timing` fails when a file has more than
# its count, and when it has fewer: then lower the count, or write this file
# afresh with
#   CLIMON2_TEST_TIMING_BASELINE=write cargo test -p xtask --test test_timing
# A count never goes up: mend the test. xtask/tests/test_timing.rs has the rules.
";

/// The crates that may depend on a test-support crate outside their tests.
const TOOLS: [&str; 2] = ["climon2-measure", "xtask"];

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

/// The release-timing suite's files, which read the real clock to check
/// a release archive's real-time bounds, and are tool code wherever they
/// are.
const RELEASE_TIMING: [&str; 2] = [
    "xtask/src/release_timing.rs",
    "xtask/src/release_timing/bounds.rs",
];

/// What the file at `path`, of the crate named `name`, is for.
fn file_kind(path: &str, name: &str) -> Kind {
    if RELEASE_TIMING.contains(&path) {
        Kind::Tool
    } else {
        kind(name)
    }
}

/// What the crate named `name` is for.
fn kind(name: &str) -> Kind {
    if TEST_SUPPORT.contains(&name) {
        Kind::Support
    } else if TOOLS.contains(&name) {
        Kind::Tool
    } else {
        Kind::Shipped
    }
}

/// One source file read from a tree.
struct Read {
    path: String,
    text: String,
    kind: Kind,
}

impl Read {
    fn source(&self) -> Source<'_> {
        Source {
            path: &self.path,
            text: &self.text,
            kind: self.kind,
        }
    }
}

/// Every source file of the crate in `folder`: its `src` and its `tests`.
fn crate_files(root: &Path, folder: &Path) -> Vec<Read> {
    let mut files = Vec::new();
    rust_files(&folder.join("src"), &mut files);
    rust_files(&folder.join("tests"), &mut files);
    files.sort();
    let named = folder
        .file_name()
        .expect("a crate folder")
        .to_string_lossy();
    let read = files.iter().map(|file| {
        let relative = file.strip_prefix(root).expect("a file of the tree");
        let path = relative.to_string_lossy().replace('\\', "/");
        Read {
            kind: file_kind(&path, &named),
            text: std::fs::read_to_string(file).expect("read source"),
            path,
        }
    });
    read.collect()
}

/// Every timing fault in the tree at `root`: each crate under `crates`,
/// and `xtask`.
fn tree_violations(root: &Path) -> Vec<Violation> {
    let mut crates = folders(&root.join("crates"));
    crates.push(root.join("xtask"));
    let read: Vec<Read> = crates
        .iter()
        .flat_map(|folder| crate_files(root, folder))
        .collect();
    let tree: Vec<Source> = read.iter().map(Read::source).collect();
    violations(&tree)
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
    let found = tree_violations(&repository());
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

/// The faults in the file at `path`, each as `line rule`.
fn faults(path: &str, text: &str) -> Vec<String> {
    let crate_name = path.split('/').nth(1).unwrap_or_default();
    let source = Source {
        path,
        text,
        kind: match crate_name {
            "support" => Kind::Support,
            name => kind(name),
        },
    };
    let found = violations(&[source]);
    let named = found
        .iter()
        .map(|fault| format!("{} {}", fault.line, fault.rule.name()));
    named.collect()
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

const NONE: [&str; 0] = [];

/// A use of real time of every kind, and after `fn allowed` what is none.
const REAL_TIME: &str = r#"
    fn timed(events: &Receiver<()>, stream: &TcpStream) {
        let started = Instant::now();
        let wall = std::time::SystemTime::now();
        let waited = started.elapsed();
        thread::sleep(PAUSE);
        std::thread::sleep(PAUSE);
        sleep(PAUSE);
        loop {
            sleep(PAUSE);
        }
        events.recv_timeout(LONG).unwrap();
        events.recv_deadline(deadline).unwrap();
        thread::park_timeout(LONG);
        condition.wait_timeout(guard, LONG).unwrap();
        condition.wait_timeout_while(guard, LONG, |ready| !*ready).unwrap();
        condition.wait_timeout_ms(guard, 500).unwrap();
        stream.set_read_timeout(Some(LONG)).unwrap();
        stream.set_write_timeout(Some(LONG)).unwrap();
        TcpStream::connect_timeout(&address, LONG).unwrap();
        assert!(Instant::now() < deadline, "{}", started.elapsed().as_secs());
        let clock: fn() -> Instant = Instant::now;
        unsafe { libc::poll(&mut entry, 1, 3_000) };
        unsafe { nix::libc::nanosleep(&pause, std::ptr::null_mut()) };
        unsafe { libc::alarm(5) };
        unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut now) };
        unsafe { WaitForSingleObject(handle, 10_000) };
        thread::sleep_ms(5);
        nix::poll::poll(&mut fds, PollTimeout::from(100u16)).unwrap();
        poll(&mut fds, timeout).unwrap();
        let since = climon2_platform::clock::monotonic();
        let dated = clock::wall().as_secs();
    }
    fn allowed(clock: &StillClock, stream: &TcpStream) {
        let limit = Duration::from_secs(5);
        let now = clock.now();
        clock.set(now + limit);
        stream.set_read_timeout(None).unwrap();
        unsafe { libc::poll(&mut entry, 1, 0) };
        unsafe { libc::poll(&mut entry, 1, -1) };
        unsafe { WaitForSingleObject(handle, INFINITE) };
        let found = poll();
        nix::poll::poll(&mut fds, PollTimeout::ZERO).unwrap();
        poll(&mut fds, PollTimeout::NONE).unwrap();
        thread::park();
        give_up::wait_for("the prompt", || screen.find("$"));
        let start = climon2_platform::clock::epoch();
    }
"#;

#[test]
fn real_time_guard_names_every_use_of_the_real_clock_or_a_real_timer() {
    let lines = [
        3, 4, 5, 6, 7, 8, 10, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 21, 22, 23, 24, 25, 26, 27,
        28, 29, 30, 31, 32,
    ];
    assert_eq!(
        faults("crates/a/tests/timed.rs", REAL_TIME),
        lines.map(|line| format!("{line} real-time"))
    );
}

/// The release-timing suite's files exist, and its real clock is no fault
/// wherever they are; its unit tests are test code like any.
#[test]
fn the_release_timing_suite_is_outside_the_rules_by_name() {
    for path in RELEASE_TIMING {
        assert!(repository().join(path).is_file(), "{path}");
        assert_eq!(file_kind(path, "climon2-e2e"), Kind::Tool, "{path}");
        let suite = Source {
            path,
            text: REAL_TIME,
            kind: file_kind(path, "climon2-e2e"),
        };
        assert!(violations(&[suite]).is_empty(), "{path}");
    }
    let tested = "#[cfg(test)] mod tests { fn paced() { thread::sleep(WAIT); } }";
    let tests = Source {
        path: RELEASE_TIMING[0],
        text: tested,
        kind: file_kind(RELEASE_TIMING[0], "xtask"),
    };
    assert_eq!(violations(&[tests]).len(), 1);
    assert_eq!(
        file_kind("crates/climon2-cli/src/lib.rs", "climon2-cli"),
        Kind::Shipped
    );
}

#[test]
fn a_host_timing_file_may_pause_and_its_callers_use_no_real_time() {
    let model = "pub(super) fn vs_code_close_wait() { thread::sleep(WAIT); }";
    let caller = "fn close() { host_timing::vs_code_close_wait(); }";
    let [file] = timing::HOST_TIMINGS;
    let tree = [
        Source {
            path: file,
            text: model,
            kind: Kind::Support,
        },
        Source {
            path: "crates/climon2-test-term/src/windows/host.rs",
            text: caller,
            kind: Kind::Support,
        },
    ];
    assert!(violations(&tree).is_empty());
    assert_eq!(
        faults("crates/climon2-test-term/src/windows/other.rs", model),
        ["1 real-time"]
    );
}

/// A function whose subject is the system's clock may read it, and so may
/// the helpers it calls; the rest of its file, and a function of the same
/// name in any other file, keep the rules, and so does a call of it.
#[test]
fn a_function_whose_subject_is_the_system_clock_may_read_it_by_name() {
    let text = "
        fn boot_clock_since_epoch() { unsafe { libc::clock_gettime(BOOT, &mut now) }; }
        fn linux_identity_handles_arbitrary_name_bytes_and_uses_epoch_microseconds() {
            let before = boot_clock_since_epoch();
            thread::sleep(PAUSE);
        }
        fn other() { boot_clock_since_epoch(); }
    ";
    let listed = "crates/climon2-platform/tests/process_linux.rs";
    assert!(os_clock::subject(listed, "boot_clock_since_epoch"));
    assert_eq!(faults(listed, text), ["7 real-time-helper"]);
    assert_eq!(
        faults("crates/climon2-platform/tests/process_unix.rs", text),
        [
            "2 real-time",
            "4 real-time-helper",
            "5 real-time",
            "7 real-time-helper"
        ]
    );
}

/// The lines of each function named `name` in `text`, at any depth.
fn function_lines(text: &str, name: &str) -> Vec<std::ops::RangeInclusive<usize>> {
    use syn::{spanned::Spanned, visit::Visit};
    struct Found<'a>(&'a str, Vec<std::ops::RangeInclusive<usize>>);
    impl<'ast> Visit<'ast> for Found<'_> {
        fn visit_item_fn(&mut self, item: &'ast syn::ItemFn) {
            if item.sig.ident == self.0 {
                let span = item.span();
                self.1.push(span.start().line..=span.end().line);
            }
            syn::visit::visit_item_fn(self, item);
        }
    }
    let mut found = Found(name, Vec::new());
    found.visit_file(&syn::parse_file(text).expect("Rust"));
    found.1
}

/// Each function on the list of the system clock's subjects has its
/// reason, is listed once, and still reads real time: under any other
/// name its file has a fault inside it.
#[test]
fn each_subject_of_the_system_clock_is_listed_once_with_its_reason() {
    let listed = &os_clock::OS_CLOCK_SUBJECTS;
    for (at, entry) in listed.iter().enumerate() {
        let named = format!("{} {}", entry.file, entry.function);
        assert!(entry.reason.split_whitespace().count() >= 8, "{named}");
        let again = listed[at + 1..]
            .iter()
            .any(|other| (other.file, other.function) == (entry.file, entry.function));
        assert!(!again, "{named} is listed twice");
        let text = std::fs::read_to_string(repository().join(entry.file)).expect("{named}");
        let functions = function_lines(&text, entry.function);
        assert!(!functions.is_empty(), "{named}: no such function");
        let unlisted = entry.file.replace(".rs", ".unlisted.rs");
        let timed: Vec<usize> = faults(&unlisted, &text)
            .iter()
            .filter_map(|fault| {
                let (line, rule) = fault.split_once(' ')?;
                rule.starts_with("real-time").then(|| line.parse().ok())?
            })
            .collect();
        for lines in functions {
            let reads = timed.iter().any(|line| lines.contains(line));
            assert!(reads, "{named} reads no real time: take it off the list");
        }
    }
}

#[test]
fn real_time_is_allowed_in_give_up_code_and_only_there() {
    let found = faults("crates/a/tests/support/give_up.rs", REAL_TIME);
    assert!(!found.is_empty());
    let real: Vec<&String> = found
        .iter()
        .filter(|fault| fault.ends_with("real-time"))
        .collect();
    assert_eq!(real, Vec::<&String>::new());

    let given_up = r#"
        //! The limit only ends a hung test.
        const LIMIT: Duration = Duration::from_secs(300);
        const PAUSE: Duration = Duration::from_millis(10);
        pub fn wait_for<T>(what: &str, mut poll: impl FnMut() -> Option<T>) -> T {
            let started = Instant::now();
            loop {
                if let Some(found) = poll() {
                    return found;
                }
                assert!(started.elapsed() < LIMIT, "gave up waiting for {what}");
                thread::sleep(PAUSE);
            }
        }
    "#;
    assert_eq!(faults("crates/a/tests/support/give_up.rs", given_up), NONE);
    assert_eq!(faults("crates/a/tests/give_up.rs", given_up), NONE);
    assert_eq!(faults("crates/support/src/give_up.rs", given_up), NONE);
    // Any other name is test code like the rest.
    assert_eq!(
        faults("crates/a/tests/support/waits.rs", given_up),
        ["6 real-time", "11 real-time", "12 real-time"]
    );
    assert_eq!(
        faults("crates/a/tests/give_up/mod.rs", given_up),
        ["6 real-time", "11 real-time", "12 real-time"]
    );
}

#[test]
fn give_up_guard_names_each_public_function_that_takes_a_time() {
    let source = r#"
        pub fn wait_within(what: &str, limit: Duration) {}
        pub(crate) fn wait_until(deadline: Instant) {}
        pub fn wait_or(limit: Option<std::time::Duration>, since: SystemTime) {}
        impl Waiter {
            pub fn within(&self, limit: &Duration) {}
            fn paced(&self, pause: Duration) {}
        }
        fn waiting(what: &str, waited: impl Fn() -> Duration) {}
        pub fn wait_for<T>(what: &str, poll: impl FnMut() -> Option<T>) -> T {}
    "#;
    assert_eq!(
        faults("crates/a/tests/give_up.rs", source),
        [
            "2 give-up-parameter",
            "3 give-up-parameter",
            "4 give-up-parameter",
            "4 give-up-parameter",
            "6 give-up-parameter",
        ]
    );
}

#[test]
fn give_up_guard_names_each_limit_that_is_no_constant_of_a_minute_or_more() {
    let source = r#"
        const LIMIT: Duration = Duration::from_secs(300);
        const SOON: Duration = Duration::from_secs(5);
        const MINUTES: u64 = 2;
        static SETTLE: Duration = Duration::from_secs(MINUTES * 60);
        const ITSELF: Duration = ITSELF;
        fn short(started: Instant, events: &Receiver<()>) {
            assert!(started.elapsed() < SOON);
            if started.elapsed() >= SOON {
                panic!("gave up");
            }
            assert!(started.elapsed() >= Duration::from_millis(59_999), "ended early");
            let deadline = Instant::now() + SOON;
            while Instant::now() < deadline {}
            assert!(SOON + SOON > started.elapsed());
            events.recv_timeout(SOON).unwrap();
            stream.set_read_timeout(Some(LIMIT / 6)).unwrap();
            condition.wait_timeout_while(guard, SOON, |ready| !*ready).unwrap();
            events.recv_timeout(deadline - Instant::now()).unwrap();
            let wait = LIMIT;
            {
                let wait = SOON;
                thread::park_timeout(wait);
            }
            for _ in 0..3 {
                events.recv_timeout(SOON).unwrap();
            }
        }
        fn unread(started: Instant, limit: Duration, events: &Receiver<()>) {
            assert!(started.elapsed() < limit);
            assert!(started.elapsed() < support::TIMEOUT);
            assert!(started.elapsed() < budget());
            assert!(started.elapsed().as_millis() < 500);
            assert!(started.elapsed() < ITSELF);
            assert!(started.elapsed() < LIMIT * LIMIT);
            assert!(started.elapsed() < LIMIT + 60);
            assert!(started.elapsed() < LIMIT / SOON);
            events.recv_timeout(self.wait).unwrap();
            let pause = |LIMIT| events.recv_timeout(LIMIT);
            events.recv_timeout(Duration::from_weeks(1)).unwrap();
        }
        fn long(started: Instant, events: &Receiver<()>) {
            assert!(started.elapsed() < LIMIT, "gave up");
            if started.elapsed() > 2 * LIMIT - SOON {
                panic!("gave up");
            }
            assert!(started.elapsed() < Duration::from_secs(60));
            assert!(started.elapsed() < Duration::from_millis(60_000) + Duration::from_micros(1));
            assert!(started.elapsed() < Duration::from_nanos(60_000_000_000));
            assert!(started.elapsed() < (SETTLE));
            assert!(started.elapsed() < Duration::from_secs_f64(60.5));
            let deadline = Instant::now().checked_add(LIMIT).unwrap();
            while Instant::now() < deadline {}
            events.recv_timeout(LIMIT).unwrap();
            events.recv_timeout(deadline - Instant::now()).unwrap();
            events.recv_deadline(deadline).unwrap();
            events.recv_timeout(deadline.saturating_duration_since(Instant::now()));
            events.recv_timeout(LIMIT.saturating_sub(SOON)).unwrap();
            events.recv_timeout(Duration::MAX).unwrap();
            stream.set_read_timeout(None).unwrap();
            condition.wait_timeout_while(guard, LIMIT, |ready| !*ready).unwrap();
            assert!(count < 5 && SOON < LIMIT);
            let wait = LIMIT;
            if starved() { let wait = SOON; }
            events.recv_timeout(wait).unwrap();
        }
        fn polled(events: &Receiver<()>) {
            loop {
                if events.recv_timeout(Duration::from_millis(10)).is_ok() {
                    break;
                }
            }
            while events.recv_timeout(SOON).is_err() {
                stream.set_read_timeout(Some(SOON)).unwrap();
            }
        }
    "#;
    let lines = [
        8, 9, 12, 14, 15, 16, 17, 18, 19, 23, 26, 30, 31, 32, 33, 34, 35, 36, 37, 38, 39, 40, 73,
    ];
    assert_eq!(
        faults("crates/a/tests/give_up.rs", source),
        lines.map(|line| format!("{line} give-up-limit"))
    );
}

#[test]
fn give_up_guard_names_each_sleep_outside_a_poll() {
    let source = r#"
        const PAUSE: Duration = Duration::from_millis(10);
        fn paced() {
            thread::sleep(PAUSE);
            std::thread::sleep(Duration::from_secs(300));
            for _ in 0..3 {
                sleep(PAUSE);
            }
            while { sleep(PAUSE); !done() } {}
            loop {
                fn nested() { sleep(PAUSE); }
            }
        }
        fn polled() {
            loop {
                if done() { break; }
                thread::sleep(PAUSE);
            }
            while !done() {
                sleep(PAUSE);
            }
        }
    "#;
    assert_eq!(
        faults("crates/a/tests/give_up.rs", source),
        [
            "4 give-up-sleep",
            "5 give-up-sleep",
            "7 give-up-sleep",
            "9 give-up-sleep",
            "11 give-up-sleep",
        ]
    );
}

#[test]
fn only_test_code_is_held_to_the_rules() {
    let shipped = r#"
        fn shipped() {
            thread::sleep(WAIT);
            let started = Instant::now();
        }
        mod inner {
            #[cfg(test)]
            mod checks {
                fn paced() { sleep(WAIT); }
            }
            #[cfg(not(test))]
            mod real {
                fn paced() { sleep(WAIT); }
            }
        }
        #[cfg(test)]
        mod tests {
            #[test]
            fn paced() {
                thread::sleep(WAIT);
            }
        }
    "#;
    // The rest of a shipped crate's `src` is shipped code.
    let inline = [
        "3 shipped-real-clock",
        "4 shipped-real-clock",
        "9 real-time",
        "13 shipped-real-clock",
        "20 real-time",
    ];
    assert_eq!(faults("crates/a/src/lib.rs", shipped), inline);
    // A product's own `give_up.rs` is no give-up code: its tests are tests.
    assert_eq!(faults("crates/a/src/give_up.rs", shipped), inline);
    // A tool's `src` is neither.
    assert_eq!(
        faults("crates/climon2-measure/src/lib.rs", shipped),
        ["9 real-time", "20 real-time"]
    );
    assert_eq!(
        faults("crates/a/src/records/tests/replay.rs", shipped),
        [
            "3 real-time",
            "4 real-time",
            "9 real-time",
            "13 real-time",
            "20 real-time"
        ]
    );
    // All of a test-support crate is test code.
    assert_eq!(
        faults("crates/support/src/lib.rs", shipped),
        [
            "3 real-time",
            "4 real-time",
            "9 real-time",
            "13 real-time",
            "20 real-time"
        ]
    );
}

#[test]
fn a_fault_says_what_it_found() {
    let details = |path: &str, text: &str| -> Vec<String> {
        let source = Source {
            path,
            text,
            kind: Kind::Shipped,
        };
        let found = violations(&[source]);
        found.into_iter().map(|fault| fault.detail).collect()
    };
    let test = "fn waits() { thread::sleep(PAUSE); let started = std::time::Instant::now(); }";
    assert_eq!(
        details("crates/a/tests/said.rs", test),
        [
            "`sleep` uses real time",
            "`std::time::Instant::now` reads the real clock",
        ]
    );
    let given_up = r#"
        pub fn wait(limit: Option<Duration>) {
            events.recv_timeout(Duration::from_millis(2800));
            assert!(started.elapsed() < budget());
            sleep(PAUSE);
        }
    "#;
    assert_eq!(
        details("crates/a/tests/give_up.rs", given_up),
        [
            "public `wait` takes a `Option<Duration>`",
            "the timeout `Duration::from_millis(2800)` of `recv_timeout` is 2.8 s",
            "the bound `budget()` is no constant of this file",
            "`sleep` outside a polling `loop` or `while`",
        ]
    );
}

/// What `cargo metadata` says of the workspace, without building or
/// fetching anything.
fn metadata() -> serde_json::Value {
    let output = std::process::Command::new(env!("CARGO"))
        .args([
            "metadata",
            "--offline",
            "--no-deps",
            "--format-version",
            "1",
        ])
        .current_dir(repository())
        .output()
        .expect("run cargo metadata");
    assert!(output.status.success(), "{output:?}");
    serde_json::from_slice(&output.stdout).expect("Cargo metadata JSON")
}

/// Each dependency of `package` on a test-support crate outside the
/// package's tests, as `<package> -> <crate>`.
fn support_edges(package: &serde_json::Value) -> Vec<String> {
    let name = package["name"].as_str().expect("a package name");
    let dependencies = package["dependencies"].as_array().expect("dependencies");
    let outside = dependencies
        .iter()
        .filter(|dependency| dependency["kind"] != "dev");
    let on = outside.map(|dependency| dependency["name"].as_str().expect("a name"));
    on.filter(|on| TEST_SUPPORT.contains(on))
        .map(|on| format!("{name} -> {on}"))
        .collect()
}

#[test]
fn no_shipped_crate_depends_on_a_test_support_crate_outside_its_tests() {
    let metadata = metadata();
    let packages = metadata["packages"].as_array().expect("packages");
    let shipped = packages.iter().filter(|package| {
        let name = package["name"].as_str().expect("a package name");
        !TEST_SUPPORT.contains(&name) && !TOOLS.contains(&name)
    });
    let edges: Vec<String> = shipped.flat_map(support_edges).collect();
    assert_eq!(edges, Vec::<String>::new());
    for name in TEST_SUPPORT {
        assert!(repository().join("crates").join(name).is_dir(), "{name}");
    }
}

#[test]
fn ratchet_names_each_fault_of_a_file_with_more_than_its_baseline() {
    let found = [
        fault("crates/a/tests/a.rs", 4, Rule::RealTime),
        fault("crates/a/tests/a.rs", 9, Rule::RealTime),
        fault("crates/a/tests/a.rs", 12, Rule::GiveUpLimit),
        fault("crates/a/tests/b.rs", 3, Rule::GiveUpSleep),
    ];
    let allowed =
        "# a comment\n\ncrates/a/tests/a.rs real-time 1\ncrates/a/tests/a.rs give-up-limit 1\n";
    assert_eq!(
        ratchet(&found, allowed),
        [
            format!(
                "crates/a/tests/a.rs: real-time has 2, the baseline allows 1. AGENTS.md: {}\
                 \n  crates/a/tests/a.rs:4: a fault\n  crates/a/tests/a.rs:9: a fault",
                Rule::RealTime.sentence()
            ),
            format!(
                "crates/a/tests/b.rs: give-up-sleep has 1, the baseline allows 0. AGENTS.md: {}\
                 \n  crates/a/tests/b.rs:3: a fault",
                Rule::GiveUpSleep.sentence()
            ),
        ]
    );
    assert!(
        Rule::RealTime
            .sentence()
            .starts_with("\"Tests use no real timers.\"")
    );
}

#[test]
fn ratchet_asks_for_a_lower_baseline_when_a_file_has_fewer() {
    let found = [fault("crates/a/tests/a.rs", 4, Rule::RealTime)];
    let allowed = "crates/a/tests/a.rs real-time 3\ncrates/a/tests/gone.rs give-up-parameter 2\n";
    assert_eq!(
        ratchet(&found, allowed),
        [
            "crates/a/tests/a.rs: real-time has 1, the baseline allows 3: lower the baseline to 1",
            "crates/a/tests/gone.rs: give-up-parameter has 0, the baseline allows 2: lower the baseline to 0",
        ]
    );
}

#[test]
fn a_written_baseline_allows_exactly_what_was_found() {
    let found = [
        fault("crates/a/tests/a.rs", 4, Rule::RealTime),
        fault("crates/a/tests/a.rs", 9, Rule::RealTime),
        fault("crates/a/tests/a.rs", 12, Rule::GiveUpSleep),
    ];
    let written = baseline(&found);
    assert_eq!(
        written.strip_prefix(HEADER),
        Some("crates/a/tests/a.rs real-time 2\ncrates/a/tests/a.rs give-up-sleep 1\n")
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

/// The faults of each rule in a tree of `files`, each as `<file>:<line>`.
fn tree_faults(files: &[(&str, &str)], rule: Rule) -> Vec<String> {
    let root = tempfile::tempdir().expect("a fixture tree");
    std::fs::create_dir(root.path().join("crates")).expect("its crates");
    for (path, text) in files {
        let file = root.path().join(path);
        std::fs::create_dir_all(file.parent().expect("a folder")).expect("its folder");
        std::fs::write(file, text).expect("write a fixture file");
    }
    let found = tree_violations(root.path());
    let named = found.iter().filter(|fault| fault.rule == rule);
    named
        .map(|fault| format!("{}:{}", fault.path, fault.line))
        .collect()
}

#[test]
fn real_time_helper_guard_names_each_call_of_a_helper_that_uses_real_time() {
    let at = |lines: &[usize]| -> Vec<String> {
        let each = lines
            .iter()
            .map(|line| format!("crates/a/tests/lifecycle.rs:{line}"));
        each.collect()
    };
    // `harness.ready()`, on line 20, is a method of a value bound to
    // `Harness::start()`, so it is matched.
    let mut expected = at(&[7, 11, 16, 17, 18, 19, 20, 21, 23]);
    // Another test binary reaches the shared `support` folder, but neither
    // the other's helpers nor its own `settled`.
    expected.push("crates/a/tests/other.rs:4".to_owned());
    assert_eq!(tree_faults(&HELPED, Rule::RealTimeHelper), expected);
}

#[test]
fn real_time_helper_guard_resolves_support_helpers_by_path_and_type() {
    // `finish` on line 17 is the support folder's, which reads no clock,
    // not the private one of `climon2-test-term`; `relay` on line 21 is
    // bound again to a value of unknown type.
    let lines = [7, 13, 14, 15, 16, 23, 25];
    let mut expected = lines
        .map(|line| format!("crates/climon2-e2e/tests/pair.rs:{line}"))
        .to_vec();
    // The helpers' own calls of each other.
    expected.extend(
        [
            "crates/climon2-e2e/tests/support/pair.rs:3",
            "crates/climon2-e2e/tests/support/pair.rs:5",
        ]
        .map(str::to_owned),
    );
    assert_eq!(tree_faults(&RESOLVED, Rule::RealTimeHelper), expected);
}

#[test]
fn real_time_helper_guard_passes_a_tree_whose_helpers_use_no_real_time() {
    let clean = [
        (
            "crates/a/tests/lifecycle.rs",
            r#"
            fn wait_contents(path: &Path) -> Vec<u8> {
                give_up::wait_for("the contents", || fs::read(path).ok())
            }
            fn advanced(clock: &StillClock) { clock.advance(LIMIT); }
            #[test]
            fn contents() {
                wait_contents(&report);
                advanced(&clock);
                thread::sleep(PAUSE);
                harness.pause();
            }
            "#,
        ),
        HELPED[3],
    ];
    assert_eq!(tree_faults(&clean, Rule::RealTimeHelper), NONE);
    // The test's own sleep is a fault of its own rule.
    assert_eq!(
        tree_faults(&clean, Rule::RealTime),
        ["crates/a/tests/lifecycle.rs:10"]
    );
}

#[test]
fn duration_hook_guard_names_each_period_shipped_code_reads_from_the_environment() {
    assert_eq!(
        tree_faults(&HOOKED, Rule::DurationHook),
        [
            "crates/a/src/connection.rs:4",
            "crates/a/src/connection.rs:5",
            "crates/a/src/connection.rs:7",
            "crates/a/src/connection.rs:15",
        ]
    );
    let clean = [(
        HOOKED[0].0,
        "const NO_PROGRESS: Duration = Duration::from_secs(5);",
    )];
    assert_eq!(tree_faults(&clean, Rule::DurationHook), NONE);
}

#[test]
fn shipped_real_clock_guard_names_each_real_clock_outside_the_clock_wrappers() {
    assert_eq!(
        tree_faults(&CLOCKED, Rule::ShippedRealClock),
        [
            "crates/a/src/connection.rs:2",
            "crates/a/src/connection.rs:3",
            "crates/a/src/connection.rs:4",
            "crates/a/src/connection.rs:5",
            "crates/a/src/connection.rs:5",
            "crates/a/src/connection.rs:7",
            "crates/climon2-monitor/src/monitor.rs:6",
            "crates/climon2-platform/src/clock.rs:4",
        ]
    );
    let clean = [
        CLOCKED[3],
        CLOCKED[4],
        (
            CLOCKED[1].0,
            "pub fn monotonic() -> Duration { Instant::now().elapsed() }",
        ),
        (
            CLOCKED[0].0,
            "fn stalled(&self, now: Instant) -> bool { now >= self.last }",
        ),
    ];
    assert_eq!(tree_faults(&clean, Rule::ShippedRealClock), NONE);
}

#[test]
fn each_clock_wrapper_names_a_function_or_type_its_file_has() {
    for (path, name) in timing::CLOCKS {
        let text = std::fs::read_to_string(repository().join(path)).expect(path);
        let defined = [
            format!("fn {name}("),
            format!(" for {name} {{"),
            format!("impl {name} {{"),
        ];
        assert!(
            defined
                .iter()
                .any(|written| text.contains(written.as_str())),
            "{path} has no {name}"
        );
    }
}
