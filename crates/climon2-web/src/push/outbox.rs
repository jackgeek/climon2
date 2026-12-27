//! What makes the requests and has them sent, on a thread of its own, and
//! records each send (resolution #1132, item 11).
//!
//! It is told of things in the order they happened ([`Told`]): what is news
//! of a session, who is subscribed from now on, who looks, and what a send
//! came to. A browser that has just turned notifications on is sent one test
//! notification (resolution #927, item 14). What waits, and what goes next,
//! is the [`Queue`]'s to say.
//!
//! Each send is made by a thread of its own, which waits for the push
//! service and ends with the send: there are never more than
//! [`super::queue::AT_ONCE`]. A send has [`super::SENT_WITHIN`] on the web
//! monitor's clock. Then its connection is closed, which ends its thread too.
//! No thread waits for time to pass: while something here waits for a time,
//! the thread that owns the monitor library says at its next turn that the
//! clock went on ([`Links::wake`]).
//!
//! A notification goes only to a browser that is paired at that moment,
//! at the address it was paired at: the paired browsers are read again
//! when one is sent, and when it is tried again. A subscription whose
//! browser is no longer paired is sent nothing, which is recorded at the
//! most detailed level alone. The same holds for a subscription whose push
//! host is neither known nor listed at that moment ([`Hosts`]), which is
//! kept, and for a browser with a web view that can be seen by then. A
//! pairing that was not used for its days is paired no more from that
//! moment, whether or not its file still holds it.
//!
//! A browser that was paired at an address the web monitor is not served
//! at now is sent nothing, and nothing waits for it meanwhile (resolution
//! #927, item 24): what would be told to it is dropped (`pairing`).
//!
//! A subscription that the push service says is gone is used no more, and
//! the web monitor's loop is told to delete it
//! ([`super::Subscribers::settles`]).
//!
//! Each send is one record: the browser's ID, the push host, the kind,
//! the session reference and the result. It holds nothing else of the
//! subscription: neither its address beyond the host nor its keys.
use super::{
    composer::Composer,
    holding::Release,
    hosts::Hosts,
    lane::Message,
    outcome::{Outcome, Sent, record},
    past::Over,
    post::{Carrier, Post},
    queue::Queue,
    subscriptions::Subscription,
    text::Kind,
};
use crate::{
    browsers::{self, Life, Paired},
    pairing::Whose,
    request::Addresses,
};
use climon2_platform::key_storage::KeyStore;
use std::{
    io,
    sync::{
        Arc, Weak,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, Sender},
    },
    thread,
    time::Duration,
};

mod pairing;

/// What the thread that sends is told.
pub(super) enum Told {
    /// Something happened to a session, and it is to be told now.
    News(Release),
    /// What was told of a session is over.
    Over(Over),
    /// Who looks from now on: the paired browsers with a web view that is in
    /// front, and those with one that can be seen.
    Looks {
        front: Vec<Whose>,
        visible: Vec<Whose>,
    },
    /// Who is subscribed from now on, and the one that has just turned
    /// notifications on, if that is what changed.
    Subscribed {
        all: Vec<Subscription>,
        test: Option<Box<Subscription>>,
    },
    /// A command changed the home's files: who is subscribed as the file
    /// of subscriptions has it now. The notification key that was held
    /// is the home's no longer, or may not be.
    Reread(Vec<Subscription>),
    /// The send to this browser is over, and came to this.
    Sent(Whose, Outcome),
    /// Each of these browsers is to be told this, which is about no
    /// session: that a browser was paired, or that its own pairing ends.
    Alone { kind: Kind, to: Vec<Whose> },
    /// The addresses the web monitor is served at from now on.
    Serves(Addresses),
    /// The web monitor's clock may have gone on.
    Turned,
}

/// Reads the web monitor's clock.
pub(crate) type Clock = Arc<dyn Fn() -> Duration + Send + Sync>;
/// Gives what carries one request.
pub(super) type Carriers = Box<dyn Fn() -> Arc<dyn Carrier> + Send>;

/// What joins the thread that sends to the others.
pub(super) struct Links {
    /// Where it is told, for the threads that wait for a push service. It
    /// ends once nobody else can tell it anything.
    pub(super) told: Weak<Sender<Told>>,
    /// Where the subscriptions go that a push service says are gone.
    pub(super) gone: Sender<Subscription>,
    /// How many notifications each browser was sent.
    pub(super) sent: Sent,
    pub(super) clock: Clock,
    /// Set while something waits for a time to come: who turns next says
    /// [`Told::Turned`].
    pub(super) wake: Arc<AtomicBool>,
}

/// A send that is under way: to whom, and what carries it.
struct Going {
    to: Subscription,
    carrier: Arc<dyn Carrier>,
}

/// What makes the requests and has them sent.
pub(super) struct Outbox {
    pub(super) subscriptions: Vec<Subscription>,
    pub(super) carriers: Carriers,
    pub(super) composer: Composer,
    /// The hosts a notification may be sent to.
    pub(super) hosts: Hosts,
    pub(super) links: Links,
    pub(super) sends: Sends,
    /// What follows the pairings: how long one lasts, and where the web
    /// monitor is served.
    pub(super) pairings: Pairings,
}

/// What a send is judged by beside the file of paired browsers.
pub(super) struct Pairings {
    /// How long a pairing lasts without use.
    pub(super) life: Life,
    /// The addresses the web monitor is served at now.
    pub(super) served: Addresses,
}

