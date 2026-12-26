//! The end of notifications that the thread owning the monitor library holds
//! (spec #1300, Notifications): at each turn it says what is news, who looks,
//! and what became of what was told. It sends nothing itself and waits for
//! nothing: the thread that sends ([`super::outbox`]) is told.
use super::{
    holding::{Holding, Looking},
    news::{Sighting, Watch},
    outbox::Told,
    past::Past,
};
use crate::pairing::Whose;
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::Sender,
    },
    time::Duration,
};

/// What the thread that owns the monitor library holds of notifications:
/// it says how the sessions stand and who looks, and waits for nothing. It
/// holds nothing when nothing is sent.
pub(crate) struct Notifier(Option<Telling>);

/// What it holds while notifications are offered.
struct Telling {
    watch: Watch,
    /// What is not told yet, because somebody is looking.
    holding: Holding,
    /// What was told, for as long as it matters what became of it.
    past: Past,
    /// The paired browsers with a web view that is in front, and those with
    /// one that can be seen, as they were told last.
    looked: (Vec<Whose>, Vec<Whose>),
    /// Where news goes to be sent.
    news: Arc<Sender<Told>>,
    /// Set by the thread that sends while something there waits for a time
    /// to come.
    wake: Arc<AtomicBool>,
}

impl Telling {
    /// The thread that sends ends only with the web monitor.
    fn says(&self, told: Told) {
        let _ = self.news.send(told);
    }

    fn saw(&mut self, now: Duration, sightings: Vec<Sighting>) {
        let over = self.past.lists(&sightings);
        over.into_iter()
            .for_each(|over| self.says(Told::Over(over)));
        self.holding.lists(&sightings);
        for event in self.watch.saw(sightings) {
            self.holding.takes(event, now);
        }
    }

    fn turn(&mut self, now: Duration, looking: &Looking) {
        let over = self.past.looks(looking);
        over.into_iter()
            .for_each(|over| self.says(Told::Over(over)));
        self.looks(looking);
        for release in self.holding.turn(now, looking) {
            self.past.tells(&release.event);
            self.says(Told::News(release));
        }
        if self.wake.swap(false, Ordering::Acquire) {
            self.says(Told::Turned);
        }
    }

    /// Tells who looks, when that changed.
    fn looks(&mut self, looking: &Looking) {
        let looked = (looking.front.clone(), looking.visible.clone());
        if looked == self.looked {
            return;
        }
        self.looked.clone_from(&looked);
        let (front, visible) = looked;
        self.says(Told::Looks { front, visible });
    }
}

impl Notifier {
    /// One that tells nobody.
    pub(crate) fn silent() -> Self {
        Self(None)
    }

    /// One that tells `news`, and that `wake` asks to say when the clock went
    /// on. An event is held for `hold` while a web view is in front.
    pub(super) fn telling(hold: Duration, news: Arc<Sender<Told>>, wake: Arc<AtomicBool>) -> Self {
        Self(Some(Telling {
            watch: Watch::default(),
            holding: Holding::new(hold),
            past: Past::default(),
            looked: Default::default(),
            news,
            wake,
        }))
    }

    /// The monitor lists `sightings` at `now` on the web monitor's clock.
    /// What is news is told by the next [`Self::turn`], or held there.
    pub(crate) fn saw(&mut self, now: Duration, sightings: impl FnOnce() -> Vec<Sighting>) {
        if let Some(telling) = &mut self.0 {
            telling.saw(now, sightings());
        }
    }

    /// The end of a turn at `now`, with `looking` as it is then: what is to
    /// be told is sent, and the rest stays held. Who looks is asked only
    /// while notifications are offered.
    pub(crate) fn turn(&mut self, now: Duration, looking: impl FnOnce() -> Looking) {
        if let Some(telling) = &mut self.0 {
            telling.turn(now, &looking());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{
        Standing, Viewed,
        subscriptions::tests::{HERE, paired},
        tests::{HOLD, NOW, sighting, tells},
    };
    use super::*;
    use std::sync::mpsc;

    /// WPUSH-05, WPUSH-06 (M33, M34, M36): the thread that sends is told what
    /// became of what it was told of, who looks, once for each change, and
    /// that the clock went on when it asked for that, each in the order the
    /// turn found it.
    #[test]
    fn the_thread_that_sends_is_told_what_is_over_and_who_looks() {
        let (news, told) = mpsc::channel();
        let wake = Arc::<AtomicBool>::default();
        let mut notifier = Notifier::telling(HOLD, Arc::new(news), Arc::clone(&wake));
        let said = || -> Vec<String> {
            let said = told.try_iter().map(|told| match told {
                Told::News(release) => format!("news of {}", release.event.session),
                Told::Over(over) => format!("over {} {}", over.session, over.viewed),
                Told::Looks { front, visible } => {
                    format!("{} in front, {} visible", front.len(), visible.len())
                }
                Told::Turned => "turned".to_owned(),
                _ => panic!("the loop says the rest"),
            });
            said.collect()
        };
        let stands = |standing| [sighting("a", standing, "make")];
        tells(&mut notifier, stands(Standing::NeedsAttention));
        assert_eq!(said(), ["news of a"]);
        tells(&mut notifier, stands(Standing::NeedsAttention));
        assert!(said().is_empty());
        tells(&mut notifier, stands(Standing::Unremarkable));
        assert_eq!(said(), ["over a false"]);
        tells(&mut notifier, stands(Standing::NeedsAttention));
        assert_eq!(said(), ["news of a"]);
        tells(&mut notifier, stands(Standing::Acknowledged));
        assert_eq!(said(), ["over a true"]);

        wake.store(true, Ordering::Release);
        let whose = paired(HERE).browser.whose();
        let looks = |front: &[Whose]| Looking {
            front: front.to_vec(),
            visible: vec![whose.clone()],
            ..Looking::default()
        };
        notifier.turn(NOW, || looks(std::slice::from_ref(&whose)));
        assert_eq!(said(), ["1 in front, 1 visible", "turned"]);
        notifier.turn(NOW, || looks(std::slice::from_ref(&whose)));
        assert!(said().is_empty(), "each is said once");
        notifier.turn(NOW, || looks(&[]));
        assert_eq!(said(), ["0 in front, 1 visible"]);
        tells(&mut notifier, stands(Standing::Failed));
        assert_eq!(said(), ["0 in front, 0 visible", "news of a"]);
        notifier.turn(NOW, || Looking {
            viewed: vec![Viewed {
                session: "a".to_owned(),
                drawn: true,
            }],
            ..Looking::default()
        });
        assert_eq!(said(), ["over a true"]);
    }
}
