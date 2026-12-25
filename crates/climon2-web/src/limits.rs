//! The limits that the release fixes and the start record holds together,
//! beside those that have a field of their own there (spec #1300, Records;
//! resolution #1134, items 2 and 37). A limit that is fixed in the code
//! joins them here. Those a user can set are in the effective settings
//! ([`crate::settings`]).
use crate::{
    browsers,
    pairing::AWAY_MOST,
    parts,
    passkeys::{self, challenge::GOOD_FOR},
    push::{AGAIN, AT_ONCE, HOLD_SECONDS, MOST, SENT_WITHIN, WAITING_MOST},
    serve::ANSWER_WITHIN,
    socket,
    views::{CLOSE_WITHIN, GRACE, PASTE_MOST, UNACKNOWLEDGED_BYTES_MOST},
};
use serde_json::{Value, json};
use std::time::Duration;

/// Each limit by its name, which says its unit.
pub(crate) fn fixed() -> Value {
    json!({
        "close_ms_most": millis(CLOSE_WITHIN),
        "message_bytes_most": socket::MESSAGE_MOST,
        "notification_hold_seconds_most": HOLD_SECONDS,
        "notification_send_ms_most": millis(SENT_WITHIN),
        "notification_tried_again_ms": AGAIN.map(millis),
        "notifications_a_minute_most": MOST,
        "notifications_at_once_most": AT_ONCE,
        "notifications_waiting_most": WAITING_MOST,
        "paired_browsers_most": browsers::MOST,
        "pairing_away_ms_most": millis(AWAY_MOST),
        "passkey_challenge_ms_most": millis(GOOD_FOR),
        "passkeys_most": passkeys::MOST,
        "paste_bytes_most": PASTE_MOST,
        "session_grace_ms": millis(GRACE),
        "stop_ms_most": millis(ANSWER_WITHIN),
        "unacknowledged_bytes_most": UNACKNOWLEDGED_BYTES_MOST,
        "unacknowledged_parts_most": parts::UNACKNOWLEDGED_MOST,
    })
}

/// `limit` in milliseconds.
fn millis(limit: Duration) -> u64 {
    u64::try_from(limit.as_millis()).unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// M2, M33, M36, M37: the limits, each with the value the resolutions give it.
    #[test]
    fn wlim_08_the_limits_the_release_fixes_are_named_with_their_values() {
        let expected = json!({
            "close_ms_most": 10_000,
            "message_bytes_most": 65_536,
            "notification_hold_seconds_most": 3_600,
            "notification_send_ms_most": 10_000,
            "notification_tried_again_ms": [5_000, 30_000],
            "notifications_a_minute_most": 5,
            "notifications_at_once_most": 4,
            "notifications_waiting_most": 7,
            "paired_browsers_most": 32,
            "pairing_away_ms_most": 300_000,
            "passkey_challenge_ms_most": 120_000,
            "passkeys_most": 32,
            "paste_bytes_most": 1_048_576,
            "session_grace_ms": 15_000,
            "stop_ms_most": 2_000,
            "unacknowledged_bytes_most": 524_288,
            "unacknowledged_parts_most": 8,
        });
        assert_eq!(fixed(), expected);
    }
}
