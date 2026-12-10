//! Test hook, compiled only with `test-hooks`, which release builds never
//! enable (ADR 0004): the clock a thread's key store retries run on, stood
//! still and moved by that thread's test. A test of a real holder then
//! proves the retry's second, or lets the holder go within it, without
//! measuring real time or racing a sleep (#798).
//!
//! Only Windows retries (`retry.rs`), so only its key store reads this
//! clock. The clock itself is the same on every platform, and every
//! platform's tests prove it.

use std::{cell::RefCell, time::Duration};

/// A clock that stands still between a retry's rests.
struct Still {
    /// What it reads, counted from when it first stood still.
    now: Duration,
    /// How many rests a retry has taken on it.
    rests: u32,
    /// Told each rest's number, counted from 1: how far it moves the clock.
    on_rest: Box<dyn FnMut(u32) -> Duration>,
}

impl Still {
    /// Takes one rest: tells `on_rest` its number and moves as it says.
    fn rest(&mut self) {
        self.rests += 1;
        let moved = (self.on_rest)(self.rests);
        self.now = self.now.saturating_add(moved);
    }
}

thread_local! {
    /// This thread's clock, once its test stood it still.
    static CLOCK: RefCell<Option<Still>> = const { RefCell::new(None) };
}

/// From now on every key store retry on this thread runs on a clock that
/// stands still, and rests without sleeping. At each rest `on_rest` is told
/// the rest's number, counted from 1, and says how far the clock moves: by
/// nothing, and the retry never runs out.
///
/// `on_rest` runs between two tries, so what it does to the file is what
/// the next try finds. It must not use a key store itself.
pub fn stand_still(on_rest: impl FnMut(u32) -> Duration + 'static) {
    let still = Still {
        now: Duration::ZERO,
        rests: 0,
        on_rest: Box::new(on_rest),
    };
    CLOCK.set(Some(still));
}

/// What this thread's clock reads, if its test stood it still.
pub fn now() -> Option<Duration> {
    CLOCK.with_borrow(|clock| clock.as_ref().map(|still| still.now))
}

/// Takes one rest on this thread's clock, if its test stood it still:
/// whether it did. A caller that hears `false` rests on the system's clock.
pub fn rest() -> bool {
    CLOCK.with_borrow_mut(|clock| clock.as_mut().map(Still::rest).is_some())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::RefCell, rc::Rc};

    const MILLISECOND: Duration = Duration::from_millis(1);

    /// A thread whose test stood nothing still has no clock here: its
    /// retries read the system's clock and rest on it.
    #[test]
    fn a_thread_that_stood_nothing_still_has_no_clock() {
        assert_eq!(now(), None);
        assert!(!rest());
        assert_eq!(now(), None);
    }

    /// The clock reads nothing passed until a rest moves it, and each rest
    /// moves it by what the test says for that rest's number.
    #[test]
    fn each_rest_tells_its_number_and_moves_the_clock_as_the_test_says() {
        let told = Rc::new(RefCell::new(Vec::new()));
        let heard = Rc::clone(&told);
        stand_still(move |nth| {
            heard.borrow_mut().push(nth);
            [999 * MILLISECOND, Duration::ZERO, MILLISECOND][(nth - 1) as usize]
        });
        assert_eq!(now(), Some(Duration::ZERO));
        assert!(told.borrow().is_empty(), "no rest yet");

        assert!(rest());
        assert_eq!(now(), Some(999 * MILLISECOND));
        assert!(rest());
        assert_eq!(now(), Some(999 * MILLISECOND), "it stands still");
        assert!(rest());
        assert_eq!(now(), Some(1000 * MILLISECOND));
        assert_eq!(*told.borrow(), [1, 2, 3]);
    }

    /// Standing the clock still again starts it over: nothing passed, and
    /// the next rest is the first.
    #[test]
    fn standing_still_again_starts_the_clock_over() {
        stand_still(|_| Duration::from_secs(5));
        assert!(rest());
        let first = Rc::new(RefCell::new(None));
        let heard = Rc::clone(&first);
        stand_still(move |nth| {
            heard.borrow_mut().get_or_insert(nth);
            Duration::MAX
        });
        assert_eq!(now(), Some(Duration::ZERO));
        assert!(rest());
        assert!(rest());
        assert_eq!(*first.borrow(), Some(1));
        assert_eq!(now(), Some(Duration::MAX), "the latest time, not a panic");
    }
}
