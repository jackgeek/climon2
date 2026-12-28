//! Each Answer a relayed Response holds, as the result its tag selects.
use super::{command, optional_command};
use climon2_core::native::{self, Bytes};
use climon2_link::client::Answer;
use std::ptr;

/// Builds one answer's result tag and result, if `answer` is of its kind.
type AnswerBuilder = fn(&Answer, &[Bytes]) -> Option<(u32, native::ResponseResult)>;

/// How each answer becomes the result its tag selects.
const ANSWERS: [AnswerBuilder; 18] = [
    |answer, _| matches!(answer, Answer::None).then(|| (native::RESULT_NONE, zero())),
    |answer, selected| {
        let Answer::Opened(opened) = answer else {
            return None;
        };
        let opened = native::Opened {
            connection_id: native::Guid {
                bytes: opened.connection_id,
            },
            selected: native::Tokens {
                data: [selected.as_ptr(), ptr::null()][usize::from(selected.is_empty())],
                count: selected.len() as u64,
            },
        };
        Some((native::OPENED, native::ResponseResult { opened }))
    },
    |answer, _| {
        let Answer::InputAccepted(accepted_bytes) = answer else {
            return None;
        };
        let accepted_bytes = *accepted_bytes;
        Some((
            native::INPUT_ACCEPTED,
            native::ResponseResult { accepted_bytes },
        ))
    },
    |answer, _| matches!(answer, Answer::ResizeAccepted).then(|| (native::RESIZE_ACCEPTED, zero())),
    |answer, _| {
        let Answer::Acquired(authority) = answer else {
            return None;
        };
        Some((native::ACQUIRED, authority_result(authority)))
    },
    |answer, _| {
        let Answer::Ready(authority) = answer else {
            return None;
        };
        Some((native::READY_RESULT, authority_result(authority)))
    },
    |answer, _| {
        let Answer::Viewing(flag) = answer else {
            return None;
        };
        Some((native::VIEWING_RESULT, flag_result(flag)))
    },
    |answer, _| {
        let Answer::Acknowledgement(changed) = answer else {
            return None;
        };
        let changed = *changed;
        Some((native::ACKNOWLEDGEMENT, native::ResponseResult { changed }))
    },
    |answer, _| {
        let Answer::Left(attachment_detached) = answer else {
            return None;
        };
        let attachment_detached = *attachment_detached;
        let result = native::ResponseResult {
            attachment_detached,
        };
        Some((native::LEFT, result))
    },
    |answer, _| {
        let Answer::Termination(termination) = answer else {
            return None;
        };
        let termination = native::Termination {
            command_result: optional_command(&termination.command),
            cleanup: termination.cleanup,
            reserved: 0,
        };
        Some((native::TERMINATION, native::ResponseResult { termination }))
    },
    |answer, _| {
        let Answer::Focus(flag) = answer else {
            return None;
        };
        Some((native::FOCUS_RESULT, flag_result(flag)))
    },
    |answer, _| {
        let Answer::KnownFinal(known) = answer else {
            return None;
        };
        let known_final = command(known);
        Some((native::KNOWN_FINAL, native::ResponseResult { known_final }))
    },
    |answer, _| matches!(answer, Answer::BreakSent).then(|| (native::BREAK_SENT, zero())),
    |answer, _| {
        let Answer::Annotations(changed) = answer else {
            return None;
        };
        let changed = *changed;
        let result = native::ResponseResult { changed };
        Some((native::ANNOTATIONS_RESULT, result))
    },
    |answer, _| {
        let Answer::Clipboard(named) = answer else {
            return None;
        };
        let copy = native::CopyResult {
            held: named.held,
            reserved: [0; 7],
            number: named.number,
            size: named.size,
        };
        Some((native::CLIPBOARD_RESULT, native::ResponseResult { copy }))
    },
    // Yield's and Retake's answers (ADR 0019, #1312).
    |answer, _| {
        let Answer::Yielded(changed) = answer else {
            return None;
        };
        let changed = *changed;
        Some((native::YIELDED, native::ResponseResult { changed }))
    },
    |answer, _| {
        let Answer::Retaken(authority) = answer else {
            return None;
        };
        Some((native::RETAKEN, authority_result(authority)))
    },
    |answer, _| matches!(answer, Answer::RetakeDeclined).then(|| (native::RETAKE_DECLINED, zero())),
];

/// The result tag that selects `answer`, and the result member it
/// selects; an Opened answer's tokens are `selected`.
pub(super) fn answer(answer: &Answer, selected: &[Bytes]) -> (u32, native::ResponseResult) {
    ANSWERS
        .iter()
        .find_map(|build| build(answer, selected))
        .expect("every answer has its builder")
}

