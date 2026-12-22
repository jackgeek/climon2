//! The link peers (spec #488; acceptance, Evidence policy): the test-only
//! programs that stand on the far side of a monitor link, or on its path,
//! in place of a real relay, hub monitor or attacker. It is never shipped,
//! and builds on every platform, so the Unix end-to-end suites and the
//! Windows Pair suites use the same peers (#550).
//!
//! - [`stand_in`]: the link peer stand-in, a relay that speaks the link's
//!   bytes itself, exact or with one deliberate defect.
//! - [`hub`]: a stand-in hub monitor that pairs with a relay and links.
//! - [`handshake`]: the pinned-key handshake and the unit encryption,
//!   written a second time over the primitive crates, for the hostile
//!   relay and the link crate's wire tests.
//! - [`hostile`]: a hostile relay, a stand-in that lies as far as an
//!   honest relay's records allow, or sends what the link code never would.
//! - [`played`]: what a hostile relay says, and how it plays its
//!   sessions' clients.
//! - [`proxy`]: the on-path proxy, which stands for every attacker on the
//!   path of a monitor link.
//! - [`content`], [`capture`] and [`replay`]: the content fixtures (#518),
//!   the hub monitor stand-in that records them, and the relay stand-in that
//!   replays them to a packaged hub monitor, on every platform (#552).
//! - [`reader`]: a stand-in hub monitor that opens one stream and reads it
//!   at a pace the test chooses.
//!
//! Every peer's link clock ([`stand_in::LinkClock`]) stands still in a test
//! build's run and keeps real time against a release archive, whose
//! processes keep real time (owner, Q15); `peer_timing` is the one place it
//! reads the real clock.

pub mod capture;
#[path = "../../climon2-link/tests/content/mod.rs"]
pub mod content;
pub mod handshake;
pub mod hostile;
pub mod hub;
mod peer_timing;
pub mod played;
pub mod proxy;
pub mod reader;
pub mod replay;
pub mod stand_in;

/// What a link peer's tests read of how a link ended, and what they build
/// a stand-in relay's sessions and scripts from.
pub use climon2_link::{
    Advertisement, EndReason, Ended, HubClose, Link, Next, RelayClose, RelayEnd, RelayRecord,
    RelayStream, Session,
};

/// The capabilities a monitor's client asks for, as a capture's hub asks.
pub use climon2_embed::owner::{OPTIONAL, REQUIRED};
/// What a capture drives a recorded session with: the link code's records
/// and the client interface (#552).
pub use climon2_link::{HubRecord, HubStream, OpenStream, client};
