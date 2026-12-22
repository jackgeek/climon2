//! The requests that take or give up control, and the results of Yield and
//! Retake (`yield-v1`, ADR 0019). A Yield's success says whether the
//! connection was an attachment until then; it ends the control period the
//! role held, with no revocation. A Retake is granted, naming the authority
//! now held, or declined with no effect.

use super::{super::request::Switch, Changed, Done, Expects, acquired};
use climon2_core::{
    native,
    wire::{self, AuthorityIds, AuthorityResult, ControlRecord, Counter, Family, Frame, Success},
};

impl Switch {
    /// The result its success must carry.
    pub(super) fn expects(&self) -> Expects {
        let result = match self {
            Self::Acquire => acquired,
            Self::Yield => yielded,
            Self::Retake(_) => retaken,
        };
        Expects {
            result,
            input: None,
        }
    }

    /// The family it needs selected, if any.
    pub(super) fn family(&self) -> Option<Family> {
        match self {
            Self::Acquire => None,
            Self::Yield | Self::Retake(_) => Some(Family::YieldV1),
        }
    }

    /// Its wire request, as `request_id`.
    pub(super) fn frame(self, request_id: Counter) -> Frame {
        match self {
            Self::Acquire => wire::Acquire { request_id }.to_frame(),
            Self::Yield => wire::Yield { request_id }.to_frame(),
            Self::Retake(period) => wire::Retake { request_id, period }.to_frame(),
        }
    }
}

fn yielded(success: Success) -> Option<Done> {
    match success {
        Success::Yielded { changed } => Some(Done::Changed(Changed::Yielded(changed))),
        _ => None,
    }
}

