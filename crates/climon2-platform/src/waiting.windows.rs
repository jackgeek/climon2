//! Waiting for readiness on Windows (#316; ADR 0003, "Multiplexing"):
//! `WSAPoll`, the `poll` of sockets, for sockets, and
//! `WaitForMultipleObjects` for waitable handles such as events. One wait
//! watches sockets or handles, never both: mixing them would need
//! `WSAEventSelect`, which ADR 0003 rejected. ConPTY and console handles get
//! threads of their own, which signal events (#321).
use super::Interest;
use crate::runtime::{SocketListener, SocketStream};
use std::{
    io,
    marker::PhantomData,
    os::windows::io::{AsRawHandle, AsRawSocket, AsSocket, BorrowedHandle, BorrowedSocket},
    time::Duration,
};
use windows_sys::Win32::{
    Foundation::{HANDLE, WAIT_FAILED, WAIT_OBJECT_0},
    Networking::WinSock::{
        POLLRDNORM, POLLWRNORM, SOCKET, SOCKET_ERROR, WSAGetLastError, WSAPOLLFD, WSAPoll,
    },
    System::SystemServices::MAXIMUM_WAIT_OBJECTS,
    System::Threading::{INFINITE, WaitForMultipleObjects, WaitForSingleObject},
};

/// `POLLIN` and `POLLOUT` without the priority bands `WSAPoll` refuses.
const READ: i16 = POLLRDNORM;
const WRITE: i16 = POLLWRNORM;
const READ_WRITE: i16 = POLLRDNORM | POLLWRNORM;

impl Interest {
    fn events(self) -> i16 {
        match self {
            Self::Read => READ,
            Self::Write => WRITE,
            Self::ReadWrite => READ_WRITE,
        }
    }
}

#[derive(Clone, Copy)]
enum Target {
    Socket(SOCKET),
    Handle(HANDLE),
}

/// A borrowed socket or waitable handle.
pub struct Watched<'a> {
    target: Target,
    handle: PhantomData<BorrowedHandle<'a>>,
}

impl<'a> Watched<'a> {
    pub fn stream(stream: &'a SocketStream) -> Self {
        Self::borrowed(stream.as_socket())
    }

    pub fn listener(listener: &'a SocketListener) -> Self {
        Self::borrowed(listener.as_socket())
    }

    /// A TCP listener or stream.
    pub fn socket(socket: &'a impl AsSocket) -> Self {
        Self::borrowed(socket.as_socket())
    }

    fn borrowed(socket: BorrowedSocket<'a>) -> Self {
        Self::target(Target::Socket(socket.as_raw_socket() as SOCKET))
    }

    fn target(target: Target) -> Self {
        Self {
            target,
            handle: PhantomData,
        }
    }
}

/// A socket, watched with `WSAPoll`.
impl<'a> From<BorrowedSocket<'a>> for super::Watched<'a> {
    fn from(socket: BorrowedSocket<'a>) -> Self {
        Self(Watched::borrowed(socket))
    }
}

/// A waitable handle (an event, a thread, a process), watched with
/// `WaitForMultipleObjects`.
impl<'a> From<BorrowedHandle<'a>> for super::Watched<'a> {
    fn from(handle: BorrowedHandle<'a>) -> Self {
        Self(Watched::target(Target::Handle(handle.as_raw_handle())))
    }
}

/// What one slot watches, and what the last wait reported for it.
enum Slot {
    Socket(WSAPOLLFD),
    /// A waitable handle, and whether the last wait found it signalled.
    Handle(HANDLE, bool),
    Idle,
}

pub struct Watch<'a> {
    slot: Slot,
    handle: PhantomData<BorrowedHandle<'a>>,
}

impl<'a> Watch<'a> {
    pub fn new(watched: Watched<'a>, interest: Interest) -> Self {
        Self::slot(match watched.target {
            Target::Socket(fd) => Slot::Socket(WSAPOLLFD {
                fd,
                events: interest.events(),
                // Output-only.
                revents: i16::default(),
            }),
            Target::Handle(handle) => Slot::Handle(handle, false),
        })
    }

    pub fn idle() -> Self {
        Self::slot(Slot::Idle)
    }

    fn slot(slot: Slot) -> Self {
        Self {
            slot,
            handle: PhantomData,
        }
    }

    pub fn ready(&self) -> bool {
        match &self.slot {
            Slot::Socket(entry) => entry.revents != 0,
            Slot::Handle(_, signalled) => *signalled,
            Slot::Idle => false,
        }
    }

