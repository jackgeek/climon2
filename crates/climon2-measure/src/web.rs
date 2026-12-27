//! What the web monitor's measurements show (WMEAS-01 to WMEAS-03,
//! docs/for-humans/behaviour/web-monitor/acceptance-commands.md): its memory
//! with 16 web views and the room it leaves for sessions, which are held to
//! a limit, and the typing delay and page load in a real browser, which are
//! recorded and have no pass mark. Everything here is pure.

use crate::{
    evaluate::{Distribution, Finding, Latencies, Probe},
    matrix::{Case, Scenario},
    report::{Mode, Record, Run, mib, millis, outcome_cell, percentiles},
};
use climon2_core::config::Limits;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{collections::BTreeMap, time::Duration};

/// The kinds of WebSocket message a [`Viewer`] takes (RFC 6455).
const TEXT: u8 = 0x1;
const BINARY: u8 = 0x2;

/// The web monitor's side of one run.
#[derive(Clone, Debug, PartialEq)]
pub struct Web {
    /// The machine's load average over a minute, before the window and
    /// after it: a delay measured on a busy machine is no result.
    pub load: [f64; 2],
    pub measured: Measured,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Measured {
    Views(Views),
    Page(Page),
}

/// WMEAS-01: web views of browser stand-ins, each on a session of its own.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Views {
    pub offered: u32,
    /// Those that were told to show their session and were still connected
    /// at the window's end.
    pub shown: u32,
    /// The bytes of terminal output they were all sent.
    pub received: u64,
    /// `monitor.limits.memory.total_bytes`.
    pub total_bytes: u64,
}

/// WMEAS-02 and WMEAS-03: a real browser's page.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq)]
pub struct Page {
    /// The browser and its version.
    pub browser: String,
    /// The terminal as the page drew it.
    pub columns: u16,
    pub rows: u16,
    pub sent: Vec<Sent>,
}

/// What one load of the page was sent, in bytes over the network.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq)]
pub struct Sent {
    /// The page's files, compressed, with their headers.
    pub files: u64,
    /// The payloads of its socket's messages.
    pub socket: u64,
}

/// The default `monitor.limits.memory.total_bytes`, which the web monitor
/// reads as the terminal monitor does.
pub fn total_bytes() -> u64 {
    Limits::default().memory().total_bytes
}

/// The sessions that three web views must leave room for, at the default
/// limits and 200x60. Decided by the owner on 2026-12-26 (#1430): 92 is
/// enough, though the terminal monitor has room for 97.
pub const ROOM: u32 = 92;

/// What a web monitor's `case` shows: memory above its limit, web views that
/// were lost, and room for fewer than [`ROOM`] sessions. The typing delay and the page load are never a finding.
///
/// The limit is `memory.total_bytes` alone. The monitor's own measurements
/// set no allowance for what a process holds outside its tracked memory, and
/// LIM-13 gives the relay none, so none is given here.
pub fn findings(case: &Case, runs: &[Run]) -> Vec<Finding> {
    let mut findings: Vec<Finding> = runs.iter().flat_map(memory_findings).collect();
    if case.scenario == Scenario::WebRoom {
        findings.extend(runs.iter().filter_map(room_finding));
    }
    findings
}

fn room_finding(run: &Run) -> Option<Finding> {
    let admitted = run.admitted.filter(|_| run.mode == Mode::Web)?;
    (admitted < ROOM).then_some(Finding::WebRoom {
        admitted,
        least: ROOM,
    })
}

fn memory_findings(run: &Run) -> Vec<Finding> {
    let Some(Measured::Views(views)) = run.web.as_ref().map(|web| &web.measured) else {
        return Vec::new();
    };
    let resident_max = run.clients.resident_max;
    let (shown, offered, total_bytes) = (views.shown, views.offered, views.total_bytes);
    let above = Finding::WebMemory {
        resident_max,
        total_bytes,
    };
    let lost = Finding::WebViewsLost { shown, offered };
    let mut findings = Vec::new();
    if resident_max > total_bytes {
        findings.push(above);
    }
    if shown < offered {
        findings.push(lost);
    }
    findings
}

/// The part of a page that a browser stand-in plays for a measurement: it
/// answers pings, and says of all it is sent that it drew it.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Viewer {
    /// The number of the latest `show`, and the bytes it was sent since.
    restoration: u64,
    drawn: u64,
    pub shows: u32,
    /// The bytes of terminal output it was ever sent.
    pub received: u64,
}

