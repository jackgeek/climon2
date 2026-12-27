//! Drives the exact candidate archive through the matrix: for each case, N
//! sessions of the workload, measured once under one `c2 monitor` and
//! once under N `c2 attach` clients in N terminals (the owner's
//! baseline, #121). A LIM-13 relay flood puts remote sessions, behind a
//! relay, in place of half the local ones, and runs the monitor alone;
//! #860's drawer fades run the monitor alone too, with and without the
//! host's colour replies. Every wait is bounded; a probe that outlives its
//! bound is recorded as a timeout, never retried into a sample.
//!
//! The monitor's own side is in `monitor`, the standalone baseline in
//! `standalone`, the drawer fades in `fades`, the requirements in
//! `qualify`; the sessions drawer and the links dialog are driven as the
//! packaged suites find them (`drawer`, `links`). The web monitor's cases
//! (WMEAS) are in `web`.

pub mod candidate;
mod departure;
mod drawer;
mod environment;
mod fades;
pub mod forward;
#[cfg_attr(unix, path = "host/unix.rs")]
#[cfg_attr(windows, path = "host/windows.rs")]
mod host;
mod links;
mod monitor;
mod qualify;
pub mod remote;
pub mod sampler;
mod standalone;
#[cfg_attr(unix, path = "web/unix.rs")]
#[cfg_attr(windows, path = "web/windows.rs")]
mod web;
mod within;

use crate::{
    args,
    evaluate::Latencies,
    evaluate::Probe,
    fades::Fades,
    gaps::Gaps,
    harness::within::Within,
    matrix::{Case, Population, Scenario, selected},
    relay::Relayed,
    report::{Mode, Outcome, Qualification, Record, Report, Run, outcome},
    sample,
    web::Web,
};
use candidate::{Candidate, Session, User};
use climon2_test_term::{Options, Terminal};
use remote::Remote;
use sampler::{Baseline, Streaks};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
    process::{Command, Output},
    thread,
    time::{Duration, Instant},
};

/// The default escape prefix, Ctrl+].
const PREFIX: &str = "\x1d";
/// A bound for starting, readiness and exit.
const SETUP: Duration = Duration::from_secs(60);
/// A probe that takes longer than this is a timeout.
const PROBE: Duration = Duration::from_secs(5);
/// Readiness ends once no further client connects for this long.
const SETTLE: Duration = Duration::from_secs(5);
/// How long a reconnect storm stalls every daemon.
const STORM: Duration = Duration::from_secs(3);
/// The colours a host answers the colour queries with: each palette
/// index, 256 the default foreground and 257 the default background.
type Replies = &'static [(usize, [u8; 3])];
/// A host that answers no colour query: the PERF-01 and LIM-13 hosts, and
/// #860's baseline without fades.
const NO_COLOURS: &[(usize, [u8; 3])] = &[];
/// A sufficient configuration, disclosed, for exact populations the
/// defaults cannot admit (an owner question on #121).
fn sufficient() -> Value {
    json!({ "memory": { "total_bytes": 2_147_483_648u64 } })
}

/// Whether `child` exited successfully by `deadline`; killed and reaped if
/// not.
pub(crate) fn reaped(mut child: std::process::Child, deadline: Instant) -> bool {
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(5)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return false;
            }
        }
    }
}

/// Runs `command` to completion within `bound`, or kills and reaps it.
pub(crate) fn bounded(mut command: Command, bound: Duration) -> io::Result<Output> {
    let mut child = command.spawn()?;
    let deadline = Instant::now() + bound;
    while child.try_wait()?.is_none() {
        if Instant::now() >= deadline {
            child.kill()?;
            let output = child.wait_with_output()?;
            return Err(io::Error::other(format!(
                "{command:?} outlived {bound:?}; it wrote {:?}",
                String::from_utf8_lossy(&output.stderr)
            )));
        }
        thread::sleep(Duration::from_millis(5));
    }
    child.wait_with_output()
}

/// The emulated host: it answers queries, with `colours` for the colour
/// queries, and keeps no scrollback.
fn options(colours: Replies) -> Options {
    Options {
        replies: true,
        colours,
        kitty: false,
        alt_sends_escape_reset: false,
        title_stack: true,
        history: 0,
        recent: 1 << 20,
    }
}

/// Uppercase probe tokens, unique within a run: no workload output holds one.
#[derive(Default)]
struct Tokens(u32);

impl Tokens {
    fn next(&mut self) -> String {
        self.0 += 1;
        let letter = |shift: u32| char::from(b'A' + ((self.0 / 26u32.pow(shift)) % 26) as u8);
        format!("Q{}{}{}", letter(2), letter(1), letter(0))
    }
}

