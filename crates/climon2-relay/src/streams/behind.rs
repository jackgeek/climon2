//! A stream that falls behind (LIM-11; resolution #412, item 11): when the
//! relay leaves it, what its Stream ended asks of the hub monitor, and what
//! the log says of the Yield that comes first where one is owed (LIM-15).
use climon2_embed::instance::Retry;
use climon2_link::EndReason;
use std::time::Duration;

/// The release constant fraction of the relay's own
/// `deadlines.delivery_stall_ms` a stream may wait for credit before it
/// is left: three quarters, so the relay leaves before the session
/// daemon's own stall deadline would drop its client.
pub(super) fn behind(delivery_stall_ms: u32) -> Duration {
    Duration::from_millis(u64::from(delivery_stall_ms) * 3 / 4)
}

/// The retry a stream that ended for `reason` asks for, when its client's
/// run report says `retry`. The relay shut down the client of a stream
/// that fell behind, and a client shut down asks for no retry; but the
/// session runs on, and the hub monitor's passive retry reopens the
/// stream. So that stream asks for a passive retry, unless its client
/// asked for none for good.
pub(super) fn retried(reason: EndReason, retry: Retry) -> Retry {
    match (reason, retry) {
        (EndReason::FellBehind, Retry::None) => Retry::Passive,
        _ => retry,
    }
}

/// What the relay's log says of a session it yields as it leaves the
/// session's stream, which ends for `reason`: because the stream fell
/// behind (LIM-15, #2127), or else because its link ended (#1312).
pub(super) fn said(reason: Option<EndReason>) -> &'static str {
    match reason {
        Some(EndReason::FellBehind) => "session yielded as its stream fell behind",
        _ => "session yielded as its link ended",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_log_says_why_a_session_was_yielded() {
        let behind = "session yielded as its stream fell behind";
        let ended = "session yielded as its link ended";
        assert_eq!(said(Some(EndReason::FellBehind)), behind);
        assert_eq!(said(Some(EndReason::ClientEnded)), ended);
        assert_eq!(said(None), ended);
    }

    /// LIM-11 (L4): a stream left as fallen behind, whose client was shut
    /// down and so asks for no retry, asks the hub monitor for a passive
    /// one; a client's own passive or permanent retry stands, and a stream
    /// that ended for another reason keeps its client's retry.
    #[test]
    fn lim_11_a_stream_left_as_fallen_behind_asks_for_a_passive_retry() {
        let cases = [
            (EndReason::FellBehind, Retry::None, Retry::Passive),
            (EndReason::FellBehind, Retry::Passive, Retry::Passive),
            (EndReason::FellBehind, Retry::Permanent, Retry::Permanent),
            (EndReason::ClientEnded, Retry::None, Retry::None),
            (EndReason::StreamViolation, Retry::None, Retry::None),
        ];
        for (reason, retry, asked) in cases {
            assert_eq!(retried(reason, retry), asked, "{reason:?} {retry:?}");
        }
    }

    #[test]
    fn a_stream_may_wait_three_quarters_of_the_stall_deadline() {
        assert_eq!(behind(4000), Duration::from_millis(3000));
        assert_eq!(behind(1), Duration::ZERO);
    }
}
