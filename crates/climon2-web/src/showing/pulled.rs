//! What a web view's `clipboard_pull` came to (ADR 0023; resolution #1263,
//! items 24 to 26), from when the library's thread knows it until the loop
//! has said it: why there is no copy, or the whole copy, which the loop
//! sends in parts.
//!
//! The web monitor has room for one copy. A copy lies here for the one web
//! view that asked for it, and for no longer than it takes to send it:
//! the loop takes it away with its last part, a later `clipboard_pull` of
//! any web view takes it away unsent, and so does the loss of the web
//! view's connection. Then nothing of it is held anywhere.
use super::{Exchange, Line, Slot, Viewing};
use crate::{
    asked::{Code, Refusal},
    copy::Copy,
};

/// What a `clipboard_pull` came to: the whole copy, or why there is none.
pub(crate) type Pulled = Result<Copy, Refusal>;

/// What the request with this number came to.
#[derive(Debug)]
pub(super) struct Came {
    id: u64,
    pulled: Pulled,
}

impl Slot {
    /// A copy that it was still being sent is sent no further: another web
    /// view asked for one. Why its request has none is kept.
    fn abandons(&mut self) {
        if let Some(Came { pulled, .. }) = &mut self.pulled
            && pulled.is_ok()
        {
            *pulled = Err(Refusal {
                code: Code::Abandoned,
                text: None,
            });
        }
    }
}

/// The library's side.
impl Exchange {
    /// The `clipboard_pull` with the number `id` of `view` came to
    /// `pulled`, unless its connection is lost: nobody would send it.
    /// Whether it was left for the web view.
    pub(crate) fn pulled(&self, view: Viewing, id: u64, pulled: Pulled) -> bool {
        let left = self.with(view, |slot| {
            let there = !(slot.away || slot.gone);
            slot.pulled = there.then_some(Came { id, pulled });
            there
        });
        left == Some(true)
    }

    /// `view` asks for a copy: nothing of an earlier request of its own
    /// waits for it any more, and a copy that any other web view was
    /// still being sent is abandoned.
    pub(crate) fn pulls(&self, view: Viewing) {
        for (other, slot) in &mut self.slots().slots {
            if *other == view {
                slot.pulled = None;
            } else {
                slot.abandons();
            }
        }
    }

    /// How many copies wait for web views.
    #[cfg(test)]
    pub(crate) fn copies(&self) -> usize {
        let slots = self.slots();
        let held = |slot: &&Slot| matches!(&slot.pulled, Some(came) if came.pulled.is_ok());
        slots.slots.values().filter(held).count()
    }
}

impl Line {
    /// What the web view's `clipboard_pull` with the number `id` came to,
    /// once that is known. A copy stays here, for its next part, until
    /// [`Self::pulled_whole`]; why there is none is given once. What an
    /// earlier request came to is dropped.
    pub(crate) fn pulled(&self, id: u64) -> Option<Pulled> {
        let pulled = |slot: &mut Slot| {
            let came = slot.pulled.take().filter(|came| came.id == id)?;
            if let Ok(copy) = &came.pulled {
                let copy = copy.clone();
                slot.pulled = Some(came);
                return Some(Ok(copy));
            }
            Some(came.pulled)
        };
        self.exchange.with(self.view, pulled)?
    }

    /// The web view was sent all of its copy: nothing of it is kept.
    pub(crate) fn pulled_whole(&self) {
        self.exchange.with(self.view, |slot| slot.pulled = None);
    }
}

#[cfg(test)]
mod tests {
    // WCLIP-04, WCLIP-05 and WCLIP-08 of the web monitor acceptance
    // documents, in the crate. Each expectation is written from those rows
    // and from resolution #1263, items 24 to 26.
    use super::super::tests::VIEWED;
    use super::*;
    use crate::copy::tests::copy;

    fn refused(code: Code) -> Refusal {
        Refusal { code, text: None }
    }

