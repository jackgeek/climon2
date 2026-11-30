//! The link peers (spec #488; acceptance, Evidence policy): the test-only
//! programs that stand on the far side of a monitor link, or on its path,
//! in place of a real relay, hub monitor or attacker. It is never shipped,
//! and builds on every platform, so the Unix end-to-end suites and the
//! Windows Pair suites use the same peers (#550).
//!
//! - [`stand_in`]: the link peer stand-in, a relay that speaks the link's
//!   bytes itself, exact or with one deliberate defect.
//! - [`hub`]: a stand-in hub monitor that pairs with a relay and links.
//! - [`hostile`]: a hostile relay, a stand-in that lies as far as an
//!   honest relay's records allow, or sends what the link code never would.
//! - [`played`]: what a hostile relay says, and how it plays its
//!   sessions' clients.
//! - [`proxy`]: the on-path proxy, which stands for every attacker on the
//!   path of a monitor link.
//! - [`reader`]: a stand-in hub monitor that opens one stream and reads it
//!   at a pace the test chooses.

pub mod hostile;
pub mod hub;
pub mod played;
pub mod proxy;
pub mod reader;
pub mod stand_in;

/// What a link peer's tests read of how a link ended, and what they build
/// a stand-in relay's sessions and scripts from.
pub use climon2_link::{
    Advertisement, EndReason, Ended, HubClose, Link, Next, RelayClose, RelayEnd, RelayRecord,
    RelayStream, Session,
};
