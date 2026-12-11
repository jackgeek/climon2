//! #792 (spec #705 as amended on 2026-12-08; resolution #780): each running
//! monitor writes its link threads' last reports to a typed status file of
//! its own, through the monitor library's own interface. Relays made from
//! the link code listen on loopback; the links run on a clock the test
//! moves, so the 5-second beat is exact. Every other wait is for the effect
//! itself, given up only after minutes.

mod common;
#[path = "../../climon2-platform/tests/support/key_files.rs"]
mod key_files;

use climon2_core::{
    layout::HomeLayout,
    monitor_status::{self, Behind, Cause, Read, RelayReport, Report, Retry, Status},
    pairing::PublicKey as StoredKey,
};
use climon2_link::RelayClose;
use climon2_monitor::{Monitor, System as Clock, remembered};
use climon2_platform::home_lock;
use common::*;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

/// No jitter and a first delay of 1 second, so every wait is exact.
const STEADY: &str = r#"{"monitor": {"limits": {"retry":
    {"initial_ms": 1000, "cap_ms": 8000, "jitter_percent": 0}}}}"#;
/// The beat the resolution gives: a file unchanged is rewritten every 5
/// seconds.
const BEAT: Duration = Duration::from_secs(5);

fn folder(root: &Path) -> PathBuf {
    HomeLayout::at(root).unwrap().links().join("status")
}

/// The names of the files in `root`'s status folder, sorted.
fn names(root: &Path) -> Vec<String> {
    let entries = fs::read_dir(folder(root)).unwrap();
    let name =
        |entry: std::io::Result<fs::DirEntry>| entry.unwrap().file_name().into_string().unwrap();
    let mut names: Vec<_> = entries.map(name).collect();
    names.sort();
    names
}

/// The status files in `root`'s status folder.
fn status_files(root: &Path) -> Vec<PathBuf> {
    let folder = folder(root);
    let json = |name: &String| name.ends_with(".json");
    names(root)
        .iter()
        .filter(|name| json(name))
        .map(|name| folder.join(name))
        .collect()
}

/// What the one status file in `root` holds, if there is one yet.
fn written(root: &Path) -> Option<Status> {
    if !folder(root).is_dir() {
        return None;
    }
    let [path] = &status_files(root)[..] else {
        return None;
    };
    let bytes = fs::read(path).ok()?;
    let Read::Current(status) = monitor_status::decode(&bytes).unwrap() else {
        panic!("another version");
    };
    Some(status)
}

/// Steps `monitor` until the one status file in `root` holds `reports`,
/// and gives the file.
fn written_until(monitor: &mut Monitor, root: &Path, reports: &[RelayReport]) -> Status {
    let deadline = Instant::now() + GENEROUS;
    loop {
        monitor.step(&Clock, &Fake);
        let status = written(root);
        if let Some(status) = status.as_ref().filter(|status| status.relays == reports) {
            return status.clone();
        }
        assert!(Instant::now() < deadline, "written {status:?}");
        thread::sleep(Duration::from_millis(5));
    }
}

fn reported(relay: &TestRelay, report: Report) -> Vec<RelayReport> {
    let relay_public_key = StoredKey::new(*relay.identity.public().as_bytes());
    vec![RelayReport {
        relay_public_key,
        report,
    }]
}

fn down(cause: Cause, retry: Retry, behind: Option<Behind>) -> Report {
    Report::Down {
        cause,
        retry,
        behind,
    }
}

