//! This platform's qualified requirements, measured in the monitor before
//! the cases (PERF-01; owner, 2026-11-16).

use super::{Bench, Fleet, SETUP, connected, monitor::exit};
use super::{
    candidate::{Session, User},
    host,
    sampler::Baseline,
};
use crate::{evaluate::Requirement, matrix::Case, report::Qualification, sample};
use climon2_platform::library::Loader;
use std::{
    io, thread,
    time::{Duration, Instant},
};

impl Bench {
    /// Measures this platform's requirements in the monitor: descriptors
    /// and threads with no session, one and eleven, each once every session
    /// is connected and a second has passed.
    pub fn qualify(&self, case: &Case) -> io::Result<Qualification> {
        // Sessions no client ever sees, in a home of their own, give the
        // descriptors a daemon holds without a client.
        let unseen = Fleet {
            user: User::new(&self.candidate, None)?,
            sessions: Vec::new(),
            stalled: Vec::new(),
            baseline: Baseline::default(),
            notes: Vec::new(),
            attended: 0,
            remote: None,
        };
        // Two: on Windows the first daemon in a home holds more handles
        // than those after it, and the fleet's daemons all come after the
        // monitor; the mode's tie goes to the fewer (#388).
        let sessions =
            ["b001", "b002"].map(|title| unseen.user.start(&self.measure, title, 0, false, false));
        let sessions: Vec<Session> = sessions.into_iter().collect::<io::Result<_>>()?;
        let daemons: Vec<i32> = sessions.iter().map(|session| session.daemon).collect();
        let mode = Baseline::of(&daemons).mode;
        let baseline = Baseline::from_counts(&[(0, mode)], false);
        unseen.user.end(&sessions);
        let mut fleet = Fleet {
            user: User::new(&self.candidate, None)?,
            sessions: Vec::new(),
            stalled: Vec::new(),
            baseline,
            notes: Vec::new(),
            attended: 0,
            remote: None,
        };
        let mut terminal = self.spawn(case, &fleet, &["monitor"])?;
        terminal.wait_for_text("No sessions to show.", SETUP)?;
        let mut counts = Vec::new();
        for target in [0, 1, 11] {
            while fleet.sessions.len() < target {
                let title = format!("s{:03}", fleet.sessions.len() + 1);
                let session = fleet.user.start(&self.measure, &title, 0, false, false)?;
                fleet.sessions.push(session);
            }
            let daemons = fleet.daemons();
            let (count, _) = connected(&fleet.baseline, &daemons, target as u32, Instant::now());
            if count < target as u32 {
                return Err(io::Error::other(format!(
                    "{count} of {target} sessions connected"
                )));
            }
            thread::sleep(Duration::from_secs(1));
            let own = sample::sample(host::client(&terminal))
                .ok_or_else(|| io::Error::other("the monitor is gone"))?;
            counts.push((own.descriptors, own.threads));
        }
        let _ = exit(&mut terminal);
        let embedded = *Loader::new(self.candidate.home.clone())
            .load(&self.candidate.version)
            .map_err(io::Error::other)?
            .requirements();
        let [(fd0, th0), (fd1, th1), (fd11, th11)] = counts[..] else {
            unreachable!("three counts")
        };
        let per = |more: u32, fewer: u32| u64::from(more.saturating_sub(fewer)).div_ceil(10);
        let instance_descriptors = per(fd11, fd1);
        let threads = per(th11, th1);
        let load_descriptors =
            u64::from(fd1.saturating_sub(fd0)).saturating_sub(instance_descriptors);
        Ok(Qualification {
            requirements: vec![
                Requirement {
                    field: "workers",
                    measured: threads.saturating_sub(1),
                    embedded: embedded.workers.into(),
                },
                Requirement {
                    field: "instance_descriptors",
                    measured: instance_descriptors,
                    embedded: embedded.instance_descriptors.into(),
                },
                Requirement {
                    field: "load_descriptors",
                    measured: load_descriptors,
                    embedded: embedded.load_descriptors.into(),
                },
            ],
            evidence: vec![
                format!(
                    "Monitor at {}: descriptors {fd0}/{fd1}/{fd11} and threads {th0}/{th1}/{th11} \
                     with 0/1/11 connected sessions. Per session: the 10-session difference over \
                     10, rounded up; workers are threads per session less the owner thread; load \
                     descriptors are the first session's increase less one session's.",
                    case.geometry
                ),
                format!(
                    "Not measured from outside the monitor (owner question on #121): release_bytes \
                     {}, instance_bytes {}, owner_stack_bytes {}, worker_stack_bytes {} stay as \
                     embedded.",
                    embedded.release_bytes,
                    embedded.instance_bytes,
                    embedded.owner_stack_bytes,
                    embedded.worker_stack_bytes
                ),
            ],
        })
    }
}
