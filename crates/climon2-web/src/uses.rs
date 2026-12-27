//! When each paired browser was last used (resolution #1132, item 16):
//! the last moment that any web view of it was connected.
//!
//! - It is saved in the file of paired browsers ([`crate::browsers`])
//!   when the browser's first web view connects, once every [`EVERY`]
//!   while it has one, and when its last one leaves. So it survives a
//!   restart with the pairing.
//! - What is saved when the last web view leaves is the time of the last
//!   turn that still found one connected, not the time at which it was
//!   found gone: a web monitor that stood still for a while does not
//!   count that while as use.
//! - Only a time that has passed is ever saved. A web monitor that ends
//!   without warning has therefore saved a last use that is too early, by
//!   [`EVERY`] at most, and never one that is too late: such a pairing
//!   can only end sooner for it.
//! - A last use that cannot be saved is recorded and tried again at the
//!   next time one is due. The pairing stays as the file has it.
use crate::{
    browsers::{self, Life, Paired},
    clock::Now,
    records,
};
use std::{
    path::{Path, PathBuf},
    time::Duration,
};

/// How often the last use of a browser that stays connected is saved.
pub(crate) const EVERY: Duration = Duration::from_secs(60 * 60);

/// A paired browser that has a web view connected.
#[derive(Debug)]
struct Use {
    paired: Paired,
    /// When its last use was last saved, on the clock that measures.
    saved: Duration,
    /// The date of the last turn that found a web view of it connected.
    seen: Duration,
}

/// The paired browsers that have a web view connected, and when the last
/// use of each was saved.
#[derive(Debug)]
pub(crate) struct Uses {
    /// The home's `web` folder, which holds the file of paired browsers.
    folder: PathBuf,
    connected: Vec<Use>,
    /// How long a pairing lasts without use.
    life: Life,
    /// The second of the date at which the pairings were last judged.
    judged: Option<u64>,
    /// Whether the pairings that ended could not be removed then.
    failing: bool,
}

impl Uses {
    /// Of the web monitor whose files are in the `web` folder `folder`,
    /// with no browser connected yet. A pairing ends when it was not
    /// used for `life`.
    pub(crate) fn of(folder: &Path, life: Life) -> Self {
        Self {
            folder: folder.to_owned(),
            connected: Vec::new(),
            life,
            judged: None,
            failing: false,
        }
    }

    /// Whether `paired` had a web view connected at the last turn.
    pub(crate) fn has(&self, paired: &Paired) -> bool {
        self.connected.iter().any(|one| one.paired.is(paired))
    }

