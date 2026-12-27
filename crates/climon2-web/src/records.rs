//! What the web monitor records and prints (spec #1300, Records): the one
//! place that every record of its log and every line on its terminal comes
//! from. A record has fixed fields and is dated in UTC; a line is plain
//! text in local time ([`crate::terminal`]). Neither holds a secret or
//! anything of a session but its ID, and text that a browser supplied goes
//! through [`crate::supplied`] first.
use crate::{
    access::{Became, By, Change, Kept, Named},
    browsers::Paired,
    clock::Now,
    control, heartbeat, limits,
    log::Log,
    pairing::{self, Ending, Event, Happened, Starter},
    policy::{self, Case, Violations},
    refused::{self, Counts, Minutes, Reason},
    request,
    running::StillRunning,
    settings,
    start::Serving,
    supplied::Supplied,
    terminal::Lines,
    transport::{Reach, Reader, Reported},
    upgrade::Waits,
    views::{self, Arrived, Why},
    visitors,
};
use climon2_core::VersionName;
use std::io;

mod ended;
mod linked;
mod noted;
mod session;

pub(crate) use noted::{address_withdrawn, protocol_violation};

/// What to do when the monitor's memory has no room for a web view.
const RAISE: &str = "Raise monitor.limits.memory.total_bytes.";

/// A transport reported `one`: what it is served as for this run, or
/// that it is no address. The record holds nothing the transport wrote
/// but the address the web monitor read, and the provider's name as it
/// is shown.
fn reported(one: &Reported) {
    let transport = one.transport.as_str();
    let Some(address) = &one.address else {
        tracing::warn!(transport, "transport reported what is no address");
        return;
    };
    let (reads, reach) = (read_by(one.reads.as_ref()), reached_by(one.reach));
    tracing::info!(transport, %address, reads, reach, "transport reported an address");
}

/// Who reads an address, as a record says it.
fn read_by(reads: Option<&Reader>) -> &str {
    match reads {
        Some(Reader::Devices) => "your devices only",
        Some(Reader::Provider(provider)) => provider.as_str(),
        None => NOT_KNOWN,
    }
}

/// Who reaches an address, as a record says it.
fn reached_by(reach: Option<Reach>) -> &'static str {
    match reach {
        Some(Reach::Gated) => "gated",
        Some(Reach::Open) => "open",
        None => NOT_KNOWN,
    }
}

/// A fact that a transport did not report, or reported in words the web
/// monitor does not know.
const NOT_KNOWN: &str = "not known";

pub(crate) struct Records {
    log: Log,
    terminal: Lines,
    running: StillRunning,
    /// When the next summary of the visitors is due.
    minutes: Minutes,
    /// When the next count of policy violations is due.
    counting: Minutes,
}

impl Records {
    /// The records of a web monitor that started at `started`.
    pub(crate) fn since(started: Now, log: Log, terminal: Lines) -> Self {
        Self {
            log,
            terminal,
            running: StillRunning::since(started.monotonic),
            minutes: Minutes::since(started.monotonic),
            counting: Minutes::since(started.monotonic),
        }
    }

    /// The web monitor serves as `serving` says, from `now` on. The record
    /// holds its effective settings and the release's own limits (D2, M37):
    /// a limit that is fixed in the code joins them in [`limits::fixed`].
    pub(crate) fn started(&mut self, now: Now, serving: &Serving) -> io::Result<()> {
        let listening = serving.listening()?;
        tracing::info!(
            version = env!("CARGO_PKG_VERSION"),
            listen = %listening,
            settings = %settings::effective(serving.config())?,
            visitors_most = visitors::MOST,
            visitor_ms_most = visitors::WITHIN.as_millis(),
            visitors_summary_ms = refused::EVERY.as_millis(),
            request_head_bytes_most = visitors::HEAD_MOST,
            request_headers_most = visitors::HEADERS_MOST,
            request_body_bytes_most = request::BODY_MOST,
            pairing_code_ms_most = pairing::CODE_LASTS.as_millis(),
            pairing_wrong_codes_most = pairing::WRONG_MOST,
            pairing_approval_ms_most = pairing::APPROVAL_WITHIN.as_millis(),
            commands_most = control::MOST,
            command_message_bytes_most = control::LINE_MOST,
            policy_cases_most = policy::CASES_MOST,
            policy_records_minute_most = policy::LISTED_MOST,
            web_views_most = views::MOST,
            web_view_bytes = serving.config().web().limits.web_view_bytes(),
            hello_ms_most = views::HELLO_WITHIN.as_millis(),
            ping_ms = heartbeat::EVERY.as_millis(),
            silence_ms_most = heartbeat::SILENCE.as_millis(),
            limits = %limits::fixed(),
            "web monitor started"
        );
        serving.reported().iter().for_each(reported);
        let mut lines = vec![format!("listening on {listening}. Press Ctrl+C to stop.")];
        lines.extend(serving.described());
        self.terminal.say_all(now.wall, &lines);
        if let Some(problem) = serving.preferences().problem() {
            self.preferences_problem(now, problem);
        }
        if let Some(problem) = serving.keys().problem() {
            // It may quote the file, which no record does.
            tracing::warn!("saved key bindings not used as they are");
            self.say(now, problem);
        }
        self.tell_trouble(now);
        Ok(())
    }

    /// The web view preferences file has `problem`, its first, which names
    /// a field or a kind of mistake and nothing the file holds (F18).
    fn preferences_problem(&mut self, now: Now, problem: &str) {
        tracing::warn!(problem, "web view preferences not used as they are");
        let line = format!("web view preferences: {problem}; using defaults");
        self.say(now, &line);
    }

    /// A turn of the web monitor's loop begins at `now`: records and tells
    /// what is due then.
    pub(crate) fn turn(&mut self, now: Now) {
        self.running.record(now.monotonic);
        self.tell_trouble(now);
    }

    /// A turn of the web monitor's loop ends at `now`, with `refused`
    /// holding what its visitors were refused since the last summary (D5,
    /// D14, M39). At each whole minute of the run, the numbers there are
    /// leave as one record and one line, by reason, and none are left. A
    /// minute with nothing refused leaves nothing. So there is at most one
    /// summary a minute, whatever the visitors do.
    pub(crate) fn visitors(&mut self, now: Now, refused: &mut Counts) {
        if !self.minutes.due(now.monotonic) {
            return;
        }
        let Some(counts) = refused.take() else {
            return;
        };
        tracing::info!(
            total = counts.total(),
            address = counts.of(Reason::Address),
            path = counts.of(Reason::Path),
            origin = counts.of(Reason::Origin),
            headers = counts.of(Reason::Headers),
            body = counts.of(Reason::Body),
            build = counts.of(Reason::Build),
            request = counts.of(Reason::Request),
            not_http = counts.of(Reason::NotHttp),
            not_paired = counts.of(Reason::NotPaired),
            no_pairing = counts.of(Reason::NoPairing),
            displaced = counts.of(Reason::Displaced),
            deadline = counts.of(Reason::Deadline),
            "visitors refused"
        );
        let line = format!("visitors refused: {} ({})", counts.total(), counts.said());
        self.say(now, &line);
        self.tell_trouble(now);
    }

