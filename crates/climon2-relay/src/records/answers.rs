//! Each Response result the client interface defines, as the Answer the
//! Event that carries it holds.
use super::{command, optional_command};
use climon2_core::native;
use climon2_embed::instance::{slice, text};
use climon2_link::client::{Answer, AuthorityResult, CopyResult, FlagResult, Opened, Termination};

/// Reads one result; its tag names the active member.
type AnswerReader = unsafe fn(&native::ResponseResult) -> Answer;

/// Each result the client interface defines, by its result tag.
// SAFETY (every reader): as for [`DATA`].
const ANSWERS: [(u32, AnswerReader); 18] = [
    (native::RESULT_NONE, |_| Answer::None),
    (native::OPENED, |result| unsafe {
        Answer::Opened(opened(&result.opened))
    }),
    (native::INPUT_ACCEPTED, |result| unsafe {
        Answer::InputAccepted(result.accepted_bytes)
    }),
    (native::RESIZE_ACCEPTED, |_| Answer::ResizeAccepted),
    (native::ACQUIRED, |result| unsafe {
        Answer::Acquired(authority_result(result.authority))
    }),
    (native::READY_RESULT, |result| unsafe {
        Answer::Ready(authority_result(result.authority))
    }),
    (native::VIEWING_RESULT, |result| unsafe {
        Answer::Viewing(flag_result(result.flag))
    }),
    (native::ACKNOWLEDGEMENT, |result| unsafe {
        Answer::Acknowledgement(result.changed)
    }),
    (native::LEFT, |result| unsafe {
        Answer::Left(result.attachment_detached)
    }),
    (native::TERMINATION, |result| unsafe {
        Answer::Termination(termination(&result.termination))
    }),
    (native::FOCUS_RESULT, |result| unsafe {
        Answer::Focus(flag_result(result.flag))
    }),
    (native::KNOWN_FINAL, |result| unsafe {
        Answer::KnownFinal(command(result.known_final))
    }),
    (native::BREAK_SENT, |_| Answer::BreakSent),
    (native::ANNOTATIONS_RESULT, |result| unsafe {
        Answer::Annotations(result.changed)
    }),
    (native::CLIPBOARD_RESULT, |result| unsafe {
        Answer::Clipboard(copy_result(result.copy))
    }),
    // Yield's and Retake's answers (ADR 0019).
    (native::YIELDED, |result| unsafe {
        Answer::Yielded(result.changed)
    }),
    (native::RETAKEN, |result| unsafe {
        Answer::Retaken(authority_result(result.authority))
    }),
    (native::RETAKE_DECLINED, |_| Answer::RetakeDeclined),
];

/// The answer `tag` selects, unless it is a tag the interface does not
/// define.
///
/// # Safety
/// `tag` names `result`'s active member, whose counted data is readable.
pub(super) unsafe fn answer(tag: u32, result: &native::ResponseResult) -> Option<Answer> {
    let (_, read) = ANSWERS.iter().find(|(known, _)| *known == tag)?;
    // SAFETY: as the caller promises, and `read` is the tag's reader.
    Some(unsafe { read(result) })
}

unsafe fn opened(opened: &native::Opened) -> Opened {
    // SAFETY: as the caller promises.
    let selected = unsafe { slice(opened.selected.data, opened.selected.count) };
    Opened {
        connection_id: opened.connection_id.bytes,
        // SAFETY: as the caller promises.
        selected: selected
            .iter()
            .map(|token| unsafe { text(*token) })
            .collect(),
    }
}

/// A pull's result (ADR 0023), passed on as the library gave it.
fn copy_result(result: native::CopyResult) -> CopyResult {
    CopyResult {
        held: result.held,
        number: result.number,
        size: result.size,
    }
}

fn authority_result(result: native::AuthorityResult) -> AuthorityResult {
    AuthorityResult {
        changed: result.changed,
        period: result.period,
        restoration_id: result.restoration_id,
    }
}

fn flag_result(result: native::FlagResult) -> FlagResult {
    FlagResult {
        changed: result.changed,
        value: result.value,
        accepted_bytes: result.accepted_bytes,
    }
}

