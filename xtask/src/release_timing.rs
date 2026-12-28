//! `cargo xtask release-timing --archive <archive>`: the real-time bounds
//! that can be checked only against a release archive (#1820).
//!
//! A release archive has no test hooks, so no test clock drives it, and the
//! ordinary suites check against it only that a thing happens, with a
//! give-up that just ends a hung test; in a test build they check its exact
//! timing on a hook clock. The bound in real time lives here instead, each
//! one an entry of [`bounds::BOUNDS`]: the scenario that shows it, the two
//! moments the scenario marks with `climon2_test_term::release_timing::mark`,
//! and the least and the most real time allowed between them.
//!
//! The suite runs each scenario of this system once, as `cargo test` of
//! that one test with `CLIMON2_E2E_ARCHIVE`, and stamps the scenario's
//! marks on its own clock as they arrive. A scenario that fails, a mark
//! that never comes and a bound outside its limits all fail the suite.
//!
//! Two kinds of entry stretch that. A scenario that needs a test hook to
//! reach its moment, though the bound is real time in a test build too,
//! runs against the workspace's own test build ([`Build::Hooked`]). And a
//! scenario that must let real time pass, as one holding that nothing
//! happens for a while, holds a mark ([`bounds::HOLDS`]): the suite
//! answers that mark only once the hold's time has passed. It
//! reads the real clock, so it runs only on quiet hardware, never in the
//! test suites: CI runs it on the owner's own machines, never while a
//! quality gate loads them (`.github/workflows/release-timing.yml`).
//! `xtask/tests/test_timing.rs` states that its source is outside the
//! timing rules.

mod bounds;

use std::{
    ffi::OsString,
    io::{self, BufRead, BufReader, Write},
    net::TcpListener,
    path::Path,
    process::Command,
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

/// The variable naming the suite's address for the scenario's marks,
/// as `climon2_test_term::release_timing::VARIABLE`.
const MARKS: &str = "CLIMON2_RELEASE_TIMING";

/// An operating system a scenario runs on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum System {
    Linux,
    Macos,
    Windows,
}

impl System {
    /// The system this suite runs on.
    fn current() -> Self {
        if cfg!(windows) {
            System::Windows
        } else if cfg!(target_os = "macos") {
            System::Macos
        } else {
            System::Linux
        }
    }
}

/// The Unix systems, where the end-to-end suite runs.
pub(crate) const UNIX: &[System] = &[System::Linux, System::Macos];
/// Windows alone, where the CLI's Windows suites run.
pub(crate) const WINDOWS: &[System] = &[System::Windows];

/// The binaries a scenario runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Build {
    /// The release archive's.
    Archive,
    /// The workspace's own test build, with its test hooks, for a scenario
    /// that cannot reach its moment without one. Its bound holds in real
    /// time in a test build too.
    Hooked,
}

/// One test of a package's test target, which marks the moments of the
/// bounds it shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Scenario {
    pub package: &'static str,
    pub target: &'static str,
    pub test: &'static str,
    pub systems: &'static [System],
    pub build: Build,
}

