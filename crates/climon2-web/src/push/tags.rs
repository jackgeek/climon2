//! The number that stands for each session in its notifications
//! (resolution #927, items 27 and 28; threat model, THR-16).
//!
//! A notification names its session by a number alone: 53 random bits,
//! drawn when the session is first told of, and the same for as long as
//! this web monitor runs, so that a device can replace the session's older
//! notification. A page that a tap opened gives the number back on a
//! connection that it signed in on, and only there is it read as a
//! session. It is kept in memory alone, so it means nothing to anybody
//! else, and nothing at all once the web monitor has stopped.
//!
//! One thread draws the numbers, the one that sends ([`Tags::of`]), and
//! the web monitor's loop only reads them ([`Tags::session`]).
use std::{
    collections::BTreeMap,
    io,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

/// The number of each session that was told of, by its session reference.
#[derive(Clone, Debug, Default)]
pub(crate) struct Tags(Arc<Mutex<BTreeMap<String, u64>>>);

impl Tags {
    /// The numbers. A thread that failed while it held them left them
    /// whole: each change is one insertion.
    fn held(&self) -> MutexGuard<'_, BTreeMap<String, u64>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The number that stands for `session`: the one it has, or else the
    /// one that `draw` gives now, which it has from then on. When none can
    /// be drawn the session has none.
    pub(super) fn of(
        &self,
        session: &str,
        draw: impl FnOnce() -> io::Result<u64>,
    ) -> io::Result<u64> {
        let mut held = self.held();
        if let Some(number) = held.get(session) {
            return Ok(*number);
        }
        let number = draw()?;
        held.insert(session.to_owned(), number);
        Ok(number)
    }

    /// The session reference of the session that `number` stands for, if
    /// it stands for one.
    pub(crate) fn session(&self, number: u64) -> Option<String> {
        let held = self.held();
        let mut found = held.iter().filter(|(_, held)| **held == number);
        found.next().map(|(session, _)| session.clone())
    }

    /// How many sessions have a number.
    #[cfg(test)]
    pub(super) fn count(&self) -> usize {
        self.held().len()
    }
}

#[cfg(test)]
mod tests {
    // WPUSH-09 of the web monitor acceptance documents, in the crate. Each
    // expectation is written from that row and from resolution #927, items
    // 27 and 28.
    use super::*;

    /// A session's number is drawn once, and stands for that session and
    /// for no other. A number that was never drawn stands for none.
    #[test]
    fn wpush_09_a_number_stands_for_the_one_session_it_was_drawn_for() {
        let tags = Tags::default();
        assert_eq!(tags.session(7), None);
        assert_eq!(tags.of("0b7c", || Ok(7)).unwrap(), 7);
        assert_eq!(tags.of("0b7d", || Ok(8)).unwrap(), 8);
        // It is drawn once: a later draw is not made.
        let again = tags.of("0b7c", || panic!("it has its number"));
        assert_eq!(again.unwrap(), 7);
        assert_eq!(tags.count(), 2);
        assert_eq!(tags.session(7).as_deref(), Some("0b7c"));
        assert_eq!(tags.session(8).as_deref(), Some("0b7d"));
        for other in [0, 6, 9, u64::MAX] {
            assert_eq!(tags.session(other), None, "{other}");
        }
        // Every holder of the numbers reads the same ones.
        assert_eq!(tags.clone().session(8).as_deref(), Some("0b7d"));
    }

    /// A session whose number cannot be drawn has none, and gets one when
    /// it can be.
    #[test]
    fn a_number_that_cannot_be_drawn_is_not_kept() {
        let tags = Tags::default();
        let failed = tags.of("0b7c", || Err(io::Error::other("no random bytes")));
        assert_eq!(failed.unwrap_err().to_string(), "no random bytes");
        assert_eq!(tags.count(), 0);
        assert_eq!(tags.of("0b7c", || Ok(3)).unwrap(), 3);
        assert_eq!(tags.session(3).as_deref(), Some("0b7c"));
    }

    /// The numbers outlive a thread that failed while it read them.
    #[test]
    fn the_numbers_outlive_a_thread_that_failed_with_them() {
        let tags = Tags::default();
        tags.of("0b7c", || Ok(7)).unwrap();
        let held = tags.clone();
        let failed = std::thread::spawn(move || {
            let _held = held.held();
            panic!("on purpose");
        });
        assert!(failed.join().is_err());
        assert_eq!(tags.session(7).as_deref(), Some("0b7c"));
    }
}
