//! The locks under which the file of paired browsers and the file of
//! passkeys are changed, and how long each of their users waits for one.
//! Nobody waits for one without a limit: a web monitor, or any other
//! program of the user, that hangs while it holds one would keep every
//! other user of the file waiting with it.
//!
//! - A lock is tried, never waited on: whoever wants it tries it again
//!   after a moment, for as long as its own rule says ([`had`]).
//! - **A command** waits [`WITHIN`] by its own clock, counted from its
//!   first wait and once for all the locks it takes ([`waits`]).
//! - **A turn of the web monitor** tries [`TRIES`] times more, a moment
//!   apart, and then goes on without the lock ([`briefly`]): a turn that
//!   waits serves nobody. A command holds a lock only while it reads one
//!   small file and replaces it, which is over long before that.
//! - Whoever does not have the lock in time changes nothing under it, and
//!   fails with the lock's name ([`late`]). Only `c2 web revoke --all`,
//!   which removes the files whole, goes on without one
//!   ([`crate::state::remove`]).
//! - Whoever waits for another program that has the file of paired browsers
//!   open, as Windows makes it wait (ADR 0025, decision 2), lets go of the
//!   lock meanwhile: each try takes it anew ([`patiently`]). So does whoever
//!   removes one of the files. A key file's replace waits inside the key
//!   store, for a second at most, and there the lock is held.
use crate::{clock::Clock, question::WITHIN};
use climon2_platform::{
    home_lock::{self, Held, Taken},
    patience::Patience,
    waiting::{self, Watch},
};
use std::{
    fmt, io,
    path::{Path, PathBuf},
    time::Duration,
};

/// How long one wait for a lock lasts before it is tried again.
const TICK: Duration = Duration::from_millis(20);

/// How many times more a turn of the web monitor tries a lock that
/// somebody holds: a tenth of a second in all.
const TRIES: u8 = 5;

/// The failure of a lock that somebody held to the end: it names the
/// lock.
#[derive(Debug)]
struct Unheld(PathBuf);

impl fmt::Display for Unheld {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(out, "{}: another program holds it", self.0.display())
    }
}

impl std::error::Error for Unheld {}

/// The lock `lock`, tried until it is had or `waits`, which waits a
/// moment before each further try, says that it is over. A failure names
/// it and is of the kind it was, and [`late`] knows the one of a lock
/// that somebody held to the end.
pub(crate) fn had(lock: &Path, waits: &mut dyn FnMut() -> bool) -> io::Result<Held> {
    loop {
        let taken = home_lock::take(lock).map_err(|error| {
            io::Error::new(error.kind(), format!("{}: {error}", lock.display()))
        })?;
        if let Taken::Held(held) = taken {
            return Ok(held);
        }
        if !waits() {
            let unheld = Unheld(lock.to_path_buf());
            return Err(io::Error::new(io::ErrorKind::WouldBlock, unheld));
        }
    }
}

/// Does `attempt`, which reads, replaces or removes `file` and is given the
/// lock `lock` or the failure to have it, again while another program holds
/// the file and `patience` lasts. The lock is waited for as `waits` says, the
/// first time before any of `patience` is spent.
pub(crate) fn patiently<T>(
    file: &Path,
    lock: &Path,
    waits: &mut dyn FnMut() -> bool,
    patience: &mut Patience,
    attempt: impl FnMut(io::Result<Held>) -> io::Result<T>,
) -> io::Result<T> {
    patience.attempt(file, each_with(lock, waits, attempt))
}

/// `attempt` with `lock` had for it now, and anew for each time after the
/// first: between two of them nobody holds it.
fn each_with<T>(
    lock: &Path,
    waits: &mut dyn FnMut() -> bool,
    mut attempt: impl FnMut(io::Result<Held>) -> T,
) -> impl FnMut() -> T {
    let mut first = Some(had(lock, waits));
    move || {
        let alone = first.take();
        attempt(alone.unwrap_or_else(|| had(lock, waits)))
    }
}

/// What a command says of `failed` when it is the failure of a lock that
/// somebody held for all of [`WITHIN`]: the lock, and how long it was
/// waited for. None for every other failure.
pub(crate) fn late(failed: &io::Error) -> Option<String> {
    let unheld = failed.get_ref()?.downcast_ref::<Unheld>()?;
    let within = WITHIN.as_secs();
    Some(format!(
        "{unheld} and did not let go of it within {within} seconds"
    ))
}

/// Waits a moment for a lock that somebody holds, as one turn of `clock`:
/// a command's wait. False, with nothing waited for, once `over` has
/// come: [`WITHIN`] from the first wait, which sets it.
pub(crate) fn waits(clock: &mut dyn Clock, over: &mut Option<Duration>) -> bool {
    let now = clock.now().monotonic;
    now < *over.get_or_insert(now + WITHIN) && paused() && clock.turn_ended().is_ok()
}

