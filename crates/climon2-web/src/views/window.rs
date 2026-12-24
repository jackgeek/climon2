//! The acknowledged window of one web view (web view protocol, The
//! acknowledged window; resolution #1134, M17): how many bytes of its
//! sessions it was sent and has not said that it drew. A page cannot hold
//! back what comes on a WebSocket, so the web monitor does: it sends a
//! binary message only while the bytes of it and of all that is
//! unacknowledged are [`UNACKNOWLEDGED_MOST`] together at most.
//!
//! A restoration is held to the window like any other bytes: one larger
//! than the window is sent in as many messages as it takes, each as the
//! web view acknowledges those before.
//!
//! A new `show` does not empty the window. What was sent of the `show`
//! before is still on its way, or still in the page, until an `ack` names
//! the new one: messages arrive in order, so the web view has then taken
//! all that came before it.
use std::cmp::Ordering;

/// The most bytes of its sessions that one web view has not acknowledged.
pub(super) const UNACKNOWLEDGED_MOST: usize = 512 * 1024;

/// What a web view was sent of its sessions, and what it drew.
#[derive(Debug, Default)]
pub(super) struct Window {
    /// None until its first `show`.
    latest: Option<Latest>,
    /// The bytes it was sent before the latest `show` that it had not
    /// acknowledged then, until it acknowledges that `show`.
    before: usize,
}

/// What a web view was sent of its latest `show`, and what it drew.
#[derive(Debug)]
struct Latest {
    /// The restoration number of the `show`.
    number: u32,
    /// How many of the bytes after the `show` are its restoration.
    restoration: usize,
    /// How many bytes it was sent after the `show`.
    sent: usize,
    /// How many of them it says that it drew.
    drawn: usize,
}

/// What an `ack` that the protocol allows came to.
#[derive(Debug, Default, Eq, PartialEq)]
pub(super) struct Acked {
    /// By it the restoration of the latest `show` is drawn whole.
    pub(super) whole: bool,
    /// Fewer bytes are unacknowledged than before it.
    pub(super) frees: bool,
}

impl Window {
    /// The restoration number of the latest `show`.
    pub(super) fn latest(&self) -> Option<u32> {
        self.latest.as_ref().map(|latest| latest.number)
    }

    /// How many bytes it was sent that it did not acknowledge.
    fn unacknowledged(&self) -> usize {
        let latest = self.latest.as_ref();
        self.before + latest.map_or(0, |latest| latest.sent - latest.drawn)
    }

    /// How many more bytes may be sent now.
    pub(super) fn room(&self) -> usize {
        UNACKNOWLEDGED_MOST.saturating_sub(self.unacknowledged())
    }

    /// Whether it has acknowledged everything it was sent.
    pub(super) fn is_clear(&self) -> bool {
        self.unacknowledged() == 0
    }

    /// It is sent the `show` with the number `number`, whose restoration
    /// has `restoration` bytes.
    pub(super) fn shows(&mut self, number: u32, restoration: usize) {
        self.before = self.unacknowledged();
        self.latest = Some(Latest {
            number,
            restoration,
            sent: 0,
            drawn: 0,
        });
    }

    /// It is sent `bytes` more bytes of the latest `show`.
    pub(super) fn sends(&mut self, bytes: usize) {
        if let Some(latest) = &mut self.latest {
            latest.sent += bytes;
        }
    }

    /// It says that it drew `bytes` bytes since the `show` with the number
    /// `restoration`. One for a `show` before the latest says nothing any
    /// more. None for a violation: a `show` that it was not sent, more
    /// bytes than it was sent, or fewer than it said before.
    pub(super) fn acked(&mut self, restoration: u32, bytes: u64) -> Option<Acked> {
        match restoration.cmp(&self.latest()?) {
            Ordering::Greater => None,
            Ordering::Less => Some(Acked::default()),
            Ordering::Equal => self.draws(bytes),
        }
    }

    /// It says that it drew `bytes` bytes since the latest `show`, and so
    /// that it has taken all that came before that `show`.
    fn draws(&mut self, bytes: u64) -> Option<Acked> {
        let (newly, whole) = self.latest.as_mut()?.draws(bytes)?;
        let before = std::mem::take(&mut self.before);
        Some(Acked {
            whole,
            frees: newly + before > 0,
        })
    }
}

impl Latest {
    /// It says that it drew `bytes` bytes in all. Gives how many of them
    /// are new, and whether they made its restoration whole. None for more
    /// than it was sent, or fewer than it said before.
    fn draws(&mut self, bytes: u64) -> Option<(usize, bool)> {
        let drawn = usize::try_from(bytes).ok()?;
        if drawn > self.sent {
            return None;
        }
        let newly = drawn.checked_sub(self.drawn)?;
        let whole = |drawn| drawn >= self.restoration;
        let completes = !whole(self.drawn) && whole(drawn);
        self.drawn = drawn;
        Some((newly, completes))
    }
}

