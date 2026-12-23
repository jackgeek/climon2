//! `c2 web revoke --all` (resolution #1142, items 1, 4, 5, 14 and 15;
//! resolution #236, item 16): one command after which no browser is
//! paired with the climon2 home, no passkey is kept, no pairing code is
//! good and no web view is connected. It asks nothing first.
//!
//! - **The files go first.** The file of paired browsers, the file of
//!   passkeys, the file of notification subscriptions and the
//!   notification key are removed before any web monitor is spoken to
//!   and before anything is waited for: a web monitor that hangs may hold
//!   the locks under which the first two are changed, and keeps neither
//!   of them. From then on nothing a browser signs is accepted, by a web monitor that
//!   runs or by one that is started later. A command that is ended at any
//!   moment after that leaves nobody paired.
//! - **Then a web monitor that runs is asked to read its files again**
//!   ([`crate::question`]): it closes every web view, ends the pairing
//!   code that is out and lets go of the subscriptions and the key it
//!   held, before it answers. The request and the opening before it are
//!   the same in every version, so this works with a web monitor of any
//!   other version too, which is never stopped for being one.
//! - **A web monitor that does not confirm is stopped.** It has 5
//!   seconds by the command's clock, counted once from the start of the
//!   command. Then its process is killed, when it is known for certain
//!   to be this home's web monitor ([`crate::holder`]), and the command
//!   says so, and that a session it controlled may have ended with it:
//!   an ordinary session that nothing else was attached to ends with the
//!   monitor that controlled it. A kept session runs on. When the
//!   process cannot be known for certain nothing is stopped, the command
//!   says so and fails with the climon2 error code.
//! - **The files are looked at once more**, after the web monitor
//!   confirmed or ended: what it wrote between the removal and that
//!   moment goes too. This time the locks are waited for, for 5 seconds
//!   at most. One that somebody else still holds is a failure: it may
//!   write what it read before. When a web monitor that confirmed had written
//!   something, it is asked again, within the same 5 seconds.
//! - **Running it again ends in the same state**, after a failure or
//!   after it was ended half way: what is gone stays gone, and what is
//!   left is done.
//! - The web preferences file is not among the files of paired browsers
//!   and stays as it is (resolution #1136, item 31).
//!
//! Whether a web monitor runs is said by the home's web monitor lock
//! alone ([`crate::state::holder`]): a state file that a web monitor
//! which was killed left behind is no web monitor.
use crate::{
    Error, browsers,
    clock::{self, Clock},
    holder::{self, Stop},
    passkeys::Passkeys,
    push,
    question::{self, WITHIN},
    revoke::failure,
    state,
};
use climon2_core::layout::HomeLayout;
use climon2_platform::{
    process, randomness,
    waiting::{self, Watch},
};
use std::{
    io::{self, Write},
    path::Path,
    time::Duration,
};

/// How long one wait for a lock lasts before it is tried again.
const TICK: Duration = Duration::from_millis(20);

/// What the command says once the files are gone.
const REMOVED: &str = "Every paired browser is revoked. Every passkey and notification \
                       subscription is removed, and the notification key with them.";
/// What it says of a web monitor that confirmed.
const CONFIRMED: &str = "The web monitor closed every web view and ended any pairing code.";
/// What it says when none runs.
const NONE_RUNS: &str = "No web monitor is running.";

/// Why the command fails when a web monitor runs, did not confirm and is
/// not known for certain.
const UNKNOWN: &str = "a web monitor of this climon2 home runs and did not confirm, and its \
                       process could not be told for certain from every other, so nothing was \
                       stopped. No browser can sign in again, but a web view that is connected \
                       may stay connected until that web monitor stops. Stop it, then run c2 web \
                       revoke --all again";

/// What became of the home's web monitor.
#[derive(Debug, Eq, PartialEq)]
enum Ended {
    /// None runs.
    NoneRuns,
    /// It said that it read its files again.
    Confirmed,
    /// It did not confirm, and its process, with this process ID, was
    /// killed.
    Stopped(u32),
}

impl Ended {
    /// What the command says of it.
    fn line(&self) -> String {
        match self {
            Self::NoneRuns => NONE_RUNS.to_owned(),
            Self::Confirmed => CONFIRMED.to_owned(),
            Self::Stopped(pid) => format!(
                "The web monitor did not confirm, so its process ({pid}) was killed. A session \
                 that it controlled may have ended with it."
            ),
        }
    }
}