    pub fn readable(&self) -> bool {
        match &self.slot {
            Slot::Socket(entry) => entry.revents & POLLRDNORM != 0,
            Slot::Handle(_, signalled) => *signalled,
            Slot::Idle => false,
        }
    }

    fn entry(&self) -> Option<WSAPOLLFD> {
        match &self.slot {
            Slot::Socket(entry) => Some(WSAPOLLFD { ..*entry }),
            _ => None,
        }
    }

    fn handle(&self) -> Option<HANDLE> {
        match &self.slot {
            Slot::Handle(handle, _) => Some(*handle),
            _ => None,
        }
    }

    /// Records whether this slot's handle is signalled now; `None` for any
    /// other slot.
    fn look(&mut self) -> Option<bool> {
        match &mut self.slot {
            Slot::Handle(handle, signalled) => {
                // SAFETY: an open handle the caller borrowed; a zero timeout
                // only looks, and a manual-reset event stays as it is.
                *signalled = unsafe { WaitForSingleObject(*handle, 0u32) } == WAIT_OBJECT_0;
                Some(*signalled)
            }
            _ => None,
        }
    }
}

/// The time a wait runs on: [`System`], or a unit test's own.
trait Clock {
    /// The time now, on a clock that never goes back.
    fn now(&self) -> Duration;
    /// Lets `period` pass.
    fn pause(&self, period: Duration);
}

/// The system's clock, read through the clock seam.
struct System;

impl Clock for System {
    fn now(&self) -> Duration {
        crate::clock::monotonic()
    }

    fn pause(&self, period: Duration) {
        std::thread::sleep(period);
    }
}