/// What waits, what is under way, and who can see it in a web view.
#[derive(Default)]
pub(super) struct Sends {
    queue: Queue,
    going: Vec<Going>,
    visible: Vec<Whose>,
}

impl Sends {
    /// The send to `whose` that is under way, which is over.
    fn over(&mut self, whose: &Whose) -> Option<Subscription> {
        let mut going = self.going.iter();
        let place = going.position(|going| going.to.whose() == *whose)?;
        Some(self.going.remove(place).to)
    }

    /// Gives up each send that has had its time at `now`.
    fn cuts(&mut self, now: Duration) {
        let late = self.queue.late(now);
        let going = self.going.iter();
        going
            .filter(|going| late.contains(&going.to.whose()))
            .for_each(|going| going.carrier.cut());
    }
}

/// The paired browsers of the home whose key files `store` keeps, at the
/// date `now`, where a pairing lasts `life` without use: nobody when they
/// cannot be read, which is recorded.
fn paired(store: &KeyStore, life: Life, now: Duration) -> Vec<Paired> {
    let mut paired = browsers::read(store.directory()).unwrap_or_else(|error| {
        tracing::warn!(%error, "notifications not sent: who is paired is not known");
        Vec::new()
    });
    paired.retain(|paired| !paired.ended(life, now));
    paired
}

impl Outbox {
    /// Why `to` is not sent `message` now, with `paired` as the paired
    /// browsers, if so. The test notification is sent also where a web view
    /// can be seen.
    fn passed_over(
        &self,
        to: &Subscription,
        message: &Message,
        paired: &[Paired],
    ) -> Option<&'static str> {
        if !to.of(paired) {
            return Some(NOT_PAIRED);
        }
        if self.is_unserved(to) {
            return Some(NOT_SERVED);
        }
        if !self.hosts.allow(to.endpoint.host()) {
            return Some(HOST_NOT_KNOWN);
        }
        let seen = self.sends.visible.contains(&to.whose());
        (seen && message.kind != Kind::Test).then_some(SAID_THERE)
    }

    /// The event that is released is to be told to every subscribed browser
    /// but those whose web views say it, as far as each may be told of it.
    fn tell(&mut self, Release { event, but }: &Release, now: Duration) {
        for to in &self.subscriptions {
            let (whose, message) = (to.whose(), Message::of(event));
            let taken = if but.contains(&whose) {
                Err(SAID_THERE)
            } else if self.is_unserved(to) {
                Err(NOT_SERVED)
            } else {
                self.sends.queue.takes(&whose, message.clone(), now)
            };
            if let Err(reason) = taken {
                withheld(to, &message, reason);
            }
        }
    }

    /// Nothing more is sent of a session of which `over` says that it is
    /// over. Where something waited, that is recorded.
    fn ends(&mut self, Over { session, viewed }: &Over) {
        for whose in self.sends.queue.is_over(session, *viewed) {
            let browser = self.subscribed(&whose);
            let browser = browser.map(|to| to.browser.browser_id());
            tracing::trace!(browser, session, reason = "over", "notification withheld");
        }
    }

    /// The subscription of `whose`.
    fn subscribed(&self, whose: &Whose) -> Option<Subscription> {
        let mut all = self.subscriptions.iter();
        all.find(|one| one.whose() == *whose).cloned()
    }

    /// `all` are subscribed from now on.
    fn subscribes(&mut self, all: Vec<Subscription>) {
        self.sends.queue.keeps(&all);
        self.subscriptions = all;
    }

    /// Does what `told` says, and sends what is due by then.
    pub(super) fn hears(&mut self, told: Told) {
        let now = (self.links.clock)();
        match told {
            Told::News(release) => self.tell(&release, now),
            Told::Over(over) => self.ends(&over),
            Told::Sent(whose, outcome) => self.sent(&whose, outcome, now),
            told => self.learns(told, now),
        }
        self.goes_on(now);
    }

    /// Who looks or who is subscribed changed, as `told` says.
    fn learns(&mut self, told: Told, now: Duration) {
        match told {
            Told::Looks { front, visible } => {
                self.sends.queue.are_in_front(&front);
                self.sends.visible = visible;
            }
            Told::Subscribed { all, test } => {
                self.subscribes(all);
                self.tests(test.as_deref(), now);
            }
            Told::Reread(all) => {
                self.subscribes(all);
                // The next notification reads the home's key anew.
                self.composer.key = None;
            }
            told => self.follows(told, now),
        }
    }

    /// `to`, if there is one, is to be sent the test notification.
    fn tests(&mut self, to: Option<&Subscription>, now: Duration) {
        let test = Message::alone(Kind::Test);
        // It is held back by nothing.
        let _ = to.map(|to| self.sends.queue.takes(&to.whose(), test, now));
    }

    /// Gives up what has had its time at `now`, and sends what is due. While
    /// anything is left that waits for a time, it asks to be told when the
    /// clock may have gone on.
    fn goes_on(&mut self, now: Duration) {
        self.sends.cuts(now);
        let mut known = None;
        while let Some((whose, message)) = self.sends.queue.next(now) {
            let paired = known.get_or_insert_with(|| {
                let (life, date) = (self.pairings.life, (self.composer.wall)());
                paired(&self.composer.store, life, date)
            });
            match self.subscribed(&whose) {
                Some(to) => self.send(to, &message, paired, now),
                None => self.sends.queue.withholds(&whose),
            }
        }
        let waits = self.sends.queue.is_timed();
        self.links.wake.store(waits, Ordering::Release);
    }

    /// Sends `to` the notification `message`, with `paired` as the paired
    /// browsers, unless it is not to have it now.
    fn send(&mut self, to: Subscription, message: &Message, paired: &[Paired], now: Duration) {
        if let Some(reason) = self.passed_over(&to, message, paired) {
            self.sends.queue.withholds(&to.whose());
            return withheld(&to, message, reason);
        }
        let made = self.composer.request(message, &to);
        let handed = made.and_then(|post| self.hands_over(&to, post));
        if let Err(error) = handed {
            self.over(&to, Outcome::NotMade(error), now);
        }
    }

    /// Has a thread of its own hand `post` to the push service of `to`, and
    /// say what that came to.
    fn hands_over(&mut self, to: &Subscription, post: Post) -> io::Result<()> {
        let stopping = || io::Error::other("the web monitor stops");
        let told = self.links.told.upgrade().ok_or_else(stopping)?;
        let (whose, carrier) = (to.whose(), (self.carriers)());
        let sends = Arc::clone(&carrier);
        let run = move || {
            let outcome = Outcome::of(sends.carry(&post));
            // The thread that sends ends only with the web monitor.
            let _ = told.send(Told::Sent(whose, outcome));
        };
        thread::Builder::new()
            .name("notification".into())
            .spawn(run)?;
        let to = to.clone();
        self.sends.going.push(Going { to, carrier });
        Ok(())
    }

    /// The send to `whose` that was under way came to `outcome`.
    fn sent(&mut self, whose: &Whose, outcome: Outcome, now: Duration) {
        if let Some(to) = self.sends.over(whose) {
            self.over(&to, outcome, now);
        }
    }

    /// Records that the send to `to` came to `outcome`. A subscription that
    /// is gone is used no more, and the loop is told so.
    fn over(&mut self, to: &Subscription, outcome: Outcome, now: Duration) {
        let Some(ended) = self.sends.queue.ends(&to.whose(), outcome, now) else {
            return;
        };
        record(to, &ended.message, &ended.outcome, ended.again);
        self.links.sent.notes(to, &ended.outcome);
        if matches!(ended.outcome, Outcome::Gone) {
            let mut all = self.subscriptions.clone();
            all.retain(|one| !one.is_same(to));
            self.subscribes(all);
            // The loop ends only with the web monitor.
            let _ = self.links.gone.send(to.clone());
        }
    }

    /// Does what it is told on `news`, until nothing more can come.
    pub(super) fn run(mut self, news: &Receiver<Told>) {
        for told in news {
            self.hears(told);
        }
    }
}

