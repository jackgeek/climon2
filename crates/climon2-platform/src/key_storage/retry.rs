//! The retry a Windows key store gives a holder (ADR 0013, decisions 3 and
//! 4): an antivirus scanner, an indexer or a backup tool that has a key
//! file open refuses a read or a replace for as long as it holds the file,
//! so each is tried again for up to a second, on the same three codes.
//! Nothing here classes a refusal as passing or lasting: time tells (#778,
//! item 2).
//!
//! Only Windows retries. The rules are here, apart from the Windows calls,
//! so that every platform's tests prove them on a clock they move.
//!
//! The second is the user's. A test build waits minutes instead, unless the
//! test itself refuses the file (`key_storage/hook.rs`).

use super::Unsound;
#[cfg(feature = "test-hooks")]
use super::hook;
use std::{io, path::Path, time::Duration};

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

/// The clock a retry runs on, its rest between two tries, and its limit.
pub(super) trait Waiting {
    /// The time now, counted from any fixed moment.
    fn now(&self) -> Duration;
    /// Lets `rest` pass.
    fn pause(&mut self, rest: Duration);
    /// How long after its first try the retry gives up, as things stand now.
    fn limit(&self) -> Duration;
}

/// What a retry of the key file at this path waits on: the process's own
/// clock, resting on the calling thread. In a test build a thread's test may
/// stand that clock still and move it, and the limit is the hook's.
pub(super) struct Real<'a>(pub(super) &'a Path);

impl Waiting for Real<'_> {
    fn now(&self) -> Duration {
        #[cfg(feature = "test-hooks")]
        if let Some(stood) = hook::now() {
            return stood;
        }
        crate::clock::monotonic()
    }

    fn pause(&mut self, rest: Duration) {
        #[cfg(feature = "test-hooks")]
        if hook::rest() {
            return;
        }
        std::thread::sleep(rest);
    }

    fn limit(&self) -> Duration {
        let Self(_path) = self;
        #[cfg(feature = "test-hooks")]
        if let Some(longer) = hook::limit(_path) {
            return longer;
        }
        RETRY_FOR
    }
}

/// Looks at a key file with `look` until it gives contents, absence or
/// damage, fails for a reason a holder does not explain, or its limit has
/// passed: then the look's own error stands.
pub(super) fn read<T>(
    waiting: &mut impl Waiting,
    look: impl FnMut() -> Result<T, Unsound>,
) -> Result<T, Unsound> {
    let refused = |unsound: &Unsound| matches!(unsound, Unsound::Unreadable(error) if held(error));
    retry(waiting, refused, look)
}

/// Replaces a key file with `attempt` until it goes through, fails for a
/// reason a holder does not explain, or its limit has passed.
pub(super) fn replace(
    waiting: &mut impl Waiting,
    attempt: impl FnMut() -> io::Result<()>,
) -> io::Result<()> {
    retry(waiting, held, attempt)
}

/// Replaces a key file with `rename` on the new file that `open` opens, as
/// [`replace`] does: a holder of the new file refuses the open as one of the
/// old file refuses the rename, and one limit covers both. The new file is
/// opened once.
pub(super) fn replace_with<F>(
    waiting: &mut impl Waiting,
    mut open: impl FnMut() -> io::Result<F>,
    mut rename: impl FnMut(&F) -> io::Result<()>,
) -> io::Result<()> {
    let mut opened = None;
    replace(waiting, || {
        let file = opened.take().map_or_else(&mut open, Ok)?;
        rename(opened.insert(file))
    })
}

/// Runs `attempt` until it succeeds, fails in a way `refused` does not put
/// down to a holder, or the limit has passed since the first try. The limit
/// is asked for at each refusal: a test may start to refuse the file, which
/// shortens it, after the retry began.
fn retry<T, E>(
    waiting: &mut impl Waiting,
    refused: impl Fn(&E) -> bool,
    mut attempt: impl FnMut() -> Result<T, E>,
) -> Result<T, E> {
    let started = waiting.now();
    loop {
        match attempt() {
            Err(error) if refused(&error) && !over(waiting, started) => waiting.pause(RETRY_EVERY),
            outcome => return outcome,
        }
    }
}

/// Whether the limit of a retry that began at `started` has passed.
fn over(waiting: &impl Waiting, started: Duration) -> bool {
    waiting.now() >= started.saturating_add(waiting.limit())
}