/// Runs `c2 web revoke --all` in the canonical climon2 home `home`.
/// Returns 0 once nobody is paired and no web view is connected; every
/// other ending is a failure with the climon2 error code and its reason.
pub(crate) fn revoke_all(home: &Path) -> Result<u32, Error> {
    let folder = HomeLayout::at(home).map_err(failure)?.web();
    let mut clock = clock::web_clock();
    carried(
        &folder,
        clock.as_mut(),
        &mut io::stdout(),
        &mut process::stop,
    )
}

/// Removes everything that pairs a browser from the `web` folder
/// `folder`, shuts out a web monitor that runs there, waiting for it by
/// `clock` and stopping it with `stop` when it does not confirm, and says
/// on `said` what was done.
fn carried(
    folder: &Path,
    clock: &mut dyn Clock,
    said: &mut dyn Write,
    stop: Stop<'_>,
) -> Result<u32, Error> {
    let until = question::deadline(clock);
    // What this could not remove, the removal after it cannot either.
    let _ = removed(folder, &mut || false);
    loop {
        let web = shut(folder, clock, until, stop);
        let mut over = None;
        let removed = removed(folder, &mut || waits(clock, &mut over));
        if !again(&web, &removed) {
            return ended(web, removed, said);
        }
    }
}

/// Waits a moment for a lock that somebody holds, as one turn of `clock`.
/// False, with nothing waited for, once `over` has come: [`WITHIN`] from
/// the first wait, which sets it.
fn waits(clock: &mut dyn Clock, over: &mut Option<Duration>) -> bool {
    let now = clock.now().monotonic;
    now < *over.get_or_insert(now + WITHIN)
        && waiting::wait(&mut [Watch::idle()], TICK).is_ok()
        && clock.turn_ended().is_ok()
}

/// Removes the file of paired browsers, the file of passkeys and what
/// sends notifications from `folder`, waiting with `waits` for a lock that
/// somebody holds. Each removal stands for itself: one that fails does
/// not keep the others from being done, and the first failure is the one
/// given. True when anything was there.
fn removed(folder: &Path, waits: &mut dyn FnMut() -> bool) -> io::Result<bool> {
    let browsers = browsers::clear(folder, waits);
    let passkeys = Passkeys::of(folder, randomness::fill).clear(waits);
    let sending = push::forget(folder);
    Ok(browsers? | passkeys? | sending?)
}

/// Whether the web monitor is asked again: it confirmed, and something
/// was in the files after that, which it had written since they were
/// removed. A web view of what it wrote may be connected then.
fn again(web: &Result<Ended, Error>, after: &io::Result<bool>) -> bool {
    match (web, after) {
        (Ok(Ended::Confirmed), Ok(found)) => *found,
        _ => false,
    }
}

/// Shuts out the web monitor that runs in `folder`, whose files are gone:
/// asks it to read them again and waits until `until` comes by `clock`
/// for its answer. One that does not confirm is stopped with `stop`,
/// when it is known for certain, and is a failure when it is not.
fn shut(
    folder: &Path,
    clock: &mut dyn Clock,
    until: Duration,
    stop: Stop<'_>,
) -> Result<Ended, Error> {
    if question::confirmed(folder, clock, until) {
        return Ok(Ended::Confirmed);
    }
    match state::holder(folder) {
        Ok(None) => Ok(Ended::NoneRuns),
        Ok(Some(note)) => stopped(folder, &note, clock, stop),
        Err(_) => Err(failure(UNKNOWN)),
    }
}

/// Stops, with `stop`, the web monitor that runs in `folder` and did not
/// confirm, whose lock has the note `note`, when it is known for
/// certain. One that is not is a failure, and nothing is stopped.
fn stopped(
    folder: &Path,
    note: &str,
    clock: &mut dyn Clock,
    stop: Stop<'_>,
) -> Result<Ended, Error> {
    let web = holder::known(folder, note).ok_or_else(|| failure(UNKNOWN))?;
    let pid = web.pid();
    match web.stop(stop, clock) {
        Ok(true) => Ok(Ended::Stopped(pid)),
        Ok(false) => Ok(Ended::NoneRuns),
        Err(error) => Err(unstopped(&error)),
    }
}

