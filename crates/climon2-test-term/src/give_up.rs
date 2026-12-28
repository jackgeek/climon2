//! Give-up code: the one place a test touches real time. A test waits for
//! an effect with [`wait_for`], which polls until the effect is there. The
//! limit is minutes long and only ends a hung test: a test that is merely
//! slow, on a machine that gives it little CPU, never reaches it, and no
//! caller can choose a shorter one. `cargo test -p xtask --test
//! test_timing` holds this file to that.

use std::{
    thread,
    time::{Duration, Instant},
};

/// How long a wait lasts before its test is given up as hung.
const LIMIT: Duration = Duration::from_secs(300);

/// How long a wait for a whole run elsewhere lasts, such as a test run
/// again outside every job: that run's own waits give up first.
const RUN_LIMIT: Duration = Duration::from_secs(15 * 60);

/// The pause between two polls.
const PAUSE: Duration = Duration::from_millis(10);

/// The variable, and its value, that stand still the clock a session
/// daemon's start-up runs on: its starter's wait for it to become ready and
/// its own wait for its command to start, five seconds and four in the
/// product. One that a loaded machine starts late is no failure of a test
/// about something else (#1226). It goes in the environment of `c2 exec`,
/// which passes it on, or in that of a daemon the test starts itself. A
/// release archive has no such hook, and a test of the limits themselves
/// moves a clock of its own.
pub fn daemon_startup() -> (&'static str, String) {
    standing(climon2_platform::daemon::STARTUP_CLOCK)
}

/// [`daemon_startup`] for the next limit a slow machine meets: how long a
/// session waits for its first client, five seconds in the product (#1247).
/// A session whose daemon's own clock the test moves needs it not: without
/// this variable the wait runs on that clock, and the five seconds pass
/// only when the test says so.
pub fn first_attach() -> (&'static str, String) {
    standing(climon2_platform::daemon::ATTACH_CLOCK)
}

/// [`daemon_startup`] for the CLI's own deadlines (#1260): a new daemon's
/// readiness, how long `c2 kill` waits for its client, thirty seconds in
/// the product, and how long `c2 list`, `attach` and `kill` wait for each
/// session's daemon to answer their probe, two seconds in the product: a
/// daemon that answers later is left out of what they find (#2248). The client `c2 kill` starts runs on the same clock, so its
/// ten seconds for the Kill's answer stand still too.
pub fn cli_deadlines() -> (&'static str, String) {
    standing("CLIMON2_CLI_CLOCK")
}

/// Every limit that a slow machine can run into as a session starts or
/// `c2 kill` ends it, for the environment of each command a test runs.
pub fn session_limits() -> [(&'static str, String); 3] {
    [daemon_startup(), first_attach(), cli_deadlines()]
}

/// `variable`, naming [`standing_file`].
fn standing(variable: &'static str) -> (&'static str, String) {
    let file = standing_file()
        .to_str()
        .expect("a temporary folder in UTF-8");
    (variable, file.to_owned())
}

/// The name of the hook clock file that [`standing_file`] writes.
const STANDING: &str = "climon2-standing-clock";

/// A hook clock file that stands still from its first reading and that no
/// test moves (`climon2_platform::hook_clock`), in the system's temporary
/// folder. The first test process to need it writes it, whole, so no
/// reading finds it half written; the others find it there.
fn standing_file() -> &'static std::path::Path {
    static FILE: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();
    FILE.get_or_init(|| {
        let folder = std::env::temp_dir();
        let file = folder.join(STANDING);
        if std::fs::read_to_string(&file).is_ok_and(|text| text == "=0") {
            return file;
        }
        let written = folder.join(format!("{STANDING}.{}", std::process::id()));
        std::fs::write(&written, "=0").expect("write the standing clock");
        std::fs::rename(&written, &file).expect("place the standing clock");
        file
    })
}

/// Gives each read of `stream` the same limit: a peer that never answers
/// ends its test as hung, and one that is merely slow is waited for.
///
/// # Panics
///
/// When the stream takes no limit.
#[cfg(unix)]
pub fn limit_reads(stream: &std::os::unix::net::UnixStream) {
    stream
        .set_read_timeout(Some(LIMIT))
        .expect("limit the stream's reads");
}

/// [`limit_reads`] for the platform crate's local socket.
///
/// # Panics
///
/// When the stream takes no limit.
#[allow(
    dead_code,
    reason = "xtask's copies of this file read no local socket; discovery's tests do"
)]
pub fn limit_socket_reads(stream: &climon2_platform::runtime::SocketStream) {
    stream
        .set_read_timeout(Some(LIMIT))
        .expect("limit the stream's reads");
}