impl Viewer {
    /// Takes a message of `kind`, and gives the page's answer, if any.
    pub fn takes(&mut self, kind: u8, payload: &[u8]) -> Option<String> {
        match kind {
            BINARY => Some(self.draws(payload.len() as u64)),
            TEXT => self.told(&serde_json::from_slice(payload).ok()?),
            _ => None,
        }
    }

    fn draws(&mut self, bytes: u64) -> String {
        self.drawn += bytes;
        self.received += bytes;
        json!({ "type": "ack", "restoration": self.restoration, "bytes": self.drawn }).to_string()
    }

    fn told(&mut self, message: &Value) -> Option<String> {
        if message["type"] == "show" {
            self.shown(message["restoration"].as_u64()?);
        }
        (message["type"] == "ping").then(|| json!({ "type": "pong" }).to_string())
    }

    fn shown(&mut self, restoration: u64) {
        self.restoration = restoration;
        self.drawn = 0;
        self.shows += 1;
    }
}

/// The pairing code on the screen of `c2 web pair`.
pub fn pairing_code(screen: &str) -> Option<String> {
    let (_, rest) = screen.split_once("Pairing code: ")?;
    let code = rest.lines().next()?.trim();
    (code.len() == 9).then(|| code.to_owned())
}

/// A line that the browser's driver (`harness/web/page.js`) says.
#[derive(Clone, Debug, PartialEq)]
pub enum Said {
    /// A page waits for a pairing code.
    Code,
    Done(Done),
}

/// What the driver measured.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Done {
    pub page: Page,
    pub latencies: Vec<(Probe, Latencies)>,
}

/// A line of the driver as it is written.
#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Line {
    /// "code", the only thing it says besides the result.
    Says(Saying),
    Done(Written),
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Saying {
    Code,
}

#[derive(Deserialize)]
struct Written {
    #[serde(flatten)]
    page: Page,
    /// Each probe's tries in milliseconds, null for one that never completed.
    probes: BTreeMap<String, Vec<Option<f64>>>,
}

/// Reads a line of the driver.
pub fn said(line: &str) -> Result<Said, String> {
    let read = match serde_json::from_str(line).ok() {
        Some(Line::Says(Saying::Code)) => Some(Said::Code),
        Some(Line::Done(written)) => done(written).map(Said::Done),
        None => None,
    };
    read.ok_or_else(|| format!("the browser's driver said {line:?}"))
}

fn done(written: Written) -> Option<Done> {
    let probes = [Probe::WebTyping, Probe::WebTypingBeside, Probe::PageLoad];
    let latencies = probes.into_iter().filter_map(|probe| {
        let tries = written.probes.get(&probe.to_string())?;
        Some(tried(tries).map(|tried| (probe, tried)))
    });
    Some(Done {
        latencies: latencies.collect::<Option<_>>()?,
        page: written.page,
    })
}

fn tried(tries: &[Option<f64>]) -> Option<Latencies> {
    let completed = tries.iter().flatten();
    let samples = completed.map(|ms| Duration::try_from_secs_f64(ms / 1000.0).ok());
    let samples: Vec<Duration> = samples.collect::<Option<_>>()?;
    Some(Latencies {
        timeouts: tries.len() - samples.len(),
        samples,
    })
}

impl Web {
    pub fn to_json(&self) -> Value {
        let mut value = match &self.measured {
            Measured::Views(views) => json!({
                "views_offered": views.offered,
                "views_shown": views.shown,
                "received_bytes": views.received,
                "memory_total_bytes": views.total_bytes,
            }),
            Measured::Page(page) => json!({
                "browser": page.browser,
                "columns": page.columns,
                "rows": page.rows,
                "sent": page.sent.iter().map(|sent| json!({
                    "files_bytes": sent.files,
                    "socket_bytes": sent.socket,
                })).collect::<Vec<_>>(),
                "pass_mark": "none",
            }),
        };
        value["load_average"] = json!(self.load);
        value
    }

    fn load(&self) -> String {
        format!("{:.1}/{:.1}", self.load[0], self.load[1])
    }
}

