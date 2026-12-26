//! A plugin's standard error (#905, item 42): diagnostics for the host's
//! log. They are a plugin's own bytes, so the host keeps them only as
//! plain lines, each of a bounded length, and only a bounded amount: from
//! one plugin process, and from the processes a plugin has one after
//! another when it keeps crashing. Nothing else of them leaves here, and
//! no surface shows them.
use crate::plain;

/// The most bytes of one line the host reads. What a line has beyond them
/// is dropped, and a character they cut in two reads as U+FFFD.
pub const LONGEST_DIAGNOSTIC: usize = 500;

/// The most bytes of lines the host keeps from one plugin process, and
/// from every process a restarted plugin has until one of them has stayed
/// up [`crate::STEADY_AFTER`]. What is written after them is dropped.
pub const MOST_DIAGNOSTICS: usize = 65_536;

/// Cuts one plugin process's standard error into lines for the log. It
/// holds one unfinished line and the lines not yet taken, so never more
/// than [`MOST_DIAGNOSTICS`] bytes beside that line, however much it is
/// handed.
#[derive(Debug)]
pub(crate) struct Diagnostics {
    unfinished: Vec<u8>,
    /// How many more bytes of lines this process may have kept.
    left: usize,
    kept: Vec<String>,
}

impl Default for Diagnostics {
    fn default() -> Self {
        Self::allowing(MOST_DIAGNOSTICS)
    }
}

impl Diagnostics {
    /// One that keeps no more than `left` bytes of lines.
    pub(crate) fn allowing(left: usize) -> Self {
        Self {
            unfinished: Vec::new(),
            left,
            kept: Vec::new(),
        }
    }

    /// How many more bytes of lines may be kept.
    pub(crate) fn left(&self) -> usize {
        self.left
    }

    /// Reads `bytes` of standard error. A line feed ends a line; every
    /// other control byte is dropped as it comes, and so is what a line
    /// has beyond its longest.
    pub(crate) fn push(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            if byte == b'\n' {
                self.end_line();
            } else if !byte.is_ascii_control() && self.unfinished.len() < LONGEST_DIAGNOSTIC {
                self.unfinished.push(byte);
            }
        }
    }

    /// Ends the unfinished line, as the end of the process does. A line is
    /// kept whole or not at all: the first that does not fit in what is
    /// left ends the keeping, and an empty one is never kept.
    pub(crate) fn end_line(&mut self) {
        let bytes = std::mem::take(&mut self.unfinished);
        let line = plain::seen(&String::from_utf8_lossy(&bytes));
        if line.is_empty() {
            return;
        }
        match self.left.checked_sub(line.len()) {
            Some(left) => {
                self.left = left;
                self.kept.push(line);
            }
            None => self.left = 0,
        }
    }

    /// The lines kept since the last call, in order.
    pub(crate) fn take(&mut self) -> Vec<String> {
        std::mem::take(&mut self.kept)
    }
}
