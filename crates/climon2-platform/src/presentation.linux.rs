//! Linux shows times and widths as Unix does, and its keyboards have a
//! Delete key.
pub(super) use super::unix::{columns, local_datetime, utc_offset};

/// Linux keyboards send Forward Delete with a Delete key of its own.
pub(super) const FORWARD_DELETE_NEEDS_FN: bool = false;

#[cfg(test)]
mod tests {
    /// The Delete key is named "Del" alone on Linux.
    #[test]
    fn forward_delete_needs_no_fn_on_linux() {
        assert!(!crate::presentation::forward_delete_needs_fn());
    }
}
