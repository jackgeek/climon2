//! What the web monitor records and prints (spec #1300, Records): the one
//! place that every record of its log and every line on its terminal comes
//! from. A record has fixed fields and is dated in UTC; a line is plain
//! text in local time ([`crate::terminal`]). Neither holds a secret or
//! anything of a session but its ID, and text that a browser supplied goes
//! through [`crate::supplied`] first.
use crate::{
    clock::Now, log::Log, request, running::StillRunning, settings, start::Serving,
    terminal::Lines, visitors,
};
use std::io;

pub(crate) struct Records {
    log: Log,
    terminal: Lines,
    running: StillRunning,
}

impl Records {
    /// The records of a web monitor that started at `started`.
    pub(crate) fn since(started: Now, log: Log, terminal: Lines) -> Self {
        Self {
            log,
            terminal,
            running: StillRunning::since(started.monotonic),
        }
    }

    /// The web monitor serves as `serving` says, from `now` on. The record
    /// holds its effective settings and the release's own limits (D2, M37):
    /// a limit that is fixed in the code joins it here.
    pub(crate) fn started(&mut self, now: Now, serving: &Serving) -> io::Result<()> {
        let listening = serving.listening()?;
        tracing::info!(
            version = env!("CARGO_PKG_VERSION"),
            listen = %listening,
            settings = %settings::effective(serving.config())?,
            visitors_most = visitors::MOST,
            request_head_bytes_most = visitors::HEAD_MOST,
            request_headers_most = visitors::HEADERS_MOST,
            request_body_bytes_most = request::BODY_MOST,
            "web monitor started"
        );
        let line = format!("listening on {listening}. Press Ctrl+C to stop.");
        self.say(now, &line);
        self.tell_trouble(now);
        Ok(())
    }

    /// A turn of the web monitor's loop begins at `now`: records and tells
    /// what is due then.
    pub(crate) fn turn(&mut self, now: Now) {
        self.running.record(now.monotonic);
        self.tell_trouble(now);
    }

    /// The web monitor stopped at `now`, on `signal`.
    pub(crate) fn stopped(&mut self, now: Now, signal: u32) {
        let cause = cause(signal);
        tracing::info!(status = 128 + signal, cause, "web monitor stopped");
        self.tell_trouble(now);
        self.say(now, &format!("stopped: {cause}"));
    }

    /// Says on the terminal, once, that the log is full or cannot be
    /// written (D13).
    fn tell_trouble(&mut self, now: Now) {
        if let Some(trouble) = self.log.trouble() {
            self.say(now, &format!("{trouble}. The web monitor keeps serving."));
        }
    }

    fn say(&mut self, now: Now, line: &str) {
        self.terminal.say(now.wall, line);
    }
}