/// [`limit_reads`] for a TCP connection.
///
/// # Panics
///
/// When the stream takes no limit.
pub fn limit_tcp_reads(stream: &std::net::TcpStream) {
    stream
        .set_read_timeout(Some(LIMIT))
        .expect("limit the stream's reads");
}

/// The wall clock's time now, for the evidence a failed test leaves beside
/// a log, such as when a wait began and when it gave up (#158). It is no
/// timer: nothing a test asserts or waits on may depend on it.
#[allow(
    dead_code,
    reason = "xtask's copies of this file leave no evidence; the daemon's tests do"
)]
pub fn evidence_time() -> std::time::SystemTime {
    std::time::SystemTime::now()
}

/// What `poll` finds, polled until it finds something.
///
/// # Panics
///
/// When `poll` has found nothing after five minutes, naming `what` as the
/// thing waited for.
pub fn wait_for<T>(what: &str, poll: impl FnMut() -> Option<T>) -> T {
    let started = Instant::now();
    waiting(what, poll, || started.elapsed())
}

/// What `poll` finds, as [`wait_for`] gives it, for an action that can be
/// lost with no sign of it, such as keys typed while a client restores,
/// and that is harmless to repeat. `poll` is told to act again on its first
/// call and after every [`RETRY_POLLS`] empty ones: about a second at rest,
/// later on a loaded machine, which never fails the wait.
pub fn retrying<T>(what: &str, mut poll: impl FnMut(bool) -> Option<T>) -> T {
    let mut polls = 0_u32;
    wait_for(what, || {
        let again = polls.is_multiple_of(RETRY_POLLS);
        polls = polls.wrapping_add(1);
        poll(again)
    })
}

/// How many empty polls [`retrying`] waits before it acts again.
const RETRY_POLLS: u32 = 100;

/// What `poll` finds, polled until it finds something. Once five minutes
/// passed, `poll` is told so on its last call, `gave_up` true, so that it
/// can fail with what it saw, as a test that shows its screen or its logs
/// does; one that finds nothing even then fails here.
pub fn until<T>(mut poll: impl FnMut(bool) -> Option<T>) -> T {
    let started = Instant::now();
    loop {
        let gave_up = started.elapsed() >= LIMIT;
        if let Some(found) = poll(gave_up) {
            return found;
        }
        assert!(!gave_up, "gave up after {} s", LIMIT.as_secs());
        thread::sleep(PAUSE);
    }
}

/// What `poll` finds, polled until it finds something, or `None` once five
/// minutes passed: for a wait that reports a hung test as an error of its
/// own, showing what it waited on, as a terminal's wait shows its screen.
pub fn poll_for<T>(poll: impl FnMut() -> Option<T>) -> Option<T> {
    let started = Instant::now();
    polling(poll, || started.elapsed())
}

/// [`poll_for`] for a whole run elsewhere, such as a test run again outside
/// every job: `None` once fifteen minutes passed, so that the run's own
/// waits, each given up after five, end it first.
pub fn poll_for_run<T>(mut poll: impl FnMut() -> Option<T>) -> Option<T> {
    let started = Instant::now();
    loop {
        if let Some(found) = poll() {
            return Some(found);
        }
        if started.elapsed() >= RUN_LIMIT {
            return None;
        }
        thread::sleep(PAUSE);
    }
}

/// [`poll_for`], with the pause between polls cut short once `file` is
/// ready for `events` (as `poll(2)` takes them): a poll that drains a pipe,
/// terminal or socket runs again as soon as there is more for it, so the
/// test never paces what it reads.
#[cfg(unix)]
pub fn poll_ready_for<T>(
    file: &impl std::os::fd::AsRawFd,
    events: i16,
    mut poll: impl FnMut() -> Option<T>,
) -> Option<T> {
    let started = Instant::now();
    loop {
        if let Some(found) = poll() {
            return Some(found);
        }
        if started.elapsed() >= LIMIT {
            return None;
        }
        let mut descriptor = libc::pollfd {
            fd: file.as_raw_fd(),
            events,
            revents: 0,
        };
        // SAFETY: one valid `pollfd`, for the length of the call.
        unsafe { libc::poll(&mut descriptor, 1, PAUSE_MILLISECONDS) };
    }
}

/// [`PAUSE`] as `poll(2)` takes it.
#[cfg(unix)]
const PAUSE_MILLISECONDS: libc::c_int = 10;

/// The next message `from` gets, waited for.
///
/// # Panics
///
/// When none comes in five minutes, or every sender is gone first, naming
/// `what` as the message waited for.
pub fn received<T>(what: &str, from: &std::sync::mpsc::Receiver<T>) -> T {
    from.recv_timeout(LIMIT)
        .unwrap_or_else(|error| panic!("gave up waiting for {what}: {error}"))
}