    /// One turn, at `now`: `there` is the paired browser of each web view
    /// that is connected. Saves the last use of each browser that has its
    /// first web view, that left with its last one, and that stayed for
    /// [`EVERY`] since its last use was saved.
    pub(crate) fn turn<'a>(&mut self, there: impl Iterator<Item = &'a Paired>, now: Now) {
        let there: Vec<_> = there.collect();
        let mut due = self.left(&there);
        due.extend(self.stayed(now));
        due.extend(self.arrived(&there, now));
        self.save(&due);
    }

    /// Ends, at `now`, every pairing that was not used for its life and
    /// has no web view connected as of the last [`Self::turn`]: each goes
    /// from the file of paired browsers, and is given once. A browser
    /// that is connected is in use whatever the file says, so its pairing
    /// never ends, and none has a longest life. The pairings are judged
    /// once in each second of the date, from which the bound counts.
    pub(crate) fn expired(&mut self, now: Now) -> Vec<Paired> {
        let second = Some(now.wall.as_secs());
        if self.judged == second {
            return Vec::new();
        }
        self.judged = second;
        let ends = |paired: &Paired| paired.ended(self.life, now.wall) && !self.has(paired);
        let ended = browsers::end(&self.folder, &mut crate::lock::briefly(), ends);
        let failed = ended.as_ref().err();
        if let (Some(error), false) = (failed, self.failing) {
            records::ended_not_removed(error);
        }
        self.failing = failed.is_some();
        ended.unwrap_or_default()
    }

    /// Lets go of each browser that has none of `there` as its web view
    /// any more, and gives its last use: the date of the last turn that
    /// found one.
    fn left(&mut self, there: &[&Paired]) -> Vec<(Paired, Duration)> {
        let stays = |one: &Use| there.iter().any(|paired| paired.is(&one.paired));
        let connected = std::mem::take(&mut self.connected);
        let (stayed, left): (Vec<_>, Vec<_>) = connected.into_iter().partition(stays);
        self.connected = stayed;
        left.into_iter().map(|one| (one.paired, one.seen)).collect()
    }

    /// Each browser that is still connected was seen at `now`: gives the
    /// last use of those whose hour is over, which begins anew.
    fn stayed(&mut self, now: Now) -> Vec<(Paired, Duration)> {
        let mut due = Vec::new();
        for one in &mut self.connected {
            one.seen = now.wall;
            if now.monotonic.saturating_sub(one.saved) >= EVERY {
                one.saved = now.monotonic;
                due.push((one.paired.clone(), now.wall));
            }
        }
        due
    }

    /// Takes each browser of `there` that was not connected, at `now`,
    /// and gives its last use.
    fn arrived(&mut self, there: &[&Paired], now: Now) -> Vec<(Paired, Duration)> {
        let mut due = Vec::new();
        for paired in there {
            if !self.has(paired) {
                self.connected.push(Use {
                    paired: (*paired).clone(),
                    saved: now.monotonic,
                    seen: now.wall,
                });
                due.push(((*paired).clone(), now.wall));
            }
        }
        due
    }

    /// Saves the last uses `due`, when there are any.
    fn save(&self, due: &[(Paired, Duration)]) {
        if due.is_empty() {
            return;
        }
        let due: Vec<_> = due.iter().map(|(paired, at)| (paired, *at)).collect();
        if let Err(error) = browsers::used(&self.folder, &due) {
            records::last_use_not_saved(&error);
        }
    }
}

#[cfg(test)]
mod tests {
    // WREV-04 of the web monitor acceptance documents, at Contract: when a
    // paired browser's last use is saved and what is saved. Each
    // expectation is written from that row and from resolution #1132,
    // item 16.
    use super::*;
    use crate::{
        key::tests::{BASE_POINT, DOUBLED},
        log::tests::{Held, logged},
        pairing::tests::browser,
    };
    use std::fs;

    const DAY: Duration = Duration::from_secs(86_400);

    /// When these tests' browsers were paired, and their web monitor
    /// started.
    const THEN: Duration = Duration::from_secs(1_797_498_720);
    const SECOND: Duration = Duration::from_secs(1);
    const MILLI: Duration = Duration::from_millis(1);

    /// `after` the start, on both clocks.
    fn at(after: Duration) -> Now {
        Now {
            monotonic: after,
            wall: THEN + after,
        }
    }

    /// A folder whose file holds the pairings of "Phone" and "Laptop",
    /// and those pairings.
    fn folder() -> (tempfile::TempDir, [Paired; 2]) {
        let folder = crate::key_files::private_tempdir();
        let paired =
            [(BASE_POINT, "Phone"), (DOUBLED, "Laptop")].map(|(key, name)| browser(key, name));
        for browser in &paired {
            browsers::add(folder.path(), browser, THEN).unwrap();
        }
        (
            folder,
            paired.map(|browser| Paired::at(browser, THEN.as_secs())),
        )
    }

    /// How long after the start the file of `folder` says that each of its
    /// pairings was last used.
    fn last(folder: &tempfile::TempDir) -> Vec<Duration> {
        let paired = browsers::read(folder.path()).unwrap();
        let since = |paired: &Paired| paired.last_used() - THEN.as_secs();
        paired.iter().map(since).map(Duration::from_secs).collect()
    }