/// Why the command fails when the web monitor could not be stopped, for
/// `error`.
fn unstopped(error: &io::Error) -> Error {
    failure(format!(
        "a web monitor of this climon2 home runs, did not confirm and could not be stopped: \
         {error}. No browser can sign in again, but a web view that is connected may stay \
         connected until that web monitor stops"
    ))
}

/// How the command ends, when `web` is what became of the web monitor
/// and `removed` what became of the files: it says on `said` what was
/// done, and fails with what was not, the files first.
fn ended(
    web: Result<Ended, Error>,
    removed: io::Result<bool>,
    said: &mut dyn Write,
) -> Result<u32, Error> {
    if let Ok(web) = &web {
        say(web, removed.is_ok(), said)?;
    }
    removed.map_err(|error| kept(&error))?;
    web.map(|_| 0)
}

/// Says on `said` that everything is removed, when `removed` says so,
/// and what became of the web monitor, `web`.
fn say(web: &Ended, removed: bool, said: &mut dyn Write) -> io::Result<()> {
    if removed {
        writeln!(said, "{REMOVED}")?;
    }
    writeln!(said, "{}", web.line())
}

/// Why the command fails when a file could not be removed, for `error`.
fn kept(error: &io::Error) -> Error {
    failure(format!(
        "not everything could be removed, so a browser may still be paired or a passkey kept: \
         {error}"
    ))
}

#[cfg(test)]
mod tests {
    // WREV-02 and WCMD-05 of the web monitor acceptance documents, at
    // Contract. Each expectation is written from those rows, from
    // resolution #1142, items 14 to 16, and from the web-control
    // protocol's Opening and `reread`.
    use super::*;
    use crate::{
        key::tests::{BASE_POINT, DOUBLED},
        page,
        pairing::tests::browser,
        passkeys::tests::{counted, passkey},
        push::tests::{KEY_FILE, SUBSCRIPTIONS_FILE},
        revoke::tests::{Folder, SECOND, Stepping, THEN},
        state::{LOCK, Running, StateFile},
    };
    use climon2_platform::{
        home_lock::{self, Held, Taken},
        runtime::{self, SocketListener, SocketStream},
    };
    use std::{
        cell::RefCell,
        fs,
        io::{BufRead, BufReader},
        sync::mpsc::{self, Receiver},
        thread::{self, JoinHandle},
    };

    const HELLO: &str = "{\"type\":\"hello\",\"build\":\"0123456789abcdef\",\"version\":\"0.4.0\"}";
    const DONE: &str = "{\"type\":\"reread_done\"}";

    /// A `web` folder with two paired browsers, a passkey, a subscription
    /// file and a notification key: everything the command removes.
    fn full() -> Folder {
        let folder = Folder::new();
        fill(folder.path());
        folder
    }

    fn fill(folder: &Path) {
        for added in [browser(BASE_POINT, "Phone"), browser(DOUBLED, "Laptop")] {
            browsers::add(folder, &added, THEN).unwrap();
        }
        let passkeys = Passkeys::of(folder, counted);
        passkeys.begin().unwrap();
        passkeys.add(passkey(&[1], "Key")).unwrap();
        fs::write(folder.join(SUBSCRIPTIONS_FILE), "{}").unwrap();
        fs::write(folder.join(KEY_FILE), [7; 32]).unwrap();
    }