/// Access denied, a sharing violation or a lock violation: what a holder
/// of the file makes an open, a read or a replace fail with.
fn held(error: &io::Error) -> bool {
    let holders = [ACCESS_DENIED, SHARING_VIOLATION, LOCK_VIOLATION];
    error
        .raw_os_error()
        .is_some_and(|code| holders.contains(&code))
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: Duration = Duration::from_secs(7);
    const MILLISECOND: Duration = Duration::from_millis(1);

    /// A clock only its own rests move, how many rests it took, and the
    /// limit it gives after that many.
    struct Moved {
        now: Duration,
        rests: u32,
        limit: fn(u32) -> Duration,
    }

    impl Moved {
        /// A clock with the product's limit.
        fn new() -> Self {
            Self::limited(|_| RETRY_FOR)
        }

        fn limited(limit: fn(u32) -> Duration) -> Self {
            let (now, rests) = (START, 0);
            Self { now, rests, limit }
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

        fn limit(&self) -> Duration {
            (self.limit)(self.rests)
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
            fn limit(&self) -> Duration {
                self.0.borrow().limit()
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
        for other in [31, 34, 50] {
            let failed = read(&mut clock, || Err::<&str, _>(os(other)));
            assert_eq!(code(failed), Some(other));
        }
        let uncoded = Unsound::Unreadable(io::Error::other("no code"));
        let mut uncoded = Some(uncoded);
        let failed = read(&mut clock, || {
            Err::<&str, _>(uncoded.take().expect("one look"))
        });
        assert_eq!(code(failed), None);
        assert_eq!(clock.rests, 0);
    }

    /// ADR 0013, decision 4: a replace waits out access denied, a sharing
    /// violation or a lock violation for a second, as a read does, and
    /// nothing else.
    #[test]
    fn a_replace_waits_a_second_for_a_holder_and_for_nothing_else() {
        for refusal in [ACCESS_DENIED, SHARING_VIOLATION, LOCK_VIOLATION] {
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
        for other in [31, 34, 50] {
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

    /// ADR 0013, decision 4 (#1268): a holder of the new file refuses its
    /// open, and is waited for as one of the old file is, within the same
    /// second. The file is opened once, however often the rename is refused.
    #[test]
    fn a_replace_waits_one_second_for_a_holder_of_either_file() {
        for (opens_refused, renames_refused) in [(0, 2), (2, 0), (3, 4)] {
            let mut clock = Moved::new();
            let (mut opens, mut renames) = (0, 0);
            let open = || {
                opens += 1;
                if opens <= opens_refused {
                    return Err(io::Error::from_raw_os_error(SHARING_VIOLATION));
                }
                Ok("the new file")
            };
            let rename = |file: &&str| {
                assert_eq!(*file, "the new file");
                renames += 1;
                if renames <= renames_refused {
                    return refuse();
                }
                Ok(())
            };
            replace_with(&mut clock, open, rename).expect("both holders let go");
            assert_eq!((opens, renames), (opens_refused + 1, renames_refused + 1));
            assert_eq!(clock.rests, opens_refused + renames_refused);
        }

        let mut clock = Moved::new();
        let mut tries = 0;
        let open = || {
            tries += 1;
            if tries <= 50 {
                return Err(io::Error::from_raw_os_error(SHARING_VIOLATION));
            }
            Ok(())
        };
        let refused = replace_with(&mut clock, open, |()| refuse());
        assert_eq!(refused.unwrap_err().raw_os_error(), Some(ACCESS_DENIED));
        assert_eq!(clock.passed(), RETRY_FOR, "one second for both");

        let mut clock = Moved::new();
        let open = || Err::<(), _>(io::Error::from_raw_os_error(SHARING_VIOLATION));
        let refused = replace_with(&mut clock, open, |()| panic!("nothing is open"));
        assert_eq!(refused.unwrap_err().raw_os_error(), Some(SHARING_VIOLATION));
        assert_eq!(clock.passed(), RETRY_FOR);

        let mut clock = Moved::new();
        let absent = || Err::<(), _>(io::Error::from_raw_os_error(2));
        assert!(replace_with(&mut clock, absent, |()| Ok(())).is_err());
        assert_eq!(clock.rests, 0, "no holder explains an absent file");
    }

    /// What refuses every replace, as a holder does.
    fn refuse() -> io::Result<()> {
        Err(io::Error::from_raw_os_error(ACCESS_DENIED))
    }

    /// #1258: a longer limit holds to its end, and one that a test shortens
    /// while the retry runs ends it at the shorter one.
    #[test]
    fn a_retry_goes_by_the_limit_as_it_stands_at_each_refusal() {
        let minutes = |_| Duration::from_secs(300);
        let mut clock = Moved::limited(minutes);
        assert!(replace(&mut clock, refuse).is_err());
        assert_eq!(clock.passed(), Duration::from_secs(300));

        let shortened = |rests| Duration::from_secs(if rests < 5 { 300 } else { 1 });
        let mut clock = Moved::limited(shortened);
        assert!(replace(&mut clock, refuse).is_err());
        assert_eq!(clock.passed(), Duration::from_secs(1));
    }

    /// #1258: in a test build a key file nobody's test refuses is waited for
    /// five minutes, and one the test itself refuses for the user's second.
    #[test]
    fn a_test_build_waits_minutes_unless_the_test_refuses_the_file() {
        let folder = tempfile::tempdir().unwrap();
        let (ours, other) = (folder.path().join("ours"), folder.path().join("other"));
        let refusal = hook::refusing(&ours);
        assert_eq!(Real(&ours).limit(), Duration::from_secs(1));
        assert_eq!(Real(&other).limit(), Duration::from_secs(300));
        drop(refusal);
        assert_eq!(Real(&ours).limit(), Duration::from_secs(300));
    }

    /// ADR 0013, decision 4, on the clock and the limit the Windows key
    /// store uses: with that clock stood still, a replace is tried again
    /// 999 ms on, and has failed a millisecond later.
    #[test]
    fn a_retry_on_a_clock_stood_still_keeps_the_second() {
        hook::stand_still(|nth| Duration::from_millis(if nth == 1 { 999 } else { 1 }));
        let mut tries = 0;
        let refused = replace(&mut Real(Path::new("key")), || {
            tries += 1;
            refuse()
        });
        assert!(refused.is_err());
        assert_eq!(tries, 3);
        assert_eq!(hook::now(), Some(Duration::from_secs(1)));
    }

    /// With no clock stood still a retry runs on the process's own, and
    /// rests on it.
    #[test]
    fn a_retry_runs_on_the_processs_clock() {
        let before = crate::clock::monotonic();
        let mut real = Real(Path::new("key"));
        real.pause(RETRY_EVERY);
        let now = real.now();
        assert!(before + MILLISECOND < now && now <= crate::clock::monotonic());
    }
}
