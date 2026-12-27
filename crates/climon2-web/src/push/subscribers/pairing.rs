//! What follows a pairing (resolution #927, items 12, 13 and 22 to 24;
//! THR-05, THR-18), as the web monitor's loop does it.
//!
//! - **A pairing that ended**, because it was revoked, forgotten or not
//!   used for its days, has its subscription deleted in the turn that
//!   finds it gone ([`Subscribers::ended`]). Until then, and when the
//!   deletion fails, nothing is sent to it all the same: every send asks
//!   who is paired at that moment (`outbox`).
//! - **Another browser's notifications** can be turned off by any web view
//!   ([`Subscribers::mute`]). Nothing here turns them on: only the browser
//!   itself does that, over its own signed-in connection.
//! - **A browser that was paired** is told to every other subscribed
//!   browser, at once ([`Subscribers::paired`]).
//! - **A pairing that is close to its end** has its browser warned, once
//!   for that end ([`Subscribers::warns`]). That it was warned is written
//!   before the warning is handed over, so one web monitor after another
//!   warns at most once. A warning that could not be delivered is not sent
//!   again. A browser whose address is not served, or whose push host is
//!   not sent to, is not warned while that is so.
//! - **The addresses that are served** are told to the thread that sends
//!   ([`Subscribers::serves`]), which sends nothing to a browser that was
//!   paired at another.
use super::{Offered, Refused, Subscribers, Told};
use crate::{
    browsers::{self, DaysLeft, Life, Paired},
    pairing::Whose,
    push::{subscriptions::Kept, text::Kind},
    request::Addresses,
};
use std::time::Duration;

/// A browser that is to be warned that its pairing ends.
struct Due {
    whose: Whose,
    /// Its last use, which its end follows from.
    used: u64,
    left: DaysLeft,
}

impl Offered {
    /// Judges the pairings at the date `now`, unless they were judged in
    /// this second or nobody is subscribed, and warns those that are due.
    fn judges(&mut self, life: Life, now: Duration) {
        let second = Some(now.as_secs());
        if self.judged == second || self.kept.held.is_empty() {
            return;
        }
        self.judged = second;
        let paired = browsers::read(self.store.directory()).unwrap_or_default();
        let due = self.due(&paired, life, now);
        if !due.is_empty() {
            self.warn(&due);
        }
    }

    /// Marks each of `due` as warned for its end, and then has it warned.
    /// One that cannot be marked is not warned.
    fn warn(&mut self, due: &[Due]) {
        match self.keep(|kept| warned(kept, due)) {
            Ok(warned) => {
                self.tells(None);
                for (whose, left) in warned {
                    self.says(Kind::Expiry(left), vec![whose]);
                }
            }
            Err(error) => tracing::warn!(?error, "the end of a pairing not warned of"),
        }
    }

    /// Turns off the notifications of the browser with the browser ID
    /// `id`, whose entries are `named`. The thread that sends is told
    /// when any were on.
    fn silences(&mut self, id: &str, named: &[Whose]) -> Result<(), Refused> {
        let forgets = |kept: &mut Kept| named.iter().filter(|named| kept.forgets(named)).count();
        if self.keep(forgets)? > 0 {
            self.tells(None);
            tracing::info!(
                browser = id,
                "notifications turned off from another browser"
            );
        }
        Ok(())
    }

    /// Tells the thread that sends that each of `to` is to be told `kind`.
    fn says(&self, kind: Kind, to: Vec<Whose>) {
        if !to.is_empty() {
            // The thread that sends ends only with the web monitor.
            let _ = self.outbox.send(Told::Alone { kind, to });
        }
    }

    /// The pairings of `paired` whose browser is to be warned at the date
    /// `now` that its pairing ends, where one lasts `life` without use.
    fn due(&self, paired: &[Paired], life: Life, now: Duration) -> Vec<Due> {
        let due = |paired: &Paired| {
            let whose = paired.browser.whose();
            let held = self.kept.held.iter().find(|held| held.whose() == whose)?;
            let (used, left) = (paired.last_used(), paired.ends_soon(life, now)?);
            let warns = held.warned != Some(used)
                && self.served.serves(&held.address)
                && self.hosts.allow(held.endpoint.host());
            warns.then_some(Due { whose, used, left })
        };
        paired.iter().filter_map(due).collect()
    }
}

/// Notes in `kept` that each browser of `due` was warned for its last use,
/// and gives those that have a subscription there, with what is left.
fn warned(kept: &mut Kept, due: &[Due]) -> Vec<(Whose, DaysLeft)> {
    let mut warned = Vec::new();
    for Due { whose, used, left } in due {
        for held in kept.held.iter_mut().filter(|held| held.whose() == *whose) {
            held.warned = Some(*used);
            warned.push((whose.clone(), *left));
        }
    }
    warned
}

