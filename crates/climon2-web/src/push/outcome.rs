//! What one send came to (resolution #927, item 32; resolution #1132, item
//! 11; resolution #1134, item 36), and what follows: whether it is tried
//! again, whether it counts, and whether the subscription is over.
use super::{lane::Message, subscriptions::Subscription};
use std::{
    collections::BTreeMap,
    io,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

/// What a send came to.
#[derive(Debug)]
pub(super) enum Outcome {
    /// The push service took it.
    Accepted,
    /// The push service answered that the subscription is there no more
    /// (RFC 8030, section 7.3).
    Gone,
    /// The push service answered that it takes none now (RFC 8030, section
    /// 8.4), or that it cannot serve now.
    AskedToWait,
    /// The push service answered otherwise that it does not take it.
    Refused,
    /// The push service did not answer: it was not reached, or the
    /// connection broke.
    Unreachable,
    /// No answer came in the time that a send has. Whether the push service
    /// has it is not known.
    TooSlow,
    /// The request could not be made, so nothing was sent.
    NotMade(io::Error),
}

impl Outcome {
    /// What the answer `carried` of a push service is.
    pub(super) fn of(carried: io::Result<u16>) -> Self {
        match carried {
            Ok(status) => Self::answered(status),
            Err(error) if error.kind() == io::ErrorKind::TimedOut => Self::TooSlow,
            Err(_) => Self::Unreachable,
        }
    }

    /// What an answer with `status` is.
    fn answered(status: u16) -> Self {
        match status {
            200..=299 => Self::Accepted,
            404 | 410 => Self::Gone,
            429 | 503 => Self::AskedToWait,
            _ => Self::Refused,
        }
    }

    /// It, of a send that was given up when its time was over if it was
    /// `cut`: then that no answer came is the web monitor's own doing.
    pub(super) fn of_a_cut(self, cut: bool) -> Self {
        match self {
            Self::Unreachable if cut => Self::TooSlow,
            outcome => outcome,
        }
    }

    /// Whether its browser may be shown the notification.
    pub(super) fn may_have_arrived(&self) -> bool {
        matches!(self, Self::Accepted | Self::TooSlow)
    }

    pub(super) fn may_be_tried_again(&self) -> bool {
        matches!(self, Self::AskedToWait | Self::Unreachable)
    }

    /// The result a record names.
    fn word(&self) -> &'static str {
        match self {
            Self::Unreachable => "unreachable",
            Self::TooSlow => "too slow",
            Self::NotMade(_) => "not made",
            _ => self.answer(),
        }
    }

    /// The word for what the push service answered.
    fn answer(&self) -> &'static str {
        match self {
            Self::Accepted => "accepted",
            Self::Gone => "gone",
            Self::AskedToWait => "asked to wait",
            _ => "refused",
        }
    }

    /// Why nothing was sent, when the request could not be made.
    fn error(&self) -> Option<&io::Error> {
        match self {
            Self::NotMade(error) => Some(error),
            _ => None,
        }
    }
}

/// How many notifications each paired browser was sent since the web
/// monitor started, by its browser ID (resolution #1132, item 12). The
/// thread that sends counts them, and the web monitor's loop only reads
/// them, for the record of a web view that ended. One number is kept for
/// each browser that was sent one, so no more than were ever paired.
#[derive(Clone, Debug, Default)]
pub(super) struct Sent(Arc<Mutex<BTreeMap<String, u64>>>);

impl Sent {
    /// The numbers. A thread that failed while it held them left them
    /// whole: each change is one addition.
    fn held(&self) -> MutexGuard<'_, BTreeMap<String, u64>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The send to `to` came to `outcome`: one that the push service took
    /// counts, as its record says that it was sent.
    pub(super) fn notes(&self, to: &Subscription, outcome: &Outcome) {
        if let Outcome::Accepted = outcome {
            *self.held().entry(to.browser.browser_id()).or_default() += 1;
        }
    }

