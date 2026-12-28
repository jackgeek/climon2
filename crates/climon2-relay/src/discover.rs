//! Discovery for one link (#502; X12-13): passes over the relay's climon2
//! home, run on a thread of their own only while a link is established,
//! one at a time, a second apart, as the monitor runs them. What each pass
//! finds goes to the link's connection as it happens. Dropping the
//! [`Discovery`] ends the passes once the current one ends: a pass cannot
//! be interrupted, and it deletes nothing. With no link there is no
//! [`Discovery`], so the relay leaves every session daemon alone.

use crate::advertise::{Found, Live};
use climon2_core::{config::DiscoveryLimits, layout::HomeLayout};
use climon2_discovery::{Continuation, LiveSession, MetadataLimits, Outcome, Progress, Scan};
use std::{
    num::NonZeroUsize,
    sync::mpsc::{self, Receiver, RecvTimeoutError, Sender},
    thread,
    time::Duration,
};

/// The pause between one pass's end and the next pass's start: the
/// monitor's frozen discovery cadence.
const CADENCE: Duration = Duration::from_secs(1);

/// What discovery tells a link's connection.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Heard {
    Found(Found),
    /// A pass ended, complete when it reached every entry.
    Passed {
        complete: bool,
    },
}

/// The passes running for one link.
pub(crate) struct Discovery {
    heard: Receiver<Heard>,
    /// Dropped with the discovery, which tells the passes to stop.
    _stop: Sender<()>,
}

impl Discovery {
    /// A discovery whose passes report on `heard` and stop once `stop`'s
    /// receiver sees it dropped.
    pub(crate) fn new(heard: Receiver<Heard>, stop: Sender<()>) -> Self {
        Self { heard, _stop: stop }
    }

    /// Starts passes over `home` on a thread of their own, within
    /// `relay.limits`' discovery bounds, `limits`.
    pub(crate) fn start(home: HomeLayout, limits: &DiscoveryLimits) -> Self {
        let (report, heard) = mpsc::channel();
        let (stop, stopped) = mpsc::channel();
        let scan = scan(limits);
        thread::spawn(move || passes(&home, &scan, &report, &stopped));
        Self::new(heard, stop)
    }

    /// What the passes found since the last call.
    pub(crate) fn heard(&self) -> Vec<Heard> {
        self.heard.try_iter().collect()
    }
}

/// What the passes rest on between one pass and the next.
trait Rest {
    /// Rests `period`, or less when the passes are told to stop; whether
    /// they go on.
    fn rest(&self, period: Duration) -> bool;
}

/// The receiver whose sender is dropped with the [`Discovery`].
impl Rest for Receiver<()> {
    fn rest(&self, period: Duration) -> bool {
        self.recv_timeout(period) == Err(RecvTimeoutError::Timeout)
    }
}

fn passes(home: &HomeLayout, scan: &Scan, report: &Sender<Heard>, stopped: &impl Rest) {
    let mut continuation = Continuation::default();
    loop {
        let progress = continuation.pass(home, scan, |batch| {
            for outcome in batch.sessions {
                let _ = report.send(Heard::Found(found(outcome)));
            }
        });
        let complete = matches!(progress, Progress::Complete);
        if report.send(Heard::Passed { complete }).is_err() {
            return;
        }
        if !stopped.rest(CADENCE) {
            return;
        }
    }
}

/// What a probe's outcome means for the advertisement.
fn found(outcome: Outcome) -> Found {
    match outcome {
        Outcome::Live(live) => Found::Live(Box::new(Live {
            controlled: controlled(&live),
            metadata: live.metadata,
        })),
        Outcome::Uncertain(metadata, _) => Found::Uncertain(metadata.session_id),
        Outcome::Stale(metadata, _) => Found::Stale(metadata.session_id),
    }
}

/// Whether `live`'s daemon said it has a controller; one that said
/// nothing of it may have one (#505).
fn controlled(live: &LiveSession) -> bool {
    live.state().is_none_or(|state| state.controlled())
}

