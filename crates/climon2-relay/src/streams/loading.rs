//! The first load of a release's client library, off the link's thread
//! (#740). The operating system can hold up the first load of a library it
//! has not seen before for longer than a link may stay silent, and the
//! thread that serves a link's streams also sends its keepalives. So each
//! release loads on a thread of its own, one load of it at a time for each
//! link, and the streams that need it wait here meanwhile. Once the load
//! has returned, the link's thread starts their clients.
use crate::{admit::Unadmitted, advertise::Live};
use climon2_core::{VersionName, native::Limits};
use climon2_embed::load::{Loaded, Refusal};
use climon2_link::EndReason;
use std::{
    collections::BTreeMap,
    io,
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{
        Arc,
        mpsc::{self, Receiver, Sender},
    },
    thread::{self, JoinHandle},
};

/// Loads a release's validated client library on the thread that calls it.
pub(crate) type Library = Arc<dyn Fn(&VersionName) -> Result<Loaded, Refusal> + Send + Sync>;

/// A stream the hub monitor opened on an advertised session, until its
/// client starts or the stream is refused.
pub(super) struct Opening {
    pub(super) stream: u32,
    /// What the latest pass found of its session when it was opened.
    pub(super) live: Live,
    pub(super) generation: u64,
    /// The limits its client is made with, which fit what its stream can
    /// carry (`fitting`).
    pub(super) limits: Limits,
    /// Why the stream ends, once it was closed or broke a rule while it
    /// waited: its client is shut down as soon as it is published.
    pub(super) reason: Option<EndReason>,
}

/// What loading a release came to: its library, admitted, or why not.
pub(super) type Release = Result<Loaded, Unadmitted>;

/// One link's loads under way, and the streams waiting for each.
pub(super) struct Loads {
    tell: Sender<(VersionName, Release)>,
    told: Receiver<(VersionName, Release)>,
    waiting: BTreeMap<VersionName, Vec<Opening>>,
}

impl Loads {
    pub(super) fn new() -> Self {
        let (tell, told) = mpsc::channel();
        Self {
            tell,
            told,
            waiting: BTreeMap::new(),
        }
    }

    /// `opening` waits for its session's release, which `load` loads on a
    /// thread of its own unless a load of it is under way already.
    pub(super) fn wait(
        &mut self,
        opening: Opening,
        load: impl FnOnce() -> Release + Send + 'static,
    ) {
        let version = opening.live.metadata.climon2_version.clone();
        if let Some(waiting) = self.waiting.get_mut(&version) {
            return waiting.push(opening);
        }
        self.waiting.insert(version.clone(), vec![opening]);
        let (tell, loading) = (self.tell.clone(), version.clone());
        let spawned = thread::Builder::new().name("load".into()).spawn(move || {
            let release = catch_unwind(AssertUnwindSafe(load));
            let release = release.unwrap_or_else(|_| failed("loading it panicked".into()));
            let _ = tell.send((loading, release));
        });
        self.spawned(version, spawned);
    }

    /// The thread that loads `version` started, or none could: then the
    /// load has failed. Nothing joins the thread, whose last act is to say
    /// what the load came to, even if it panicked: the link's thread never
    /// waits for it.
    fn spawned(&self, version: VersionName, spawned: io::Result<JoinHandle<()>>) {
        if let Err(error) = spawned {
            let _ = self.tell.send((version, failed(error.to_string())));
        }
    }

    /// The streams whose release's load has returned since the last call,
    /// in the order they were opened for each release, and what it came to.
    pub(super) fn done(&mut self) -> Vec<(Opening, Release)> {
        let mut done = Vec::new();
        for (version, release) in self.told.try_iter() {
            let openings = self.waiting.remove(&version).unwrap_or_default();
            done.extend(openings.into_iter().map(|one| (one, release.clone())));
        }
        done
    }

    /// `stream`, if it waits for a load, ends for `reason`, the first given.
    pub(super) fn end(&mut self, stream: u32, reason: EndReason) {
        let waiting = self.waiting.values_mut().flatten();
        for opening in waiting.filter(|opening| opening.stream == stream) {
            opening.reason.get_or_insert(reason);
        }
    }

    /// The link has ended: no stream waits any more. A load under way
    /// cannot be stopped, and is still waited for.
    pub(super) fn forget(&mut self) {
        self.waiting.values_mut().for_each(Vec::clear);
    }

    /// Whether no load is under way.
    pub(super) fn idle(&self) -> bool {
        self.waiting.is_empty()
    }

    /// How many loads are under way.
    pub(super) fn under_way(&self) -> usize {
        self.waiting.len()
    }
}