impl Subscribers {
    /// The pairings of `gone` ended, by whatever means: the subscription of
    /// each is deleted, and nothing more is sent to it.
    pub(crate) fn ended(&mut self, gone: &[Whose]) {
        let Ok(offered) = &mut self.0 else {
            return;
        };
        if gone.is_empty() {
            return;
        }
        let forgets = |kept: &mut Kept| gone.iter().filter(|gone| kept.forgets(gone)).count();
        match offered.keep(forgets) {
            Ok(removed) => {
                offered.tells(None);
                tracing::info!(removed, "subscriptions of ended pairings removed");
            }
            Err(error) => {
                tracing::warn!(?error, "subscriptions of ended pairings not removed");
            }
        }
    }

    /// Turns off the notifications of the paired browser with the browser
    /// ID `id`, at every address it was paired at. False when no browser
    /// has that ID. One whose notifications were off stays as it is.
    pub(crate) fn mute(&mut self, id: &str) -> Result<bool, Refused> {
        let offered = self.open()?;
        let paired = browsers::read(offered.store.directory()).map_err(Refused::unavailable)?;
        let named = paired.iter().filter(|paired| paired.id() == id);
        let named: Vec<Whose> = named.map(|paired| paired.browser.whose()).collect();
        if named.is_empty() {
            return Ok(false);
        }
        offered.silences(id, &named).map(|()| true)
    }

    /// The browsers `new` were paired: every other subscribed browser is
    /// told that a browser was paired, at once.
    pub(crate) fn paired(&mut self, new: &[Whose]) {
        let Ok(offered) = &self.0 else {
            return;
        };
        for new in new {
            let held = offered.kept.held.iter().map(|held| held.whose());
            offered.says(Kind::Paired, held.filter(|held| held != new).collect());
        }
    }

    /// The web monitor is served at `addresses` now: the thread that sends
    /// is told when that changed.
    pub(crate) fn serves(&mut self, addresses: &Addresses) {
        let Ok(offered) = &mut self.0 else {
            return;
        };
        if offered.served == *addresses {
            return;
        }
        offered.served = addresses.clone();
        // The thread that sends ends only with the web monitor.
        let _ = offered.outbox.send(Told::Serves(addresses.clone()));
    }

    /// Warns each subscribed browser whose pairing is close to its end at
    /// the date `now`, where one lasts `life` without use, unless it was
    /// warned for that end. The pairings are judged once in each second of
    /// the date, and only while a browser is subscribed.
    pub(crate) fn warns(&mut self, life: Life, now: Duration) {
        if let Ok(offered) = &mut self.0 {
            offered.judges(life, now);
        }
    }
}

#[cfg(test)]
mod tests {
    // Each expectation is written from resolution #927 (items 12, 13 and
    // 22 to 24) and from WPUSH-07 and WPUSH-08 of the acceptance documents.
    use super::super::tests::{Home, OTHER, THERE, home, sent_to};
    use super::*;
    use crate::{
        log::tests::{Held, logged},
        push::subscriptions::tests::{HERE, entry, paired},
    };
    use climon2_core::config::web::Origin;
    use climon2_platform::home_lock;
    use serde_json::json;
    use std::fs;

    const DAY: u64 = 24 * 60 * 60;
    /// How long a pairing of these tests lasts without use.
    const LIFE: Life = Life::days(30);

    /// The date `seconds` after the browsers of these tests were last
    /// used.
    fn at(seconds: u64) -> Duration {
        Duration::from_secs(5 + seconds)
    }

    fn whose(address: &str) -> Whose {
        paired(address).browser.whose()
    }

    /// The addresses of these tests, both served.
    fn both() -> Addresses {
        let there = Origin::parse(THERE).expect("an origin");
        Addresses::new(7280, &[there])
    }

    /// What the thread that sends was told next that is about no session:
    /// the kind and the addresses of the browsers to tell.
    fn alone(home: &Home) -> Option<(Kind, Vec<Whose>)> {
        match home.told.try_recv() {
            Ok(Told::Alone { kind, to }) => Some((kind, to)),
            Ok(_) => panic!("the thread was told something else"),
            Err(_) => None,
        }
    }

    /// A home where the browser of these tests is subscribed at both
    /// addresses, which are both served.
    fn subscribed() -> Home {
        let mut home = home(&[entry(HERE), sent_to(THERE, OTHER, false)]);
        home.subscribers.serves(&both());
        assert!(matches!(home.told.try_recv(), Ok(Told::Serves(_))));
        home
    }

