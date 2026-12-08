//! The retry a Windows key store gives a holder (ADR 0013, decisions 3 and
//! 4): an antivirus scanner, an indexer or a backup tool that has a key
//! file open refuses a read or a replace for as long as it holds the file,
//! so each is tried again for up to a second. Nothing here classes a
//! refusal as passing or lasting: time tells (#778, item 2).
//!
//! Only Windows retries. The rules are here, apart from the Windows calls,
//! so that every platform's tests prove them on a clock they move.

use super::Unsound;
use std::{io, time::Duration};

/// How long a read or a replace that a holder refuses is retried.
const RETRY_FOR: Duration = Duration::from_secs(1);
/// How long it rests between two tries.
const RETRY_EVERY: Duration = Duration::from_millis(10);

/// `ERROR_ACCESS_DENIED`.
const ACCESS_DENIED: i32 = 5;
/// `ERROR_SHARING_VIOLATION`.
const SHARING_VIOLATION: i32 = 32;
/// `ERROR_LOCK_VIOLATION`.
const LOCK_VIOLATION: i32 = 33;

/// The clock a retry runs on, and its rest between two tries.
pub(super) trait Waiting {
    /// The time now, counted from any fixed moment.
    fn now(&self) -> Duration;
    /// Lets `rest` pass.
    fn pause(&mut self, rest: Duration);
}

/// The process's own clock, resting on the calling thread.
#[cfg(windows)]
pub(super) struct Real;

#[cfg(windows)]
impl Waiting for Real {
    fn now(&self) -> Duration {
        crate::clock::monotonic()
    }

    fn pause(&mut self, rest: Duration) {
        std::thread::sleep(rest);
    }
}

/// Looks at a key file with `look` until it gives contents, absence or
/// damage, fails for a reason a holder does not explain, or a second has
/// passed: then the look's own error stands.
pub(super) fn read<T>(
    waiting: &mut impl Waiting,
    look: impl FnMut() -> Result<T, Unsound>,
) -> Result<T, Unsound> {
    let held =
        |unsound: &Unsound| matches!(unsound, Unsound::Unreadable(error) if holds_a_read(error));
    retry(waiting, held, look)
}

/// Replaces a key file with `attempt` until it goes through, fails for a
/// reason a holder does not explain, or a second has passed.
#[cfg_attr(not(windows), allow(dead_code))]
pub(super) fn replace(
    waiting: &mut impl Waiting,
    attempt: impl FnMut() -> io::Result<()>,
) -> io::Result<()> {
    retry(waiting, holds_a_replace, attempt)
}

/// Runs `attempt` until it succeeds, fails in a way `held` does not put
/// down to a holder, or [`RETRY_FOR`] has passed since the first try.
fn retry<T, E>(
    waiting: &mut impl Waiting,
    held: impl Fn(&E) -> bool,
    mut attempt: impl FnMut() -> Result<T, E>,
) -> Result<T, E> {
    let deadline = waiting.now().saturating_add(RETRY_FOR);
    loop {
        match attempt() {
            Err(error) if held(&error) && waiting.now() < deadline => waiting.pause(RETRY_EVERY),
            outcome => return outcome,
        }
    }
}

/// Access denied, a sharing violation or a lock violation: what a holder
/// of the file makes an open or a read fail with.
fn holds_a_read(error: &io::Error) -> bool {
    let code = error.raw_os_error();
    holds_a_replace(error) || code == Some(LOCK_VIOLATION)
}