/// Why a notification is withheld from a subscription whose browser is
/// not paired.
const NOT_PAIRED: &str = "not paired";
/// Why a notification is withheld from a subscription whose browser was
/// paired at an address that is not served now.
const NOT_SERVED: &str = "address not served";
/// Why a notification is withheld from a subscription whose browser has a
/// web view that can be seen, or that showed the toast.
const SAID_THERE: &str = "web view open";
/// Why a notification is withheld from a subscription whose push host is
/// neither known nor listed.
const HOST_NOT_KNOWN: &str = "push host not known";

/// Records, at the most detailed level alone, that `to` was sent nothing
/// of `message`, for `reason`.
fn withheld(to: &Subscription, message: &Message, reason: &str) {
    let browser = to.browser.browser_id();
    let (host, kind) = (to.endpoint.host(), message.kind.word());
    let session = message.session.as_deref();
    tracing::trace!(
        browser,
        host,
        kind,
        session,
        reason,
        "notification withheld"
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        log::tests::{Held, logged, logged_at},
        push::{
            hosts::tests::listing,
            news::Event,
            queue::AT_ONCE,
            subscriptions::tests::{HERE, entry, paired},
            tags::Tags,
            tests::{Kept, LIFE, THERE, home, hosts, pairs, read, served, wall},
            token::{self, Key, Random},
        },
    };
    use climon2_core::config::web::Origin;
    use climon2_platform::randomness;
    use climon2_test_term::give_up;
    use serde_json::{Value, json};
    use std::{
        path::Path,
        sync::{Mutex, mpsc},
    };

    /// An outbox that a test runs itself, on a clock that the test moves,
    /// with what its sends say of themselves.
    pub(super) struct Run {
        pub(super) outbox: Outbox,
        news: Arc<Sender<Told>>,
        told: Receiver<Told>,
        gone: Receiver<Subscription>,
        now: Arc<Mutex<Duration>>,
    }

    impl std::ops::Deref for Run {
        type Target = Outbox;
        fn deref(&self) -> &Outbox {
            &self.outbox
        }
    }

    impl std::ops::DerefMut for Run {
        fn deref_mut(&mut self) -> &mut Outbox {
            &mut self.outbox
        }
    }

    impl Run {
        /// It is told `told`, and every send that follows is over.
        pub(super) fn hears(&mut self, told: Told) {
            self.outbox.hears(told);
            while !self.sends.going.is_empty() {
                self.ends_one();
            }
        }

        /// The next of the sends that are under way is over.
        fn ends_one(&mut self) {
            let told = give_up::received("the end of a send", &self.told);
            self.outbox.hears(told);
        }

        /// The clock reads `now`, and the thread that sends is told so.
        fn reads(&mut self, now: Duration) {
            *self.now.lock().unwrap() = now;
            self.outbox.hears(Told::Turned);
        }
    }

    fn outbox_by(web: &Path, carriers: Carriers, random: Random) -> Run {
        // The file as it is: these tests also give it subscriptions that a
        // web monitor would not have begun with.
        let store = KeyStore::open(web).unwrap();
        let kept = crate::push::subscriptions::read(&store).unwrap();
        let (news, told) = mpsc::channel();
        let (gone, ended) = mpsc::channel();
        let news = Arc::new(news);
        let now = Arc::new(Mutex::new(Duration::from_secs(100)));
        let clock = Arc::clone(&now);
        let outbox = Outbox {
            subscriptions: kept.held,
            carriers,
            composer: Composer {
                store,
                random,
                wall,
                key: None,
                tags: Tags::default(),
            },
            hosts: hosts(),
            links: Links {
                told: Arc::downgrade(&news),
                gone,
                sent: Sent::default(),
                clock: Arc::new(move || *clock.lock().unwrap()),
                wake: Arc::default(),
            },
            sends: Sends::default(),
            pairings: Pairings {
                life: LIFE,
                served: served(),
            },
        };
        Run {
            outbox,
            news,
            told,
            gone: ended,
            now,
        }
    }

    pub(super) fn outbox(web: &Path, kept: &Kept, random: Random) -> Run {
        outbox_by(web, kept.carriers().0, random)
    }

    /// Carries nothing until it is given up.
    struct Hanging(Mutex<Option<Sender<()>>>, Mutex<Receiver<()>>);

    impl Hanging {
        fn new() -> Self {
            let (cut, wait) = mpsc::channel();
            Self(Mutex::new(Some(cut)), Mutex::new(wait))
        }
    }

    impl Carrier for Hanging {
        fn carry(&self, _: &Post) -> io::Result<u16> {
            let _ = self.1.lock().unwrap().recv();
            Err(io::Error::other("cut"))
        }

        fn cut(&self) {
            self.0.lock().unwrap().take();
        }
    }

    pub(super) fn news(session: &str) -> Told {
        let event = Event {
            session: session.to_owned(),
            kind: Kind::Failed,
            label: "make-secret".to_owned(),
        };
        released(event)
    }

    /// `event`, to be told to every subscribed browser.
    fn released(event: Event) -> Told {
        let but = Vec::new();
        Told::News(Release { event, but })
    }

    /// The entry of [`entry`]'s browser at `address`, sent to `endpoint`.
    fn sent_to(address: &str, endpoint: &str) -> Value {
        let mut entry = entry(address);
        entry["endpoint"] = json!(endpoint);
        entry
    }

    /// A request that fails, or that the push service refuses, holds nothing
    /// back: the next browser and the next event are told.
    #[test]
    fn a_request_that_fails_holds_nothing_back() {
        for status in [None, Some(403), Some(199), Some(300), Some(200), Some(299)] {
            let second = sent_to(THERE, "https://push.example.net/push/two");
            let (_folder, web) = home(&[entry(HERE), second]);
            pairs(&web, THERE);
            let kept = Kept::answering(status);
            let mut outbox = outbox(&web, &kept, randomness::fill);
            outbox.hears(news("a"));
            outbox.hears(news("b"));
            assert_eq!(kept.posts().len(), 4, "{status:?}");
        }
    }

    /// WPUSH-06 (N32): what is gone is used no more, and the loop is told
    /// which that was. A send that ends after its browser subscribed again is
    /// not about the newer one.
    #[test]
    fn wpush_06_a_subscription_that_is_gone_is_used_no_more() {
        let second = sent_to(THERE, "https://push.example.net/push/two");
        let (_folder, web) = home(&[entry(HERE), second]);
        pairs(&web, THERE);
        for status in [404, 410] {
            let kept = Kept::answering(Some(status));
            let mut run = outbox(&web, &kept, randomness::fill);
            let all = run.subscriptions.clone();
            run.hears(news("a"));
            assert!(run.subscriptions.is_empty(), "{status}");
            let mut gone: Vec<_> = run.gone.try_iter().collect();
            gone.sort_by_key(|one| one.address != HERE);
            assert!(gone.iter().zip(&all).all(|(gone, one)| gone.is_same(one)));
            assert_eq!(gone.len(), 2);
            run.hears(news("b"));
            assert_eq!(kept.posts().len(), 2);

            let mut run = outbox(&web, &kept, randomness::fill);
            run.outbox.hears(news("a"));
            let mut newer = all.clone();
            newer[0].endpoint = all[1].endpoint.clone();
            let test = None;
            run.outbox.hears(Told::Subscribed { all: newer, test });
            run.ends_one();
            run.ends_one();
            assert_eq!(run.subscriptions.len(), 1);
            assert_eq!(run.subscriptions[0].address, HERE);
        }
    }

    /// WPUSH-06 (M36), on the clock the test moves: at most four sends are
    /// under way. Each that gets no answer is given up when its 10 seconds
    /// are over, and then the rest are sent. None is tried again, and none
    /// is said to be unreachable. While any of them waits, the thread asks to
    /// be told that the clock went on.
    #[test]
    fn wpush_06_a_send_that_hangs_is_given_up_after_its_time() {
        let addresses: Vec<String> = (1..=6)
            .map(|at| format!("https://c{at}.example.org"))
            .collect();
        let entries: Vec<Value> = addresses.iter().map(|at| entry(at)).collect();
        let (_folder, web) = home(&entries);
        addresses.iter().for_each(|at| pairs(&web, at));
        let mut run = outbox_by(
            &web,
            Box::new(|| Arc::new(Hanging::new())),
            randomness::fill,
        );
        let origins = addresses
            .iter()
            .map(|at| Origin::parse(at).expect("an origin"));
        let origins: Vec<Origin> = origins.collect();
        run.pairings.served = Addresses::new(7280, &origins);
        let held = Held::with_room(usize::MAX);
        logged(&held, |_| {
            run.outbox.hears(news("a"));
            assert_eq!(run.sends.going.len(), AT_ONCE);
            assert!(run.links.wake.load(Ordering::Acquire));
            run.reads(Duration::from_millis(109_999));
            assert!(run.told.try_recv().is_err());
            run.reads(Duration::from_secs(110));
            (0..AT_ONCE).for_each(|_| run.ends_one());
            assert_eq!(run.sends.going.len(), 2);
            run.reads(Duration::from_secs(120));
            run.ends_one();
            run.ends_one();
        });
        assert!(run.sends.going.is_empty());
        assert!(!run.links.wake.load(Ordering::Acquire), "nothing waits");
        let log = held.text();
        assert_eq!(log.lines().count(), 6, "{log}");
        assert!(
            log.lines()
                .all(|line| line.ends_with("result=\"too slow\""))
        );
    }

    /// WPUSH-06 (M36), WLOG-07 (D11): what is tried again says when in its
    /// record. It is made anew, for who is paired and can see a web view by
    /// then. Once its event is over it is tried no more, which is recorded at
    /// the most detailed level alone.
    #[test]
    fn wpush_06_what_is_tried_again_is_judged_again() {
        let (_folder, web) = home(&[entry(HERE)]);
        let kept = Kept::answering(Some(429));
        let mut run = outbox(&web, &kept, randomness::fill);
        let held = Held::with_room(usize::MAX);
        logged_at("trace", &held, |_| {
            run.hears(news("a"));
            run.reads(Duration::from_millis(104_999));
            assert!(run.sends.going.is_empty());
            run.reads(Duration::from_secs(105));
            run.ends_one();
            run.hears(Told::Over(Over {
                session: "a".to_owned(),
                viewed: true,
            }));
            run.reads(Duration::from_secs(200));
            run.hears(news("b"));
            let visible = vec![paired(HERE).browser.whose()];
            let front = Vec::new();
            run.hears(Told::Looks { front, visible });
            run.reads(Duration::from_secs(205));
        });
        assert!(run.sends.going.is_empty());
        assert_eq!(kept.posts().len(), 3);
        let bodies: std::collections::BTreeSet<_> =
            kept.posts().into_iter().map(|post| post.body).collect();
        assert_eq!(bodies.len(), 3, "each is sealed anew");
        let log = held.text();
        let ends: Vec<&str> = log
            .lines()
            .map(|line| line.split_once("session=").unwrap().1)
            .collect();
        let expected = [
            "\"a\" result=\"asked to wait\" again_ms=5000",
            "\"a\" result=\"asked to wait\" again_ms=30000",
            "\"a\" reason=\"over\"",
            "\"b\" result=\"asked to wait\" again_ms=5000",
            "\"b\" reason=\"web view open\"",
        ];
        assert_eq!(ends, expected, "{log}");
    }

    /// WPUSH-05 (M33): the notification that says more occurred names no
    /// session: its number is 0, which no session's is. A web view of the
    /// browser that comes in front starts its count again.
    #[test]
    fn wpush_05_the_one_that_says_more_occurred_stands_for_no_session() {
        let (_folder, web) = home(&[entry(HERE)]);
        let kept = Kept::answering(Some(201));
        let mut run = outbox(&web, &kept, randomness::fill);
        for session in ["a", "b", "c", "d", "e", "f", "g"] {
            run.hears(news(session));
        }
        let posts = kept.posts();
        assert_eq!(posts.len(), 6);
        let expected = json!({
            "web_push": 8030,
            "notification": {
                "title": "climon2",
                "body": "More events occurred. Open climon2",
                "navigate": format!("{HERE}/#notification=0"),
                "tag": "0",
            },
        });
        assert_eq!(read(&posts[5]), expected);
        assert_eq!(run.composer.tags.count(), 5);
        let front = vec![paired(HERE).browser.whose()];
        let visible = Vec::new();
        run.hears(Told::Looks { front, visible });
        run.hears(news("h"));
        let said = read(&kept.posts()[6]);
        assert_eq!(said["notification"]["title"], "make-secret");
    }

    /// Without random bytes nothing is sealed and nothing is sent: no
    /// request, no key and no number for the session.
    #[test]
    fn without_random_bytes_nothing_is_sent() {
        let (_folder, web) = home(&[entry(HERE)]);
        let kept = Kept::answering(Some(201));
        let mut outbox = outbox(&web, &kept, |_| Err(io::Error::other("no random bytes")));
        outbox.hears(news("a"));
        assert!(kept.posts().is_empty());
        assert_eq!(outbox.composer.tags.count(), 0);
        assert!(!web.join(token::FILE).exists());
    }

    /// N14: the browser that has just turned notifications on is sent one
    /// test notification, and no other browser is. Who is subscribed is
    /// from then on who the thread was told.
    #[test]
    fn wpush_01_the_browser_that_turned_them_on_gets_one_test_notification() {
        let other = sent_to(THERE, "https://push.example.net/push/two");
        let (_folder, web) = home(&[entry(HERE), other]);
        pairs(&web, THERE);
        let kept = Kept::answering(Some(201));
        let mut outbox = outbox(&web, &kept, randomness::fill);
        let all = outbox.subscriptions.clone();
        let test = Some(Box::new(all[1].clone()));
        outbox.hears(Told::Subscribed { all, test });
        let posts = kept.posts();
        assert_eq!(posts.len(), 1);
        assert_eq!(
            posts[0].endpoint.text(),
            "https://push.example.net/push/two"
        );
        let said = read(&posts[0]);
        let tag = said["notification"]["tag"].as_str().unwrap();
        let expected = json!({
            "web_push": 8030,
            "notification": {
                "title": "climon2",
                "body": "Notifications are on",
                "navigate": format!("{THERE}/#notification={tag}"),
                "tag": tag,
            },
        });
        assert_eq!(said, expected);
        assert_eq!(outbox.composer.tags.count(), 0, "it stands for no session");
        assert_eq!(outbox.subscriptions.len(), 2);

        // Nobody is subscribed any more: nobody is told.
        let all = Vec::new();
        outbox.hears(Told::Subscribed { all, test: None });
        outbox.hears(news("a"));
        assert_eq!(kept.posts().len(), 1);
        assert!(outbox.subscriptions.is_empty());
    }

    /// WREV-02 (N29, C14): once a command has changed the home's files,
    /// the thread sends to who the file of subscriptions has now, and
    /// signs with the key the home has then: the key it held before is
    /// used no more.
    #[test]
    fn wrev_02_after_a_reread_the_key_that_was_held_is_used_no_more() {
        let (_folder, web) = home(&[entry(HERE)]);
        let kept = Kept::answering(Some(201));
        let mut outbox = outbox(&web, &kept, randomness::fill);
        let public = |post: &Post| {
            let (_, key) = post.authorization.split_once(", k=").unwrap();
            key.to_owned()
        };
        outbox.hears(news("a"));
        let first = public(&kept.posts()[0]);
        outbox.hears(news("b"));
        assert_eq!(public(&kept.posts()[1]), first, "the key is held");

        std::fs::remove_file(web.join(token::FILE)).unwrap();
        let same = outbox.subscriptions.clone();
        outbox.hears(Told::Reread(same));
        outbox.hears(news("c"));
        let posts = kept.posts();
        assert_eq!(posts.len(), 3);
        assert_ne!(public(&posts[2]), first, "a key of the home's new file");
        let made = Key::of(&outbox.composer.store, randomness::fill).unwrap();
        assert_eq!(public(&posts[2]), made.public());

        outbox.hears(Told::Reread(Vec::new()));
        outbox.hears(news("d"));
        assert_eq!(kept.posts().len(), 3, "nobody is subscribed");
    }

    /// THR-18: a notification goes only to a browser that is paired at
    /// that moment, at the address it was paired at. When who is paired
    /// cannot be read, nobody is sent anything.
    #[test]
    fn thr_18_only_a_browser_that_is_paired_now_is_sent_a_notification() {
        let elsewhere = sent_to(
            "https://c2.example.org",
            "https://push.example.net/push/two",
        );
        let (_folder, web) = home(&[entry(HERE), elsewhere]);
        let kept = Kept::answering(Some(201));
        let mut outbox = outbox(&web, &kept, randomness::fill);
        assert_eq!(outbox.subscriptions.len(), 2);
        outbox.hears(news("a"));
        let posts = kept.posts();
        assert_eq!(posts.len(), 1);
        assert_eq!(
            posts[0].endpoint.text(),
            "https://push.example.net/push/one"
        );

        // The other address is paired too, later.
        let later = paired("https://c2.example.org").browser;
        browsers::add(&web, &later, Duration::from_secs(9)).unwrap();
        outbox.hears(news("a"));
        assert_eq!(kept.posts().len(), 3);

        // Nobody is paired any more.
        let nobody = json!({ "version": 1, "browsers": [] }).to_string();
        crate::key_files::owner_only_file_anew(web.join("browsers.json"), nobody);
        outbox.hears(news("a"));
        assert_eq!(kept.posts().len(), 3);

        crate::key_files::owner_only_file_anew(web.join("browsers.json"), "{");
        let held = Held::with_room(usize::MAX);
        logged(&held, |_| outbox.hears(news("a")));
        assert_eq!(kept.posts().len(), 3);
        let log = held.text();
        let (said, rest) = log.split_once('\n').unwrap();
        assert!(!rest.contains(" WARN "), "{log}");
        assert!(said.contains(" WARN "), "{log}");
        assert!(
            said.contains(
                "notifications not sent: who is paired is not known error=browsers.json is damaged"
            ),
            "{log}"
        );
    }

    /// WREV-01, THR-18: a browser that is revoked is sent no notification
    /// from then on, though its subscription is still kept: by a web
    /// view's request, and by the command, whose change of the file is
    /// what counts here, before any `reread` and with none.
    #[test]
    fn wrev_01_a_revoked_browser_is_sent_no_notification() {
        let id = paired(HERE).id();
        let by_request: fn(&Path, &str) = |web, id| {
            let (by, mut access) = (paired(HERE).browser, crate::access::Access::default());
            let done = crate::views::Revoking::of(web).revokes(id, &by, &mut access);
            assert!(done.is_ok(), "{done:?}");
        };
        let by_command: fn(&Path, &str) = crate::revoke::tests::revoked_by_the_command;
        for revoke in [by_request, by_command] {
            let (_folder, web) = home(&[entry(HERE)]);
            let kept = Kept::answering(Some(201));
            let mut outbox = outbox(&web, &kept, randomness::fill);
            outbox.hears(news("a"));
            assert_eq!(kept.posts().len(), 1, "paired, it is told");
            revoke(&web, &id);
            outbox.hears(news("a"));
            outbox.hears(news("b"));
            assert_eq!(kept.posts().len(), 1, "revoked, it is told nothing");
            assert_eq!(outbox.subscriptions.len(), 1, "its subscription is kept");
        }
    }

    /// D12: a notification that the push service took counts for its
    /// browser, by its browser ID, and one that it did not take counts for
    /// nobody.
    #[test]
    fn a_send_that_was_accepted_counts_for_its_browser() {
        let id = paired(HERE).browser.key.browser_id();
        let counted = |status: Option<u16>, sessions: &[&str]| {
            let (_folder, web) = home(&[entry(HERE)]);
            let mut outbox = outbox(&web, &Kept::answering(status), randomness::fill);
            for session in sessions {
                outbox.hears(news(session));
            }
            (outbox.links.sent.to(&id), outbox.links.sent.to("00000000"))
        };
        assert_eq!(counted(Some(201), &[]), (0, 0));
        assert_eq!(counted(Some(201), &["a"]), (1, 0));
        assert_eq!(counted(Some(201), &["a", "b", "c"]), (3, 0));
        for refused in [Some(404), Some(429), Some(300), None] {
            assert_eq!(counted(refused, &["a", "b"]), (0, 0), "{refused:?}");
        }
    }

    /// What `told` leaves in the log of an outbox whose carrier answers
    /// `status` and whose random bytes come from `random`, for the
    /// records that pass `filter`.
    fn recorded(filter: &str, status: Option<u16>, random: Random, told: Vec<Told>) -> String {
        let elsewhere = sent_to("https://c2.example.org", "https://other.example.org/x");
        let (_folder, web) = home(&[entry(HERE), elsewhere]);
        let mut outbox = outbox(&web, &Kept::answering(status), random);
        let held = Held::with_room(usize::MAX);
        logged_at(filter, &held, |_| {
            told.into_iter().for_each(|told| outbox.hears(told))
        });
        held.text()
    }

    /// WLOG-07 (D11): each send is one record with the browser's ID, the
    /// push host, the kind, the session reference and the result, at the
    /// normal level. It holds nothing else: not the rest of the address,
    /// no key and nothing the session says.
    #[test]
    fn wlog_07_each_send_is_one_record_with_browser_host_kind_session_and_result() {
        let id = paired(HERE).browser.key.browser_id();
        let who = format!("browser=\"{id}\" host=\"push.example.net\"");
        let fill: Random = randomness::fill;
        let sent = ("INFO", "notification sent");
        let not = ("WARN", "notification not sent");
        let none: Random = |_| Err(io::Error::other("no random bytes"));
        let again = " again_ms=5000";
        let cases = [
            (Some(201), fill, sent, "accepted", ""),
            (Some(404), fill, not, "gone", ""),
            (Some(410), fill, not, "gone", ""),
            (Some(429), fill, not, "asked to wait", again),
            (Some(503), fill, not, "asked to wait", again),
            (Some(300), fill, not, "refused", ""),
            (Some(199), fill, not, "refused", ""),
            (None, fill, not, "unreachable", again),
            (Some(201), none, not, "not made", " error=no random bytes"),
        ];
        for (status, random, (level, message), result, rest) in cases {
            let log = recorded("info", status, random, vec![news("laptop/0b7c")]);
            assert_eq!(log.lines().count(), 1, "{log}");
            assert!(log.contains(&format!(" {level} ")), "{log}");
            let record = format!(
                "{message} {who} kind=\"outcome\" session=\"laptop/0b7c\" result=\"{result}\"{rest}"
            );
            assert!(log.trim_end().ends_with(&record), "{record}\n{log}");
            for secret in ["/push/one", "make-secret", "BDd3", "localhost"] {
                assert!(!log.contains(secret), "{secret}: {log}");
            }
        }
        // The test notification is about no session.
        let (_folder, web) = home(&[entry(HERE)]);
        let store = KeyStore::open(&web).unwrap();
        let all = crate::push::subscriptions::read(&store).unwrap().held;
        let test = Some(Box::new(all[0].clone()));
        let told = vec![Told::Subscribed { all, test }];
        let log = recorded("info", Some(201), fill, told);
        assert_eq!(log.lines().count(), 1, "{log}");
        let record = format!("notification sent {who} kind=\"test\" result=\"accepted\"");
        assert!(log.trim_end().ends_with(&record), "{log}");
        // Attention is the other kind of an event.
        let attention = released(Event {
            session: "a".to_owned(),
            kind: Kind::Attention,
            label: String::new(),
        });
        let log = recorded("info", Some(201), fill, vec![attention]);
        assert!(log.contains("kind=\"attention\" session=\"a\""), "{log}");
    }

    /// WLOG-07 (D11): a notification that is withheld, because its
    /// browser is not paired, is recorded only at the most detailed
    /// level, with the same fields and the reason.
    #[test]
    fn wlog_07_a_withheld_notification_is_recorded_only_at_the_most_detailed_level() {
        let fill: Random = randomness::fill;
        let log = recorded("debug", Some(201), fill, vec![news("a")]);
        assert_eq!(log.lines().count(), 1, "{log}");
        assert!(!log.contains("withheld"), "{log}");
        let log = recorded("trace", Some(201), fill, vec![news("a")]);
        let records: Vec<&str> = log.lines().collect();
        assert_eq!(records.len(), 2, "{log}");
        assert!(records[0].contains(" TRACE "), "{log}");
        let id = paired(HERE).browser.key.browser_id();
        let record = format!(
            "notification withheld browser=\"{id}\" host=\"other.example.org\" kind=\"outcome\" \
             session=\"a\" reason=\"not paired\""
        );
        assert!(records[0].ends_with(&record), "{log}");
    }

    /// WPUSH-04 (N17): a browser that is left out, because its web view says
    /// it, is sent nothing, which is recorded at the most detailed level
    /// alone. The same browser as it is paired at another address is
    /// another paired browser.
    #[test]
    fn wpush_04_a_browser_whose_web_view_says_it_is_sent_nothing() {
        let (_folder, web) = home(&[entry(HERE)]);
        let kept = Kept::answering(Some(201));
        let mut outbox = outbox(&web, &kept, randomness::fill);
        let release = |but| {
            let kind = Kind::Attention;
            let (session, label) = ("a".to_owned(), String::new());
            let event = Event {
                session,
                kind,
                label,
            };
            Told::News(Release { event, but })
        };
        let here = paired(HERE).browser.whose();
        let elsewhere = paired("https://elsewhere.example").browser.whose();
        let held = Held::with_room(usize::MAX);
        logged(&held, |_| {
            outbox.hears(release(vec![elsewhere.clone(), here]));
        });
        assert_eq!(kept.posts().len(), 0);
        let log = held.text();
        assert_eq!(log.lines().count(), 1, "{log}");
        let id = paired(HERE).browser.key.browser_id();
        let record = format!(
            "notification withheld browser=\"{id}\" host=\"push.example.net\" \
             kind=\"attention\" session=\"a\" reason=\"web view open\""
        );
        assert!(
            log.contains(" TRACE ") && log.trim_end().ends_with(&record),
            "{log}"
        );
        outbox.hears(release(vec![elsewhere]));
        assert_eq!(kept.posts().len(), 1);
    }

    /// WPUSH-03 (K14): the host is asked about again for every send. A
    /// subscription whose host is no longer known, because the setting
    /// no longer lists it, is kept and sent nothing, not even the test
    /// notification, which is recorded at the most detailed level alone.
    /// Listed again, it is sent to again.
    #[test]
    fn wpush_03_a_subscription_whose_host_is_no_longer_known_is_kept_and_sent_nothing() {
        let other = "https://other.example.org/push/two";
        let (_folder, web) = home(&[entry(HERE), sent_to(THERE, other)]);
        pairs(&web, THERE);
        let kept = Kept::answering(Some(201));
        let mut outbox = outbox(&web, &kept, randomness::fill);
        let both = listing(&["push.example.net", "other.example.org"]);
        outbox.hosts = both.clone();
        outbox.hears(news("a"));
        assert_eq!(kept.posts().len(), 2);

        outbox.hosts = listing(&["push.example.net"]);
        let held = Held::with_room(usize::MAX);
        logged_at("trace", &held, |_| {
            outbox.hears(news("a"));
            let all = outbox.subscriptions.clone();
            let test = Some(Box::new(all[1].clone()));
            outbox.hears(Told::Subscribed { all, test });
        });
        let posts = kept.posts();
        assert_eq!(posts.len(), 3);
        assert_eq!(
            posts[2].endpoint.text(),
            "https://push.example.net/push/one"
        );
        assert_eq!(outbox.subscriptions.len(), 2, "it is kept");
        let log = held.text();
        let records: Vec<&str> = log.lines().collect();
        assert_eq!(records.len(), 3, "{log}");
        let id = paired(HERE).browser.key.browser_id();
        for (record, kind, session) in [
            (records[0], "outcome", " session=\"a\""),
            (records[2], "test", ""),
        ] {
            assert!(record.contains(" TRACE "), "{log}");
            let expected = format!(
                "notification withheld browser=\"{id}\" host=\"other.example.org\" \
                 kind=\"{kind}\"{session} reason=\"push host not known\""
            );
            assert!(record.ends_with(&expected), "{log}");
        }
        assert!(!log.contains("push/two"), "{log}");

        outbox.hosts = both;
        outbox.hears(news("a"));
        assert_eq!(kept.posts().len(), 5);
    }

    /// The thread does what it is told in the order it was told, until
    /// nothing more can come.
    #[test]
    fn the_thread_does_what_it_is_told_until_nothing_more_can_come() {
        let (_folder, web) = home(&[entry(HERE)]);
        let kept = Kept::answering(Some(201));
        let Run {
            outbox, news, told, ..
        } = outbox(&web, &kept, randomness::fill);
        let runs = thread::spawn(move || outbox.run(&told));
        news.send(self::news("a")).unwrap();
        assert_eq!(kept.awaited(1).len(), 1);
        let all = Vec::new();
        news.send(Told::Subscribed { all, test: None }).unwrap();
        news.send(self::news("b")).unwrap();
        drop(news);
        runs.join().unwrap();
        assert_eq!(kept.posts().len(), 1);
    }
}