    /// WREV-04 (D16): a last use is saved when the browser's first web
    /// view connects, then once an hour while it has one, and not a
    /// millisecond before; the hour counts from the last time it was
    /// saved, and hours that a leap passed are one. No other browser's
    /// last use changes, and nothing is saved while nobody is connected.
    #[test]
    fn wrev_04_a_last_use_is_saved_on_connecting_and_once_an_hour() {
        let (folder, [phone, _]) = folder();
        let mut uses = Uses::of(folder.path(), Life::days(30));
        let none = Duration::ZERO;
        uses.turn([].into_iter(), at(SECOND * 30));
        assert_eq!(last(&folder), [none, none]);
        assert!(!uses.has(&phone));
        let minute = SECOND * 60;
        uses.turn([&phone, &phone].into_iter(), at(minute));
        assert_eq!(last(&folder), [minute, none]);
        assert!(uses.has(&phone));
        // A second web view of it is no new connection of the browser.
        uses.turn([&phone, &phone, &phone].into_iter(), at(minute * 2));
        uses.turn([&phone].into_iter(), at(minute + EVERY - MILLI));
        assert_eq!(last(&folder), [minute, none]);
        uses.turn([&phone].into_iter(), at(minute + EVERY));
        assert_eq!(last(&folder), [minute + EVERY, none]);
        uses.turn([&phone].into_iter(), at(minute + EVERY * 2 - MILLI));
        assert_eq!(last(&folder), [minute + EVERY, none]);
        // A leap over several hours is one save, and the next hour counts
        // from it.
        let leapt = EVERY * 9 + minute * 7;
        uses.turn([&phone].into_iter(), at(leapt));
        assert_eq!(last(&folder), [leapt, none]);
        uses.turn([&phone].into_iter(), at(leapt + EVERY - MILLI));
        assert_eq!(last(&folder), [leapt, none]);
        uses.turn([&phone].into_iter(), at(leapt + EVERY));
        assert_eq!(last(&folder), [leapt + EVERY, none]);
    }

    /// WREV-04 (D16): when a browser's last web view has left, its last
    /// use is saved: the last moment one was found connected, and not
    /// the moment it was found gone. A web view that leaves while another
    /// of that browser stays saves nothing. A browser that connects
    /// again is saved again.
    #[test]
    fn wrev_04_a_last_use_is_saved_when_the_last_web_view_has_left() {
        let (folder, [phone, laptop]) = folder();
        let mut uses = Uses::of(folder.path(), Life::days(30));
        let minute = SECOND * 60;
        uses.turn([&phone, &laptop, &phone].into_iter(), at(minute));
        assert_eq!(last(&folder), [minute, minute]);
        // One of the phone's two leaves, and the laptop's only one.
        uses.turn([&phone].into_iter(), at(minute * 10));
        assert_eq!(last(&folder), [minute, minute]);
        assert!(!uses.has(&laptop));
        uses.turn([&phone].into_iter(), at(minute * 30));
        assert_eq!(last(&folder), [minute, minute]);
        // The phone's last one is found gone 7 seconds later.
        uses.turn([].into_iter(), at(minute * 30 + SECOND * 7));
        assert_eq!(last(&folder), [minute * 30, minute]);
        assert!(!uses.has(&phone));
        uses.turn([].into_iter(), at(minute * 40));
        assert_eq!(last(&folder), [minute * 30, minute]);
        // Each connects again: that is a use, whenever the last was saved.
        uses.turn([&laptop].into_iter(), at(minute * 41));
        assert_eq!(last(&folder), [minute * 30, minute * 41]);
        uses.turn([&phone, &laptop].into_iter(), at(minute * 42));
        assert_eq!(last(&folder), [minute * 42, minute * 41]);
    }

    /// The hour is measured on the clock that measures, and what is saved
    /// is the date: a date that leaps saves nothing by itself, and the
    /// date that is saved is the one of the turn.
    #[test]
    fn the_hour_is_measured_and_the_date_is_saved() {
        let (folder, [phone, _]) = folder();
        let mut uses = Uses::of(folder.path(), Life::days(30));
        let day = EVERY * 24;
        let turn = |uses: &mut Uses, monotonic, after| {
            let wall = THEN + after;
            uses.turn([&phone].into_iter(), Now { monotonic, wall });
        };
        turn(&mut uses, SECOND, SECOND);
        turn(&mut uses, EVERY, day * 3);
        assert_eq!(
            last(&folder)[0],
            SECOND,
            "the date leapt, and no hour passed"
        );
        turn(&mut uses, EVERY + SECOND, day * 3 + SECOND);
        assert_eq!(last(&folder)[0], day * 3 + SECOND);
        // The last web view leaves: the date of the turn before is saved.
        turn(&mut uses, EVERY + SECOND * 2, day * 4);
        uses.turn([].into_iter(), at(day * 9));
        assert_eq!(last(&folder)[0], day * 4);
    }

