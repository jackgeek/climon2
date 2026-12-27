//! The copy command's pull (ADR 0023): pure. Each run asks the session's
//! daemon for its copy again, and the monitor has room for one: the newest
//! run wins, an abandoned pull's bytes are discarded as they arrive, and a
//! second run for the same session is served by the pull in flight. A run
//! always ends one way, and nothing partial is ever handed over.
use super::{Clipboard, Named, Pulled, too_large_here};
use crate::machine::SessionAt;
use std::{
    borrow::Cow,
    time::{Duration, Instant},
};

/// Why a run ended without a copy.
pub(crate) const NO_COPY: &str = "This session has no copy";
pub(crate) const WENT: &str = "The copy went with the session";
pub(crate) const UNREACHABLE: &str = "Cannot reach the session";
pub(crate) const LOST: &str = "The copy did not arrive";
/// A pull sent more bytes than its answer said the copy has.
pub(crate) const OVERRAN: &str = "Copy too large: more arrived than its size";
/// What the notice says while a pull is still arriving after
/// [`FETCHING_AFTER`].
pub(crate) const FETCHING: &str = "Fetching the copy…";
const FETCHING_AFTER: Duration = Duration::from_secs(1);

/// Why a run of the copy command handed no copy over: what its notice
/// says, as a consumer that says it another way tells the cases apart.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Uncopied {
    /// The session holds no copy.
    NoCopy,
    /// The session has ended, and its copy with it.
    Went,
    /// The session, or its link, cannot be asked.
    Unreachable,
    /// The connection was lost, or the copy did not come whole.
    Lost,
    /// The copy is larger than this monitor accepts, or more came than
    /// its size.
    TooLarge,
}

impl Uncopied {
    /// The notice of a run that ended so, when nothing more is to say.
    pub(crate) fn text(self) -> &'static str {
        let known = SAID.iter().find(|(known, _)| *known == self);
        known.map_or(LOST, |(_, text)| text)
    }
}

/// The notice of each ending that is not [`Uncopied::Lost`].
const SAID: [(Uncopied, &str); 4] = [
    (Uncopied::NoCopy, NO_COPY),
    (Uncopied::Went, WENT),
    (Uncopied::Unreachable, UNREACHABLE),
    (Uncopied::TooLarge, OVERRAN),
];

/// How one run of the copy command ended.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Ended {
    /// The whole copy, exactly, for the user's clipboard.
    Copy(Box<[u8]>),
    /// Nothing was handed over: why, and the notice that says so.
    Said(Uncopied, Cow<'static, str>),
}

impl Ended {
    fn said(why: Uncopied) -> Self {
        Self::Said(why, Cow::Borrowed(why.text()))
    }
}

/// Whether the monitor can ask a session.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Reach {
    /// Its client is open.
    Connected,
    /// It is not, and the session may still live.
    Unreachable,
    /// The session has ended, and its copy with it.
    Finished,
}

impl Reach {
    /// Why a session that cannot be asked gives no copy.
    fn refusal(self, known: bool) -> Uncopied {
        match (self, known) {
            (Self::Finished, true) => Uncopied::Went,
            (Self::Finished, false) => Uncopied::NoCopy,
            (Self::Connected, _) => Uncopied::Lost,
            (Self::Unreachable, _) => Uncopied::Unreachable,
        }
    }
}

/// One run that has not ended.
pub(super) struct Pull {
    pub(super) id: SessionAt,
    since: Instant,
    stage: Stage,
}

enum Stage {
    /// Its request waits for the session's earlier, abandoned pull to end.
    Waiting,
    /// Its request is unanswered.
    Asked,
    /// Its answer named a copy of `size` bytes, of which `bytes` came.
    Arriving { size: u64, bytes: Vec<u8> },
}