    /// WPUSH-07 (N22): the subscription of a pairing that ended is deleted
    /// from the file, and the thread that sends is told who is left. No
    /// other subscription goes.
    #[test]
    fn wpush_07_the_subscription_of_a_pairing_that_ended_is_deleted() {
        let mut home = subscribed();
        home.subscribers.ended(&[]);
        assert!(home.untold(), "nothing ended");
        let held = Held::with_room(usize::MAX);
        logged(&held, |_| home.subscribers.ended(&[whose(HERE)]));
        assert_eq!(home.file(), Some(json!([sent_to(THERE, OTHER, false)])));
        assert_eq!(home.told(), (vec![(OTHER.to_owned(), false)], None));
        let log = held.text();
        assert!(
            log.contains(" INFO ")
                && log.contains("subscriptions of ended pairings removed removed=1"),
            "{log}"
        );
        // One that had none: the file stays, and is counted as none.
        let held = Held::with_room(usize::MAX);
        logged(&held, |_| {
            home.subscribers
                .ended(&[whose(HERE), whose("http://localhost:1")]);
        });
        assert!(held.text().contains("removed=0"), "{}", held.text());
        assert_eq!(home.file(), Some(json!([sent_to(THERE, OTHER, false)])));
        home.told();
        home.subscribers.ended(&[whose(THERE)]);
        assert_eq!(home.file(), Some(json!([])));
        assert_eq!(home.told(), (Vec::new(), None));

        let mut none = Subscribers::none("off");
        none.ended(&[whose(HERE)]);
    }

    /// WPUSH-07: a subscription that cannot be deleted, because another
    /// program holds the lock, is recorded and stays in the file. The
    /// thread that sends is told nothing: it asks who is paired at every
    /// send.
    #[test]
    fn wpush_07_a_subscription_that_cannot_be_deleted_is_recorded() {
        let mut home = subscribed();
        let alone = home_lock::wait(&browsers::lock(&home.web)).unwrap();
        let held = Held::with_room(usize::MAX);
        logged(&held, |_| home.subscribers.ended(&[whose(HERE)]));
        let log = held.text();
        assert!(
            log.contains(" WARN ") && log.contains("subscriptions of ended pairings not removed"),
            "{log}"
        );
        assert!(home.untold());
        drop(alone);
        assert_eq!(home.file().unwrap().as_array().unwrap().len(), 2);
    }

    /// WCMD-04 (N23): a browser's notifications are turned off by its
    /// browser ID, at every address it was paired at. One that had none
    /// stays as it is, and a browser ID that nobody has is said to be so.
    #[test]
    fn wcmd_04_a_browser_is_muted_by_its_id_at_every_address() {
        let mut home = subscribed();
        let id = paired(HERE).id();
        let held = Held::with_room(usize::MAX);
        logged(&held, |_| assert_eq!(home.subscribers.mute(&id), Ok(true)));
        let log = held.text();
        let record = format!("notifications turned off from another browser browser=\"{id}\"");
        assert!(log.contains(" INFO ") && log.contains(&record), "{log}");
        assert_eq!(home.file(), Some(json!([])));
        assert_eq!(home.told(), (Vec::new(), None));
        // Again: nothing is on, which is no refusal, and nothing is told.
        let held = Held::with_room(usize::MAX);
        logged(&held, |_| assert_eq!(home.subscribers.mute(&id), Ok(true)));
        assert_eq!(held.text(), "");
        assert!(home.untold());
        assert_eq!(home.subscribers.mute("00000000"), Ok(false));
        assert_eq!(home.subscribers.mute(""), Ok(false));
        assert!(home.untold());
        // One that is subscribed at one address alone.
        let mut once = super::super::tests::home(&[entry(HERE)]);
        assert_eq!(once.subscribers.mute(&id), Ok(true));
        assert_eq!(once.file(), Some(json!([])));
        assert_eq!(once.told(), (Vec::new(), None));
    }

    /// A browser that cannot be muted is muted nowhere, and the web view
    /// is told why: the lock is held, who is paired cannot be read, or
    /// notifications are not offered.
    #[test]
    fn wcmd_04_a_browser_that_cannot_be_muted_stays_as_it_is() {
        let mut home = subscribed();
        let id = paired(HERE).id();
        let refused = |answer: Result<bool, Refused>| {
            let Err(Refused::Unavailable(why)) = answer else {
                panic!("{answer:?}");
            };
            assert!(!why.is_empty());
        };
        let alone = home_lock::wait(&browsers::lock(&home.web)).unwrap();
        refused(home.subscribers.mute(&id));
        drop(alone);
        let pairings = fs::read(home.web.join("browsers.json")).unwrap();
        crate::key_files::owner_only_file_anew(home.web.join("browsers.json"), "{");
        refused(home.subscribers.mute(&id));
        crate::key_files::owner_only_file_anew(home.web.join("browsers.json"), pairings);
        assert!(home.untold());
        assert_eq!(home.file().unwrap().as_array().unwrap().len(), 2);
        refused(Subscribers::none("off").mute(&id));
    }

