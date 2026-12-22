//! Clipboard copies on the host (#476, ADR 0023): the one copy the library
//! hands over, when the copy command (`Ctrl+Y`, #851) pulled the target
//! session's, is written to the host as one OSC 52 write to its clipboard,
//! and the notice says it was sent. Nothing else ever writes a clipboard
//! sequence.
use base64::{Engine, engine::general_purpose::STANDARD};

/// What the notice says once a copy is written: the monitor cannot tell
/// whether the host honours clipboard writes (#476 item 9).
pub(crate) const SENT: &str = "Sent to your terminal's clipboard";
/// What it says of a write some terminals do not take whole.
pub(crate) const SENT_LARGE: &str =
    "Sent to your terminal's clipboard. Check it: some terminals cut or drop a copy this large";
/// The longest write, in bytes, that the terminals the terminals guide
/// names take whole: a release constant (ADR 0023).
const SURE: usize = 600_000;

/// One OSC 52 write of `text` to the host's clipboard, its text base64
/// encoded and ended by BEL (owner decision on #476, 2026-11-29).
pub(crate) fn write(text: &[u8]) -> Vec<u8> {
    format!("\x1b]52;c;{}\x07", STANDARD.encode(text)).into_bytes()
}

/// What the notice says of a write of `bytes` bytes.
pub(crate) fn sent(bytes: usize) -> &'static str {
    if bytes > SURE { SENT_LARGE } else { SENT }
}

#[cfg(test)]
mod tests {
    use super::{SENT, SENT_LARGE, sent, write};

    /// #476 items 4 and 8 (pure; owner decision, 2026-11-29: the write ends
    /// with BEL): a copy is one OSC 52 write to the clipboard, its bytes
    /// base64 encoded exactly, non-UTF-8 ones included.
    #[test]
    fn a_copy_is_one_clipboard_write_ended_by_bel() {
        assert_eq!(write(b"Hello"), b"\x1b]52;c;SGVsbG8=\x07");
        assert_eq!(write(b"\x00\xff"), b"\x1b]52;c;AP8=\x07");
    }

    /// ADR 0023 (pure): a copy of any size is still one write, and a write
    /// of more than 600,000 bytes is sent with a warning to check it.
    #[test]
    fn a_write_past_600_000_bytes_says_to_check_it() {
        let largest = write(&[b'x'; 449_994]);
        assert_eq!(largest.len(), 600_000);
        assert_eq!(sent(largest.len()), "Sent to your terminal's clipboard");
        let larger = write(&[b'x'; 449_995]);
        assert_eq!(larger.len(), 600_004);
        assert_eq!(sent(larger.len()), SENT_LARGE);
        assert!(SENT_LARGE.starts_with(SENT));
        let megabyte = write(&[0xff; 1_048_576]);
        assert_eq!(megabyte.iter().filter(|byte| **byte == 0x1b).count(), 1);
        assert_eq!(megabyte.len(), 8 + 1_398_104);
        assert_eq!(sent(1), SENT);
    }
}