/// A granted Retake always changed control: the connection had none.
fn retaken(success: Success) -> Option<Done> {
    match success {
        Success::Retaken {
            period,
            restoration_id,
        } => Some(Done::Authority(
            native::RETAKEN,
            AuthorityResult {
                changed: true,
                authority: AuthorityIds {
                    period,
                    restoration_id,
                },
            },
        )),
        Success::RetakeDeclined {} => Some(Done::bare(native::RETAKE_DECLINED)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::super::{
        Act, Answer, Effect, Event, MISMATCHED, Outcome, Presentation, Response, Sent, Stream,
        TextLimits, UNHELD,
    };
    use super::*;
    use climon2_core::wire::{
        Available, ControlGranted, Families, FrameLimit, Geometry, GrantReason, InitialMetadata,
        Mode, Request, Requested, RestorationBegin,
    };
    use std::num::NonZeroU32;

    const TEXT: TextLimits = TextLimits {
        title: 64,
        notification_title: 64,
        notification_body: 64,
    };
    const ID: u64 = 5;

    fn limit() -> FrameLimit {
        FrameLimit::new(1 << 20).unwrap()
    }

    fn counter(value: u64) -> Counter {
        Counter::new(value).unwrap()
    }

    fn ids(period: u64, restoration: u64) -> AuthorityIds {
        AuthorityIds {
            period: counter(period),
            restoration_id: counter(restoration),
        }
    }

    fn geometry() -> Geometry {
        let side = NonZeroU32::new(80).unwrap();
        Geometry {
            cols: side,
            rows: side,
        }
    }

    fn families(tokens: &[&str]) -> Families {
        Families::new(tokens.iter().map(|token| (*token).to_owned()).collect()).unwrap()
    }

    /// A monitor-mode stream past its Initial metadata, whose Open asked
    /// for `yield-v1` and was answered selecting `selected`.
    fn opened(selected: &[&str]) -> Stream {
        let mut stream = Stream::new(TEXT);
        let requested = Requested::new(
            families(&["daemon-wire-v1", "monitor-v1"]),
            families(&["yield-v1"]),
        )
        .unwrap();
        stream.open(1, (Mode::Monitor, requested), limit()).unwrap();
        let answer = serde_json::json!({
            "request_id": stream.last.to_string(),
            "outcome": "ok",
            "result": {
                "kind": "opened",
                "connection_id": "00112233-4455-6677-8899-aabbccddeeff",
                "selected_capabilities": selected,
            },
            "error": null,
        });
        let frame = Frame::new(wire::Response::CODE, serde_json::to_vec(&answer).unwrap());
        stream.receive(&frame).unwrap();
        let metadata = InitialMetadata::new(
            Available::Unavailable,
            Available::Unavailable,
            Available::Unavailable,
            None,
        )
        .unwrap();
        stream.receive(&metadata.to_frame()).unwrap();
        stream
    }

    fn selecting() -> Stream {
        opened(&["daemon-wire-v1", "monitor-v1", "yield-v1"])
    }

    /// Sends `switch` as public request [`ID`], with no deadline: the wire
    /// request it became.
    fn send(stream: &mut Stream, switch: Switch) -> Request {
        let act = Act::Switch(switch);
        let sent = Sent::Command {
            id: ID,
            expects: act.expects(),
        };
        let bytes = stream
            .send(sent, |request_id| act.frame(request_id), (limit(), None))
            .unwrap();
        let frame = wire::read_frame(&mut &bytes[..], limit()).unwrap().unwrap();
        Request::from_frame(&frame).unwrap()
    }

    /// The daemon's success of the request sent last.
    fn answer(stream: &mut Stream, success: Success) -> Result<Effect, super::super::Fault> {
        let response = wire::Response {
            request_id: counter(stream.last),
            outcome: wire::Outcome::Ok(success),
        };
        stream.receive(&response.to_frame())
    }

    fn done(effect: Effect) -> Done {
        let Effect::Answered(Response {
            id: ID,
            outcome: Outcome::Ok,
            answer: Some(Answer::Done(done)),
        }) = effect
        else {
            panic!("{effect:?}");
        };
        done
    }

    fn granted(stream: &mut Stream, authority: AuthorityIds, reason: GrantReason) -> Effect {
        let grant = ControlGranted {
            authority,
            geometry: geometry(),
            reason,
        };
        stream.receive(&grant.to_frame()).unwrap()
    }

    fn begin(stream: &mut Stream, authority: AuthorityIds) {
        let begin = RestorationBegin {
            authority,
            geometry: geometry(),
        };
        stream.receive(&begin.to_frame()).unwrap();
    }

    fn display(
        stream: &mut Stream,
        authority: AuthorityIds,
    ) -> Result<Effect, super::super::Fault> {
        let display = wire::Display {
            authority,
            payload: b"x".to_vec(),
        };
        stream.receive(&display.to_frame())
    }

    /// ADR 0019 (library stream): Yield and Retake need `yield-v1`
    /// selected; without it neither may be sent.
    #[test]
    fn yield_and_retake_need_the_family_selected() {
        let without = opened(&["daemon-wire-v1", "monitor-v1"]);
        let with = selecting();
        assert!(without.supports(&Act::Switch(Switch::Acquire)));
        for act in [Switch::Yield, Switch::Retake(counter(2))].map(Act::Switch) {
            assert!(!without.supports(&act), "{act:?}");
            assert!(with.supports(&act), "{act:?}");
        }
    }

    /// ADR 0019 (library stream): each goes on the wire as the request of
    /// its name, Retake with the period it names.
    #[test]
    fn each_request_is_its_wire_request() {
        let mut stream = selecting();
        let request_id = counter(stream.last + 1);
        assert_eq!(
            send(&mut stream, Switch::Acquire),
            Request::Acquire(wire::Acquire { request_id })
        );
        let request_id = counter(stream.last + 1);
        assert_eq!(
            send(&mut stream, Switch::Yield),
            Request::Yield(wire::Yield { request_id })
        );
        let request_id = counter(stream.last + 1);
        let period = counter(4);
        assert_eq!(
            send(&mut stream, Switch::Retake(period)),
            Request::Retake(wire::Retake { request_id, period })
        );
    }

    /// ADR 0019 (library stream): a controller's Yield answered `yielded`
    /// is `CM1_YIELDED` with its change, and ends the authority held: the
    /// release Display before it shows, a Display under that authority
    /// after it is a fault, and a later grant is accepted.
    #[test]
    fn a_yields_success_ends_the_control_held() {
        let mut stream = selecting();
        let held = ids(2, 3);
        granted(&mut stream, held, GrantReason::Acquire);
        begin(&mut stream, held);
        send(&mut stream, Switch::Yield);
        assert!(display(&mut stream, held).is_ok());
        let effect = answer(&mut stream, Success::Yielded { changed: true }).unwrap();
        assert_eq!(done(effect), Done::Changed(Changed::Yielded(true)));
        assert_eq!(display(&mut stream, held).unwrap_err(), UNHELD);
        granted(&mut stream, ids(4, 5), GrantReason::HandBack);
    }

    /// ADR 0019 (library stream): a refused Yield ends nothing: the
    /// authority is still held.
    #[test]
    fn a_refused_yield_keeps_the_control_held() {
        let mut stream = selecting();
        let held = ids(2, 3);
        granted(&mut stream, held, GrantReason::Acquire);
        begin(&mut stream, held);
        send(&mut stream, Switch::Yield);
        let response = serde_json::json!({
            "request_id": stream.last.to_string(),
            "outcome": "rejected",
            "result": null,
            "error": {"code": "session_terminating", "message": "ending"},
        });
        let frame = Frame::new(wire::Response::CODE, serde_json::to_vec(&response).unwrap());
        stream.receive(&frame).unwrap();
        assert!(display(&mut stream, held).is_ok());
    }

    /// ADR 0019 (library stream): a granted Retake's grant carries the
    /// retake reason, and its success is `CM1_RETAKEN` with the authority
    /// now held, always changed.
    #[test]
    fn a_granted_retake_names_the_authority_now_held() {
        let mut stream = selecting();
        send(&mut stream, Switch::Retake(counter(2)));
        let authority = ids(5, 9);
        let grant = granted(&mut stream, authority, GrantReason::Retake);
        assert!(matches!(
            grant,
            Effect::Record(Event::Presentation(Presentation::Granted(
                _,
                _,
                GrantReason::Retake
            )))
        ));
        begin(&mut stream, authority);
        let success = Success::Retaken {
            period: authority.period,
            restoration_id: authority.restoration_id,
        };
        let effect = answer(&mut stream, success).unwrap();
        let result = AuthorityResult {
            changed: true,
            authority,
        };
        assert_eq!(done(effect), Done::Authority(native::RETAKEN, result));
        assert!(display(&mut stream, authority).is_ok());
    }

    /// ADR 0019 (library stream): a declined Retake is a success,
    /// `CM1_RETAKE_DECLINED` with no result member.
    #[test]
    fn a_declined_retake_is_its_own_success() {
        let mut stream = selecting();
        send(&mut stream, Switch::Retake(counter(2)));
        let effect = answer(&mut stream, Success::RetakeDeclined {}).unwrap();
        assert_eq!(done(effect), Done::bare(native::RETAKE_DECLINED));
    }

    /// ADR 0019 (library stream): each request's success must be its own:
    /// any other result is the daemon's fault.
    #[test]
    fn a_success_of_another_kind_is_a_fault() {
        let wrong: [(Switch, Success); 3] = [
            (Switch::Yield, Success::RetakeDeclined {}),
            (
                Switch::Retake(counter(2)),
                Success::Yielded { changed: false },
            ),
            (
                Switch::Retake(counter(2)),
                Success::Annotations { changed: false },
            ),
        ];
        for (switch, success) in wrong {
            let mut stream = selecting();
            send(&mut stream, switch);
            assert_eq!(answer(&mut stream, success).unwrap_err(), MISMATCHED);
        }
    }
}
