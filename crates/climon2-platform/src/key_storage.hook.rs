//! Test hooks, compiled only with `test-hooks`, which release builds never
//! enable (ADR 0004), for the key store's retry, which is also that of every
//! file read or replaced through `crate::patience` (#1259): what is said here
//! of a key file holds for those. Only Windows retries
//! (`key_storage.retry.rs`), so only it reads them. The hooks themselves are
//! the same on every platform, and every platform's tests prove them.
//!
//! **The limit** ([`limit`]). On a busy machine a scanner can hold a key file
//! for longer than the retry's second, which must fail no test about
//! something else (#1258). So in a test build a retry lasts five minutes,
//! for every thread of every process, with nothing for a test to ask for. It
//! keeps the user's second where the test is what refuses the file, so that
//! waiting cannot help:
//!
//! - on a thread whose clock its test stood still;
//! - for a file the test says it refuses: with [`refusing`] in its own
//!   process, and with [`REFUSED`] in the environment of a command;
//! - where a folder stands at the key file's name, which no scanner causes.
//!
//! **The clock** ([`stand_still`]): the one a thread's retries run on, stood
//! still and moved by that thread's test. A test of a real holder then
//! proves the retry's second, or lets the holder go within it, without
//! measuring real time or racing a sleep (#798).

use std::{
    cell::RefCell,
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard, PoisonError},
    time::Duration,
};

/// How long a retry lasts in a test build: the limit that ends a hung test
/// (`climon2_test_term::give_up`).
const GIVE_UP: Duration = Duration::from_secs(300);

/// A variable in a command's environment that names the key file its test
/// refuses it.
pub const REFUSED: &str = "CLIMON2_KEY_FILE_REFUSED";

/// The key files this process's tests refuse, one entry for each
/// [`Refusing`].
static REFUSING: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

fn refusals() -> MutexGuard<'static, Vec<PathBuf>> {
    REFUSING.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Says, for as long as it is kept, that this process's test refuses a key
/// file.
#[derive(Debug)]
pub struct Refusing(PathBuf);

impl Drop for Refusing {
    fn drop(&mut self) {
        let mut refusals = refusals();
        if let Some(at) = refusals.iter().position(|path| *path == self.0) {
            refusals.swap_remove(at);
        }
    }
}

/// The test is about to refuse the key file at `path`: while the result is
/// kept, a retry of that file on any thread of this process lasts the user's
/// second.
pub fn refusing(path: &Path) -> Refusing {
    let path = resolved(path);
    refusals().push(path.clone());
    Refusing(path)
}

/// `path` with its folder resolved, so that two spellings of one key file
/// compare equal. The file itself may refuse to be opened.
fn resolved(path: &Path) -> PathBuf {
    let folder = path.parent().and_then(|folder| folder.canonicalize().ok());
    match (folder, path.file_name()) {
        (Some(folder), Some(name)) => folder.join(name),
        _ => path.to_owned(),
    }
}

/// How long a retry of the key file at `path` lasts in place of the user's
/// second; `None` keeps the second.
pub fn limit(path: &Path) -> Option<Duration> {
    let scanner = now().is_none() && !path.is_dir() && !refused(path);
    scanner.then_some(GIVE_UP)
}

/// Whether a test says it refuses the key file at `path`.
fn refused(path: &Path) -> bool {
    let path = resolved(path);
    let told = std::env::var_os(REFUSED).map(|named| resolved(Path::new(&named)));
    told.as_ref() == Some(&path) || refusals().contains(&path)
}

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
    use std::{fs, process::Command, rc::Rc};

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

    /// #1258: the limit is five minutes, for a file that is there and for
    /// one that is not.
    #[test]
    fn a_key_file_no_test_refuses_is_waited_for_five_minutes() {
        let folder = tempfile::tempdir().unwrap();
        let key = folder.path().join("key");
        assert_eq!(limit(&key), Some(Duration::from_secs(300)));
        fs::write(&key, b"secret key").unwrap();
        assert_eq!(limit(&key), Some(Duration::from_secs(300)));
    }

    /// A clock stood still keeps the second, so the tests of the second
    /// prove the user's.
    #[test]
    fn a_thread_whose_clock_stands_still_keeps_the_second() {
        stand_still(|_| Duration::ZERO);
        assert_eq!(limit(Path::new("key")), None);
    }

    /// A folder at the key file's name never goes away by itself.
    #[test]
    fn a_folder_at_a_key_files_name_keeps_the_second() {
        let folder = tempfile::tempdir().unwrap();
        assert_eq!(limit(folder.path()), None);
    }

    /// A refused file keeps the second on every thread, however its path is
    /// spelled, until the last refusal of it is dropped; no other file does.
    #[test]
    fn a_file_a_test_refuses_keeps_the_second_on_every_thread() {
        let folder = tempfile::tempdir().unwrap();
        fs::create_dir(folder.path().join("inner")).unwrap();
        let key = folder.path().join("key");
        let spelled = folder.path().join("inner").join("..").join("key");
        let seen = || std::thread::scope(|scope| scope.spawn(|| limit(&key)).join().unwrap());

        let first = refusing(&spelled);
        assert_eq!(seen(), None);
        let second = refusing(&key);
        assert!(limit(&folder.path().join("other")).is_some());
        drop(first);
        assert_eq!(seen(), None, "refused a second time");
        drop(second);
        assert!(seen().is_some());
    }

    /// A path whose folder does not resolve stands as it is spelled.
    #[test]
    fn a_refused_file_in_a_missing_folder_keeps_the_second() {
        let folder = tempfile::tempdir().unwrap();
        let missing = folder.path().join("missing");
        let _refusing = refusing(&missing.join("key"));
        assert_eq!(limit(&missing.join("key")), None);
        assert!(limit(&missing.join("other")).is_some());
    }

    /// Where the test below has its child look.
    const LOOK: &str = "CLIMON2_TEST_KEY_FILE";

    /// The child of the test below, and nothing in an ordinary run: fails
    /// when the file it looks at does not keep the second.
    #[test]
    fn child_keeps_the_second() {
        if let Some(path) = std::env::var_os(LOOK) {
            assert_eq!(limit(Path::new(&path)), None);
        }
    }

    /// A command keeps the second for the file its environment names, and
    /// for no other.
    #[test]
    fn a_command_keeps_the_second_for_the_file_its_environment_names() {
        let folder = tempfile::tempdir().unwrap();
        let (key, other) = (folder.path().join("key"), folder.path().join("other"));
        let keeps = |path: &Path| {
            let child = Command::new(std::env::current_exe().unwrap())
                .args(["child_keeps_the_second", "--test-threads=1"])
                .envs([(REFUSED, key.as_path()), (LOOK, path)])
                .output()
                .unwrap();
            let said = String::from_utf8_lossy(&child.stdout).into_owned();
            assert!(said.contains("running 1 test"), "{said}");
            child.status.success()
        };
        assert!(keeps(&key));
        assert!(!keeps(&other));
    }
}
