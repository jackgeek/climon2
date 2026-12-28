//! What a coordinated shutdown proved (spec #73, "Lifecycle and exit";
//! #118), and what the monitor's exit makes of it. Each kind of evidence is
//! kept on its own: the daemon's answer to Leave, connection closure, the
//! final client outcome, worker cleanup, handle release, destroy and the
//! owner thread's join. None stands in for another.

use crate::{machine::SessionAt, relayed};
use climon2_core::native;
use std::time::Instant;

use climon2_embed::instance::Error;
pub(crate) use climon2_embed::instance::{Leave, Terminal};

/// Now, on the clock the shutdown deadline runs on: the system's, or in a
/// test build the one a packaged scenario moves (#1224). A consumer steps a
/// shutdown by it ([`crate::Monitor::waiting`]).
pub fn now() -> Instant {
    #[cfg(feature = "test-hooks")]
    return crate::hooks::shutdown_now();
    #[cfg(not(feature = "test-hooks"))]
    crate::Clock::now(&crate::System)
}

/// The clock the shutdown deadline runs on, as [`now`] reads it: what a
/// consumer gives a monitor ([`crate::Inputs::shutdown_clock`]) and steps
/// its exit by. In a test build a packaged scenario's log says when the
/// deadline was looked at and kept.
pub struct Shutdown;

impl crate::Clock for Shutdown {
    fn now(&self) -> Instant {
        now()
    }

    fn wall(&self) -> std::time::SystemTime {
        crate::Clock::wall(&crate::System)
    }

    fn kept(&self, what: &'static str, now: Instant) {
        let _ = (what, now);
        #[cfg(feature = "test-hooks")]
        crate::hooks::shutdown_waits();
    }
}

/// What is wrong with `terminal`'s Leave, if anything. A relay session
/// whose link the relay ended on purpose needs no confirmation of its
/// Leave, for the monitor knows why it is over (owner decision on #947).
fn problem(terminal: &Terminal) -> Option<&'static str> {
    match terminal.leave {
        Leave::NotRequired | Leave::Confirmed => None,
        Leave::Rejected => Some("Leave rejected"),
        Leave::Failed => Some("Leave failed"),
        Leave::Indeterminate => (!relayed::ended_by_relay(terminal)).then_some("Leave unconfirmed"),
    }
}

/// Whether `terminal` proves that the instance's connection to its session
/// daemon had ended before any Leave was sent: an earlier loss, which the
/// monitor only had not heard of (#2143). The registration went with the
/// connection, so the client holds nothing. Nor does one that found its
/// session [`gone`] (#2610). It proves nothing of a Kill, which goes on a
/// connection of its own. A client that gave up by itself, such as on a
/// late answer, is none.
pub(crate) fn dropped(terminal: &Terminal) -> bool {
    let error = &terminal.error;
    let ended = matches!(error.code.as_str(), "io_error" | "truncated_frame");
    let lost = ended && error.origin == native::ORIGIN_TRANSPORT;
    let unsent = terminal.leave == Leave::NotRequired && terminal.closed;
    unsent && (lost || gone(error))
}

/// Whether `error` is the client library's own evidence that the session is
/// over: its metadata is gone (#985). A relay passes it on as it came.
pub(crate) fn gone(error: &Error) -> bool {
    error.origin == native::ORIGIN_LIBRARY && error.code == native::METADATA_GONE
}

/// What is known of one instance, each kind of evidence on its own.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct Evidence {
    /// It had not ended when shutdown began: its connection may have been
    /// active, so its departure is judged. One that proves to have been
    /// [`dropped`] was not.
    pub(crate) current: bool,
    /// Its owner created it and published its handles.
    pub(crate) published: bool,
    pub(crate) terminal: Option<Terminal>,
    /// Run returned, with its workers cleaned up or why not.
    pub(crate) workers: Option<Result<(), String>>,
    /// Its handles are released, or it had none.
    pub(crate) released: bool,
    /// Its owner destroyed it, or why not.
    pub(crate) destroyed: Option<Result<(), String>>,
    /// Its owner thread is joined.
    pub(crate) joined: bool,
}

