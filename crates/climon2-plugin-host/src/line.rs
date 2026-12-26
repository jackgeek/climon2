//! Framing (#905, items 1 to 4): one message per line. Everything here is
//! read from a plugin, so it holds a bounded number of bytes and never
//! trusts one of them.
use std::fmt;

/// The most bytes a line may have, its line feed included.
pub const LONGEST_LINE: usize = 65_536;

/// How a plugin broke the contract. Whichever it is, the host kills the
/// plugin at once and treats it as crashed; the user reads one sentence for
/// them all, and the kind is for the host's log and the conformance kit.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Violation {
    /// A raw byte below 0x20 other than the line feed that ends a line: a
    /// carriage return among them.
    ControlByte,
    /// A line of more than [`LONGEST_LINE`] bytes.
    TooLong,
    NotUtf8,
    /// Not one JSON object: no JSON at all, a batch, or a bare value such
    /// as one behind a byte-order mark.
    NotJson,
    /// A JSON object that is no request, notification or answer of the
    /// contract's JSON-RPC subset.
    NotAMessage,
    /// A message the contract does not allow at this point.
    OutOfOrder,
}

impl fmt::Display for Violation {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("it broke the contract")
    }
}

impl std::error::Error for Violation {}

/// Cuts a plugin's output into lines. It keeps at most one unfinished line,
/// so never more than [`LONGEST_LINE`] bytes, however much it is handed.
#[derive(Debug, Default)]
pub struct Lines {
    unfinished: Vec<u8>,
    broken: bool,
}

impl Lines {
    /// The lines `bytes` finish, in order, each without its line feed. The
    /// first line that breaks the framing ends the list, and nothing after
    /// it is ever read: not in these bytes and not in later ones.
    pub fn push(&mut self, bytes: &[u8]) -> Vec<Result<String, Violation>> {
        let mut lines = Vec::new();
        for &byte in bytes {
            if self.broken {
                break;
            }
            if let Some(line) = self.take(byte) {
                self.broken = line.is_err();
                lines.push(line);
            }
        }
        lines
    }

    /// The line `byte` finishes or breaks, if it does either.
    fn take(&mut self, byte: u8) -> Option<Result<String, Violation>> {
        if byte == b'\n' {
            let line = std::mem::take(&mut self.unfinished);
            return Some(String::from_utf8(line).map_err(|_| Violation::NotUtf8));
        }
        if byte < 0x20 {
            return Some(Err(Violation::ControlByte));
        }
        if self.unfinished.len() + 1 == LONGEST_LINE {
            return Some(Err(Violation::TooLong));
        }
        self.unfinished.push(byte);
        None
    }
}