#[cfg(test)]
mod tests {
    // WLIM-07 of the web monitor acceptance documents, at Contract: the
    // window's arithmetic. Each expectation is written from resolution
    // #1134, M17, and from the web view protocol's "The acknowledged
    // window" and its page for `ack`, with the limit as they state it.
    use super::*;

    const LIMIT: usize = 524_288;

    /// What an `ack` that freed something and made nothing whole came to.
    const FREED: Option<Acked> = Some(Acked {
        whole: false,
        frees: true,
    });

    /// What an `ack` that changed nothing came to.
    const NOTHING: Option<Acked> = Some(Acked {
        whole: false,
        frees: false,
    });

    /// A window that was sent the `show` 1 with a restoration of
    /// `restoration` bytes, and `sent` bytes.
    fn sent(restoration: usize, sent: usize) -> Window {
        let mut window = Window::default();
        window.shows(1, restoration);
        window.sends(sent);
        window
    }

    /// There is room for 512 KiB and not for a byte more, and each byte
    /// that is acknowledged makes room for one.
    #[test]
    fn wlim_07_the_window_has_room_for_512_kib_that_are_not_acknowledged() {
        assert_eq!(Window::default().room(), LIMIT);
        assert!(Window::default().is_clear());
        assert_eq!(Window::default().latest(), None);
        let mut window = sent(10, LIMIT - 1);
        assert_eq!(window.latest(), Some(1));
        assert_eq!(window.room(), 1);
        window.sends(1);
        assert_eq!(window.room(), 0);
        assert!(!window.is_clear());
        assert_eq!(window.acked(1, 1), FREED);
        assert_eq!(window.room(), 1);
        window.sends(1);
        assert_eq!(window.room(), 0);
        assert!(window.acked(1, LIMIT as u64).unwrap().frees);
        assert_eq!(window.room(), LIMIT - 1);
        assert!(!window.is_clear(), "a byte is left");
        assert_eq!(window.acked(1, LIMIT as u64 + 1), FREED);
        assert_eq!(window.room(), LIMIT);
        assert!(window.is_clear());
    }

    /// What was sent of a `show` counts until an `ack` names the next one,
    /// also through several, and an `ack` of no bytes is enough. An `ack`
    /// for the one before frees nothing.
    #[test]
    fn wlim_07_what_an_older_show_was_sent_counts_until_the_new_one_is_acknowledged() {
        let mut window = sent(10, 1000);
        assert!(window.acked(1, 400).unwrap().frees);
        window.shows(2, 10);
        assert_eq!(window.latest(), Some(2));
        assert_eq!(window.room(), LIMIT - 600);
        window.sends(50);
        window.shows(3, 10);
        window.sends(7);
        assert_eq!(window.room(), LIMIT - 657);
        assert_eq!(window.acked(2, 50), NOTHING);
        assert_eq!(window.acked(1, u64::MAX), NOTHING, "it says nothing");
        assert_eq!(window.room(), LIMIT - 657);
        assert_eq!(window.acked(3, 0), FREED);
        assert_eq!(window.room(), LIMIT - 7);
        assert_eq!(window.acked(3, 0), NOTHING);
        assert_eq!(window.acked(3, 7), FREED);
        assert!(window.is_clear());
    }

    /// A restoration is whole at its last byte and not one before, and
    /// that is said once.
    #[test]
    fn wlim_07_a_restoration_is_whole_at_its_last_byte_and_once() {
        let mut window = sent(8, 12);
        assert_eq!(window.acked(1, 0), NOTHING);
        assert_eq!(window.acked(1, 7), FREED);
        assert_eq!(window.acked(1, 7), NOTHING);
        let whole = Acked {
            whole: true,
            frees: true,
        };
        assert_eq!(window.acked(1, 8), Some(whole));
        assert_eq!(window.acked(1, 8), NOTHING);
        assert_eq!(window.acked(1, 12), FREED);
    }

    /// An `ack` is refused, and changes nothing, before any `show`, for a
    /// `show` that was not sent, for a byte more than was sent and for a
    /// byte fewer than the one before.
    #[test]
    fn wlim_07_an_ack_of_what_was_not_sent_or_that_falls_is_refused() {
        assert_eq!(Window::default().acked(0, 0), None);
        let mut window = sent(8, 12);
        assert_eq!(window.acked(2, 0), None);
        assert_eq!(window.acked(1, 13), None);
        assert_eq!(window.acked(1, u64::MAX), None);
        assert_eq!(window.acked(1, 5), FREED);
        assert_eq!(window.acked(1, 4), None);
        assert_eq!(window.room(), LIMIT - 7);
        assert!(window.acked(1, 12).unwrap().frees);
    }
}