impl Clipboard {
    /// The copy command ran for `id` at `now`: any unfinished run for
    /// another session is abandoned, and one for `id` itself goes on. A
    /// session that cannot be asked, has no copy known, or holds one larger
    /// than this monitor's limit ends the run here, without asking.
    pub(crate) fn run(&mut self, id: &SessionAt, reach: Reach, now: Instant) {
        if self.pull.as_ref().is_some_and(|pull| pull.id == *id) {
            return;
        }
        let known = self.seen.get(id).and_then(|seen| seen.known);
        self.ended = self.refusal(reach, known);
        self.pull = self.ended.is_none().then(|| Pull {
            id: id.clone(),
            since: now,
            stage: Stage::Waiting,
        });
    }

    /// How a run ends without asking, if it does: for a session at
    /// `reach` whose newest copy `known` is the one a notice named.
    fn refusal(&self, reach: Reach, known: Option<Named>) -> Option<Ended> {
        match (reach, known) {
            (Reach::Connected, Some(known)) => too_large(known.size, self.limit),
            (Reach::Connected, None) => Some(Ended::said(Uncopied::NoCopy)),
            (away, known) => Some(Ended::said(away.refusal(known.is_some()))),
        }
    }

    /// The session to send a Pull clipboard to now, if a run waits to ask
    /// and its session's connection has no pull in flight.
    pub(crate) fn due(&mut self) -> Option<SessionAt> {
        let pull = self.pull.as_mut()?;
        let free = matches!(pull.stage, Stage::Waiting) && !self.flights.contains(&pull.id);
        free.then(|| {
            pull.stage = Stage::Asked;
            self.flights.insert(pull.id.clone());
            pull.id.clone()
        })
    }

    /// Whether a run has been unfinished for a second at `now`.
    pub(crate) fn fetching(&self, now: Instant) -> bool {
        let waited = |pull: &Pull| now.saturating_duration_since(pull.since) >= FETCHING_AFTER;
        self.pull.as_ref().is_some_and(waited)
    }

    /// `id`'s connection said `heard` of a pull: its answer, its bytes or
    /// their end. What is not the run's own is discarded.
    pub(crate) fn pulling(&mut self, id: &SessionAt, heard: Pulled) {
        if matches!(heard, Pulled::Answer(None) | Pulled::End) {
            self.flights.remove(id);
        }
        let Some(stage) = self.stage(id) else {
            return;
        };
        let next = stage.next(heard, self.limit);
        self.advance(id, next);
    }

    /// `id`'s Pull clipboard was answered: accepted or not. A refusal ends
    /// the run its request was for, and so does an acceptance that named no
    /// copy at all.
    pub(crate) fn answered(&mut self, id: &SessionAt, accepted: bool, reach: Reach) {
        let asked = matches!(self.stage_of(id), Some(Stage::Asked));
        if !accepted || asked {
            self.flights.remove(id);
        }
        if asked {
            let known = self.seen.get(id).is_some_and(|seen| seen.known.is_some());
            self.pull = None;
            self.ended = Some(Ended::said(reach.refusal(known)));
        }
    }

    /// `id`'s connection ended, with the session at `reach` until then: it
    /// has no pull in flight, and a run for it did not get its copy, which
    /// went with a session that has ended.
    pub(crate) fn lost(&mut self, id: &SessionAt, reach: Reach) {
        self.flights.remove(id);
        if self.pull.take_if(|pull| pull.id == *id).is_some() {
            self.ended = Some(Ended::said(match reach {
                Reach::Finished => Uncopied::Went,
                Reach::Connected | Reach::Unreachable => Uncopied::Lost,
            }));
        }
    }

    /// The stage of the run, if it is for `id`.
    fn stage_of(&self, id: &SessionAt) -> Option<&Stage> {
        let pull = self.pull.as_ref().filter(|pull| pull.id == *id)?;
        Some(&pull.stage)
    }

    /// The stage of the run, taken, if it is for `id`: [`Clipboard::advance`]
    /// puts the next one back.
    fn stage(&mut self, id: &SessionAt) -> Option<Stage> {
        let pull = self.pull.as_mut().filter(|pull| pull.id == *id)?;
        Some(std::mem::replace(&mut pull.stage, Stage::Waiting))
    }