/// A load whose thread gave no result, and `why`: a later one may succeed.
fn failed(why: String) -> Release {
    Err(Unadmitted::Refused(Refusal::Thread(why)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::advertise::tests::metadata;
    use climon2_embed::instance::Retry;
    use climon2_test_term::give_up::wait_for;

    /// Stream `stream` on a session of release 2.4.0.
    fn opening(stream: u32) -> Opening {
        let live = Live {
            metadata: metadata(1, "vim"),
            controlled: false,
        };
        Opening {
            stream,
            live,
            generation: 3,
            limits: climon2_core::config::RelayLimits::default().library(),
            reason: None,
        }
    }

    fn short() -> Release {
        Err(Unadmitted::Short("no room".into()))
    }

    /// A load that returns once the test lets it go.
    fn held() -> (Sender<()>, impl FnOnce() -> Release + Send + 'static) {
        let (go, gone) = mpsc::channel::<()>();
        let load = move || {
            let _ = gone.recv();
            short()
        };
        (go, load)
    }

    /// The streams whose load is done, once one is: each with why it ends.
    fn done(loads: &mut Loads) -> Vec<(u32, Option<EndReason>)> {
        wait_for("a load", || {
            let done = loads.done();
            (!done.is_empty()).then(|| {
                let told = |(opening, release): &(Opening, Release)| {
                    assert_eq!(release.as_ref().err(), short().as_ref().err());
                    (opening.stream, opening.reason)
                };
                done.iter().map(told).collect()
            })
        })
    }

    /// Streams of one release wait for one load of it, in the order they
    /// were opened; one closed meanwhile keeps the first reason it was
    /// given. Once it returns nothing is loading, and a later stream loads
    /// the release again.
    #[test]
    fn streams_of_one_release_wait_for_one_load() {
        let mut loads = Loads::new();
        assert!(loads.idle());
        let (go, load) = held();
        loads.wait(opening(1), load);
        loads.wait(opening(2), || panic!("a second load of the release"));
        loads.wait(opening(3), || panic!("a third load of the release"));
        loads.end(2, EndReason::ClientEnded);
        loads.end(2, EndReason::StreamViolation);
        assert!(loads.done().is_empty(), "the load is under way");
        assert!(!loads.idle());
        drop(go);
        let waited = [(1, None), (2, Some(EndReason::ClientEnded)), (3, None)];
        assert_eq!(done(&mut loads), waited);
        assert!(loads.idle());
        loads.wait(opening(4), short);
        assert_eq!(done(&mut loads), [(4, None)]);
    }

    /// When the link ends, no stream waits any more, but the load under way
    /// is still waited for.
    #[test]
    fn a_link_that_ends_forgets_its_streams_and_waits_for_the_load() {
        let mut loads = Loads::new();
        let (go, load) = held();
        loads.wait(opening(1), load);
        loads.forget();
        assert!(!loads.idle(), "the load is under way");
        drop(go);
        wait_for("the load to return", || {
            assert!(loads.done().is_empty(), "its stream was forgotten");
            loads.idle().then_some(())
        });
    }

    /// A load whose thread panicked has failed as one that no thread could
    /// start: its stream may be tried again, and nothing is loading.
    #[test]
    fn a_load_that_panicked_has_failed() {
        let mut loads = Loads::new();
        loads.wait(opening(1), || panic!("a load that panics"));
        let done = wait_for("the load's failure", || {
            let done = loads.done();
            (!done.is_empty()).then_some(done)
        });
        let [(opening, Err(Unadmitted::Refused(refusal)))] = &done[..] else {
            panic!("one stream is refused");
        };
        assert_eq!(opening.stream, 1);
        assert_eq!(*refusal, Refusal::Thread("loading it panicked".into()));
        assert_eq!(refusal.retry(), Retry::Passive);
        assert!(loads.idle());
    }

    /// When no thread can start to load a release, its load has failed.
    #[test]
    fn a_load_that_no_thread_could_start_has_failed() {
        let mut loads = Loads::new();
        let waiting = opening(1);
        let version = waiting.live.metadata.climon2_version.clone();
        loads.waiting.insert(version.clone(), vec![waiting]);
        loads.spawned(version, Err(io::Error::other("no more threads")));
        let [(opening, release)] = &loads.done()[..] else {
            panic!("one stream waited");
        };
        assert_eq!(opening.stream, 1);
        let refusal = Refusal::Thread("no more threads".into());
        let failed = Unadmitted::Refused(refusal);
        assert_eq!(release.as_ref().err(), Some(&failed));
    }
}