/// The passes `limits` bound.
fn scan(limits: &DiscoveryLimits) -> Scan {
    let positive = |value: u32| NonZeroUsize::new(value as usize).unwrap_or(NonZeroUsize::MIN);
    Scan {
        limits: MetadataLimits {
            file_bytes: Some(limits.metadata_file_bytes),
            json_depth: Some(limits.metadata_depth as usize),
        },
        probes: positive(limits.probes),
        batch_records: positive(limits.batch_records),
        batch_bytes: limits.batch_bytes,
        pass_time: Duration::from_millis(limits.pass_ms.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::advertise::tests::{id, metadata};
    use climon2_core::hello::{Advertised, HelloExtensions};
    use climon2_discovery::{Cleanup, Uncertainty};
    use climon2_test_term::give_up::wait_for;
    use std::fs;

    #[test]
    fn a_live_session_is_found_live_a_stale_one_stale_and_the_rest_uncertain() {
        let extensions = HelloExtensions {
            capabilities: Advertised::Absent,
            state: Advertised::Absent,
            daemon_wire_v1: Advertised::Absent,
            annotations: Advertised::Absent,
        };
        let live = Outcome::Live(LiveSession {
            metadata: metadata(1, "vim"),
            extensions,
        });
        let unknown = Live {
            metadata: metadata(1, "vim"),
            controlled: true,
        };
        assert_eq!(found(live), Found::Live(Box::new(unknown)));
        let uncertain = Outcome::Uncertain(metadata(2, "vim"), Uncertainty::DaemonAlive);
        assert_eq!(found(uncertain), Found::Uncertain(id(2)));
        let stale = Outcome::Stale(metadata(3, "vim"), Cleanup::Retained);
        assert_eq!(found(stale), Found::Stale(id(3)));
    }

    /// The session found live with `reply`'s hello extensions.
    fn replied(reply: &str) -> Found {
        found(Outcome::Live(LiveSession {
            metadata: metadata(1, "vim"),
            extensions: HelloExtensions::from_body(reply.as_bytes()),
        }))
    }

    /// LOSS-06 (#505): a live session is controlled as its daemon's hello
    /// reply states, and when that states nothing, the relay cannot tell,
    /// so it counts as controlled.
    #[test]
    fn a_live_session_is_controlled_as_its_hello_states() {
        let states = [
            (
                r#"{"lifecycle":"attached","attachments":1,"controlled":true}"#,
                true,
            ),
            (
                r#"{"lifecycle":"detached","attachments":0,"controlled":false}"#,
                false,
            ),
        ];
        for (state, controlled) in states {
            let reply = format!(r#"{{"capabilities":["state-v1"],"state":{state}}}"#);
            let Found::Live(live) = replied(&reply) else {
                panic!("live")
            };
            assert_eq!(live.controlled, controlled, "{state}");
        }
        let unstated = r#"{"capabilities":[],"state":{"lifecycle":"detached","attachments":0,"controlled":false}}"#;
        let Found::Live(live) = replied(unstated) else {
            panic!("live")
        };
        assert!(live.controlled, "a state without state-v1 tells nothing");
    }

    /// The discovery bounds of `relay.limits`' defaults.
    fn limits() -> DiscoveryLimits {
        climon2_core::config::RelayLimits::default().discovery()
    }

    /// LIM-08: passes keep the discovery bounds `relay.limits` sets.
    #[test]
    fn passes_keep_the_discovery_bounds_relay_limits_sets() {
        let limits = DiscoveryLimits {
            probes: 3,
            pass_ms: 700,
            batch_records: 5,
            batch_bytes: 6000,
            metadata_file_bytes: 7000,
            metadata_depth: 9,
        };
        let scan = scan(&limits);
        assert_eq!(scan.limits.file_bytes, Some(7000));
        assert_eq!(scan.limits.json_depth, Some(9));
        assert_eq!(scan.probes.get(), 3);
        assert_eq!(scan.batch_records.get(), 5);
        assert_eq!(scan.batch_bytes, 6000);
        assert_eq!(scan.pass_time.as_millis(), 700);
    }

    /// Waits until `discovery` has heard `count` things.
    fn hear(discovery: &Discovery, count: usize) -> Vec<Heard> {
        let mut heard = Vec::new();
        let what = format!("discovery to hear {count} things");
        wait_for(&what, || {
            heard.extend(discovery.heard());
            (heard.len() >= count).then_some(())
        });
        heard
    }

    /// Rests the test lets pass, one at a time, saying each period asked.
    struct Rests {
        asked: Sender<Duration>,
        go_on: Receiver<bool>,
    }

    impl Rest for Rests {
        fn rest(&self, period: Duration) -> bool {
            let _ = self.asked.send(period);
            self.go_on.recv().unwrap_or(false)
        }
    }

    /// X12-13: each pass reports what it found, then that it ended, and
    /// the next pass follows a second later. A session whose daemon cannot
    /// be judged is only uncertain: this process, which is alive, is one no
    /// platform proves dead.
    #[test]
    fn passes_report_each_session_then_their_end_a_second_apart() {
        let folder = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(folder.path()).unwrap();
        let sessions = root.join("sessions");
        fs::create_dir_all(&sessions).unwrap();
        let mut unjudged = metadata(1, "vim");
        unjudged.socket_path = root.join("absent.sock").to_str().unwrap().parse().unwrap();
        unjudged.daemon_pid = std::process::id();
        unjudged.daemon_start_time = climon2_platform::process::start_time(unjudged.daemon_pid)
            .unwrap()
            .unwrap();
        unjudged.daemon_linux_identity = None;
        let path = sessions.join(format!("{}.pty", unjudged.session_id));
        fs::write(path, unjudged.to_json().unwrap()).unwrap();

        let (report, heard) = mpsc::channel();
        let (asked, periods) = mpsc::channel();
        let (go_on, going) = mpsc::channel();
        let home = HomeLayout::at(&root).unwrap();
        let rests = Rests {
            asked,
            go_on: going,
        };
        let passing = thread::spawn(move || passes(&home, &scan(&limits()), &report, &rests));
        let (stop, _stopped) = mpsc::channel();
        let discovery = Discovery::new(heard, stop);
        let pass = [
            Heard::Found(Found::Uncertain(id(1))),
            Heard::Passed { complete: true },
        ];
        assert_eq!(hear(&discovery, 2), pass);
        let rested = wait_for("the first rest", || periods.try_recv().ok());
        assert_eq!(rested, CADENCE);
        go_on.send(true).unwrap();
        assert_eq!(hear(&discovery, 2), pass);
        drop(go_on);
        passing.join().unwrap();
    }

    /// The receiver a discovery's passes rest on lets them go on once the
    /// period is over, and stops them once its sender is dropped. A zero
    /// period is over at once.
    #[test]
    fn the_passes_go_on_after_a_rest_until_their_discovery_is_dropped() {
        let (stop, stopped) = mpsc::channel::<()>();
        assert!(stopped.rest(Duration::ZERO));
        drop(stop);
        assert!(!stopped.rest(Duration::ZERO));
    }

    /// Dropping the discovery stops its passes.
    #[test]
    fn passes_stop_once_their_discovery_is_dropped() {
        let (report, heard) = mpsc::channel();
        let (stop, stopped) = mpsc::channel::<()>();
        let folder = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(folder.path()).unwrap();
        let home = HomeLayout::at(&root).unwrap();
        let passing = thread::spawn(move || passes(&home, &scan(&limits()), &report, &stopped));
        let first = wait_for("the first pass", || heard.try_recv().ok());
        assert_eq!(first, Heard::Passed { complete: true });
        drop(stop);
        wait_for("the passes to stop", || passing.is_finished().then_some(()));
        passing.join().unwrap();
        assert!(
            heard
                .try_iter()
                .all(|heard| heard == Heard::Passed { complete: true })
        );
    }

    /// Passes nobody hears any more stop too.
    #[test]
    fn passes_stop_once_nobody_hears_them() {
        let (report, heard) = mpsc::channel();
        let (_stop, stopped) = mpsc::channel::<()>();
        let folder = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(folder.path()).unwrap();
        let home = HomeLayout::at(&root).unwrap();
        drop(heard);
        let passing = thread::spawn(move || passes(&home, &scan(&limits()), &report, &stopped));
        wait_for("the passes to stop", || passing.is_finished().then_some(()));
        passing.join().unwrap();
    }
}