/// The web monitor's runs of `records`, if any ran: its memory, which has a
/// limit, and its delays, which have none.
pub fn markdown(records: &[Record]) -> String {
    let rows = |of: fn(&Record) -> Vec<String>| records.iter().flat_map(of).collect::<String>();
    let (memory, delays) = (rows(memory_rows), rows(delay_rows));
    let mut text = String::new();
    if !memory.is_empty() {
        text.push_str(
            "\n## Web monitor memory (WMEAS-01: within monitor.limits.memory.total_bytes)\n\n\
             | Case | Web views shown | RSS mean/max MiB | Memory total MiB | Heap and stacks MiB | \
             Sessions admitted: web/terminal monitor | Sent MiB | Load average before/after | \
             Outcome |\n|---|---|---|---|---|---|---|---|---|\n",
        );
        text.push_str(&memory);
    }
    if !delays.is_empty() {
        text.push_str(
            "\n## Web view delays (WMEAS-02 and WMEAS-03: recorded, no pass mark)\n\n\
             | Case | Browser | Terminal | Measured | Samples | Never completed | p50/p99 ms | \
             Max ms | Files sent KiB | Socket sent KiB | Load average before/after |\n\
             |---|---|---|---|---|---|---|---|---|---|---|\n",
        );
        text.push_str(&delays);
    }
    text
}

fn memory_rows(record: &Record) -> Vec<String> {
    let admitted = |mode: Mode| {
        let run = record.runs.iter().find(|run| run.mode == mode);
        let admitted = run.and_then(|run| run.admitted);
        admitted.map_or_else(|| "-".to_owned(), |admitted| admitted.to_string())
    };
    let row = |run: &Run| {
        let web = run.web.as_ref()?;
        let Measured::Views(views) = &web.measured else {
            return None;
        };
        let anonymous = run.components.map(|components| mib(components.anonymous));
        Some(format!(
            "| `{}` | {}/{} | {}/{} | {} | {} | {}/{} | {} | {} | {} |\n",
            record.case,
            views.shown,
            views.offered,
            mib(run.clients.resident_mean),
            mib(run.clients.resident_max),
            mib(views.total_bytes),
            anonymous.unwrap_or_else(|| "-".to_owned()),
            admitted(Mode::Web),
            admitted(Mode::Monitor),
            mib(views.received),
            web.load(),
            outcome_cell(&record.outcome)
        ))
    };
    record.runs.iter().filter_map(row).collect()
}

fn delay_rows(record: &Record) -> Vec<String> {
    let runs = record.runs.iter();
    runs.flat_map(|run| {
        let probes = run.latencies.iter();
        probes.filter_map(|(&probe, latencies)| delay_row(record, run, probe, latencies))
    })
    .collect()
}

fn delay_row(record: &Record, run: &Run, probe: Probe, latencies: &Latencies) -> Option<String> {
    let web = run.web.as_ref()?;
    let Measured::Page(page) = &web.measured else {
        return None;
    };
    let max = Distribution::of(&latencies.samples).map(|d| format!("{:.1}", millis(d.max)));
    Some(format!(
        "| `{}` | {} | {}x{} | {probe} | {} | {} | {} | {} | {} | {} | {} |\n",
        record.case,
        page.browser,
        page.columns,
        page.rows,
        latencies.samples.len(),
        latencies.timeouts,
        percentiles(run, probe),
        max.unwrap_or_else(|| "-".to_owned()),
        range(page.sent.iter().map(|sent| sent.files)),
        range(page.sent.iter().map(|sent| sent.socket)),
        web.load(),
    ))
}

