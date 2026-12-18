//! The relay's admission (#514; resolution #412, items 5 to 7): before a
//! session stream's client is made, what it needs is reserved within
//! `relay.limits`, as the monitor's admission reserves it (#120). Memory is
//! reserved within `memory.total_bytes` less what the relay's connections
//! hold, and descriptors within the operating system's limit less
//! `resources.descriptor_headroom`, the listener and the connections. A
//! release reserves its configured amount before it is loaded and the
//! greater of that and its qualified requirements once it is; it keeps that
//! reservation once its handle is open. Each stream's client reserves its
//! library's share, its owner and worker stacks and its descriptors until
//! its owner thread is joined. What cannot be admitted is refused: the
//! relay never waits for room or retries, and only open streams consume
//! its admission.
use crate::home;
use climon2_core::{VersionName, config::Admission, native};
use climon2_embed::{
    admission::{self, Amount, Capacity, Holder, Ledger},
    load::{Loaded, Refusal},
};
use climon2_platform::process;
use std::{
    collections::BTreeSet,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    thread,
};

/// Names a session stream's client across the relay's connections: its
/// connection and its stream number on it.
pub(crate) type Key = (u64, u32);

/// The bytes one connection reads into at a time: the largest unit the
/// link code reads in one wait.
const READ_BYTES: u64 = 16_384;

/// Why a stream's client is not admitted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Unadmitted {
    /// Admission cannot reserve what it needs now: why.
    Short(String),
    /// Its release could not be loaded.
    Refused(Refusal),
}

/// The relay's admission, shared by every connection.
pub(crate) struct Admitting {
    settings: Admission,
    /// `payload.wire_frame_bytes`: the largest record a connection holds.
    largest: u32,
    /// The operating system's descriptor limit, read afresh each time.
    descriptors: fn() -> u64,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    ledger: Ledger<Key>,
    /// Releases whose qualified reservation is held.
    qualified: BTreeSet<VersionName>,
    /// Connections open now.
    connections: u64,
    /// The number the next connection takes.
    next: u64,
}

/// One open connection: it holds its socket and its buffers, outside
/// admission, until it is dropped.
pub(crate) struct Connection {
    admitting: Arc<Admitting>,
    id: u64,
}

impl Connection {
    /// Its number, which names its streams' clients.
    pub(crate) fn id(&self) -> u64 {
        self.id
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        self.admitting.state().connections -= 1;
    }
}

/// A release while it loads. If the load panics, what was reserved for it
/// is freed, unless another link has loaded the release meanwhile.
struct Loading<'a>(&'a Admitting, &'a VersionName);

impl Drop for Loading<'_> {
    fn drop(&mut self) {
        let Self(admitting, version) = *self;
        if thread::panicking() && !admitting.qualified(version) {
            let holder = Holder::Release(version.clone());
            admitting.state().ledger.free(&holder);
        }
    }
}

impl Admitting {
    /// Admission within `settings`, for connections whose largest record is
    /// `largest` bytes.
    pub(crate) fn new(settings: Admission, largest: u32) -> Self {
        Self::counting(settings, largest, process::descriptor_limit)
    }

