//! The snapshot of its session that a web view asked for (`snapshot_take`),
//! from when the library's thread took it until the loop has sent it. There
//! is one for each web view at most, and the monitor library counts its
//! memory for as long as it is here ([`crate::snapshot`]).
//!
//! It is of the session that the web view shows. Once the web view shows
//! that no more, because another web view took it or its user chose
//! another, the library's thread takes the snapshot away, and what of it was
//! not sent never is.
use super::{Exchange, Line, Viewing};
use crate::snapshot::Snapshot;

/// A snapshot, and the session reference of its session.
#[derive(Debug)]
pub(super) struct Copied {
    session: String,
    snapshot: Snapshot,
}

/// The library's side.
impl Exchange {
    /// `snapshot` of `session` is there for `view`, unless its connection
    /// is lost: nobody would send it.
    pub(crate) fn copy(&self, view: Viewing, session: &str, snapshot: Snapshot) {
        let session = session.to_owned();
        self.with(view, |slot| {
            let there = !(slot.away || slot.gone);
            slot.snapshot = there.then_some(Copied { session, snapshot });
        });
    }

    /// `view` may have a snapshot of `session` and of no other session, or
    /// of none.
    pub(crate) fn copies_of(&self, view: Viewing, session: Option<&str>) {
        self.with(view, |slot| {
            slot.snapshot
                .take_if(|copied| session != Some(&*copied.session));
        });
    }
}

impl Line {
    /// The snapshot that the web view is to be sent. None once it may not
    /// have it any more.
    pub(crate) fn snapshot(&self) -> Option<Snapshot> {
        let snapshot = |slot: &mut super::Slot| {
            let copied = slot.snapshot.as_ref();
            copied.map(|copied| copied.snapshot.clone())
        };
        self.exchange.with(self.view, snapshot)?
    }

    /// The web view was sent all of its snapshot: nothing of it is kept.
    pub(crate) fn copied(&self) {
        self.exchange.with(self.view, |slot| slot.snapshot = None);
    }
}

#[cfg(test)]
mod tests {
    // WTERM-08 of the web monitor acceptance documents, in the crate.
    use super::super::tests::VIEWED;
    use super::*;
    use crate::snapshot::tests::rows;
    use std::sync::Arc;

    /// A snapshot, and what tells whether anything holds it still.
    fn snapshot() -> (Snapshot, impl Fn() -> bool) {
        let snapshot: Snapshot = Arc::new(rows(1, "text"));
        let held = Arc::downgrade(&snapshot);
        (snapshot, move || held.upgrade().is_some())
    }

    /// A snapshot is there until it was sent, or until its session is not
    /// the one that the web view shows, and is let go of then.
    #[test]
    fn wterm_08_a_snapshot_is_kept_until_it_is_sent_or_its_session_goes() {
        let exchange = Exchange::default();
        let line = exchange.line(VIEWED);
        assert!(line.snapshot().is_none());
        for shown in [Some("a"), Some("b"), None] {
            let (snapshot, held) = snapshot();
            exchange.copy(line.view, "a", snapshot);
            exchange.copies_of(line.view, shown);
            assert_eq!(line.snapshot().is_some(), shown == Some("a"), "{shown:?}");
            assert_eq!(held(), shown == Some("a"), "{shown:?}");
            line.copied();
            assert!(line.snapshot().is_none());
            assert!(!held());
        }
    }

    /// Nothing is kept for a web view whose connection is lost: neither
    /// what was there nor what was taken for it meanwhile.
    #[test]
    fn wterm_08_no_snapshot_is_kept_for_a_connection_that_is_lost() {
        let exchange = Exchange::default();
        let line = exchange.line(VIEWED);
        let view = line.view;
        let (before, held) = snapshot();
        exchange.copy(view, "a", before);
        line.lingers();
        assert!(!held());
        let (after, held) = snapshot();
        exchange.copy(view, "a", after);
        assert!(!held(), "it is away");

        let line = exchange.line(VIEWED);
        let view = line.view;
        drop(line);
        let (after, held) = snapshot();
        exchange.copy(view, "a", after);
        assert!(!held(), "it is gone");
    }
}