/// What stopped a web monitor that ended on `signal`.
fn cause(signal: u32) -> &'static str {
    match signal {
        1 => "its terminal closed",
        2 => "Ctrl+C",
        _ => "a termination signal",
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::{
        listen::tests::any_port,
        log::tests::{Held, logged},
        start,
        terminal::tests::Printed,
    };
    use serde_json::{Value, json};
    use std::{fs, time::Duration};

    const HOUR: u64 = 60 * 60;

    /// `seconds` past a start at 23:05:09 UTC on 2026-12-22.
    fn after(seconds: u64) -> Now {
        Now {
            monotonic: Duration::from_secs(seconds),
            wall: Duration::from_secs(1_797_980_709 + seconds),
        }
    }

    /// Records for a test of something else, which go nowhere.
    pub(crate) fn unread(started: Now) -> Records {
        printing(started, Printed::default().lines(|_| 0))
    }

    /// Records whose lines go to `terminal` and whose log goes nowhere.
    pub(crate) fn printing(started: Now, terminal: Lines) -> Records {
        let held = Held::with_room(usize::MAX);
        logged(&held, |log| Records::since(started, log, terminal))
    }

    /// What `work` recorded and printed, with room for `room` records, by a
    /// web monitor that started in a zone one hour ahead of UTC.
    fn recorded(room: usize, work: impl FnOnce(&mut Records)) -> (String, String) {
        let (held, printed) = (Held::with_room(room), Printed::default());
        logged(&held, |log| {
            work(&mut Records::since(after(0), log, printed.lines(|_| 3600)));
        });
        (held.text(), printed.text().replace('|', ""))
    }

    /// What follows `name=` in `record`, up to the next field.
    fn field<'a>(record: &'a str, name: &str) -> &'a str {
        let (_, value) = record.split_once(&format!(" {name}=")).expect(name);
        value.split(' ').next().unwrap()
    }

    /// D2, M37, D14: a start leaves one record, with the version, the
    /// addresses, the effective settings and the release's limits, and one
    /// line that names the addresses.
    #[test]
    fn a_start_is_one_record_with_its_settings_and_limits_and_one_line() {
        let home = tempfile::tempdir().unwrap();
        fs::write(home.path().join("config.toml"), "web.pairing_days = 7\n").unwrap();
        let serving = start::start(home.path(), &any_port, Duration::ZERO).unwrap();
        let listening = serving.listening().unwrap();
        let (log, printed) = recorded(usize::MAX, |records| {
            records.started(after(0), &serving).unwrap();
        });
        assert_eq!(log.lines().count(), 1, "{log}");
        assert!(log.contains(" INFO "), "{log}");
        assert!(log.contains("web monitor started"), "{log}");
        assert_eq!(
            field(&log, "version"),
            format!("{:?}", env!("CARGO_PKG_VERSION"))
        );
        assert!(log.contains(&format!(" listen={listening} settings=")));
        let settings: Value = serde_json::from_str(field(&log, "settings")).unwrap();
        assert_eq!(settings["web.pairing_days"], json!(7));
        assert_eq!(settings["web.port"], json!(7280));
        assert_eq!(field(&log, "visitors_most"), "64");
        assert_eq!(field(&log, "request_head_bytes_most"), "32768");
        assert_eq!(field(&log, "request_headers_most"), "64");
        assert_eq!(field(&log, "request_body_bytes_most").trim(), "16384");
        assert_eq!(
            printed,
            format!(
                "2026-12-23 00:05:09 c2 web: listening on {listening}. Press Ctrl+C to stop.\n"
            )
        );
    }

    /// D2, D14: a stop leaves one record and one line, which say what
    /// stopped it.
    #[test]
    fn a_stop_is_one_record_and_one_line_that_say_why() {
        for (signal, status, cause) in [
            (1, 129, "its terminal closed"),
            (2, 130, "Ctrl+C"),
            (15, 143, "a termination signal"),
        ] {
            let (log, printed) = recorded(usize::MAX, |records| {
                records.stopped(after(HOUR), signal);
            });
            assert_eq!(log.lines().count(), 1, "{log}");
            let said = format!("web monitor stopped status={status} cause=\"{cause}\"\n");
            assert!(log.contains(" INFO ") && log.ends_with(&said), "{log}");
            let line = format!("2026-12-23 01:05:09 c2 web: stopped: {cause}\n");
            assert_eq!(printed, line);
        }
    }

    /// D13: the terminal says once that the log cannot be written, at the
    /// turn that finds out, and the turns go on. A log that is written says
    /// nothing.
    #[test]
    fn an_unwritable_log_is_told_once_whatever_is_lost_after_it() {
        let run = |records: &mut Records| {
            for day in 0..=3 {
                records.turn(after(day * 24 * HOUR));
            }
            records.stopped(after(80 * HOUR), 2);
        };
        let (log, printed) = recorded(1, run);
        assert_eq!(log.lines().count(), 1, "{log}");
        assert!(log.ends_with("web monitor still running hours=24\n"));
        let lines: Vec<_> = printed.lines().collect();
        assert_eq!(lines.len(), 2, "{printed}");
        assert!(
            lines[0]
                .starts_with("2026-12-25 00:05:09 c2 web: the log cannot be written (no room for ")
                && lines[0].ends_with(
                    " bytes), so records may be missing. The web monitor keeps serving."
                ),
            "{printed}"
        );
        assert_eq!(lines[1], "2026-12-26 08:05:09 c2 web: stopped: Ctrl+C");

        let (log, printed) = recorded(usize::MAX, run);
        assert_eq!(log.lines().count(), 4, "{log}");
        assert_eq!(printed.lines().count(), 1, "{printed}");
    }

    /// D13: a stop whose own record is the first that is lost says so too.
    #[test]
    fn a_log_that_fails_at_the_stop_is_told_before_the_stop_line() {
        let (_, printed) = recorded(0, |records| records.stopped(after(0), 15));
        let lines: Vec<_> = printed.lines().collect();
        assert_eq!(lines.len(), 2, "{printed}");
        assert!(lines[0].contains("the log cannot be written"), "{printed}");
        assert!(
            lines[1].ends_with("stopped: a termination signal"),
            "{printed}"
        );
    }

    /// D13: a start whose own record is lost says so right after its line.
    #[test]
    fn a_log_that_fails_at_the_start_is_told_after_the_start_line() {
        let home = tempfile::tempdir().unwrap();
        let serving = start::start(home.path(), &any_port, Duration::ZERO).unwrap();
        let (_, printed) = recorded(0, |records| {
            records.started(after(0), &serving).unwrap();
        });
        let lines: Vec<_> = printed.lines().collect();
        assert_eq!(lines.len(), 2, "{printed}");
        assert!(lines[0].contains("listening on "), "{printed}");
        assert!(lines[1].contains("the log cannot be written"), "{printed}");
    }
}