    /// As [`Admitting::new`], with the descriptor limit `descriptors` reads.
    pub(crate) fn counting(settings: Admission, largest: u32, descriptors: fn() -> u64) -> Self {
        Self {
            settings,
            largest,
            descriptors,
            state: Mutex::default(),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        // Every change is whole before the lock is let go.
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A connection the relay has just accepted.
    pub(crate) fn connection(self: &Arc<Self>) -> Connection {
        let mut state = self.state();
        state.connections += 1;
        let id = state.next;
        state.next += 1;
        Connection {
            admitting: Arc::clone(self),
            id,
        }
    }

    /// What reservations may hold now, with `connections` open: the memory
    /// total less each connection's buffers (one read and its largest
    /// record), and the descriptor limit less the headroom, the listener
    /// and each connection's socket.
    fn capacity(&self, connections: u64) -> Capacity {
        let outside = self.outside(connections);
        let held = u64::from(self.settings.descriptor_headroom) + outside.descriptors;
        Capacity {
            bytes: self.settings.total_bytes.saturating_sub(outside.bytes),
            descriptors: (self.descriptors)().saturating_sub(held),
        }
    }

    /// What the relay holds outside admission with `connections` open: each
    /// connection's buffers, the listener and each connection's socket.
    fn outside(&self, connections: u64) -> Amount {
        let buffers = READ_BYTES + u64::from(self.largest);
        Amount {
            bytes: buffers.saturating_mul(connections),
            descriptors: 1 + connections,
        }
    }

    /// The descriptor limit the relay needs, for memory and not descriptors
    /// to decide how many streams of one release it admits, their clients
    /// made with `limits`, however many monitors are linked (#1256).
    pub(crate) fn descriptors_needed(&self, limits: &native::Limits) -> u64 {
        (1..=home::MOST as u64)
            .map(|linked| {
                admission::descriptors_needed(&self.settings, limits, self.outside(linked))
            })
            // `u64::default()`: every count is at least the listener and a
            // connection, so a start of 1 gives the same answer, an
            // equivalent mutant.
            .fold(u64::default(), u64::max)
    }

    /// Reserves `holdings`, or says what is short.
    fn hold(&self, holdings: &[(Holder<Key>, Amount)]) -> Result<(), Unadmitted> {
        let mut state = self.state();
        let capacity = self.capacity(state.connections);
        state
            .ledger
            .hold(holdings, capacity)
            .map_err(Unadmitted::Short)
    }

    /// `version`'s release, loaded by `load` once its configured
    /// reservation is held, and qualified once its reservation is raised to
    /// what its requirements need. A release already qualified is only
    /// loaded. A refused load whose handle was never opened frees its
    /// reservation; any other keeps it, as the handle stays. A load that
    /// panics frees it too ([`Loading`]).
    pub(crate) fn release(
        &self,
        version: &VersionName,
        load: impl FnOnce() -> Result<Loaded, Refusal>,
    ) -> Result<Loaded, Unadmitted> {
        let holder = Holder::Release(version.clone());
        self.configured(version, &holder)?;
        let loading = Loading(self, version);
        let loaded = load();
        drop(loading);
        let loaded = loaded.map_err(|refusal| {
            if !refusal.opened() {
                self.state().ledger.free(&holder);
            }
            Unadmitted::Refused(refusal)
        })?;
        let qualified = admission::qualified(&self.settings, &loaded.requirements);
        self.hold(&[(holder, qualified)])?;
        self.state().qualified.insert(version.clone());
        Ok(loaded)
    }

    /// Whether `version`'s release has been loaded and its qualified
    /// reservation is held: its next load only shares it.
    pub(crate) fn qualified(&self, version: &VersionName) -> bool {
        self.state().qualified.contains(version)
    }

    /// Reserves `version`'s configured release reservation, as `holder`,
    /// unless its qualified one is held already.
    fn configured(&self, version: &VersionName, holder: &Holder<Key>) -> Result<(), Unadmitted> {
        if self.qualified(version) {
            return Ok(());
        }
        self.hold(&[(holder.clone(), admission::configured(&self.settings))])
    }

    /// Reserves what the client of `key` needs, made from a release with
    /// `requirements` and with `limits`; the stack its owner thread gets.
    /// A release whose requirements the limits never admit is refused.
    pub(crate) fn client(
        &self,
        key: Key,
        requirements: &native::Requirements,
        limits: &native::Limits,
    ) -> Result<u64, Unadmitted> {
        // The shared rule names the monitor's section; the relay's
        // settings are its own.
        let unqualified = |why: String| {
            let why = why.replace("monitor.limits.", "relay.limits.");
            Unadmitted::Refused(Refusal::Unqualified(why))
        };
        let instance =
            admission::instance(&self.settings, requirements, limits).map_err(unqualified)?;
        self.hold(&[(Holder::Instance(key), instance.amount)])?;
        Ok(instance.owner_stack)
    }

    /// The client of `key` holds nothing any more.
    pub(crate) fn free(&self, key: Key) {
        self.state().ledger.free(&Holder::Instance(key));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use climon2_core::config::RelayLimits;
    use climon2_platform::library::{Failure, Functions};
    use std::panic::{AssertUnwindSafe, catch_unwind};

    const MIB: u64 = 1 << 20;

    /// The defaults with a `total`-byte memory total and room for 1,000
    /// descriptors.
    fn admitting(total: u64) -> Arc<Admitting> {
        let settings = Admission {
            total_bytes: total,
            ..RelayLimits::default().admission()
        };
        Arc::new(Admitting::counting(settings, 1_048_576, || 1_000))
    }

    fn requirements() -> native::Requirements {
        native::Requirements {
            release_bytes: 1,
            instance_bytes: 1_048_576,
            owner_stack_bytes: 1,
            worker_stack_bytes: 1,
            workers: 1,
            instance_descriptors: 1,
            load_descriptors: 1,
            reserved: 0,
        }
    }

    fn loaded(requirements: native::Requirements) -> Result<Loaded, Refusal> {
        static NONE: [String; 0] = [];
        Ok(Loaded {
            functions: unsafe_functions(),
            requirements,
            capabilities: &NONE,
        })
    }

    /// A function table never called here.
    fn unsafe_functions() -> &'static Functions {
        crate::streams::tests::functions()
    }

    fn version(name: &str) -> VersionName {
        name.parse().unwrap()
    }

    /// One client of the defaults: its library's share (its queues, its
    /// frame and 1 MiB of instance), its owner's stack and its one worker's.
    const CLIENT: u64 = 262_144 + 3 * MIB + 2 * MIB + 2 * MIB;
    /// A release's configured reservation.
    const RELEASE: u64 = 64 * MIB;
    /// One connection's buffers.
    const BUFFERS: u64 = 16_384 + MIB;

    /// LIM-09 (pure): with room for one release and one client, the first
    /// stream's client is admitted with the configured stack and the second
    /// is short, saying what is; freeing the first admits it.
    #[test]
    fn lim_09_a_client_past_the_total_is_short_until_one_is_freed() {
        let admitting = admitting(RELEASE + CLIENT + 2 * CLIENT - 1);
        let release = admitting.release(&version("2.4.0"), || loaded(requirements()));
        assert!(release.is_ok());
        let limits = RelayLimits::default().library();
        assert_eq!(
            admitting.client((0, 1), &requirements(), &limits),
            Ok(2 * MIB)
        );
        assert_eq!(
            admitting.client((0, 2), &requirements(), &limits),
            Ok(2 * MIB)
        );
        assert_eq!(
            admitting.client((0, 3), &requirements(), &limits),
            Err(Unadmitted::Short(format!(
                "not enough memory: {CLIENT} bytes needed, {} bytes available",
                CLIENT - 1
            )))
        );
        admitting.free((0, 1));
        assert_eq!(
            admitting.client((0, 3), &requirements(), &limits),
            Ok(2 * MIB)
        );
    }

    /// LIM-09 (pure): each open connection's buffers come out of the total,
    /// until it closes.
    #[test]
    fn lim_09_open_connections_hold_their_buffers_outside_admission() {
        let admitting = admitting(RELEASE + BUFFERS);
        let first = admitting.connection();
        let second = admitting.connection();
        assert_eq!((first.id(), second.id()), (0, 1));
        let short = admitting.release(&version("2.4.0"), || loaded(requirements()));
        assert_eq!(
            short.err(),
            Some(Unadmitted::Short(format!(
                "not enough memory: {RELEASE} bytes needed, {} bytes available",
                RELEASE - BUFFERS
            )))
        );
        drop(second);
        let release = admitting.release(&version("2.4.0"), || loaded(requirements()));
        assert!(release.is_ok());
        drop(first);
        assert_eq!(admitting.connection().id(), 2);
    }

    /// LIM-09 (pure): descriptors are admitted within the operating
    /// system's limit less the headroom, the listener and each connection.
    #[test]
    fn lim_09_descriptors_fit_the_limit_less_headroom_listener_and_connections() {
        let settings = RelayLimits::default().admission();
        // 64 of headroom, the listener, one connection and a release's 12
        // leave 11 of 89 for a client that needs 12.
        let admitting = Arc::new(Admitting::counting(settings, 1_048_576, || 89));
        let _connection = admitting.connection();
        let release = admitting.release(&version("2.4.0"), || loaded(requirements()));
        assert!(release.is_ok());
        let limits = RelayLimits::default().library();
        assert_eq!(
            admitting.client((0, 1), &requirements(), &limits),
            Err(Unadmitted::Short(
                "not enough file descriptors: 12 needed, 11 available".to_owned()
            ))
        );
    }

    /// LIM-09 (pure, #1256): the default limits admit 36 streams with one
    /// or two monitors linked, and fewer with more. They need 12 descriptors
    /// each beside the release's 12, the two connections, the listener and a
    /// headroom of 64. With room for one connection's buffers fewer, one
    /// monitor linked needs the most. With room for two fewer, a connection
    /// with no monitor linked would leave room for 36 streams and need 509,
    /// but a connection counts only once it links a monitor: 35 streams
    /// with seven linked need the most, 503.
    #[test]
    fn lim_09_the_default_limits_need_511_descriptors() {
        let limits = RelayLimits::default();
        let library = limits.library();
        let needed = |settings| {
            Admitting::new(settings, library.wire_frame_bytes).descriptors_needed(&library)
        };
        let settings = limits.admission();
        assert_eq!(needed(settings), 511);
        let fewer = Admission {
            total_bytes: settings.total_bytes - BUFFERS,
            ..settings
        };
        assert_eq!(needed(fewer), 510);
        let fewer_still = Admission {
            total_bytes: settings.total_bytes - 2 * BUFFERS,
            ..settings
        };
        assert_eq!(needed(fewer_still), 503);
    }

    /// LIM-09 (pure): a release reserves its configured amount before it
    /// loads, and the greater qualified amount once it has.
    #[test]
    fn lim_09_a_release_is_reserved_before_and_raised_after_it_loads() {
        let admitting = admitting(RELEASE + MIB);
        let mut greater = requirements();
        greater.release_bytes = RELEASE + MIB + 1;
        let short = admitting.release(&version("2.4.0"), || loaded(greater));
        assert_eq!(
            short.err(),
            Some(Unadmitted::Short(format!(
                "not enough memory: {} bytes needed, {} bytes available",
                RELEASE + MIB + 1,
                RELEASE + MIB
            )))
        );
        let other = admitting.release(&version("2.5.0"), || loaded(requirements()));
        assert_eq!(
            other.err(),
            Some(Unadmitted::Short(format!(
                "not enough memory: {RELEASE} bytes needed, {MIB} bytes available"
            ))),
            "the short release keeps its configured reservation"
        );
    }

    /// LIM-09 (pure): a release whose handle never opened frees its
    /// reservation; one whose handle opened keeps it, as the handle stays.
    #[test]
    fn lim_09_only_a_release_whose_handle_opened_keeps_its_reservation() {
        let missing = Refusal::Library(Failure::MissingLibrary, "gone".into());
        let never_opened = admitting(RELEASE);
        let refused = never_opened.release(&version("2.5.0"), || Err(missing.clone()));
        assert_eq!(refused.err(), Some(Unadmitted::Refused(missing)));
        let next = never_opened.release(&version("2.7.0"), || loaded(requirements()));
        assert!(next.is_ok(), "2.5.0 holds nothing");

        let opened = Refusal::Library(Failure::WrongRelease, "wrong".into());
        let kept = admitting(RELEASE);
        let refused = kept.release(&version("2.6.0"), || Err(opened.clone()));
        assert_eq!(refused.err(), Some(Unadmitted::Refused(opened)));
        let next = kept.release(&version("2.8.0"), || loaded(requirements()));
        assert!(
            matches!(next.err(), Some(Unadmitted::Short(_))),
            "2.6.0 holds its own"
        );
    }

    /// LIM-09 (pure, #740): a release whose load panicked frees its
    /// reservation, unless another link has loaded it meanwhile.
    #[test]
    fn lim_09_a_release_whose_load_panicked_frees_its_reservation() {
        let panics = |admitting: &Admitting, meanwhile: &dyn Fn()| {
            let load = || {
                meanwhile();
                panic!("a load that panics")
            };
            let release = || admitting.release(&version("2.4.0"), load);
            assert!(catch_unwind(AssertUnwindSafe(release)).is_err());
        };
        let freed = admitting(RELEASE);
        panics(&freed, &|| ());
        let next = freed.release(&version("2.5.0"), || loaded(requirements()));
        assert!(next.is_ok(), "2.4.0 holds nothing");

        let kept = admitting(RELEASE);
        panics(&kept, &|| {
            let other = kept.release(&version("2.4.0"), || loaded(requirements()));
            assert!(other.is_ok());
        });
        let next = kept.release(&version("2.5.0"), || loaded(requirements()));
        assert!(
            matches!(next.err(), Some(Unadmitted::Short(_))),
            "2.4.0 is loaded and holds its own"
        );
    }

    /// A thread that panicked while it held the admission's lock stops no
    /// other from using it.
    #[test]
    fn a_panic_under_the_lock_leaves_admission_usable() {
        let admitting = admitting(RELEASE);
        let panics = || {
            let _state = admitting.state();
            panic!("under the lock")
        };
        assert!(catch_unwind(AssertUnwindSafe(panics)).is_err());
        assert!(admitting.state.is_poisoned());
        let release = admitting.release(&version("2.4.0"), || loaded(requirements()));
        assert!(release.is_ok());
    }

    /// LIM-09 (pure): a qualified release is never reserved below its
    /// qualified amount again, so a later stream of it needs no more room.
    #[test]
    fn lim_09_a_qualified_release_needs_no_more_room_for_a_later_stream() {
        let mut greater = requirements();
        greater.release_bytes = RELEASE + MIB;
        let admitting = admitting(RELEASE + MIB + CLIENT);
        let first = admitting.release(&version("2.4.0"), || loaded(greater));
        assert!(first.is_ok());
        let limits = RelayLimits::default().library();
        assert_eq!(admitting.client((0, 1), &greater, &limits), Ok(2 * MIB));
        let again = admitting.release(&version("2.4.0"), || loaded(greater));
        assert!(again.is_ok(), "{:?}", again.err());
    }

    /// LIM-09 (pure; #1222): a client whose release needs no workers
    /// reserves no worker's stack, so the room for one client with a worker
    /// is one worker's stack more than it needs.
    #[test]
    fn lim_09_a_client_without_workers_reserves_no_worker_stack() {
        let mut workerless = requirements();
        workerless.workers = 0;
        let limits = RelayLimits::default().library();
        let exact = admitting(CLIENT - 2 * MIB);
        assert_eq!(exact.client((0, 1), &workerless, &limits), Ok(2 * MIB));
        let short = admitting(CLIENT - 2 * MIB - 1);
        let Err(Unadmitted::Short(why)) = short.client((0, 1), &workerless, &limits) else {
            panic!("a client is admitted in less than it needs");
        };
        assert_eq!(
            why,
            "not enough memory: 5505024 bytes needed, 5505023 bytes available"
        );
    }

    /// LIM-09 (pure): a release whose requirements the limits never admit
    /// is refused, not short.
    #[test]
    fn lim_09_an_unqualified_release_is_refused() {
        let admitting = admitting(1 << 40);
        let mut workers = requirements();
        workers.workers = 3;
        let limits = RelayLimits::default().library();
        let Err(Unadmitted::Refused(Refusal::Unqualified(why))) =
            admitting.client((0, 1), &workers, &limits)
        else {
            panic!("three workers are admitted");
        };
        assert_eq!(
            why,
            "the release needs 3 worker threads for each client; \
             relay.limits.resources.max_workers_per_client allows 2"
        );
    }
}
