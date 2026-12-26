//! The owner's baseline for a PERF-01 case (#121): one `c2 attach` per
//! session, each in its own host terminal of the case's geometry.

use super::{
    Bench, Fleet, Measured, PREFIX, PROBE, Probes, Tokens, connected, departure, disconnected,
    host, input,
    monitor::{arrival, new_arrival, storm_or_input},
    ready_for_input,
    sampler::{Sampler, Watched},
    until,
};
use crate::harness::within::Within;
use crate::{
    evaluate::Probe,
    matrix::{Case, Scenario},
};
use climon2_test_term::Terminal;
use std::{
    io,
    time::{Duration, Instant},
};

impl Bench {
    /// N attach clients, each on its own terminal, ready; s001's taking
    /// input.
    pub(super) fn standalone(
        &self,
        case: &Case,
        fleet: &mut Fleet,
        probes: &mut Probes,
    ) -> io::Result<Measured> {
        let spawned = Instant::now();
        let mut terminals = Vec::new();
        for session in &fleet.sessions {
            terminals.push(self.spawn(case, fleet, &["attach", &session.id])?);
        }
        let live = fleet.live();
        let (_, ready) = connected(&fleet.baseline, &live, live.len() as u32, spawned);
        probes.record(Probe::Readiness, Some(ready));
        let mut tokens = Tokens::default();
        ready_for_input(&mut terminals[0], &mut tokens)
            .map_err(|error| departure::unready(error, &mut terminals, &fleet.sessions))?;
        let sampler = Sampler::start(
            Watched {
                clients: terminals.iter().map(host::pid).collect(),
                daemons: fleet.daemons(),
                relays: Vec::new(),
                expected: live.len() as u32,
            },
            fleet.baseline.clone(),
        );
        let marks: u64 = terminals.iter().map(Terminal::received_total).sum();
        let start = Instant::now();
        let mut second = 0u32;
        while start.elapsed() < self.window {
            until(start + Duration::from_secs(second.into()));
            match case.scenario {
                Scenario::BackgroundOutput | Scenario::StalledNewerStarts => {
                    probes.record(
                        Probe::Input,
                        input(&mut terminals[0], &tokens.next(), PROBE),
                    );
                }
                Scenario::ReconnectStorm => {
                    storm_or_input(fleet, &mut terminals[0], probes, &mut tokens, second, false);
                }
                Scenario::ContinuousArrivals => {
                    if second.is_multiple_of(2) {
                        let start = Instant::now();
                        let session = new_arrival(self, fleet, &sampler, second)?;
                        let terminal = self.spawn(case, fleet, &["attach", &session.id])?;
                        sampler.add_client(host::pid(&terminal));
                        terminals.push(terminal);
                        probes.record(Probe::Arrival, arrival(&fleet.baseline, &session, start));
                    }
                    probes.record(
                        Probe::Input,
                        input(&mut terminals[0], &tokens.next(), PROBE),
                    );
                }
                _ => {}
            }
            second += 1;
        }
        let display_bytes = terminals.iter().map(Terminal::received_total).sum::<u64>() - marks;
        for terminal in &mut terminals {
            let _ = terminal.send(format!("{PREFIX}d"));
        }
        for terminal in &mut terminals {
            let _ = terminal.wait_exit_within(PROBE);
        }
        Ok(Measured {
            admitted: None,
            web: None,
            relay: None,
            fades: None,
            sampled: sampler.finish(),
            components: None,
            display_bytes,
            notes: vec![
                "standalone clients are the comparison: no sessions drawer, switching or toasts"
                    .into(),
            ],
        })
    }

    /// N attach clients started at once, cold then warm, until every one
    /// is connected, then detached, until the window ends.
    pub(super) fn standalone_loading(
        &self,
        case: &Case,
        fleet: &mut Fleet,
        probes: &mut Probes,
    ) -> io::Result<Measured> {
        let live = fleet.live();
        let sampler = Sampler::start(
            Watched {
                clients: Vec::new(),
                daemons: fleet.daemons(),
                relays: Vec::new(),
                expected: live.len() as u32,
            },
            fleet.baseline.clone(),
        );
        let (mut display_bytes, mut late) = (0, 0);
        let mut readiness = Vec::new();
        let start = Instant::now();
        while readiness.len() < 2 || start.elapsed() < self.window {
            let spawned = Instant::now();
            let mut terminals = Vec::new();
            for session in &fleet.sessions {
                let terminal = self.spawn(case, fleet, &["attach", &session.id])?;
                sampler.add_client(host::pid(&terminal));
                terminals.push(terminal);
            }
            let (_, ready) = connected(&fleet.baseline, &live, live.len() as u32, spawned);
            readiness.push(ready);
            probes.record(Probe::Readiness, Some(ready));
            for (terminal, session) in terminals.iter_mut().zip(&fleet.sessions) {
                let _ = host::input_ready(terminal, &session.title, PROBE);
                let _ = terminal.send(format!("{PREFIX}d"));
            }
            let mut stayed = Vec::new();
            for (terminal, session) in terminals.iter_mut().zip(&fleet.sessions) {
                stayed.extend(departure::stayed(terminal, &session.title, PROBE));
                display_bytes += terminal.received_total();
            }
            late += stayed.len();
            drop(terminals);
            disconnected(&fleet.baseline, &live, &stayed)?;
        }
        Ok(Measured {
            admitted: None,
            web: None,
            relay: None,
            fades: None,
            sampled: sampler.finish(),
            components: None,
            display_bytes,
            notes: vec![format!(
                "{} starts: cold readiness {} ms, then warm; {late} client(s) had not exited {} s \
                 after the detach keys",
                readiness.len(),
                readiness[0].as_millis(),
                PROBE.as_secs()
            )],
        })
    }
}
