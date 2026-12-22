//! What one probe proves about a session with valid metadata, and the opt-in
//! cleanup of stale metadata.
use crate::{Clock, StaleMetadata, hello};
use climon2_core::{
    hello::{HelloExtensions, SessionState},
    layout::HomeLayout,
    metadata::SessionMetadata,
    protocol::HELLO_TIMEOUT,
};
use climon2_platform::{connection, origin, process, runtime};
use std::{fs, io, path::Path};

/// A session whose daemon answered the frozen hello with this session's ID.
#[derive(Clone, Debug)]
pub struct LiveSession {
    pub metadata: SessionMetadata,
    pub extensions: HelloExtensions,
}

impl LiveSession {
    /// The advertised state, only when `state-v1` is advertised with a valid snapshot.
    pub fn state(&self) -> Option<SessionState> {
        let capabilities = self.extensions.capabilities.valid()?;
        let state = self.extensions.state.valid().copied();
        state.filter(|_| capabilities.supports_state())
    }
}

/// What one probe proved about a session with valid metadata.
#[derive(Debug)]
pub enum Outcome {
    /// Answered the frozen hello as this session.
    Live(LiveSession),
    /// Uncertain or unavailable: neither proven live nor proven stale, so never cleaned up.
    Uncertain(SessionMetadata, Uncertainty),
    /// Definitively stale: the socket is missing or refuses, and the recorded daemon
    /// process is provably gone.
    Stale(SessionMetadata, Cleanup),
}

/// Why a probe proved neither liveness nor staleness.
#[derive(Debug)]
pub enum Uncertainty {
    /// Something answered, but not with this session's hello.
    Mismatched,
    /// The hello exchange failed or missed its deadline.
    Unanswered(io::Error),
    /// Connecting failed in a way that proves nothing about the daemon.
    Unreachable(io::Error),
    /// The socket is missing or refuses, but the recorded daemon process still runs.
    DaemonAlive,
    /// The socket is missing or refuses, but the daemon was created on another host, where its
    /// PID means something else: the home's earlier owner, before a forced release (#133, ADR
    /// 0014). Never cleaned up here.
    CreatedElsewhere,
    /// The socket is missing or refuses, and the daemon's identity cannot be checked.
    IdentityUnknown(io::Error),
}

/// What became of a stale session's metadata file and socket.
#[derive(Debug)]
pub enum Cleanup {
    /// Kept, because the caller did not opt in to removal.
    Retained,
    /// Both are gone.
    Removed,
    /// Removal failed; whatever remains is kept.
    Failed(io::Error),
}

impl Outcome {
    pub fn metadata(&self) -> &SessionMetadata {
        match self {
            Self::Live(session) => &session.metadata,
            Self::Uncertain(metadata, _) | Self::Stale(metadata, _) => metadata,
        }
    }

    /// The live session, if the probe proved one.
    pub fn live(self) -> Option<LiveSession> {
        match self {
            Self::Live(session) => Some(session),
            _ => None,
        }
    }
}

/// One probe thread per session, so a slow daemon delays only its own outcome.
pub(crate) fn probe_all(
    home: &HomeLayout,
    sessions: Vec<SessionMetadata>,
    stale: StaleMetadata,
    clock: &dyn Clock,
) -> io::Result<Vec<Outcome>> {
    let removal = Removal { stale, home };
    std::thread::scope(|scope| {
        let workers: Vec<_> = sessions
            .into_iter()
            .map(|metadata| scope.spawn(move || probe(metadata, removal, clock)))
            .collect();
        workers
            .into_iter()
            .map(|worker| {
                worker
                    .join()
                    .map_err(|_| io::Error::other("session probe panicked"))
            })
            .collect()
    })
}

/// Probes one session under a hello deadline on `clock`, cleaning it up only as `stale`
/// says.
pub(crate) fn probe_one(
    home: &HomeLayout,
    metadata: SessionMetadata,
    stale: StaleMetadata,
    clock: &dyn Clock,
) -> Outcome {
    probe(metadata, Removal { stale, home }, clock)
}