    /// The run for `id` goes on at its next stage, or ends.
    fn advance(&mut self, id: &SessionAt, next: Result<Stage, Ended>) {
        match (next, self.pull.as_mut()) {
            (Ok(stage), Some(pull)) => pull.stage = stage,
            (Err(ended), _) => {
                tracing::info!(session = %id, copied = matches!(ended, Ended::Copy(_)), "pull ended");
                self.pull = None;
                self.ended = Some(ended);
            }
            (Ok(_), None) => {}
        }
    }
}

impl Stage {
    /// The stage after `heard`, under this monitor's `limit`, or how the
    /// run ends. A run that has not asked yet hears only an abandoned
    /// pull, and stays as it is.
    fn next(self, heard: Pulled, limit: u64) -> Result<Self, Ended> {
        match (self, heard) {
            (Self::Waiting, _) => Ok(Self::Waiting),
            (Self::Asked, Pulled::Answer(copy)) => answered(copy, limit),
            (Self::Arriving { size, bytes }, heard) => received(size, bytes, heard),
            (Self::Asked, _) => Err(Ended::said(Uncopied::Lost)),
        }
    }
}

/// How a run ends for a copy of `bytes` larger than this monitor's
/// `limit`, if it is.
fn too_large(bytes: u64, limit: u64) -> Option<Ended> {
    (bytes > limit).then(|| {
        let said = too_large_here("Copy", bytes, limit);
        Ended::Said(Uncopied::TooLarge, said.into())
    })
}

/// `heard` follows `bytes` of a copy of `size` bytes: more bytes, their
/// end, or what a pull never says there.
fn received(size: u64, bytes: Vec<u8>, heard: Pulled) -> Result<Stage, Ended> {
    match heard {
        Pulled::Chunk(chunk) => arrived(size, bytes, &chunk),
        Pulled::End => Err(finished(size, bytes)),
        Pulled::Answer(_) => Err(Ended::said(Uncopied::Lost)),
    }
}

/// A pull's answer named `copy`, or none: its bytes are awaited, unless
/// there is none or it is larger than this monitor's `limit`.
fn answered(copy: Option<Named>, limit: u64) -> Result<Stage, Ended> {
    let copy = copy.ok_or(Ended::said(Uncopied::NoCopy))?;
    match too_large(copy.size, limit) {
        Some(ended) => Err(ended),
        None => Ok(Stage::Arriving {
            size: copy.size,
            bytes: Vec::new(),
        }),
    }
}

/// `chunk` follows `bytes` of a copy of `size` bytes: more than its size
/// drops them all.
fn arrived(size: u64, mut bytes: Vec<u8>, chunk: &[u8]) -> Result<Stage, Ended> {
    if (bytes.len() + chunk.len()) as u64 > size {
        return Err(Ended::said(Uncopied::TooLarge));
    }
    bytes.extend_from_slice(chunk);
    Ok(Stage::Arriving { size, bytes })
}