/// One run's latencies by probe, and what it did not measure.
#[derive(Default)]
struct Probes {
    latencies: BTreeMap<Probe, Latencies>,
    gaps: Gaps,
}

impl Probes {
    fn record(&mut self, probe: Probe, latency: Option<Duration>) {
        let latencies = self.latencies.entry(probe).or_default();
        match latency {
            Some(latency) => latencies.samples.push(latency),
            None => latencies.timeouts += 1,
        }
    }

    /// `probe` cannot be measured: the monitor has admitted no session for
    /// it.
    fn leave_out(&mut self, probe: Probe) {
        self.gaps.left_out.insert(probe);
    }
}

/// Typed `token` until the terminal paints its echo, then Enter.
fn input(terminal: &mut Terminal, token: &str, bound: Duration) -> Option<Duration> {
    let mark = terminal.received_total();
    let start = Instant::now();
    terminal.send(token).ok()?;
    let echoed = terminal.wait_for_bytes_since_within(mark, token.as_bytes(), bound);
    let elapsed = start.elapsed();
    let _ = terminal.send("\r");
    echoed.ok().map(|()| elapsed)
}

/// Types until the session answers, since keys typed during a restoration
/// are discarded and nothing on the screen marks its end.
fn ready_for_input(terminal: &mut Terminal, tokens: &mut Tokens) -> io::Result<()> {
    let deadline = Instant::now() + SETUP;
    while Instant::now() < deadline {
        if input(terminal, &tokens.next(), Duration::from_secs(1)).is_some() {
            return Ok(());
        }
    }
    Err(io::Error::other(format!(
        "typed input never echoed:\n{}",
        terminal.screen()
    )))
}

/// Writes `line` to a workload's attention channel.
fn ask(session: &Session, line: &str) -> io::Result<()> {
    session
        .attention
        .as_ref()
        .ok_or_else(|| io::Error::other("no attention channel"))?
        .ask(line)
}

/// Polls until `expected` of `daemons` hold a client's connection, or none
/// more for [`SETTLE`]: which, and when since `start` (the clients'
/// spawning) the last of them connected.
fn connected(
    baseline: &Baseline,
    daemons: &[i32],
    expected: u32,
    start: Instant,
) -> (Vec<i32>, Duration) {
    let mut streaks = Streaks::default();
    let (mut most, mut last, mut changed) = (Vec::new(), Duration::ZERO, Duration::ZERO);
    loop {
        let at = start.elapsed();
        streaks.observe(
            at,
            daemons.iter().map(|&pid| (pid, baseline.connected(pid))),
        );
        let held = streaks.held(at);
        if held.len() > most.len() {
            most = held.iter().map(|(daemon, _)| *daemon).collect();
            last = held.iter().map(|(_, began)| *began).max().unwrap_or(last);
            changed = at;
        }
        if most.len() as u32 >= expected || at >= SETUP || at >= changed + SETTLE {
            return (most, last);
        }
        thread::sleep(Duration::from_millis(10));
    }
}

/// Polls until no client is connected to any of `daemons`; `stayed` says
/// which clients had not exited.
fn disconnected(baseline: &Baseline, daemons: &[i32], stayed: &[String]) -> io::Result<()> {
    let deadline = Instant::now() + SETUP;
    loop {
        let attached = baseline.attached(daemons);
        if attached.is_empty() {
            return Ok(());
        }
        if Instant::now() >= deadline {
            return Err(departure::never_left(baseline, &attached, stayed));
        }
        thread::sleep(Duration::from_millis(20));
    }
}

/// Every log below `home`'s `logs` whose file name starts with `prefix`,
/// read and joined: a relay's are `relay-...`, the monitor's the others.
fn logs(home: &Path, prefix: &str) -> String {
    let mut files = Vec::new();
    collect(&home.join("logs"), &mut files);
    files.retain(|path| {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        name.starts_with(prefix)
    });
    files
        .iter()
        .filter_map(|path| fs::read_to_string(path).ok())
        .collect()
}

/// The files below `directory`, recursively.
fn collect(directory: &Path, files: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(directory) else {
        return;
    };
    for path in entries.filter_map(|entry| Some(entry.ok()?.path())) {
        if path.is_dir() {
            collect(&path, files);
        } else {
            files.push(path);
        }
    }
}

