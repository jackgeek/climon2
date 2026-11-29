//! What one link did, counted on the hub monitor (#515; resolution #479,
//! R14-15): the streams it opened, those the relay refused for resources
//! or ended for falling behind, and the session streams the relay broke a
//! rule of, each of which is logged.

use climon2_link::{Cause, EndReason, HubRecord, HubStream, RelayStream};

/// What one link did, seen from the hub monitor (R15).
#[derive(Clone, Copy, Default)]
pub(super) struct Counters {
    pub(super) opened: u64,
    pub(super) refused_for_resources: u64,
    pub(super) fell_behind: u64,
    pub(super) violations: u64,
}

impl Counters {
    /// The relay sent `record` on a session stream.
    pub(super) fn heard(&mut self, record: &RelayStream) {
        match record {
            RelayStream::Refused(refused) if refused.cause == Cause::OutOfResources => {
                self.refused_for_resources += 1;
            }
            RelayStream::Ended(ended) if ended.reason == EndReason::FellBehind => {
                self.fell_behind += 1;
            }
            _ => {}
        }
    }

    /// The hub monitor sent `record`.
    pub(super) fn sent(&mut self, record: &HubRecord) {
        self.opened += u64::from(matches!(record.record, HubStream::Open(_)));
    }

    /// The relay the user calls `relay` broke a rule of each of
    /// `streams`: each is logged and counted (R14).
    pub(super) fn violated(&mut self, relay: &str, streams: &[u32]) {
        for stream in streams {
            tracing::info!(relay, stream, "relay broke the rules of a session stream");
            self.violations += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use climon2_link::{OpenStream, StreamEnded, StreamRefused, client::Error};

    fn error() -> Error {
        Error {
            origin: 0,
            code: String::new(),
            message: String::new(),
        }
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

    fn refused(cause: Cause) -> RelayStream {
        RelayStream::Refused(StreamRefused {
            cause,
            error: error(),
        })
    }

    /// LOG-06 (R15): the hub monitor counts the streams it opens, those
    /// the relay refuses for resources or ends for falling behind, and
    /// each stream the relay broke a rule of, which it logs.
    #[test]
    fn log_06_a_links_counters_count_what_crossed_it() {
        let mut counters = Counters::default();
        let open = HubRecord {
            stream: 1,
            record: HubStream::Open(OpenStream {
                session: [1; 16],
                generation: 1,
                credit: 1,
            }),
        };
        counters.sent(&open);
        counters.sent(&open);
        counters.sent(&HubRecord {
            stream: 1,
            record: HubStream::Close,
        });
        // Unequal numbers of each, so counting the wrong ones shows.
        for heard in [
            refused(Cause::OutOfResources),
            refused(Cause::OutOfResources),
            refused(Cause::NotAdvertised),
            ended(EndReason::FellBehind),
            ended(EndReason::ClientEnded),
            ended(EndReason::ClientEnded),
        ] {
            counters.heard(&heard);
        }
        let log = crate::logged::logged(|| counters.violated("buildbox", &[3, 5]));
        assert_eq!(
            (
                counters.opened,
                counters.refused_for_resources,
                counters.fell_behind,
                counters.violations
            ),
            (2, 2, 1, 2)
        );
        assert!(
            log.contains("relay broke the rules of a session stream relay=\"buildbox\" stream=5"),
            "{log}"
        );
    }
}
