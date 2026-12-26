//! One discovery pass over a climon2 home, shared by the CLI and the monitor:
//! enumerate session metadata, probe each valid entry with the frozen hello,
//! and return one structured outcome per entry. It never prints or logs;
//! callers own scheduling, presentation and logging.

mod clock;
mod hello;
mod incremental;
mod metadata;
mod outcome;

pub use clock::{Clock, System};
pub use incremental::{Batch, Continuation, Incomplete, Progress, Scan};
pub use metadata::{InvalidMetadata, InvalidReason, MetadataLimits};
pub use outcome::{Cleanup, LiveSession, Outcome, Uncertainty};

use climon2_core::{SessionId, layout::HomeLayout, metadata::metadata_session_id};
use std::{cmp::Ordering, io, path::Path};

/// How a pass reads metadata, and what it may do besides observing.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Options {
    pub limits: MetadataLimits,
    pub stale: StaleMetadata,
}

/// Whether a pass deletes stale metadata. Only CLI callers opt in; the monitor never does.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StaleMetadata {
    /// Report stale sessions and keep their files.
    Retain,
    /// Also delete each stale session's metadata file and socket.
    Remove,
}

/// Every metadata entry in a climon2 home, each with one outcome.
#[derive(Debug)]
pub struct Pass {
    /// Sessions with valid metadata: newest created first, then ascending full session ID.
    pub sessions: Vec<Outcome>,
    /// Entries that failed the limits or the frozen metadata validation, in no particular
    /// order. Never deleted.
    pub invalid: Vec<InvalidMetadata>,
}

/// Probes every valid entry concurrently, each under the frozen two-second hello deadline.
/// `home` is the layout of a resolved, canonical climon2 home. Fails only when its sessions
/// directory cannot be listed or a probe panics.
pub fn discover(home: &HomeLayout, options: Options) -> io::Result<Pass> {
    discover_on(home, options, &System)
}

/// [`discover`], with every hello deadline set and checked on `clock`.
pub fn discover_on(home: &HomeLayout, options: Options, clock: &dyn Clock) -> io::Result<Pass> {
    discover_chosen_on(home, options, clock, |_| true)
}

/// [`discover_on`], of only the sessions whose ID is `chosen`: no other entry is read, probed,
/// reported or cleaned up.
pub fn discover_chosen_on(
    home: &HomeLayout,
    options: Options,
    clock: &dyn Clock,
    chosen: impl Fn(&SessionId) -> bool,
) -> io::Result<Pass> {
    let passes = |path: &Path| metadata_session_id(path).map_or(true, |id| chosen(&id));
    let entries = metadata::entries(home, options.limits, passes)?;
    let mut sessions = outcome::probe_all(home, entries.valid, options.stale, clock)?;
    sessions.sort_by(newest_first);
    Ok(Pass {
        sessions,
        invalid: entries.invalid,
    })
}

fn newest_first(first: &Outcome, second: &Outcome) -> Ordering {
    let (first, second) = (first.metadata(), second.metadata());
    second
        .created_at
        .cmp(&first.created_at)
        .then_with(|| first.session_id.cmp(&second.session_id))
}
