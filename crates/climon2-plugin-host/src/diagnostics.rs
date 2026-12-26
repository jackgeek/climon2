//! A plugin's standard error (#905, item 42): diagnostics for the host's
//! log. They are a plugin's own bytes, so the host keeps them only as
//! lines without control characters, each of a bounded length, and only a
//! bounded amount from one plugin process. Nothing else of them leaves
//! here, and no surface shows them.

/// The most bytes of one line the host reads. What a line has beyond them
/// is dropped, and a character they cut in two reads as U+FFFD.
pub const LONGEST_DIAGNOSTIC: usize = 500;

/// The most bytes of lines the host keeps from one plugin process. What a
/// process writes after them is dropped.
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
        Self {
            unfinished: Vec::new(),
            left: MOST_DIAGNOSTICS,
            kept: Vec::new(),
        }
    }
}

impl Diagnostics {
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
        let line = plain(&String::from_utf8_lossy(&bytes));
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

/// `text` as the log may hold it: no control character of any kind.
fn plain(text: &str) -> String {
    let kept = text.chars().filter(|character| !character.is_control());
    kept.collect()
}