/// The `sessions` whose daemon is among the `admitted`. A monitor lists
/// every session, but one it has not admitted has no title, only a command
/// line, and neither restores nor shows a toast (#1220).
fn admitted<'a>(sessions: &'a [Session], admitted: &[i32]) -> Vec<&'a Session> {
    let admitted = |session: &&Session| admitted.contains(&session.daemon);
    sessions.iter().filter(admitted).collect()
}

/// Sleeps until `at`, if it is still ahead.
fn until(at: Instant) {
    thread::sleep(at.saturating_duration_since(Instant::now()));
}

/// A case's sessions and their user; ended when dropped.
struct Fleet {
    user: User,
    sessions: Vec<Session>,
    /// Newer sessions stalled from the start.
    stalled: Vec<i32>,
    /// The daemons the monitor had connected to once it was ready.
    admitted: Vec<i32>,
    /// It had not admitted every session by then, so it has no room for a
    /// new one.
    full: bool,
    baseline: Baseline,
    notes: Vec<String>,
    attended: usize,
    /// A relay flood's remote sessions, counted as local ones are.
    remote: Option<Remote>,
}

impl Fleet {
    /// No sessions yet, of `user`, whose daemons hold `baseline`'s
    /// descriptors without a client.
    fn of(user: User, baseline: Baseline) -> Self {
        Self {
            user,
            sessions: Vec::new(),
            stalled: Vec::new(),
            admitted: Vec::new(),
            full: false,
            baseline,
            notes: Vec::new(),
            attended: 0,
            remote: None,
        }
    }

    fn live(&self) -> Vec<i32> {
        let mut live: Vec<i32> = self
            .sessions
            .iter()
            .map(|session| session.daemon)
            .filter(|daemon| !self.stalled.contains(daemon))
            .collect();
        live.extend(self.remote.iter().flat_map(Remote::daemons));
        live
    }

    fn daemons(&self) -> Vec<i32> {
        let local = self.sessions.iter().map(|session| session.daemon);
        local
            .chain(self.remote.iter().flat_map(Remote::daemons))
            .collect()
    }

    /// The next admitted session with an attention FIFO that has not yet
    /// reported attention: a monitor toasts each attention episode once.
    fn unattended(&mut self) -> Option<Session> {
        let session = admitted(&self.sessions, &self.admitted)
            .into_iter()
            .filter(|session| session.attention.is_some())
            .nth(self.attended)?
            .clone();
        self.attended += 1;
        Some(session)
    }
}

impl Drop for Fleet {
    fn drop(&mut self) {
        self.user.end(&self.sessions);
    }
}

pub struct Bench {
    candidate: Candidate,
    measure: PathBuf,
    window: Duration,
    /// The folder with Node, Playwright and Chromium, if one was given.
    browser: Option<PathBuf>,
}

impl Bench {
    pub fn new(
        candidate: Candidate,
        measure: PathBuf,
        window: Duration,
        browser: Option<PathBuf>,
    ) -> Self {
        Self {
            candidate,
            measure,
            window,
            browser,
        }
    }

    /// The case's sessions: s001 (selected, at the selected rate), the rest
    /// at the background rate, each with an attention FIFO for background
    /// output; and for stalled newer starts, a tenth more newer sessions,
    /// stopped.
    fn fleet(&self, case: &Case, limits: Option<&Value>) -> io::Result<Fleet> {
        let user = User::new(&self.candidate, limits)?;
        let mut fleet = Fleet::of(user, Baseline::default());
        let rates = case.scenario.rates();
        let offered = case.population.offered();
        let local = offered - case.remote();
        for index in 1..=local {
            let rate = if index == 1 {
                rates.selected
            } else {
                rates.background
            };
            let attention = index >= 2 && case.scenario == Scenario::BackgroundOutput;
            let session = fleet.user.start_with_history(
                &self.measure,
                &format!("s{index:03}"),
                rate,
                case.scenario.history(),
                attention,
                false,
            )?;
            fleet.sessions.push(session);
        }
        if case.remote() > 0 {
            let titles: Vec<String> = (local + 1..=offered).map(|i| format!("r{i:03}")).collect();
            let remote = Remote::start(
                &self.candidate,
                &self.measure,
                &fleet.user,
                &titles,
                rates.remote,
            )?;
            fleet.remote = Some(remote);
            fleet.notes.push(format!(
                "LIM-13: {} remote session(s) r{:03}.. write {} B/s each behind a relay at the \
                 default relay.limits, in a home of its own; the link carries the relay's bytes \
                 to the hub monitor at {} B/s",
                titles.len(),
                local + 1,
                rates.remote,
                remote::LINK_RATE
            ));
        }
        if case.scenario == Scenario::StalledNewerStarts {
            let stalled = (offered / 10).max(1);
            for index in 1..=stalled {
                let session =
                    fleet
                        .user
                        .start(&self.measure, &format!("n{index:03}"), 0, false, false)?;
                fleet.stalled.push(session.daemon);
                fleet.sessions.push(session);
            }
            fleet.notes.push(format!(
                "{stalled} newer session(s) n001.. are stopped ({}) from the start",
                host::STOP
            ));
        }
        fleet.baseline = Baseline::settled(&fleet.daemons(), SETUP)?;
        host::stop(&fleet.stalled);
        Ok(fleet)
    }