/// Which of a scenario's marks a bound counts from or to.
#[derive(Clone, Copy, Debug)]
pub(crate) enum At {
    /// The `nth` mark of the name, counting from 1.
    Nth(&'static str, usize),
    /// The last mark of the name that came before the bound's end.
    Last(&'static str),
    /// Each mark of the name, paired in order with each of the end's, which
    /// must be `Each` too: the bound holds for every pair.
    Each(&'static str),
    /// The earliest of these.
    Earliest(&'static [At]),
}

impl At {
    /// The first mark named `mark`.
    pub const fn first(mark: &'static str) -> Self {
        At::Nth(mark, 1)
    }
}

/// A real-time bound: what the spec says, the scenario that shows it, the
/// marks it runs between, and the least and the most it may take. The
/// least holds inclusively, the most exclusively: `at_least <= took <
/// under`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Bound {
    pub said: &'static str,
    pub scenario: Scenario,
    pub from: At,
    pub to: At,
    pub at_least: Option<Duration>,
    pub under: Option<Duration>,
}

/// A mark the suite answers only once `time` has passed since it came, or
/// since the first mark named `since` came when there is one: what the
/// spec says, the scenario that holds it and the mark's name.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Hold {
    pub said: &'static str,
    pub scenario: Scenario,
    pub mark: &'static str,
    pub since: Option<&'static str>,
    pub time: Duration,
}

/// A scenario's marks in the order they came, each with when it came.
type Marks = Vec<(String, Duration)>;

/// When each mark named `mark` came, in order.
fn named(marks: &Marks, mark: &str) -> Vec<Duration> {
    let named = marks.iter().filter(|(name, _)| name == mark);
    named.map(|(_, when)| *when).collect()
}

/// When the `at` mark came, for a bound that ends at `end`.
fn when(marks: &Marks, at: At, end: Duration) -> Result<Duration, String> {
    let found = match at {
        At::Nth(mark, nth) => named(marks, mark).get(nth - 1).copied(),
        At::Last(mark) => named(marks, mark).into_iter().rfind(|when| *when <= end),
        At::Each(_) => return Err("each mark pairs only with each mark".to_owned()),
        At::Earliest(ats) => {
            let all: Result<Vec<_>, _> = ats.iter().map(|at| when(marks, *at, end)).collect();
            all?.into_iter().min()
        }
    };
    found.ok_or_else(|| format!("mark {at:?} never came; marks: {marks:?}"))
}

/// The start and end of each span `bound` holds for in `marks`.
fn spans(bound: &Bound, marks: &Marks) -> Result<Vec<(Duration, Duration)>, String> {
    if let (At::Each(from), At::Each(to)) = (bound.from, bound.to) {
        let (starts, ends) = (named(marks, from), named(marks, to));
        if starts.is_empty() || starts.len() != ends.len() {
            return Err(format!("{from:?} and {to:?} do not pair; marks: {marks:?}"));
        }
        return Ok(starts.into_iter().zip(ends).collect());
    }
    let end = when(marks, bound.to, Duration::MAX)?;
    Ok(vec![(when(marks, bound.from, end)?, end)])
}

/// How long `bound` took in `marks`, each time it holds, or why it failed.
fn verdict(bound: &Bound, marks: &Marks) -> Result<Vec<Duration>, String> {
    spans(bound, marks)?
        .into_iter()
        .map(|(start, end)| within(bound, start, end))
        .collect()
}

/// How long a span of `bound` from `start` to `end` took, or why it failed.
fn within(bound: &Bound, start: Duration, end: Duration) -> Result<Duration, String> {
    let took = end
        .checked_sub(start)
        .ok_or("its end was marked before its start")?;
    if bound.at_least.is_some_and(|least| took < least) {
        return Err(format!("{took:?}, sooner than {:?}", bound.at_least));
    }
    if bound.under.is_some_and(|most| took >= most) {
        return Err(format!("{took:?}, not under {:?}", bound.under));
    }
    Ok(took)
}

/// Each of `scenarios` that runs on `system`, once, in order.
fn scenarios(scenarios: impl IntoIterator<Item = Scenario>, system: System) -> Vec<Scenario> {
    let mut found: Vec<Scenario> = Vec::new();
    for scenario in scenarios {
        if scenario.systems.contains(&system) && !found.contains(&scenario) {
            found.push(scenario);
        }
    }
    found
}

/// Every scenario of the bounds and the holds.
fn every_scenario() -> impl Iterator<Item = Scenario> {
    let bounds = bounds::BOUNDS.iter().map(|bound| bound.scenario);
    bounds.chain(bounds::HOLDS.iter().map(|hold| hold.scenario))
}

/// How long the suite holds the mark `name`, which came `came` after
/// `marks`, before it answers it.
fn held(holds: &[Hold], name: &str, marks: &Marks, came: Duration) -> Duration {
    let Some(hold) = holds.iter().find(|hold| hold.mark == name) else {
        return Duration::ZERO;
    };
    let since = hold
        .since
        .and_then(|since| named(marks, since).first().copied());
    (since.unwrap_or(came) + hold.time).saturating_sub(came)
}

/// Cargo running `scenario` alone against `archive`, or against the test
/// build when it is [`Build::Hooked`], marking at `address`.
fn command(
    cargo: &str,
    root: &Path,
    scenario: Scenario,
    archive: &OsString,
    address: &str,
) -> Command {
    let mut command = Command::new(cargo);
    command
        .args(["test", "--locked", "-p", scenario.package])
        .args(["--test", scenario.target, "--", "--exact", scenario.test])
        .args(["--test-threads=1", "--nocapture"])
        .env(MARKS, address)
        .current_dir(root);
    if scenario.build == Build::Archive {
        command.env("CLIMON2_E2E_ARCHIVE", archive);
    }
    command
}

/// Stamps each mark that comes to `listener` with the time `now` reads as
/// it comes, and answers it: a mark `holds` names once its time has
/// passed, on a thread of its own, so other marks are stamped meanwhile.
fn stamp(
    listener: TcpListener,
    now: impl Fn() -> Duration,
    marks: Arc<Mutex<Marks>>,
    holds: &'static [Hold],
) {
    for stream in listener.incoming() {
        let Ok(mut stream) = stream else { continue };
        let mut name = String::new();
        if BufReader::new(&stream).read_line(&mut name).is_err() {
            continue;
        }
        let came = now();
        let name = name.trim_end().to_owned();
        let mut marked = marks.lock().unwrap();
        let time = held(holds, &name, &marked, came);
        marked.push((name, came));
        drop(marked);
        thread::spawn(move || {
            thread::sleep(time);
            let _ = stream.write_all(b"+");
        });
    }
}

/// Why each bound and hold of `scenario` failed in `marked`; says each
/// that held.
fn judged(scenario: Scenario, marked: &Marks) -> Vec<String> {
    let mut failed = Vec::new();
    let bounds = bounds::BOUNDS
        .iter()
        .filter(|bound| bound.scenario == scenario);
    for bound in bounds {
        match verdict(bound, marked) {
            Ok(took) => println!("release-timing: ok {took:?}: {}", bound.said),
            Err(why) => failed.push(format!("{}: {why}", bound.said)),
        }
    }
    let holds = bounds::HOLDS
        .iter()
        .filter(|hold| hold.scenario == scenario);
    for hold in holds {
        let came = |mark| !named(marked, mark).is_empty();
        match !(came(hold.mark) && hold.since.is_none_or(came)) {
            false => println!("release-timing: held {:?}: {}", hold.time, hold.said),
            true => failed.push(format!(
                "{}: its hold {:?} never came",
                hold.said, hold.mark
            )),
        }
    }
    failed
}

/// `--archive <archive>`.
fn archive(args: &[OsString]) -> io::Result<OsString> {
    match args {
        [flag, archive] if flag == "--archive" && !archive.is_empty() => Ok(archive.clone()),
        _ => Err(io::Error::other(
            "usage: release-timing --archive <archive>",
        )),
    }
}

pub(crate) fn run(root: &Path, args: &[OsString]) -> io::Result<()> {
    let archive = archive(args)?;
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let address = listener.local_addr()?.to_string();
    let marks = Arc::new(Mutex::new(Marks::new()));
    let stamped = Arc::clone(&marks);
    let origin = Instant::now();
    thread::spawn(move || {
        stamp(listener, move || origin.elapsed(), stamped, &bounds::HOLDS);
    });
    let mut failed = Vec::new();
    for scenario in scenarios(every_scenario(), System::current()) {
        marks.lock().unwrap().clear();
        let status = command(env!("CARGO"), root, scenario, &archive, &address).status()?;
        if !status.success() {
            failed.push(format!(
                "{}: the scenario failed with {status}",
                scenario.test
            ));
            continue;
        }
        let marked = marks.lock().unwrap().clone();
        failed.extend(judged(scenario, &marked));
    }
    if failed.is_empty() {
        return Ok(());
    }
    for failure in &failed {
        eprintln!("release-timing: FAILED {failure}");
    }
    Err(io::Error::other(format!(
        "{} release-timing bounds failed",
        failed.len()
    )))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpStream;

    const SCENARIO: Scenario = Scenario {
        package: "climon2-e2e",
        target: "hostile",
        test: "exits",
        systems: UNIX,
        build: Build::Archive,
    };

    fn bound(at_least: Option<u64>, under: Option<u64>) -> Bound {
        Bound {
            said: "exits in time",
            scenario: SCENARIO,
            from: At::first("asked"),
            to: At::Nth("exited", 2),
            at_least: at_least.map(Duration::from_millis),
            under: under.map(Duration::from_millis),
        }
    }

    fn marks(marks: &[(&str, u64)]) -> Marks {
        let owned = marks
            .iter()
            .map(|(name, millis)| ((*name).to_owned(), Duration::from_millis(*millis)));
        owned.collect()
    }

    /// A bound runs from its start's mark to its end's, each the one of
    /// that name it counts; the least is inclusive and the most exclusive.
    #[test]
    fn a_bound_counts_between_its_named_marks() {
        let marked = marks(&[
            ("exited", 50),
            ("asked", 100),
            ("other", 150),
            ("exited", 2100),
        ]);
        let took = vec![Duration::from_millis(2000)];
        assert_eq!(
            verdict(&bound(Some(2000), Some(2001)), &marked),
            Ok(took.clone())
        );
        assert_eq!(verdict(&bound(None, None), &marked), Ok(took));
        let sooner = verdict(&bound(Some(2001), None), &marked).unwrap_err();
        assert!(sooner.contains("sooner than"), "{sooner}");
        let later = verdict(&bound(None, Some(2000)), &marked).unwrap_err();
        assert!(later.contains("not under"), "{later}");
    }

    /// A mark that never came, or an end marked before its start, fails.
    #[test]
    fn a_missing_or_reversed_mark_fails_the_bound() {
        let once = verdict(&bound(None, None), &marks(&[("asked", 0), ("exited", 1)]));
        assert!(once.unwrap_err().contains("Nth(\"exited\", 2) never came"));
        let reversed = marks(&[("exited", 0), ("exited", 1), ("asked", 5)]);
        assert!(
            verdict(&bound(None, None), &reversed)
                .unwrap_err()
                .contains("before its start")
        );
    }

    /// Each scenario runs once, only on its systems.
    #[test]
    fn each_scenario_of_this_system_runs_once() {
        let windows = Scenario {
            systems: WINDOWS,
            ..SCENARIO
        };
        let both = [
            bound(None, None),
            bound(Some(1), None),
            Bound {
                scenario: windows,
                ..bound(None, None)
            },
        ];
        let of = || both.iter().map(|bound| bound.scenario);
        assert_eq!(scenarios(of(), System::Linux), [SCENARIO]);
        assert_eq!(scenarios(of(), System::Windows), [windows]);
    }

    /// From the last of a name before the end: a mark of that name after
    /// the end does not count.
    #[test]
    fn the_last_mark_counts_only_before_the_end() {
        let last = Bound {
            from: At::Last("heard"),
            to: At::first("lost"),
            ..bound(Some(15), None)
        };
        let marked = marks(&[("heard", 1), ("heard", 5), ("lost", 20), ("heard", 30)]);
        assert_eq!(verdict(&last, &marked), Ok(vec![Duration::from_millis(15)]));
        let late = marks(&[("heard", 1), ("heard", 6), ("lost", 20)]);
        assert!(verdict(&last, &late).unwrap_err().contains("sooner"));
        let none = verdict(&last, &marks(&[("lost", 20), ("heard", 30)]));
        assert!(none.unwrap_err().contains("never came"));
    }

    /// The earliest of several counts, and each of them must have come.
    #[test]
    fn the_earliest_of_several_counts() {
        const EITHER: &[At] = &[At::Last("to hub"), At::Last("to relay")];
        let earliest = Bound {
            from: At::Earliest(EITHER),
            to: At::first("lost"),
            ..bound(Some(15), None)
        };
        let marked = marks(&[("to relay", 2), ("to hub", 9), ("lost", 17)]);
        assert_eq!(
            verdict(&earliest, &marked),
            Ok(vec![Duration::from_millis(15)])
        );
        let one = verdict(&earliest, &marks(&[("to hub", 2), ("lost", 17)]));
        assert!(one.unwrap_err().contains("never came"));
    }

    /// Each start pairs with each end in order, and every pair holds.
    #[test]
    fn each_pair_of_marks_holds() {
        let each = Bound {
            from: At::Each("called"),
            to: At::Each("returned"),
            ..bound(None, Some(10))
        };
        let pairs = marks(&[
            ("called", 0),
            ("returned", 3),
            ("called", 5),
            ("returned", 14),
        ]);
        let both = vec![Duration::from_millis(3), Duration::from_millis(9)];
        assert_eq!(verdict(&each, &pairs), Ok(both));
        let slow = marks(&[
            ("called", 0),
            ("returned", 3),
            ("called", 5),
            ("returned", 15),
        ]);
        assert!(verdict(&each, &slow).unwrap_err().contains("not under"));
        for unpaired in [&[][..], &[("called", 0), ("returned", 3), ("called", 5)]] {
            let why = verdict(&each, &marks(unpaired)).unwrap_err();
            assert!(why.contains("do not pair"), "{why}");
        }
        let half = Bound {
            to: At::first("returned"),
            ..each
        };
        assert!(verdict(&half, &pairs).unwrap_err().contains("pairs only"));
    }

    /// The scenario runs alone, against the archive, marking at the suite.
    #[test]
    fn a_scenario_runs_alone_against_the_archive() {
        let archive = OsString::from("c2.tar.gz");
        let command = command("cargo", Path::new("/w"), SCENARIO, &archive, "127.0.0.1:9");
        let args: Vec<_> = command.get_args().collect();
        assert_eq!(
            args,
            [
                "test",
                "--locked",
                "-p",
                "climon2-e2e",
                "--test",
                "hostile",
                "--",
                "--exact",
                "exits",
                "--test-threads=1",
                "--nocapture"
            ]
        );
        let envs: Vec<_> = command.get_envs().collect();
        assert!(envs.contains(&("CLIMON2_E2E_ARCHIVE".as_ref(), Some("c2.tar.gz".as_ref()))));
        assert!(envs.contains(&(MARKS.as_ref(), Some("127.0.0.1:9".as_ref()))));
        assert_eq!(command.get_current_dir(), Some(Path::new("/w")));
    }

    /// A hooked scenario runs against the test build: no archive is named.
    #[test]
    fn a_hooked_scenario_runs_against_the_test_build() {
        let hooked = Scenario {
            build: Build::Hooked,
            ..SCENARIO
        };
        let archive = OsString::from("c2.tar.gz");
        let command = command("cargo", Path::new("/w"), hooked, &archive, "127.0.0.1:9");
        let names: Vec<_> = command.get_envs().map(|(name, _)| name).collect();
        assert_eq!(names, [MARKS]);
    }

    /// The suite stamps each mark and answers it.
    #[test]
    fn the_suite_stamps_and_answers_each_mark() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let marks = Arc::new(Mutex::new(Marks::new()));
        let stamped = Arc::clone(&marks);
        thread::spawn(move || stamp(listener, || Duration::from_millis(7), stamped, &[]));
        let mut mark = TcpStream::connect(address).unwrap();
        mark.write_all(b"asked\n").unwrap();
        let mut answer = [0];
        std::io::Read::read_exact(&mut mark, &mut answer).unwrap();
        assert_eq!(&answer, b"+");
        let stamped = marks.lock().unwrap().clone();
        assert_eq!(stamped, [("asked".to_owned(), Duration::from_millis(7))]);
    }

    /// The suite holds a mark its table names for that hold's time, and
    /// no other.
    #[test]
    fn the_suite_holds_only_the_marks_its_table_names() {
        const HOLDS: &[Hold] = &[
            Hold {
                said: "waits",
                scenario: SCENARIO,
                mark: "waited",
                since: None,
                time: Duration::from_secs(8),
            },
            Hold {
                said: "waits since",
                scenario: SCENARIO,
                mark: "exit",
                since: Some("stalled"),
                time: Duration::from_secs(4),
            },
        ];
        let at = |millis| Duration::from_millis(millis);
        let none = Marks::new();
        assert_eq!(held(HOLDS, "waited", &none, at(500)), at(8000));
        assert_eq!(held(HOLDS, "asked", &none, at(500)), Duration::ZERO);
        let stalled = marks(&[("stalled", 1000)]);
        assert_eq!(held(HOLDS, "exit", &stalled, at(2500)), at(2500));
        assert_eq!(held(HOLDS, "exit", &stalled, at(6000)), Duration::ZERO);
        assert_eq!(held(HOLDS, "exit", &none, at(2500)), at(4000));
    }

    /// A hold that never came fails its scenario; one that came holds.
    #[test]
    fn a_hold_must_come() {
        let judged_holds = |marked: &[(&str, u64)]| {
            let scenario = bounds::HOLDS[0].scenario;
            judged(scenario, &marks(marked))
        };
        let hold = bounds::HOLDS[0];
        assert!(judged_holds(&[(hold.mark, 1)]).is_empty());
        let failed = judged_holds(&[]);
        assert!(
            failed.iter().any(|why| why.contains("never came")),
            "{failed:?}"
        );
    }

    /// Only `--archive` and a path are taken.
    #[test]
    fn only_an_archive_is_taken() {
        let args = |args: &[&str]| args.iter().map(OsString::from).collect::<Vec<_>>();
        assert_eq!(archive(&args(&["--archive", "a.zip"])).unwrap(), "a.zip");
        for wrong in [
            &[][..],
            &["--archive"],
            &["--archive", ""],
            &["a.zip"],
            &["--archive", "a", "b"],
        ] {
            assert!(archive(&args(wrong)).is_err(), "{wrong:?}");
        }
    }

    /// Every scenario names a test its target holds. `--exact` with a name
    /// no test has runs nothing and passes, so a renamed test would only
    /// show as marks that never came, against a release archive.
    #[test]
    fn every_scenario_names_a_test_of_its_target() {
        let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("../crates");
        for scenario in every_scenario() {
            let target = format!("{}/tests/{}.rs", scenario.package, scenario.target);
            let source = std::fs::read_to_string(crates.join(&target))
                .unwrap_or_else(|why| panic!("{target}: {why}"));
            let test = format!("\nfn {}()", scenario.test);
            assert!(source.contains(&test), "{target} has no {}", scenario.test);
        }
    }

    /// Every bound names marks of its scenario, and a least below its most.
    #[test]
    fn every_bound_is_well_formed() {
        for bound in &bounds::BOUNDS {
            for at in [bound.from, bound.to] {
                assert!(!matches!(at, At::Nth(_, 0)), "{}", bound.said);
            }
            let each = |at| matches!(at, At::Each(_));
            assert_eq!(each(bound.from), each(bound.to), "{}", bound.said);
            assert!(
                bound.at_least.is_some() || bound.under.is_some(),
                "{}",
                bound.said
            );
            if let (Some(least), Some(most)) = (bound.at_least, bound.under) {
                assert!(least < most, "{}", bound.said);
            }
            assert!(!bound.scenario.systems.is_empty(), "{}", bound.said);
        }
        for (at, hold) in bounds::HOLDS.iter().enumerate() {
            let named = |other: &Hold| other.mark == hold.mark;
            let first = bounds::HOLDS.iter().position(named);
            assert_eq!(
                first,
                Some(at),
                "a hold's mark names it alone: {}",
                hold.said
            );
            assert!(!hold.time.is_zero(), "{}", hold.said);
            assert!(!hold.scenario.systems.is_empty(), "{}", hold.said);
        }
    }
}