/// The least and the most of `bytes`, in KiB.
fn range(bytes: impl Iterator<Item = u64> + Clone) -> String {
    let kib = |bytes: u64| format!("{:.1}", bytes as f64 / 1024.0);
    match (bytes.clone().min(), bytes.max()) {
        (Some(least), Some(most)) => format!("{}-{}", kib(least), kib(most)),
        _ => "-".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        matrix::{GEOMETRIES, selected},
        report::{Outcome, Report, outcome},
        sample::{Components, Usage},
    };

    fn run(mode: Mode, admitted: u32, web: Option<Measured>) -> Run {
        Run {
            admitted: Some(admitted),
            web: web.map(|measured| Web {
                load: [1.25, 2.0],
                measured,
            }),
            ..Run::of(mode, 100)
        }
    }

    fn views(shown: u32, resident_max: u64) -> Run {
        let views = Views {
            offered: 16,
            shown,
            received: 3 << 20,
            total_bytes: 1000,
        };
        Run {
            clients: Usage {
                resident_max,
                ..Usage::default()
            },
            ..run(Mode::Web, 16, Some(Measured::Views(views)))
        }
    }

    fn page() -> Page {
        let sent = |files, socket| Sent { files, socket };
        Page {
            browser: "chromium 160".to_owned(),
            columns: 200,
            rows: 60,
            sent: vec![sent(2048, 1024), sent(1024, 4096)],
        }
    }

    fn record(only: &str, runs: Vec<Run>) -> Record {
        let case = selected(&GEOMETRIES, Some(only), true)[0];
        let outcome = outcome(&case, &runs);
        Record {
            case,
            runs,
            outcome,
        }
    }

    /// WMEAS-01: memory up to `memory.total_bytes` is within it, and a byte
    /// more is not. A web view that was lost is a finding too: the memory is
    /// then not that of 16.
    #[test]
    fn the_web_monitor_is_held_to_its_memory_total_with_every_web_view_shown() {
        let outcome = |run| record("web-views", vec![run]).outcome;
        assert_eq!(outcome(views(16, 1000)), Outcome::Met);
        let above = Finding::WebMemory {
            resident_max: 1001,
            total_bytes: 1000,
        };
        let lost = Finding::WebViewsLost {
            shown: 15,
            offered: 16,
        };
        assert_eq!(
            above.to_string(),
            "the web monitor's resident memory reached 1001 bytes, above \
             monitor.limits.memory.total_bytes of 1000"
        );
        assert_eq!(
            lost.to_string(),
            "only 15 of 16 web views showed their session to the window's end"
        );
        assert_eq!(outcome(views(15, 1001)), Outcome::Failed(vec![above, lost]));
        assert_eq!(total_bytes(), 603_979_776);
    }

    /// WMEAS-01: beside its web views the web monitor admits 92 sessions,
    /// the owner's number, and one fewer is a finding. What the terminal
    /// monitor admits is not held to it, nor are the 16 sessions of the
    /// other case.
    #[test]
    fn web_views_leave_room_for_92_sessions() {
        let outcome = |only, web, monitor| {
            let runs = vec![run(Mode::Monitor, monitor, None), run(Mode::Web, web, None)];
            record(only, runs).outcome
        };
        assert_eq!(outcome("web-room", 92, 97), Outcome::Met);
        assert_eq!(outcome("web-room", 97, 91), Outcome::Met);
        let short = Finding::WebRoom {
            admitted: 91,
            least: 92,
        };
        assert_eq!(
            short.to_string(),
            "beside its web views the web monitor admitted 91 sessions, fewer than 92"
        );
        assert_eq!(outcome("web-room", 91, 97), Outcome::Failed(vec![short]));
        assert_eq!(outcome("web-views", 16, 97), Outcome::Met);
    }

    /// WMEAS-02 and WMEAS-03 have no pass mark: no delay is a finding,
    /// however long, nor is a try that never completed.
    #[test]
    fn a_delay_in_the_browser_is_recorded_and_never_a_finding() {
        let slow = Latencies {
            samples: vec![Duration::from_secs(4)],
            timeouts: 3,
        };
        let mut typed = run(Mode::Web, 1, Some(Measured::Page(page())));
        typed.latencies = [(Probe::WebTyping, slow)].into();
        assert_eq!(record("web-typing", vec![typed]).outcome, Outcome::Met);
    }

    /// The stand-in acknowledges the bytes drawn since the latest `show`,
    /// answers a ping, and says nothing to anything else.
    #[test]
    fn a_viewer_acknowledges_what_it_is_sent() {
        let mut viewer = Viewer::default();
        let mut takes = |kind, payload: &[u8]| {
            let answer = viewer.takes(kind, payload)?;
            Some(serde_json::from_str::<Value>(&answer).unwrap())
        };
        let ack = |restoration: u64, bytes: u64| {
            Some(json!({ "type": "ack", "restoration": restoration, "bytes": bytes }))
        };
        assert_eq!(takes(TEXT, br#"{"type":"show","restoration":7}"#), None);
        assert_eq!(takes(BINARY, b"abc"), ack(7, 3));
        assert_eq!(takes(BINARY, b"de"), ack(7, 5));
        assert_eq!(takes(TEXT, br#"{"type":"show","restoration":8}"#), None);
        assert_eq!(takes(BINARY, b"f"), ack(8, 1));
        let pong = Some(json!({ "type": "pong" }));
        assert_eq!(takes(TEXT, br#"{"type":"ping"}"#), pong);
        assert_eq!(takes(TEXT, br#"{"type":"sessions"}"#), None);
        assert_eq!(takes(TEXT, b"no JSON"), None);
        assert_eq!(takes(9, b"abc"), None);
        assert_eq!((viewer.shows, viewer.received), (2, 6));
    }

    #[test]
    fn the_pairing_code_is_read_once_it_is_whole() {
        let code = |screen| pairing_code(screen);
        let screen = "c2 web pair\n  Pairing code: ABCD 2345  \n  Waiting";
        assert_eq!(code(screen), Some("ABCD 2345".to_owned()));
        assert_eq!(code("Pairing code: ABCD 23"), None);
        assert_eq!(code("Pairing"), None);
    }

    /// A driver's result holds each probe it took; null is a try that never
    /// completed. Anything else it says is an error that quotes it.
    #[test]
    fn the_drivers_lines_are_read() {
        assert_eq!(said(r#"{"says":"code"}"#), Ok(Said::Code));
        let line = r#"{"done":{"browser":"chromium 160","columns":200,"rows":60,
            "probes":{"web-typing":[12.5,null,20],"page-load":[]},
            "sent":[{"files":2048,"socket":1024},{"files":1024,"socket":4096}]}}"#;
        let typing = Latencies {
            samples: vec![Duration::from_micros(12_500), Duration::from_millis(20)],
            timeouts: 1,
        };
        let done = Done {
            page: page(),
            latencies: vec![
                (Probe::WebTyping, typing),
                (Probe::PageLoad, Latencies::default()),
            ],
        };
        assert_eq!(said(line), Ok(Said::Done(done)));
        for wrong in [
            "oops",
            "{}",
            &line.replace("60,", "70000,"),
            &line.replace("20]", "-1]"),
            &line.replace("\"files\":1024", "\"files\":null"),
        ] {
            let error = said(wrong).unwrap_err();
            assert_eq!(error, format!("the browser's driver said {wrong:?}"));
        }
    }

    /// The report has a row for each web monitor's memory, beside its
    /// limit, and one for each delay, which says that it has no pass mark.
    /// Both have the load they were measured under.
    #[test]
    fn the_report_shows_memory_beside_its_limit_and_delays_without_one() {
        let mut held = views(16, 512 << 20);
        held.clients.resident_mean = 256 << 20;
        held.components = Some(Components {
            anonymous: 128 << 20,
            ..Components::default()
        });
        let mut loaded = run(Mode::Web, 1, Some(Measured::Page(page())));
        let latencies = Latencies {
            samples: vec![Duration::from_millis(10), Duration::from_millis(30)],
            timeouts: 1,
        };
        loaded.latencies = [(Probe::PageLoad, latencies)].into();
        let monitor = run(Mode::Monitor, 97, None);
        let report = Report {
            records: vec![
                record("web-views", vec![monitor, held]),
                record("web-load", vec![loaded]),
            ],
            ..Report::default()
        };
        let markdown = report.to_markdown();
        for expected in [
            "## Web monitor memory (WMEAS-01: within monitor.limits.memory.total_bytes)",
            "| `WMEAS-01/200x60/16/web-views` | 16/16 | 256.0/512.0 | 0.0 | 128.0 | 16/97 | 3.0 | \
             1.2/2.0 | **failed** |\n",
            "## Web view delays (WMEAS-02 and WMEAS-03: recorded, no pass mark)",
            "| `WMEAS-03/200x60/1/web-load` | chromium 160 | 200x60 | page-load | 2 | 1 | \
             10.0/30.0 | 30.0 | 1.0-2.0 | 1.0-4.0 | 1.2/2.0 |\n",
        ] {
            assert!(markdown.contains(expected), "{expected}\n{markdown}");
        }
        let json = report.to_json();
        assert_eq!(
            json["cases"][0]["runs"][1]["web"],
            json!({
                "views_offered": 16, "views_shown": 16, "received_bytes": 3 << 20,
                "memory_total_bytes": 1000, "load_average": [1.25, 2.0],
            })
        );
        assert_eq!(
            json["cases"][1]["runs"][0]["web"],
            json!({
                "browser": "chromium 160", "columns": 200, "rows": 60, "pass_mark": "none",
                "sent": [
                    { "files_bytes": 2048, "socket_bytes": 1024 },
                    { "files_bytes": 1024, "socket_bytes": 4096 },
                ],
                "load_average": [1.25, 2.0],
            })
        );
        assert_eq!(json["cases"][0]["runs"][0]["web"], Value::Null);
    }

    /// A report without a web monitor's run has neither table.
    #[test]
    fn a_report_without_a_web_monitor_does_not_mention_one() {
        let records = [record("web-room", vec![run(Mode::Monitor, 97, None)])];
        assert_eq!(markdown(&records), "");
        let mut empty = run(Mode::Web, 1, Some(Measured::Page(Page::default())));
        empty.latencies = [(Probe::PageLoad, Latencies::default())].into();
        let row = markdown(&[record("web-load", vec![empty])]);
        assert!(
            row.contains("| page-load | 0 | 0 | - | - | - | - | 1.2/2.0 |"),
            "{row}"
        );
        assert!(!row.contains("Web monitor memory"));
    }
}