    /// A last use that cannot be saved is one record each time, which
    /// says why. It is tried again when the next one is due, and the
    /// browser counts as connected meanwhile.
    #[test]
    fn a_last_use_that_cannot_be_saved_is_recorded_and_tried_again() {
        let (folder, [phone, _]) = folder();
        let mut uses = Uses::of(folder.path(), Life::days(30));
        let lock = folder.path().join("browsers.lock");
        fs::remove_file(&lock).unwrap();
        fs::create_dir(&lock).unwrap();
        let held = Held::with_room(usize::MAX);
        logged(&held, |_log| {
            uses.turn([&phone].into_iter(), at(SECOND));
            uses.turn([&phone].into_iter(), at(SECOND * 2));
        });
        let log = held.text();
        assert_eq!(log.lines().count(), 1, "{log}");
        assert!(log.contains(" WARN "), "{log}");
        assert!(
            log.contains("last use of paired browsers not saved error="),
            "{log}"
        );
        assert!(uses.has(&phone));
        assert_eq!(last(&folder)[0], Duration::ZERO);
        fs::remove_dir(&lock).unwrap();
        uses.turn([&phone].into_iter(), at(SECOND + EVERY - MILLI));
        assert_eq!(last(&folder)[0], Duration::ZERO);
        uses.turn([&phone].into_iter(), at(SECOND + EVERY));
        assert_eq!(last(&folder)[0], SECOND + EVERY);
    }

    /// The names of `paired`.
    fn names(paired: &[Paired]) -> Vec<&str> {
        let names = paired.iter().map(|paired| paired.browser.name.text());
        names.collect()
    }

    /// The names of the pairings that the file of `folder` holds.
    fn kept(folder: &tempfile::TempDir) -> Vec<String> {
        let paired = browsers::read(folder.path()).unwrap();
        names(&paired).into_iter().map(str::to_owned).collect()
    }

    /// WREV-03 (P13, D16): a pairing that was not used for its days ends
    /// at the bound, and not a second before: it goes from the file and
    /// is given once. The pairing of a browser that stays connected does
    /// not end, however long: there is no longest life. Another number of
    /// days is another bound.
    #[test]
    fn wrev_03_an_unused_pairing_ends_at_the_bound_and_a_connected_one_never() {
        for days in [30, 1, 365] {
            let (folder, [_, laptop]) = folder();
            let mut uses = Uses::of(folder.path(), Life::days(days));
            let bound = DAY * u32::from(days);
            let mut turn = |after: Duration| {
                uses.turn([&laptop].into_iter(), at(after));
                uses.expired(at(after))
            };
            assert_eq!(turn(SECOND), []);
            assert_eq!(turn(bound - SECOND), [], "{days}");
            assert_eq!(kept(&folder), ["Phone", "Laptop"], "{days}");
            assert_eq!(names(&turn(bound)), ["Phone"], "{days}");
            assert_eq!(kept(&folder), ["Laptop"], "{days}");
            assert_eq!(turn(bound + SECOND), [], "it ended once");
            assert_eq!(turn(bound * 20), [], "no longest life");
            assert_eq!(kept(&folder), ["Laptop"], "{days}");
        }
    }

    /// WREV-03 (D16): the bound counts from the last use. A browser that
    /// left is paired for its days from the last moment it was found
    /// connected, and the time that a web monitor stood still is no use.
    #[test]
    fn wrev_03_the_days_count_from_the_last_use() {
        let (folder, [phone, laptop]) = folder();
        let mut uses = Uses::of(folder.path(), Life::days(30));
        let both = [&phone, &laptop];
        uses.turn(both.into_iter(), at(DAY * 10));
        assert_eq!(uses.expired(at(DAY * 10)), []);
        // The laptop leaves; the phone stays, and its web monitor stands
        // still from day 12 until day 50.
        uses.turn([&phone].into_iter(), at(DAY * 12));
        uses.turn([].into_iter(), at(DAY * 50));
        assert_eq!(last(&folder), [DAY * 12, DAY * 10]);
        assert_eq!(names(&uses.expired(at(DAY * 50))), ["Phone", "Laptop"]);
        assert_eq!(kept(&folder), Vec::<String>::new());
    }

