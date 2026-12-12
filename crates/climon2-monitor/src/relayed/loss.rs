//! How a link connection's end reaches the session streams it carried
//! (#947). A stream whose link ended before its Stream ended proves
//! nothing of its Leave. When the relay ended the link on purpose, the hub
//! monitor knows why the stream is over, and its terminal evidence carries
//! a mark that tells shutdown its Leave needs no confirmation (owner
//! decision on #947).
use super::LOST;
use climon2_core::{monitor_status, native};
use climon2_embed::instance::{self, Retry, Stop};

/// The error code of a stream whose link the relay ended on purpose
/// before its Stream ended (#947).
pub(crate) const ENDED_BY_RELAY: &str = "ended_by_relay";

/// How a link connection ended, for the streams it carried (#947).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Loss {
    /// Lost, or ended for a reason that says nothing of its streams.
    Lost,
    /// The relay ended it on purpose: its user cut it, forgot this hub
    /// monitor, or paired another in its place (HOME-06). The hub monitor
    /// knows why its streams are over, so their Leave needs no
    /// confirmation (owner decision on #947).
    EndedByRelay,
}

impl Loss {
    /// How a link that ended with `cause` ended for its streams.
    pub(crate) fn of(cause: monitor_status::Cause) -> Self {
        use monitor_status::Cause::{Cut, NotPaired, Replaced};
        if matches!(cause, Cut | NotPaired | Replaced) {
            return Self::EndedByRelay;
        }
        Self::Lost
    }
}

/// Whether `terminal` is that of a stream whose link the relay ended on
/// purpose ([`Loss::EndedByRelay`]).
pub(crate) fn ended_by_relay(terminal: &instance::Terminal) -> bool {
    let error = &terminal.error;
    error.origin == native::ORIGIN_TRANSPORT && error.code == ENDED_BY_RELAY
}

/// A stream whose link ended before its Stream ended, as `loss` says. A
/// lost connection proves nothing of its Leave. One the relay ended on
/// purpose closed in order, its client stopped by the relay: its Leave is
/// unknown too, but marked so that shutdown needs no confirmation of it
/// (#947). Either way the row says the link ended, and its relay's next
/// advertisement, not a retry, opens the next stream.
pub(super) fn lost(generation: u64, loss: Loss) -> Stop {
    let ended = loss == Loss::EndedByRelay;
    let terminal = instance::Terminal {
        failed: (!ended).then(|| LOST.to_owned()),
        leave: instance::Leave::Indeterminate,
        detached: false,
        closed: ended,
        generation,
        error: instance::Error {
            origin: native::ORIGIN_TRANSPORT,
            code: if ended { ENDED_BY_RELAY } else { "" }.to_owned(),
            message: LOST.to_owned(),
        },
    };
    Stop::Terminal(LOST.to_owned(), Retry::None, terminal)
}
