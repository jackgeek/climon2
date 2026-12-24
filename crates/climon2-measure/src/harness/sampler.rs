//! Samples the measured processes on a thread of its own every
//! [`INTERVAL`]: the clients' process trees, a relay flood's relay's and the
//! session daemons, separately, and how many sessions are still waiting for
//! a client.

use crate::sample::{self, Sample, Tick};
use std::{
    collections::BTreeMap,
    io,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

pub const INTERVAL: Duration = Duration::from_millis(250);

/// What is sampled; the run changes it as clients and sessions come.
#[derive(Clone, Debug, Default)]
pub struct Watched {
    /// Each client's root process: a monitor or a standalone client.
    pub clients: Vec<i32>,
    pub daemons: Vec<i32>,
    /// A relay flood's relay's root process.
    pub relays: Vec<i32>,
    /// Sessions that should have a client.
    pub expected: u32,
}

/// A window's samples.
#[derive(Clone, Debug, Default)]
pub struct Sampled {
    pub clients: Vec<Tick>,
    pub daemons: Vec<Tick>,
    pub relays: Vec<Tick>,
    pub backlog_max: u32,
}

/// The descriptors a session daemon holds with no client connected; each
/// connected client adds its connection.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Baseline {
    /// What most daemons hold: one still answering the CLI that started it
    /// holds one more.
    pub mode: u32,
    /// Each daemon's own count, where daemons' counts differ without a
    /// client: on Windows the first daemon to make the home's runtime
    /// folder holds more handles than those after it (#388).
    own: BTreeMap<i32, u32>,
}

impl Baseline {
    /// From each daemon's count before any client: their mode, and, where
    /// `own` says daemons' counts differ, each one's own.
    pub fn from_counts(counts: &[(i32, u32)], own: bool) -> Self {
        Self {
            mode: mode(counts.iter().map(|&(_, count)| count)),
            own: if own {
                counts.iter().copied().collect()
            } else {
                BTreeMap::new()
            },
        }
    }

    /// What `daemons` hold before any client, once each has held it for
    /// [`HOLD`]: a daemon reports readiness before its first wait, and on
    /// Windows that wait opens two handles more, which a baseline read too
    /// early would take for a client's connection for ever (#2123). An error
    /// if some daemon's count still changes at `bound`.
    pub fn settled(daemons: &[i32], bound: Duration) -> io::Result<Self> {
        let start = Instant::now();
        let counts = settle(bound, || {
            thread::sleep(Duration::from_millis(10));
            (start.elapsed(), descriptors(daemons))
        })?;
        Ok(Self::from_counts(&counts, cfg!(windows)))
    }

    /// What `daemon` holds with no client: its own count if known, or what
    /// most daemons hold.
    pub fn idle(&self, daemon: i32) -> u32 {
        self.own.get(&daemon).copied().unwrap_or(self.mode)
    }

    /// Whether a client is connected to `daemon`.
    pub fn connected(&self, daemon: i32) -> bool {
        !self.attached(&[daemon]).is_empty()
    }

    /// Of daemons' `counts`, those above what the daemon holds with no
    /// client.
    pub fn beyond(&self, counts: &[(i32, u32)]) -> Vec<(i32, u32)> {
        let above = |&&(daemon, count): &&(i32, u32)| count > self.idle(daemon);
        counts.iter().filter(above).copied().collect()
    }

    /// Those of `daemons` that have a client connected, each with the
    /// descriptors it holds.
    pub fn attached(&self, daemons: &[i32]) -> Vec<(i32, u32)> {
        self.beyond(&descriptors(daemons))
    }
}

/// How many descriptors each of `daemons` that runs holds now.
fn descriptors(daemons: &[i32]) -> Vec<(i32, u32)> {
    daemons
        .iter()
        .filter_map(|&pid| Some((pid, sample::sample(pid)?.descriptors)))
        .collect()
}

/// What each daemon holds, and since when it has held just that.
type Held = BTreeMap<i32, (u32, Duration)>;

/// `counts`, read at `at`, each held since `before` if it has not changed.
fn holding(before: &Held, at: Duration, counts: Vec<(i32, u32)>) -> Held {
    let since = |daemon, count| match before.get(&daemon) {
        Some(&(held, since)) if held == count => since,
        _ => at,
    };
    counts
        .into_iter()
        .map(|(daemon, count)| (daemon, (count, since(daemon, count))))
        .collect()
}

