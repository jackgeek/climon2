//! The waits of the links' tests that had no limit (#1268). Two of those
//! tests waited for ever once one write of `hub-monitors.json` was refused,
//! and a test program that hangs prints nothing. Here each wait is given up
//! as every other wait of a test is, and [`Refusals`] adds to a failed
//! test's output which writes its relay's store refused.

use crate::links::{Accepted, Links};
use climon2_link::{Carrier, HubEnd, Next, Randomness};
use climon2_platform::link_socket::LinkListener;
use climon2_test_term::give_up::wait_for;
use std::{
    io,
    ops::Deref,
    panic::{self, Location},
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::Receiver,
    },
    thread::{self, JoinHandle},
};

/// Says that a run is over, however it ended.
struct Over(Arc<AtomicBool>);

impl Drop for Over {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

/// [`climon2_link::drive`] for a test's stand-in hub monitor, given up once
/// the run has lasted as long as a test waits for anything: then it says
/// where it was started and how far the hub monitor had got. A test that
/// joins a thread running this waits no longer either.
#[track_caller]
pub(super) fn drive(
    hub: &mut HubEnd,
    wire: &mut impl Carrier,
    randomness: &mut dyn Randomness,
    mut between: impl FnMut(&mut HubEnd) -> io::Result<Next>,
) -> io::Result<()> {
    let what = format!("the end of the run at {}", Location::caller());
    let over = Over(Arc::default());
    let ended = Arc::clone(&over.0);
    let waiting =
        thread::spawn(move || wait_for(&what, || ended.load(Ordering::Relaxed).then_some(())));
    let driven = climon2_link::drive(hub, wire, randomness, |hub| {
        if waiting.is_finished() {
            let (link, pairing) = (hub.link(), hub.pairing());
            eprintln!("the hub monitor's link is {link:?}, its pairing {pairing:?}");
            return Err(io::Error::other("given up"));
        }
        between(hub)
    });
    drop(over);
    joined(waiting);
    driven
}

/// What `thread` gave, its panic passed on.
fn joined<T>(thread: JoinHandle<T>) -> T {
    thread
        .join()
        .unwrap_or_else(|panicked| panic::resume_unwind(panicked))
}

/// What `work` gives on a thread of its own, given up as `what`.
fn within<T: Send + 'static>(what: &str, work: impl FnOnce() -> T + Send + 'static) -> T {
    let working = thread::spawn(work);
    wait_for(what, || working.is_finished().then_some(()));
    joined(working)
}

/// A relay's links, whose stop and restart a test gives up on: each waits
/// for every connection's thread.
pub(super) struct Stopping(Option<Links>);

impl Stopping {
    pub(super) fn new(links: Links) -> Self {
        Self(Some(links))
    }

    /// The links, whose end is now the test's to give up on.
    pub(super) fn taken(&mut self) -> Links {
        self.0.take().expect("links until they stop")
    }

    /// The links end once `acceptor` gives what it accepted.
    pub(super) fn given(&mut self, acceptor: Receiver<Accepted>) {
        self.0.as_mut().expect("links until they stop").acceptor = Some(acceptor);
    }

    pub(super) fn restart(mut self) -> io::Result<Vec<LinkListener>> {
        let links = self.0.take().expect("links until they stop");
        within("the relay to close its links and restart", || {
            links.restart()
        })
    }
}

impl Deref for Stopping {
    type Target = Links;

    fn deref(&self) -> &Links {
        self.0.as_ref().expect("links until they stop")
    }
}

impl Drop for Stopping {
    fn drop(&mut self) {
        let Some(links) = self.0.take() else {
            return;
        };
        if thread::panicking() {
            // The test has failed; what failed it can keep the relay up.
            thread::spawn(|| drop(links));
            return;
        }
        within("the relay to close its links and stop", || drop(links));
    }
}

/// The writes one relay's store refused, as the relay's log names them: by
/// the file, whose folder is the test's own. A test that fails while it
/// keeps this says which there were.
pub(super) struct Refusals(String);

impl Refusals {
    /// The refusals of the store somewhere in `folder`, from now on.
    pub(super) fn of(folder: &Path) -> Self {
        // The log holds what comes after the first call.
        crate::tests::everywhere();
        // The folder's own name alone: no system respells it in a log.
        let name = folder.file_name().expect("a test's folder has a name");
        Self(name.to_str().expect("a temporary name").to_owned())
    }

    fn all(&self) -> Vec<String> {
        crate::tests::everywhere()
            .lines()
            .filter(|line| line.contains("cannot replace key file"))
            .filter(|line| line.contains(&self.0))
            .map(str::to_owned)
            .collect()
    }

    /// Fails the test at once if a write was refused: what it waits for
    /// next needs each to have gone through.
    #[track_caller]
    pub(super) fn none(&self) {
        let refused = self.all();
        assert!(
            refused.is_empty(),
            "the store refused a write: {refused:#?}"
        );
    }
}

impl Drop for Refusals {
    fn drop(&mut self) {
        if thread::panicking() {
            eprintln!("writes the relay's store refused: {:#?}", self.all());
        }
    }
}
