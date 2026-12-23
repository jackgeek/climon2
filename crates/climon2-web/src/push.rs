//! Notifications (spec #1300, Notifications; ADR 0020): the web monitor
//! tells a paired browser that subscribed of a session that needs
//! attention or has ended, by Web Push, while no web view need be open.
//!
//! Each notification is one declarative payload ([`text`]), sealed so
//! that only its browser can read it and padded so that every request's
//! body is [`BODY`] bytes ([`sealed`]). The request says nothing outside
//! the sealed part that tells one session from another, and asks the push
//! service to hold it for at most an hour ([`post`]). It is signed with
//! the home's notification key, which the first notification makes
//! ([`token`]). A push service therefore learns that this web monitor
//! sent something to a device and when, and nothing of the user's
//! sessions (THR-17).
//!
//! The thread that owns the monitor library says how the sessions stand
//! ([`Notifier::saw`], [`news`]), and never waits for a push service:
//! requests are made and sent on a thread of their own.
//!
//! **What is not here yet.** A shipped web monitor has nothing that
//! carries a request to a push service: that needs TLS, which comes with
//! a later change. Until then it sends no notification, and says so in
//! its log when a browser has subscribed. It never sends one without
//! TLS. A test build sends to the push service stand-in alone
//! (`stand_in`). Nothing writes a subscription yet either
//! ([`subscriptions`]). Which hosts are push services, when a
//! notification is withheld, limits, retries and what follows a pairing's
//! end come with their own tickets.
mod news;
mod post;
mod sealed;
#[cfg(feature = "test-hooks")]
mod stand_in;
mod subscriptions;
mod text;
mod token;

pub(crate) use news::{Sighting, Standing};

use crate::browsers;
use climon2_platform::{clock, key_storage::KeyStore, randomness};
use news::{Event, Watch};
use post::{Carrier, Post};
use sealed::Drawn;
use std::{
    collections::BTreeMap,
    io,
    path::Path,
    sync::mpsc::{self, Receiver, Sender},
    thread,
    time::Duration,
};
use subscriptions::Subscription;
use token::{Key, Random};

/// The bytes of every request's body, whatever the notification says.
pub(crate) const BODY: usize = 2048;

/// The bits of 64 random ones that a session's number leaves out: it keeps
/// 53, the most a number of a page holds exactly.
const TAG_SPARE_BITS: u32 = 11;

/// What the thread that owns the monitor library holds of notifications:
/// it says how the sessions stand, and waits for nothing.
pub(crate) struct Notifier {
    watch: Watch,
    /// Where news goes to be sent. None when nothing is sent.
    news: Option<Sender<Event>>,
}

impl Notifier {
    /// One that tells nobody.
    pub(crate) fn silent() -> Self {
        Self {
            watch: Watch::default(),
            news: None,
        }
    }

    /// The monitor lists `sightings` now: what is news is sent.
    pub(crate) fn saw(&mut self, sightings: impl FnOnce() -> Vec<Sighting>) {
        let Some(news) = &self.news else {
            return;
        };
        for event in self.watch.saw(sightings()) {
            // The thread that sends ends only with the web monitor.
            let _ = news.send(event);
        }
    }
}

/// What makes and sends the requests, on a thread of its own.
struct Outbox {
    store: KeyStore,
    subscriptions: Vec<Subscription>,
    carrier: Box<dyn Carrier>,
    random: Random,
    /// The date, as the time since the Unix epoch.
    wall: fn() -> Duration,
    /// The home's notification key, once the first notification needed it.
    key: Option<Key>,
    /// The number that stands for each session in its notifications.
    tags: BTreeMap<String, u64>,
}

impl Outbox {
    /// The home's notification key, made if the home has none.
    fn key(&mut self) -> io::Result<&Key> {
        if self.key.is_none() {
            self.key = Some(Key::of(&self.store, self.random)?);
        }
        Ok(self.key.as_ref().expect("it was just made"))
    }

    /// The number that stands for `session` in its notifications: drawn
    /// at random when the session is first told of, so that it means
    /// nothing to anybody else, and the same for as long as this web
    /// monitor runs, so that a device can replace the session's older
    /// notification. It has 53 bits, so a page reads it as a number
    /// without losing any of it.
    fn tag(&mut self, session: &str) -> io::Result<u64> {
        if let Some(tag) = self.tags.get(session) {
            return Ok(*tag);
        }
        let mut drawn = [u8::default(); 8];
        (self.random)(&mut drawn)?;
        let tag = u64::from_be_bytes(drawn) >> TAG_SPARE_BITS;
        self.tags.insert(session.to_owned(), tag);
        Ok(tag)
    }

