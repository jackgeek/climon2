//! What a relay's link thread writes to the store: the forgotten-by-relay
//! mark and the last-linked time. A refused write is logged and costs no
//! link (#778, item 7; #786).
use super::*;

/// How old the last-linked time in the snapshot must be before a link-up
/// writes its own: the time is the home's to within this (#786, item 1).
const LINKED_WITHIN: Duration = Duration::from_secs(60);
/// How long a relay that refused this monitor as not paired waits to be
/// dialled again when the forgotten-by-relay mark could not be written:
/// the slow pace of a refusing relay (#778, item 7).
const UNMARKED: Duration = Duration::from_secs(60);

impl Linking {
    /// When to dial `relay` again after `ending`, having been linked for
    /// `up`. A relay that answered "not paired" is recorded as having
    /// forgotten this hub monitor, and is never dialled again; when that
    /// record cannot be written, it is dialled again at the slow pace,
    /// so that the mark is tried again (#778, item 7).
    pub(super) fn after(&mut self, relay: &Relay, ending: Ending, up: Duration) -> Option<Instant> {
        if ending == redial::NOT_PAIRED && !self.forgotten_by_relay(relay) {
            return Some(self.clock.now() + UNMARKED);
        }
        self.next(ending, up)
    }

    /// Records that the relay forgot the pairing `dialled` was dialled
    /// with, so that no monitor dials it until a new pairing: whether it
    /// was recorded. A refusal is logged and costs nothing else.
    pub(super) fn forgotten_by_relay(&self, dialled: &Relay) -> bool {
        let marked = crate::links::change_relays(&self.store, |relays| {
            super::super::mark(relays, dialled, |record| record.forgotten_by_relay = true);
            io::Result::Ok(())
        });
        self.snapshots.look_now();
        let Err(error) = marked else {
            return true;
        };
        tracing::warn!(%error, relay = dialled.name, "relay's forgetting not recorded");
        false
    }

    /// Records that the pairing `dialled` was dialled with linked at
    /// `at`, unless the snapshot says a monitor of the home linked with it
    /// within [`LINKED_WITHIN`] of then, or the store says one linked later
    /// still: when the home last linked never moves backwards (#786).
    pub(super) fn linked_at(&self, dialled: &Relay, at: u64) {
        let stored = self.current().and_then(|relay| relay.last_linked_at);
        if stored.is_some_and(|stored| at.saturating_sub(stored) <= LINKED_WITHIN.as_secs()) {
            return;
        }
        let marked = crate::links::change_relays(&self.store, |relays| {
            super::super::mark(relays, dialled, |record| {
                record.last_linked_at = record.last_linked_at.max(Some(at));
            });
            io::Result::Ok(())
        });
        if let Err(error) = marked {
            tracing::warn!(%error, relay = dialled.name, "relay's link not recorded");
        }
        self.snapshots.look_now();
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::*;
    use super::*;

    /// #778, item 7: a relay that refused this monitor as not paired is
    /// never dialled again once the mark is recorded; when the store
    /// refuses the mark, it is dialled again a minute later, so that the
    /// mark is tried again.
    #[test]
    fn a_refused_mark_is_tried_again_a_minute_later() {
        let (mut linking, _heard, directory) = linking();
        let dialled = waiting(false, false);
        let mut relays = climon2_core::pairing::Pairings::default();
        relays.insert(dialled.clone()).unwrap();
        climon2_core::pairing::save_relays(&linking.store, &relays).unwrap();
        assert_eq!(
            linking.after(&dialled, redial::NOT_PAIRED, Duration::ZERO),
            None
        );
        let lock = directory.path().join("links/relays.lock");
        std::fs::remove_file(&lock).unwrap();
        std::fs::create_dir(&lock).unwrap();
        let later = linking.clock.now() + Duration::from_secs(60);
        let next = linking.after(&dialled, redial::NOT_PAIRED, Duration::ZERO);
        assert_eq!(next, Some(later));
    }
}
