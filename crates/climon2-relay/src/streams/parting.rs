//! How a stream's client parts from its session when the relay leaves
//! its stream, because its link ends (#1312; ADR 0019) or the stream fell
//! behind (#2127): pure. A client that controls its session, or may be
//! about to, yields it first, so that the session daemon promotes nobody
//! and the control period the hub monitor held stays the latest. The
//! client leaves once its Yield is answered, or once the answer has taken
//! as long as the relay's own `deadlines.operation_ms` allows a command.
//!
//! Only a stream of a link that has the `yield-v1` link capability in use,
//! whose monitor Open selected the `yield-v1` family, yields. Any other
//! leaves at once, as every stream did before.
use climon2_link::client::{self, Answer, Arguments, Data, Event, Request};
use std::time::{Duration, Instant};

/// What one stream has carried that decides how its client parts.
#[derive(Debug, Default)]
pub(super) struct Parting {
    /// The answer to the client's Open selected the `yield-v1` family.
    selected: bool,
    /// The greatest ID of a request the library accepted on the stream.
    last: u64,
    /// The latest Take control or Retake the library accepted, until it
    /// is answered: the client may come to control its session.
    taking: Option<u64>,
    /// A Take control or a Retake was answered with a grant, and neither
    /// a Yield's answer nor a revocation has come since: the client
    /// controls its session, whether or not the grant's own record has
    /// been delivered yet.
    granted: bool,
    /// The relay's own Yield, until it is answered or given up.
    asked: Option<Asked>,
}

/// The relay's own Yield: its ID, and since when its answer is awaited,
/// once the stream has been served.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Asked {
    id: u64,
    since: Option<Instant>,
}

impl Parting {
    /// The library accepted `request` from the hub monitor.
    pub(super) fn accepted(&mut self, request: &Request) {
        self.last = self.last.max(request.id);
        if matches!(
            request.arguments,
            Arguments::TakeControl(_) | Arguments::Retake(_)
        ) {
            self.taking = Some(request.id);
        }
    }

    /// The client delivered `event`. Whether it answers the relay's own
    /// Yield: the client then leaves.
    pub(super) fn heard(&mut self, event: &Event) -> bool {
        let Data::Response(response) = &event.data else {
            self.granted &= !matches!(event.data, Data::Revoked(_));
            return false;
        };
        if let Answer::Opened(opened) = &response.answer {
            self.selected = opened.selected.iter().any(|token| token == client::YIELD);
        }
        self.taking.take_if(|id| *id == response.request_id);
        match response.answer {
            Answer::Acquired(_) | Answer::Retaken(_) => self.granted = true,
            Answer::Yielded(_) => self.granted = false,
            _ => {}
        }
        let answered = |asked: &mut Asked| asked.id == response.request_id;
        self.asked.take_if(answered).is_some()
    }

    /// The ID of the Yield a client parts with when the relay leaves its
    /// stream, if it yields first: on a link that `carries` the capability, when its
    /// Open selected the family and it `controls` its session, was
    /// answered a grant it has not lost since, or awaits the answer to a
    /// Take control or a Retake. The ID is the one after
    /// the greatest the library accepted, as request IDs only grow; none
    /// when there is no such ID.
    pub(super) fn owed(&self, carries: bool, controls: bool) -> Option<u64> {
        let may = controls || self.granted || self.taking.is_some();
        let yields = carries && self.selected && may;
        self.last.checked_add(1).filter(|_| yields)
    }

    /// The library accepted the relay's own Yield as request `id`.
    pub(super) fn asked(&mut self, id: u64) {
        self.asked = Some(Asked { id, since: None });
    }

    /// Whether the relay's own Yield still awaits its answer.
    pub(super) fn waits(&self) -> bool {
        self.asked.is_some()
    }