/// Calls `sample` for ever, pausing [`SAMPLE_PAUSE`] after each call: the
/// pace of a background sampler, which has nothing to wait for and never
/// gives up.
#[allow(
    dead_code,
    reason = "xtask's copy of this file has no sampler; this crate's ownership does"
)]
pub fn sample_for_ever(mut sample: impl FnMut()) -> ! {
    loop {
        sample();
        thread::sleep(SAMPLE_PAUSE);
    }
}

/// The pause between two samples of [`sample_for_ever`].
const SAMPLE_PAUSE: Duration = Duration::from_millis(25);

/// Runs `give_up` once five minutes passed, unless the [`Watch`] is dropped
/// first: for a wait that blocks, as `waitpid(2)` does, and that giving up
/// ends by ending what it waits on.
pub fn watch(give_up: impl FnOnce() + Send + 'static) -> Watch {
    let (stop, stopped) = std::sync::mpsc::channel::<()>();
    thread::spawn(move || {
        if let Err(std::sync::mpsc::RecvTimeoutError::Timeout) = stopped.recv_timeout(LIMIT) {
            give_up();
        }
    });
    Watch(stop)
}

/// A [`watch`] that gives up nothing once dropped.
pub struct Watch(#[allow(dead_code)] std::sync::mpsc::Sender<()>);

/// What `poll` finds in the state `lock` guards, asked at once and again
/// each time `changed` is notified, or `None` once five minutes passed: a
/// wait that asks again as soon as a writer that changed the state lets it
/// go, so it sees a state that lasts only until the writer's next change,
/// as a poll at a pace may not.
#[allow(
    dead_code,
    reason = "xtask's copy of this file waits on no shared state; this crate's terminal does"
)]
pub fn notified_for<S, T>(
    lock: &std::sync::Mutex<S>,
    changed: &std::sync::Condvar,
    mut poll: impl FnMut(&S) -> Option<T>,
) -> Option<T> {
    let started = Instant::now();
    let mut state = lock
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    loop {
        if let Some(found) = poll(&state) {
            return Some(found);
        }
        let left = LIMIT.checked_sub(started.elapsed())?;
        state = changed
            .wait_timeout(state, left)
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .0;
    }
}

/// [`wait_for`] on the clock `waited` reads.
fn waiting<T>(what: &str, poll: impl FnMut() -> Option<T>, waited: impl Fn() -> Duration) -> T {
    polling(poll, waited)
        .unwrap_or_else(|| panic!("gave up waiting for {what} after {} s", LIMIT.as_secs()))
}

