//! The toasts of the web views, on their way between the loop and the
//! library's thread (#1399). That thread has the one queue: it leaves here
//! the `toast` message each web view is to show, the newest alone, and the
//! loop says here what each web view did with it. The time a toast has is
//! measured on the web monitor's clock ([`crate::clock`]), which the loop
//! reads: it leaves its last reading here too.
//!
//! An announcement is the web monitor's own toast, of a change to who can
//! get in (#1400): the loop leaves its words here, for the web views that
//! are connected then, and the library's thread takes them at its next
//! turn. None is for a web view that connects later. At most
//! [`ANNOUNCED_MOST`] wait: one more is not left, which the loop is told.
use super::{Exchange, Flow, Line, Viewing};
use serde_json::json;
use std::time::Duration;

/// The most announcements that wait for the library's thread.
pub(crate) const ANNOUNCED_MOST: usize = 64;

/// The `toast` of a web view that is to show none any more.
pub(crate) const NO_TOAST: &str = "{\"type\":\"toast\",\"toast\":null}";

/// What a web view did with a toast.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum How {
    /// `toast_shown`: it shows it in full.
    Shown,
    /// `toast_blocked`: it has no clear spot for it.
    Blocked,
    /// `toast_blocked` with `held`: it has none because its Snapshot mode
    /// is on.
    Held,
    /// `toast_dismissed`: its user dismissed it.
    Dismissed,
}

/// What a web view did with the toast with the number `toast`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Toasted {
    pub(crate) toast: u64,
    pub(crate) how: How,
}

/// An announcement that waits for the library's thread.
#[derive(Debug)]
pub(crate) struct Announced {
    pub(crate) text: String,
    /// The number that the next web view had when it was left.
    next: Viewing,
}

impl Announced {
    /// Whether `view` was connected when it was left.
    pub(crate) fn is_for(&self, view: Viewing) -> bool {
        view < self.next
    }
}

/// The loop's side.
impl Exchange {
    /// The web monitor's clock reads `now`.
    pub(crate) fn reads(&self, now: Duration) {
        self.slots().now = now;
    }

    /// Every web view that is connected now is to say `text` in an
    /// announcement. Whether it
    /// was left: not when as many wait as may.
    pub(crate) fn announces(&self, text: String) -> bool {
        let mut slots = self.slots();
        let next = Viewing(slots.next);
        let room = slots.announced.len() < ANNOUNCED_MOST;
        if room {
            slots.announced.push(Announced { text, next });
        }
        room
    }
}

impl Line {
    /// The newest `toast` message. Empty while the web view was never to
    /// show one.
    pub(crate) fn toast(&self) -> String {
        let toast = self.exchange.with(self.view, |slot| slot.toast.clone());
        toast.unwrap_or_default()
    }

    /// The `bell` message that the web view was not told yet, once.
    pub(crate) fn bell(&self) -> Option<String> {
        self.exchange.with(self.view, |slot| slot.bell.take())?
    }
}

/// The library's side.
impl Exchange {
    /// What the web monitor's clock read last.
    pub(crate) fn now(&self) -> Duration {
        self.slots().now
    }

    /// The announcements that were left since the last call, in order.
    pub(crate) fn announcements(&self) -> Vec<Announced> {
        std::mem::take(&mut self.slots().announced)
    }

    /// `view` is told this `toast` message from now on.
    pub(crate) fn toast(&self, view: Viewing, toast: String) {
        self.with(view, |slot| slot.toast = toast);
    }