/// Whether a pass removes stale metadata, and the home it removes it from: all that only a
/// stale session's cleanup needs.
#[derive(Clone, Copy)]
struct Removal<'a> {
    stale: StaleMetadata,
    home: &'a HomeLayout,
}

impl Removal<'_> {
    fn clean_up(self, metadata: &SessionMetadata) -> Cleanup {
        match self.stale {
            StaleMetadata::Retain => Cleanup::Retained,
            StaleMetadata::Remove => remove(self.home, metadata),
        }
    }
}

/// Probes one session under a hello deadline set and checked on `clock`.
fn probe(metadata: SessionMetadata, removal: Removal, clock: &dyn Clock) -> Outcome {
    let deadline = hello::Deadline {
        at: clock.now().saturating_add(HELLO_TIMEOUT),
        clock,
    };
    match connection::connect(Path::new(metadata.socket_path.as_str()), HELLO_TIMEOUT) {
        Ok(stream) => answered(hello::hello(stream, deadline, &metadata), metadata),
        Err(error) => connection_failed(metadata, error, removal),
    }
}

fn answered(result: io::Result<Option<HelloExtensions>>, metadata: SessionMetadata) -> Outcome {
    match result {
        Ok(Some(extensions)) => Outcome::Live(LiveSession {
            metadata,
            extensions,
        }),
        Ok(None) => Outcome::Uncertain(metadata, Uncertainty::Mismatched),
        Err(error) => Outcome::Uncertain(metadata, Uncertainty::Unanswered(error)),
    }
}

/// Only a missing or refusing socket can begin to prove a session stale.
fn connection_failed(metadata: SessionMetadata, error: io::Error, removal: Removal) -> Outcome {
    if connection::nobody_listening(&error) {
        prove_stale_and_clean_up(metadata, removal)
    } else {
        Outcome::Uncertain(metadata, Uncertainty::Unreachable(error))
    }
}

/// Only a proven dead daemon identity makes such a session stale, and only a stale session's
/// files are cleaned up, as the pass's removal says.
fn prove_stale_and_clean_up(metadata: SessionMetadata, removal: Removal) -> Outcome {
    match daemon(&metadata) {
        Ok(Daemon::Gone) => {
            let cleanup = removal.clean_up(&metadata);
            Outcome::Stale(metadata, cleanup)
        }
        Ok(Daemon::Running) => Outcome::Uncertain(metadata, Uncertainty::DaemonAlive),
        Ok(Daemon::Elsewhere) => Outcome::Uncertain(metadata, Uncertainty::CreatedElsewhere),
        Err(error) => Outcome::Uncertain(metadata, Uncertainty::IdentityUnknown(error)),
    }
}

/// What this reader can prove about a session's recorded daemon.
enum Daemon {
    Gone,
    Running,
    /// Created where this reader cannot see its processes.
    Elsewhere,
}

/// A daemon's identity is checked only where it was created: a record whose origin is another
/// host's (ADR 0014) is never proven gone here. A record without an origin, from an older
/// writer, is checked here as it always was.
fn daemon(metadata: &SessionMetadata) -> io::Result<Daemon> {
    if created_elsewhere(metadata)? {
        return Ok(Daemon::Elsewhere);
    }
    Ok(if process::is_same_daemon(metadata)? {
        Daemon::Running
    } else {
        Daemon::Gone
    })
}

/// Compared with this reader's own origin, which `origin::current` reads once per process.
fn created_elsewhere(metadata: &SessionMetadata) -> io::Result<bool> {
    match &metadata.daemon_origin {
        Some(recorded) => Ok(!origin::current()?.is_same_place(recorded)),
        None => Ok(false),
    }
}

/// A path that is not a socket is never unlinked as one, so it is checked before anything
/// is deleted.
fn remove(home: &HomeLayout, metadata: &SessionMetadata) -> Cleanup {
    let path = home.metadata(&metadata.session_id);
    let socket = Path::new(metadata.socket_path.as_str());
    let result = runtime::validate_stale_socket(socket)
        .and_then(|()| remove_if_present(&path))
        .and_then(|()| remove_if_present(socket));
    match result {
        Ok(()) => Cleanup::Removed,
        Err(error) => Cleanup::Failed(error),
    }
}

fn remove_if_present(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}