unsafe fn termination(termination: &native::Termination) -> Termination {
    Termination {
        // SAFETY: as the caller promises.
        command: unsafe { optional_command(termination.command_result) },
        cleanup: termination.cleanup,
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{
        counted_text, event, link_command, link_error, native_command, response,
    };
    use super::*;
    use climon2_link::client::{Data, OptionalCommand, Response};

    /// A Response keeps its request ID, outcome and error, and each result
    /// its tag selects becomes its Answer.
    #[test]
    fn each_response_result_becomes_its_answer() {
        let selected = [counted_text(b"status-v1"), counted_text(b"")];
        let authority = native::AuthorityResult {
            changed: 1,
            reserved: [0; 7],
            period: 2,
            restoration_id: 3,
        };
        let link_authority = AuthorityResult {
            changed: 1,
            period: 2,
            restoration_id: 3,
        };
        let retaken = link_authority.clone();
        let flag = native::FlagResult {
            changed: 1,
            value: 0,
            reserved: [0; 2],
            accepted_bytes: 99,
        };
        let link_flag = FlagResult {
            changed: 1,
            value: 0,
            accepted_bytes: 99,
        };
        let cases = [
            (
                native::RESULT_NONE,
                native::ResponseResult { changed: 0 },
                Answer::None,
            ),
            (
                native::OPENED,
                native::ResponseResult {
                    opened: native::Opened {
                        connection_id: native::Guid { bytes: [7; 16] },
                        selected: native::Tokens {
                            data: selected.as_ptr(),
                            count: 2,
                        },
                    },
                },
                Answer::Opened(Opened {
                    connection_id: [7; 16],
                    selected: vec!["status-v1".into(), String::new()],
                }),
            ),
            (
                native::INPUT_ACCEPTED,
                native::ResponseResult { accepted_bytes: 5 },
                Answer::InputAccepted(5),
            ),
            (
                native::RESIZE_ACCEPTED,
                native::ResponseResult { changed: 0 },
                Answer::ResizeAccepted,
            ),
            (
                native::ACQUIRED,
                native::ResponseResult { authority },
                Answer::Acquired(link_authority.clone()),
            ),
            (
                native::READY_RESULT,
                native::ResponseResult { authority },
                Answer::Ready(link_authority),
            ),
            (
                native::VIEWING_RESULT,
                native::ResponseResult { flag },
                Answer::Viewing(link_flag.clone()),
            ),
            (
                native::ACKNOWLEDGEMENT,
                native::ResponseResult { changed: 1 },
                Answer::Acknowledgement(1),
            ),
            (
                native::LEFT,
                native::ResponseResult {
                    attachment_detached: 1,
                },
                Answer::Left(1),
            ),
            (
                native::TERMINATION,
                native::ResponseResult {
                    termination: native::Termination {
                        command_result: native::OptionalCommand {
                            present: 1,
                            reserved: 0,
                            value: native_command(),
                        },
                        cleanup: native::CLEANUP_INCOMPLETE,
                        reserved: 0,
                    },
                },
                Answer::Termination(Termination {
                    command: OptionalCommand {
                        present: 1,
                        command: link_command(),
                    },
                    cleanup: native::CLEANUP_INCOMPLETE,
                }),
            ),
            (
                native::FOCUS_RESULT,
                native::ResponseResult { flag },
                Answer::Focus(link_flag),
            ),
            (
                native::KNOWN_FINAL,
                native::ResponseResult {
                    known_final: native_command(),
                },
                Answer::KnownFinal(link_command()),
            ),
            (
                native::BREAK_SENT,
                native::ResponseResult { changed: 0 },
                Answer::BreakSent,
            ),
            (
                native::ANNOTATIONS_RESULT,
                native::ResponseResult { changed: 1 },
                Answer::Annotations(1),
            ),
            (
                native::CLIPBOARD_RESULT,
                native::ResponseResult {
                    copy: native::CopyResult {
                        held: 1,
                        reserved: [0; 7],
                        number: 4,
                        size: 9,
                    },
                },
                Answer::Clipboard(CopyResult {
                    held: 1,
                    number: 4,
                    size: 9,
                }),
            ),
            // ADR 0019: Yield's and Retake's answers.
            (
                native::YIELDED,
                native::ResponseResult { changed: 1 },
                Answer::Yielded(1),
            ),
            (
                native::RETAKEN,
                native::ResponseResult { authority },
                Answer::Retaken(retaken),
            ),
            (
                native::RETAKE_DECLINED,
                native::ResponseResult { changed: 0 },
                Answer::RetakeDeclined,
            ),
        ];
        for (tag, result, answer) in cases {
            let expected = Data::Response(Response {
                request_id: 17,
                outcome: native::REJECTED,
                error: link_error(),
                answer,
            });
            assert_eq!(event(&response(tag, result)), Some(expected), "{tag}");
        }
    }
}