/// #792: a running monitor's status file holds its process ID, its
/// instance ID and what its relay's link thread last reported: linked with
/// the release, down for a loss, a refusal and an incompatible relay, idle
/// once disconnected, and dialling once reconnected. It is owner-only, in
/// an owner-only folder, beside its lock. Unchanged, it is rewritten every
/// 5 seconds on the links' clock, and not before. A monitor that leaves
/// cleanly leaves no file and no lock.
#[test]
fn a_running_monitors_file_holds_what_each_link_thread_last_reported() {
    key_files::permissive();
    let (_directory, root) = home();
    let relay = TestRelay::answering(Streams::PLAY);
    let (stored, own) = record(&relay, "buildbox");
    remember(&root, &[stored]);
    let clock = Manual::new();
    let mut monitor = started_on(&root, STEADY, Arc::new(clock.clone()));
    let hub = own.public();

    let served = relay.serve_release("9.8.7", hub);
    let linked = Report::Linked {
        release: "9.8.7".to_owned(),
    };
    let status = written_until(&mut monitor, &root, &reported(&relay, linked));
    assert_eq!(status.header.process, std::process::id());
    assert_eq!(status.header.instance, served.instance().hex());
    let name = &status.header.instance;
    assert_eq!(
        names(&root),
        [format!("{name}.json"), format!("{name}.lock")]
    );
    key_files::assert_owner_only_folder(&folder(&root));
    key_files::assert_owner_only_file(&status_files(&root)[0]);

    served.drop_link();
    let lost = down(Cause::LinkLost, Retry::Backoff, None);
    written_until(&mut monitor, &root, &reported(&relay, lost));

    clock.advance(Duration::from_secs(1));
    relay.refuse(hub, RelayClose::Full);
    let full = down(Cause::RelayFull, Retry::Slow, None);
    written_until(&mut monitor, &root, &reported(&relay, full));

    let home = HomeLayout::at(&root).unwrap();
    remembered::disconnect(&home, "buildbox").unwrap();
    written_until(&mut monitor, &root, &reported(&relay, Report::Idle));
    remembered::reconnect(&home, "buildbox").unwrap();
    written_until(&mut monitor, &root, &reported(&relay, Report::Dialling));
    relay.incompatible(hub);
    let incompatible = down(Cause::Incompatible, Retry::Slow, Some(Behind::Monitor));
    written_until(&mut monitor, &root, &reported(&relay, incompatible));

    // Nothing changes from here: only the beat rewrites the file.
    let path = status_files(&root).remove(0);
    let rewritten = |monitor: &mut Monitor| {
        fs::remove_file(&path).unwrap();
        for _ in 0..20 {
            monitor.step(&Clock, &Fake);
        }
        path.exists()
    };
    clock.advance(BEAT - Duration::from_millis(1));
    assert!(!rewritten(&mut monitor), "before the beat");
    clock.advance(Duration::from_millis(1));
    let incompatible = down(Cause::Incompatible, Retry::Slow, Some(Behind::Monitor));
    written_until(&mut monitor, &root, &reported(&relay, incompatible));

    leave(&mut monitor);
    drop(monitor);
    assert_eq!(names(&root), Vec::<String>::new());
}