/// [`poll_for`] on the clock `waited` reads. The poll comes before the
/// limit, so a test starved past the limit still gets its last look.
fn polling<T>(mut poll: impl FnMut() -> Option<T>, waited: impl Fn() -> Duration) -> Option<T> {
    loop {
        if let Some(found) = poll() {
            return Some(found);
        }
        if waited() >= LIMIT {
            return None;
        }
        thread::sleep(PAUSE);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    /// A notified wait asks again on each notification, and returns what
    /// the state it waits for gives.
    #[test]
    fn a_notified_wait_returns_once_a_notified_state_holds() {
        let shared = (std::sync::Mutex::new(0), std::sync::Condvar::new());
        let found = thread::scope(|scope| {
            let seen = scope.spawn(|| {
                notified_for(&shared.0, &shared.1, |value| {
                    (*value == 3).then_some(*value)
                })
            });
            for value in 1..=3 {
                *shared.0.lock().unwrap() = value;
                shared.1.notify_all();
            }
            seen.join().unwrap()
        });
        assert_eq!(found, Some(3));
    }

    #[test]
    fn a_wait_returns_what_its_poll_finds() {
        let polls = Cell::new(0);
        let found = wait_for("the third poll", || {
            polls.set(polls.get() + 1);
            (polls.get() == 3).then_some("found")
        });
        assert_eq!((found, polls.get()), ("found", 3));
    }

    /// Each limit of a session runs on a clock that stands still: one file
    /// in the temporary folder that says so.
    #[test]
    fn each_limit_of_a_session_stands_still() {
        let file = std::env::temp_dir().join(STANDING);
        let file = file.to_str().unwrap().to_owned();
        let expected = [
            ("CLIMON2_DAEMON_STARTUP_CLOCK", file.clone()),
            ("CLIMON2_DAEMON_ATTACH_CLOCK", file.clone()),
            ("CLIMON2_CLI_CLOCK", file.clone()),
        ];
        assert_eq!(session_limits(), expected);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "=0");
    }

    #[cfg(unix)]
    #[test]
    fn a_limited_stream_gives_a_read_five_minutes() {
        let (stream, _peer) = std::os::unix::net::UnixStream::pair().unwrap();
        limit_reads(&stream);
        assert_eq!(
            stream.read_timeout().unwrap(),
            Some(Duration::from_secs(300))
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_limited_local_socket_gives_a_read_five_minutes() {
        let (stream, _peer) = std::os::unix::net::UnixStream::pair().unwrap();
        let socket = climon2_platform::runtime::SocketStream::from(stream.try_clone().unwrap());
        limit_socket_reads(&socket);
        assert_eq!(
            stream.read_timeout().unwrap(),
            Some(Duration::from_secs(300))
        );
    }

    #[test]
    fn a_limited_tcp_stream_gives_a_read_five_minutes() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let stream = std::net::TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        limit_tcp_reads(&stream);
        assert_eq!(
            stream.read_timeout().unwrap(),
            Some(Duration::from_secs(300))
        );
    }

    #[test]
    fn a_wait_just_short_of_five_minutes_goes_on() {
        let polls = Cell::new(0);
        let short = Duration::from_secs(300) - Duration::from_nanos(1);
        let found = waiting(
            "the second poll",
            || {
                polls.set(polls.get() + 1);
                (polls.get() == 2).then_some(polls.get())
            },
            || short,
        );
        assert_eq!(found, 2);
    }

    #[test]
    #[should_panic(expected = "gave up waiting for the prompt after 300 s")]
    fn a_wait_is_given_up_at_five_minutes_naming_what_it_waited_for() {
        waiting::<()>("the prompt", || None, || Duration::from_secs(300));
    }

    #[test]
    fn a_poll_given_up_at_five_minutes_finds_nothing() {
        let polls = Cell::new(0);
        let found = polling(
            || {
                polls.set(polls.get() + 1);
                None::<()>
            },
            || Duration::from_secs(300),
        );
        assert_eq!((found, polls.get()), (None, 1));
    }

    #[cfg(unix)]
    #[test]
    fn a_ready_poll_returns_what_it_reads_once_its_file_has_it() {
        use std::io::{Read, Write};
        let (reader, mut writer) = std::os::unix::net::UnixStream::pair().unwrap();
        reader.set_nonblocking(true).unwrap();
        let mut polls = 0;
        let found = poll_ready_for(&reader, libc::POLLIN, || {
            polls += 1;
            if polls == 2 {
                writer.write_all(b"x").unwrap();
            }
            let mut byte = [0];
            (&reader).read(&mut byte).ok().map(|_| byte[0])
        });
        assert_eq!((found, polls), (Some(b'x'), 2));
    }

    #[test]
    fn a_watch_dropped_in_time_gives_up_nothing() {
        let (gave_up, given) = std::sync::mpsc::channel();
        drop(watch(move || gave_up.send(()).unwrap()));
        assert!(given.recv().is_err(), "the watch gave up");
    }

    #[test]
    fn a_retrying_wait_acts_first_and_again_after_every_hundred_empty_polls() {
        let (mut polls, mut acts) = (0, Vec::new());
        let found = retrying("the third act", |again| {
            polls += 1;
            if again {
                acts.push(polls);
            }
            (acts.len() == 3).then_some(polls)
        });
        assert_eq!((found, acts), (201, vec![1, 101, 201]));
    }

    #[test]
    fn a_wait_until_returns_what_its_poll_finds_before_it_gives_up() {
        let mut polls = Vec::new();
        let found = until(|gave_up| {
            polls.push(gave_up);
            (polls.len() == 2).then_some("found")
        });
        assert_eq!((found, polls), ("found", vec![false, false]));
    }

    #[test]
    fn a_receipt_is_the_message_sent() {
        let (send, receive) = std::sync::mpsc::channel();
        send.send(5).unwrap();
        assert_eq!(received("the five", &receive), 5);
    }

    #[test]
    #[should_panic(expected = "gave up waiting for the reply: ")]
    fn a_receipt_with_no_sender_left_names_what_it_waited_for() {
        let (send, receive) = std::sync::mpsc::channel::<()>();
        drop(send);
        received("the reply", &receive);
    }

    #[test]
    fn a_poll_for_a_run_returns_what_it_finds() {
        assert_eq!(poll_for_run(|| Some(4)), Some(4));
    }

    #[test]
    fn a_poll_returns_what_it_finds() {
        assert_eq!(poll_for(|| Some(3)), Some(3));
    }

    #[test]
    fn a_starved_wait_still_takes_what_its_poll_finds() {
        let found = waiting("a late effect", || Some(7), || Duration::MAX);
        assert_eq!(found, 7);
    }
}