    /// WCLIP-05: a copy is there for the web view that asked, part after
    /// part, until it was sent whole. Then nothing of it is held.
    #[test]
    fn wclip_05_a_copy_waits_for_the_web_view_that_asked_until_it_is_sent() {
        let exchange = Exchange::default();
        let line = exchange.line(VIEWED);
        let other = exchange.line(VIEWED);
        assert_eq!(line.pulled(4), None);
        let whole = copy("a copy");
        exchange.pulled(line.view, 4, Ok(whole.clone()));
        assert_eq!(exchange.copies(), 1);
        assert_eq!(other.pulled(4), None, "it is for one web view");
        assert_eq!(line.pulled(4), Some(Ok(whole.clone())));
        assert_eq!(line.pulled(4), Some(Ok(whole.clone())), "for each part");
        line.pulled_whole();
        assert_eq!(line.pulled(4), None);
        assert_eq!(exchange.copies(), 0);
        drop(line);
        assert_eq!(std::sync::Arc::strong_count(&whole), 1, "nobody holds it");
    }

    /// WCLIP-06: why there is no copy is said once.
    #[test]
    fn wclip_06_why_there_is_no_copy_is_given_once() {
        let exchange = Exchange::default();
        let line = exchange.line(VIEWED);
        exchange.pulled(line.view, 4, Err(refused(Code::NoCopy)));
        assert_eq!(exchange.copies(), 0);
        assert_eq!(line.pulled(4), Some(Err(refused(Code::NoCopy))));
        assert_eq!(line.pulled(4), None);
    }

    /// WCLIP-04: what an earlier request of the web view came to is not
    /// what its later one came to: it is dropped, a copy too.
    #[test]
    fn wclip_04_what_an_earlier_request_came_to_is_dropped() {
        let exchange = Exchange::default();
        let line = exchange.line(VIEWED);
        for earlier in [Ok(copy("of another session")), Err(refused(Code::Ended))] {
            exchange.pulled(line.view, 4, earlier);
            assert_eq!(line.pulled(9), None);
            assert_eq!(exchange.copies(), 0);
            assert_eq!(line.pulled(4), None, "it is gone");
        }
    }

    /// WCLIP-04: a web view that asks again is left nothing of its earlier
    /// request, and a copy that another web view was still being sent is
    /// abandoned, which that one is told. Why another has no copy stays as
    /// it is.
    #[test]
    fn wclip_04_a_later_fetch_abandons_a_copy_that_was_not_sent_whole() {
        let exchange = Exchange::default();
        let asks = exchange.line(VIEWED);
        let sent = exchange.line(VIEWED);
        let told = exchange.line(VIEWED);
        let idle = exchange.line(VIEWED);
        exchange.pulled(asks.view, 1, Ok(copy("its earlier one")));
        exchange.pulled(sent.view, 2, Ok(copy("half sent")));
        exchange.pulled(told.view, 3, Err(refused(Code::NoCopy)));
        exchange.pulls(asks.view);
        assert_eq!(exchange.copies(), 0, "no copy is held");
        assert_eq!(asks.pulled(1), None);
        assert_eq!(sent.pulled(2), Some(Err(refused(Code::Abandoned))));
        assert_eq!(sent.pulled(2), None);
        assert_eq!(told.pulled(3), Some(Err(refused(Code::NoCopy))));
        assert_eq!(idle.pulled(0), None);
    }

    /// WCLIP-08: a web view whose connection was lost is left no copy, and
    /// the one that waited for it is dropped. Nothing is kept for one that
    /// is gone.
    #[test]
    fn wclip_08_a_lost_connection_is_left_no_copy() {
        let exchange = Exchange::default();
        let line = exchange.line(VIEWED);
        let whole = copy("a copy");
        exchange.pulled(line.view, 4, Ok(whole.clone()));
        line.lingers();
        assert_eq!(exchange.copies(), 0);
        assert_eq!(std::sync::Arc::strong_count(&whole), 1);
        exchange.pulled(line.view, 5, Ok(whole.clone()));
        assert_eq!(exchange.copies(), 0, "it is away");
        assert_eq!(line.pulled(5), None);

        let gone = exchange.line(VIEWED);
        let view = gone.view;
        exchange.pulled(view, 6, Ok(whole.clone()));
        assert_eq!(exchange.copies(), 1);
        drop(gone);
        assert_eq!(exchange.copies(), 0, "at once");
        assert_eq!(std::sync::Arc::strong_count(&whole), 1);
        exchange.pulled(view, 6, Ok(whole.clone()));
        assert_eq!(exchange.copies(), 0, "it is gone");
        assert_eq!(std::sync::Arc::strong_count(&whole), 1);
    }
}
