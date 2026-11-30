//! The link peers (spec #488; acceptance, Evidence policy): the test-only
//! programs that stand on the far side of a monitor link, or on its path,
//! in place of a real relay, hub monitor or attacker. It is never shipped,
//! and builds on every platform, so the Unix end-to-end suites and the
//! Windows Pair suites use the same peers (#550).
//!
//! - [`stand_in`]: the link peer stand-in, a relay that speaks the link's
//!   bytes itself, exact or with one deliberate defect.
//! - [`hub`]: a stand-in hub monitor that pairs with a relay and links.
//! - [`proxy`]: the on-path proxy, which stands for every attacker on the
//!   path of a monitor link.

pub mod hub;
pub mod proxy;
pub mod stand_in;

/// What a link peer's tests read of how a link ended.
pub use climon2_link::{Ended, HubClose, Link, RelayClose};
