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
//! test itself refuses the file (`key_storage.hook.rs`).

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

/// `ERROR_INVALID_FUNCTION`.
const INVALID_FUNCTION: i32 = 1;
/// `ERROR_NOT_SUPPORTED`.
const NOT_SUPPORTED: i32 = 50;
/// `ERROR_INVALID_PARAMETER`.
const INVALID_PARAMETER: i32 = 87;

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
fn replace(waiting: &mut impl Waiting, attempt: impl FnMut() -> io::Result<()>) -> io::Result<()> {
    retry(waiting, held, attempt)
}

/// Replaces a key file with the new file `written`, as [`replace`] does.
/// `rename` goes by the handle that wrote the file, so there is no second
/// open for a holder to refuse. Once the file system has refused that as
/// unsupported, the file is closed and `move_closed`, which goes by name,
/// is tried instead, within the same limit.
///
/// It is closed first because Microsoft documents that an ordinary rename
/// fails for a file with open handles (`FILE_RENAME_INFORMATION`, "Special
/// rules for renaming open files"), and does not say how `MoveFileExW` opens
/// the file. From then on another program of the same user can hold the new
/// file without delete sharing, and is waited for as any holder is.
pub(super) fn replace_written<F>(
    waiting: &mut impl Waiting,
    written: F,
    mut rename: impl FnMut(&F) -> io::Result<()>,
    mut move_closed: impl FnMut() -> io::Result<()>,
) -> io::Result<()> {
    let mut open = Some(written);
    replace(waiting, || {
        if let Some(written) = &open {
            match rename(written) {
                Err(error) if unsupported(&error) => open = None,
                outcome => return outcome,
            }
        }
        move_closed()
    })
}

/// How a file system without POSIX-semantics renames refuses one.
fn unsupported(error: &io::Error) -> bool {
    let refusals = [INVALID_FUNCTION, NOT_SUPPORTED, INVALID_PARAMETER];
    error
        .raw_os_error()
        .is_some_and(|code| refusals.contains(&code))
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

/// [`Patience::attempt`](crate::patience::Patience::attempt) on Windows:
/// [`within`], on the clock and the limit the key store uses.
pub(crate) fn shared<T>(
    path: &Path,
    spent: &mut Duration,
    attempt: impl FnMut() -> io::Result<T>,
) -> io::Result<T> {
    within(&mut Real(path), spent, attempt)
}

/// Runs `attempt` until it goes through, fails for a reason a holder does
/// not explain, or the limit has passed, less the `spent` part of it, which
/// grows by the time this takes.
fn within<T>(
    waiting: &mut impl Waiting,
    spent: &mut Duration,
    attempt: impl FnMut() -> io::Result<T>,
) -> io::Result<T> {
    let started = waiting.now();
    let mut left = Left {
        waiting,
        spent: *spent,
    };
    let outcome = retry(&mut left, held, attempt);
    let took = left.now().saturating_sub(started);
    *spent = spent.saturating_add(took);
    outcome
}

/// What is left of a limit once `spent` of it has gone.
struct Left<'a, W> {
    waiting: &'a mut W,
    spent: Duration,
}

