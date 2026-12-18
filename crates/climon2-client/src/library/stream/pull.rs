//! The bytes of a pulled clipboard copy (ADR 0023): they come only after a
//! pull's answer that names a copy, are exactly as many as it named, and
//! are ended by one record. Anything else is the daemon's fault and fails
//! the connection.

use super::{Answer, Done, Effect, Fault, Outcome, Response, require};
use climon2_core::wire;

const UNPULLED: Fault = Fault::transport(
    "invalid_record",
    "a copy's bytes do not follow a pull's answer or differ from the size it named",
);

/// The bytes still to come of the copy a pull's answer named, until the
/// record that ends them; none while no pull is in flight.
#[derive(Debug, Default)]
pub(super) struct Pull(Option<u64>);

impl Pull {
    /// A pull's success that names a copy begins its bytes: all of its
    /// size are to come, then the record that ends them. One pull is in
    /// flight at a time.
    pub(super) fn answered(&mut self, effect: &Effect) -> Result<(), Fault> {
        let Effect::Answered(Response {
            outcome: Outcome::Ok,
            answer: Some(Answer::Done(Done::Copy(Some(copy)))),
            ..
        }) = effect
        else {
            return Ok(());
        };
        require(self.0.is_none(), UNPULLED)?;
        self.0 = Some(copy.size.get());
        Ok(())
    }

    /// A Clipboard record: a notice at any time; a pulled copy's bytes only
    /// while a pull's answer leaves that many to come, and their end only
    /// once all of them came.
    pub(super) fn record(&mut self, clipboard: &wire::Clipboard) -> Result<(), Fault> {
        self.0 = match clipboard {
            wire::Clipboard::Copied(_)
            | wire::Clipboard::Held(_)
            | wire::Clipboard::TooLarge(_) => self.0,
            wire::Clipboard::Chunk(chunk) => {
                let bytes = chunk.bytes().len() as u64;
                let left = self.0.and_then(|left| left.checked_sub(bytes));
                Some(left.ok_or(UNPULLED)?)
            }
            wire::Clipboard::End => {
                require(self.0 == Some(0), UNPULLED)?;
                None
            }
        };
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use climon2_core::wire::{Clipboard, CopyChunk, Counter, HeldCopy};
    use std::num::NonZeroU64;

    fn named(size: u64) -> HeldCopy {
        HeldCopy {
            number: Counter::new(1).unwrap(),
            size: NonZeroU64::new(size).unwrap(),
        }
    }

    fn answer(outcome: Outcome, copy: Option<HeldCopy>) -> Effect {
        Effect::Answered(Response {
            id: 7,
            outcome,
            answer: Some(Answer::Done(Done::Copy(copy))),
        })
    }

    fn pulling(size: u64) -> Pull {
        let mut pull = Pull::default();
        pull.answered(&answer(Outcome::Ok, Some(named(size))))
            .unwrap();
        pull
    }

    fn chunk(bytes: usize) -> Clipboard {
        Clipboard::Chunk(CopyChunk::new(vec![b'x'; bytes]).unwrap())
    }

    /// ADR 0023 (pure): the bytes of a pulled copy come in any number of
    /// chunks that add up to the size its answer named, and their end
    /// closes the pull, after which another may begin. Notices pass at any
    /// time and change nothing.
    #[test]
    fn a_pull_takes_exactly_the_bytes_its_answer_named() {
        let mut pull = pulling(5);
        for record in [
            Clipboard::Copied(named(9)),
            chunk(2),
            Clipboard::Held(named(9)),
            Clipboard::TooLarge(NonZeroU64::new(1024).unwrap()),
            chunk(3),
            Clipboard::End,
        ] {
            assert_eq!(pull.record(&record), Ok(()), "{record:?}");
        }
        assert_eq!(pull.answered(&answer(Outcome::Ok, Some(named(1)))), Ok(()));
        assert_eq!(pull.record(&chunk(1)), Ok(()));
        assert_eq!(pull.record(&Clipboard::End), Ok(()));
    }

    /// ADR 0023 (pure): bytes or an end with no pull in flight, bytes past
    /// the size named, an end before all of them, and a second answer
    /// naming a copy while one is in flight are each the daemon's fault.
    #[test]
    fn bytes_that_break_a_pulls_bounds_are_a_fault() {
        let mut idle = Pull::default();
        assert_eq!(idle.record(&chunk(1)), Err(UNPULLED));
        assert_eq!(idle.record(&Clipboard::End), Err(UNPULLED));

        assert_eq!(pulling(5).record(&chunk(6)), Err(UNPULLED));
        let mut short = pulling(5);
        assert_eq!(short.record(&chunk(4)), Ok(()));
        assert_eq!(short.record(&Clipboard::End), Err(UNPULLED));
        let mut whole = pulling(5);
        assert_eq!(whole.record(&chunk(5)), Ok(()));
        assert_eq!(whole.record(&chunk(1)), Err(UNPULLED));

        let again = answer(Outcome::Ok, Some(named(1)));
        assert_eq!(pulling(5).answered(&again), Err(UNPULLED));
    }

    /// ADR 0023 (pure): an answer that names no copy, a refusal, and any
    /// other record begin no pull.
    #[test]
    fn only_a_success_naming_a_copy_begins_a_pull() {
        let event = Effect::Record(super::super::Event::Metadata(
            super::super::Metadata::Report(super::super::Report::from(Clipboard::End)),
        ));
        for effect in [
            answer(Outcome::Ok, None),
            answer(Outcome::Rejected(UNPULLED), Some(named(5))),
            event,
        ] {
            let mut pull = Pull::default();
            assert_eq!(pull.answered(&effect), Ok(()), "{effect:?}");
            assert_eq!(pull.record(&chunk(1)), Err(UNPULLED), "{effect:?}");
        }
    }
}
