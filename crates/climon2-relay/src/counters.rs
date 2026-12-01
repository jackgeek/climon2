//! What one link did, counted on the relay (#479, R11): when the link ends,
//! one summary line gives the streams opened, the streams refused for
//! resources, the streams ended for falling behind, the bytes relayed each
//! way and the protocol violations. The relay's screen shows none of it.
//! Connections that fail before authentication are counted apart, by
//! [`Unauthenticated`] (R8, R12).

use crate::streams::Outbox;
use climon2_link::{
    Cause, EndReason, Ended, Link, Opening, PairingRun, Refused, RelayClose, RelayLink,
    RelayRecord, RelayStream, Time,
};
use std::time::Duration;

/// A link to the hub monitor named `hub`, once it linked, that ended as
/// `link` leaves a line saying why it was lost, as `cause` gives it, when
/// it was.
pub(crate) fn lost_link(hub: Option<&str>, link: &RelayLink, cause: &str) {
    if let (Some(hub), Link::Ended(Ended::Lost)) = (hub, link) {
        tracing::info!(hub, cause, "relay link lost");
    }
}

/// One link's counters.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Counters {
    pub(crate) opened: u64,
    pub(crate) refused_for_resources: u64,
    pub(crate) fell_behind: u64,
    /// Bytes the link sent the hub monitor, and received from it.
    pub(crate) sent: u64,
    pub(crate) received: u64,
    pub(crate) violations: u64,
}

impl Counters {
    /// The relay sent `record` on a session stream.
    fn told(&mut self, record: &RelayStream) {
        match record {
            RelayStream::Opened(_) => self.opened += 1,
            RelayStream::Refused(refused) if refused.cause == Cause::OutOfResources => {
                self.refused_for_resources += 1;
            }
            RelayStream::Ended(ended) if ended.reason == EndReason::FellBehind => {
                self.fell_behind += 1;
            }
            _ => {}
        }
    }

    /// Records the link's summary line, for the hub monitor named `hub`,
    /// once it has ended as `link`: a violation that closed it counts too.
    pub(crate) fn record(mut self, hub: &str, link: &RelayLink) {
        if *link == Link::Ended(Ended::Left(RelayClose::ProtocolViolation)) {
            self.violations += 1;
        }
        tracing::info!(
            hub,
            streams_opened = self.opened,
            streams_refused_for_resources = self.refused_for_resources,
            streams_fell_behind = self.fell_behind,
            bytes_to_hub_monitor = self.sent,
            bytes_from_hub_monitor = self.received,
            violations = self.violations,
            "relay link counters"
        );
    }
}

/// An outbox that counts what passes through it into `counters`.
pub(crate) struct Counted<'a> {
    pub(crate) outbox: &'a mut dyn Outbox,
    pub(crate) counters: &'a mut Counters,
}

impl Outbox for Counted<'_> {
    fn send(&mut self, record: &RelayRecord) -> Result<(), Refused> {
        let sent = self.outbox.send(record);
        if let (Ok(()), RelayRecord::Stream { record, .. }) = (&sent, record) {
            self.counters.told(record);
        }
        sent
    }

    fn room(&self) -> usize {
        self.outbox.room()
    }
}

/// Whether a connection whose opening exchange ended as `opening`, its
/// pairing run as `pairing` and its link as `link`, and which `linked` or
/// not, failed before authentication (R8): it never linked, made no
/// pairing attempt and shared revisions, and no remembered hub monitor
/// proved its key. Such connections are counted, not recorded one by one;
/// failed pairing attempts, refusals of a remembered hub monitor and
/// incompatible dials are recorded on their own.
pub(crate) fn unauthenticated(
    opening: &Opening,
    pairing: &PairingRun,
    link: &RelayLink,
    linked: bool,
) -> bool {
    let attempted = matches!(
        pairing,
        PairingRun::Paired(_) | PairingRun::Failed { counted: true }
    );
    let incompatible = matches!(opening, Opening::Incompatible { .. });
    !(linked || attempted || incompatible || proven(link))
}

