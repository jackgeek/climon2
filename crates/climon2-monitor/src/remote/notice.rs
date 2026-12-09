//! The notice a monitor gives while it cannot read its pairing store
//! (#789; spec #705 as amended on 2026-12-08; resolution #778, item 6).
//! The links dialog and the status strip name the file and the error: at
//! once for a damaged store, and once looks have failed for five seconds
//! on the links' clock for an unreadable one, which another program may
//! hold for a moment. The first good look clears it. It is not a link
//! state: how each relay is shown stays the display function's.
use super::Remote;
use climon2_core::pairing;
use std::{io, time::Duration};

/// How long looks at an unreadable store fail before the user is told.
pub(super) const UNREADABLE: Duration = Duration::from_secs(5);

/// Why the watcher's last look failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Failure {
    /// The error, which names the file.
    error: String,
    /// The file was opened and found wrong; otherwise its open or read
    /// failed.
    damaged: bool,
}

impl Failure {
    /// A look that failed with `error`.
    pub(super) fn of(error: &io::Error) -> Self {
        let damaged =
            error.kind() == io::ErrorKind::InvalidData && pairing::unreadable(error).is_none();
        Self {
            error: error.to_string(),
            damaged,
        }
    }
}

impl Remote {
    /// Follows the watcher's last look: a failure is timed from when the
    /// roster first finds looks failing, and a good look clears it.
    pub(super) fn noticed(&mut self) {
        let failure = self.snapshots.failure();
        let since = self.failing.take().map(|(_, since)| since);
        self.failing = failure.map(|failure| (failure, since.unwrap_or_else(|| self.clock.now())));
    }

    /// What the links dialog and the status strip say of the store, while
    /// looks fail: the file and the error, once the user is to be told.
    pub(crate) fn notice(&self) -> Option<String> {
        let (failure, since) = self.failing.as_ref()?;
        let long = self.clock.now().saturating_duration_since(*since) >= UNREADABLE;
        (failure.damaged || long).then(|| format!("relay changes not followed: {}", failure.error))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// #778, item 1: a file opened and found wrong is damaged; one whose
    /// open or read failed, or any other failed look, is not, and waits
    /// five seconds to be told.
    #[test]
    fn only_a_file_found_wrong_is_damaged() {
        let damaged = io::Error::new(io::ErrorKind::InvalidData, "damaged pairing file");
        assert!(Failure::of(&damaged).damaged);
        let refused = io::Error::from(io::ErrorKind::PermissionDenied);
        let file = std::path::Path::new("relays.json");
        assert!(!Failure::of(&pairing::Unreadable::error(file, refused)).damaged);
        assert!(!Failure::of(&io::Error::other("no folder")).damaged);
        let held = io::Error::new(io::ErrorKind::InvalidData, "held");
        assert!(!Failure::of(&pairing::Unreadable::error(file, held)).damaged);
    }
}
