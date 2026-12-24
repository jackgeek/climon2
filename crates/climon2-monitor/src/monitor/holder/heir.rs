//! Which view a session goes back to (#1369; #239, item 7): the one that
//! held it most recently and still has it selected. A view that another
//! view took a session from (#1368) keeps it selected and is marked with
//! when that was, as a count of such takings. That mark is the whole
//! memory: it is one number in the record of a holder, and it goes when
//! the holder selects anything else, holds the session again or parts.
//! So a view that never held the session, one that parted, and one that
//! joined since have no claim to it.
use super::{Holder, Holders, SessionAt};
use crate::monitor::HolderId;

/// That another view took a session from this one, as the how manieth
/// taking of this monitor's.
#[derive(Debug, Eq, PartialEq)]
pub(super) struct Lost(u64);

impl Holders {
    /// Another view took the session `id` held (#1368): see
    /// [`Holder::lose`].
    pub(crate) fn lose(&mut self, id: HolderId) {
        self.hands += 1;
        let at = self.hands;
        if let Some(holder) = self.get_mut(id) {
            holder.lose(at);
        }
    }

    /// The view that `id` goes back to when its holder lets go of it: of
    /// those that lost it to another view and still have it selected, the
    /// one that lost it last.
    pub(crate) fn heir(&self, id: &SessionAt) -> Option<HolderId> {
        let lost = self.records.iter().filter_map(|(holder, record)| {
            let lost = record.lost_at(id)?;
            Some((lost, *holder))
        });
        lost.max().map(|(_, holder)| holder)
    }

    /// The view that held `id` let go of it, and nobody holds it: no view
    /// that lost it is said to have had it taken any more
    /// ([`Holder::taken`]).
    pub(crate) fn left(&mut self, id: &SessionAt) {
        for holder in self.records.values_mut() {
            holder.left(id);
        }
    }
}

impl Holder {
    /// Another view took the session it held, as the taking `at`: it
    /// keeps it selected and only reads it from now on, from its newest
    /// row, and no session is taken back for it by itself after a
    /// reconnect. Nothing changes for a view that holds none.
    fn lose(&mut self, at: u64) {
        let held = self.selected.as_mut();
        if let Some(held) = held.filter(|held| held.reads.is_none()) {
            held.reads = Some(0);
            held.lost = Some(Lost(at));
            self.reacquire.moved();
        }
    }

    /// Whether another view took the session it selected from it, and
    /// holds it still as far as is known.
    pub(crate) fn taken(&self) -> bool {
        self.selected
            .as_ref()
            .is_some_and(|selected| selected.lost.is_some())
    }

    /// The taking by which it lost `id`, while it has it selected still.
    fn lost_at(&self, id: &SessionAt) -> Option<u64> {
        let selected = self.selected.as_ref()?;
        let Lost(at) = selected.lost.as_ref().filter(|_| selected.id == *id)?;
        Some(*at)
    }

    /// The view that holds `id` let go of it: nothing is known from here
    /// on of who views it.
    fn left(&mut self, id: &SessionAt) {
        let selected = self.selected.as_mut();
        if let Some(selected) = selected.filter(|selected| selected.id == *id) {
            selected.lost = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{at, two};
    use super::*;
    use crate::monitor::holder::Returning;

    /// #1368: a view that lost the session it held reads it from its newest
    /// row, and is said to have had it taken until the view that took it
    /// lets go of that session. A view that reads keeps its place, and one
    /// that selected nothing is not changed.
    #[test]
    fn a_view_that_lost_its_session_reads_it_from_the_newest_row() {
        let mut holders = two();
        let sole = HolderId::SOLE;
        holders.at(sole).select(None);
        holders.lose(sole);
        let holder = holders.at(sole);
        assert_eq!((holder.selected(), holder.taken()), (None, false));
        holder.select(Some(at(1)));
        assert_eq!((holder.reads(), holder.taken()), (None, false));
        holders.lose(sole);
        let holder = holders.at(sole);
        assert_eq!((holder.reads(), holder.taken()), (Some(0), true));
        assert!(!holder.holds(&at(1)));
        // Where it reads is its own from now on.
        holder.read_at(&at(1), 7);
        holders.lose(sole);
        let holder = holders.at(sole);
        assert_eq!((holder.reads(), holder.taken()), (Some(7), true));
        holders.left(&at(2));
        assert!(holders.at(sole).taken(), "another session");
        holders.left(&at(1));
        let holder = holders.at(sole);
        assert_eq!((holder.reads(), holder.taken()), (Some(7), false));
        // One that only read it had nothing taken.
        holder.read(at(3));
        holders.lose(sole);
        let holder = holders.at(sole);
        assert_eq!((holder.reads(), holder.taken()), (Some(0), false));
    }

    /// #239, item 7: a session goes back to the view that lost it last and
    /// still has it selected. A view that lost another session, one that
    /// only reads it, one that selected something else since, one that
    /// holds it again and one that parted are not it.
    #[test]
    fn the_heir_is_the_view_that_lost_the_session_last_and_still_selects_it() {
        let mut holders = two();
        let first = HolderId::SOLE;
        let [second, third, reader] = [(); 3].map(|()| holders.join(Returning::Retake));
        assert_eq!(holders.heir(&at(1)), None, "its holder is no heir");
        holders.at(reader).read(at(1));
        // The second view lost another session before any lost this one.
        holders.at(second).select(Some(at(2)));
        holders.lose(second);
        assert_eq!(holders.heir(&at(1)), None, "nobody lost it");
        assert_eq!(holders.heir(&at(2)), Some(second));

        // The third view loses it first, then the first, then the second.
        for holder in [third, first, second] {
            holders.at(holder).select(Some(at(1)));
            holders.lose(holder);
            assert_eq!(holders.heir(&at(1)), Some(holder));
        }
        assert_eq!(holders.heir(&at(2)), None, "it selected another since");
        // The one that lost it last holds it again: the one before is next.
        holders.at(second).select(Some(at(1)));
        assert_eq!(holders.heir(&at(1)), Some(first));
        holders.part(first);
        assert_eq!(holders.heir(&at(1)), Some(third));
        holders.at(third).select(Some(at(3)));
        assert_eq!(holders.heir(&at(1)), None, "the reader never held it");
    }

    /// What is remembered of a taking is one number in a record: a view
    /// that loses its session again and again is in the order once.
    #[test]
    fn a_view_is_in_the_order_once_however_often_it_loses_a_session() {
        let mut holders = two();
        let first = HolderId::SOLE;
        let second = holders.join(Returning::Retake);
        for _ in 0..3 {
            for holder in [first, second] {
                holders.at(holder).select(Some(at(1)));
                holders.lose(holder);
            }
        }
        assert_eq!(holders.heir(&at(1)), Some(second));
        holders.at(second).select(None);
        assert_eq!(holders.heir(&at(1)), Some(first));
        holders.at(first).select(None);
        assert_eq!(holders.heir(&at(1)), None);
    }
}