/// Whether a link that ended as `link` was a remembered hub monitor's,
/// which proved its key: it was refused for a reason other than "not
/// paired", or closed itself, or was lost once established.
fn proven(link: &RelayLink) -> bool {
    match link {
        Link::Ended(Ended::Left(reason)) => *reason != RelayClose::NotPaired,
        Link::Ended(Ended::Closed(_) | Ended::Lost) => true,
        _ => false,
    }
}

/// How often at most a summary of unauthenticated connections is written.
const SUMMARY_EVERY: Duration = Duration::from_secs(60);
/// How often the relay says it is still running.
const DAILY: Duration = Duration::from_secs(24 * 60 * 60);

/// The connections that failed before authentication, and when the relay
/// last summed them up and last said it is still running.
pub(crate) struct Unauthenticated {
    started: Time,
    /// Since the relay started, and since the last summary.
    total: u64,
    unsummed: u64,
    summed: Option<Time>,
    daily: Time,
}

impl Unauthenticated {
    /// A relay started at `now`.
    pub(crate) fn new(now: Time) -> Self {
        Self {
            started: now,
            total: 0,
            unsummed: 0,
            summed: None,
            daily: now,
        }
    }

    /// How many have failed since the relay started.
    #[cfg(test)]
    pub(crate) fn total(&self) -> u64 {
        self.total
    }

    /// One more failed before authentication, from `from` (R8): recorded
    /// one by one at DEBUG only.
    pub(crate) fn failed(&mut self, from: Option<std::net::SocketAddr>) {
        tracing::debug!(?from, "relay connection failed before authentication");
        self.total += 1;
        self.unsummed += 1;
    }

    /// At `now`, with the links `state`: the summary of those not yet
    /// summed up, at most once a minute (R8), and every 24 hours the
    /// "still running" record, with the uptime, the link state and how
    /// many have failed since the start (R12).
    pub(crate) fn tick(&mut self, now: Time, state: impl FnOnce() -> String) {
        let due = self
            .summed
            .is_none_or(|summed| elapsed(summed, now) >= SUMMARY_EVERY);
        if self.unsummed > 0 && due {
            tracing::info!(
                connections = self.unsummed,
                "relay connections failed before authentication"
            );
            (self.unsummed, self.summed) = (0, Some(now));
        }
        if elapsed(self.daily, now) >= DAILY {
            self.daily = now;
            tracing::info!(
                uptime_seconds = elapsed(self.started, now).as_secs(),
                links = state(),
                unauthenticated_connections = self.total,
                "relay still running"
            );
        }
    }
}

