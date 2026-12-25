//! The monitor's own title for its host
//! (docs/for-humans/protocol/monitor-host/title.md, #1504): how the terminal
//! interface delivers the monitor library's host attention count. Nothing
//! but that count varies in it.

/// Saves the host's title on its title stack, as the monitor starts.
pub(crate) const PUSH: &[u8] = b"\x1b[22;0t";
/// Restores the title [`PUSH`] saved, at orderly exit. A host without a
/// title stack ignores both.
pub(crate) const POP: &[u8] = b"\x1b[23;0t";

/// Sets the host's title while `count` connected sessions need attention.
pub(crate) fn set(count: usize) -> Vec<u8> {
    let counted = match count {
        0 => String::new(),
        count => format!(" ({count})"),
    };
    format!("\x1b]2;\u{1f517} climon2{counted}\x07").into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// NOT-04 (pure supplement): the host's title has the exact bytes of its
    /// protocol page, with the count while there is one.
    #[test]
    fn not_04_the_hosts_title_counts_the_sessions_needing_attention() {
        assert_eq!(set(0), b"\x1b]2;\xf0\x9f\x94\x97 climon2\x07");
        assert_eq!(set(1), b"\x1b]2;\xf0\x9f\x94\x97 climon2 (1)\x07");
        assert_eq!(set(120), b"\x1b]2;\xf0\x9f\x94\x97 climon2 (120)\x07");
        assert_eq!((PUSH, POP), (&b"\x1b[22;0t"[..], &b"\x1b[23;0t"[..]));
    }
}
