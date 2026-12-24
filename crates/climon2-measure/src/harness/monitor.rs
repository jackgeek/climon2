//! The monitor's side of a PERF-01 case: one `c2 monitor` on one host
//! terminal, started ready with s001 selected, then each second of the
//! window as the case's scenario says; or, for cold and warm loading,
//! started and left again until the window ends.

use super::candidate::Session;
use super::{
    Bench, Fleet, Measured, PREFIX, PROBE, Probes, SETUP, STORM, Tokens, admitted, ask, connected,
    departure, disconnected,
    drawer::{select, sessions_list, switch},
    host, input, ready_for_input, remote,
    sampler::{Baseline, Sampler, Watched},
    until,
};
use crate::harness::within::Within;
use crate::{
    evaluate::Probe,
    matrix::{Case, Scenario},
    relay::Relayed,
    sample,
};
use climon2_test_term::Terminal;
use std::{
    io,
    time::{Duration, Instant},
};

/// The host leaving the alternate screen: the monitor releasing it.
const ALTERNATE_OFF: &[u8] = b"\x1b[?1049l";
/// A STA-02 sampler probe's bound: ten quiet seconds and the sampling.
const SAMPLER: Duration = Duration::from_secs(30);

/// A toast's top-left corner, where its clockwise border draw starts: no
/// drawer, hidden in these cases, nor any workload output has one.
const TOAST_CORNER: char = '┌';

/// Whether `screen` shows the toast of session `title`: toasts hold only
/// the session's label (NOT-02, spec #845), after their border and a
/// space; no other line starts a label so with the drawers hidden.
fn toasted(screen: &str, title: &str) -> bool {
    screen.contains(&format!("│ {title} "))
}