    /// One case: the monitor at the default limits, again with a disclosed
    /// sufficient configuration if the defaults admit fewer than an exact
    /// population, and the standalone clients; or #860's drawer fades'
    /// runs.
    pub fn case(&self, case: Case) -> (Record, Option<String>) {
        if let Some(reason) = case.left_out(cfg!(windows), self.browser.is_some()) {
            return (
                Record {
                    case,
                    runs: Vec::new(),
                    outcome: Outcome::NotRun(reason.to_owned()),
                },
                None,
            );
        }
        let mut runs = Vec::new();
        let result = match case.scenario {
            Scenario::DrawerFades => self.fading(&case, &mut runs),
            scenario if scenario.web().is_some() => self.web_case(&case, &mut runs),
            _ => self.measured(&case, &mut runs),
        };
        let (outcome, error) = match result {
            Ok(()) => (outcome(&case, &runs), None),
            Err(error) => {
                let error = format!("harness error: {error}");
                (Outcome::NotRun(error.clone()), Some(error))
            }
        };
        (
            Record {
                case,
                runs,
                outcome,
            },
            error,
        )
    }

    /// A PERF-01 or LIM-13 case's runs, into `runs`.
    fn measured(&self, case: &Case, runs: &mut Vec<Run>) -> io::Result<()> {
        let defaults = self.run(case, Mode::Monitor, None, NO_COLOURS)?;
        let short = defaults
            .admitted
            .is_some_and(|admitted| admitted < defaults.offered);
        runs.push(defaults);
        if case.remote() > 0 {
            // LIM-13 sets no target, and a remote session has no
            // standalone client to compare.
            return Ok(());
        }
        if short && matches!(case.population, Population::Sessions(_)) {
            runs.push(self.run(case, Mode::Monitor, Some(sufficient()), NO_COLOURS)?);
        }
        runs.push(self.run(case, Mode::Standalone, None, NO_COLOURS)?);
        Ok(())
    }

    /// #860's drawer fades, into `runs`: the monitor on a host that
    /// answers the colour queries, at the default frame cap and at the
    /// highest, then on one that does not, at the default.
    fn fading(&self, case: &Case, runs: &mut Vec<Run>) -> io::Result<()> {
        for (limits, colours) in fades::runs() {
            runs.push(self.run(case, Mode::Monitor, limits, colours)?);
        }
        Ok(())
    }

    /// One run of `case` by `mode`, with `limits` as `monitor.limits` (or
    /// the defaults), on hosts answering the colour queries with
    /// `colours`.
    fn run(
        &self,
        case: &Case,
        mode: Mode,
        limits: Option<Value>,
        colours: Replies,
    ) -> io::Result<Run> {
        let start = Instant::now();
        let fleet = self.fleet(case, limits.as_ref())?;
        eprintln!(
            "climon2-measure: {case} {}: {} sessions started in {:.1} s",
            mode.name(),
            fleet.daemons().len(),
            start.elapsed().as_secs_f64()
        );
        self.run_of(case, mode, limits, colours, fleet)
    }

    /// [`Bench::run`] with the sessions of `fleet`.
    fn run_of(
        &self,
        case: &Case,
        mode: Mode,
        limits: Option<Value>,
        colours: Replies,
        mut fleet: Fleet,
    ) -> io::Result<Run> {
        let start = Instant::now();
        let mut probes = Probes::default();
        let mut measured = match (mode, case.scenario) {
            (Mode::Monitor, Scenario::DrawerFades) => {
                let host = fades::Host::of(limits.as_ref(), colours);
                self.fades(case, &mut fleet, &mut probes, host)
            }
            (Mode::Web, _) => self.web(case, &mut fleet, &mut probes),
            (Mode::Monitor, Scenario::Loading) => {
                self.monitor_loading(case, &mut fleet, &mut probes)
            }
            (Mode::Standalone, Scenario::Loading) => {
                self.standalone_loading(case, &mut fleet, &mut probes)
            }
            (Mode::Monitor, _) => self.monitor(case, &mut fleet, &mut probes),
            (Mode::Standalone, _) => self.standalone(case, &mut fleet, &mut probes),
        }?;
        measured.notes.append(&mut fleet.notes);
        eprintln!(
            "climon2-measure: {case} {}: measured after {:.1} s",
            mode.name(),
            start.elapsed().as_secs_f64()
        );
        Ok(Run {
            configuration: limits,
            admitted: measured.admitted,
            clients: sample::usage(&measured.sampled.clients),
            daemons: sample::usage(&measured.sampled.daemons),
            components: measured.components,
            latencies: probes.latencies,
            gaps: probes.gaps,
            display_bytes: measured.display_bytes,
            backlog_max: Some(measured.sampled.backlog_max),
            relay: measured.relay,
            fades: measured.fades,
            web: measured.web,
            notes: measured.notes,
            ..Run::of(mode, case.population.offered())
        })
    }