/// Each daemon's count once every one has held its own for [`HOLD`], look
/// after look; `look` gives the time and the counts then.
fn settle(
    bound: Duration,
    mut look: impl FnMut() -> (Duration, Vec<(i32, u32)>),
) -> io::Result<Vec<(i32, u32)>> {
    let mut held = Held::new();
    loop {
        let (at, counts) = look();
        held = holding(&held, at, counts);
        let changing = held
            .iter()
            .find(|(_, (_, since))| at.saturating_sub(*since) < HOLD);
        let Some((daemon, (count, _))) = changing else {
            return Ok(held
                .into_iter()
                .map(|(daemon, (count, _))| (daemon, count))
                .collect());
        };
        if at >= bound {
            return Err(io::Error::other(format!(
                "daemon {daemon}'s descriptors never settled; it holds {count}"
            )));
        }
    }
}

/// The most frequent value, the least of equally frequent ones; 0 for none.
pub fn mode(values: impl IntoIterator<Item = u32>) -> u32 {
    let mut counts: BTreeMap<u32, usize> = BTreeMap::new();
    for value in values {
        *counts.entry(value).or_default() += 1;
    }
    counts
        .into_iter()
        .max_by(|(a, ca), (b, cb)| ca.cmp(cb).then(b.cmp(a)))
        .map_or(0, |(value, _)| value)
}

/// How long a daemon must hold a client's connection, sample after sample,
/// for it to count: discovery's hello probes connect only briefly.
pub const HOLD: Duration = Duration::from_millis(300);

/// Each daemon's current run of samples above its baseline.
#[derive(Debug, Default)]
pub struct Streaks(BTreeMap<i32, Duration>);

impl Streaks {
    /// Records whether each daemon was above its baseline at `at`.
    pub fn observe(&mut self, at: Duration, daemons: impl IntoIterator<Item = (i32, bool)>) {
        for (daemon, above) in daemons {
            if above {
                self.0.entry(daemon).or_insert(at);
            } else {
                self.0.remove(&daemon);
            }
        }
    }

    /// The daemons whose connection has been held for [`HOLD`] at `at`,
    /// each with when it began.
    pub fn held(&self, at: Duration) -> Vec<(i32, Duration)> {
        self.0
            .iter()
            .filter(|(_, began)| at.saturating_sub(**began) >= HOLD)
            .map(|(&daemon, &began)| (daemon, began))
            .collect()
    }
}

pub struct Sampler {
    pub watched: Arc<Mutex<Watched>>,
    stop: Arc<AtomicBool>,
    handle: JoinHandle<Sampled>,
}

fn tick(at: Duration, pids: impl IntoIterator<Item = i32>) -> Tick {
    let processes: BTreeMap<i32, Sample> = pids
        .into_iter()
        .filter_map(|pid| Some((pid, sample::sample(pid)?)))
        .collect();
    Tick { at, processes }
}

impl Sampler {
    pub fn start(watched: Watched, baseline: Baseline) -> Self {
        let watched = Arc::new(Mutex::new(watched));
        let stop = Arc::new(AtomicBool::new(false));
        let (shared, stopping) = (watched.clone(), stop.clone());
        let handle = thread::spawn(move || {
            let start = Instant::now();
            let mut sampled = Sampled::default();
            let mut streaks = Streaks::default();
            loop {
                let now = shared.lock().expect("watched").clone();
                let at = start.elapsed();
                sampled
                    .clients
                    .push(tick(at, sample::descendants(&now.clients)));
                sampled.daemons.push(tick(at, now.daemons.iter().copied()));
                if !now.relays.is_empty() {
                    sampled
                        .relays
                        .push(tick(at, sample::descendants(&now.relays)));
                }
                streaks.observe(
                    at,
                    now.daemons
                        .iter()
                        .map(|&pid| (pid, baseline.connected(pid))),
                );
                // A connection counts only once held, so no backlog is
                // known before then.
                if at >= HOLD {
                    let backlog = now.expected.saturating_sub(streaks.held(at).len() as u32);
                    sampled.backlog_max = sampled.backlog_max.max(backlog);
                }
                if stopping.load(Ordering::Relaxed) {
                    return sampled;
                }
                thread::sleep(INTERVAL);
            }
        });
        Self {
            watched,
            stop,
            handle,
        }
    }