impl Evidence {
    /// What of its cleanup is unconfirmed: never claimed without proof.
    fn cleanup(&self) -> Vec<String> {
        [
            (!self.released).then(|| "handles not released".to_owned()),
            unconfirmed(
                &self.workers,
                "run not returned",
                "worker cleanup unconfirmed",
            ),
            unconfirmed(&self.destroyed, "not destroyed", "not destroyed"),
            (!self.joined).then(|| "thread not joined".to_owned()),
        ]
        .into_iter()
        .flatten()
        .collect()
    }

    /// What of its departure is unconfirmed: only a connection that may
    /// have been active when shutdown began is judged.
    fn departure(&self) -> Vec<String> {
        if !(self.current && self.published) {
            return Vec::new();
        }
        let Some(terminal) = &self.terminal else {
            return vec!["no terminal evidence".to_owned()];
        };
        let failed = terminal.failed.as_ref();
        [
            problem(terminal).map(str::to_owned),
            failed.map(|why| format!("client failed: {why}")),
            (!terminal.closed).then(|| "connection closure unconfirmed".to_owned()),
        ]
        .into_iter()
        .flatten()
        .collect()
    }
}

/// What is unconfirmed of one step: `missing` when it never happened,
/// `failed` with why when it failed, nothing when it succeeded.
fn unconfirmed(step: &Option<Result<(), String>>, missing: &str, failed: &str) -> Option<String> {
    match step {
        None => Some(missing.to_owned()),
        Some(Err(why)) => Some(format!("{failed}: {why}")),
        Some(Ok(())) => None,
    }
}

/// What a shutdown proved by its deadline.
#[derive(Debug, Default)]
pub(crate) struct Report {
    /// Each instance owned when shutdown began or since, and each earlier
    /// one whose cleanup is unconfirmed.
    pub(crate) instances: Vec<(SessionAt, Evidence)>,
    /// Shared work that had not finished: a release's load, a discovery
    /// pass, the client supervisor itself.
    pub(crate) unfinished: Vec<String>,
}

/// What the exit makes of a shutdown.
#[derive(Debug, Eq, PartialEq)]
pub enum Verdict {
    /// Every current Leave is confirmed or not required, and everything is
    /// cleaned up and joined.
    Clean,
    /// A current departure is unconfirmed, but everything is cleaned up and
    /// joined: the exit fails with this diagnostic.
    Failed(String),
    /// Cleanup is unconfirmed: the whole process ends with this diagnostic
    /// without claiming a join (the fail-stop).
    FailStop(String),
}

impl Report {
    pub(crate) fn verdict(&self) -> Verdict {
        let mut stalled = !self.unfinished.is_empty();
        let mut problems = Vec::new();
        for (id, evidence) in &self.instances {
            let cleanup = evidence.cleanup();
            stalled |= !cleanup.is_empty();
            let all: Vec<_> = evidence.departure().into_iter().chain(cleanup).collect();
            if !all.is_empty() {
                problems.push(format!("session {id}: {}", all.join(", ")));
            }
        }
        problems.extend(
            self.unfinished
                .iter()
                .map(|work| format!("{work} unfinished")),
        );
        if problems.is_empty() {
            return Verdict::Clean;
        }
        let why = format!("monitor shutdown unconfirmed: {}", problems.join("; "));
        [Verdict::Failed, Verdict::FailStop][usize::from(stalled)](why)
    }

