//! A web view whose connection was lost (ADR 0019; resolution #238, item
//! 11; #915, item 8). The loop keeps its line for the grace
//! (`views::lingering`), so the library's thread keeps its holder, and
//! with it control of the session it holds. From the moment the loop says
//! so here the web view is away: it asks nothing and is sent nothing, and
//! what still waited for it is dropped. When the loop lets go of the line
//! the web view is gone, as any other.
//!
//! The library's thread keeps a holder only for a session that it holds.
//! One it has no use for it lets go of at once, and forgets here: the
//! loop then holds a line that nothing is kept for.
use super::{Exchange, Line, Slot, Viewing};

impl Slot {
    /// Its connection was lost: nothing of its session waits for it any
    /// more, no snapshot of it, no clipboard copy, and no answer.
    fn lingers(&mut self) {
        self.away = true;
        self.answer = None;
        self.snapshot = None;
        self.pulled = None;
        self.paired = None;
        self.discarded = None;
        self.drop_waiting();
    }
}

impl Line {
    /// The web view's connection was lost, and this line is kept for a
    /// while: the library's thread hears that the web view is away.
    pub(crate) fn lingers(&self) {
        self.exchange.with(self.view, Slot::lingers);
    }

    /// Whether the library's thread keeps something for this web view.
    pub(crate) fn kept(&self) -> bool {
        self.exchange.with(self.view, |_| ()).is_some()
    }
}

/// The library's side.
impl Exchange {
    /// Nothing is kept for `view` any more, whose connection was lost: it
    /// is not named again, also when its line goes.
    pub(crate) fn forget(&self, view: Viewing) {
        self.slots().slots.remove(&view);
    }
}

#[cfg(test)]
mod tests {
    // Each expectation is written from ADR 0019 and resolution #915, item
    // 8: during the grace the web monitor is still the controller and
    // sends no input.
    use super::super::{
        Ask, Asked, Drew, Said,
        tests::{VIEWED, show},
    };
    use super::*;
    use crate::asked::{Code, Refusal};

    /// A web view that is away is named so each time, with what it asked
    /// before its connection was lost, once. Nothing waits for it: not its
    /// `show`, not the bytes after it, no answer and no word of lost
    /// input. When its line goes it is gone as any other.
    #[test]
    fn wsel_04_a_web_view_that_is_away_is_sent_nothing_and_named_until_it_is_gone() {
        let exchange = Exchange::default();
        let line = exchange.line(VIEWED);
        let view = line.view;
        exchange.asked();
        exchange.show(view, show(1, b"restored"));
        assert!(!exchange.live(view, b"after"));
        let refused = Refusal {
            code: Code::Gone,
            text: None,
        };
        exchange.answer(view, Err(refused));
        exchange.discards(view);
        line.ask(Ask::Drew(Drew::Whole(1)));
        assert!(line.kept());

        line.lingers();
        let away = |asks| Asked {
            view,
            asks,
            gone: false,
            away: true,
        };
        assert_eq!(exchange.asked(), [away(vec![Ask::Drew(Drew::Whole(1))])]);
        assert_eq!(exchange.asked(), [away(vec![])], "it is named each time");
        assert_eq!(line.next(usize::MAX), None::<Said>);
        assert!(!line.waits(usize::MAX));
        assert_eq!(line.answer(), None);
        assert_eq!(line.discarded(), None);
        assert!(line.kept());

        drop(line);
        let gone = Asked {
            view,
            asks: vec![],
            gone: true,
            away: true,
        };
        assert_eq!(exchange.asked(), [gone]);
        assert_eq!(exchange.asked(), []);
    }

    /// A web view that the library's thread forgot is named no more, and
    /// its line is kept for nothing: what it does changes nothing, and it
    /// goes without a word.
    #[test]
    fn a_web_view_that_was_forgotten_is_named_no_more() {
        let exchange = Exchange::default();
        let line = exchange.line(VIEWED);
        let other = exchange.line(VIEWED);
        line.lingers();
        exchange.forget(line.view);
        assert!(!line.kept());
        assert!(other.kept());
        let named: Vec<_> = exchange.asked().into_iter().map(|at| at.view).collect();
        assert_eq!(named, [other.view]);
        line.lingers();
        drop(line);
        let named: Vec<_> = exchange.asked().into_iter().map(|at| at.view).collect();
        assert_eq!(named, [other.view]);
    }
}
