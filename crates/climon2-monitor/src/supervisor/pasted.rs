//! The answer to a part of a paste (#1376). A part goes to a session's
//! client as one or more chunks of input, each answered as itself. Once no
//! input awaits its answer the part has its own: accepted, or why its first
//! refused chunk was not. Pure.
use crate::terminal::{Authority, Declined, Paste, Presentation, Request};

/// The last part submitted, until it is answered.
#[derive(Debug, Default)]
pub(super) struct Pasted(Option<(Authority, Result<(), Declined>)>);

/// What a part of a paste was made on, when `request` is one.
pub(super) fn part(request: &Request) -> Option<Authority> {
    match request {
        Request::Paste(authority, _) => Some(*authority),
        _ => None,
    }
}

/// Whether `request` is a chunk of input, as a part goes to the client.
pub(super) fn is_input(request: &Request) -> bool {
    match request {
        Request::Input(..) => true,
        _ => false,
    }
}

impl Pasted {
    /// A part made on `authority` was submitted whole or `refused`: one
    /// that was accepted awaits its answer from now on, and one that was
    /// refused has it.
    pub(super) fn submitted(&mut self, authority: Authority, refused: bool) {
        self.0 = (!refused).then_some((authority, Ok(())));
    }

    /// `request` came to `answer`.
    pub(super) fn heard(&mut self, request: &Request, answer: &Result<(), Declined>) {
        let part = self.0.as_mut().filter(|_| is_input(request));
        if let Some((_, so_far @ Ok(()))) = part {
            so_far.clone_from(answer);
        }
    }

    /// The part's answer, once no input is `awaited`. It names the paste
    /// and holds none of it.
    pub(super) fn answered(&mut self, awaited: bool) -> Option<Presentation> {
        let (authority, answer) = self.0.take_if(|_| !awaited)?;
        let part = Paste {
            bracketed: false,
            starts: false,
            bytes: Vec::new(),
            ends: false,
        };
        Some(Presentation::Answered(
            Request::Paste(authority, part),
            answer,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HELD: Authority = Authority {
        generation: 1,
        period: 2,
        restoration: 3,
    };

    fn input() -> Request {
        Request::Input(HELD, b"p".to_vec())
    }

    /// What a part was answered, as its session's terminal hears it.
    fn said(pasted: &mut Pasted, awaited: bool) -> Option<Result<(), Declined>> {
        let answered = pasted.answered(awaited)?;
        let Presentation::Answered(Request::Paste(HELD, paste), answer) = answered else {
            panic!("{answered:?}");
        };
        assert_eq!(paste.bytes, b"");
        Some(answer)
    }

    /// A part is answered once, when no input awaits an answer, with the
    /// first refusal of its chunks if there was one.
    #[test]
    fn a_part_is_answered_once_all_of_its_input_is() {
        let refusal = |why: &str| Err(Declined::from(why.to_owned()));
        for (answers, whole) in [
            (vec![Ok(()), Ok(())], Ok(())),
            (
                vec![Ok(()), refusal("a"), refusal("b"), Ok(())],
                refusal("a"),
            ),
        ] {
            let mut pasted = Pasted::default();
            pasted.heard(&input(), &answers[0]);
            assert_eq!(said(&mut pasted, false), None, "no paste");
            pasted.submitted(HELD, false);
            pasted.heard(&Request::Acquire, &refusal("another request's"));
            for answer in &answers {
                assert_eq!(said(&mut pasted, true), None);
                pasted.heard(&input(), answer);
            }
            assert_eq!(said(&mut pasted, false), Some(whole));
            assert_eq!(said(&mut pasted, false), None);
        }
    }

    /// A part that was refused as it was submitted has had its answer.
    #[test]
    fn a_part_refused_at_once_has_no_second_answer() {
        let mut pasted = Pasted::default();
        pasted.submitted(HELD, false);
        pasted.submitted(HELD, true);
        assert_eq!(said(&mut pasted, false), None);
    }

    /// Only a part of a paste is one, and only input is what it goes as.
    #[test]
    fn a_part_and_its_input_are_told_apart() {
        let whole = Request::Paste(HELD, Paste::end());
        assert_eq!([part(&whole), part(&input())], [Some(HELD), None]);
        assert_eq!([&input(), &whole].map(is_input), [true, false]);
    }
}