    /// WPUSH-08 (N12): a browser that was paired is told to every other
    /// subscribed browser, and never to itself. With nobody else
    /// subscribed nothing is told.
    #[test]
    fn wpush_08_a_pairing_is_told_to_every_other_subscribed_browser() {
        let mut home = subscribed();
        home.subscribers.paired(&[]);
        assert!(home.untold());
        home.subscribers.paired(&[whose(HERE)]);
        assert_eq!(alone(&home), Some((Kind::Paired, vec![whose(THERE)])));
        assert!(home.untold());
        // Two at once are each told to the others.
        home.subscribers
            .paired(&[whose("http://localhost:1"), whose(THERE)]);
        let everybody = vec![whose(HERE), whose(THERE)];
        assert_eq!(alone(&home), Some((Kind::Paired, everybody)));
        assert_eq!(alone(&home), Some((Kind::Paired, vec![whose(HERE)])));
        assert!(home.untold());

        home.subscribers.ended(&[whose(THERE)]);
        home.told();
        home.subscribers.paired(&[whose(HERE)]);
        assert!(home.untold(), "nobody else is subscribed");
        Subscribers::none("off").paired(&[whose(HERE)]);
    }

    /// WPUSH-07 (N24): the thread that sends is told where the web monitor
    /// is served, once for each change.
    #[test]
    fn wpush_07_the_served_addresses_are_told_when_they_change() {
        let mut home = home(&[entry(HERE)]);
        let local = Addresses::new(7280, &[]);
        home.subscribers.serves(&local);
        let Ok(Told::Serves(told)) = home.told.try_recv() else {
            panic!("the thread was not told where it is served");
        };
        assert!(told == local);
        home.subscribers.serves(&local);
        assert!(home.untold(), "nothing changed");
        home.subscribers.serves(&both());
        let Ok(Told::Serves(told)) = home.told.try_recv() else {
            panic!("the thread was not told where it is served");
        };
        assert!(told == both());
        assert!(home.untold());
        Subscribers::none("off").serves(&local);
    }

    /// WPUSH-08 (N13): each subscribed browser is warned three days before
    /// its pairing ends, once. That it was warned is in the file before
    /// the warning is handed over, and nobody is warned twice for one end.
    #[test]
    fn wpush_08_a_browser_is_warned_once_three_days_before_its_pairing_ends() {
        let mut home = subscribed();
        home.subscribers.warns(LIFE, at(0));
        home.subscribers.warns(LIFE, at(27 * DAY - 1));
        assert!(home.untold(), "not yet");
        assert_eq!(home.file().unwrap()[0].get("warned"), None);

        home.subscribers.warns(LIFE, at(27 * DAY));
        let file = home.file().unwrap();
        assert_eq!(
            (&file[0]["warned"], &file[1]["warned"]),
            (&json!(5), &json!(5))
        );
        let subscribed = vec![
            (ENDPOINT_OF_HERE.to_owned(), false),
            (OTHER.to_owned(), false),
        ];
        let Ok(Told::Subscribed { all, test: None }) = home.told.try_recv() else {
            panic!("the thread was not told who is subscribed");
        };
        let all: Vec<_> = all
            .iter()
            .map(|one| (one.endpoint.text(), one.hide_names))
            .collect();
        assert_eq!(all, subscribed);
        for address in [HERE, THERE] {
            let three = Kind::Expiry(DaysLeft::ThreeDays);
            assert_eq!(alone(&home), Some((three, vec![whose(address)])));
        }
        assert!(home.untold());

        for later in [27 * DAY + 1, 28 * DAY, 30 * DAY - 1, 30 * DAY, 40 * DAY] {
            home.subscribers.warns(LIFE, at(later));
            assert!(home.untold(), "{later}");
        }
        Subscribers::none("off").warns(LIFE, at(27 * DAY));
    }

    const ENDPOINT_OF_HERE: &str = crate::push::subscriptions::tests::ENDPOINT;