    /// Which of the four files the command removes are in `folder`.
    fn left(folder: &Path) -> Vec<&'static str> {
        let all = [
            "browsers.json",
            "passkeys.json",
            SUBSCRIPTIONS_FILE,
            KEY_FILE,
        ];
        let there = all.into_iter().filter(|name| folder.join(name).exists());
        there.collect()
    }

    /// A stop that must not be asked for.
    fn never(pid: u32, _started: u64) -> io::Result<bool> {
        panic!("the process {pid} was to be stopped");
    }

    /// What the command did in `folder`: how it ended, and what it said.
    fn run(folder: &Path, clock: &mut Stepping, stop: Stop<'_>) -> (Result<u32, String>, String) {
        let mut said = Vec::new();
        let ended = carried(folder, clock, &mut said, stop);
        let ended = ended.map_err(|error| {
            assert_eq!(error.code, 125);
            error.to_string()
        });
        (ended, String::from_utf8(said).unwrap())
    }

    /// The state file and the held lock of a web monitor's stand-in that
    /// runs in `folder` and listens at `folder`'s `web.sock`. Its lock's
    /// note names the process `pid`.
    struct Standing {
        _state: StateFile,
        _lock: Held,
    }

    fn standing(folder: &Path, pid: u32) -> (Standing, SocketListener) {
        let socket = folder.join("web.sock");
        let _ = fs::remove_file(&socket);
        let listener = runtime::bind(&socket).unwrap();
        let running = Running {
            pid,
            port: 7280,
            since: THEN.as_secs(),
            socket: socket.to_str().unwrap().to_owned(),
        };
        let Taken::Held(mut lock) = home_lock::take(&folder.join(LOCK)).unwrap() else {
            panic!("the lock was busy");
        };
        lock.note(&running.note()).unwrap();
        let state = StateFile::write(folder, &running, &[]).unwrap();
        let standing = Standing {
            _state: state,
            _lock: lock,
        };
        (standing, listener)
    }

    /// A stand-in that answers every `reread` with `reread_done`, after
    /// `before` was run with the number of the asking, from 1. It tells
    /// the test what each command sent.
    struct Answering {
        _standing: Standing,
        socket: std::path::PathBuf,
        asked: Receiver<String>,
        thread: Option<JoinHandle<()>>,
    }

    fn answering(folder: &Path, mut before: impl FnMut(usize) + Send + 'static) -> Answering {
        let (standing, listener) = standing(folder, std::process::id());
        let (told, asked) = mpsc::channel();
        let thread = thread::spawn(move || {
            for asking in 1.. {
                let (stream, _) = listener.accept().unwrap();
                let mut reader = BufReader::new(stream);
                let mut lines = String::new();
                reader.read_line(&mut lines).unwrap();
                if lines == "quit\n" {
                    return;
                }
                reader.read_line(&mut lines).unwrap();
                told.send(lines).unwrap();
                before(asking);
                let mut stream = reader.get_ref();
                writeln!(stream, "{HELLO}\n{DONE}").unwrap();
            }
        });
        Answering {
            _standing: standing,
            socket: folder.join("web.sock"),
            asked,
            thread: Some(thread),
        }
    }

    impl Answering {
        /// What each command sent, in order, once the stand-in is done.
        fn asked(mut self) -> Vec<String> {
            let mut last = SocketStream::connect(&self.socket).unwrap();
            last.write_all(b"quit\n").unwrap();
            self.thread.take().unwrap().join().unwrap();
            self.asked.try_iter().collect()
        }
    }

    /// The bytes of the opening and of the request, which never change.
    fn request() -> String {
        format!(
            "{{\"build\":\"{}\",\"type\":\"hello\"}}\n{{\"type\":\"reread\"}}\n",
            page::BUILD
        )
    }

    fn said(lines: &[&str]) -> String {
        lines.iter().map(|line| format!("{line}\n")).collect()
    }

    fn stopped_line(pid: u32) -> String {
        format!(
            "The web monitor did not confirm, so its process ({pid}) was killed. A session that \
             it controlled may have ended with it."
        )
    }

    /// WREV-02 (P16, C5, C14, C31): with no web monitor running every
    /// pairing, every passkey, the subscriptions and the notification
    /// key are removed, and nothing else: a file beside them, as the web
    /// preferences are, stays. Nothing is waited for. Running it again
    /// ends in the same state, and a home that never had a web monitor
    /// has nothing to remove and gets no folder. A state file that a
    /// killed web monitor left is no web monitor.
    #[test]
    fn wrev_02_with_no_web_monitor_the_files_go_and_nothing_else() {
        let folder = full();
        let beside = folder.path().parent().unwrap().join("web-preferences.json");
        fs::write(&beside, "{}").unwrap();
        fs::write(folder.path().join("web.log"), "kept").unwrap();
        let mut clock = Stepping::by(SECOND);
        let done = (Ok(0), said(&[REMOVED, NONE_RUNS]));
        assert_eq!(run(folder.path(), &mut clock, &mut never), done);
        assert_eq!(left(folder.path()), [] as [&str; 0]);
        assert_eq!(fs::read_to_string(&beside).unwrap(), "{}");
        assert_eq!(
            fs::read_to_string(folder.path().join("web.log")).unwrap(),
            "kept"
        );
        assert_eq!(clock.ended, 0, "nothing is waited for");
        assert_eq!(run(folder.path(), &mut clock, &mut never), done, "again");

        let socket = folder.path().join("web.sock");
        let running = Running {
            pid: std::process::id(),
            port: 7280,
            since: 5,
            socket: socket.to_str().unwrap().to_owned(),
        };
        let _left = StateFile::write(folder.path(), &running, &[]).unwrap();
        drop(runtime::bind(&socket).unwrap());
        fs::write(folder.path().join(LOCK), running.note()).unwrap();
        fill(folder.path());
        assert_eq!(run(folder.path(), &mut clock, &mut never), done);
        assert_eq!(left(folder.path()), [] as [&str; 0]);

        let missing = Folder::new();
        fs::remove_dir(missing.path()).unwrap();
        assert_eq!(run(missing.path(), &mut clock, &mut never), done);
        assert!(!missing.path().exists(), "no folder was made");
    }

    /// WREV-02, WCMD-05 (C14-15): a web monitor that hangs may hold the
    /// locks of both files as it does. The files are removed before
    /// anything is waited for, the web monitor is stopped at 5 seconds,
    /// its locks go with it, and the command succeeds.
    #[test]
    fn wrev_02_the_files_go_while_a_web_monitor_that_hangs_holds_their_locks() {
        let folder = full();
        let (standing, listener) = standing(folder.path(), std::process::id());
        let locks = ["browsers.lock", "passkeys.lock"].map(|lock| folder.path().join(lock));
        let mut hung = Some((
            standing,
            listener,
            locks.map(|lock| home_lock::wait(&lock).unwrap()),
        ));
        let path = folder.path().to_owned();
        let mut stop = move |_pid: u32, _started: u64| {
            assert_eq!(left(&path), [] as [&str; 0], "the files go first");
            drop(hung.take());
            Ok(true)
        };
        let mut clock = Stepping::by(SECOND);
        let done = (Ok(0), said(&[REMOVED, &stopped_line(std::process::id())]));
        assert_eq!(run(folder.path(), &mut clock, &mut stop), done);
        assert_eq!(left(folder.path()), [] as [&str; 0]);
    }

    /// C14: a lock that somebody else goes on holding keeps no file from
    /// being removed. It is waited for until 5 seconds are over by the
    /// clock, and then the command fails: whoever holds it may still
    /// write what it read before.
    #[test]
    fn a_lock_that_is_never_let_go_fails_the_command_and_keeps_no_file() {
        let folder = full();
        let _held = home_lock::wait(&folder.path().join("browsers.lock")).unwrap();
        let mut clock = Stepping::by(SECOND);
        let (ended, said) = run(folder.path(), &mut clock, &mut never);
        let why = ended.unwrap_err();
        assert!(why.contains("not everything could be removed"), "{why}");
        assert!(why.contains("browsers.lock"), "{why}");
        assert_eq!(said, format!("{NONE_RUNS}\n"));
        assert_eq!(left(folder.path()), [] as [&str; 0]);
        assert_eq!(clock.ended, 5, "a wait for each of the 5 seconds");
    }

    /// C15: when it cannot be told whether a web monitor runs, nothing is
    /// stopped and the command fails, with the files gone.
    #[cfg(unix)]
    #[test]
    fn a_web_monitor_lock_that_cannot_be_looked_at_is_not_read_as_nobody() {
        let folder = full();
        // It is never opened through a link.
        let elsewhere = folder.path().join("elsewhere");
        fs::write(&elsewhere, "").unwrap();
        std::os::unix::fs::symlink(&elsewhere, folder.path().join(LOCK)).unwrap();
        let (ended, said) = run(folder.path(), &mut Stepping::by(SECOND), &mut never);
        assert_eq!((ended, said.as_str()), (Err(UNKNOWN.to_owned()), ""));
        assert_eq!(left(folder.path()), [] as [&str; 0]);
    }

    /// WREV-02, WCMD-06 (C14, W12): a web monitor that runs is asked to
    /// read its files again, with the opening and the request that never
    /// change, once the files are gone. When it confirms nothing is
    /// stopped, whatever build it states.
    #[test]
    fn wrev_02_a_web_monitor_that_confirms_is_asked_once_the_files_are_gone() {
        let folder = full();
        let path = folder.path().to_owned();
        let web = answering(folder.path(), move |_| {
            assert_eq!(left(&path), [] as [&str; 0], "the files go first");
        });
        let mut clock = Stepping::by(Duration::ZERO);
        let done = (Ok(0), said(&[REMOVED, CONFIRMED]));
        assert_eq!(run(folder.path(), &mut clock, &mut never), done);
        assert_eq!(web.asked(), [request()]);
        assert_eq!(left(folder.path()), [] as [&str; 0]);
    }

    /// THR-14: what a web monitor wrote between the removal and its
    /// answer goes too, and it is asked again, so that a web view of what
    /// it wrote is closed as well. A file that it wrote is never left.
    #[test]
    fn thr_14_what_a_web_monitor_wrote_meanwhile_goes_and_it_is_asked_again() {
        let folder = full();
        let path = folder.path().to_owned();
        let web = answering(folder.path(), move |asking| {
            if asking == 1 {
                browsers::add(&path, &browser(BASE_POINT, "Late"), THEN).unwrap();
            }
        });
        let mut clock = Stepping::by(Duration::ZERO);
        let done = (Ok(0), said(&[REMOVED, CONFIRMED]));
        assert_eq!(run(folder.path(), &mut clock, &mut never), done);
        assert_eq!(left(folder.path()), [] as [&str; 0]);
        assert_eq!(web.asked(), [request(), request()]);
    }

    /// WCMD-05 (C14-15): a web monitor that does not confirm within 5
    /// seconds by the command's clock is stopped: the process that the
    /// system finds at its command socket and that its lock names, by
    /// its process ID and its start time. The files are gone before
    /// that, and what it wrote since goes after it. The command says
    /// that it was killed, and that a session may have ended with it.
    #[test]
    fn wcmd_05_a_web_monitor_that_does_not_confirm_is_stopped_at_5_seconds() {
        let folder = full();
        let own = std::process::id();
        let (_standing, listener) = standing(folder.path(), own);
        let listener = RefCell::new(Some(listener));
        let mut stops = Vec::new();
        let mut stop = |pid: u32, started: u64| {
            assert_eq!(left(folder.path()), [] as [&str; 0], "the files go first");
            // What a web monitor wrote before it ended.
            browsers::add(folder.path(), &browser(BASE_POINT, "Late"), THEN).unwrap();
            stops.push((pid, started));
            drop(listener.borrow_mut().take());
            Ok(true)
        };
        let mut clock = Stepping::by(SECOND);
        let done = (Ok(0), said(&[REMOVED, &stopped_line(own)]));
        assert_eq!(run(folder.path(), &mut clock, &mut stop), done);
        // The start, and one reading for each second up to the fifth.
        assert_eq!((clock.read, clock.ended), (6, 4));
        let started = process::start_time(own).unwrap().unwrap();
        assert_eq!(stops, [(own, started)]);
        assert_eq!(left(folder.path()), [] as [&str; 0]);
    }

    /// WCMD-05: the 5 seconds are counted once, from the start of the
    /// command: a web monitor that confirms and writes again each time is
    /// stopped when they are over.
    #[test]
    fn wcmd_05_the_5_seconds_are_counted_once() {
        let folder = full();
        let own = std::process::id();
        let (_standing, listener) = standing(folder.path(), own);
        let listener = RefCell::new(Some(listener));
        let mut stops = 0;
        let mut stop = |_: u32, _: u64| {
            stops += 1;
            drop(listener.borrow_mut().take());
            Ok(true)
        };
        // A clock that has passed the 5 seconds by its second reading.
        let mut clock = Stepping::by(5 * SECOND);
        let done = (Ok(0), said(&[REMOVED, &stopped_line(own)]));
        assert_eq!(run(folder.path(), &mut clock, &mut stop), done);
        assert_eq!((clock.read, clock.ended, stops), (2, 0, 1));
    }

    /// WCMD-05: a process is stopped only when it is known for certain to
    /// be this home's web monitor. A lock whose note names another
    /// process than the one at the command socket, a web monitor with no
    /// state file and one whose state file is damaged are not: nothing is
    /// stopped, the command says so and fails. The files are gone all the
    /// same.
    #[test]
    fn wcmd_05_a_process_that_is_not_known_for_certain_is_not_stopped() {
        let unknown = (Err(UNKNOWN.to_owned()), String::new());
        let other = std::process::id() + 1;
        let folder = full();
        let (standing, _listener) = standing(folder.path(), other);
        let mut clock = Stepping::by(SECOND);
        assert_eq!(run(folder.path(), &mut clock, &mut never), unknown);
        assert_eq!(left(folder.path()), [] as [&str; 0]);

        fill(folder.path());
        fs::write(folder.path().join("state.json"), "{").unwrap();
        assert_eq!(run(folder.path(), &mut clock, &mut never), unknown);
        assert_eq!(left(folder.path()), [] as [&str; 0]);

        fill(folder.path());
        let Standing { _state, _lock } = standing;
        drop(_state);
        assert_eq!(run(folder.path(), &mut clock, &mut never), unknown);
        assert_eq!(left(folder.path()), [] as [&str; 0]);
    }

    /// A web monitor that ended by itself before it could be stopped was
    /// not killed, and none runs. One that could not be stopped is a
    /// failure that says why.
    #[test]
    fn a_web_monitor_that_ended_by_itself_was_not_killed() {
        let folder = full();
        let (_standing, listener) = standing(folder.path(), std::process::id());
        let listener = RefCell::new(Some(listener));
        let mut gone = |_: u32, _: u64| {
            drop(listener.borrow_mut().take());
            Ok(false)
        };
        let mut clock = Stepping::by(SECOND);
        let done = (Ok(0), said(&[REMOVED, NONE_RUNS]));
        assert_eq!(run(folder.path(), &mut clock, &mut gone), done);

        let folder = full();
        let (_standing, _listener) = standing(folder.path(), std::process::id());
        let mut fails = |_: u32, _: u64| Err(io::Error::other("no leave to stop it"));
        let failed = "a web monitor of this climon2 home runs, did not confirm and could not be \
                      stopped: no leave to stop it. No browser can sign in again, but a web view \
                      that is connected may stay connected until that web monitor stops";
        assert_eq!(
            run(folder.path(), &mut clock, &mut fails),
            (Err(failed.to_owned()), String::new())
        );
        assert_eq!(left(folder.path()), [] as [&str; 0]);
    }

    /// Each removal stands for itself: a file that cannot be removed is a
    /// failure that names why, the others go all the same, and the web
    /// monitor is still asked. A lock that cannot be had keeps no file,
    /// and is a failure all the same. The command does not say that
    /// everything is removed then.
    #[test]
    fn what_cannot_be_removed_is_a_failure_and_the_rest_goes() {
        let folder = full();
        fs::remove_file(folder.path().join("browsers.lock")).unwrap();
        fs::create_dir(folder.path().join("browsers.lock")).unwrap();
        let web = answering(folder.path(), |_| {});
        let mut clock = Stepping::by(Duration::ZERO);
        let (ended, told) = run(folder.path(), &mut clock, &mut never);
        let failed = ended.unwrap_err();
        let kept = "not everything could be removed, so a browser may still be paired or a \
                    passkey kept: ";
        assert!(failed.starts_with(kept), "{failed}");
        assert!(failed.len() > kept.len(), "{failed}");
        assert_eq!(told, said(&[CONFIRMED]));
        assert_eq!(left(folder.path()), [] as [&str; 0]);
        assert_eq!(web.asked(), [request()]);

        // The passkeys alone.
        let folder = full();
        fs::remove_file(folder.path().join("passkeys.lock")).unwrap();
        fs::create_dir(folder.path().join("passkeys.lock")).unwrap();
        let mut clock = Stepping::by(SECOND);
        let (ended, told) = run(folder.path(), &mut clock, &mut never);
        assert!(ended.unwrap_err().starts_with(kept));
        assert_eq!(told, said(&[NONE_RUNS]));
        assert_eq!(left(folder.path()), [] as [&str; 0]);

        // What sends notifications alone.
        let folder = full();
        fs::remove_file(folder.path().join(KEY_FILE)).unwrap();
        fs::create_dir(folder.path().join(KEY_FILE)).unwrap();
        let (ended, _) = run(folder.path(), &mut clock, &mut never);
        assert!(ended.unwrap_err().starts_with(kept));
        assert_eq!(left(folder.path()), [KEY_FILE]);
    }
}