    /// A turn of the web monitor's loop ends at `now`, with `violations`
    /// holding what the web views reported of their content security
    /// policy since the last whole minute of the run (D10). At each whole
    /// minute the reports that had no record of their own leave as one
    /// record, a number, and the next minute has room for its records. A
    /// minute without such a report leaves nothing. The terminal is told
    /// nothing of any of it.
    pub(crate) fn violations(&mut self, now: Now, violations: &mut Violations) {
        if !self.counting.due(now.monotonic) {
            return;
        }
        if let Some(count) = violations.take() {
            tracing::info!(count, "policy violations counted");
            self.tell_trouble(now);
        }
    }

    /// What there is to say of notifications at `now` (resolution #1130,
    /// items 13 and 16): each of `lines` is printed. Their records are
    /// made where they arise ([`crate::push`]).
    pub(crate) fn notifications(&mut self, now: Now, lines: &[String]) {
        for line in lines {
            self.say(now, line);
        }
    }

    /// The web monitor stopped at `now`, on `signal`: the record says what
    /// stopped it, and the line, the run's last, where the log is.
    pub(crate) fn stopped(&mut self, now: Now, signal: u32) {
        let cause = cause(signal);
        tracing::info!(status = 128 + signal, cause, "web monitor stopped");
        self.tell_trouble(now);
        self.say(now, &format!("stopped; {}", self.log.named()));
    }

    /// The web monitor restarts in place at `now`, into the version `into`
    /// that was installed (#1415; resolution #238, item 9). The web
    /// monitor that takes its place records and says its own start.
    pub(crate) fn restarting(&mut self, now: Now, into: &VersionName) {
        tracing::info!(%into, "web monitor restarting for an upgrade");
        self.tell_trouble(now);
        self.say(
            now,
            &format!("restarting into climon2 {into} for an upgrade"),
        );
    }

    /// The web monitor cannot restart yet at `now`, as `waits` says
    /// (#1416; resolution #1142, item 27).
    pub(crate) fn restart_waits(&mut self, now: Now, waits: &Waits) {
        let Waits { into, why } = waits;
        tracing::warn!(%into, %why, "web monitor not restarting yet");
        self.tell_trouble(now);
        let line = format!(
            "not restarting into climon2 {into} yet: {why}. The web monitor keeps serving \
             as it is, and restarts once that is corrected."
        );
        self.say(now, &line);
    }

    /// Something happened to a pairing at `now` (D2, D6, D14; P9). A
    /// pairing that is started, each wrong code and each ending is one
    /// record; a start and an ending are one line each. No record and no
    /// line holds a pairing code, a check number or a key (D9).
    pub(crate) fn pairing(&mut self, now: Now, event: &Event) {
        match &event.happened {
            Happened::Started { address, by } => self.pairing_started(now, event, address, by),
            Happened::WrongCode(address) => tracing::info!(%address, "wrong pairing code"),
            // It is told to the place that approves, and admits nobody.
            Happened::Entered(_) => {}
            Happened::Ended(ending) => self.pairing_ended(now, ending),
        }
        self.tell_trouble(now);
    }

    /// A pairing was started for `address`: on the serving machine, or
    /// in a web view of the paired browser `by`, which is named with its
    /// browser ID.
    fn pairing_started(&mut self, now: Now, event: &Event, address: &str, by: &Option<Supplied>) {
        let line = match (&event.starter, by) {
            (Starter::Browser { key, .. }, Some(name)) => {
                let id = key.browser_id();
                tracing::info!(%address, by = %name, %id, "pairing started");
                format!("pairing started in {name} ({id}) for {address}")
            }
            _ => {
                tracing::info!(%address, by = SERVING_MACHINE, "pairing started");
                format!("pairing started on {SERVING_MACHINE} for {address}")
            }
        };
        self.say(now, &line);
    }

    /// A pairing ended with nobody paired, and why. A completed one is a
    /// change to who can get in, which [`Self::changed`] records.
    fn pairing_ended(&mut self, now: Now, ending: &Ending) {
        match ending {
            Ending::Paired(_) => {}
            Ending::Unpaired(why) => {
                tracing::info!(result = why.word(), "pairing ended");
                self.say(now, &format!("pairing ended: {}", why.said()));
            }
            Ending::Failed(error) => {
                tracing::error!(%error, "pairing failed: the browser could not be saved");
                let line = "pairing failed: the browser could not be saved. The log says why.";
                self.say(now, line);
            }
        }
    }

    /// Who can get in changed at `now`, as `change` says (P9; D2, D14,
    /// D18): one record and one line, which name the browser by its name
    /// and its browser ID, a passkey by its name and its passkey ID, the
    /// address, how a browser was paired, and where a revocation or a
    /// removal was made. The line is [`Change::said`], as a web view's
    /// announcement is.
    pub(crate) fn changed(&mut self, now: Now, change: &Change) {
        match change {
            Change::Pairing {
                browser,
                address,
                became,
            } => pairing_changed(browser, address, became),
            Change::Passkey { passkey, became } => passkey_changed(passkey, became),
            Change::RevokedAll { browsers, passkeys } => {
                tracing::info!(browsers, passkeys, by = SERVING_MACHINE, "all revoked");
            }
        }
        self.say(now, &change.said());
        self.tell_trouble(now);
    }

    /// A web view signed in as `arrived` says (D2, D14, D17): one record
    /// for each, with its paired browser's name and browser ID, the
    /// address it came through and how many web views that browser has
    /// now, and one line on the terminal for the first web view of a
    /// browser.
    pub(crate) fn connected(&mut self, now: Now, arrived: &Arrived) {
        let Arrived { browser, views } = arrived;
        let id = browser.id();
        let (name, address) = (&browser.browser.name, &browser.browser.address);
        tracing::info!(browser = %name, %id, %address, views, "web view connected");
        if *views == 1 {
            self.say(now, &format!("{name} ({id}) connected at {address}"));
        }
    }