/// The wait of one turn of the web monitor for a lock that somebody
/// holds: a moment, [`TRIES`] times, and then no more.
pub(crate) fn briefly() -> impl FnMut() -> bool {
    let mut left = TRIES;
    move || {
        let more = left.checked_sub(1);
        left = more.unwrap_or_default();
        more.is_some() && paused()
    }
}

/// Waits for one [`TICK`]. False when the wait failed.
fn paused() -> bool {
    waiting::wait(&mut [Watch::idle()], TICK).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::revoke::tests::{Folder, SECOND, Stepping};

    /// A lock that nobody holds is had at once, with nothing waited for,
    /// and is held for as long as the value lives.
    #[test]
    fn a_free_lock_is_had_at_once_and_held_while_the_value_lives() {
        let folder = Folder::new();
        let lock = folder.path().join("some.lock");
        let never = &mut || panic!("a free lock was waited for");
        let held = had(&lock, never).unwrap();
        assert!(had(&lock, &mut || false).is_err());
        drop(held);
        had(&lock, never).unwrap();
    }

    /// A lock that somebody holds is tried again after each wait, and had
    /// once it is let go. One that is held to the end is a failure that
    /// names it, and the only one that [`late`] speaks of.
    #[test]
    fn a_held_lock_is_tried_after_each_wait_until_the_waits_are_over() {
        let folder = Folder::new();
        let lock = folder.path().join("some.lock");
        let mut held = Some(home_lock::wait(&lock).unwrap());
        let mut waited = 0;
        let mut waits = || {
            waited += 1;
            if waited == 3 {
                held = None;
            }
            true
        };
        drop(had(&lock, &mut waits).unwrap());
        assert_eq!(waited, 3);

        let _held = home_lock::wait(&lock).unwrap();
        let mut left = 2;
        let failed = had(&lock, &mut || {
            left -= 1;
            left > 0
        });
        let failed = failed.unwrap_err();
        assert_eq!(left, 0, "it is tried once after each wait");
        let said = format!("{}: another program holds it", lock.display());
        assert_eq!(failed.to_string(), said);
        let late = late(&failed).unwrap();
        assert_eq!(
            late,
            format!("{said} and did not let go of it within 5 seconds")
        );
    }

    /// Each time has the lock, the first from before it: nobody holds it
    /// between two of them, and it is waited for again after that.
    #[test]
    fn each_time_has_the_lock_and_nobody_holds_it_between_two() {
        let folder = Folder::new();
        let lock = folder.path().join("some.lock");
        let free = || had(&lock, &mut || false).is_ok();
        let mut waited = 0;
        let mut waits = || {
            waited += 1;
            false
        };
        let mut has = each_with(&lock, &mut waits, |alone| alone.is_ok() && !free());
        assert!(!free(), "it is had before the first");
        assert!(has());
        assert!(free());
        assert!(has());
        assert!(free());
        let other = home_lock::wait(&lock).unwrap();
        assert!(!has());
        drop(other);
        assert!(has());
        drop(has);
        assert_eq!(waited, 1);
    }

    /// A lock that cannot be tried at all is a failure that names it, and
    /// no lock that was waited for in vain.
    #[test]
    fn a_lock_that_cannot_be_tried_is_not_one_that_was_held() {
        let folder = Folder::new();
        let lock = folder.path().join("some.lock");
        std::fs::create_dir(&lock).unwrap();
        let failed = had(&lock, &mut || panic!("it was waited for")).unwrap_err();
        assert!(
            failed
                .to_string()
                .starts_with(&format!("{}: ", lock.display()))
        );
        assert_eq!(failed.kind(), home_lock::take(&lock).unwrap_err().kind());
        assert_eq!(late(&failed), None);
        assert_eq!(late(&io::Error::other("else")), None);
        assert_eq!(late(&io::Error::from(io::ErrorKind::WouldBlock)), None);
    }

    /// A command waits 5 seconds by its clock from its first wait, and
    /// each wait is one turn of the clock. Then nothing more is waited
    /// for, by this lock or the next.
    #[test]
    fn a_command_waits_5_seconds_by_its_clock_for_all_its_locks() {
        let mut clock = Stepping::by(SECOND);
        let mut over = None;
        let waited: Vec<bool> = (0..7).map(|_| waits(&mut clock, &mut over)).collect();
        assert_eq!(waited, [true, true, true, true, true, false, false]);
        assert_eq!((clock.read, clock.ended), (7, 5));
    }

    /// A turn of the web monitor waits 5 times, whatever its clock says,
    /// and each turn begins anew.
    #[test]
    fn a_turn_of_the_web_monitor_waits_5_times_and_no_more() {
        for _turn in 0..2 {
            let mut waits = briefly();
            let waited: Vec<bool> = (0..8).map(|_| waits()).collect();
            assert_eq!(waited, [true, true, true, true, true, false, false, false]);
        }
    }
}