/// A sharing violation or access denied: what a holder of the file makes a
/// replace fail with.
fn holds_a_replace(error: &io::Error) -> bool {
    let code = error.raw_os_error();
    code == Some(SHARING_VIOLATION) || code == Some(ACCESS_DENIED)
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: Duration = Duration::from_secs(7);
    const MILLISECOND: Duration = Duration::from_millis(1);

    /// A clock only its own rests move, and how many rests it took.
    struct Moved {
        now: Duration,
        rests: u32,
    }

    impl Moved {
        fn new() -> Self {
            let (now, rests) = (START, 0);
            Self { now, rests }
        }

        /// How long has passed on this clock.
        fn passed(&self) -> Duration {
            self.now - START
        }
    }

    impl Waiting for Moved {
        fn now(&self) -> Duration {
            self.now
        }

        fn pause(&mut self, rest: Duration) {
            self.now += rest;
            self.rests += 1;
        }
    }

    fn os(code: i32) -> Unsound {
        Unsound::Unreadable(io::Error::from_raw_os_error(code))
    }

    /// The code of the error that left a file unreadable.
    fn code(outcome: Result<&'static str, Unsound>) -> Option<i32> {
        match outcome {
            Err(Unsound::Unreadable(error)) => error.raw_os_error(),
            _ => panic!("the read is refused"),
        }
    }

    /// A read of a file a holder keeps for `held`, refusing with `refusal`,
    /// on a clock the retry's own rests move: its outcome and that clock.
    fn read_under_a_holder(held: Duration, refusal: i32) -> (Result<&'static str, Unsound>, Moved) {
        let clock = std::cell::RefCell::new(Moved::new());
        struct Shared<'a>(&'a std::cell::RefCell<Moved>);
        impl Waiting for Shared<'_> {
            fn now(&self) -> Duration {
                self.0.borrow().now()
            }
            fn pause(&mut self, rest: Duration) {
                self.0.borrow_mut().pause(rest);
            }
        }
        let look = || {
            if clock.borrow().passed() < held {
                return Err(os(refusal));
            }
            Ok("secret key")
        };
        let outcome = read(&mut Shared(&clock), look);
        (outcome, clock.into_inner())
    }

    /// #778, item 2: a read a holder refuses for less than a second
    /// succeeds, on each code a holder causes, at the first look after the
    /// holder lets go.
    #[test]
    fn a_read_refused_for_less_than_a_second_succeeds() {
        for refusal in [ACCESS_DENIED, SHARING_VIOLATION, LOCK_VIOLATION] {
            let held = RETRY_FOR - MILLISECOND;
            let (outcome, clock) = read_under_a_holder(held, refusal);
            assert!(matches!(outcome, Ok("secret key")), "{refusal}");
            assert_eq!(clock.passed(), RETRY_FOR, "{refusal}");
            let (outcome, clock) = read_under_a_holder(25 * MILLISECOND, refusal);
            assert!(matches!(outcome, Ok("secret key")), "{refusal}");
            assert_eq!(clock.passed(), 30 * MILLISECOND, "{refusal}");
        }
    }

    /// #778, item 2: a read refused for longer than a second fails with
    /// the error the last look got, once exactly a second has passed.
    #[test]
    fn a_read_refused_for_longer_than_a_second_fails_with_its_own_error() {
        for refusal in [ACCESS_DENIED, SHARING_VIOLATION, LOCK_VIOLATION] {
            let held = RETRY_FOR + MILLISECOND;
            let (outcome, clock) = read_under_a_holder(held, refusal);
            assert_eq!(code(outcome), Some(refusal));
            assert_eq!(clock.passed(), RETRY_FOR, "{refusal}");
            assert_eq!(clock.rests, 100, "{refusal}");
        }
    }

    /// Only a holder is waited for: a file that is absent, read, damaged,
    /// or unreadable for any other reason is one look.
    #[test]
    fn a_look_no_holder_explains_is_not_tried_again() {
        let mut clock = Moved::new();
        let absent: Result<Option<&str>, Unsound> = read(&mut clock, || Ok(None));
        assert!(matches!(absent, Ok(None)));
        let damaged = read(&mut clock, || Err::<(), _>(Unsound::Damaged("empty")));
        assert!(matches!(damaged, Err(Unsound::Damaged("empty"))));
        let not_supported = read(&mut clock, || Err::<&str, _>(os(50)));
        assert_eq!(code(not_supported), Some(50));
        let uncoded = Unsound::Unreadable(io::Error::other("no code"));
        let mut uncoded = Some(uncoded);
        let failed = read(&mut clock, || {
            Err::<&str, _>(uncoded.take().expect("one look"))
        });
        assert_eq!(code(failed), None);
        assert_eq!(clock.rests, 0);
    }

    /// ADR 0013, decision 4: a replace waits out a sharing violation or
    /// access denied for a second, and nothing else.
    #[test]
    fn a_replace_waits_a_second_for_a_holder_and_for_nothing_else() {
        for refusal in [ACCESS_DENIED, SHARING_VIOLATION] {
            let mut clock = Moved::new();
            let mut tries = 0;
            let replaced = replace(&mut clock, || {
                tries += 1;
                if tries < 3 {
                    return Err(io::Error::from_raw_os_error(refusal));
                }
                Ok(())
            });
            assert!(replaced.is_ok(), "{refusal}");
            assert_eq!(clock.passed(), 2 * RETRY_EVERY, "{refusal}");

            let mut clock = Moved::new();
            let refused = replace(&mut clock, || Err(io::Error::from_raw_os_error(refusal)));
            assert_eq!(refused.unwrap_err().raw_os_error(), Some(refusal));
            assert_eq!(clock.passed(), RETRY_FOR, "{refusal}");
        }
        for other in [LOCK_VIOLATION, 50] {
            let mut clock = Moved::new();
            let refused = replace(&mut clock, || Err(io::Error::from_raw_os_error(other)));
            assert_eq!(refused.unwrap_err().raw_os_error(), Some(other));
            assert_eq!(clock.rests, 0, "{other}");
        }
        let mut clock = Moved::new();
        let refused = replace(&mut clock, || Err(io::Error::other("no code")));
        assert_eq!(refused.unwrap_err().raw_os_error(), None);
        assert_eq!(clock.rests, 0);
    }
}