/// The end of a copy of `size` bytes of which `bytes` came: the copy only
/// if it is whole.
fn finished(size: u64, bytes: Vec<u8>) -> Ended {
    if bytes.len() as u64 == size {
        Ended::Copy(bytes.into())
    } else {
        Ended::said(Uncopied::Lost)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clipboard::tests::*;
    use crate::clipboard::*;
    use std::time::Duration;

    /// ADR 0023 (pure): the copy command asks the session's daemon, and the
    /// whole copy is handed over once its answer, every byte and the end have
    /// come, exactly as sent. Nothing is handed over before the end, the run
    /// ends once, and the next run asks again: no copy is kept.
    #[test]
    fn a_run_asks_and_hands_over_the_whole_copy_at_its_end() {
        let mut clipboard = knowing();
        let now = epoch();
        assert_eq!(run(&mut clipboard, 1, now), Some(id(1)));
        assert_eq!(clipboard.due(), None, "asked once");
        assert_eq!(clipboard.ended(), None);
        clipboard.pulling(&id(1), Pulled::Answer(Some(copy(1, 5))));
        clipboard.answered(&id(1), true, Reach::Connected);
        clipboard.pulling(&id(1), chunk(b"\x00\xff"));
        clipboard.pulling(&id(1), chunk(b"abc"));
        assert_eq!(clipboard.ended(), None);
        clipboard.pulling(&id(1), Pulled::End);
        let whole: Box<[u8]> = Box::from(&b"\x00\xffabc"[..]);
        assert_eq!(clipboard.ended(), Some(Ended::Copy(whole)));
        assert_eq!(clipboard.ended(), None);

        assert_eq!(run(&mut clipboard, 1, now), Some(id(1)), "every run asks");
    }

    /// ADR 0023 (pure), for a consumer that says an ending its own way
    /// (#1411): why a run handed no copy over is told once, with its
    /// notice, after the run's ending was taken. A copy too large here, and
    /// one of which more came than its size, are both too large. A run that
    /// hands its copy over leaves nothing to tell.
    #[test]
    fn why_a_run_handed_no_copy_over_is_told_once_with_its_notice() {
        let large = "Copy too large for this monitor (2.1 KiB, limit 2 KiB)";
        let cases = [
            (1, Reach::Unreachable, Uncopied::Unreachable, UNREACHABLE),
            (1, Reach::Finished, Uncopied::Went, WENT),
            (3, Reach::Connected, Uncopied::NoCopy, NO_COPY),
            (3, Reach::Finished, Uncopied::NoCopy, NO_COPY),
            (2, Reach::Connected, Uncopied::TooLarge, large),
        ];
        for (session, reach, why, said) in cases {
            let mut clipboard = knowing();
            clipboard.noticed(&id(2), &made(2, 2049), "b");
            clipboard.run(&id(session), reach, epoch());
            assert_eq!(clipboard.uncopied(), None, "{said}: not before its ending");
            assert!(clipboard.ended().is_some(), "{said}");
            assert_eq!(clipboard.uncopied(), Some((why, said.to_owned())));
            assert_eq!(clipboard.uncopied(), None, "{said}: once");
        }

        let mut clipboard = arriving();
        clipboard.lost(&id(1), Reach::Connected);
        clipboard.ended();
        let lost = Some((Uncopied::Lost, LOST.to_owned()));
        assert_eq!(clipboard.uncopied(), lost);

        let mut clipboard = arriving();
        clipboard.pulling(&id(1), chunk(b"abcdef"));
        clipboard.ended();
        let overran = Some((Uncopied::TooLarge, OVERRAN.to_owned()));
        assert_eq!(clipboard.uncopied(), overran);

        let mut clipboard = arriving();
        clipboard.pulling(&id(1), chunk(b"abcde"));
        clipboard.pulling(&id(1), Pulled::End);
        assert!(matches!(clipboard.ended(), Some(Ended::Copy(_))));
        assert_eq!(clipboard.uncopied(), None, "a copy says nothing");
    }

    /// ADR 0023 (pure): the monitor knows the number and the size of the
    /// newest copy a session gave notice of, and of no other session's.
    #[test]
    fn the_newest_copy_of_a_session_is_known_by_number_and_size() {
        let mut clipboard = knowing();
        assert_eq!(clipboard.known(&id(1)), Some((1, 5)));
        assert_eq!(clipboard.known(&id(2)), Some((1, 3)));
        assert_eq!(clipboard.known(&id(3)), None);
        clipboard.noticed(&id(1), &made(4, 9), "a");
        assert_eq!(clipboard.known(&id(1)), Some((4, 9)));
        clipboard.opened(&id(3));
        assert_eq!(clipboard.known(&id(3)), None, "connected, with no copy");
        clipboard.forget(&id(1));
        assert_eq!(clipboard.known(&id(1)), None);
    }

    /// ADR 0023 (pure): a session that cannot be asked, has no copy known, or
    /// holds one larger than this monitor's limit ends the run at once, and
    /// is never asked.
    #[test]
    fn a_run_that_cannot_succeed_ends_without_asking() {
        let now = epoch();
        let large = "Copy too large for this monitor (2.1 KiB, limit 2 KiB)";
        let mut clipboard = knowing();
        clipboard.noticed(&id(2), &made(2, 2049), "b");
        let cases = [
            (1, Reach::Unreachable, UNREACHABLE),
            (1, Reach::Finished, WENT),
            (3, Reach::Connected, NO_COPY),
            (3, Reach::Unreachable, UNREACHABLE),
            (3, Reach::Finished, NO_COPY),
            (2, Reach::Connected, large),
        ];
        for (session, reach, why) in cases {
            clipboard.run(&id(session), reach, now);
            assert_eq!(clipboard.due(), None, "{why}");
            assert_eq!(clipboard.ended(), said(why));
            assert!(!clipboard.fetching(now + Duration::from_secs(5)));
        }
        clipboard.noticed(&id(2), &made(3, 2048), "b");
        assert_eq!(run(&mut clipboard, 2, now), Some(id(2)), "at the limit");
    }

    /// ADR 0023 (pure): the monitor applies its limit to the size an answer
    /// states, and the size stated to the bytes that arrive. Over either, and
    /// at an end before the size stated, an answer that names no copy, or
    /// bytes that follow no answer, the run ends with nothing handed over.
    #[test]
    fn a_pull_that_breaks_its_bounds_hands_over_nothing() {
        let overstated = "Copy too large for this monitor (2.1 KiB, limit 2 KiB)";
        let mut clipboard = knowing();
        run(&mut clipboard, 1, epoch());
        clipboard.pulling(&id(1), Pulled::Answer(Some(copy(1, 2049))));
        assert_eq!(clipboard.ended(), said(overstated));
        clipboard.pulling(&id(1), chunk(b"abcde"));
        clipboard.pulling(&id(1), Pulled::End);
        assert_eq!(clipboard.ended(), None, "its bytes are discarded");

        let mut clipboard = arriving();
        clipboard.pulling(&id(1), chunk(b"abcde"));
        assert_eq!(clipboard.ended(), None, "exactly the size stated");
        clipboard.pulling(&id(1), chunk(b"f"));
        assert_eq!(clipboard.ended(), said(OVERRAN));
        clipboard.pulling(&id(1), Pulled::End);
        assert_eq!(clipboard.ended(), None);

        let mut clipboard = arriving();
        clipboard.pulling(&id(1), chunk(b"abcd"));
        clipboard.pulling(&id(1), Pulled::End);
        assert_eq!(clipboard.ended(), said(LOST));

        let mut clipboard = arriving();
        clipboard.pulling(&id(1), Pulled::Answer(Some(copy(1, 5))));
        assert_eq!(clipboard.ended(), said(LOST), "a second answer");

        for unanswered in [chunk(b"abcde"), Pulled::End] {
            let mut clipboard = knowing();
            run(&mut clipboard, 1, epoch());
            clipboard.pulling(&id(1), unanswered);
            assert_eq!(clipboard.ended(), said(LOST));
        }

        let mut clipboard = knowing();
        run(&mut clipboard, 1, epoch());
        clipboard.pulling(&id(1), Pulled::Answer(None));
        assert_eq!(clipboard.ended(), said(NO_COPY));
        assert_eq!(run(&mut clipboard, 1, epoch()), Some(id(1)));
    }

    /// ADR 0023 (pure): a Pull clipboard that is refused ends its run as the
    /// session's reach says, and so does one accepted with no result. An
    /// answer for no run changes nothing.
    #[test]
    fn a_refused_pull_ends_its_run_as_the_sessions_reach_says() {
        let cases = [
            (false, Reach::Connected, LOST),
            (false, Reach::Unreachable, UNREACHABLE),
            (false, Reach::Finished, WENT),
            (true, Reach::Connected, LOST),
        ];
        for (accepted, reach, why) in cases {
            let mut clipboard = knowing();
            run(&mut clipboard, 1, epoch());
            clipboard.answered(&id(2), false, reach);
            assert_eq!(clipboard.ended(), None, "another session's answer");
            clipboard.answered(&id(1), accepted, reach);
            assert_eq!(clipboard.ended(), said(why));
            assert_eq!(run(&mut clipboard, 1, epoch()), Some(id(1)));
        }
        let mut clipboard = arriving();
        clipboard.answered(&id(1), true, Reach::Connected);
        assert_eq!(clipboard.ended(), None, "its result came first");
        clipboard.answered(&id(3), false, Reach::Finished);
        assert_eq!(clipboard.ended(), None);
    }

    /// ADR 0023 (pure): a connection that ends during a pull says the copy
    /// did not arrive, or went with its session if that had ended; one that ends with no run for it says nothing. A
    /// removed session's run ends unsaid, and what was known of it goes.
    #[test]
    fn a_lost_connection_ends_its_run_and_a_removed_session_is_forgotten() {
        let mut clipboard = arriving();
        clipboard.pulling(&id(1), chunk(b"abc"));
        clipboard.lost(&id(2), Reach::Finished);
        assert_eq!(clipboard.ended(), None);
        clipboard.lost(&id(1), Reach::Connected);
        assert_eq!(clipboard.ended(), said(LOST));
        clipboard.pulling(&id(1), chunk(b"de"));
        clipboard.pulling(&id(1), Pulled::End);
        assert_eq!(clipboard.ended(), None);
        clipboard.opened(&id(1));
        assert_eq!(run(&mut clipboard, 1, epoch()), Some(id(1)));

        let mut clipboard = arriving();
        clipboard.lost(&id(1), Reach::Finished);
        assert_eq!(clipboard.ended(), said(WENT), "its session had ended");

        let mut clipboard = arriving();
        clipboard.forget(&id(3));
        assert!(clipboard.fetching(epoch() + Duration::from_secs(9)));
        clipboard.forget(&id(1));
        assert_eq!(clipboard.ended(), None);
        assert!(!clipboard.fetching(epoch() + Duration::from_secs(9)));
        clipboard.run(&id(1), Reach::Connected, epoch());
        assert_eq!(clipboard.ended(), said(NO_COPY), "nothing is known of it");
        assert_eq!(run(&mut clipboard, 2, epoch()), Some(id(2)));
    }

    /// ADR 0023 (pure): the monitor has room for one pull, and the newest run
    /// wins. A run for another session abandons an unfinished pull: its
    /// remaining bytes are discarded and nothing of it is handed over. A run
    /// that ends at once abandons it too.
    #[test]
    fn the_newest_run_wins_and_an_abandoned_pulls_bytes_are_discarded() {
        let mut clipboard = arriving();
        clipboard.pulling(&id(1), chunk(b"ab"));
        assert_eq!(run(&mut clipboard, 2, epoch()), Some(id(2)));
        clipboard.pulling(&id(1), chunk(b"cde"));
        clipboard.pulling(&id(1), Pulled::End);
        assert_eq!(clipboard.ended(), None, "the abandoned copy is not written");
        clipboard.pulling(&id(2), Pulled::Answer(Some(copy(1, 3))));
        clipboard.pulling(&id(2), chunk(b"two"));
        clipboard.pulling(&id(2), Pulled::End);
        let two: Box<[u8]> = Box::from(&b"two"[..]);
        assert_eq!(clipboard.ended(), Some(Ended::Copy(two)));

        let mut clipboard = arriving();
        clipboard.run(&id(3), Reach::Connected, epoch());
        assert_eq!(clipboard.ended(), said(NO_COPY));
        clipboard.pulling(&id(1), chunk(b"abcde"));
        clipboard.pulling(&id(1), Pulled::End);
        assert_eq!(clipboard.ended(), None);
    }

    /// ADR 0023 (pure): a second run for the same session is served by the
    /// pull in flight: nothing more is asked, and the one copy is handed over
    /// once.
    #[test]
    fn a_second_run_for_the_same_session_is_served_by_the_pull_in_flight() {
        let mut clipboard = arriving();
        clipboard.pulling(&id(1), chunk(b"ab"));
        assert_eq!(run(&mut clipboard, 1, epoch()), None);
        assert_eq!(clipboard.ended(), None);
        clipboard.pulling(&id(1), chunk(b"cde"));
        clipboard.pulling(&id(1), Pulled::End);
        let whole: Box<[u8]> = Box::from(&b"abcde"[..]);
        assert_eq!(clipboard.ended(), Some(Ended::Copy(whole)));

        let mut clipboard = knowing();
        assert_eq!(run(&mut clipboard, 1, epoch()), Some(id(1)));
        assert_eq!(run(&mut clipboard, 1, epoch()), None, "unanswered");
    }

    /// ADR 0023 (pure): a daemon serves one pull for each connection, so a
    /// run for a session whose abandoned pull is still in flight waits for it
    /// to end, by its end, an answer that names no copy, a refusal or a new
    /// connection, and asks only then. Nothing of the abandoned pull is
    /// handed over.
    #[test]
    fn a_run_waits_for_its_sessions_abandoned_pull_to_end() {
        let ends: [fn(&mut Clipboard); 5] = [
            |clipboard| clipboard.pulling(&id(1), Pulled::End),
            |clipboard| clipboard.pulling(&id(1), Pulled::Answer(None)),
            |clipboard| clipboard.answered(&id(1), false, Reach::Connected),
            |clipboard| clipboard.opened(&id(1)),
            |clipboard| {
                clipboard.lost(&id(1), Reach::Connected);
                clipboard.run(&id(1), Reach::Connected, epoch());
            },
        ];
        for (case, end) in ends.into_iter().enumerate() {
            let mut clipboard = arriving();
            assert_eq!(run(&mut clipboard, 2, epoch()), Some(id(2)));
            assert_eq!(run(&mut clipboard, 1, epoch()), None, "{case}");
            clipboard.pulling(&id(1), chunk(b"abcde"));
            clipboard.answered(&id(1), true, Reach::Connected);
            assert_eq!(clipboard.due(), None, "{case}: still in flight");
            end(&mut clipboard);
            assert_eq!(
                clipboard
                    .ended()
                    .filter(|ended| Some(ended) != said(LOST).as_ref()),
                None
            );
            assert_eq!(clipboard.due(), Some(id(1)), "{case}");
            clipboard.pulling(&id(1), Pulled::Answer(Some(copy(1, 5))));
            clipboard.pulling(&id(1), chunk(b"fresh"));
            clipboard.pulling(&id(1), Pulled::End);
            let fresh: Box<[u8]> = Box::from(&b"fresh"[..]);
            assert_eq!(clipboard.ended(), Some(Ended::Copy(fresh)), "{case}");
        }
    }

    /// ADR 0023 (pure): a run still unfinished a second after it began is
    /// fetching, from the run that began it, and no longer once it ends.
    #[test]
    fn a_run_unfinished_after_a_second_is_fetching() {
        let mut clipboard = knowing();
        let start = epoch();
        assert!(!clipboard.fetching(start + Duration::from_secs(9)));
        run(&mut clipboard, 1, start);
        assert!(!clipboard.fetching(start));
        assert!(!clipboard.fetching(start + Duration::from_millis(999)));
        assert!(clipboard.fetching(start + Duration::from_secs(1)));
        run(&mut clipboard, 1, start + Duration::from_secs(5));
        assert!(clipboard.fetching(start + Duration::from_secs(5)));
        clipboard.pulling(&id(1), Pulled::Answer(Some(copy(1, 5))));
        assert!(clipboard.fetching(start + Duration::from_secs(1)));
        clipboard.pulling(&id(1), chunk(b"abcde"));
        clipboard.pulling(&id(1), Pulled::End);
        assert!(!clipboard.fetching(start + Duration::from_secs(9)));
    }
}
