//! What the thread that sends does of what follows a pairing (resolution
//! #927, items 12, 13 and 24).
//!
//! - A notification that is about no session and goes to browsers that
//!   are named, that a browser was paired or that a browser's own pairing
//!   ends, is taken at once: it is held back by no count
//!   ([`super::super::lane`]). The browser that it is not about is never
//!   among those named.
//! - A browser that was paired at an address the web monitor is not served
//!   at now is told nothing, and nothing is taken for it: what would be
//!   told is dropped, and not sent when the address is served again.
//!   Where the web monitor is served is known from its start, so what
//!   happens before its loop's first turn is told as anything else is.
use super::{Message, NOT_SERVED, Outbox, Told, withheld};
use crate::{
    pairing::Whose,
    push::{subscriptions::Subscription, text::Kind},
};
use std::time::Duration;

impl Outbox {
    /// Whether `to` was paired at an address that is not served now.
    pub(super) fn is_unserved(&self, to: &Subscription) -> bool {
        !self.pairings.served.serves(&to.address)
    }

    /// What `told` says of the pairings: who is told of one, or where the
    /// web monitor is served from now on.
    pub(super) fn follows(&mut self, told: Told, now: Duration) {
        match told {
            Told::Alone { kind, to } => self.alone(kind, &to, now),
            Told::Serves(addresses) => self.pairings.served = addresses,
            // Only the clock went on.
            _ => {}
        }
    }

    /// Each subscribed browser of `to` is to be told `kind`, which is about
    /// no session, found at `now`.
    pub(super) fn alone(&mut self, kind: Kind, to: &[Whose], now: Duration) {
        let message = Message::alone(kind);
        let subscribed = to.iter().filter_map(|whose| self.subscribed(whose));
        for to in subscribed.collect::<Vec<_>>() {
            if self.is_unserved(&to) {
                withheld(&to, &message, NOT_SERVED);
                continue;
            }
            // It is held back by nothing.
            let _ = self.sends.queue.takes(&to.whose(), message.clone(), now);
        }
    }
}

#[cfg(test)]
mod tests {
    // Each expectation is written from resolution #927 (items 12, 13, 22
    // and 24) and from WPUSH-05, WPUSH-07 and WPUSH-08 of the acceptance
    // documents.
    use super::super::tests::{news, outbox};
    use super::super::{Pairings, Told};
    use super::*;
    use crate::{
        browsers::{DaysLeft, Life},
        log::tests::{Held, logged_at},
        push::{
            subscriptions::tests::{HERE, entry, paired},
            tests::{Kept, THERE, home, pairs, read, served},
        },
        request::Addresses,
    };
    use climon2_platform::randomness;
    use serde_json::{Value, json};

    const OTHER: &str = "https://push.example.net/push/two";

    /// The subscription of the browser of these tests at [`THERE`].
    fn there() -> Value {
        let mut entry = entry(THERE);
        entry["endpoint"] = json!(OTHER);
        entry
    }

    fn whose(address: &str) -> Whose {
        paired(address).browser.whose()
    }

    fn alone(kind: Kind, to: &[&str]) -> Told {
        let to = to.iter().map(|address| whose(address)).collect();
        Told::Alone { kind, to }
    }

    /// The words of each notification that `kept` was given, with where it
    /// was sent.
    fn said(kept: &Kept) -> Vec<(String, String)> {
        let said = |post: &crate::push::post::Post| {
            let title = read(post)["notification"]["body"]
                .as_str()
                .unwrap()
                .to_owned();
            (post.endpoint.text(), title)
        };
        kept.posts().iter().map(said).collect()
    }

    /// WPUSH-08 (N12, N13): the browsers that are named, and no other, are
    /// sent the fixed words that a browser was paired or that their pairing
    /// ends. One that has no subscription is sent nothing.
    #[test]
    fn wpush_08_the_named_browsers_alone_are_told_of_a_pairing_and_of_an_end() {
        let (_folder, web) = home(&[entry(HERE), there()]);
        pairs(&web, THERE);
        let kept = Kept::answering(Some(201));
        let mut outbox = outbox(&web, &kept, randomness::fill);
        outbox.hears(alone(Kind::Paired, &[THERE, "http://localhost:1"]));
        let paired = (OTHER.to_owned(), "A browser was paired".to_owned());
        assert_eq!(said(&kept), std::slice::from_ref(&paired));
        outbox.hears(alone(Kind::Expiry(DaysLeft::TwoDays), &[HERE]));
        let ends = "This browser's pairing ends in 2 days. Open climon2 to keep it";
        let ends = (
            "https://push.example.net/push/one".to_owned(),
            ends.to_owned(),
        );
        assert_eq!(said(&kept), [paired, ends]);
        outbox.hears(alone(Kind::Paired, &[]));
        assert_eq!(kept.posts().len(), 2);
    }