    pub fn add_client(&self, root: i32) {
        self.watched.lock().expect("watched").clients.push(root);
    }

    pub fn add_session(&self, daemon: i32) {
        let mut watched = self.watched.lock().expect("watched");
        watched.daemons.push(daemon);
        watched.expected += 1;
    }

    /// Takes one last sample and returns the window's.
    pub fn finish(self) -> Sampled {
        self.stop.store(true, Ordering::Relaxed);
        self.handle.join().unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One daemon still answering its CLI holds one more descriptor than
    /// the rest; ties go to the fewer.
    #[test]
    fn the_baseline_is_what_most_daemons_hold() {
        assert_eq!(mode([10, 10, 11, 10, 9]), 10);
        assert_eq!(mode([11, 10]), 10);
        assert_eq!(mode([]), 0);
    }

    /// Where daemons' own counts are kept (Windows), each daemon is judged
    /// by its own, and a daemon started after the baseline by the mode;
    /// elsewhere every daemon is judged by the mode.
    #[test]
    fn a_daemon_is_judged_by_its_own_count_where_counts_differ() {
        let counts = [(1, 107), (2, 101), (3, 101)];
        let own = Baseline::from_counts(&counts, true);
        assert_eq!(
            (own.mode, own.idle(1), own.idle(2), own.idle(9)),
            (101, 107, 101, 101)
        );
        let shared = Baseline::from_counts(&counts, false);
        assert_eq!(
            (shared.mode, shared.idle(1), shared.idle(9)),
            (101, 101, 101)
        );
    }

    /// The counts a Windows runner gave (#2123): a daemon that has just
    /// reported readiness holds 102 handles, and 104 from its first wait on.
    /// Its baseline is the 104, and an idle daemon has no client.
    #[test]
    fn a_baseline_waits_until_a_starting_daemon_holds_all_it_will() {
        let ms = Duration::from_millis;
        let mut looks = [
            (0, 102),
            (3, 104),
            (200, 104),
            (302, 104),
            (303, 104),
            (304, 1),
        ]
        .into_iter()
        .map(|(at, count)| (ms(at), vec![(7, count), (8, 110)]));
        let counts = settle(ms(60_000), || looks.next().unwrap()).unwrap();
        assert_eq!(counts, [(7, 104), (8, 110)]);
        assert_eq!(looks.next().unwrap().0, ms(304), "settled at 303 ms");
        let baseline = Baseline::from_counts(&counts, true);
        assert_eq!(baseline.beyond(&[(7, 104), (8, 110)]), []);
        assert_eq!(baseline.beyond(&[(7, 107), (8, 110)]), [(7, 107)]);
    }

    /// A daemon whose count never holds is an error at the bound, naming it.
    #[test]
    fn a_count_that_never_holds_is_an_error() {
        let mut second = 0;
        let error = settle(Duration::from_secs(60), || {
            second += 1;
            let at = Duration::from_millis(second * 200);
            (at, vec![(7, 100 + second as u32 % 2), (8, 110)])
        })
        .unwrap_err()
        .to_string();
        assert!(error.contains("daemon 7's"), "{error}");
        assert_eq!(second, 300);
    }

    /// A connection counts once held for 300 ms, sample after sample, from
    /// when it began; a brief probe, or a gap, never counts.
    #[test]
    fn only_a_connection_held_for_300_ms_counts() {
        let ms = Duration::from_millis;
        let mut streaks = Streaks::default();
        streaks.observe(ms(0), [(1, true), (2, true)]);
        streaks.observe(ms(10), [(1, true), (2, false)]);
        streaks.observe(ms(20), [(1, true), (2, true)]);
        assert_eq!(streaks.held(ms(299)), []);
        assert_eq!(streaks.held(ms(300)), [(1, ms(0))]);
        assert_eq!(streaks.held(ms(320)), [(1, ms(0)), (2, ms(20))]);
        streaks.observe(ms(330), [(1, false)]);
        assert_eq!(streaks.held(ms(400)), [(2, ms(20))]);
    }
}