impl<W: Waiting> Waiting for Left<'_, W> {
    fn now(&self) -> Duration {
        self.waiting.now()
    }

    fn pause(&mut self, rest: Duration) {
        self.waiting.pause(rest);
    }

    fn limit(&self) -> Duration {
        self.waiting.limit().saturating_sub(self.spent)
    }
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

    /// The written file of a replace: whether it is still open, for a test to
    /// see after it was handed over.
    struct Written<'a>(&'a std::cell::Cell<bool>);

    impl Drop for Written<'_> {
        fn drop(&mut self) {
            self.0.set(false);
        }
    }

    /// Replaces a key file where the rename gives the outcomes in `renames`
    /// and then the move those in `moves`, each an error code or success, in
    /// order and all of them: the outcome's code, and the rests it took.
    fn replace_giving(renames: &[Option<i32>], moves: &[Option<i32>]) -> (Option<i32>, u32) {
        let outcome = |code: Option<i32>| code.map_or(Ok(()), |code| Err(os_error(code)));
        let open = std::cell::Cell::new(true);
        let (mut renames, mut moves) = (renames.iter(), moves.iter());
        let mut clock = Moved::new();
        let replaced = replace_written(
            &mut clock,
            Written(&open),
            |written| {
                assert!(written.0.get(), "renamed on the handle that wrote it");
                outcome(*renames.next().expect("no more renames"))
            },
            || {
                assert!(!open.get(), "moved only once the written file is closed");
                outcome(*moves.next().expect("no more moves"))
            },
        );
        assert_eq!((renames.len(), moves.len()), (0, 0), "every try was made");
        assert!(!open.get(), "closed when the replace is over");
        let code = replaced
            .err()
            .map(|error| error.raw_os_error().expect("a code"));
        (code, clock.rests)
    }

    fn os_error(code: i32) -> io::Error {
        io::Error::from_raw_os_error(code)
    }

    /// ADR 0013, decision 4 (#1277): the new file is renamed on the handle
    /// that wrote it, again while a holder refuses, and never moved by name.
    #[test]
    fn a_written_file_is_renamed_on_its_own_handle() {
        assert_eq!(replace_giving(&[None], &[]), (None, 0));
        let refused_twice = [Some(SHARING_VIOLATION), Some(ACCESS_DENIED), None];
        assert_eq!(replace_giving(&refused_twice, &[]), (None, 2));
        for other in [2, 31, 34, 51, 86] {
            assert_eq!(replace_giving(&[Some(other)], &[]), (Some(other), 0));
        }
        let always = [Some(LOCK_VIOLATION); 101];
        assert_eq!(replace_giving(&always, &[]), (Some(LOCK_VIOLATION), 100));
    }

    /// ADR 0013, decision 4 (#1277): only a file system without the rename
    /// gets the move, with the written file closed first. The move is tried
    /// again for a holder, within the same second, and the rename is not.
    #[test]
    fn a_file_system_without_the_rename_gets_the_move_of_a_closed_file() {
        for unsupported in [INVALID_FUNCTION, NOT_SUPPORTED, INVALID_PARAMETER] {
            assert_eq!(replace_giving(&[Some(unsupported)], &[None]), (None, 0));
        }
        let renames = [Some(ACCESS_DENIED), Some(INVALID_PARAMETER)];
        let moves = [Some(ACCESS_DENIED), Some(SHARING_VIOLATION), None];
        assert_eq!(replace_giving(&renames, &moves), (None, 3));
        let always = [Some(ACCESS_DENIED); 100];
        assert_eq!(
            replace_giving(&renames, &always),
            (Some(ACCESS_DENIED), 100),
            "one second for both"
        );
        assert_eq!(
            replace_giving(&renames[1..], &[Some(INVALID_PARAMETER)]),
            (Some(INVALID_PARAMETER), 0),
            "the move has no fallback"
        );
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

    /// #1259: several files share one second. What one is waited for is
    /// gone for the next, and a file refused once the second has gone fails
    /// at once; one that is not refused is still read.
    #[test]
    fn several_files_share_one_second() {
        let mut clock = Moved::new();
        let mut spent = Duration::ZERO;
        let mut tries = 0;
        let read = within(&mut clock, &mut spent, || {
            tries += 1;
            if tries <= 40 { refuse() } else { Ok(()) }
        });
        assert!(read.is_ok());
        assert_eq!(spent, 40 * RETRY_EVERY);
        let refused = within(&mut clock, &mut spent, refuse);
        assert_eq!(refused.unwrap_err().raw_os_error(), Some(ACCESS_DENIED));
        assert_eq!((spent, clock.passed()), (RETRY_FOR, RETRY_FOR));
        assert!(within(&mut clock, &mut spent, refuse).is_err());
        assert!(within(&mut clock, &mut spent, || Ok(())).is_ok());
        assert_eq!((spent, clock.passed()), (RETRY_FOR, RETRY_FOR));
    }

    /// #1259: what is not a key file waits on the key store's clock.
    #[test]
    fn a_shared_retry_runs_on_the_key_stores_clock() {
        hook::stand_still(|_| 400 * MILLISECOND);
        let mut spent = Duration::ZERO;
        assert!(shared(Path::new("file"), &mut spent, refuse).is_err());
        assert_eq!(spent, Duration::from_millis(1200));
        assert_eq!(hook::now(), Some(spent));
        let mut seen = None;
        let read = shared(Path::new("file"), &mut spent, || {
            seen = hook::now();
            Ok("read")
        });
        assert_eq!((read.unwrap(), seen), ("read", hook::now()));
    }
}