    /// WPUSH-05 (M33, M34): a pairing and the end of one are told however
    /// much was sent to that browser before: no count holds them back.
    #[test]
    fn wpush_05_a_pairing_is_told_whatever_was_sent_before() {
        let (_folder, web) = home(&[entry(HERE)]);
        let kept = Kept::answering(Some(201));
        let mut outbox = outbox(&web, &kept, randomness::fill);
        for session in ["a", "b", "c", "d", "e", "f", "g", "h"] {
            outbox.hears(news(session));
        }
        let before = kept.posts().len();
        outbox.hears(news("i"));
        assert_eq!(kept.posts().len(), before, "the burst is held back");
        outbox.hears(alone(Kind::Paired, &[HERE]));
        outbox.hears(alone(Kind::Expiry(DaysLeft::TwoDays), &[HERE]));
        let said = said(&kept);
        assert_eq!(said.len(), before + 2);
        assert_eq!(said[before].1, "A browser was paired");
        assert!(
            said[before + 1]
                .1
                .starts_with("This browser's pairing ends")
        );
    }

    /// WPUSH-07 (N24): a browser that was paired at an address that is not
    /// served is sent nothing, of a session or of a pairing, and nothing
    /// is kept for it: when its address is served again it is sent only
    /// what happens from then on.
    #[test]
    fn wpush_07_a_browser_whose_address_is_not_served_is_sent_nothing_now_or_later() {
        let (_folder, web) = home(&[entry(HERE), there()]);
        pairs(&web, THERE);
        let kept = Kept::answering(Some(201));
        let mut outbox = outbox(&web, &kept, randomness::fill);
        outbox.pairings.served = Addresses::new(1, &[]);
        let held = Held::with_room(usize::MAX);
        logged_at("trace", &held, |_| {
            outbox.hears(news("a"));
            outbox.hears(alone(Kind::Paired, &[HERE, THERE]));
        });
        assert_eq!(kept.posts().len(), 0, "neither address is served");
        let log = held.text();
        assert_eq!(log.matches(" TRACE ").count(), 4, "{log}");
        assert_eq!(
            log.matches("reason=\"address not served\"").count(),
            4,
            "{log}"
        );
        assert_eq!(log.matches("kind=\"pairing\"").count(), 2, "{log}");

        outbox.hears(Told::Serves(Addresses::new(7280, &[])));
        assert_eq!(kept.posts().len(), 0, "nothing was kept for later");
        outbox.hears(news("b"));
        outbox.hears(alone(Kind::Expiry(DaysLeft::TwoDays), &[HERE, THERE]));
        let sent: Vec<String> = said(&kept).into_iter().map(|(to, _)| to).collect();
        assert_eq!(sent, ["https://push.example.net/push/one"; 2]);

        outbox.hears(Told::Serves(served()));
        assert_eq!(kept.posts().len(), 2, "nothing was kept for later");
        outbox.hears(alone(Kind::Paired, &[THERE]));
        assert_eq!(
            said(&kept)[2],
            (OTHER.to_owned(), "A browser was paired".to_owned())
        );
    }

    /// WPUSH-07 (N22): a browser whose pairing was not used for its days is
    /// sent nothing, although the file of paired browsers still lists it.
    #[test]
    fn wpush_07_a_browser_whose_pairing_expired_is_sent_nothing() {
        let (_folder, web) = home(&[entry(HERE)]);
        let kept = Kept::answering(Some(201));
        let mut outbox = outbox(&web, &kept, randomness::fill);
        // The pairing of these tests was last used long before their date.
        outbox.pairings = Pairings {
            life: Life::days(30),
            served: served(),
        };
        let held = Held::with_room(usize::MAX);
        logged_at("trace", &held, |_| {
            outbox.hears(news("a"));
            outbox.hears(alone(Kind::Expiry(DaysLeft::TwoDays), &[HERE]));
        });
        assert_eq!(kept.posts().len(), 0);
        let log = held.text();
        assert_eq!(log.matches("reason=\"not paired\"").count(), 2, "{log}");
    }
}
