//! What a relay says of errors, made inert where it enters the hub monitor
//! (#516; threat model #192, T9). A relay's refusals, run reports, refused
//! requests, responses and diagnostics carry text the hub monitor only
//! ever logs or shows, so each control character in it is escaped here,
//! once, and no log line, row or exit message downstream can carry a
//! sequence a terminal would act on, or a line break that forges a log
//! line. A session's title and display bytes are its content, not an
//! error, and pass unchanged: the registry shows a title literally and the
//! terminal model interprets display bytes.
use crate::registry::literal;
use climon2_link::{
    RelayStream,
    client::{Data, Error},
};

/// `record` with each error text it carries made inert.
pub(super) fn record(mut record: RelayStream) -> RelayStream {
    let error = match &mut record {
        RelayStream::Event(event) => carried(&mut event.data),
        report => reported(report),
    };
    if let Some(error) = error {
        inert(error);
    }
    record
}

/// The error a refused stream, a run report or a refused request carries.
fn reported(record: &mut RelayStream) -> Option<&mut Error> {
    match record {
        RelayStream::Refused(refused) => Some(&mut refused.error),
        RelayStream::Ended(ended) => Some(&mut ended.error),
        RelayStream::RequestRefused(refused) => Some(&mut refused.error),
        _ => None,
    }
}

/// The error an Event carries: its response's, or its diagnostic.
fn carried(data: &mut Data) -> Option<&mut Error> {
    match data {
        Data::Response(response) => Some(&mut response.error),
        Data::Diagnostic(diagnostic) => Some(diagnostic),
        _ => None,
    }
}

/// Shows `error`'s code and message literally.
fn inert(error: &mut Error) {
    error.code = literal(&error.code);
    error.message = literal(&error.message);
}

#[cfg(test)]
mod tests {
    //! Each record a relay sends on a session stream, with hostile text
    //! wherever it carries text: what the hub monitor keeps of it.
    use super::*;
    use climon2_core::native;
    use climon2_link::{
        Cause, EndReason, RequestRefused, StreamEnded, StreamOpened, StreamRefused,
        client::{Answer, Barrier, Display, Event, Response, Title},
    };
    use std::num::NonZeroU32;

    /// A code and a message that set the host's title, ring its bell and
    /// forge a log line.
    const CODE: &str = "\x1b]2;code\x07";
    const MESSAGE: &str = "no\r\nforged \u{9b}31m";
    /// Them, escaped.
    const INERT_CODE: &str = "\\u{1b}]2;code\\u{7}";
    const INERT_MESSAGE: &str = "no\\r\\nforged \\u{9b}31m";

    fn hostile() -> Error {
        Error {
            origin: 4,
            code: CODE.into(),
            message: MESSAGE.into(),
        }
    }

    fn inert() -> Error {
        Error {
            origin: 4,
            code: INERT_CODE.into(),
            message: INERT_MESSAGE.into(),
        }
    }

    fn ended(error: Error) -> RelayStream {
        RelayStream::Ended(StreamEnded {
            reason: EndReason::ClientEnded,
            workers_cleanup: native::CLEANUP_COMPLETE,
            generation: 3,
            client_outcome: native::CLIENT_FAILED,
            retry: native::RETRY_NONE,
            leave: native::LEAVE_CONFIRMED,
            attachment_detached: 1,
            connection_closed: 1,
            error,
        })
    }

    fn event(data: Data) -> RelayStream {
        RelayStream::Event(Event {
            generation: 3,
            data,
        })
    }

    fn response(error: Error) -> Data {
        Data::Response(Response {
            request_id: 7,
            outcome: native::REJECTED,
            error,
            answer: Answer::None,
        })
    }

    /// HOS-01 (R18): every error text a relay sends, in a refused stream,
    /// a run report, a refused request, a response or a diagnostic, keeps
    /// what it says with each control character escaped, and everything
    /// else in its record unchanged.
    #[test]
    fn hos_01_each_error_a_relay_sends_is_kept_as_inert_text() {
        let refused = |error| {
            RelayStream::Refused(StreamRefused {
                cause: Cause::ClientFailed,
                error,
            })
        };
        let request = |error| {
            RelayStream::RequestRefused(RequestRefused {
                request_id: 7,
                code: native::FULL,
                error,
            })
        };
        let cases: [fn(Error) -> RelayStream; 5] = [
            refused,
            ended,
            request,
            |error| event(response(error)),
            |error| event(Data::Diagnostic(error)),
        ];
        for case in cases {
            assert_eq!(record(case(hostile())), case(inert()));
        }
    }

    /// A session's title and display bytes are its content, and Stream
    /// opened carries no error: each passes as the relay sent it.
    #[test]
    fn hos_01_content_and_capabilities_pass_unchanged() {
        let content = [
            event(Data::Title(Title {
                state: native::VALUE,
                value: CODE.as_bytes().to_vec(),
            })),
            event(Data::Display(Display {
                authority: Barrier {
                    period: 1,
                    restoration_id: 1,
                },
                bytes: MESSAGE.as_bytes().to_vec(),
            })),
            RelayStream::Opened(StreamOpened {
                capabilities: vec![CODE.into()],
                controlled: true,
                largest_input: NonZeroU32::MAX,
            }),
        ];
        for record in content {
            assert_eq!(super::record(record.clone()), record);
        }
    }
}