    /// The request that tells `to` of `event`, whose session `tag` stands
    /// for.
    fn post(&mut self, event: &Event, to: &Subscription, tag: u64) -> io::Result<Post> {
        let navigate = format!("{}/#notification={tag}", to.address);
        let tag = tag.to_string();
        let payload = text::payload(event.kind, &event.label, to.hide_names, &navigate, &tag);
        let mut drawn = Drawn {
            key: [u8::default(); sealed::PRIVATE],
            salt: [u8::default(); sealed::SALT],
        };
        (self.random)(&mut drawn.key)?;
        (self.random)(&mut drawn.salt)?;
        let body = sealed::sealed(payload.as_bytes(), BODY, &to.to, &drawn)
            .ok_or_else(|| io::Error::other("the notification could not be sealed"))?;
        let now = (self.wall)();
        let authorization = self.key()?.authorization(&to.endpoint.origin(), now);
        Ok(Post {
            endpoint: to.endpoint.clone(),
            authorization,
            body,
        })
    }

    /// Tells every subscribed browser of `event`. A request that cannot
    /// be made or sent, or that the push service refuses, is recorded
    /// without anything of the session, and is not tried again.
    fn tell(&mut self, event: &Event) {
        for to in self.subscriptions.clone() {
            let carried = self
                .tag(&event.session)
                .and_then(|tag| self.post(event, &to, tag))
                .and_then(|post| self.carrier.carry(&post));
            match carried {
                Ok(status) if (200..300).contains(&status) => {}
                Ok(status) => tracing::warn!(status, "notification refused by the push service"),
                Err(error) => tracing::warn!(%error, "notification not sent"),
            }
        }
    }

    /// Tells of each event that comes on `news`, until nothing more can.
    fn run(mut self, news: &Receiver<Event>) {
        for event in news {
            self.tell(&event);
        }
    }
}

/// What carries a request to a push service in this build, and what it
/// is called in the log. A shipped web monitor has none yet. A test build
/// has the push service stand-in, when the test names one.
fn carrier() -> Option<(Box<dyn Carrier>, &'static str)> {
    #[cfg(feature = "test-hooks")]
    if let Some(stand_in) = stand_in::StandIn::named() {
        return Some((Box::new(stand_in), "the push service stand-in"));
    }
    None
}

/// The subscriptions of the home whose `web` folder is `folder`, and its
/// key files.
fn subscribed(folder: &Path) -> io::Result<(KeyStore, Vec<Subscription>)> {
    let store = KeyStore::open(folder)?;
    let paired = browsers::read(folder)?;
    let subscriptions = subscriptions::read(&store, &paired)?;
    Ok((store, subscriptions))
}

