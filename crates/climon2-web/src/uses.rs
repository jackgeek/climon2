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
    browsers::{self, Paired},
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
}

impl Uses {
    /// Of the web monitor whose files are in the `web` folder `folder`,
    /// with no browser connected yet.
    pub(crate) fn of(folder: &Path) -> Self {
        Self {
            folder: folder.to_owned(),
            connected: Vec::new(),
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
        let folder = tempfile::tempdir().unwrap();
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
        let mut uses = Uses::of(folder.path());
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
        let mut uses = Uses::of(folder.path());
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
        let mut uses = Uses::of(folder.path());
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
        let mut uses = Uses::of(folder.path());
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
}
