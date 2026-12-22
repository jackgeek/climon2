//! macOS shows times and widths as Unix does, but most of its keyboards
//! send Forward Delete only as Fn+Backspace.
pub(super) use super::unix::{columns, local_datetime, utc_offset};

/// Most Mac keyboards have no Forward Delete key: Fn+Backspace sends it.
pub(super) const FORWARD_DELETE_NEEDS_FN: bool = true;

#[cfg(test)]
mod tests {
    /// The Delete key is named with Fn+Backspace on macOS.
    #[test]
    fn forward_delete_needs_fn_on_macos() {
        assert!(crate::presentation::forward_delete_needs_fn());
    }
}
