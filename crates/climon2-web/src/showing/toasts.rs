//! The toasts of the web views, on their way between the loop and the
//! library's thread (#1399). That thread has the one queue: it leaves here
//! the `toast` message each web view is to show, the newest alone, and the
//! loop says here what each web view did with it. The time a toast has is
//! measured on the web monitor's clock ([`crate::clock`]), which the loop
//! reads: it leaves its last reading here too.
use super::{Exchange, Line, Viewing};
use std::time::Duration;

/// The `toast` of a web view that is to show none any more.
pub(crate) const NO_TOAST: &str = "{\"type\":\"toast\",\"toast\":null}";

/// What a web view did with a toast.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum How {
    /// `toast_shown`: it shows it in full.
    Shown,
    /// `toast_blocked`: it has no clear spot for it.
    Blocked,
    /// `toast_dismissed`: its user dismissed it.
    Dismissed,
}

/// What a web view did with the toast with the number `toast`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Toasted {
    pub(crate) toast: u64,
    pub(crate) how: How,
}

/// The loop's side.
impl Exchange {
    /// The web monitor's clock reads `now`.
    pub(crate) fn reads(&self, now: Duration) {
        self.slots().now = now;
    }
}

impl Line {
    /// The newest `toast` message. Empty while the web view was never to
    /// show one.
    pub(crate) fn toast(&self) -> String {
        let toast = self.exchange.with(self.view, |slot| slot.toast.clone());
        toast.unwrap_or_default()
    }
}

/// The library's side.
impl Exchange {
    /// What the web monitor's clock read last.
    pub(crate) fn now(&self) -> Duration {
        self.slots().now
    }

    /// `view` is told this `toast` message from now on.
    pub(crate) fn toast(&self, view: Viewing, toast: String) {
        self.with(view, |slot| slot.toast = toast);
    }
}

#[cfg(test)]
mod tests {
    // Each expectation is written from resolution #1137 (one queue per web
    // monitor) and the web view protocol's `toast`.
    use super::super::{Ask, tests::VIEWED};
    use super::*;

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

    /// WTOAST-02: the library's thread has the loop's last reading of the
    /// web monitor's clock.
    #[test]
    fn wtoast_02_the_librarys_thread_has_the_web_monitors_time() {
        let exchange = Exchange::default();
        assert_eq!(exchange.now(), Duration::ZERO);
        exchange.clone().reads(Duration::from_millis(2_999));
        assert_eq!(exchange.now(), Duration::from_millis(2_999));
    }
}