/// A Windows wait counts whole milliseconds and can return up to a clock
/// tick early with nothing ready, so it waits again, with what is left,
/// until the timeout has truly passed; the last fraction of a millisecond is
/// polled rather than slept.
pub fn wait(watches: &mut [super::Watch<'_>], timeout: Duration) -> io::Result<usize> {
    wait_on(&System, watches, timeout)
}

fn wait_on(
    clock: &impl Clock,
    watches: &mut [super::Watch<'_>],
    timeout: Duration,
) -> io::Result<usize> {
    let deadline = clock.now().checked_add(timeout);
    loop {
        match once(clock, watches, deadline)? {
            0 if !remaining(clock, deadline).is_zero() => {}
            ready => return Ok(ready),
        }
    }
}

/// What is left until `deadline`; a timeout too long to have one never ends.
fn remaining(clock: &impl Clock, deadline: Option<Duration>) -> Duration {
    deadline.map_or(Duration::MAX, |deadline| {
        deadline.saturating_sub(clock.now())
    })
}

/// One wait, on the handles if there are any, else on the sockets.
fn once(
    clock: &impl Clock,
    watches: &mut [super::Watch<'_>],
    deadline: Option<Duration>,
) -> io::Result<usize> {
    let handles = watches.iter().any(|watch| watch.0.handle().is_some());
    let sockets = watches.iter().any(|watch| watch.0.entry().is_some());
    match (handles, sockets) {
        (true, true) => Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "one wait cannot watch both sockets and events",
        )),
        (true, false) => wait_handles(clock, watches, deadline),
        (false, true) => poll(watches, remaining(clock, deadline)),
        (false, false) => {
            clock.pause(remaining(clock, deadline));
            Ok(0)
        }
    }
}

/// One `WSAPoll` over the socket slots, its timeout cut to whole
/// milliseconds and saturating.
fn poll(watches: &mut [super::Watch<'_>], timeout: Duration) -> io::Result<usize> {
    let mut entries: Vec<WSAPOLLFD> = watches.iter().filter_map(|watch| watch.0.entry()).collect();
    let milliseconds = i32::try_from(timeout.as_millis()).unwrap_or(i32::MAX);
    // SAFETY: `entries` holds `entries.len()` initialized WSAPOLLFDs, which
    // WSAPoll reads and updates for the call's duration.
    let ready = unsafe { WSAPoll(entries.as_mut_ptr(), entries.len() as u32, milliseconds) };
    if ready == SOCKET_ERROR {
        // SAFETY: reads only this thread's last Winsock error.
        return Err(io::Error::from_raw_os_error(unsafe { WSAGetLastError() }));
    }
    let mut reported = entries.into_iter();
    for watch in watches.iter_mut() {
        if let Slot::Socket(entry) = &mut watch.0.slot {
            *entry = reported.next().expect("one entry per socket slot");
        }
    }
    Ok(ready as usize)
}

/// One `WaitForMultipleObjects` over the handle slots, its timeout what is
/// left until `deadline`, cut to whole milliseconds and saturating, then
/// which of them are signalled. One wait takes at most
/// `MAXIMUM_WAIT_OBJECTS` (64) handles, so it watches the first 64; any slot
/// already signalled, beyond them too, ends it at once.
fn wait_handles(
    clock: &impl Clock,
    watches: &mut [super::Watch<'_>],
    deadline: Option<Duration>,
) -> io::Result<usize> {
    let signalled = looked(watches);
    if signalled > 0 {
        return Ok(signalled);
    }
    let mut handles: Vec<HANDLE> = watches
        .iter()
        .filter_map(|watch| watch.0.handle())
        .collect();
    handles.truncate(MAXIMUM_WAIT_OBJECTS as usize);
    let milliseconds = u32::try_from(remaining(clock, deadline).as_millis()).unwrap_or(INFINITE);
    // SAFETY: `handles` holds `handles.len()` open handles, which the caller
    // borrowed for the wait; FALSE waits for any one of them.
    let waited =
        unsafe { WaitForMultipleObjects(handles.len() as u32, handles.as_ptr(), 0, milliseconds) };
    if waited == WAIT_FAILED {
        return Err(io::Error::last_os_error());
    }
    Ok(looked(watches))
}

/// How many handle slots are signalled now, each recorded.
fn looked(watches: &mut [super::Watch<'_>]) -> usize {
    watches
        .iter_mut()
        .filter_map(|watch| watch.0.look())
        .filter(|&signalled| signalled)
        .count()
}

#[cfg(test)]
mod tests {
    use super::{super::Watch, *};
    use std::{
        cell::Cell,
        os::windows::io::{AsHandle, FromRawHandle, OwnedHandle, RawSocket},
    };
    use windows_sys::Win32::{
        Foundation::ERROR_INVALID_HANDLE,
        Networking::WinSock::WSAENOTSOCK,
        System::Threading::{CreateEventW, SetEvent},
    };

    /// A clock the test moves. Each reading gives the time, then moves it
    /// on by `step`; a pause moves it on by the period paused. The reading
    /// numbered `at` (the first is 1) runs `then` first. A wait that reads
    /// it more than a hundred times would never end, and fails the test.
    struct Moved<'a> {
        now: Cell<Duration>,
        step: Duration,
        reads: Cell<usize>,
        paused: Cell<Duration>,
        at: usize,
        then: Box<dyn Fn() + 'a>,
    }

    impl<'a> Moved<'a> {
        fn stepping(step: Duration) -> Self {
            Self::running(step, 0, || {})
        }

        fn running(step: Duration, at: usize, then: impl Fn() + 'a) -> Self {
            Self {
                now: Cell::new(Duration::ZERO),
                step,
                reads: Cell::new(0),
                paused: Cell::new(Duration::ZERO),
                at,
                then: Box::new(then),
            }
        }

        /// The time its last reading gave.
        fn last(&self) -> Duration {
            self.now.get().saturating_sub(self.step)
        }
    }

    impl Clock for Moved<'_> {
        fn now(&self) -> Duration {
            let reads = self.reads.get() + 1;
            assert!(reads <= 100, "a wait that never ends");
            self.reads.set(reads);
            if reads == self.at {
                (self.then)();
            }
            let now = self.now.get();
            self.now.set(now + self.step);
            now
        }

        fn pause(&self, period: Duration) {
            self.paused.set(self.paused.get() + period);
            self.now.set(self.now.get() + period);
        }
    }

    /// A slot that watches `socket` for reading.
    fn reading(socket: BorrowedSocket<'_>) -> Watch<'_> {
        Watch::new(socket, Interest::Read)
    }

    /// A slot that watches `event`.
    fn signal(event: &OwnedHandle) -> Watch<'_> {
        Watch::new(event.as_handle(), Interest::Read)
    }

    /// A wait on something that is not a socket fails with Winsock's error
    /// at once, rather than waiting out its timeout. A test cannot make a
    /// real socket's wait fail, so this is the one way to reach that error.
    #[test]
    fn a_wait_on_no_socket_fails_with_the_winsock_error() {
        // Winsock must be started, which making any socket does.
        drop(socket2::Socket::new(socket2::Domain::UNIX, socket2::Type::STREAM, None).unwrap());
        // A handle value no process is given (handles are multiples of 4).
        // SAFETY: nothing but WSAPoll, which rejects it, uses it as a socket.
        let none = unsafe { BorrowedSocket::borrow_raw(0x7fff_fff1 as RawSocket) };
        let mut watches = [reading(none)];

        let error = wait(&mut watches, Duration::from_secs(5)).unwrap_err();

        assert_eq!(error.raw_os_error(), Some(WSAENOTSOCK));
    }

    /// `WSAPoll` waits whole milliseconds, so a timeout with a fraction is
    /// waited out by polling again until it has passed.
    #[test]
    fn a_timeout_with_a_fraction_of_a_millisecond_is_waited_out() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("quiet.sock");
        let listener = crate::runtime::bind(&path).unwrap();
        let timeout = Duration::from_micros(700);
        let clock = Moved::stepping(Duration::from_micros(300));

        let mut watches = [reading(listener.as_socket())];
        let ready = wait_on(&clock, &mut watches, timeout).unwrap();

        assert_eq!(ready, 0);
        assert!(clock.last() >= timeout, "{:?}", clock.last());
        assert!(!watches[0].ready() && !watches[0].readable());
    }

    /// A socket with something to accept is ready and readable; an idle
    /// slot beside it keeps its place and is never ready.
    #[test]
    fn a_ready_socket_is_reported_beside_an_idle_slot() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("ready.sock");
        let listener = crate::runtime::bind(&path).unwrap();
        let client =
            socket2::Socket::new(socket2::Domain::UNIX, socket2::Type::STREAM, None).unwrap();
        client
            .connect(&socket2::SockAddr::unix(&path).unwrap())
            .unwrap();

        let mut watches = [Watch::idle(), reading(listener.as_socket())];
        let ready = wait(&mut watches, Duration::from_secs(5)).unwrap();

        assert_eq!(ready, 1);
        assert!(!watches[0].ready() && !watches[0].readable());
        assert!(watches[1].ready() && watches[1].readable());
    }

    /// Each interest asks `WSAPoll` for its own events.
    #[test]
    fn each_interest_asks_for_its_events() {
        assert_eq!(Interest::Read.events(), POLLRDNORM);
        assert_eq!(Interest::Write.events(), POLLWRNORM);
        assert_eq!(Interest::ReadWrite.events(), POLLRDNORM | POLLWRNORM);
    }

    /// A new manual-reset event, initially clear.
    fn event() -> OwnedHandle {
        // SAFETY: no security attributes and no name; manual reset, clear.
        let event = unsafe { CreateEventW(std::ptr::null(), 1, 0, std::ptr::null()) };
        assert!(!event.is_null());
        // SAFETY: a new handle nothing else owns.
        unsafe { OwnedHandle::from_raw_handle(event) }
    }

    fn set(event: &OwnedHandle) {
        // SAFETY: an open event.
        assert_ne!(unsafe { SetEvent(event.as_raw_handle()) }, 0);
    }

    /// Readiness is what the last wait reported, so an event watch reports
    /// nothing before its first wait, even when the event is already set.
    #[test]
    fn an_event_watch_is_not_ready_before_any_wait() {
        let signalled = event();
        set(&signalled);

        let watch = signal(&signalled);

        assert!(!watch.ready() && !watch.readable());
    }

    #[test]
    fn a_clear_event_waits_out_the_timeout() {
        let clear = event();
        let timeout = Duration::from_micros(700);
        let clock = Moved::stepping(Duration::from_micros(300));

        let mut watches = [signal(&clear), Watch::idle()];
        let ready = wait_on(&clock, &mut watches, timeout).unwrap();

        assert_eq!(ready, 0);
        assert!(clock.last() >= timeout, "{:?}", clock.last());
        assert!(!watches[0].ready() && !watches[0].readable());
    }

    #[test]
    fn only_the_signalled_events_are_ready_and_stay_signalled() {
        let (clear, signalled) = (event(), event());
        set(&signalled);

        let mut watches = [signal(&clear), Watch::idle(), signal(&signalled)];
        let ready = wait(&mut watches, Duration::MAX).unwrap();

        assert_eq!(ready, 1);
        assert!(!watches[0].ready() && !watches[1].ready());
        assert!(watches[2].ready() && watches[2].readable());
        let mut again = [signal(&signalled)];
        assert_eq!(wait(&mut again, Duration::ZERO).unwrap(), 1);
    }

    /// A wait no test should sleep through.
    const HOUR: Duration = Duration::from_secs(3600);

    /// An event signalled once the wait has looked, as it goes to sleep,
    /// ends it: the clock signals it when the wait reads what is left of an
    /// hour, just before it sleeps.
    #[test]
    fn an_event_signalled_later_ends_the_wait() {
        let later = event();
        let clock = Moved::running(Duration::ZERO, 2, || set(&later));

        let mut watches = [signal(&later)];
        assert_eq!(wait_on(&clock, &mut watches, HOUR).unwrap(), 1);
        assert!(watches[0].ready());
    }

    #[test]
    fn a_wait_on_no_event_fails_with_the_windows_error() {
        // SAFETY: a handle value no process is given; only the wait, which
        // rejects it, uses it.
        let none = unsafe { BorrowedHandle::borrow_raw(0x7fff_fff1 as _) };
        let mut watches = [Watch::new(none, Interest::Read)];

        let error = wait(&mut watches, Duration::from_secs(5)).unwrap_err();

        assert_eq!(error.raw_os_error(), Some(ERROR_INVALID_HANDLE as i32));
    }

    #[test]
    fn one_wait_cannot_watch_sockets_and_events() {
        let directory = tempfile::tempdir().unwrap();
        let listener = crate::runtime::bind(&directory.path().join("mixed.sock")).unwrap();
        let signalled = event();
        set(&signalled);

        let mut watches = [reading(listener.as_socket()), signal(&signalled)];
        let error = wait(&mut watches, Duration::from_secs(5)).unwrap_err();

        assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
    }

    /// #327: the monitor watches every live instance's event, which can be
    /// more than the 64 one Windows wait accepts. The wait covers the first
    /// 64; one beyond them already signalled ends it at once, before it
    /// reads the clock again to sleep.
    #[test]
    fn an_event_beyond_the_first_sixty_four_already_signalled_ends_the_wait() {
        let events: Vec<_> = (0..70).map(|_| event()).collect();
        set(&events[69]);
        let clock = Moved::running(Duration::ZERO, 2, || panic!("the wait went to sleep"));

        let mut watches: Vec<_> = events.iter().map(signal).collect();
        let ready = wait_on(&clock, &mut watches, HOUR).unwrap();

        assert_eq!(ready, 1);
        assert!(watches[69].ready() && !watches[0].ready() && !watches[63].ready());
    }

    /// More than 64 clear events wait out the timeout rather than fail, and
    /// one of the first 64 signalled as the wait goes to sleep ends it.
    #[test]
    fn more_than_sixty_four_events_wait_on_the_first_sixty_four() {
        let events: Vec<_> = (0..65).map(|_| event()).collect();
        let timeout = Duration::from_micros(700);
        let clock = Moved::stepping(Duration::from_micros(300));
        let mut watches: Vec<_> = events.iter().map(signal).collect();
        assert_eq!(wait_on(&clock, &mut watches, timeout).unwrap(), 0);
        assert!(clock.last() >= timeout, "{:?}", clock.last());

        let clock = Moved::running(Duration::ZERO, 2, || set(&events[63]));
        assert_eq!(wait_on(&clock, &mut watches, HOUR).unwrap(), 1);
        assert!(watches[63].ready() && !watches[64].ready());
    }

    /// With nothing to watch, the wait lets exactly its timeout pass.
    #[test]
    fn a_wait_with_nothing_to_watch_lets_the_timeout_pass() {
        let timeout = Duration::from_millis(30);
        let clock = Moved::stepping(Duration::ZERO);

        let ready = wait_on(&clock, &mut [Watch::idle()], timeout).unwrap();

        assert_eq!(ready, 0);
        assert_eq!(clock.paused.get(), timeout);
    }

    /// A timeout too long to have a deadline leaves all of it, however the
    /// clock moves; a deadline leaves what the clock has not reached.
    #[test]
    fn what_is_left_of_a_timeout() {
        let clock = Moved::stepping(Duration::from_secs(1));
        assert_eq!(remaining(&clock, None), Duration::MAX);
        assert_eq!(remaining(&clock, Some(HOUR)), HOUR);
        assert_eq!(remaining(&clock, Some(HOUR)), HOUR - Duration::from_secs(1));
    }
}
