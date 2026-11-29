//! Clipboard copies on the host (#476): prefix+c asks the library for the
//! active session's held copy, and every copy the library hands over is
//! written to the host as one OSC 52 write to its clipboard. Nothing else
//! ever writes a clipboard sequence.
use crate::Interface;
use base64::{Engine, engine::general_purpose::STANDARD};
use climon2_monitor::{self as library, Choice};

impl Interface {
    /// Prefix+c (#476), in every state, the Delete confirmation and the key
    /// introduction included: the library sends the active session's held
    /// copy, and says so in its notice.
    pub(crate) fn copy(&mut self) {
        self.ask(library::Action::Choose(Choice::Copy));
    }
}

/// One OSC 52 write of `text` to the host's clipboard, its text base64
/// encoded and ended by BEL (owner decision on #476, 2026-11-29).
pub(crate) fn write(text: &[u8]) -> Vec<u8> {
    format!("\x1b]52;c;{}\x07", STANDARD.encode(text)).into_bytes()
}

#[cfg(test)]
mod tests {
    use super::write;

    /// #476 items 4 and 8 (pure; owner decision, 2026-11-29: the write ends
    /// with BEL): a copy is one OSC 52 write to the clipboard, its bytes
    /// base64 encoded exactly, non-UTF-8 ones included.
    #[test]
    fn a_copy_is_one_clipboard_write_ended_by_bel() {
        assert_eq!(write(b"Hello"), b"\x1b]52;c;SGVsbG8=\x07");
        assert_eq!(write(b"\x00\xff"), b"\x1b]52;c;AP8=\x07");
    }
}