    /// How many the browser with the browser ID `browser` was sent.
    pub(super) fn to(&self, browser: &str) -> u64 {
        self.held().get(browser).copied().unwrap_or_default()
    }
}

/// Records the send of `message` to `to` that came to `outcome`: one record,
/// which names the browser, the push host, the kind, the session, the result
/// and how long until it is tried `again`, if it is.
pub(super) fn record(
    to: &Subscription,
    message: &Message,
    outcome: &Outcome,
    again: Option<Duration>,
) {
    let browser = to.browser.browser_id();
    let (host, kind, result) = (to.endpoint.host(), message.kind.word(), outcome.word());
    let session = message.session.as_deref();
    if matches!(outcome, Outcome::Accepted) {
        tracing::info!(browser, host, kind, session, result, "notification sent");
        return;
    }
    let again_ms = again.map(|again| again.as_secs() * 1000);
    let error = outcome.error().map(tracing::field::display);
    tracing::warn!(
        browser,
        host,
        kind,
        session,
        result,
        again_ms,
        error,
        "notification not sent"
    );
}

#[cfg(test)]
mod tests {
    // WPUSH-06 and WLOG-07 of the web monitor acceptance documents. Each
    // expectation is written from those rows, from resolution #927, item 32,
    // and from RFC 8030.
    use super::*;

    /// What came back of a send, the word of its record, whether the browser
    /// may have the notification, and whether it may be tried again.
    #[test]
    fn wpush_06_what_a_push_service_answers_says_what_follows() {
        let error = |kind| Err(io::Error::from(kind));
        let cases: [(io::Result<u16>, &str, [bool; 2]); 18] = [
            (Ok(199), "refused", [false, false]),
            (Ok(200), "accepted", [true, false]),
            (Ok(201), "accepted", [true, false]),
            (Ok(299), "accepted", [true, false]),
            (Ok(300), "refused", [false, false]),
            (Ok(400), "refused", [false, false]),
            (Ok(403), "refused", [false, false]),
            (Ok(404), "gone", [false, false]),
            (Ok(405), "refused", [false, false]),
            (Ok(410), "gone", [false, false]),
            (Ok(413), "refused", [false, false]),
            (Ok(429), "asked to wait", [false, true]),
            (Ok(500), "refused", [false, false]),
            (Ok(502), "refused", [false, false]),
            (Ok(503), "asked to wait", [false, true]),
            (error(io::ErrorKind::TimedOut), "too slow", [true, false]),
            (
                error(io::ErrorKind::ConnectionRefused),
                "unreachable",
                [false, true],
            ),
            (error(io::ErrorKind::Other), "unreachable", [false, true]),
        ];
        for (carried, word, follows) in cases {
            let said = format!("{carried:?}");
            let outcome = Outcome::of(carried);
            assert_eq!(outcome.word(), word, "{said}");
            let found = [outcome.may_have_arrived(), outcome.may_be_tried_again()];
            assert_eq!(found, follows, "{said}");
            assert!(outcome.error().is_none());
        }
        let not_made = Outcome::NotMade(io::Error::other("no random bytes"));
        assert_eq!(not_made.word(), "not made");
        assert_eq!(not_made.error().unwrap().to_string(), "no random bytes");
        assert!(!not_made.may_have_arrived() && !not_made.may_be_tried_again());
    }

    /// A send that was given up when its time was over got no answer in time.
    /// One that was answered all the same is what the answer says.
    #[test]
    fn a_send_that_was_given_up_was_too_slow() {
        assert_eq!(Outcome::Unreachable.of_a_cut(true).word(), "too slow");
        assert_eq!(Outcome::Unreachable.of_a_cut(false).word(), "unreachable");
        assert_eq!(Outcome::Accepted.of_a_cut(true).word(), "accepted");
        assert_eq!(Outcome::AskedToWait.of_a_cut(true).word(), "asked to wait");
    }
}
