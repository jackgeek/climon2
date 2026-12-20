//! Linux keeps the hard limit within what the kernel allows, so a raise is
//! bounded by the hard limit alone (#1256).
pub(super) use super::unix::{raise, restore};

/// Linux sets no bound of its own beyond the hard limit.
pub(super) fn kernel_most() -> u64 {
    u64::MAX
}
