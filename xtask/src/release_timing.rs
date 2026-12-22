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
//! that never comes and a bound outside its limits all fail the suite. It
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

/// One test of a package's test target, which marks the moments of the
/// bounds it shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Scenario {
    pub package: &'static str,
    pub target: &'static str,
    pub test: &'static str,
    pub systems: &'static [System],
}

/// The `nth` mark named `mark` of a scenario, counting from 1.
#[derive(Clone, Copy, Debug)]
pub(crate) struct At {
    pub mark: &'static str,
    pub nth: usize,
}

impl At {
    /// The first mark named `mark`.
    pub const fn first(mark: &'static str) -> Self {
        At { mark, nth: 1 }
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

/// A scenario's marks in the order they came, each with when it came.
type Marks = Vec<(String, Duration)>;

/// When the `at` mark came.
fn when(marks: &Marks, at: At) -> Result<Duration, String> {
    let mut named = marks.iter().filter(|(name, _)| name == at.mark);
    named.nth(at.nth - 1).map(|(_, when)| *when).ok_or_else(|| {
        format!(
            "mark {:?} number {} never came; marks: {marks:?}",
            at.mark, at.nth
        )
    })
}

/// How long `bound` took in `marks`, or why it failed.
fn verdict(bound: &Bound, marks: &Marks) -> Result<Duration, String> {
    let took = when(marks, bound.to)?
        .checked_sub(when(marks, bound.from)?)
        .ok_or("its end was marked before its start")?;
    if bound.at_least.is_some_and(|least| took < least) {
        return Err(format!("{took:?}, sooner than {:?}", bound.at_least));
    }
    if bound.under.is_some_and(|most| took >= most) {
        return Err(format!("{took:?}, not under {:?}", bound.under));
    }
    Ok(took)
}

/// Each scenario of `bounds` that runs on `system`, once, in order.
fn scenarios(bounds: &[Bound], system: System) -> Vec<Scenario> {
    let mut found: Vec<Scenario> = Vec::new();
    for bound in bounds {
        let scenario = bound.scenario;
        if scenario.systems.contains(&system) && !found.contains(&scenario) {
            found.push(scenario);
        }
    }
    found
}

/// Cargo running `scenario` alone against `archive`, marking at `address`.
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
        .env("CLIMON2_E2E_ARCHIVE", archive)
        .env(MARKS, address)
        .current_dir(root);
    command
}

/// Stamps each mark that comes to `listener` with the time `now` reads as
/// it comes, and answers it.
fn stamp(listener: TcpListener, now: impl Fn() -> Duration, marks: Arc<Mutex<Marks>>) {
    for stream in listener.incoming() {
        let Ok(mut stream) = stream else { continue };
        let mut name = String::new();
        if BufReader::new(&stream).read_line(&mut name).is_err() {
            continue;
        }
        let came = now();
        let name = name.trim_end().to_owned();
        marks.lock().unwrap().push((name, came));
        let _ = stream.write_all(b"+");
    }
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
    thread::spawn(move || stamp(listener, move || origin.elapsed(), stamped));
    let mut failed = Vec::new();
    for scenario in scenarios(&bounds::BOUNDS, System::current()) {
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
        for bound in bounds::BOUNDS
            .iter()
            .filter(|bound| bound.scenario == scenario)
        {
            match verdict(bound, &marked) {
                Ok(took) => println!("release-timing: ok {took:?}: {}", bound.said),
                Err(why) => failed.push(format!("{}: {why}", bound.said)),
            }
        }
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
    };

    fn bound(at_least: Option<u64>, under: Option<u64>) -> Bound {
        Bound {
            said: "exits in time",
            scenario: SCENARIO,
            from: At::first("asked"),
            to: At {
                mark: "exited",
                nth: 2,
            },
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
        let took = Duration::from_millis(2000);
        assert_eq!(verdict(&bound(Some(2000), Some(2001)), &marked), Ok(took));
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
        assert!(once.unwrap_err().contains("\"exited\" number 2 never came"));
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
        assert_eq!(scenarios(&both, System::Linux), [SCENARIO]);
        assert_eq!(scenarios(&both, System::Windows), [windows]);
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

    /// The suite stamps each mark and answers it.
    #[test]
    fn the_suite_stamps_and_answers_each_mark() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let marks = Arc::new(Mutex::new(Marks::new()));
        let stamped = Arc::clone(&marks);
        thread::spawn(move || stamp(listener, || Duration::from_millis(7), stamped));
        let mut mark = TcpStream::connect(address).unwrap();
        mark.write_all(b"asked\n").unwrap();
        let mut answer = [0];
        std::io::Read::read_exact(&mut mark, &mut answer).unwrap();
        assert_eq!(&answer, b"+");
        let stamped = marks.lock().unwrap().clone();
        assert_eq!(stamped, [("asked".to_owned(), Duration::from_millis(7))]);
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

    /// Every bound names marks of its scenario, and a least below its most.
    #[test]
    fn every_bound_is_well_formed() {
        for bound in &bounds::BOUNDS {
            assert!(bound.from.nth >= 1 && bound.to.nth >= 1, "{}", bound.said);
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
    }
}