    fn spawn(&self, case: &Case, fleet: &Fleet, args: &[&str]) -> io::Result<Terminal> {
        self.spawn_on(case, fleet, args, NO_COLOURS)
    }

    /// [`Bench::spawn`] on a host answering the colour queries with
    /// `colours`.
    fn spawn_on(
        &self,
        case: &Case,
        fleet: &Fleet,
        args: &[&str],
        colours: Replies,
    ) -> io::Result<Terminal> {
        let geometry = case.geometry;
        Terminal::spawn_with(
            fleet.user.terminal_command(args),
            geometry.rows,
            geometry.cols,
            options(colours),
        )
    }
}

/// What a mode's window measured beside its probes.
struct Measured {
    admitted: Option<u32>,
    relay: Option<Relayed>,
    fades: Option<Fades>,
    web: Option<Web>,
    sampled: sampler::Sampled,
    components: Option<sample::Components>,
    display_bytes: u64,
    notes: Vec<String>,
}

/// Whether this process was started as the relay that runs the harness
/// outside every job (Windows): then it has relayed and does nothing else.
pub fn relayed() -> bool {
    host::relayed()
}

/// Measures every selected case and writes `report.json` and `report.md`
/// to the output directory. Whether every case ran without a harness error.
pub fn measure(options: &args::Run) -> io::Result<bool> {
    host::prepare();
    if let Some(clean) = host::outside_every_job()? {
        return Ok(clean);
    }
    host::raise_descriptor_limit();
    let measure = std::env::current_exe()?;
    let candidate = Candidate::install(&options.archive)?;
    let environment = environment::environment(&candidate, options.window);
    let bench = Bench::new(candidate, measure, options.window, options.browser.clone());
    let only = options.only.as_deref();
    let cases = selected(&options.geometries, only, host::RELAY_FLOOD);
    let mut clean = true;
    let qualification = match cases.first() {
        Some(case) => bench.qualify(case).unwrap_or_else(|error| {
            clean = false;
            Qualification {
                requirements: Vec::new(),
                evidence: vec![format!("harness error: {error}")],
            }
        }),
        None => Qualification::default(),
    };
    let mut report = Report {
        environment,
        qualification,
        records: Vec::new(),
    };
    for case in cases {
        eprintln!("climon2-measure: {case}");
        let (record, error) = bench.case(case);
        if let Some(error) = error {
            eprintln!("climon2-measure: {case}: {error}");
            clean = false;
        }
        report.records.push(record);
        write(&options.out, &report)?;
    }
    write(&options.out, &report)?;
    Ok(clean)
}

fn write(out: &Path, report: &Report) -> io::Result<()> {
    fs::create_dir_all(out)?;
    fs::write(
        out.join("report.json"),
        serde_json::to_string_pretty(&report.to_json()).map_err(io::Error::other)?,
    )?;
    fs::write(out.join("report.md"), report.to_markdown())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// With 55 of 100 sessions admitted, only those are there to be
    /// switched to (#1220): in their own order, whatever the order their
    /// clients connected in.
    #[test]
    fn only_admitted_sessions_are_probed() {
        let session = |daemon: i32| Session {
            id: String::new(),
            title: format!("s{daemon:03}"),
            daemon,
            attention: None,
        };
        let sessions: Vec<Session> = (1..=4).map(session).collect();
        let titles = |daemons: &[i32]| -> Vec<&str> {
            let probed = admitted(&sessions, daemons);
            probed
                .iter()
                .map(|session| session.title.as_str())
                .collect()
        };
        assert_eq!(titles(&[4, 1, 9]), ["s001", "s004"]);
        assert!(titles(&[]).is_empty());
    }
}