/// A result with nothing in it.
fn zero() -> native::ResponseResult {
    // SAFETY: an all-zero result is a valid plain value.
    unsafe { std::mem::zeroed() }
}

fn authority_result(authority: &climon2_link::client::AuthorityResult) -> native::ResponseResult {
    native::ResponseResult {
        authority: native::AuthorityResult {
            changed: authority.changed,
            reserved: [0; 7],
            period: authority.period,
            restoration_id: authority.restoration_id,
        },
    }
}

fn flag_result(flag: &climon2_link::client::FlagResult) -> native::ResponseResult {
    native::ResponseResult {
        flag: native::FlagResult {
            changed: flag.changed,
            value: flag.value,
            reserved: [0; 2],
            accepted_bytes: flag.accepted_bytes,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{described, link_command, link_error};
    use super::*;
    use climon2_link::client::{
        AuthorityResult, CopyResult, Data, FlagResult, Opened, OptionalCommand, Response,
        Termination,
    };

    /// A Response keeps its request ID, outcome and error, and each answer
    /// becomes the result its tag selects; an answer with nothing in it is a
    /// zero result.
    #[test]
    fn each_answer_becomes_the_result_its_tag_selects() {
        let authority = AuthorityResult {
            changed: 1,
            period: 2,
            restoration_id: 3,
        };
        let flag = FlagResult {
            changed: 1,
            value: 0,
            accepted_bytes: 99,
        };
        let retaken = authority.clone();
        let cases = [
            (Answer::None, "0 2/0/timeout/no answer []"),
            (
                Answer::Opened(Opened {
                    connection_id: [7; 16],
                    selected: vec!["status-v1".into(), "focus-v1".into()],
                }),
                "1 2/0/timeout/no answer [[7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7] \
                 [\"status-v1\", \"focus-v1\"]]",
            ),
            (
                Answer::Opened(Opened {
                    connection_id: [0; 16],
                    selected: Vec::new(),
                }),
                "1 2/0/timeout/no answer [[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0] []]",
            ),
            (Answer::InputAccepted(5), "2 2/0/timeout/no answer [5]"),
            (Answer::ResizeAccepted, "3 2/0/timeout/no answer []"),
            (
                Answer::Acquired(authority.clone()),
                "4 2/0/timeout/no answer [1/[0, 0, 0, 0, 0, 0, 0]/2/3]",
            ),
            (
                Answer::Ready(authority),
                "5 2/0/timeout/no answer [1/[0, 0, 0, 0, 0, 0, 0]/2/3]",
            ),
            (
                Answer::Viewing(flag.clone()),
                "6 2/0/timeout/no answer [1/0/[0, 0]/99]",
            ),
            (Answer::Acknowledgement(1), "7 2/0/timeout/no answer [1]"),
            (Answer::Left(1), "8 2/0/timeout/no answer [1]"),
            (
                Answer::Termination(Termination {
                    command: OptionalCommand {
                        present: 1,
                        command: link_command(),
                    },
                    cleanup: native::CLEANUP_INCOMPLETE,
                }),
                "9 2/0/timeout/no answer [1:0:2/9/1:0:KILL 2/0]",
            ),
            (
                Answer::Focus(flag),
                "10 2/0/timeout/no answer [1/0/[0, 0]/99]",
            ),
            (
                Answer::KnownFinal(link_command()),
                "11 2/0/timeout/no answer [2/9/1:0:KILL]",
            ),
            (Answer::BreakSent, "12 2/0/timeout/no answer []"),
            (Answer::Annotations(1), "13 2/0/timeout/no answer [1]"),
            (
                Answer::Clipboard(CopyResult {
                    held: 1,
                    number: 4,
                    size: 9,
                }),
                "14 2/0/timeout/no answer [1/[0, 0, 0, 0, 0, 0, 0]/4/9]",
            ),
            // ADR 0019, #1312: Yield's and Retake's answers.
            (Answer::Yielded(1), "15 2/0/timeout/no answer [1]"),
            (
                Answer::Retaken(retaken),
                "16 2/0/timeout/no answer [1/[0, 0, 0, 0, 0, 0, 0]/2/3]",
            ),
            (Answer::RetakeDeclined, "17 2/0/timeout/no answer []"),
        ];
        for (answer, expected) in cases {
            let data = Data::Response(Response {
                request_id: 17,
                outcome: native::REJECTED,
                error: link_error(),
                answer,
            });
            assert_eq!(described(data), format!("1 gen 41 res 0: 17 2 {expected}"));
        }
    }
}