/// #792: a starting monitor deletes a killed monitor's files, a temporary
/// file a write cut short among them, and leaves those of a monitor that
/// runs. Leftover `links/links-status.json` and `links/monitor.lock` files
/// of an earlier build are ignored.
#[test]
fn a_starting_monitor_deletes_a_killed_monitors_files_and_no_running_ones() {
    let (_directory, root) = home();
    let relay = TestRelay::answering(Streams::PLAY);
    let (stored, own) = record(&relay, "buildbox");
    remember(&root, &[stored]);
    let links = HomeLayout::at(&root).unwrap().links();
    let leftover = [
        (links.join("monitor.lock"), "pid 1"),
        (
            links.join("links-status.json"),
            r#"{"version":1,"relays":[]}"#,
        ),
    ];
    for (path, contents) in &leftover {
        fs::write(path, contents).unwrap();
    }
    key_files::owner_only_folder(&folder(&root));
    let killed = "000000000000000000000000000000aa";
    let running = "000000000000000000000000000000bb";
    for name in [killed, running] {
        let path = folder(&root).join(format!("{name}.json"));
        key_files::owner_only_file(&path, b"{}");
    }
    let tmp = folder(&root).join(format!(".{killed}.json.0011.tmp"));
    key_files::owner_only_file(&tmp, b"cut");
    drop(home_lock::take(&folder(&root).join(format!("{killed}.lock"))).unwrap());
    let home_lock::Taken::Held(_running) =
        home_lock::take(&folder(&root).join(format!("{running}.lock"))).unwrap()
    else {
        panic!("nothing else holds the running monitor's lock");
    };

    let mut monitor = started(&root);
    let served = relay.serve_release("9.8.7", own.public());
    let instance = served.instance().hex();
    let deadline = Instant::now() + GENEROUS;
    while !names(&root).contains(&format!("{instance}.json")) {
        assert!(Instant::now() < deadline, "{:?}", names(&root));
        monitor.step(&Clock, &Fake);
        thread::sleep(Duration::from_millis(5));
    }
    let mut expected = vec![
        format!("{instance}.json"),
        format!("{instance}.lock"),
        format!("{running}.json"),
        format!("{running}.lock"),
    ];
    expected.sort();
    assert_eq!(names(&root), expected);
    for (path, contents) in &leftover {
        assert_eq!(fs::read_to_string(path).unwrap(), *contents);
    }
    leave(&mut monitor);
}

/// Moves `clock` on by a beat, then has the relay `served` advertise a
/// session ending in `last` and steps `monitor` until it shows `last`
/// rows: the link hears its relay after each beat, so the 15 seconds of
/// silence that lose a link never pass on the clock the test moves, and
/// the link's report stays as it was (#846).
fn beat_heard(monitor: &mut Monitor, clock: &Manual, served: &Served, last: u8) {
    clock.advance(BEAT);
    served.say(session(last, "vim"));
    let deadline = Instant::now() + GENEROUS;
    while monitor.rows().len() < usize::from(last) {
        assert!(Instant::now() < deadline, "{} rows", monitor.rows().len());
        monitor.step(&Clock, &Fake);
        thread::sleep(Duration::from_millis(5));
    }
}

/// #792: a monitor whose status folder can't be written runs and links as
/// usual, logs one warning, and writes its file at the first beat after
/// the folder is writable, logging one line.
#[test]
fn a_monitor_whose_status_folder_cannot_be_written_runs_on_and_writes_it_later() {
    let (_directory, root) = home();
    let relay = TestRelay::answering(Streams::PLAY);
    let (stored, own) = record(&relay, "buildbox");
    remember(&root, &[stored]);
    fs::write(folder(&root), "not a folder").unwrap();
    let clock = Manual::new();
    let mut monitor = started_on(&root, STEADY, Arc::new(clock.clone()));
    let served = relay.serve(own.public());
    served.say(session(1, "vim"));
    until_rows(&mut monitor, &["Running|buildbox|remote-title"]);
    for last in 2..=4 {
        beat_heard(&mut monitor, &clock, &served, last);
    }
    assert!(folder(&root).is_file());

    fs::remove_file(folder(&root)).unwrap();
    for _ in 0..20 {
        monitor.step(&Clock, &Fake);
    }
    assert!(!folder(&root).exists(), "only at the next beat");
    beat_heard(&mut monitor, &clock, &served, 5);
    let linked = Report::Linked {
        release: "9.9.9".to_owned(),
    };
    written_until(&mut monitor, &root, &reported(&relay, linked));

    let log = monitor_log(&root);
    let lines: Vec<_> = log
        .lines()
        .filter(|line| line.contains("status file"))
        .collect();
    let [warned, recovered] = lines[..] else {
        panic!("{log}");
    };
    assert!(
        warned.contains("WARN") && warned.contains("not written"),
        "{warned}"
    );
    assert!(
        recovered.contains("status file written again"),
        "{recovered}"
    );
    leave(&mut monitor);
}