    /// A bell rings in `view` for the toast with the number `toast` that it
    /// is told of, or for one that waits while it is told of none. One
    /// message stands for all that it was not told yet. A web view that is
    /// behind is told none, then or later: a late bell is worse than none.
    pub(crate) fn bell(&self, view: Viewing, toast: Option<u64>) {
        let message = json!({ "type": "bell", "toast": toast }).to_string();
        self.with(view, |slot| {
            if slot.flow == Flow::Following {
                slot.bell = Some(message);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    // Each expectation is written from resolution #1137 (one queue per web
    // monitor) and the web view protocol's `toast`.
    use super::super::{Ask, LIVE_MOST, Show, tests::VIEWED};
    use super::*;

    impl Exchange {
        /// The words of [`Self::announcements`].
        pub(crate) fn announced(&self) -> Vec<String> {
            let left = self.announcements().into_iter();
            left.map(|announced| announced.text).collect()
        }
    }

    /// WTOAST-01: each web view has its own newest `toast`, and none
    /// before its first. What it did with one is an ask in its turn. One
    /// that is gone is told none.
    #[test]
    fn wtoast_01_a_web_view_has_its_newest_toast_alone() {
        let exchange = Exchange::default();
        let (line, other) = (exchange.line(VIEWED), exchange.line(VIEWED));
        assert_eq!(line.toast(), "");
        exchange.toast(line.view, "first".to_owned());
        exchange.toast(line.view, "second".to_owned());
        assert_eq!(
            (line.toast(), other.toast()),
            ("second".to_owned(), String::new())
        );
        let shown = Ask::Toast(Toasted {
            toast: 7,
            how: How::Shown,
        });
        line.ask(shown.clone());
        assert_eq!(exchange.asked()[0].asks, [Ask::Report(VIEWED), shown]);
        exchange.forget(line.view);
        assert_eq!(line.toast(), "");
    }

    /// WTOAST-04, WLIM-07: a bell is said once, the newest for all that wait,
    /// to the web view it rings in alone. One that is behind is told none,
    /// neither what waited as it fell behind nor what rang meanwhile, also
    /// once it follows again.
    #[test]
    fn wlim_07_a_bell_is_dropped_for_a_web_view_that_is_behind() {
        let exchange = Exchange::default();
        let (line, other) = (exchange.line(VIEWED), exchange.line(VIEWED));
        assert_eq!(line.bell(), None);
        exchange.bell(line.view, Some(6));
        exchange.bell(line.view, Some(7));
        let bell = |toast: &str| Some(format!("{{\"toast\":{toast},\"type\":\"bell\"}}"));
        assert_eq!(line.bell(), bell("7"));
        assert_eq!((line.bell(), other.bell()), (None, None));
        exchange.bell(line.view, None);
        assert_eq!(line.bell(), bell("null"));

        exchange.bell(line.view, Some(8));
        exchange.bell(other.view, Some(8));
        assert!(!exchange.live(line.view, &vec![0; LIVE_MOST]));
        assert!(exchange.live(line.view, &[0]));
        assert_eq!((line.bell(), other.bell()), (None, bell("8")));
        exchange.bell(line.view, Some(9));
        assert_eq!(line.bell(), None);
        exchange.show(
            line.view,
            Show {
                message: String::new(),
                number: 2,
                restoration: Vec::new(),
            },
        );
        assert_eq!(line.bell(), None, "it is not made up");
        exchange.bell(line.view, Some(10));
        assert_eq!(line.bell(), bell("10"));
    }

    /// WTOAST-02: the library's thread has the loop's last reading of the
    /// web monitor's clock.
    #[test]
    fn wtoast_02_the_librarys_thread_has_the_web_monitors_time() {
        let exchange = Exchange::default();
        assert_eq!(exchange.now(), Duration::ZERO);
        exchange.clone().reads(Duration::from_millis(2_999));
        assert_eq!(exchange.now(), Duration::from_millis(2_999));
    }

    /// WTOAST-03: the announcements wait in the order they were left, and
    /// are taken once. At most 64 wait: one more is not left, and says so.
    #[test]
    fn wtoast_03_the_announcements_wait_in_order_up_to_a_bound() {
        let exchange = Exchange::default();
        assert_eq!(exchange.announced(), [""; 0]);
        let texts: Vec<String> = (0..64).map(|number| format!("Paired {number}")).collect();
        for text in &texts {
            assert!(exchange.clone().announces(text.clone()), "{text}");
        }
        assert!(!exchange.announces("Paired 64".to_owned()));
        assert_eq!(exchange.announced(), texts);
        assert_eq!(exchange.announced(), [""; 0]);
        assert!(exchange.announces("Revoked".to_owned()));
        assert_eq!(exchange.announced(), ["Revoked"]);
    }
}