    /// A web view of `paired` was closed at `now` for the reason `why`: to
    /// make way for one that its user opened, or because there was no memory
    /// for it (M38). It is one record and one line, which name the browser
    /// and its browser ID. For want of memory the line names the setting to
    /// raise as well, which the web view is not told.
    pub(crate) fn displaced(&mut self, now: Now, paired: &Paired, why: Why) {
        let (id, name) = (paired.id(), &paired.browser.name);
        let (record, came) = match why {
            Why::Most => (
                "web view displaced",
                format!("closed: more than {} were open", views::MOST),
            ),
            Why::Memory => (
                "web view displaced: no memory for another",
                format!("closed: no memory for another. {RAISE}"),
            ),
            Why::NoRoom => (
                "web view refused: no memory for it",
                format!("refused: no memory for it. {RAISE}"),
            ),
        };
        tracing::info!(browser = %name, %id, "{record}");
        self.say(now, &format!("web view of {name} ({id}) {came}"));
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

/// A change to who can get in was recorded and printed, and could not be
/// left for the web views: too many announcements wait for them.
pub(crate) fn not_announced() {
    tracing::warn!("a change to who can get in was not announced in the web views");
}

/// The choice of a web view for the preference `field` could not be saved
/// (F19). The web view says so to its user, and the terminal does not. The
/// record does not hold the choice.
pub(crate) fn preference_not_saved(field: &str, error: &io::Error) {
    tracing::warn!(field, %error, "web view preference not saved");
}

/// A change of the key bindings could not be saved (F20). The web view that
/// made it says so to its user, and the terminal does not. The record names
/// no command and no key.
pub(crate) fn key_bindings_not_saved(error: &io::Error) {
    tracing::warn!(%error, "key bindings not saved");
}

/// Pairings that ended could not be taken from the file of paired
/// browsers (P13). They sign in no more all the same, and each second
/// tries again; this is recorded when it begins.
pub(crate) fn ended_not_removed(error: &io::Error) {
    tracing::warn!(%error, "ended pairings not removed");
}

/// The last use of paired browsers could not be saved (D16). The file
/// keeps the last use it had, and the next save that is due tries again.
pub(crate) fn last_use_not_saved(error: &io::Error) {
    tracing::warn!(%error, "last use of paired browsers not saved");
}

/// The session that a paired browser showed last could not be saved
/// (#1370). The file keeps the one it had.
pub(crate) fn last_shown_not_saved(error: &io::Error) {
    tracing::warn!(%error, "session shown last not saved");
}

/// A pairing for `address` was not started or not completed, because as
/// many browsers are paired as may be (P13, M13). Its place is told so.
pub(crate) fn pairing_full(address: &str) {
    tracing::info!(%address, "pairing refused: 32 browsers are paired");
}

/// A web view of `paired` was not let in: its page connected by itself, and
/// as many were open as may be. Its page says so, and the terminal does not.
pub(crate) fn web_view_refused(paired: &Paired) {
    let (id, name) = (paired.id(), &paired.browser.name);
    tracing::info!(browser = %name, %id, "web view refused: too many are open");
}

/// No challenge could be given for a pairing with a passkey: the system
/// gave no random bytes.
pub(crate) fn no_challenge(error: &io::Error) {
    tracing::error!(%error, "no passkey challenge was given");
}

/// A visitor was refused for `reason` (D5, D7, D8). It is one record at the
/// most detailed level, which holds the reason and nothing the visitor
/// sent: no address and no description of a browser. A failed credential
/// check has no record of its own at any level.
pub(crate) fn visitor_refused(reason: Reason) {
    if reason.listed() {
        tracing::debug!(reason = reason.word(), "visitor refused");
    }
}

/// A web view of the paired browser with the browser ID `browser`
/// reported `case`, a case of a policy violation that is new to its
/// connection (D10). The record holds the browser ID and what
/// [`crate::policy`] kept of the report: a rule's name and an origin,
/// cleaned and cut, and nothing else that the page wrote.
pub(crate) fn policy_violation(browser: &str, case: &Case) {
    let Case { directive, blocked } = case;
    tracing::info!(browser, %directive, %blocked, "policy violation reported");
}

/// Where a pairing is started with `c2 web pair`.
const SERVING_MACHINE: &str = "this machine";
/// The record of what `became` of the pairing of `browser` at `address`.
fn pairing_changed(browser: &Named, address: &str, became: &Became) {
    let (name, id) = (&browser.name, &browser.id);
    match became {
        Became::Paired(method) => {
            let method = method.to_string();
            tracing::info!(browser = %name, %id, %address, method, "browser paired");
        }
        Became::Revoked(by) => {
            let (by, by_id) = made_by(by);
            tracing::info!(browser = %name, %id, %address, %by, by_id, "browser revoked");
        }
        Became::Expired => tracing::info!(browser = %name, %id, %address, "pairing expired"),
    }
}

/// The record of what `became` of `passkey`.
fn passkey_changed(passkey: &Named, became: &Kept) {
    let (name, id) = (&passkey.name, &passkey.id);
    match became {
        Kept::Added { address, by } => {
            let (by, browser) = (&by.name, &by.id);
            tracing::info!(passkey = %name, id, %by, browser, address, "passkey added");
        }
        Kept::Removed(by) => {
            let (by, browser) = made_by(by);
            tracing::info!(passkey = %name, id, %by, browser, "passkey removed");
        }
    }
}

/// Who made a change, as a record names it: a paired browser by its name
/// and its browser ID, and the serving machine with no ID.
fn made_by(by: &By) -> (String, Option<&str>) {
    match by {
        By::Browser(browser) => (browser.name.to_string(), Some(&browser.id)),
        By::ServingMachine => (format!("{SERVING_MACHINE:?}"), None),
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
        access::Access,
        log::tests::{FILE, Held, logged, logged_at},
        request::Addresses,
        start,
        terminal::tests::Printed,
        transport::{Reach, Reads, tests::report},
    };
    use serde_json::{Value, json};
    use std::{fs, time::Duration};

    const HOUR: u64 = 60 * 60;

    /// `seconds` past a start at 23:05:09 UTC on 2026-12-22.
    pub(super) fn after(seconds: u64) -> Now {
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
    pub(super) fn recorded(room: usize, work: impl FnOnce(&mut Records)) -> (String, String) {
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

    /// WLOG-03 (D5, D14, M39): what the visitors were refused leaves as
    /// one record and one line at each whole minute of the run, by reason,
    /// and not a millisecond before. Nothing is left to count twice, and a
    /// minute with nothing refused leaves nothing.
    #[test]
    fn wlog_03_the_visitors_are_one_record_and_one_line_a_minute_by_reason() {
        let milli_before = Now {
            monotonic: Duration::from_millis(59_999),
            ..after(59)
        };
        let mut refused = Counts::default();
        let (log, printed) = recorded(usize::MAX, |records| {
            for (times, reason) in Reason::ALL.into_iter().enumerate() {
                (0..=times).for_each(|_| refused.count(reason));
            }
            records.visitors(milli_before, &mut refused);
            assert_eq!(refused.total(), 78, "not due yet");
            records.visitors(after(60), &mut refused);
            assert_eq!(refused.total(), 0, "taken");
            // Nothing was refused in the second minute.
            records.visitors(after(120), &mut refused);
            // Refused in the third, and told at its end.
            refused.count(Reason::Deadline);
            records.visitors(after(179), &mut refused);
            records.visitors(after(180), &mut refused);
            records.visitors(after(180), &mut refused);
        });
        let records: Vec<&str> = log.lines().collect();
        assert_eq!(records.len(), 2, "{log}");
        assert!(records[0].contains(" INFO "), "{log}");
        assert!(
            records[0].ends_with(
                "visitors refused total=78 address=1 path=2 origin=3 headers=4 body=5 \
                 build=6 request=7 not_http=8 not_paired=9 no_pairing=10 displaced=11 \
                 deadline=12"
            ),
            "{log}"
        );
        assert!(
            records[1].ends_with(
                "visitors refused total=1 address=0 path=0 origin=0 headers=0 body=0 \
                 build=0 request=0 not_http=0 not_paired=0 no_pairing=0 displaced=0 \
                 deadline=1"
            ),
            "{log}"
        );
        assert_eq!(
            printed,
            "2026-12-23 00:06:09 c2 web: visitors refused: 78 (1 at an address not served, \
             2 not found, 3 not from the page, 4 with headers too large, \
             5 with a body too large or not allowed, 6 from another version's page, \
             7 malformed, 8 not HTTP, 9 not paired, 10 pairing with no code outstanding, \
             11 displaced by newer connections, 12 unfinished after 10 seconds)\n\
             2026-12-23 00:08:09 c2 web: visitors refused: 1 (1 unfinished after 10 seconds)\n"
        );
    }

    /// WREQ-17 (D10): the reports of a policy violation that had no record
    /// of their own leave as one record at each whole minute of the run,
    /// and not a millisecond before. Nothing is left to count twice, a
    /// minute without one leaves nothing, and the terminal is told nothing.
    #[test]
    fn wreq_17_the_reports_without_a_record_are_one_number_a_minute() {
        let milli_before = Now {
            monotonic: Duration::from_millis(59_999),
            ..after(59)
        };
        let case = || Case::of("img-src", "inline");
        let mut seen = policy::Seen::default();
        let mut violations = Violations::default();
        let (log, printed) = recorded(usize::MAX, |records| {
            let listed = violations.reported(&mut seen, case()).unwrap();
            policy_violation("0b7c0b7c", &listed);
            (0..3).for_each(|_| assert_eq!(violations.reported(&mut seen, case()), None));
            records.violations(milli_before, &mut violations);
            assert_ne!(violations, Violations::default(), "not due yet");
            records.violations(after(60), &mut violations);
            assert_eq!(violations, Violations::default(), "taken");
            // None was reported in the second minute.
            records.violations(after(120), &mut violations);
            // Reported in the third, and told at its end.
            assert_eq!(violations.reported(&mut seen, case()), None);
            records.violations(after(179), &mut violations);
            records.violations(after(180), &mut violations);
            records.violations(after(180), &mut violations);
        });
        let records: Vec<&str> = log.lines().collect();
        assert_eq!(records.len(), 3, "{log}");
        assert!(records.iter().all(|record| record.contains(" INFO ")));
        let reported = "policy violation reported browser=\"0b7c0b7c\" \
                        directive=\"img-src\" blocked=\"inline\"";
        assert!(records[0].ends_with(reported), "{log}");
        assert!(records[1].ends_with("policy violations counted count=3"));
        assert!(records[2].ends_with("policy violations counted count=1"));
        assert_eq!(printed, "");
    }

    /// D13: a count that the log has no room for is said on the terminal
    /// as any lost record is.
    #[test]
    fn wreq_17_a_count_that_is_lost_is_told_of() {
        let mut violations = Violations::default();
        let mut seen = policy::Seen::default();
        let (log, printed) = recorded(0, |records| {
            let case = Case::of("img-src", "inline");
            violations.reported(&mut seen, case.clone());
            violations.reported(&mut seen, case);
            records.violations(after(60), &mut violations);
        });
        assert_eq!(log, "");
        assert!(
            printed.contains("the log cannot be written") && printed.lines().count() == 1,
            "{printed}"
        );
    }

    /// WLOG-03 (D5, D7, D8): one refusal is one record at the most detailed
    /// level, which holds its reason and nothing else, and no record at the
    /// normal level. A failed credential check has no record of its own at
    /// any level.
    #[test]
    fn wlog_03_a_single_refusal_is_recorded_only_at_the_most_detailed_level() {
        let refuse_all = || Reason::ALL.into_iter().for_each(visitor_refused);
        let held = Held::with_room(usize::MAX);
        logged_at("info", &held, |_| refuse_all());
        assert_eq!(held.text(), "", "at the normal level");
        let held = Held::with_room(usize::MAX);
        logged(&held, |_| refuse_all());
        let log = held.text();
        let records: Vec<&str> = log.lines().collect();
        let listed = Reason::ALL.into_iter().filter(|reason| reason.listed());
        let expected: Vec<String> = listed
            .map(|reason| format!("visitor refused reason=\"{}\"", reason.word()))
            .collect();
        assert_eq!(records.len(), expected.len(), "{log}");
        for (record, expected) in records.iter().zip(&expected) {
            assert!(record.contains(" DEBUG "), "{log}");
            assert!(record.ends_with(expected.as_str()), "{log}");
        }
        assert!(!log.contains("not_paired"), "{log}");
    }

    /// D2, M37, D14: a start leaves one record, with the version, the
    /// addresses, the effective settings and the release's limits, and one
    /// line that names the addresses.
    #[test]
    fn a_start_is_one_record_with_its_settings_and_limits_and_one_line() {
        let home = start::tests::home();
        fs::write(home.path().join("config.toml"), "web.pairing_days = 7\n").unwrap();
        let serving = start::tests::plain(home.path());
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
        assert_eq!(field(&log, "visitor_ms_most"), "10000");
        assert_eq!(field(&log, "visitors_summary_ms"), "60000");
        assert_eq!(field(&log, "web_views_most"), "16");
        assert_eq!(field(&log, "web_view_bytes"), "8003584");
        assert_eq!(field(&log, "hello_ms_most"), "10000");
        assert_eq!(field(&log, "ping_ms"), "5000");
        assert_eq!(field(&log, "silence_ms_most"), "15000");
        let limits: Value = serde_json::from_str(field(&log, "limits").trim_end()).unwrap();
        assert_eq!(limits, limits::fixed());
        assert_eq!(field(&log, "request_head_bytes_most"), "32768");
        assert_eq!(field(&log, "request_headers_most"), "64");
        assert_eq!(field(&log, "request_body_bytes_most"), "16384");
        assert_eq!(field(&log, "pairing_code_ms_most"), "120000");
        assert_eq!(field(&log, "pairing_wrong_codes_most"), "5");
        assert_eq!(field(&log, "pairing_approval_ms_most"), "300000");
        assert_eq!(field(&log, "commands_most"), "16");
        assert_eq!(field(&log, "policy_cases_most"), "8");
        assert_eq!(field(&log, "policy_records_minute_most"), "16");
        assert_eq!(field(&log, "command_message_bytes_most").trim(), "65536");
        let lines: Vec<&str> = printed.lines().collect();
        assert_eq!(
            lines[0],
            format!("2026-12-23 00:05:09 c2 web: listening on {listening}. Press Ctrl+C to stop.")
        );
        assert_eq!(
            lines[1..],
            [
                "2026-12-23 00:05:09 c2 web:   http://localhost:7280",
                "2026-12-23 00:05:09 c2 web:       The web monitor cannot tell what forwards to \
                 this port: whatever does is served as localhost, and only a paired browser \
                 gets in.",
                "2026-12-23 00:05:09 c2 web: Stop the transport when you stop the web monitor, \
                 and take particular care on a machine other people can log in to.",
            ]
        );
    }

    /// WREQ-06 (R10, A31; D14): after the line that it listens come the
    /// lines about its addresses and the advice, each dated as every line
    /// is. An address a transport reported is one record more, with the
    /// transport and what is known of who reads and who reaches it; a
    /// report that is no address is a warning that repeats nothing of it.
    #[test]
    fn wreq_06_a_start_says_who_can_read_each_address_and_records_what_was_reported() {
        let home = start::tests::home();
        let listed = "web.addresses = [\"https://web.example.com\"]\n";
        fs::write(home.path().join("config.toml"), listed).unwrap();
        let reports = vec![
            report(
                "https://box.tail1234.ts.net",
                Some(Reads::Devices),
                Some(Reach::Gated),
            ),
            report(
                "https://abc.devtunnels.example",
                Some(Reads::Provider("Micro\u{1b}soft".to_owned())),
                Some(Reach::Open),
            ),
            report("https://quiet.example", None, None),
            report("http://secret.example/\u{1b}", None, None),
        ];
        let serving = start::tests::reporting(home.path(), "mytunnel", reports);
        let listening = serving.listening().unwrap();
        let (log, printed) = recorded(usize::MAX, |records| {
            records.started(after(0), &serving).unwrap();
        });
        let records: Vec<&str> = log.lines().collect();
        assert_eq!(records.len(), 5, "{log}");
        assert!(records[0].contains("web monitor started"), "{log}");
        for (record, expected) in records[1..].iter().zip([
            "INFO climon2_web::records: transport reported an address transport=\"mytunnel\" \
             address=https://box.tail1234.ts.net reads=\"your devices only\" reach=\"gated\"",
            "INFO climon2_web::records: transport reported an address transport=\"mytunnel\" \
             address=https://abc.devtunnels.example reads=\"Microsoft\" reach=\"open\"",
            "INFO climon2_web::records: transport reported an address transport=\"mytunnel\" \
             address=https://quiet.example reads=\"not known\" reach=\"not known\"",
            "WARN climon2_web::records: transport reported what is no address transport=\"mytunnel\"",
        ]) {
            assert!(record.trim_end().ends_with(expected), "{record}");
        }
        assert!(!log.contains("secret") && !printed.contains("secret"));

        let third = "Treat this address as readable and changeable by a third party.";
        let open = "Anyone who knows this address can reach it; only a paired browser gets in.";
        let expected = [
            format!("listening on {listening}. Press Ctrl+C to stop."),
            "  http://localhost:7280".to_owned(),
            "      The web monitor cannot tell what forwards to this port: whatever does is \
             served as localhost, and only a paired browser gets in."
                .to_owned(),
            "  https://web.example.com".to_owned(),
            format!("      {third}"),
            "      The web monitor cannot tell whether this address is open to anyone; only a \
             paired browser gets in."
                .to_owned(),
            "  https://box.tail1234.ts.net        transport mytunnel".to_owned(),
            "      Only your own devices can read this traffic.".to_owned(),
            "      The provider lets in only the people you allowed; after that, only a paired \
             browser gets in."
                .to_owned(),
            "  https://abc.devtunnels.example        transport mytunnel".to_owned(),
            "      Microsoft can read and change everything sent through this address.".to_owned(),
            format!("      {open}"),
            "  https://quiet.example        transport mytunnel".to_owned(),
            format!("      {third}"),
            format!("      {open}"),
            "  transport mytunnel: an address it reported is not an \"https://\" origin and is \
             not served"
                .to_owned(),
            "Stop the transport when you stop the web monitor, and take particular care on a \
             machine other people can log in to."
                .to_owned(),
        ];
        let dated: Vec<String> = expected
            .iter()
            .map(|line| format!("2026-12-23 00:05:09 c2 web: {line}"))
            .collect();
        assert_eq!(printed.lines().collect::<Vec<_>>(), dated);
    }

    /// WPREF-02 (F18, D9): a preferences file with problems leaves one more
    /// record and one more line. Both name its first problem and hold
    /// nothing of the file.
    #[test]
    fn wpref_02_a_wrong_preferences_file_is_one_record_and_one_line() {
        let home = start::tests::home();
        let text = "version = 1\nsidebar = \"secret\"\nbell = \"secret\"\n";
        fs::write(home.path().join("web-preferences.toml"), text).unwrap();
        let serving = start::tests::plain(home.path());
        let (log, printed) = recorded(usize::MAX, |records| {
            records.started(after(0), &serving).unwrap();
        });
        let [_, record] = log.lines().collect::<Vec<_>>()[..] else {
            panic!("{log}");
        };
        let must = "must be \"expanded\" or \"collapsed\" or \"closed\"";
        assert!(record.contains(" WARN "), "{record}");
        assert!(record.contains("web view preferences not used as they are"));
        assert!(record.contains(&format!("sidebar {}", must.replace('"', "\\\""))));
        let [_, _, _, _, line] = printed.lines().collect::<Vec<_>>()[..] else {
            panic!("{printed}");
        };
        let expected = format!("web view preferences: sidebar {must}; using defaults");
        assert_eq!(line, format!("2026-12-23 00:05:09 c2 web: {expected}"));
        assert!(!log.contains("secret") && !printed.contains("secret"));
    }

    /// WKEY-04: a saved key bindings file with a damaged entry leaves one
    /// more record and one more line. The line says what is wrong with it,
    /// and the record holds nothing of the file.
    #[test]
    fn wkey_04_a_damaged_key_bindings_file_is_one_record_and_one_line() {
        let home = start::tests::home();
        let text = "version = 1\n[bindings]\nexit = \"Hyper+X\"\n";
        fs::write(home.path().join("keybindings.toml"), text).unwrap();
        let serving = start::tests::plain(home.path());
        let (log, printed) = recorded(usize::MAX, |records| {
            records.started(after(0), &serving).unwrap();
        });
        let [_, record] = log.lines().collect::<Vec<_>>()[..] else {
            panic!("{log}");
        };
        let expected = " WARN climon2_web::records: saved key bindings not used as they are";
        assert!(record.ends_with(expected), "{record}");
        let [_, _, _, _, line] = printed.lines().collect::<Vec<_>>()[..] else {
            panic!("{printed}");
        };
        let expected =
            "Saved key bindings: exit: invalid key string \"Hyper+X\"; using defaults for exit";
        assert_eq!(line, format!("2026-12-23 00:05:09 c2 web: {expected}"));
        assert!(!log.contains("Hyper"), "{log}");
    }

    /// WPREF-03 (F19): a choice that cannot be saved is one record, with
    /// the field and why.
    #[test]
    fn wpref_03_a_choice_not_saved_is_one_record() {
        let (log, printed) = recorded(usize::MAX, |_| {
            preference_not_saved("bell", &io::Error::other("no room"));
        });
        assert_eq!(log.lines().count(), 1, "{log}");
        assert!(log.contains(" WARN "), "{log}");
        assert!(
            log.ends_with("web view preference not saved field=\"bell\" error=no room\n"),
            "{log}"
        );
        assert_eq!(printed, "");
    }

    /// WKEY-04 (F20): a change of the key bindings that cannot be saved is
    /// one record, with why, and no line on the terminal.
    #[test]
    fn wkey_04_a_key_not_saved_is_one_record() {
        let (log, printed) = recorded(usize::MAX, |_| {
            key_bindings_not_saved(&io::Error::other("no room"));
        });
        assert_eq!(log.lines().count(), 1, "{log}");
        assert!(log.contains(" WARN "), "{log}");
        assert!(
            log.ends_with("key bindings not saved error=no room\n"),
            "{log}"
        );
        assert_eq!(printed, "");
    }

    /// D2, D14, WCON-03: a stop leaves one record, which says what stopped
    /// it, and one line, which names the log.
    #[test]
    fn wcon_03_a_stop_is_one_record_that_says_why_and_one_line_that_names_the_log() {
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
            let line = format!("2026-12-23 01:05:09 c2 web: stopped; the log is {FILE}\n");
            assert_eq!(printed, line);
        }
    }

    /// WLIFE-03 (PS9; D2, D14): an upgrade restart leaves one record and
    /// one line, which name the version that the web monitor restarts
    /// into. A log that fails at that record is told before the line.
    #[test]
    fn wlife_03_an_upgrade_restart_is_one_record_and_one_line_that_name_the_version() {
        let into: VersionName = "1.2.3".parse().unwrap();
        let (log, printed) = recorded(usize::MAX, |records| {
            records.restarting(after(HOUR), &into);
        });
        assert_eq!(log.lines().count(), 1, "{log}");
        let said = "web monitor restarting for an upgrade into=1.2.3\n";
        assert!(log.contains(" INFO ") && log.ends_with(said), "{log}");
        let line = "2026-12-23 01:05:09 c2 web: restarting into climon2 1.2.3 for an upgrade\n";
        assert_eq!(printed, line);

        let (_, printed) = recorded(0, |records| records.restarting(after(0), &into));
        let lines: Vec<_> = printed.lines().collect();
        assert_eq!(lines.len(), 2, "{printed}");
        assert!(lines[0].contains("the log cannot be written"), "{printed}");
        assert!(lines[1].ends_with("for an upgrade"), "{printed}");
    }

    /// WLIFE-05 (C27; D14): a restart that waits is one record and one
    /// line, which name the version, the file and what is wrong with it. A
    /// log that fails at that record is told before the line.
    #[test]
    fn wlife_05_a_restart_that_waits_is_one_record_and_one_line_that_say_why() {
        let waits = Waits {
            into: "1.2.3".to_owned(),
            why: "config.toml is invalid: web.port must be a number".to_owned(),
        };
        let (log, printed) = recorded(usize::MAX, |records| {
            records.restart_waits(after(HOUR), &waits);
        });
        assert_eq!(log.lines().count(), 1, "{log}");
        assert!(log.contains(" WARN "), "{log}");
        let said = "web monitor not restarting yet into=1.2.3 why=config.toml is invalid: \
                    web.port must be a number\n";
        assert!(log.ends_with(said), "{log}");
        assert_eq!(
            printed,
            "2026-12-23 01:05:09 c2 web: not restarting into climon2 1.2.3 yet: config.toml is \
             invalid: web.port must be a number. The web monitor keeps serving as it is, and \
             restarts once that is corrected.\n"
        );

        let (_, printed) = recorded(0, |records| records.restart_waits(after(0), &waits));
        let lines: Vec<_> = printed.lines().collect();
        assert_eq!(lines.len(), 2, "{printed}");
        assert!(lines[0].contains("the log cannot be written"), "{printed}");
    }

    fn event(happened: Happened) -> Event {
        from(Starter::Command(1), happened)
    }

    fn from(starter: Starter, happened: Happened) -> Event {
        Event { starter, happened }
    }

    /// What one pairing event leaves in the log, after its level, and on
    /// the terminal, after its time.
    fn pairing_recorded(happened: Happened) -> (String, String) {
        event_recorded(&event(happened))
    }

    /// What the pairing event `event` leaves, as [`pairing_recorded`]
    /// gives it.
    fn event_recorded(event: &Event) -> (String, String) {
        let (log, printed) = recorded(usize::MAX, |records| {
            records.pairing(after(HOUR), event);
            let mut access = Access::default();
            access.pairing(event);
            for change in access.changes() {
                records.changed(after(HOUR), &change);
            }
        });
        assert!(log.lines().count() <= 1, "{log}");
        let record = log.split_once(" INFO ").or(log.split_once(" ERROR "));
        let record = record.map(|(_, record)| record.replace("climon2_web::records: ", ""));
        let line = printed.strip_prefix("2026-12-23 01:05:09 c2 web: ");
        assert!(printed.is_empty() || line.is_some(), "{printed}");
        (
            record.unwrap_or_default(),
            line.unwrap_or_default().to_owned(),
        )
    }

    /// D2, D14, D17: every web view that connects is one record, with its
    /// paired browser, that browser's ID and address and how many web
    /// views it has now. A browser's first web view is one line on the
    /// terminal as well; one that joins others is none. A name is shown
    /// cleaned and in quotes.
    #[test]
    fn a_web_view_that_connects_is_a_record_and_a_browsers_first_is_a_line() {
        use crate::{browsers::Paired, pairing::tests::browser, views::Arrived};
        let phone = browser(crate::key::tests::BASE_POINT, "My \"phone\"\u{1b}[2J");
        let address = phone.address.clone();
        let named = "\"My \\\"phone\\\"[2J\"";
        let connected = |views: usize| {
            let arrived = Arrived {
                browser: Paired::at(phone.clone(), 5),
                views,
            };
            let (log, printed) = recorded(usize::MAX, |records| {
                records.connected(after(HOUR), &arrived);
            });
            let (_, record) = log.split_once(" INFO ").expect("a record");
            assert_eq!(log.lines().count(), 1, "{log}");
            (record.replace("climon2_web::records: ", ""), printed)
        };
        let record = |views| {
            format!(
                "web view connected browser={named} id=9ce2277e address={address} views={views}\n"
            )
        };
        let line =
            format!("2026-12-23 01:05:09 c2 web: {named} (9ce2277e) connected at {address}\n");
        assert_eq!(connected(1), (record(1), line));
        assert_eq!(connected(2), (record(2), String::new()));
        assert_eq!(connected(0), (record(0), String::new()));
    }

    /// WLIM-01 (M38): a web view that was displaced is one record and one
    /// line, and one that was refused is one record. Each names the browser
    /// and its browser ID. The name is the cleaned one.
    #[test]
    fn wlim_01_a_displaced_web_view_is_one_record_and_one_line() {
        use crate::{browsers::Paired, key::tests::ID_OF_BASE, pairing::tests::browser};
        let phone = browser(crate::key::tests::BASE_POINT, "My \"phone\"\u{1b}[2J");
        let phone = Paired::at(phone, 5);
        let named = format!("browser=\"My \\\"phone\\\"[2J\" id={ID_OF_BASE}\n");
        let record = |log: &str| {
            let (_, record) = log
                .split_once(" INFO climon2_web::records: ")
                .expect("INFO");
            record.to_owned()
        };
        let (log, printed) = recorded(usize::MAX, |records| {
            records.displaced(after(HOUR), &phone, Why::Most);
        });
        assert_eq!(record(&log), format!("web view displaced {named}"));
        assert_eq!(
            printed,
            format!(
                "2026-12-23 01:05:09 c2 web: web view of \"My \\\"phone\\\"[2J\" ({ID_OF_BASE}) \
                 closed: more than 16 were open\n"
            )
        );
        let (log, printed) = recorded(usize::MAX, |_| web_view_refused(&phone));
        assert_eq!(
            record(&log),
            format!("web view refused: too many are open {named}")
        );
        assert_eq!(printed, "");
    }

    /// WLIM-02: a web view that gave way to the memory of another, and one
    /// for which there was none, are one record and one line each. The line
    /// names the browser and the setting to raise.
    #[test]
    fn wlim_02_what_memory_turned_away_is_one_record_and_one_line_each() {
        use crate::{browsers::Paired, key::tests::ID_OF_BASE, pairing::tests::browser};
        let phone = Paired::at(browser(crate::key::tests::BASE_POINT, "Phone"), 5);
        for (why, record, line) in [
            (
                Why::Memory,
                "web view displaced: no memory for another",
                "closed: no memory for another",
            ),
            (
                Why::NoRoom,
                "web view refused: no memory for it",
                "refused: no memory for it",
            ),
        ] {
            let (log, printed) = recorded(usize::MAX, |records| {
                records.displaced(after(HOUR), &phone, why);
            });
            assert_eq!(log.lines().count(), 1, "{log}");
            let expected = format!("{record} browser=\"Phone\" id={ID_OF_BASE}\n");
            assert!(log.ends_with(&expected), "{log}");
            assert_eq!(
                printed,
                format!(
                    "2026-12-23 01:05:09 c2 web: web view of \"Phone\" ({ID_OF_BASE}) {line}. \
                     Raise monitor.limits.memory.total_bytes.\n"
                )
            );
        }
    }

    /// WREV-03 (D2, D14): a pairing that ended without use is one record
    /// and one line, which name the browser, its browser ID and the
    /// address it was paired at. The name is the cleaned one.
    #[test]
    fn wrev_03_an_expiry_is_one_record_and_one_line() {
        use crate::{browsers::Paired, key::tests::ID_OF_BASE, pairing::tests::browser};
        let phone = browser(crate::key::tests::BASE_POINT, "My \"phone\"\u{1b}[2J");
        let phone = Paired::at(phone, 5);
        let expired = || {
            let mut access = Access::default();
            access.expired(std::slice::from_ref(&phone));
            access.changes().remove(0)
        };
        let (log, printed) = recorded(usize::MAX, |records| {
            records.changed(after(HOUR), &expired());
        });
        assert_eq!(log.lines().count(), 1, "{log}");
        let (_, record) = log
            .split_once(" INFO climon2_web::records: ")
            .expect("INFO");
        let named = "browser=\"My \\\"phone\\\"[2J\"";
        let here = "address=http://localhost:7280";
        assert_eq!(
            record,
            format!("pairing expired {named} id={ID_OF_BASE} {here}\n")
        );
        assert_eq!(
            printed,
            format!(
                "2026-12-23 01:05:09 c2 web: pairing expired: \"My \\\"phone\\\"[2J\" ({ID_OF_BASE}) at \
                 http://localhost:7280 was not used\n"
            )
        );
        // A log that cannot be written is told of with it.
        let (_, printed) = recorded(0, |records| records.changed(after(HOUR), &expired()));
        assert_eq!(printed.lines().count(), 2, "{printed}");
        assert!(
            printed.ends_with("The web monitor keeps serving.\n"),
            "{printed}"
        );
    }

    /// WTOAST-03 (D2, D14, D18): a revocation, everybody revoked at once,
    /// and a passkey added or removed are each one record and one line.
    /// The record names the browser or the passkey by its name and its
    /// ID, the address, and who did it: a paired browser by its name and
    /// its browser ID, or the serving machine. The line is what the
    /// change says of itself. That a change could not be left for the
    /// web views is one warning.
    #[test]
    fn wtoast_03_each_change_to_who_can_get_in_is_one_record_and_one_line() {
        use crate::{
            browsers::Paired,
            key::tests::{BASE_POINT, DOUBLED},
            pairing::tests::browser,
            passkeys::tests::passkey,
        };
        const HERE: &str = "http://localhost:7280";
        let phone = browser(BASE_POINT, "My \"phone\"\u{1b}[2J");
        let laptop = Paired::at(browser(DOUBLED, "Laptop"), 5);
        let key = passkey(&[1], "Key\u{7}s");
        let mut known = Access::knowing(Ok(vec![laptop.clone()]), Ok(vec![key.clone()]));
        known.read_again(Ok(Vec::new()), Ok(vec![key.clone()]));
        known.read_again(Ok(Vec::new()), Ok(Vec::new()));
        let mut all = Access::knowing(Ok(vec![laptop.clone()]), Ok(vec![key.clone()]));
        all.read_again(Ok(Vec::new()), Ok(Vec::new()));
        let mut made = Access::default();
        made.revoked(std::slice::from_ref(&laptop), &phone);
        made.passkey_added(&key, &phone);
        made.passkeys_removed(std::slice::from_ref(&key), &phone);
        let changes = [known.changes(), all.changes(), made.changes()].concat();
        let by = "by=\"My \\\"phone\\\"[2J\"";
        let expected = [
            format!(
                "browser revoked browser=\"Laptop\" id=93f48a3c address={HERE} by=\"this machine\""
            ),
            "passkey removed passkey=\"Keys\" id=\"1fe5bd18\" by=\"this machine\"".to_owned(),
            "all revoked browsers=1 passkeys=1 by=\"this machine\"".to_owned(),
            format!(
                "browser revoked browser=\"Laptop\" id=93f48a3c address={HERE} {by} \
                 by_id=\"9ce2277e\""
            ),
            format!(
                "passkey added passkey=\"Keys\" id=\"1fe5bd18\" {by} browser=\"9ce2277e\" \
                 address=\"{HERE}\""
            ),
            format!("passkey removed passkey=\"Keys\" id=\"1fe5bd18\" {by} browser=\"9ce2277e\""),
        ];
        assert_eq!(changes.len(), expected.len());
        for (change, expected) in changes.iter().zip(expected) {
            let (log, printed) = recorded(usize::MAX, |records| {
                records.changed(after(HOUR), change);
            });
            let record = log.split_once(" INFO climon2_web::records: ");
            let record = record.map(|(_, record)| record);
            assert_eq!(record, Some(format!("{expected}\n").as_str()), "{log}");
            assert_eq!(
                printed,
                format!("2026-12-23 01:05:09 c2 web: {}\n", change.said())
            );
        }
        let held = Held::with_room(usize::MAX);
        logged(&held, |_| not_announced());
        let log = held.text();
        assert_eq!(log.lines().count(), 1, "{log}");
        assert!(
            log.contains(" WARN ")
                && log.ends_with("a change to who can get in was not announced in the web views\n"),
            "{log}"
        );
    }

    /// D2, D6, D14, P9: a pairing that is started, each wrong code and
    /// each ending is one record; a start and an ending are one line. A
    /// completed pairing names the browser, its browser ID, the address
    /// it was paired at and the method. A browser that only entered the
    /// code leaves nothing.
    #[test]
    fn a_pairing_is_recorded_from_its_start_to_its_end() {
        use crate::pairing::{Ending, Why, tests::browser};
        const HERE: &str = "http://localhost:7280";
        let phone = || browser(crate::key::tests::BASE_POINT, "My \"phone\"\u{1b}[2J");
        let started = |by: Option<&str>| Happened::Started {
            address: HERE.to_owned(),
            by: by.map(Supplied::new),
        };
        assert_eq!(
            pairing_recorded(started(None)),
            (
                format!("pairing started address={HERE} by=\"this machine\"\n"),
                format!("pairing started on this machine for {HERE}\n")
            )
        );
        assert_eq!(
            pairing_recorded(Happened::WrongCode(HERE.to_owned())),
            (
                format!("wrong pairing code address={HERE}\n"),
                String::new()
            )
        );
        assert_eq!(
            pairing_recorded(Happened::Entered(phone())),
            (String::new(), String::new())
        );
        let named = "\"My \\\"phone\\\"[2J\"";
        let address = &phone().address;
        // Started in a web view: the paired browser is named, with its
        // browser ID. A name without a browser is no paired browser's.
        let laptop = Starter::browser(&phone());
        let by_laptop = started(Some("My \"phone\"\u{1b}[2J"));
        assert_eq!(
            event_recorded(&from(laptop.clone(), by_laptop.clone())),
            (
                format!("pairing started address={HERE} by={named} id=9ce2277e\n"),
                format!("pairing started in {named} (9ce2277e) for {HERE}\n")
            )
        );
        for event in [event(by_laptop), from(laptop, started(None))] {
            let (record, line) = event_recorded(&event);
            assert!(record.ends_with("by=\"this machine\"\n"), "{record}");
            assert_eq!(
                line,
                format!("pairing started on this machine for {HERE}\n")
            );
        }
        assert_eq!(
            pairing_recorded(Happened::Ended(Ending::Paired(phone()))),
            (
                format!(
                    "browser paired browser={named} id=9ce2277e address={address} \
                     method=\"a pairing code\"\n"
                ),
                format!("paired {named} (9ce2277e) at {address}, with a pairing code\n")
            )
        );
        for (why, word, said) in [
            (Why::EXPIRED, "expired", "the code expired"),
            (Why::CANCELLED, "cancelled", "it was cancelled"),
            (Why::REPLACED, "replaced", "a newer pairing took its place"),
            (
                Why::WRONG_CODES,
                "wrong_codes",
                "five wrong codes were entered",
            ),
            (
                Why::UNANSWERED,
                "unanswered",
                "nobody approved the browser within five minutes",
            ),
        ] {
            assert_eq!(
                pairing_recorded(Happened::Ended(Ending::Unpaired(why))),
                (
                    format!("pairing ended result=\"{word}\"\n"),
                    format!("pairing ended: {said}\n")
                )
            );
        }
        assert_eq!(
            pairing_recorded(Happened::Ended(Ending::Unpaired(Why::FULL))),
            (
                "pairing ended result=\"full\"\n".to_owned(),
                "pairing ended: 32 browsers are paired already; revoke one first\n".to_owned()
            )
        );
        // WSIGN-11 (P9, P10; D2, D14): a pairing that a passkey made is
        // recorded and printed as one that a code made, and names the
        // passkey that was used, by its name and its passkey ID, as its
        // method.
        let passkey = Starter::Passkey {
            id: "1fe5bd18".to_owned(),
            name: Supplied::new("Keys\u{1b}[2J"),
        };
        assert_eq!(
            event_recorded(&from(passkey, Happened::Ended(Ending::Paired(phone())))),
            (
                format!(
                    "browser paired browser={named} id=9ce2277e address={address} \
                     method=\"the passkey \\\"Keys[2J\\\" (1fe5bd18)\"\n"
                ),
                format!(
                    "paired {named} (9ce2277e) at {address}, with the passkey \"Keys[2J\" \
                     (1fe5bd18)\n"
                )
            )
        );
        let failed = Ending::Failed("no room".to_owned());
        assert_eq!(
            pairing_recorded(Happened::Ended(failed)),
            (
                "pairing failed: the browser could not be saved error=no room\n".to_owned(),
                "pairing failed: the browser could not be saved. The log says why.\n".to_owned()
            )
        );
    }

    /// D9: no record and no line of a whole pairing holds the code, the
    /// check number or the key. D13: a pairing record that is lost is
    /// told on the terminal as any other.
    #[test]
    fn no_pairing_record_holds_the_code_the_check_number_or_the_key() {
        use crate::{
            key::tests::{BASE_POINT, CHECK_OF_BASE, text},
            pairing::Starter,
            request::{Post, Posting},
            site::{
                Site,
                tests::{LIFE, zeros},
            },
        };
        let folder = crate::key_files::private_tempdir();
        let mut site = Site::new(folder.path(), Addresses::new(7280, &[]), zeros, LIFE);
        let post = |site: &mut Site, code: &str| {
            let body = json!({ "code": code, "key": text(BASE_POINT), "name": "Phone" });
            let body = body.to_string();
            let posting = Posting {
                post: Post::Pair,
                address: "http://localhost:7280".to_owned(),
                length: body.len(),
            };
            site.post(&posting, body.as_bytes(), after(0));
        };
        let (code, _) = site
            .start(Starter::Command(1), None, "http://localhost:7280", after(0))
            .unwrap()
            .unwrap();
        post(&mut site, "33333333");
        post(&mut site, &code.text());
        let approved = site.approve(&Starter::Command(1), "Phone", after(0));
        assert_eq!(approved, Some(crate::site::Approved::Paired));
        let events = site.events();
        assert_eq!(events.len(), 4);
        let (log, printed) = recorded(usize::MAX, |records| {
            let mut access = Access::default();
            for event in &events {
                records.pairing(after(0), event);
                access.pairing(event);
            }
            for change in access.changes() {
                records.changed(after(0), &change);
            }
        });
        assert_eq!((log.lines().count(), printed.lines().count()), (3, 2));
        for secret in [
            code.text(),
            "33333333".to_owned(),
            CHECK_OF_BASE.to_owned(),
            text(BASE_POINT),
        ] {
            assert!(
                !log.contains(&secret) && !printed.contains(&secret),
                "{secret}"
            );
        }

        let (_, printed) = recorded(0, |records| records.pairing(after(0), &events[0]));
        let lines: Vec<_> = printed.lines().collect();
        assert_eq!(lines.len(), 2, "{printed}");
        assert!(lines[1].contains("the log cannot be written"), "{printed}");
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
        let last = format!("2026-12-26 08:05:09 c2 web: stopped; the log is {FILE}");
        assert_eq!(lines[1], last);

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
        let last = format!("stopped; the log is {FILE}");
        assert!(lines[1].ends_with(&last), "{printed}");
    }

    /// D13: a start whose own record is lost says so right after its
    /// lines.
    #[test]
    fn a_log_that_fails_at_the_start_is_told_after_the_start_line() {
        let home = start::tests::home();
        let serving = start::tests::plain(home.path());
        let (_, printed) = recorded(0, |records| {
            records.started(after(0), &serving).unwrap();
        });
        let lines: Vec<_> = printed.lines().collect();
        assert_eq!(lines.len(), 5, "{printed}");
        assert!(lines[0].contains("listening on "), "{printed}");
        assert!(lines[3].contains("Stop the transport when"), "{printed}");
        assert!(lines[4].contains("the log cannot be written"), "{printed}");
    }
}