    /// N13: a browser that was warned by an earlier web monitor is not
    /// warned again for the same end, and is warned for a later one: the
    /// pairing was used since.
    #[test]
    fn wpush_08_a_warning_is_for_one_end_of_a_pairing() {
        let mut warned = entry(HERE);
        warned["warned"] = json!(5);
        let mut earlier = sent_to(THERE, OTHER, false);
        earlier["warned"] = json!(4);
        let mut home = home(&[warned.clone(), earlier]);
        home.subscribers.serves(&both());
        home.told.try_recv().unwrap();
        home.subscribers.warns(LIFE, at(28 * DAY));
        let mut later = sent_to(THERE, OTHER, false);
        later["warned"] = json!(5);
        assert_eq!(home.file(), Some(json!([warned, later])));
        assert!(matches!(home.told.try_recv(), Ok(Told::Subscribed { .. })));
        let two = Kind::Expiry(DaysLeft::TwoDays);
        assert_eq!(alone(&home), Some((two, vec![whose(THERE)])));
        assert!(home.untold());
    }

    /// WPUSH-08 (#2285): a web monitor that starts late warns each browser
    /// once, with what is left of its own pairing, and none whose pairing
    /// has ended.
    #[test]
    fn wpush_08_a_late_warning_says_what_is_left_of_each_pairing() {
        let mut home = subscribed();
        // It was used a day later than the other.
        browsers::add(&home.web, &paired(THERE).browser, at(DAY)).unwrap();
        home.subscribers.warns(LIFE, at(30 * DAY - 1));
        assert!(matches!(home.told.try_recv(), Ok(Told::Subscribed { .. })));
        let hours = Kind::Expiry(DaysLeft::Hours);
        assert_eq!(alone(&home), Some((hours, vec![whose(HERE)])));
        let one = Kind::Expiry(DaysLeft::OneDay);
        assert_eq!(alone(&home), Some((one, vec![whose(THERE)])));
        home.subscribers.warns(LIFE, at(30 * DAY));
        assert!(home.untold(), "each was warned");

        let mut home = subscribed();
        home.subscribers.warns(LIFE, at(30 * DAY));
        assert!(home.untold(), "both have ended");
    }

    /// N24, K14: a browser whose address is not served, or whose push host
    /// is not sent to, is not warned and not marked as warned while that
    /// is so. The pairings are judged once in a second.
    #[test]
    fn wpush_08_a_browser_that_would_be_sent_nothing_is_not_warned() {
        let gone = "https://gone.example.org/push/two";
        let mut home = home(&[entry(HERE), sent_to(THERE, gone, false)]);
        let due = at(27 * DAY);
        home.subscribers.warns(LIFE, due);
        assert!(home.untold(), "neither address is served");
        home.subscribers.warns(LIFE, due + Duration::from_secs(1));
        assert!(home.untold(), "nor a second later");
        assert_eq!(
            home.file(),
            Some(json!([entry(HERE), sent_to(THERE, gone, false)]))
        );

        home.subscribers.serves(&both());
        home.told.try_recv().unwrap();
        home.subscribers
            .warns(LIFE, due + Duration::from_millis(1_999));
        assert!(home.untold(), "judged in this second already");
        home.subscribers.warns(LIFE, due + Duration::from_secs(2));
        let mut warned = entry(HERE);
        warned["warned"] = json!(5);
        assert_eq!(
            home.file(),
            Some(json!([warned, sent_to(THERE, gone, false)]))
        );
        assert!(matches!(home.told.try_recv(), Ok(Told::Subscribed { .. })));
        let three = Kind::Expiry(DaysLeft::ThreeDays);
        assert_eq!(alone(&home), Some((three, vec![whose(HERE)])));
        assert!(home.untold());
    }

    /// A warning that cannot be marked in the file is not sent: the next
    /// second tries again. With nobody paired, nobody is warned.
    #[test]
    fn wpush_08_a_warning_that_cannot_be_marked_is_not_sent() {
        let mut home = subscribed();
        let alone_ = home_lock::wait(&browsers::lock(&home.web)).unwrap();
        let held = Held::with_room(usize::MAX);
        logged(&held, |_| home.subscribers.warns(LIFE, at(27 * DAY)));
        let log = held.text();
        assert!(
            log.contains(" WARN ") && log.contains("the end of a pairing not warned of"),
            "{log}"
        );
        assert!(home.untold());
        drop(alone_);
        home.subscribers.warns(LIFE, at(27 * DAY + 1));
        assert!(matches!(home.told.try_recv(), Ok(Told::Subscribed { .. })));
        assert!(alone(&home).is_some());

        let mut home = subscribed();
        crate::key_files::owner_only_file_anew(home.web.join("browsers.json"), "{");
        home.subscribers.warns(LIFE, at(27 * DAY));
        assert!(home.untold(), "who is paired is not known");
    }
}
