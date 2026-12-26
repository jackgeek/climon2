//! A page that connected again by itself (#1388), on its way between the
//! loop and the library's thread. The loop says which page the web view is
//! and the session that it showed last; whether it has that session back is
//! decided beside the monitor library (`library::resuming`). Until that is
//! known, for one turn of that thread, the loop tells the page nothing of
//! its state, so that the first it hears is how its session stands.
use super::{Ask, Exchange, Line, Room, Slot, Viewing};
use crate::pairing::{Browser, Whose};

/// A page of a paired browser: the web views with which it connects one
/// after another are the same page. Another tab of that browser is another
/// page, and so is this one once its user loads it again.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Page {
    /// The paired browser, which signed in as it.
    whose: Whose,
    /// The identifier that the page made for itself.
    id: String,
}

impl Page {
    /// The page of `browser` with the identifier `id`.
    pub(crate) fn of(browser: &Browser, id: &str) -> Self {
        Self {
            whose: browser.whose(),
            id: id.to_owned(),
        }
    }

    /// The paired browser whose page it is.
    pub(crate) fn whose(&self) -> &Whose {
        &self.whose
    }
}

impl Line {
    /// The web view's page connected again by itself, and showed the
    /// session with the session reference `session` last.
    pub(crate) fn returns(&self, session: &str) {
        self.exchange.with(self.view, |slot| slot.coming = true);
        self.ask(Ask::Returns(session.to_owned()));
    }

    /// Whether it is told nothing of its state yet: it has no room yet, or
    /// its page is back and it is not known yet how its session stands.
    pub(crate) fn comes(&self) -> bool {
        let comes = |slot: &mut Slot| slot.coming || slot.room != Room::Held;
        self.exchange.with(self.view, comes) == Some(true)
    }
}

/// The library's side.
impl Exchange {
    /// It is known how the session of `view`, whose page is back, stands:
    /// that is its `selection`.
    pub(crate) fn came(&self, view: Viewing) {
        self.with(view, |slot| slot.coming = false);
    }
}

#[cfg(test)]
pub(crate) mod tests {
    // Each expectation is written from the web view protocol's Hello
    // section and from resolution #915's rule that a session is taken from
    // nobody by itself.
    use super::super::tests::VIEWED;
    use super::*;
    use crate::{
        key::tests::{BASE_POINT, DOUBLED},
        pairing::tests::browser,
    };

    /// The page `id` of one paired browser.
    pub(crate) fn page(id: &str) -> Page {
        Page::of(&browser(BASE_POINT, "Phone"), id)
    }

    /// A web view, later than each with a lower `number`.
    pub(crate) fn viewing(number: u64) -> Viewing {
        Viewing(number)
    }

    /// The page `id` of another paired browser.
    pub(crate) fn elsewhere(id: &str) -> Page {
        Page::of(&browser(DOUBLED, "Laptop"), id)
    }

    /// A page is known by its identifier and its paired browser, by both.
    #[test]
    fn wloss_10_a_page_is_one_of_its_paired_browser_alone() {
        assert_eq!(page("a"), page("a"));
        assert_ne!(page("a"), page("b"), "another tab");
        assert_ne!(page("a"), elsewhere("a"), "another browser");
    }

    /// The loop waits from when a page is back until the library's thread
    /// said how its session stands, and for that web view alone.
    #[test]
    fn wloss_10_the_loop_waits_until_it_is_known_how_a_session_stands() {
        let exchange = Exchange::default();
        let line = exchange.line(VIEWED);
        let other = exchange.line(VIEWED);
        assert!(!line.comes());
        line.returns("0b7c");
        assert!(line.comes() && !other.comes());
        let asks = [Ask::Report(VIEWED), Ask::Returns("0b7c".to_owned())];
        assert_eq!(exchange.asked()[0].asks, asks);
        assert!(line.comes(), "asked, and not known yet");
        exchange.came(other.view);
        assert!(line.comes());
        exchange.came(line.view);
        assert!(!line.comes());
        line.returns("0b7c");
        exchange.forget(line.view);
        assert!(!line.comes(), "nobody will say");
    }
}
