//! What a web view's `relay_pair` came to (resolution #1135, "Pairing
//! runs"), from when the library's thread knows it until the loop has said
//! it, and what web views did to the relays, until the loop has recorded
//! it.
//!
//! A pairing belongs to the web monitor once it is asked for, and ends
//! whether its web view stays or not. What it came to lies here only for
//! a web view that is still connected: one whose connection is over or
//! lost is never told, and finds the relay in its list when it is back.
//! What is to be recorded waits for the loop whoever asked.
//!
//! No more waits here than the web views can ask in a turn: each is read
//! no further until its change has its `result`, and one pairing runs at
//! a time.
use super::{Exchange, Line, Slot, Viewing};
use crate::linking::{Done, Outcome};

/// What the `relay_pair` with this number came to.
#[derive(Debug)]
pub(super) struct Came {
    id: u64,
    outcome: Outcome,
}

/// The library's side.
impl Exchange {
    /// The `relay_pair` with the number `id` of `view` came to `outcome`,
    /// unless its connection is lost: nobody would say it.
    pub(crate) fn paired(&self, view: Viewing, id: u64, outcome: Outcome) {
        self.with(view, |slot| {
            let there = !(slot.away || slot.gone);
            slot.paired = there.then_some(Came { id, outcome });
        });
    }

    /// A web view's request did `done` to a relay, which is to be
    /// recorded.
    pub(crate) fn linked(&self, done: Done) {
        self.slots().linked.push(done);
    }
}

/// The loop's side.
impl Exchange {
    /// What web views did to the relays since the last call, in order.
    pub(crate) fn links(&self) -> Vec<Done> {
        std::mem::take(&mut self.slots().linked)
    }
}

impl Line {
    /// Its web view's request did `done` to a relay, as the loop itself
    /// found: it is recorded with what the library's thread leaves.
    pub(crate) fn linked(&self, done: Done) {
        self.exchange.linked(done);
    }

    /// What the web view's `relay_pair` with the number `id` came to, once
    /// that is known. It is given once.
    pub(crate) fn paired(&self, id: u64) -> Option<Outcome> {
        let paired = |slot: &mut Slot| {
            let came = slot.paired.take_if(|came| came.id == id)?;
            Some(came.outcome)
        };
        self.exchange.with(self.view, paired)?
    }
}

#[cfg(test)]
mod tests {
    // WLINK-03 of the web monitor acceptance documents, in the crate. Each
    // expectation is written from that row and from resolution #1135,
    // "Pairing runs" and "Records".
    use super::super::tests::VIEWED;
    use super::*;
    use crate::{
        asked::{Code, Refusal},
        linking::tests::who,
    };
    use serde_json::json;

    fn busy() -> Outcome {
        Err(Refusal {
            code: Code::Busy,
            text: None,
        })
    }

    /// WLINK-03: what a pairing came to is given to the web view that
    /// asked, under the number of its request, once, and to no other.
    #[test]
    fn wlink_03_a_pairing_is_answered_to_its_web_view_once() {
        let exchange = Exchange::default();
        let (line, other) = (exchange.line(VIEWED), exchange.line(VIEWED));
        assert_eq!(line.paired(3), None);
        let paired = || -> Outcome { Ok(vec![("name", json!("yak"))]) };
        exchange.paired(line.view, 3, paired());
        assert_eq!(other.paired(3), None);
        assert_eq!(line.paired(4), None, "another request");
        assert_eq!(line.paired(3), Some(paired()));
        assert_eq!(line.paired(3), None, "once");
        exchange.paired(line.view, 5, busy());
        assert_eq!(line.paired(5), Some(busy()));
    }

    /// WLINK-03: a web view whose connection is lost is not told what its
    /// pairing came to, neither one that ended before the loss nor one
    /// that ends after it, nor is one that is gone.
    #[test]
    fn wlink_03_a_web_view_that_is_lost_is_told_of_no_pairing() {
        let exchange = Exchange::default();
        let line = exchange.line(VIEWED);
        exchange.paired(line.view, 3, busy());
        line.lingers();
        assert_eq!(line.paired(3), None, "it ended before the loss");
        exchange.paired(line.view, 3, busy());
        assert_eq!(line.paired(3), None, "it ended after the loss");
        let gone = exchange.line(VIEWED);
        exchange.with(gone.view, |slot| slot.gone = true);
        exchange.paired(gone.view, 3, busy());
        assert_eq!(gone.paired(3), None);
    }

    /// What web views did to the relays waits for the loop in order,
    /// whoever asked, and is given once.
    #[test]
    fn what_was_done_to_a_relay_waits_for_the_loop_once() {
        let exchange = Exchange::default();
        let done = |did| Done {
            by: who(),
            did,
            relay: None,
            fingerprint: None,
            refused: None,
        };
        assert_eq!(exchange.links(), []);
        exchange.clone().linked(done("paired"));
        exchange.linked(done("forgotten"));
        assert_eq!(exchange.links(), [done("paired"), done("forgotten")]);
        assert_eq!(exchange.links(), []);
    }
}