/// How long after `then` `now` is.
fn elapsed(then: Time, now: Time) -> Duration {
    now.elapsed().saturating_sub(then.elapsed())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::logged;
    use climon2_link::{
        HubClose, Introduction, Revisions, StreamEnded, StreamOpened, StreamRefused, client::Error,
    };

    struct Taking(bool);

    impl Outbox for Taking {
        fn send(&mut self, _: &RelayRecord) -> Result<(), Refused> {
            [Err(Refused::Credit), Ok(())][usize::from(self.0)]
        }
    }

    fn on(record: RelayStream) -> RelayRecord {
        RelayRecord::Stream { stream: 1, record }
    }

    fn error() -> Error {
        Error {
            origin: 0,
            code: String::new(),
            message: String::new(),
        }
    }

    fn opened() -> RelayStream {
        RelayStream::Opened(StreamOpened {
            capabilities: Vec::new(),
            controlled: false,
        })
    }

    fn refused(cause: Cause) -> RelayStream {
        RelayStream::Refused(StreamRefused {
            cause,
            error: error(),
        })
    }

    fn ended(reason: EndReason) -> RelayStream {
        RelayStream::Ended(StreamEnded {
            reason,
            workers_cleanup: 0,
            generation: 1,
            client_outcome: 0,
            retry: 0,
            leave: 0,
            attachment_detached: 0,
            connection_closed: 0,
            error: error(),
        })
    }

    /// LOG-05 (R11): what the relay sent is counted, what the link did
    /// not take is not.
    #[test]
    fn log_05_each_stream_opened_refused_for_resources_or_fallen_behind_is_counted() {
        let mut counters = Counters::default();
        let records = [
            opened(),
            opened(),
            refused(Cause::OutOfResources),
            refused(Cause::NotAdvertised),
            refused(Cause::LibraryFailed),
            ended(EndReason::FellBehind),
            ended(EndReason::ClientEnded),
            ended(EndReason::StreamViolation),
        ];
        let mut taking = Taking(true);
        let mut counted = Counted {
            outbox: &mut taking,
            counters: &mut counters,
        };
        for record in records {
            assert_eq!(counted.send(&on(record)), Ok(()));
        }
        let mut full = Taking(false);
        let mut counted = Counted {
            outbox: &mut full,
            counters: &mut counters,
        };
        let refusal = counted.send(&on(opened()));
        assert_eq!(refusal, Err(Refused::Credit));
        let mut busy = crate::streams::turns::Paced::new(&mut full, false);
        let counted = Counted {
            outbox: &mut busy,
            counters: &mut counters,
        };
        assert_eq!(counted.room(), 0, "counting passes the link's room on");
        assert_eq!(
            counters,
            Counters {
                opened: 2,
                refused_for_resources: 1,
                fell_behind: 1,
                ..Counters::default()
            }
        );
    }

    /// LOG-05 (R11): the summary line gives every counter, and a link
    /// the relay closed for a violation counts it.
    #[test]
    fn log_05_an_ended_link_leaves_one_line_of_counters() {
        let counters = Counters {
            opened: 3,
            refused_for_resources: 1,
            fell_behind: 2,
            sent: 4096,
            received: 512,
            violations: 1,
        };
        let line = logged(|| counters.record("laptop", &Link::Ended(Ended::Lost)));
        assert!(
            line.contains(
                "relay link counters hub=\"laptop\" streams_opened=3 \
                 streams_refused_for_resources=1 streams_fell_behind=2 \
                 bytes_to_hub_monitor=4096 bytes_from_hub_monitor=512 violations=1"
            ),
            "{line}"
        );
        let broken = Link::Ended(Ended::Left(RelayClose::ProtocolViolation));
        let line = logged(|| counters.record("laptop", &broken));
        assert!(line.contains("violations=2"), "{line}");
        assert_eq!(line.lines().count(), 1, "{line}");
    }

    /// A lost link leaves a line saying why, once its hub monitor linked;
    /// a link that ended any other way, or never linked, leaves none.
    #[test]
    fn a_lost_link_says_why() {
        let lost = Link::Ended(Ended::Lost);
        let line = logged(|| lost_link(Some("laptop"), &lost, "the other end closed it"));
        assert!(
            line.contains("relay link lost hub=\"laptop\" cause=\"the other end closed it\""),
            "{line}"
        );
        assert_eq!(line.lines().count(), 1, "{line}");
        let closed = Link::Ended(Ended::Closed(HubClose::Stopped));
        assert_eq!(logged(|| lost_link(Some("laptop"), &closed, "why")), "");
        assert_eq!(logged(|| lost_link(None, &lost, "why")), "");
    }

    fn at(seconds: u64) -> Time {
        Time::since_start(Duration::from_secs(seconds))
    }

    fn summaries(log: &str) -> Vec<&str> {
        log.lines()
            .filter(|line| line.contains("failed before authentication connections="))
            .collect()
    }

    /// LOG-04 (R8): each failure is a DEBUG line; their summary comes at
    /// most once a minute, and only when there is one to give.
    #[test]
    fn log_04_unauthenticated_connections_are_summed_up_at_most_once_a_minute() {
        let mut counted = Unauthenticated::new(at(0));
        let log = logged(|| {
            counted.tick(at(1), String::new);
            counted.failed(None);
            counted.failed(None);
            counted.tick(at(2), String::new);
            counted.failed(None);
            counted.tick(at(61), String::new);
            counted.tick(at(62), String::new);
            counted.failed(None);
            counted.tick(at(70), String::new);
        });
        let summed: Vec<_> = summaries(&log)
            .iter()
            .map(|line| line.rsplit(' ').next().unwrap_or_default())
            .collect();
        assert_eq!(summed, ["connections=2", "connections=1"], "{log}");
        assert_eq!(log.matches(" DEBUG ").count(), 4, "{log}");
        let log = logged(|| counted.tick(at(122), String::new));
        assert!(log.contains("connections=1\n"), "{log}");
        let log = logged(|| counted.tick(at(62 + 60), String::new));
        assert!(summaries(&log).is_empty(), "nothing left to sum: {log}");
    }

    /// LOG-05 (R12): every 24 hours, and not before, the relay says it is
    /// still running, with its uptime, its links and the unauthenticated
    /// connections since it started.
    #[test]
    fn log_05_the_relay_says_it_is_still_running_every_24_hours() {
        const DAY: u64 = 86_400;
        let mut counted = Unauthenticated::new(at(100));
        counted.failed(None);
        let state = || "listening".to_owned();
        let quiet = logged(|| counted.tick(at(100 + DAY - 1), state));
        assert!(!quiet.contains("still running"), "{quiet}");
        let log = logged(|| counted.tick(at(100 + DAY), state));
        assert!(
            log.contains(
                "relay still running uptime_seconds=86400 links=\"listening\" \
                 unauthenticated_connections=1"
            ),
            "{log}"
        );
        let again = logged(|| counted.tick(at(100 + 2 * DAY - 1), state));
        assert!(!again.contains("still running"), "{again}");
        let log = logged(|| counted.tick(at(100 + 2 * DAY), state));
        assert!(log.contains("uptime_seconds=172800"), "{log}");
    }

    /// LOG-04 (R8): which connections count as failed before
    /// authentication.
    #[test]
    fn log_04_only_connections_that_proved_nothing_count_as_unauthenticated() {
        let opened = Opening::Failed;
        let pending = PairingRun::Pending;
        let failed = Link::Ended(Ended::Failed);
        let count = |opening: &Opening, pairing: &PairingRun, link: &RelayLink, linked| {
            unauthenticated(opening, pairing, link, linked)
        };
        assert!(
            count(&opened, &pending, &Link::Pending, false),
            "a bad opening"
        );
        assert!(
            count(&opened, &pending, &failed, false),
            "a failed handshake"
        );
        let not_paired = Link::Ended(Ended::Left(RelayClose::NotPaired));
        assert!(
            count(&opened, &pending, &not_paired, false),
            "an unknown key"
        );
        let early = PairingRun::Failed { counted: false };
        assert!(
            count(&opened, &early, &Link::Pending, false),
            "before the share"
        );

        assert!(!count(&opened, &pending, &failed, true), "a link");
        let attempt = PairingRun::Failed { counted: true };
        assert!(
            !count(&opened, &attempt, &Link::Pending, false),
            "an attempt"
        );
        let paired = PairingRun::Paired(Introduction::new([1; 32], "laptop").unwrap());
        assert!(!count(&opened, &paired, &Link::Pending, false), "a pairing");
        let theirs = Revisions::new(&[2]).unwrap();
        let incompatible = Opening::Incompatible { theirs };
        assert!(!count(&incompatible, &pending, &Link::Pending, false));
        for proven in [
            Link::Ended(Ended::Left(RelayClose::Busy)),
            Link::Ended(Ended::Closed(HubClose::Stopped)),
            Link::Ended(Ended::Lost),
        ] {
            assert!(!count(&opened, &pending, &proven, false), "{proven:?}");
        }
    }
}
