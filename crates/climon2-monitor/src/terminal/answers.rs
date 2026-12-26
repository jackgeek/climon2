//! What a session terminal makes of the answers to its requests.
use super::{Acquiring, Declined, Failure, Readiness, Request, Terminal, failure::input};

/// What a refusal of `request` for `error` says: refused input how much was
/// not sent, and that the input before it was accepted; a refused paste that
/// it was cut short (owner decision on #111).
fn said(request: &Request, error: String) -> String {
    match request {
        Request::Input(_, unsent) | Request::Pointer(_, unsent) => not_sent(unsent.len(), &error),
        Request::Paste(..) => PASTE_TRUNCATED.to_owned(),
        _ => error,
    }
}

/// How a refusal of `request` is shown: what it [says](said), and for input
/// that it was lost, in the control period it was sent in (#2244).
fn refusal(request: &Request, declined: Declined) -> Failure {
    let why = said(request, declined.why);
    match input(request) {
        Some(authority) => Failure::lost(why, authority),
        None => why.into(),
    }
}

/// What the error slot says of `bytes` of input not sent.
pub(super) fn not_sent(bytes: usize, why: &str) -> String {
    format!("Input not sent ({bytes} bytes; earlier input was accepted): {why}")
}

/// Whether `request`, refused as `declined` says, goes again once an
/// answer frees room (owner decision on #1266): Ready, and the latest
/// Resize, Focus and Set viewing. Input never goes again by itself.
fn waits(request: &Request, declined: &Declined) -> bool {
    let again = matches!(
        request,
        Request::Ready(_) | Request::Resize(..) | Request::Focus(..) | Request::Viewing(..)
    );
    declined.full && again
}

pub(super) const PASTE_TRUNCATED: &str = "Paste truncated";

impl Terminal {
    /// An answer: Ready accepted, or a refusal shown as the error. A
    /// refusal of work under a superseded authority, or of an Acquire the
    /// end of the connection gave up, is expected after a race and not
    /// shown, but for input there was no room for ([`Terminal::loses`]); a
    /// Resize refused so is sent again under the current one. One that
    /// waits for room ([`waits`]) is not shown either. Returns the Ready
    /// that waited, once any answer but a want of room frees some.
    pub(super) fn answered(
        &mut self,
        request: Request,
        answer: Result<(), Declined>,
    ) -> Option<Request> {
        self.full = answer.as_ref().is_err_and(|declined| declined.full);
        self.yield_answered(&request, answer.as_ref().err());
        let refused = answer.as_ref().err();
        let shown = refused.is_some_and(|declined| self.shows(&request, declined));
        self.settled(&request);
        self.superseded(&request, &answer);
        let part = self.part_answered(&request, answer.is_ok());
        match answer {
            Ok(()) => self.accepted(&request),
            Err(declined) if shown => {
                self.unsent |= input(&request).is_some();
                self.error = Some(refusal(&request, declined));
            }
            Err(_) => self.unsent(&request),
        }
        part.or_else(|| self.again())
    }

    /// Whether `request`, refused as `declined` says, is shown as the
    /// error, before it settles anything ([`Terminal::answered`]).
    fn shows(&self, request: &Request, declined: &Declined) -> bool {
        self.loses(request, declined) || self.current(request) && !waits(request, declined)
    }

    /// The Yield that waited for room, once there may be some, or the
    /// control wanted that waited for its answer; otherwise the Ready that
    /// waited for room, for the restoration still applied. None takes
    /// another's place: from the moment a Yield is owed until its answer no
    /// control is held, so no Ready waits, and the control wanted goes with
    /// that very answer.
    fn again(&mut self) -> Option<Request> {
        self.leaves_or_returns().or_else(|| self.readies_again())
    }

    fn readies_again(&mut self) -> Option<Request> {
        let open = !self.full && self.finished.is_none();
        let held = self.held.as_mut().filter(|_| open)?;
        let waited = held.readied(Readiness::Waiting, Readiness::Submitted);
        waited.then_some(Request::Ready(held.authority))
    }

    /// An answered Acquire is no longer awaited, and an answered Focus or
    /// Set viewing lets the next of its kind go.
    fn settled(&mut self, request: &Request) {
        match request {
            Request::Acquire | Request::Retake(_) => self.acquiring = Acquiring::No,
            Request::Focus(..) => self.focused.unanswered = false,
            Request::Viewing(..) => self.viewed.unanswered = false,
            _ => {}
        }
    }

    /// Whether `request`'s authority is the one held; Acquire has none, and
    /// is current unless the end of the connection gave it up.
    fn current(&self, request: &Request) -> bool {
        match *request {
            Request::Acquire => self.acquiring != Acquiring::Abandoned,
            Request::Ready(authority)
            | Request::Resize(authority, _)
            | Request::Input(authority, _)
            | Request::Pointer(authority, _)
            | Request::Paste(authority, _)
            | Request::Focus(authority, _)
            | Request::Viewing(authority, _)
            | Request::Acknowledge(authority) => {
                self.held.is_some_and(|held| held.authority == authority)
            }
            // Its refusal is told to its consumer, never shown here.
            Request::Annotate(_) | Request::PullClipboard | Request::Yield | Request::Retake(_) => {
                false
            }
            // A console without Ctrl+Break refuses it: the key does nothing.
            Request::Break(_) => false,
        }
    }