    /// Whether the relay's own Yield has gone unanswered for `limit` by
    /// `now`, counted from the first time this is asked: the client then
    /// leaves without its answer, and this says so once.
    pub(super) fn overdue(&mut self, now: Instant, limit: Duration) -> bool {
        let Some(asked) = self.asked.as_mut() else {
            return false;
        };
        let since = *asked.since.get_or_insert(now);
        let overdue = now.saturating_duration_since(since) >= limit;
        if overdue {
            self.asked = None;
        }
        overdue
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use climon2_link::client::{AuthorityResult, Error, Opened, Response, Retake};

    fn request(id: u64, arguments: Arguments) -> Request {
        Request { id, arguments }
    }

    fn answer(request_id: u64, answer: Answer) -> Event {
        Event {
            generation: 3,
            data: Data::Response(Response {
                request_id,
                outcome: 0,
                error: Error {
                    origin: 0,
                    code: String::new(),
                    message: String::new(),
                },
                answer,
            }),
        }
    }

    fn opened(selected: &[&str]) -> Event {
        let selected = selected.iter().map(|token| (*token).to_owned()).collect();
        answer(
            1,
            Answer::Opened(Opened {
                connection_id: [0; 16],
                selected,
            }),
        )
    }

    /// A stream whose Open, request 1, selected `yield-v1`.
    fn selected() -> Parting {
        let mut parting = Parting::default();
        parting.accepted(&request(1, Arguments::PullClipboard));
        assert!(!parting.heard(&opened(&["status-v1", "yield-v1"])));
        parting
    }

    /// A client yields before it leaves only on a link that carries the
    /// capability, when its Open selected the family and it controls its
    /// session; the Yield's ID is the one after the greatest accepted.
    #[test]
    fn a_client_that_controls_its_session_yields_it_first() {
        let mut parting = selected();
        assert_eq!(parting.owed(true, true), Some(2));
        assert_eq!(parting.owed(false, true), None, "no link capability");
        assert_eq!(parting.owed(true, false), None, "no control");
        parting.accepted(&request(7, Arguments::PullClipboard));
        parting.accepted(&request(5, Arguments::PullClipboard));
        assert_eq!(parting.owed(true, true), Some(8));

        let mut unselected = Parting::default();
        assert_eq!(unselected.owed(true, true), None, "Open not answered");
        unselected.heard(&opened(&["status-v1"]));
        assert_eq!(unselected.owed(true, true), None, "family not selected");
        // A later Open's answer is the one that counts.
        let mut reopened = selected();
        reopened.heard(&opened(&[]));
        assert_eq!(reopened.owed(true, true), None);
    }

    /// A client whose Take control or Retake is not answered yet may come
    /// to control its session, so it yields too; once the latest of them
    /// is answered without a grant, only control counts.
    #[test]
    fn a_client_awaiting_control_yields_too() {
        let retake = Arguments::Retake(Retake {
            generation: 3,
            period: 4,
        });
        for taking in [Arguments::TakeControl(3), retake] {
            let mut parting = selected();
            parting.accepted(&request(2, taking));
            assert_eq!(parting.owed(true, false), Some(3));
            assert_eq!(parting.owed(false, false), None);
            let authority = AuthorityResult {
                changed: 1,
                period: 4,
                restoration_id: 5,
            };
            parting.heard(&answer(9, Answer::None));
            assert_eq!(parting.owed(true, false), Some(3), "another's answer");
            parting.heard(&answer(2, Answer::RetakeDeclined));
            assert_eq!(parting.owed(true, false), None);
            // Answered with a grant, the client controls its session
            // before the grant's own record says so.
            for granted in [Answer::Acquired, Answer::Retaken] {
                parting.heard(&answer(2, granted(authority.clone())));
                assert_eq!(parting.owed(true, false), Some(3));
                assert_eq!(parting.owed(false, false), None);
                parting.heard(&answer(8, Answer::Yielded(1)));
                assert_eq!(parting.owed(true, false), None, "yielded since");
            }
            parting.heard(&answer(2, Answer::Acquired(authority)));
            let revoked = Data::Revoked(client::Revoked {
                period: 4,
                restoration_id: 5,
                reason: 1,
            });
            assert!(!parting.heard(&Event {
                generation: 3,
                data: revoked,
            }));
            assert_eq!(parting.owed(true, false), None, "revoked since");
        }
        let mut parting = selected();
        parting.accepted(&request(2, Arguments::TakeControl(3)));
        parting.accepted(&request(3, Arguments::TakeControl(3)));
        parting.heard(&answer(2, Answer::None));
        assert_eq!(parting.owed(true, false), Some(4), "the latest waits");
    }

    /// No request ID follows the greatest there is: the client leaves at
    /// once.
    #[test]
    fn a_stream_with_no_request_id_left_does_not_yield() {
        let mut parting = selected();
        parting.accepted(&request(u64::MAX, Arguments::PullClipboard));
        assert_eq!(parting.owed(true, true), None);
    }

    /// Only the answer to the relay's own Yield ends the wait, once, and
    /// only once a Yield was asked. An event that is no Response ends
    /// nothing.
    #[test]
    fn only_the_answer_to_its_own_yield_lets_the_client_leave() {
        let mut parting = selected();
        assert!(!parting.heard(&answer(2, Answer::Yielded(1))), "not asked");
        assert!(!parting.waits());
        parting.asked(2);
        assert!(parting.waits());
        assert!(!parting.heard(&answer(3, Answer::Yielded(1))));
        let other = Event {
            generation: 3,
            data: Data::Diagnostic(Error {
                origin: 0,
                code: String::new(),
                message: String::new(),
            }),
        };
        assert!(!parting.heard(&other));
        assert!(parting.heard(&answer(2, Answer::None)), "however answered");
        assert!(!parting.waits());
        assert!(!parting.heard(&answer(2, Answer::Yielded(1))), "once");
    }

    /// An unanswered Yield is given up once it has waited the limit, from
    /// the first time the stream is served after it; then, and after its
    /// answer, nothing is overdue.
    #[test]
    fn an_unanswered_yield_is_given_up_at_the_limit() {
        let limit = Duration::from_secs(5);
        let start = climon2_platform::clock::epoch();
        let mut parting = selected();
        assert!(!parting.overdue(start, limit), "nothing asked");
        parting.asked(2);
        let later = start + Duration::from_secs(60);
        assert!(!parting.overdue(later, limit), "the wait starts here");
        assert!(!parting.overdue(later + limit - Duration::from_millis(1), limit));
        assert!(parting.waits());
        assert!(parting.overdue(later + limit, limit));
        assert!(!parting.waits(), "given up");
        assert!(!parting.overdue(later + limit * 2, limit), "once");

        parting.asked(3);
        assert!(!parting.overdue(later, limit));
        assert!(parting.heard(&answer(3, Answer::Yielded(1))));
        assert!(!parting.overdue(later + limit, limit), "answered");
    }
}