    /// WREV-03 (P13): a browser that is connected is in use whatever the
    /// file says of its last use: a date that leaps ends no pairing of a
    /// browser that has a web view, and ends the unused pairing of one
    /// that has none. It is paired for its days from when it left. A date
    /// that is set back ends nothing early and keeps a pairing longer by
    /// as much as it was set back, and no more.
    #[test]
    fn wrev_03_a_date_that_leaps_ends_no_pairing_in_use() {
        let (folder, [phone, _]) = folder();
        let mut uses = Uses::of(folder.path(), Life::days(30));
        let leapt = |monotonic, after| Now {
            monotonic,
            wall: THEN + after,
        };
        uses.turn([&phone].into_iter(), at(SECOND));
        let now = leapt(SECOND * 2, DAY * 40);
        uses.turn([&phone].into_iter(), now);
        assert_eq!(last(&folder)[0], SECOND, "no hour has passed");
        assert_eq!(names(&uses.expired(now)), ["Laptop"]);
        let now = leapt(SECOND * 3, DAY * 40 + SECOND);
        uses.turn([].into_iter(), now);
        assert_eq!(uses.expired(now), []);
        assert_eq!(last(&folder), [DAY * 40]);
        // The date is set back to before that last use: the pairing is
        // there for as much longer, and ends its days after the last use
        // on the date as it then reads.
        for back in [DAY * 5, DAY * 39, DAY * 70 - SECOND] {
            assert_eq!(uses.expired(leapt(SECOND * 4, back)), [], "{back:?}");
        }
        let now = leapt(SECOND * 5, DAY * 70);
        assert_eq!(names(&uses.expired(now)), ["Phone"]);
    }

    /// The pairings are judged once in each second of the date: within a
    /// second that was judged, the file is not looked at again.
    #[test]
    fn the_pairings_are_judged_once_a_second() {
        let (folder, _) = folder();
        let mut uses = Uses::of(folder.path(), Life::days(30));
        let lock = folder.path().join("browsers.lock");
        // Whoever looks at the file to change it makes its lock.
        let mut looked = |after: Duration| {
            fs::remove_file(&lock).ok();
            assert_eq!(uses.expired(at(after)), []);
            lock.exists()
        };
        assert!(looked(Duration::ZERO), "the first turn judges");
        assert!(!looked(MILLI));
        assert!(!looked(SECOND - MILLI));
        assert!(looked(SECOND));
        assert!(!looked(SECOND + MILLI));
        assert!(looked(SECOND * 3));
    }

    /// A pairing that cannot be taken from the file has not ended there:
    /// it is given to nobody, that is one record when it begins, and each
    /// second tries again.
    #[test]
    fn an_ended_pairing_that_cannot_be_removed_is_recorded_once_and_tried_again() {
        let (folder, _) = folder();
        let mut uses = Uses::of(folder.path(), Life::days(1));
        let lock = folder.path().join("browsers.lock");
        let block = |blocked: bool| {
            if blocked {
                fs::remove_file(&lock).unwrap();
                fs::create_dir(&lock).unwrap();
            } else {
                fs::remove_dir(&lock).unwrap();
            }
        };
        let held = Held::with_room(usize::MAX);
        logged(&held, |_log| {
            block(true);
            assert_eq!(uses.expired(at(DAY)), []);
            assert_eq!(uses.expired(at(DAY + SECOND)), []);
            assert_eq!(held.text().lines().count(), 1, "{}", held.text());
            block(false);
            assert_eq!(uses.expired(at(DAY + SECOND * 2)).len(), 2);
            browsers::add(folder.path(), &browser(BASE_POINT, "Phone"), THEN).unwrap();
            block(true);
            assert_eq!(uses.expired(at(DAY + SECOND * 3)), []);
            assert_eq!(held.text().lines().count(), 2, "it began again");
        });
        let log = held.text();
        assert!(log.contains(" WARN "), "{log}");
        assert!(log.contains("ended pairings not removed error="), "{log}");
        assert_eq!(kept(&folder), ["Phone"]);
    }
}