impl Bench {
    /// The monitor started, ready, s001 selected and taking input.
    pub(super) fn monitor(
        &self,
        case: &Case,
        fleet: &mut Fleet,
        probes: &mut Probes,
    ) -> io::Result<Measured> {
        let spawned = Instant::now();
        let mut terminal = self.spawn(case, fleet, &["monitor"])?;
        let live = fleet.live();
        let ready;
        (fleet.admitted, ready) = connected(&fleet.baseline, &live, live.len() as u32, spawned);
        probes.record(Probe::Readiness, Some(ready));
        fleet.full = fleet.admitted.len() < live.len();
        let baseline = &fleet.baseline;
        let remote_admitted = fleet.remote.as_mut().map(|remote| remote.settle(baseline));
        let remote = fleet.remote.as_ref();
        let mut tokens = Tokens::default();
        let (selected, silent) = match remote.and_then(|remote| remote.targets.first()) {
            // A relay flood controls a remote session, as only the
            // controller's display crosses the link.
            Some(session) => (session.title.as_str(), false),
            None => ("s001", case.scenario.rates().selected == 0),
        };
        select(&mut terminal, selected, silent)?;
        if silent {
            // Under sustained output the echo scrolls away between frames.
            ready_for_input(&mut terminal, &mut tokens)?;
        }
        let sampler = Sampler::start(
            Watched {
                clients: vec![host::pid(&terminal)],
                daemons: fleet.daemons(),
                relays: remote.iter().map(|remote| remote.pid()).collect(),
                expected: live.len() as u32,
            },
            fleet.baseline.clone(),
        );
        let mark = terminal.received_total();
        let mut notes = Vec::new();
        let start = Instant::now();
        let mut second = 0u32;
        while start.elapsed() < self.window {
            until(start + Duration::from_secs(second.into()));
            self.monitor_step(
                case,
                fleet,
                &sampler,
                &mut terminal,
                probes,
                &mut tokens,
                second,
            )?;
            second += 1;
        }
        if case.scenario == Scenario::SustainedOutput {
            notes.push(
                "input is not probed under sustained scrolling output: its echo scrolls away \
                 between frames; the sessions list and global actions are"
                    .to_owned(),
            );
        }
        let display_bytes = terminal.received_total() - mark;
        let components = sample::components(host::client(&terminal));
        let remote = fleet.remote.as_ref().zip(remote_admitted);
        let relay = remote.map(|(remote, admitted)| remote.relayed(admitted));
        probes.record(Probe::ExitStart, exit(&mut terminal));
        let sampled = sampler.finish();
        Ok(Measured {
            admitted: Some(fleet.admitted.len() as u32),
            fades: None,
            relay: relay.map(|relayed| Relayed {
                usage: sample::usage(&sampled.relays),
                ..relayed
            }),
            sampled,
            components,
            display_bytes,
            notes,
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn monitor_step(
        &self,
        case: &Case,
        fleet: &mut Fleet,
        sampler: &Sampler,
        terminal: &mut Terminal,
        probes: &mut Probes,
        tokens: &mut Tokens,
        second: u32,
    ) -> io::Result<()> {
        match case.scenario {
            Scenario::PassiveIdle | Scenario::Loading | Scenario::DrawerFades => {}
            Scenario::BackgroundOutput => {
                probes.record(Probe::Input, input(terminal, &tokens.next(), PROBE));
                if second % 5 == 1 {
                    sessions_list(terminal, probes);
                }
                if second % 5 == 3 {
                    match fleet.unattended() {
                        Some(session) => attention(terminal, &session, probes)?,
                        None if fleet.full && fleet.attended == 0 => {
                            probes.leave_out(Probe::Attention);
                        }
                        None => {}
                    }
                }
            }
            Scenario::SustainedOutput => {
                if fleet.full {
                    probes.leave_out(Probe::Sampler);
                } else if second == 0 {
                    let sampled = status_sampler(self, fleet, sampler, terminal)?;
                    probes.record(Probe::Sampler, sampled);
                }
                sessions_list(terminal, probes);
            }
            Scenario::Switching => {
                let targets = admitted(&fleet.sessions, &fleet.admitted);
                match targets.get(second as usize % targets.len().max(1)) {
                    Some(target) => switch(terminal, &target.title, true, probes),
                    None => probes.leave_out(Probe::Switch),
                }
                if second % 5 == 4 {
                    sessions_list(terminal, probes);
                }
            }
            Scenario::ReconnectStorm => {
                storm_or_input(fleet, terminal, probes, tokens, second, true);
            }
            Scenario::ContinuousArrivals => {
                if second.is_multiple_of(2) {
                    arrive(self, fleet, sampler, probes, second)?;
                }
                probes.record(Probe::Input, input(terminal, &tokens.next(), PROBE));
            }
            Scenario::RelayFlood => {
                if let Some(remote) = &fleet.remote {
                    remote::step(remote, terminal, probes, second);
                }
            }
            Scenario::StalledNewerStarts => {
                probes.record(Probe::Input, input(terminal, &tokens.next(), PROBE));
                if second % 5 == 1 {
                    sessions_list(terminal, probes);
                }
            }
        }
        Ok(())
    }

    /// The monitor started cold, then warm, until the window ends: each
    /// start until every session is connected, then prefix+x.
    pub(super) fn monitor_loading(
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
        let (mut admitted, mut display_bytes, mut components) = (0, 0, None);
        let mut readiness = Vec::new();
        let start = Instant::now();
        while readiness.len() < 2 || start.elapsed() < self.window {
            let spawned = Instant::now();
            let mut terminal = self.spawn(case, fleet, &["monitor"])?;
            sampler.add_client(host::pid(&terminal));
            let (count, ready) = connected(&fleet.baseline, &live, live.len() as u32, spawned);
            admitted = count.len() as u32;
            readiness.push(ready);
            probes.record(Probe::Readiness, Some(ready));
            components = sample::components(host::client(&terminal)).or(components);
            probes.record(Probe::ExitStart, exit(&mut terminal));
            display_bytes += terminal.received_total();
            let stayed = departure::stayed(&mut terminal, "the monitor", Duration::ZERO);
            disconnected(&fleet.baseline, &live, stayed.as_slice())?;
        }
        Ok(Measured {
            admitted: Some(admitted),
            relay: None,
            fades: None,
            sampled: sampler.finish(),
            components,
            display_bytes,
            notes: vec![format!(
                "{} starts: cold readiness {} ms, then warm",
                readiness.len(),
                readiness[0].as_millis()
            )],
        })
    }
}

/// Prefix+x until the host is released, then the monitor's exit.
pub(super) fn exit(terminal: &mut Terminal) -> Option<Duration> {
    let mark = terminal.received_total();
    let start = Instant::now();
    terminal.send(format!("{PREFIX}x")).ok()?;
    let released = terminal
        .wait_for_bytes_since_within(mark, ALTERNATE_OFF, PROBE)
        .ok()
        .map(|()| start.elapsed());
    let _ = terminal.wait_exit_within(SETUP);
    released
}

/// An unselected session reports attention: until its toast starts to
/// show, its border's top-left corner drawn (attention presentation), then
/// from there until the toast's text shows and until it is gone (NOT-02);
/// then it works again. The redesigned toast rings the host bell only once
/// its whole title is written, after its 400 ms border draw (NOT-02, spec
/// #845), so the bell no longer marks presentation.
fn attention(terminal: &mut Terminal, session: &Session, probes: &mut Probes) -> io::Result<()> {
    let start = Instant::now();
    ask(session, "attention")?;
    let presented = terminal
        .wait_for_screen_within(PROBE, |screen| screen.contains(TOAST_CORNER))
        .ok()
        .map(|()| start.elapsed());
    probes.record(Probe::Attention, presented);
    if presented.is_some() {
        let first = Instant::now();
        let shown = terminal
            .wait_for_screen_within(PROBE, |screen| toasted(screen, &session.title))
            .ok()
            .map(|()| first.elapsed());
        probes.record(Probe::ToastText, shown);
        let gone = terminal
            .wait_for_screen_within(Duration::from_secs(10), |screen| {
                !toasted(screen, &session.title)
            })
            .ok()
            .map(|()| first.elapsed());
        probes.record(Probe::ToastGone, gone);
    }
    ask(session, "working")
}

/// A new heuristic session, h001, titles itself and falls silent: from its
/// creation until its attention toast shows, ten quiet seconds and the
/// daemon's sampling later (STA-02, the sampler under load).
fn status_sampler(
    bench: &Bench,
    fleet: &mut Fleet,
    sampler: &Sampler,
    terminal: &mut Terminal,
) -> io::Result<Option<Duration>> {
    let start = Instant::now();
    let session = fleet.user.start(&bench.measure, "h001", 0, false, true)?;
    sampler.add_session(session.daemon);
    fleet.sessions.push(session);
    fleet
        .notes
        .push("a heuristic session, h001, arrives at the window's start for STA-02".into());
    Ok(terminal
        .wait_for_screen_within(SAMPLER, |screen| toasted(screen, "h001"))
        .ok()
        .map(|()| start.elapsed()))
}

/// Every 15 s from the fifth: every daemon stopped for [`STORM`], the
/// monitor's sessions list probed meanwhile, then resumed, until typed input
/// echoes again (recovery). Typed input every other second.
pub(super) fn storm_or_input(
    fleet: &Fleet,
    terminal: &mut Terminal,
    probes: &mut Probes,
    tokens: &mut Tokens,
    second: u32,
    monitor: bool,
) {
    if second % 15 != 5 {
        probes.record(Probe::Input, input(terminal, &tokens.next(), PROBE));
        return;
    }
    let daemons = fleet.daemons();
    let resume = Instant::now() + STORM;
    host::stop(&daemons);
    if monitor {
        sessions_list(terminal, probes);
    }
    until(resume);
    host::resume(&daemons);
    probes.record(Probe::Recovery, input(terminal, &tokens.next(), SETUP));
}

/// A new session, a{second}, at the background rate.
pub(super) fn new_arrival(
    bench: &Bench,
    fleet: &mut Fleet,
    sampler: &Sampler,
    second: u32,
) -> io::Result<Session> {
    let session = fleet
        .user
        .start(&bench.measure, &format!("a{second:03}"), 0, false, false)?;
    sampler.add_session(session.daemon);
    fleet.sessions.push(session.clone());
    Ok(session)
}

/// From `start` until a client is connected to `session`.
pub(super) fn arrival(baseline: &Baseline, session: &Session, start: Instant) -> Option<Duration> {
    let (held, began) = connected(baseline, &[session.daemon], 1, start);
    (!held.is_empty()).then_some(began)
}

fn arrive(
    bench: &Bench,
    fleet: &mut Fleet,
    sampler: &Sampler,
    probes: &mut Probes,
    second: u32,
) -> io::Result<()> {
    let start = Instant::now();
    let session = new_arrival(bench, fleet, sampler, second)?;
    if fleet.full {
        probes.leave_out(Probe::Arrival);
    } else {
        probes.record(Probe::Arrival, arrival(&fleet.baseline, &session, start));
    }
    Ok(())
}