    /// Records each instance's evidence, content-free, in the general log.
    pub(crate) fn log(&self) {
        for (id, evidence) in &self.instances {
            let terminal = evidence.terminal.as_ref();
            tracing::info!(
                session = %id,
                leave = ?terminal.map(|terminal| terminal.leave),
                detached = ?terminal.map(|terminal| terminal.detached),
                closed = ?terminal.map(|terminal| terminal.closed),
                failed = ?terminal.map(|terminal| terminal.failed.is_some()),
                ended_by_relay = ?terminal.map(relayed::ended_by_relay),
                workers = ?evidence.workers.as_ref().map(Result::is_ok),
                released = evidence.released,
                destroyed = ?evidence.destroyed.as_ref().map(Result::is_ok),
                joined = evidence.joined,
                "client shutdown evidence"
            );
        }
        for work in &self.unfinished {
            tracing::error!(%work, "shutdown work unfinished");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(index: u8) -> SessionAt {
        let id = format!("0d5c0000-0000-4000-8000-0000000000{index:02x}");
        SessionAt::local(id.parse().unwrap())
    }

    /// An instance whose connection was current at shutdown, which left
    /// as `leave` says and was cleaned up and joined.
    fn left(leave: Leave, failed: Option<&str>) -> Evidence {
        Evidence {
            current: true,
            published: true,
            terminal: Some(Terminal {
                failed: failed.map(str::to_owned),
                leave,
                detached: false,
                closed: true,
                generation: 1,
                error: climon2_embed::instance::Error::default(),
            }),
            workers: Some(Ok(())),
            released: true,
            destroyed: Some(Ok(())),
            joined: true,
        }
    }

    fn report(instances: Vec<Evidence>, unfinished: &[&str]) -> Report {
        Report {
            instances: instances
                .into_iter()
                .enumerate()
                .map(|(index, evidence)| (id(index as u8 + 1), evidence))
                .collect(),
            unfinished: unfinished.iter().map(|work| (*work).to_owned()).collect(),
        }
    }

    /// EXT-01 and EXT-04 (pure supplement): a shutdown is clean when every
    /// current connection's Leave is confirmed or not required and every
    /// instance is cleaned up and joined; an old, cleaned-up loss that left
    /// no terminal evidence at shutdown is not judged on Leave.
    #[test]
    fn confirmed_or_unneeded_leaves_with_complete_cleanup_are_clean() {
        let old = Evidence {
            current: false,
            terminal: None,
            ..left(Leave::Confirmed, None)
        };
        let unopened = Evidence {
            published: false,
            terminal: None,
            ..left(Leave::Confirmed, None)
        };
        let clean = report(
            vec![
                left(Leave::Confirmed, None),
                left(Leave::NotRequired, None),
                old,
                unopened,
            ],
            &[],
        );
        assert_eq!(clean.verdict(), Verdict::Clean);
        assert_eq!(report(Vec::new(), &[]).verdict(), Verdict::Clean);
    }

    /// EXT-02 and EXT-04 (pure supplement): a current connection whose
    /// Leave was rejected, failed or lost, whose client failed, whose
    /// closure is unconfirmed or that ended with no terminal evidence
    /// fails the exit, naming the session and what is unconfirmed, while
    /// its cleanup is confirmed: no fail-stop.
    #[test]
    fn an_unconfirmed_current_leave_fails_the_exit_naming_it() {
        let cases = [
            (left(Leave::Rejected, None), "Leave rejected"),
            (left(Leave::Failed, None), "Leave failed"),
            (
                left(Leave::Indeterminate, Some("timeout: no answer")),
                "Leave unconfirmed, client failed: timeout: no answer",
            ),
            (
                left(Leave::NotRequired, Some("io_error: reset")),
                "client failed: io_error: reset",
            ),
            (
                Evidence {
                    terminal: None,
                    ..left(Leave::Confirmed, None)
                },
                "no terminal evidence",
            ),
        ];
        for (evidence, why) in cases {
            assert_eq!(
                report(vec![evidence], &[]).verdict(),
                Verdict::Failed(format!(
                    "monitor shutdown unconfirmed: session {}: {why}",
                    id(1)
                )),
            );
        }
        let mut open = left(Leave::Confirmed, None);
        open.terminal.as_mut().unwrap().closed = false;
        assert_eq!(
            report(vec![open], &[]).verdict(),
            Verdict::Failed(format!(
                "monitor shutdown unconfirmed: session {}: connection closure unconfirmed",
                id(1)
            )),
        );
    }

    /// EXT-01 and EXT-02 (pure supplement; owner decision on #947): a
    /// relay session whose link the relay ended on purpose needs no
    /// confirmation of its unknown Leave. Nothing else is excused: a
    /// rejected or failed Leave, a failed client, an unconfirmed closure
    /// and unconfirmed cleanup are still judged, and an unknown Leave
    /// without the mark is still unconfirmed.
    #[test]
    fn a_link_the_relay_ended_excuses_only_its_unknown_leave() {
        let ended = |leave: Leave| {
            let mut evidence = left(leave, None);
            let error = &mut evidence.terminal.as_mut().unwrap().error;
            error.origin = climon2_core::native::ORIGIN_TRANSPORT;
            error.code = relayed::ENDED_BY_RELAY.to_owned();
            evidence
        };
        let at = id(1);
        let failed = |why: &str| {
            Verdict::Failed(format!("monitor shutdown unconfirmed: session {at}: {why}"))
        };
        assert_eq!(
            report(vec![ended(Leave::Indeterminate)], &[]).verdict(),
            Verdict::Clean
        );
        assert_eq!(
            report(vec![ended(Leave::Rejected)], &[]).verdict(),
            failed("Leave rejected")
        );
        assert_eq!(
            report(vec![ended(Leave::Failed)], &[]).verdict(),
            failed("Leave failed")
        );
        let mut open = ended(Leave::Indeterminate);
        let terminal = open.terminal.as_mut().unwrap();
        terminal.closed = false;
        terminal.failed = Some("io_error: reset".to_owned());
        assert_eq!(
            report(vec![open], &[]).verdict(),
            failed("client failed: io_error: reset, connection closure unconfirmed")
        );
        let mut other_origin = ended(Leave::Indeterminate);
        other_origin.terminal.as_mut().unwrap().error.origin = climon2_core::native::ORIGIN_LIBRARY;
        assert_eq!(
            report(vec![other_origin], &[]).verdict(),
            failed("Leave unconfirmed")
        );
        let stalled = Evidence {
            joined: false,
            ..ended(Leave::Indeterminate)
        };
        assert_eq!(
            report(vec![stalled], &[]).verdict(),
            Verdict::FailStop(format!(
                "monitor shutdown unconfirmed: session {at}: thread not joined"
            ))
        );
    }

    /// EXT-04 (pure supplement; #2143): only a closed connection whose
    /// transport ended with no Leave sent was dropped: not one whose Leave
    /// was sent or whose closure is unconfirmed, nor a client that gave up
    /// by itself, that the daemon refused or whose peer broke the wire.
    #[test]
    fn only_a_transport_that_ended_before_any_leave_was_dropped() {
        let ended = |leave, closed, origin, code: &str| {
            let mut terminal = left(leave, Some("lost")).terminal.unwrap();
            terminal.closed = closed;
            terminal.error.origin = origin;
            terminal.error.code = code.to_owned();
            dropped(&terminal)
        };
        let transport = native::ORIGIN_TRANSPORT;
        for code in ["io_error", "truncated_frame"] {
            assert!(ended(Leave::NotRequired, true, transport, code), "{code}");
            assert!(!ended(Leave::Indeterminate, true, transport, code));
            assert!(!ended(Leave::NotRequired, false, transport, code));
            for origin in [native::ORIGIN_LIBRARY, native::ORIGIN_DAEMON] {
                assert!(!ended(Leave::NotRequired, true, origin, code));
            }
        }
        assert!(!ended(
            Leave::NotRequired,
            true,
            transport,
            "invalid_record"
        ));
    }

    /// EXT-04 (pure supplement; #985): a client that found its session's
    /// metadata gone, as the client library says, never had a connection
    /// to leave. One whose Leave was sent or whose closure is unconfirmed
    /// is judged, and so is one that another party says that of.
    #[test]
    fn a_client_whose_session_metadata_is_gone_left_nothing_behind() {
        let ended = |leave, closed, origin| {
            let mut terminal = left(leave, Some("gone")).terminal.unwrap();
            terminal.closed = closed;
            terminal.error.origin = origin;
            terminal.error.code = native::METADATA_GONE.to_owned();
            dropped(&terminal)
        };
        let library = native::ORIGIN_LIBRARY;
        assert!(ended(Leave::NotRequired, true, library));
        assert!(!ended(Leave::Indeterminate, true, library));
        assert!(!ended(Leave::NotRequired, false, library));
        for origin in [native::ORIGIN_TRANSPORT, native::ORIGIN_DAEMON] {
            assert!(!ended(Leave::NotRequired, true, origin));
        }
    }

    /// EXT-01 (#118; #947): each instance's evidence is logged, content
    /// free, each kind on its own, saying whether the relay ended its link
    /// on purpose; an instance with no terminal evidence logs none of it,
    /// and unfinished work is logged as an error.
    #[test]
    fn the_evidence_log_says_each_kind_alone_and_whether_the_relay_ended_the_link() {
        let mut ended = left(Leave::Indeterminate, None);
        let error = &mut ended.terminal.as_mut().unwrap().error;
        error.origin = climon2_core::native::ORIGIN_TRANSPORT;
        error.code = relayed::ENDED_BY_RELAY.to_owned();
        let bare = Evidence {
            terminal: None,
            ..left(Leave::Confirmed, None)
        };
        let shown = report(
            vec![ended, left(Leave::Confirmed, None), bare],
            &["discovery pass"],
        );
        let log = crate::tests::logged(|| shown.log());
        for (index, said) in [
            "leave=Some(Indeterminate) detached=Some(false) closed=Some(true) failed=Some(false) \
             ended_by_relay=Some(true) workers=Some(true)",
            "leave=Some(Confirmed) detached=Some(false) closed=Some(true) failed=Some(false) \
             ended_by_relay=Some(false)",
            "leave=None detached=None closed=None failed=None ended_by_relay=None",
        ]
        .iter()
        .enumerate()
        {
            let line = format!("session={} {said}", id(index as u8 + 1));
            assert!(log.contains(&line), "{line}\n{log}");
        }
        assert!(
            log.contains("shutdown work unfinished work=discovery pass"),
            "{log}"
        );
    }

    /// EXT-02 and LIB-06 (pure supplement): any unconfirmed cleanup, of a
    /// current instance or an old one, and any unfinished shared work, is a
    /// fail-stop that names each piece: never a claimed join or release.
    #[test]
    fn unconfirmed_cleanup_or_unfinished_work_is_a_fail_stop_naming_each_piece() {
        let stalled = Evidence {
            current: true,
            published: true,
            terminal: None,
            workers: None,
            released: false,
            destroyed: None,
            joined: false,
        };
        let failed_destroy = Evidence {
            current: false,
            workers: Some(Err("worker cleanup exceeded cleanup_ms".into())),
            destroyed: Some(Err("busy: still in use".into())),
            ..left(Leave::Confirmed, None)
        };
        let verdict = report(
            vec![stalled, failed_destroy, left(Leave::Confirmed, None)],
            &["release 0.1.0 load", "discovery pass"],
        )
        .verdict();
        assert_eq!(
            verdict,
            Verdict::FailStop(format!(
                "monitor shutdown unconfirmed: session {}: no terminal evidence, \
                 handles not released, run not returned, not destroyed, thread not joined; \
                 session {}: worker cleanup unconfirmed: worker cleanup exceeded cleanup_ms, \
                 not destroyed: busy: still in use; \
                 release 0.1.0 load unfinished; discovery pass unfinished",
                id(1),
                id(2)
            ))
        );
        assert_eq!(
            report(Vec::new(), &["client supervisor"]).verdict(),
            Verdict::FailStop(
                "monitor shutdown unconfirmed: client supervisor unfinished".to_owned()
            )
        );
    }
}
