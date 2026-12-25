//! The turn's last step for notifications: they follow the pairings
//! ([`crate::push`]).
use super::Hall;
use crate::clock::Now;

/// The end of a turn at `now`. The subscription of each pairing that ended
/// in the turn, or that the turn found gone, is deleted; the other
/// subscribed browsers are told of each browser that was paired; and a
/// browser whose pairing is close to its end is warned of it, once.
pub(super) fn followed(hall: &mut Hall<'_>, now: Now) {
    let followed = hall.access.followed();
    hall.notifications.ended(&followed.ended);
    hall.notifications.paired(&followed.paired);
    hall.notifications.warns(hall.life, now.wall);
}

#[cfg(test)]
mod tests {
    // Each expectation is written from resolution #927 (items 12, 13 and
    // 22) and from WPUSH-07 and WPUSH-08 of the acceptance documents.
    use super::super::{Hall, tests::Place, turn};
    use crate::{
        access::tests::pairs,
        browsers::{self, Paired},
        clock::Now,
        key::tests::{BASE_POINT, DOUBLED},
        pairing::{Starter, tests::browser},
        push::tests::{Kept, NOW, SUBSCRIPTION, THERE, offered_by, read},
        records::tests::unread,
    };
    use climon2_core::config::web::Origin;
    use climon2_platform::loopback::Loopback;
    use serde_json::Value;
    use std::{path::Path, time::Duration};

    const DAY: Duration = Duration::from_secs(24 * 60 * 60);

    /// The subscriptions that the file of `web` holds.
    fn subscriptions(web: &Path) -> Vec<Value> {
        let file = std::fs::read(web.join(crate::push::tests::SUBSCRIPTIONS_FILE)).unwrap();
        let file: Value = serde_json::from_slice(&file).unwrap();
        file["subscriptions"].as_array().unwrap().clone()
    }

    /// WPUSH-07, WPUSH-08 (N12, N13, N22): the turn that finds a browser
    /// paired tells the other subscribed browsers, the turn in whose time a
    /// pairing is three days from its end warns its browser once, and the turn
    /// that finds a pairing ended deletes its subscription.
    #[test]
    fn wpush_07_a_turn_has_the_notifications_follow_the_pairings() {
        let listener = Loopback::V4.listen(0).unwrap().expect("IPv4 loopback");
        let (listeners, mut place) = ([listener], Place::new());
        // The subscriptions are kept where only their user can reach.
        let web = place.folder().join("kept");
        climon2_platform::private::private_directory(&web).unwrap();
        let [mut phone, mut laptop] =
            [(BASE_POINT, "Phone"), (DOUBLED, "Laptop")].map(|(key, name)| browser(key, name));
        // The life of a pairing here is 30 days: 28 of them are over.
        let used = NOW - 28 * DAY;
        for browser in [&mut phone, &mut laptop] {
            browser.address = THERE.to_owned();
            browsers::add(&web, browser, used).unwrap();
        }
        let kept = Kept::answering(Some(201));
        place.notifications = offered_by(&web, &kept);
        place.addresses = vec![Origin::parse(THERE).expect("an origin")];
        let mut hall = Hall::behind(place.doors(&listeners)).unwrap();
        let [endpoint, key, secret] = SUBSCRIPTION;
        let on = hall
            .notifications
            .turn_on(&phone, (endpoint, key, secret), false);
        assert_eq!(on, Some(Ok(())));
        kept.awaited(1);

        let now = Now {
            monotonic: Duration::ZERO,
            wall: NOW,
        };
        let turn_at = |hall: &mut Hall<'_>, now: Now| {
            let nothing = vec![false; hall.listeners.len() + hall.views.len()];
            turn(hall, &nothing, now, &mut unread(now)).unwrap();
        };
        pairs(&mut hall.access, &laptop, &Starter::Command(1));
        turn_at(&mut hall, now);
        let held = subscriptions(&web);
        assert_eq!(held.len(), 1);
        assert_eq!(
            held[0]["warned"],
            used.as_secs(),
            "marked before it is sent"
        );
        let posts = kept.awaited(3);
        let said = posts
            .iter()
            .map(|post| read(post)["notification"]["body"].clone());
        let posts: Vec<Value> = said.collect();
        assert_eq!(posts[1], "A browser was paired");
        assert_eq!(
            posts[2],
            "This browser's pairing ends in 3 days. Open climon2 to keep it"
        );
        // Each is said once: the next turns add nothing.
        let later = Now {
            monotonic: Duration::from_secs(1),
            wall: NOW + Duration::from_secs(1),
        };
        turn_at(&mut hall, later);

        let gone = Paired::at(phone.clone(), used.as_secs());
        hall.access.revoked(&[gone], &laptop);
        turn_at(&mut hall, later);
        assert_eq!(subscriptions(&web), [] as [Value; 0]);
        assert_eq!(kept.posts().len(), 3);
    }
}