    /// `request` had no effect, superseded or for want of room: the latest
    /// focus or viewing goes again if it differs from what the daemon was
    /// told before.
    fn unsent(&mut self, request: &Request) {
        match request {
            Request::Focus(..) => self.focused.unsent(),
            Request::Viewing(..) => self.viewed.unsent(),
            other => self.unheld(other),
        }
    }

    /// [`Terminal::unsent`] of a request the control held decides: the
    /// latest size goes again under the current authority, the Ready of the
    /// restoration still applied waits for room, and an Acknowledge a newer
    /// restoration of its control period superseded (a resize brings one)
    /// is owed again.
    fn unheld(&mut self, request: &Request) {
        let Some(held) = self.held.as_mut() else {
            return;
        };
        match request {
            Request::Resize(_, size) => {
                held.resized = held.resized.filter(|latest| latest != size);
            }
            Request::Ready(authority) if held.authority == *authority => {
                held.readied(Readiness::Submitted, Readiness::Waiting);
            }
            Request::Acknowledge(authority) => {
                self.unacknowledged = held.authority.same_period(*authority);
            }
            _ => {}
        }
    }

    /// Ready accepted for the restoration still applied.
    fn accepted(&mut self, request: &Request) {
        if let (Request::Ready(authority), Some(held)) = (request, self.held.as_mut())
            && held.authority == *authority
        {
            held.readied(Readiness::Submitted, Readiness::Accepted);
            held.reach();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{tests::*, *};

    /// Acquiring lasts until the grant or Acquire's answer; a refusal is
    /// shown as the error until the next selection or applied restoration.
    #[test]
    fn acquiring_ends_at_the_grant_or_the_answer_and_errors_are_shown() {
        let mut parser = Parser::new();
        let mut refused = Terminal::new(LIMITS);
        refused.acquire();
        refused.present(
            &mut parser,
            Presentation::Answered(Request::Acquire, Err("unsupported".into())),
        );
        assert_eq!(refused.control(), Control::NotControlling);
        assert_eq!(refused.error(), Some("unsupported"));
        refused.acquire();
        assert_eq!(refused.error(), None);
        refused.present(
            &mut parser,
            Presentation::Answered(Request::Acquire, Ok(())),
        );
        assert_eq!(refused.control(), Control::NotControlling);
        let mut resized = restored(b"x");
        resized.present(
            &mut parser,
            Presentation::Answered(
                Request::Resize(authority(2, 3), TerminalSize { cols: 5, rows: 5 }),
                Err("geometry".into()),
            ),
        );
        assert_eq!(resized.error(), Some("geometry"));
        resized.present(
            &mut parser,
            Presentation::Begin(authority(2, 4), geometry(10, 3)),
        );
        resized.present(&mut parser, Presentation::Complete);
        assert_eq!(resized.error(), None);
    }

    /// REC-02 (pure supplement): work refused as the connection closed is
    /// shown while control lasts; a revocation keeps it, the end of the
    /// connection drops it, leaving the row's diagnostic to say why.
    #[test]
    fn the_end_of_the_connection_ends_its_errors() {
        let mut parser = Parser::new();
        let mut terminal = restored(b"x");
        let closed = "closed: the instance accepts no more requests";
        terminal.present(
            &mut parser,
            Presentation::Answered(Request::Viewing(authority(2, 3), true), Err(closed.into())),
        );
        assert_eq!(terminal.error(), Some(closed));
        terminal.present(&mut parser, Presentation::Revoked(Revocation::Takeover));
        assert_eq!(terminal.error(), Some(closed));
        terminal.present(&mut parser, Presentation::Ended);
        assert_eq!(terminal.error(), None);
    }

    /// SEL-07 and REC-02 (pure supplement): an Acquire the end of the
    /// connection gave up, answered as refused after it because there was
    /// no client left to submit it to, is the loss's symptom too and not
    /// shown, so the row's diagnostic says why. One asked for after the end
    /// and refused is shown, and so is one refused after a revocation alone.
    #[test]
    fn an_acquire_the_end_of_the_connection_gave_up_is_not_refused_as_an_error() {
        let mut parser = Parser::new();
        let not_connected = "the session's client is not connected";
        let refused = |why: &str| Presentation::Answered(Request::Acquire, Err(why.into()));
        let mut ended = Terminal::new(LIMITS);
        ended.acquire();
        ended.present(&mut parser, Presentation::Ended);
        ended.present(&mut parser, refused(not_connected));
        assert_eq!(ended.error(), None);
        ended.acquire();
        ended.present(&mut parser, refused(not_connected));
        assert_eq!(ended.error(), Some(not_connected));

        let mut revoked = Terminal::new(LIMITS);
        revoked.acquire();
        revoked.present(&mut parser, Presentation::Revoked(Revocation::Takeover));
        revoked.present(&mut parser, refused("unsupported"));
        assert_eq!(revoked.error(), Some("unsupported"));
    }

    /// CTL-05 and TRM-04 (pure supplement): Ready or Resize refused under a
    /// restoration since superseded is not an error, and the refused desire
    /// is sent again under the current authority; one refused under the
    /// current authority is shown and not resent.
    #[test]
    fn work_refused_under_a_superseded_restoration_is_not_an_error_and_resize_is_resent() {
        let mut parser = Parser::new();
        let old = authority(2, 3);
        let desire = TerminalSize { cols: 90, rows: 34 };
        let mut terminal = restored(b"x");
        assert_eq!(terminal.resize(desire), Some(Request::Resize(old, desire)));
        let new = authority(2, 4);
        terminal.present(&mut parser, Presentation::Begin(new, geometry(10, 3)));
        assert_eq!(terminal.resize(desire), None);
        for refused in [Request::Ready(old), Request::Resize(old, desire)] {
            terminal.present(
                &mut parser,
                Presentation::Answered(refused, Err("stale".into())),
            );
        }
        assert_eq!(terminal.error(), None);
        assert_eq!(terminal.resize(desire), Some(Request::Resize(new, desire)));
        terminal.present(
            &mut parser,
            Presentation::Answered(Request::Resize(new, desire), Err("invalid".into())),
        );
        assert_eq!(terminal.error(), Some("invalid"));
        assert_eq!(terminal.resize(desire), None);
        terminal.present(&mut parser, Presentation::Revoked(Revocation::Takeover));
        terminal.present(
            &mut parser,
            Presentation::Answered(Request::Resize(new, desire), Err("late".into())),
        );
        assert_eq!(terminal.error(), Some("invalid"));
    }

    /// COM-03 queue-full and COM-04 typed cases (pure supplement): input
    /// refused under the current authority is shown with how many bytes
    /// were not sent, and that the input before them was accepted; input
    /// refused under a superseded authority is not an error.
    #[test]
    fn refused_input_shows_what_was_not_sent() {
        let mut parser = Parser::new();
        let mut terminal = restored(b"x");
        terminal.present(
            &mut parser,
            Presentation::Answered(
                Request::Input(authority(2, 2), b"old".to_vec()),
                Err("stale".into()),
            ),
        );
        assert_eq!(terminal.error(), None);
        terminal.present(
            &mut parser,
            Presentation::Answered(Request::Input(authority(2, 3), b"abc".to_vec()), Ok(())),
        );
        assert_eq!(terminal.error(), None);
        terminal.present(
            &mut parser,
            Presentation::Answered(
                Request::Input(authority(2, 3), b"def".to_vec()),
                Err("full: the request does not fit".into()),
            ),
        );
        assert_eq!(
            terminal.error(),
            Some(
                "Input not sent (3 bytes; earlier input was accepted): full: the request does not fit"
            )
        );
    }

    /// INP-03 and COM-04 (pure supplement; owner decision on #111): a
    /// refused part of a paste under the current authority shows that the
    /// paste was truncated; one refused under a superseded authority is not
    /// an error, and neither is an accepted one.
    #[test]
    fn a_refused_paste_shows_that_it_was_truncated() {
        let mut parser = Parser::new();
        let mut terminal = restored(b"x");
        let part = Paste {
            bracketed: true,
            starts: false,
            bytes: b"rest".to_vec(),
            ends: true,
        };
        for (held, answer) in [
            (authority(2, 2), Err("stale".into())),
            (authority(2, 3), Ok(())),
        ] {
            let refused = Request::Paste(held, part.clone());
            terminal.present(&mut parser, Presentation::Answered(refused, answer));
            assert_eq!(terminal.error(), None);
        }
        let refused = Request::Paste(authority(2, 3), part);
        let answer = Err("full: the request does not fit".into());
        terminal.present(&mut parser, Presentation::Answered(refused, answer));
        assert_eq!(terminal.error(), Some("Paste truncated"));
    }

    /// FOC-01 (pure supplement): with `focus-v1`, Focus is submitted under
    /// the ready restoration's authority for each new desire once the
    /// previous Focus is answered, never twice for the same one; a newly
    /// ready restoration submits the current desire once. Nothing is
    /// submitted before Ready is accepted, without control, once the command
    /// ended, or without `focus-v1`; a refusal under the current authority
    /// is shown, one under a superseded authority is not.
    #[test]
    fn focus_follows_each_new_desire_under_ready_authority_once() {
        let mut parser = Parser::new();
        let held = authority(2, 3);
        let mut terminal = restored(b"x");
        terminal.present(&mut parser, Presentation::Focusable);
        assert_eq!(terminal.focus(true), None);
        terminal.present(
            &mut parser,
            Presentation::Answered(Request::Ready(held), Ok(())),
        );
        assert_eq!(terminal.focus(true), Some(Request::Focus(held, true)));
        assert_eq!(terminal.focus(true), None);
        terminal.present(
            &mut parser,
            Presentation::Answered(Request::Focus(held, true), Ok(())),
        );
        assert_eq!(terminal.focus(true), None);
        assert_eq!(terminal.focus(false), Some(Request::Focus(held, false)));
        assert_eq!(terminal.focus(false), None);
        let refused = |request, error: &str| Presentation::Answered(request, Err(error.into()));
        terminal.present(
            &mut parser,
            refused(Request::Focus(authority(2, 2), true), "stale"),
        );
        assert_eq!(terminal.error(), None);
        terminal.present(&mut parser, refused(Request::Focus(held, false), "refused"));
        assert_eq!(terminal.error(), Some("refused"));
        let newer = authority(2, 4);
        terminal.present(&mut parser, Presentation::Begin(newer, geometry(10, 3)));
        assert_eq!(terminal.focus(false), None);
        terminal.present(&mut parser, Presentation::Complete);
        terminal.present(
            &mut parser,
            Presentation::Answered(Request::Ready(newer), Ok(())),
        );
        assert_eq!(terminal.focus(false), Some(Request::Focus(newer, false)));
        assert_eq!(terminal.focus(false), None);
        terminal.present(&mut parser, Presentation::Final);
        assert_eq!(terminal.focus(true), None);
        let mut unsupported = restored(b"x");
        unsupported.present(
            &mut parser,
            Presentation::Answered(Request::Ready(held), Ok(())),
        );
        assert_eq!(unsupported.focus(true), None);
    }

    /// FOC-01 and STA-08 (pure supplement, #114): with `status-v1`, Set
    /// viewing is submitted under the current authority on each change
    /// once the previous one is answered, never twice for the same value. A
    /// control period starts not viewing, so nothing is sent for false until
    /// true was; a new restoration keeps the value reported, a refusal under
    /// a superseded authority sends the current value again, and a refusal
    /// under the current one is shown. Nothing is submitted without
    /// `status-v1` (which ends with the client), without control or once the
    /// command ended. An Acknowledge's refusal shows as any other.
    #[test]
    fn viewing_is_reported_on_each_change_within_a_control_period() {
        let mut parser = Parser::new();
        let held = authority(2, 3);
        let mut terminal = restored(b"x");
        let ready = |held| Presentation::Answered(Request::Ready(held), Ok(()));
        terminal.present(&mut parser, ready(held));
        assert_eq!(terminal.viewing(true), None);
        terminal.present(&mut parser, Presentation::Viewable);
        assert_eq!(terminal.viewing(false), None);
        assert_eq!(terminal.viewing(true), Some(Request::Viewing(held, true)));
        assert_eq!(terminal.viewing(true), None);
        let accepted = |request| Presentation::Answered(request, Ok(()));
        terminal.present(&mut parser, accepted(Request::Viewing(held, true)));
        assert_eq!(terminal.viewing(true), None);
        let newer = authority(2, 4);
        terminal.present(&mut parser, Presentation::Begin(newer, geometry(10, 3)));
        assert_eq!(terminal.viewing(true), None);
        assert_eq!(
            terminal.viewing(false),
            Some(Request::Viewing(newer, false))
        );
        assert_eq!(terminal.viewing(false), None);
        terminal.present(&mut parser, accepted(Request::Viewing(newer, false)));
        terminal.present(&mut parser, Presentation::Complete);
        terminal.present(&mut parser, ready(newer));
        assert_eq!(terminal.viewing(true), Some(Request::Viewing(newer, true)));
        let refused = |request, error: &str| Presentation::Answered(request, Err(error.into()));
        terminal.present(&mut parser, refused(Request::Viewing(held, true), "stale"));
        assert_eq!(terminal.error(), None);
        assert_eq!(terminal.viewing(true), Some(Request::Viewing(newer, true)));
        assert_eq!(terminal.viewing(true), None);
        terminal.present(
            &mut parser,
            refused(Request::Acknowledge(newer), "not viewing"),
        );
        assert_eq!(terminal.error(), Some("not viewing"));
        assert!(!terminal.take_unacknowledged());
        terminal.present(&mut parser, accepted(Request::Viewing(newer, true)));
        let next = authority(3, 1);
        terminal.present(&mut parser, Presentation::Granted(next, geometry(10, 3)));
        assert_eq!(terminal.viewing(false), None);
        assert_eq!(terminal.viewing(true), Some(Request::Viewing(next, true)));
        terminal.present(&mut parser, Presentation::Final);
        assert_eq!(terminal.viewing(false), None);
        let mut ended = restored(b"x");
        ended.present(&mut parser, Presentation::Viewable);
        ended.present(&mut parser, Presentation::Revoked(Revocation::Takeover));
        assert_eq!(ended.viewing(true), None);
        ended.present(&mut parser, Presentation::Granted(next, geometry(10, 3)));
        assert_eq!(ended.viewing(true), Some(Request::Viewing(next, true)));
        ended.present(&mut parser, Presentation::Ended);
        ended.present(&mut parser, Presentation::Granted(next, geometry(10, 3)));
        assert_eq!(ended.viewing(true), None);
    }

    /// STA-08 (pure supplement, #114): an Acknowledge refused because a newer
    /// restoration of its control period superseded it, as a resize brings,
    /// is owed again, once; one refused under an earlier control period, or
    /// once control ended, or accepted, is not.
    #[test]
    fn an_acknowledge_a_newer_restoration_superseded_is_owed_again() {
        let mut parser = Parser::new();
        let held = authority(2, 3);
        let mut terminal = restored(b"x");
        let answered = |held, answer| Presentation::Answered(Request::Acknowledge(held), answer);
        terminal.present(&mut parser, answered(held, Ok(())));
        assert!(!terminal.take_unacknowledged());
        let newer = authority(2, 4);
        terminal.present(&mut parser, Presentation::Begin(newer, geometry(10, 3)));
        terminal.present(&mut parser, answered(held, Err("stale".into())));
        assert_eq!(terminal.error(), None);
        assert!(terminal.take_unacknowledged());
        assert!(!terminal.take_unacknowledged());
        terminal.present(&mut parser, answered(authority(1, 9), Err("stale".into())));
        assert!(!terminal.take_unacknowledged());
        terminal.present(&mut parser, Presentation::Revoked(Revocation::Takeover));
        terminal.present(&mut parser, answered(newer, Err("stale".into())));
        assert!(!terminal.take_unacknowledged());
    }

    /// INP-04 (pure supplement; owner decision on #111): a bracketed paste
    /// cut short by a target change that keeps admission owes its
    /// application the end marker, once: at once while its restoration is
    /// still ready; after a new restoration of the same control period,
    /// under that restoration once it is ready; never once the period
    /// ended, revoked, even if control comes back.
    #[test]
    fn a_cut_paste_owes_its_end_marker_under_the_current_authority() {
        let mut parser = Parser::new();
        let end = |held| Some(Request::Paste(held, Paste::end()));
        let held = authority(2, 3);
        let mut terminal = restored(b"x");
        let ready = |held| Presentation::Answered(Request::Ready(held), Ok(()));
        terminal.present(&mut parser, ready(held));
        assert_eq!(terminal.paste_end(), None);
        terminal.cut_paste(held);
        assert_eq!(terminal.paste_end(), end(held));
        assert_eq!(terminal.paste_end(), None);
        terminal.cut_paste(held);
        let newer = authority(2, 4);
        terminal.present(&mut parser, Presentation::Begin(newer, geometry(10, 3)));
        assert_eq!(terminal.paste_end(), None);
        terminal.present(&mut parser, Presentation::Complete);
        assert_eq!(terminal.paste_end(), None);
        terminal.present(&mut parser, ready(newer));
        assert_eq!(terminal.paste_end(), end(newer));
        assert_eq!(terminal.paste_end(), None);
        terminal.cut_paste(newer);
        terminal.present(&mut parser, Presentation::Revoked(Revocation::Takeover));
        assert_eq!(terminal.paste_end(), None);
        ready_under(&mut terminal, &mut parser, authority(3, 1));
        assert_eq!(terminal.paste_end(), None);
    }

    /// Grants `held` with an applied restoration whose Ready was accepted.
    fn ready_under(terminal: &mut Terminal, parser: &mut Parser, held: Authority) {
        terminal.present(parser, Presentation::Granted(held, geometry(10, 3)));
        terminal.present(parser, Presentation::Begin(held, geometry(10, 3)));
        terminal.present(parser, Presentation::Complete);
        terminal.present(parser, Presentation::Answered(Request::Ready(held), Ok(())));
    }

    /// FOC-01 and STA-08 (pure supplement; owner decision on #114, 2026-11-17):
    /// while a Focus or Set viewing is unanswered, no other of its kind is
    /// submitted, however often the desire changes; its answer, accepted or
    /// refused, lets the latest desire go once, and nothing when that is
    /// what was last submitted. Each kind waits only for its own answer.
    #[test]
    fn focus_and_viewing_wait_for_their_answers_and_then_send_the_latest_desire() {
        let mut parser = Parser::new();
        let held = authority(2, 3);
        let mut terminal = restored(b"x");
        terminal.present(&mut parser, Presentation::Focusable);
        terminal.present(&mut parser, Presentation::Viewable);
        let answered = |request, answer| Presentation::Answered(request, answer);
        terminal.present(&mut parser, answered(Request::Ready(held), Ok(())));
        assert_eq!(terminal.focus(true), Some(Request::Focus(held, true)));
        assert_eq!(terminal.viewing(true), Some(Request::Viewing(held, true)));
        for desired in [false, true, false, true, false] {
            assert_eq!(terminal.focus(desired), None, "focus {desired} waits");
            assert_eq!(terminal.viewing(desired), None, "viewing {desired} waits");
        }
        terminal.present(&mut parser, answered(Request::Focus(held, true), Ok(())));
        assert_eq!(
            terminal.viewing(false),
            None,
            "Focus's answer is not viewing's"
        );
        assert_eq!(terminal.focus(false), Some(Request::Focus(held, false)));
        assert_eq!(terminal.focus(true), None);
        terminal.present(&mut parser, answered(Request::Viewing(held, true), Ok(())));
        assert_eq!(
            terminal.focus(true),
            None,
            "viewing's answer is not Focus's"
        );
        assert_eq!(terminal.viewing(true), None, "true was last submitted");
        assert_eq!(terminal.viewing(false), Some(Request::Viewing(held, false)));
        let refused = Err("refused".into());
        terminal.present(&mut parser, answered(Request::Focus(held, false), refused));
        assert_eq!(terminal.error(), Some("refused"));
        assert_eq!(terminal.focus(false), None, "false was last submitted");
        assert_eq!(terminal.focus(true), Some(Request::Focus(held, true)));
    }

    /// STA-08 (pure supplement; owner decision on #114, 2026-11-17): an
    /// Acknowledge may follow only once Set viewing true was submitted in
    /// the held control period, answered or not: not while the latest
    /// submitted is false or waits behind an unanswered report, nor after
    /// another period's or without control. A client without `status-v1`
    /// reports no viewing, so nothing holds its Acknowledge back.
    #[test]
    fn an_acknowledge_follows_only_viewing_true_submitted_in_the_period() {
        let mut parser = Parser::new();
        let held = authority(2, 3);
        let mut terminal = restored(b"x");
        let answered = |request| Presentation::Answered(request, Ok(()));
        terminal.present(&mut parser, answered(Request::Ready(held)));
        assert!(terminal.viewing_reported(), "no status-v1");
        terminal.present(&mut parser, Presentation::Viewable);
        assert!(!terminal.viewing_reported(), "nothing submitted yet");
        assert_eq!(terminal.viewing(true), Some(Request::Viewing(held, true)));
        assert!(terminal.viewing_reported(), "submitted, not yet answered");
        terminal.present(&mut parser, answered(Request::Viewing(held, true)));
        assert_eq!(terminal.viewing(false), Some(Request::Viewing(held, false)));
        assert!(!terminal.viewing_reported());
        assert_eq!(terminal.viewing(true), None, "waits for false's answer");
        assert!(!terminal.viewing_reported(), "true not yet submitted");
        terminal.present(&mut parser, answered(Request::Viewing(held, false)));
        assert_eq!(terminal.viewing(true), Some(Request::Viewing(held, true)));
        assert!(terminal.viewing_reported());
        let newer = authority(2, 4);
        terminal.present(&mut parser, Presentation::Begin(newer, geometry(10, 3)));
        assert!(terminal.viewing_reported(), "a new restoration keeps it");
        terminal.present(
            &mut parser,
            Presentation::Granted(authority(3, 1), geometry(10, 3)),
        );
        assert!(!terminal.viewing_reported(), "another period's");
        terminal.present(&mut parser, Presentation::Revoked(Revocation::Takeover));
        assert!(!terminal.viewing_reported(), "no control");
    }

    /// FOC-01 and STA-08 (pure supplement; owner decision on #114,
    /// 2026-11-17): a revocation leaves the connection, so an unanswered
    /// Focus or Set viewing is still awaited under the next grant; once the
    /// client ended its answers never come, and the next client's are not
    /// held back by them.
    #[test]
    fn only_the_end_of_the_client_forgets_unanswered_focus_and_viewing() {
        let mut parser = Parser::new();
        let held = authority(2, 3);
        let mut terminal = restored(b"x");
        terminal.present(&mut parser, Presentation::Focusable);
        terminal.present(&mut parser, Presentation::Viewable);
        let answered = |request, answer| Presentation::Answered(request, answer);
        terminal.present(&mut parser, answered(Request::Ready(held), Ok(())));
        assert_eq!(terminal.focus(true), Some(Request::Focus(held, true)));
        assert_eq!(terminal.viewing(true), Some(Request::Viewing(held, true)));
        terminal.present(&mut parser, Presentation::Revoked(Revocation::Takeover));
        let again = authority(3, 1);
        ready_under(&mut terminal, &mut parser, again);
        assert_eq!(terminal.focus(true), None);
        assert_eq!(terminal.viewing(true), None);
        let stale = || Err("stale".into());
        terminal.present(&mut parser, answered(Request::Focus(held, true), stale()));
        terminal.present(&mut parser, answered(Request::Viewing(held, true), stale()));
        assert_eq!(terminal.error(), None);
        assert_eq!(terminal.focus(true), Some(Request::Focus(again, true)));
        assert_eq!(terminal.viewing(true), Some(Request::Viewing(again, true)));
        terminal.present(&mut parser, Presentation::Ended);
        terminal.present(&mut parser, Presentation::Focusable);
        terminal.present(&mut parser, Presentation::Viewable);
        let later = authority(4, 1);
        ready_under(&mut terminal, &mut parser, later);
        assert_eq!(terminal.focus(true), Some(Request::Focus(later, true)));
        assert_eq!(terminal.viewing(true), Some(Request::Viewing(later, true)));
    }

    /// FOC-02 (pure supplement): `focus-v1` lasts while the client does:
    /// after revocation, the next grant's ready restoration is still sent
    /// Focus; once the client ended, a later grant is not.
    #[test]
    fn focus_support_lasts_until_the_client_ends() {
        let mut parser = Parser::new();
        let mut terminal = Terminal::new(LIMITS);
        terminal.present(&mut parser, Presentation::Focusable);
        terminal.present(&mut parser, Presentation::Revoked(Revocation::Takeover));
        assert_eq!(terminal.focus(true), None);
        let again = authority(3, 1);
        ready_under(&mut terminal, &mut parser, again);
        assert_eq!(terminal.focus(true), Some(Request::Focus(again, true)));
        terminal.present(&mut parser, Presentation::Ended);
        let later = authority(4, 1);
        ready_under(&mut terminal, &mut parser, later);
        assert_eq!(terminal.focus(true), None);
    }

    /// The top row names each control as #108 shows it.
    #[test]
    fn each_control_has_its_label() {
        let labels = [
            Control::Acquiring,
            Control::Restoring,
            Control::Controlling,
            Control::NotControlling,
            Control::Ended,
        ]
        .map(Control::label);
        assert_eq!(
            labels,
            [
                "Acquiring",
                "Restoring",
                "Controlling",
                "Not controlling",
                "Ended"
            ]
        );
    }

    mod waiting {
        //! Tests of what waits for room in the client library (#1266): the Ready,
        //! Resize, Focus and Set viewing it refused while its operations were full.
        use super::*;

        const SMALL: TerminalSize = TerminalSize { cols: 80, rows: 23 };
        const LARGE: TerminalSize = TerminalSize {
            cols: 120,
            rows: 40,
        };

        /// What `terminal` submits once it hears that `request` was answered.
        fn hears(
            terminal: &mut Terminal,
            request: Request,
            answer: Result<(), Declined>,
        ) -> Option<Request> {
            let answered = Presentation::Answered(request, answer);
            terminal.present(&mut Parser::new(), answered)
        }

        fn full() -> Result<(), Declined> {
            Err(Declined::full("queue_full: no room".to_owned()))
        }

        /// Another request's answer, which frees room.
        fn freed(terminal: &mut Terminal) -> Option<Request> {
            let input = Request::Input(authority(2, 3), b"x".to_vec());
            hears(terminal, input, Ok(()))
        }

        /// A terminal controlling under `authority(2, 3)`, its client with
        /// `focus-v1` and `status-v1`.
        fn controlling() -> Terminal {
            let mut terminal = restored(b"x");
            for support in [Presentation::Focusable, Presentation::Viewable] {
                terminal.present(&mut Parser::new(), support);
            }
            let ready = Request::Ready(authority(2, 3));
            assert_eq!(hears(&mut terminal, ready, Ok(())), None);
            terminal
        }

        /// CTL-05: a Ready refused for want of room is no error and goes again
        /// once an answer frees room, once, however many more are heard; a refusal
        /// for want of room frees none, and any other answer does, also a refusal
        /// and a save's. Refused again, it waits again.
        #[test]
        fn a_ready_waits_for_room_and_goes_again_once() {
            let held = authority(2, 3);
            let ready = || Request::Ready(held);
            let mut terminal = restored(b"x");
            assert_eq!(hears(&mut terminal, ready(), full()), None);
            assert_eq!(terminal.error(), None);
            assert_eq!(terminal.control(), Control::Restoring);
            let input = Request::Input(held, b"y".to_vec());
            assert_eq!(hears(&mut terminal, input, full()), None);
            assert_eq!(freed(&mut terminal), Some(ready()));
            assert_eq!(freed(&mut terminal), None, "submitted, not yet answered");
            assert_eq!(hears(&mut terminal, ready(), full()), None);
            let change = climon2_core::wire::Change::new(None, Some(None), None).unwrap();
            let saved = hears(&mut terminal, Request::Annotate(change), Ok(()));
            assert_eq!(saved, Some(ready()));
            assert_eq!(hears(&mut terminal, ready(), full()), None);
            let stale = Request::Resize(authority(2, 2), SMALL);
            assert_eq!(
                hears(&mut terminal, stale, Err("stale".into())),
                Some(ready())
            );
            assert_eq!(hears(&mut terminal, ready(), Ok(())), None);
            assert_eq!(terminal.control(), Control::Controlling);
            assert_eq!(freed(&mut terminal), None);
        }

        /// A refused save of a session's details is told to whoever asked
        /// for it, never shown as the terminal's error.
        #[test]
        fn a_refused_save_is_not_shown_as_the_terminals_error() {
            let mut terminal = controlling();
            let change = climon2_core::wire::Change::new(None, Some(None), None).unwrap();
            let refused = Err("unknown_session: gone".into());
            assert_eq!(
                hears(&mut terminal, Request::Annotate(change), refused),
                None
            );
            assert_eq!(terminal.error(), None);
        }

        /// CTL-05: a Ready waits only for the restoration it was for: none goes
        /// once a newer one is staged, whose own Ready follows it, once control is
        /// revoked or granted anew, once the command ended or once the client did.
        #[test]
        fn a_waiting_ready_goes_with_the_restoration_it_was_for() {
            let mut parser = Parser::new();
            let newer = authority(2, 4);
            let over = [
                Presentation::Begin(newer, geometry(10, 3)),
                Presentation::Revoked(Revocation::Takeover),
                Presentation::Granted(authority(3, 1), geometry(10, 3)),
                Presentation::Final,
                Presentation::Ended,
            ];
            for end in over {
                let mut terminal = restored(b"x");
                hears(&mut terminal, Request::Ready(authority(2, 3)), full());
                assert_eq!(terminal.present(&mut parser, end.clone()), None);
                assert_eq!(freed(&mut terminal), None, "{end:?}");
            }
            let mut terminal = restored(b"x");
            terminal.present(&mut parser, Presentation::Begin(newer, geometry(10, 3)));
            let ready = terminal.present(&mut parser, Presentation::Complete);
            assert_eq!(ready, Some(Request::Ready(newer)));
            hears(&mut terminal, Request::Ready(authority(2, 3)), full());
            assert_eq!(freed(&mut terminal), None, "the newer one is submitted");
        }

        /// CTL-05: a Resize refused for want of room is no error and goes again
        /// once an answer frees room, as the desire is then and under the authority
        /// held then; a size refused after a newer one was sent does not.
        #[test]
        fn a_resize_waits_for_room_and_goes_as_the_latest_size() {
            let held = authority(2, 3);
            let resize = |size| Request::Resize(held, size);
            let mut terminal = controlling();
            assert_eq!(terminal.resize(SMALL), Some(resize(SMALL)));
            hears(&mut terminal, resize(SMALL), full());
            assert_eq!(terminal.error(), None);
            assert_eq!(terminal.resize(SMALL), None);
            assert_eq!(terminal.resize(LARGE), None, "no room for a newer one");
            freed(&mut terminal);
            assert_eq!(terminal.resize(LARGE), Some(resize(LARGE)));
            assert_eq!(terminal.resize(LARGE), None);
            hears(&mut terminal, resize(SMALL), full());
            freed(&mut terminal);
            assert_eq!(terminal.resize(LARGE), None, "the newer one was sent");

            hears(&mut terminal, resize(LARGE), full());
            let newer = authority(2, 4);
            let begin = Presentation::Begin(newer, geometry(10, 3));
            terminal.present(&mut Parser::new(), begin);
            freed(&mut terminal);
            assert_eq!(terminal.resize(LARGE), Some(Request::Resize(newer, LARGE)));
            hears(&mut terminal, Request::Resize(newer, LARGE), full());
            let revoked = Presentation::Revoked(Revocation::Takeover);
            terminal.present(&mut Parser::new(), revoked);
            freed(&mut terminal);
            assert_eq!(terminal.resize(LARGE), None, "no control");
        }

        /// FOC-01: a Focus refused for want of room is no error and goes again once
        /// an answer frees room, as the desire is then: not at all when that is
        /// what the application was told before.
        #[test]
        fn a_focus_waits_for_room_and_goes_if_it_still_differs() {
            let focus = |focused| Request::Focus(authority(2, 3), focused);
            let mut terminal = controlling();
            assert_eq!(terminal.focus(true), Some(focus(true)));
            hears(&mut terminal, focus(true), full());
            assert_eq!(terminal.error(), None);
            assert_eq!(terminal.focus(true), None);
            freed(&mut terminal);
            assert_eq!(terminal.focus(true), Some(focus(true)));
            hears(&mut terminal, focus(true), Ok(()));
            assert_eq!(terminal.focus(false), Some(focus(false)));
            hears(&mut terminal, focus(false), full());
            freed(&mut terminal);
            assert_eq!(terminal.focus(true), None, "told before");
            assert_eq!(terminal.focus(false), Some(focus(false)));
        }

        /// STA-08: so does a Set viewing, and until it goes no Acknowledge may
        /// follow it. One that a newer restoration superseded goes again in the
        /// same way, as false too.
        #[test]
        fn a_set_viewing_waits_for_room_and_goes_if_it_still_differs() {
            let held = authority(2, 3);
            let mut terminal = controlling();
            assert_eq!(terminal.viewing(true), Some(Request::Viewing(held, true)));
            hears(&mut terminal, Request::Viewing(held, true), full());
            assert_eq!(terminal.error(), None);
            assert!(!terminal.viewing_reported());
            assert_eq!(terminal.viewing(true), None);
            freed(&mut terminal);
            assert_eq!(terminal.viewing(false), None, "never told otherwise");
            assert_eq!(terminal.viewing(true), Some(Request::Viewing(held, true)));
            hears(&mut terminal, Request::Viewing(held, true), Ok(()));
            assert_eq!(terminal.viewing(false), Some(Request::Viewing(held, false)));
            hears(&mut terminal, Request::Viewing(held, false), full());
            freed(&mut terminal);
            assert_eq!(terminal.viewing(false), Some(Request::Viewing(held, false)));
            let newer = authority(2, 4);
            let begin = Presentation::Begin(newer, geometry(10, 3));
            terminal.present(&mut Parser::new(), begin);
            let stale = Err("stale".into());
            hears(&mut terminal, Request::Viewing(held, false), stale);
            let again = Some(Request::Viewing(newer, false));
            assert_eq!(terminal.viewing(false), again);
        }

        /// LIM-02: only the four wait. An Acknowledge or Acquire without room is
        /// shown, and one of the four refused for another reason is too.
        #[test]
        fn only_a_want_of_room_for_one_of_the_four_waits() {
            let held = authority(2, 3);
            for request in [Request::Acknowledge(held), Request::Acquire] {
                let mut terminal = controlling();
                hears(&mut terminal, request, full());
                assert_eq!(terminal.error(), Some("queue_full: no room"));
            }
            let mut terminal = controlling();
            assert!(terminal.resize(SMALL).is_some());
            let refused = Err("geometry".into());
            hears(&mut terminal, Request::Resize(held, SMALL), refused);
            assert_eq!(terminal.error(), Some("geometry"));
            freed(&mut terminal);
            assert_eq!(terminal.resize(SMALL), None, "refused for good");
        }

        /// REC-02: the end of the client ends the wait, as its answers never come:
        /// the next one's first requests go at once.
        #[test]
        fn the_end_of_the_client_ends_the_wait_for_room() {
            let mut parser = Parser::new();
            let mut terminal = controlling();
            assert!(terminal.resize(SMALL).is_some());
            hears(
                &mut terminal,
                Request::Resize(authority(2, 3), SMALL),
                full(),
            );
            terminal.present(&mut parser, Presentation::Ended);
            let next = authority(3, 1);
            terminal.present(&mut parser, Presentation::Granted(next, geometry(10, 3)));
            assert_eq!(terminal.resize(SMALL), Some(Request::Resize(next, SMALL)));
            let mut unselected = Terminal::new(LIMITS);
            assert_eq!(freed(&mut unselected), None);
        }
    }
}
