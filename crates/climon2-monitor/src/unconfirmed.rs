//! Input whose arrival the monitor cannot know (#2114): keys or a paste it
//! accepted for a session whose client then ended, or failed them, before
//! it said what became of them. The monitor never sends them again, as they
//! may have arrived; it tells its consumer
//! ([`Event::Unconfirmed`](crate::Event::Unconfirmed)).
use crate::{
    registry::ClientEvent,
    terminal::{Presentation, Request},
};

/// Whether `request` carries what a user typed or pasted. A mouse report
/// does not count: the pointer's next one says more than the lost one did.
pub(crate) fn typed(request: &Request) -> bool {
    matches!(request, Request::Input(..) | Request::Paste(..))
}

/// Whether `presentation` answers typed input with neither its acceptance
/// nor a refusal that settles it: the daemon's, without effect, or one for
/// want of room, which the session's error says.
pub(crate) fn unsettled(presentation: &Presentation) -> bool {
    let Presentation::Answered(request, Err(declined)) = presentation else {
        return false;
    };
    typed(request) && !declined.rejected && !declined.unsent
}

/// Whether `event` is such an answer ([`unsettled`]).
pub(crate) fn reports(event: &ClientEvent) -> bool {
    matches!(event, ClientEvent::Presentation(presentation) if unsettled(presentation))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terminal::{Authority, Declined, Paste};

    const HELD: Authority = Authority {
        generation: 1,
        period: 1,
        restoration: 1,
    };

    fn answered(request: Request, answer: Result<(), Declined>) -> bool {
        unsettled(&Presentation::Answered(request, answer))
    }

    /// #2114 (pure): only typed input that failed some other way than by a
    /// refusal without effect may have arrived unknown. Input there was no
    /// room for never did, whether or not an answer is to come that frees
    /// some (#2244).
    #[test]
    fn only_typed_input_that_failed_is_unsettled() {
        let key = || Request::Input(HELD, b"k".to_vec());
        let lost = || Err(Declined::from("the client is gone"));
        assert!(answered(key(), lost()));
        assert!(answered(Request::Paste(HELD, Paste::end()), lost()));
        assert!(!answered(Request::Pointer(HELD, b"m".to_vec()), lost()));
        assert!(!answered(key(), Ok(())));
        assert!(!answered(key(), Err(Declined::rejected("stale".into()))));
        for never_sent in [
            Declined::full("full".into()),
            Declined::full("full".into()).lasting(),
        ] {
            assert!(!answered(key(), Err(never_sent)), "the error says it");
        }
        assert!(!unsettled(&Presentation::Ended));
        let failed = Presentation::Answered(key(), lost());
        assert!(reports(&ClientEvent::Presentation(failed)));
        assert!(!reports(&ClientEvent::Ended));
    }
}