/// Starts what sends the notifications of the home whose `web` folder is
/// `folder` through `carrier`, and gives what the monitor library's
/// thread tells it by. With no subscription nothing is started, and
/// nothing is ever sent. With subscriptions and no carrier nothing is
/// sent either, and the log says so once.
fn started(
    folder: &Path,
    carrier: Option<(Box<dyn Carrier>, &'static str)>,
    random: Random,
    wall: fn() -> Duration,
) -> io::Result<Notifier> {
    let (store, subscriptions) = match subscribed(folder) {
        Ok(subscribed) => subscribed,
        Err(error) => {
            tracing::warn!(%error, "notifications not sent");
            return Ok(Notifier::silent());
        }
    };
    if subscriptions.is_empty() {
        return Ok(Notifier::silent());
    }
    let browsers = subscriptions.len();
    let Some((carrier, through)) = carrier else {
        tracing::warn!(
            browsers,
            "notifications not sent: this build cannot reach a push service yet"
        );
        return Ok(Notifier::silent());
    };
    tracing::info!(browsers, through, "notifications on");
    let outbox = Outbox {
        store,
        subscriptions,
        carrier,
        random,
        wall,
        key: None,
        tags: BTreeMap::new(),
    };
    let (news, events) = mpsc::channel();
    let dispatch = tracing::dispatcher::get_default(Clone::clone);
    let run = move || tracing::dispatcher::with_default(&dispatch, || outbox.run(&events));
    thread::Builder::new()
        .name("notifications".into())
        .spawn(run)?;
    Ok(Notifier {
        watch: Watch::default(),
        news: Some(news),
    })
}

/// Starts the notifications of the home whose `web` folder is `folder`,
/// when the setting `web.notifications.enabled` `allowed` them. When it
/// did not, nothing is read, made or sent.
pub(crate) fn start(folder: &Path, allowed: bool) -> io::Result<Notifier> {
    if !allowed {
        return Ok(Notifier::silent());
    }
    started(folder, carrier(), randomness::fill, clock::wall)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{key_files, push::text::Kind};
    use climon2_test_term::give_up;
    use sealed::tests::{b64, opened};
    use serde_json::{Value, json};
    use std::sync::{Arc, Mutex};
    use subscriptions::tests::{ENDPOINT, HERE, entry, file, paired};

    /// A carrier that keeps what it is given and answers with one status,
    /// or fails when it has none.
    #[derive(Clone)]
    struct Kept {
        posts: Arc<Mutex<Vec<Post>>>,
        status: Option<u16>,
    }

    impl Kept {
        fn answering(status: Option<u16>) -> Self {
            let posts = Arc::default();
            Self { posts, status }
        }

        fn carrier(&self) -> Option<(Box<dyn Carrier>, &'static str)> {
            Some((Box::new(self.clone()), "a test"))
        }

        fn posts(&self) -> Vec<Post> {
            self.posts.lock().unwrap().clone()
        }

        /// The posts, once there are `count` of them.
        fn awaited(&self, count: usize) -> Vec<Post> {
            give_up::wait_for("the notifications to be sent", || {
                Some(self.posts()).filter(|posts| posts.len() >= count)
            })
        }
    }

    impl Carrier for Kept {
        fn carry(&mut self, post: &Post) -> io::Result<u16> {
            self.posts.lock().unwrap().push(post.clone());
            self.status.ok_or_else(|| io::Error::other("unreachable"))
        }
    }

    const NOW: Duration = Duration::from_secs(1_800_000_000);

    fn wall() -> Duration {
        NOW
    }

    /// A `web` folder with a browser paired at [`HERE`] and the
    /// subscriptions `entries`.
    fn home(entries: &[Value]) -> (tempfile::TempDir, std::path::PathBuf) {
        let folder = tempfile::tempdir().unwrap();
        let web = folder.path().join("web");
        let store = KeyStore::open(&web).unwrap();
        browsers::add(&web, &paired(HERE).browser, Duration::from_secs(5)).unwrap();
        store.store(subscriptions::FILE, &file(entries)).unwrap();
        (folder, web)
    }

    fn sighting(session: &str, standing: Standing, label: &str) -> Sighting {
        Sighting {
            session: session.to_owned(),
            standing,
            label: label.to_owned(),
        }
    }

    /// What the browser reads in `post`: the payload.
    fn read(post: &Post) -> Value {
        let (clear, _) = opened(&post.body).expect("the browser opens it");
        serde_json::from_slice(&clear).unwrap()
    }

    /// The claims of `post`'s token, whose signature is its own key's.
    fn claims(post: &Post) -> Value {
        let rest = post.authorization.strip_prefix("vapid t=").unwrap();
        let (token, key) = rest.split_once(", k=").unwrap();
        assert!(token::tests::verifies(token, &b64(key)));
        serde_json::from_slice(&b64(token.split('.').nth(1).unwrap())).unwrap()
    }

    /// WPUSH-02, THR-17: each event is one request whose body the browser
    /// can open and whose size, address and headers are the same whatever
    /// the session and whatever happened.
    #[test]
    fn wpush_02_every_notification_is_one_size_and_only_its_browser_reads_it() {
        let (_folder, web) = home(&[entry(HERE)]);
        let kept = Kept::answering(Some(201));
        let mut notifier = started(&web, kept.carrier(), randomness::fill, wall).unwrap();
        assert!(!web.join(token::FILE).exists(), "no key before the first");
        let long = "x".repeat(4000);
        notifier.saw(|| {
            vec![
                sighting("a", Standing::NeedsAttention, "web \u{2022} npm run dev"),
                sighting("b", Standing::Unremarkable, "laptop: make"),
                sighting("c", Standing::Unremarkable, &long),
            ]
        });
        notifier.saw(|| {
            vec![
                sighting("a", Standing::Succeeded, "web \u{2022} npm run dev"),
                sighting("b", Standing::Failed, "laptop: make"),
                sighting("c", Standing::NeedsAttention, &long),
            ]
        });
        let posts = kept.awaited(4);
        assert_eq!(posts.len(), 4);
        key_files::assert_owner_only_file(&web.join(token::FILE));
        let told: Vec<Value> = posts.iter().map(read).collect();
        let said = |at: usize, member: &str| told[at]["notification"][member].as_str().unwrap();
        let expected = [
            ("web \u{2022} npm run dev", "Needs attention"),
            ("web \u{2022} npm run dev", "Succeeded"),
            ("laptop: make", "Failed"),
            (&format!("{}…", "x".repeat(99)), "Needs attention"),
        ];
        for (at, (title, body)) in expected.into_iter().enumerate() {
            assert_eq!((said(at, "title"), said(at, "body")), (title, body));
            assert_eq!(told[at]["web_push"], 8030);
            // A tap goes to the address the browser was paired at, with
            // the number that stands for the session.
            let tag = said(at, "tag");
            assert_eq!(said(at, "navigate"), format!("{HERE}/#notification={tag}"));
            assert!(tag.parse::<u64>().unwrap() < 1 << 53);
        }
        // One session keeps its number, and no two share one.
        assert_eq!(said(0, "tag"), said(1, "tag"));
        assert_ne!(said(0, "tag"), said(2, "tag"));
        assert_ne!(said(2, "tag"), said(3, "tag"));
        // Outside the sealed part every request is the same but for the
        // random bytes of its body: each has its own salt and key.
        let drawn: std::collections::BTreeSet<&[u8]> =
            posts.iter().map(|post| &post.body[..86]).collect();
        assert_eq!(drawn.len(), 4);
        for post in &posts {
            assert_eq!(post.body.len(), 2048);
            assert_eq!(post.body.len(), BODY);
            assert_eq!(post.endpoint, post::Endpoint::read(ENDPOINT).unwrap());
            assert_eq!(post.authorization, posts[0].authorization);
            let expected = json!({
                "aud": "https://push.example.net",
                "exp": NOW.as_secs() + 12 * 60 * 60,
                "sub": "https://github.com/jackgeek/climon2",
            });
            assert_eq!(claims(post), expected);
        }
    }

    /// N10: a browser that hides names gets the fixed words, in a request
    /// of the same size, and each subscribed browser gets its own.
    #[test]
    fn wpush_02_a_browser_that_hides_names_gets_fixed_words_of_the_same_size() {
        let mut hidden = entry(HERE);
        hidden["hide_names"] = json!(true);
        hidden["endpoint"] = json!("https://push.example.net/push/two");
        let (_folder, web) = home(&[entry(HERE), hidden]);
        let kept = Kept::answering(Some(201));
        let mut notifier = started(&web, kept.carrier(), randomness::fill, wall).unwrap();
        notifier.saw(|| vec![sighting("a", Standing::NeedsAttention, "secret-project")]);
        let posts = kept.awaited(2);
        assert_eq!(posts.len(), 2);
        let (named, fixed) = (read(&posts[0]), read(&posts[1]));
        assert_eq!(named["notification"]["title"], "secret-project");
        assert_eq!(fixed["notification"]["title"], "climon2");
        assert_eq!(fixed["notification"]["body"], "A session needs attention");
        assert_eq!(fixed["notification"]["tag"], named["notification"]["tag"]);
        assert_eq!(posts[0].body.len(), posts[1].body.len());
        assert_eq!(
            posts[1].endpoint,
            post::Endpoint::read("https://push.example.net/push/two").unwrap()
        );
        assert_ne!(
            posts[0].body[..86],
            posts[1].body[..86],
            "each has its own key and salt"
        );
    }

    /// N29: with no subscription nothing is told, and the home gets no
    /// key. The same when no browser of a subscription is paired, when
    /// the file is damaged, and when this build has no carrier.
    #[test]
    fn wpush_01_nothing_is_made_or_sent_without_a_subscription_or_a_carrier() {
        let unasked = || -> Vec<Sighting> { panic!("nobody is told") };
        let kept = Kept::answering(Some(201));
        let silent = |entries: &[Value], carrier| {
            let (folder, web) = home(entries);
            let mut notifier = started(&web, carrier, randomness::fill, wall).unwrap();
            notifier.saw(unasked);
            assert!(!web.join(token::FILE).exists());
            (folder, web)
        };
        silent(&[], kept.carrier());
        silent(&[entry("http://localhost:1")], kept.carrier());
        silent(&[entry(HERE)], None);
        let (_folder, web) = home(&[entry(HERE)]);
        std::fs::write(web.join(subscriptions::FILE), "{").unwrap();
        started(&web, kept.carrier(), randomness::fill, wall)
            .unwrap()
            .saw(unasked);
        std::fs::write(web.join("browsers.json"), "{").unwrap();
        std::fs::write(web.join(subscriptions::FILE), file(&[entry(HERE)])).unwrap();
        started(&web, kept.carrier(), randomness::fill, wall)
            .unwrap()
            .saw(unasked);
        Notifier::silent().saw(unasked);
        assert!(kept.posts().is_empty());
    }

    fn outbox(web: &Path, kept: &Kept, random: Random) -> Outbox {
        let (store, subscriptions) = subscribed(web).unwrap();
        Outbox {
            store,
            subscriptions,
            carrier: Box::new(kept.clone()),
            random,
            wall,
            key: None,
            tags: BTreeMap::new(),
        }
    }

    fn event(session: &str) -> Event {
        Event {
            session: session.to_owned(),
            kind: Kind::Failed,
            label: "make".to_owned(),
        }
    }

    /// A request that fails, or that the push service refuses, is not
    /// tried again and holds nothing back: the next browser and the next
    /// event are told.
    #[test]
    fn a_request_that_fails_holds_nothing_back() {
        let mut second = entry(HERE);
        second["endpoint"] = json!("https://push.example.net/push/two");
        let (_folder, web) = home(&[entry(HERE), second]);
        for status in [None, Some(410), Some(199), Some(300), Some(200), Some(299)] {
            let kept = Kept::answering(status);
            let mut outbox = outbox(&web, &kept, randomness::fill);
            outbox.tell(&event("a"));
            outbox.tell(&event("b"));
            assert_eq!(kept.posts().len(), 4, "{status:?}");
        }
    }

    /// Without random bytes nothing is sealed and nothing is sent: no
    /// request, no key and no number for the session.
    #[test]
    fn without_random_bytes_nothing_is_sent() {
        let (_folder, web) = home(&[entry(HERE)]);
        let kept = Kept::answering(Some(201));
        let mut outbox = outbox(&web, &kept, |_| Err(io::Error::other("no random bytes")));
        outbox.tell(&event("a"));
        assert!(kept.posts().is_empty());
        assert!(outbox.tags.is_empty());
        assert!(!web.join(token::FILE).exists());
        assert_eq!(outbox.tag("a").unwrap_err().to_string(), "no random bytes");
        // Random bytes that are no key seal nothing either.
        let mut outbox = self::outbox(&web, &kept, |_| Ok(()));
        let to = outbox.subscriptions[0].clone();
        let error = outbox.post(&event("a"), &to, 1).unwrap_err();
        assert_eq!(error.to_string(), "the notification could not be sealed");
        assert!(kept.posts().is_empty());
    }

    /// The number that stands for a session is the first 53 bits of the
    /// random bytes drawn for it, drawn once.
    #[test]
    fn a_sessions_number_is_53_random_bits_drawn_once() {
        let (_folder, web) = home(&[entry(HERE)]);
        let kept = Kept::answering(Some(201));
        let mut outbox = outbox(&web, &kept, token::tests::counted);
        assert_eq!(outbox.tag("a").unwrap(), 0x0102_0304_0506_0708 >> 11);
        outbox.random = |_| panic!("drawn once");
        assert_eq!(outbox.tag("a").unwrap(), 0x0102_0304_0506_0708 >> 11);
        assert_eq!(outbox.tags.len(), 1);
        // The largest is the largest number a page holds exactly.
        outbox.random = |bytes| {
            bytes.fill(0xff);
            Ok(())
        };
        assert_eq!(outbox.tag("b").unwrap(), 9_007_199_254_740_991);
    }

    /// C19: with the setting off nothing is read, so not even a damaged
    /// file is told of, and nobody is told anything.
    #[test]
    fn wpush_01_with_the_setting_off_nothing_is_read_or_sent() {
        let folder = tempfile::tempdir().unwrap();
        let missing = folder.path().join("web");
        let mut notifier = start(&missing, false).unwrap();
        notifier.saw(|| panic!("nobody is told"));
        assert!(!missing.exists(), "not even the folder is opened");
        // Allowed, the home is read: it holds no subscription.
        let (_folder, web) = home(&[]);
        start(&web, true).unwrap().saw(|| panic!("nobody is told"));
    }

    /// A build without `test-hooks` has no carrier at all, and a test
    /// build has none unless a test names the stand-in.
    #[test]
    fn no_carrier_unless_a_test_names_the_stand_in() {
        if std::env::var_os("CLIMON2_WEB_PUSH_STAND_IN").is_none() {
            assert!(carrier().is_none());
        }
    }
}
