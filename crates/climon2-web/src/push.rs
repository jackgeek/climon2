//! Notifications (spec #1300, Notifications; ADR 0020): the web monitor
//! tells a paired browser that subscribed of a session that needs
//! attention or has ended, by Web Push, while no web view need be open.
//!
//! Each notification is one declarative payload ([`text`]), sealed so
//! that only its browser can read it and padded so that every request's
//! body is [`BODY`] bytes ([`sealed`]). The request says nothing outside
//! the sealed part that tells one session from another, and asks the push
//! service to hold it for at most an hour ([`post`]). It is signed with
//! the home's notification key ([`token`]). A push service therefore
//! learns that this web monitor sent something to a device and when, and
//! nothing of the user's sessions (THR-17).
//!
//! A browser turns its own notifications on, over its signed-in
//! connection ([`Subscribers`]). Until the first one asks to, the web
//! monitor contacts nothing outside the machine and the home has no
//! notification key (THR-18).
//!
//! The thread that owns the monitor library says how the sessions stand
//! ([`Notifier::saw`], [`news`]), and the web monitor's loop says who is
//! subscribed. Neither waits for a push service: requests are made, sent
//! and recorded on a thread of their own (`outbox`).
//!
//! **What is not here yet.** A shipped web monitor has nothing that
//! carries a request to a push service: that needs TLS, which comes with
//! a later change. Until then it offers no notifications: no browser can
//! turn them on, no key is made and nothing is sent. It never sends one
//! without TLS. A test build offers them when a test names the push
//! service stand-in, and sends to that alone (`stand_in`). Which hosts
//! are push services, when a notification is withheld, limits, retries
//! and what follows a pairing's end come with their own tickets.
mod hosts;
mod news;
mod outbox;
mod post;
mod sealed;
#[cfg(feature = "test-hooks")]
mod stand_in;
mod subscribers;
mod subscriptions;
mod text;
mod token;

pub(crate) use hosts::Hosts;
pub(crate) use news::{Sighting, Standing};
pub(crate) use subscribers::{Refused, Subscribers};

use crate::browsers;
use climon2_platform::{clock, key_storage::KeyStore, randomness};
use news::Watch;
use outbox::{Outbox, Told};
use post::Carrier;
use std::{
    collections::BTreeMap,
    io,
    path::Path,
    sync::mpsc::{self, Sender},
    thread,
    time::Duration,
};
use subscriptions::Subscription;
use token::Random;

/// The bytes of every request's body, whatever the notification says.
pub(crate) const BODY: usize = 2048;

/// What the thread that owns the monitor library holds of notifications:
/// it says how the sessions stand, and waits for nothing.
pub(crate) struct Notifier {
    watch: Watch,
    /// Where news goes to be sent. None when nothing is sent.
    news: Option<Sender<Told>>,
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
            let _ = news.send(Told::News(event));
        }
    }
}

/// Notifications that are not offered because of `why`: nobody is told
/// anything, and no browser can turn them on.
fn none(why: impl ToString) -> (Notifier, Subscribers) {
    (Notifier::silent(), Subscribers::none(why))
}

/// Notifications that are not offered because this build has nothing that
/// carries them, which the log says when one of `browsers` had subscribed.
fn unreachable_for(browsers: usize) -> (Notifier, Subscribers) {
    if browsers > 0 {
        tracing::warn!(
            browsers,
            "notifications not sent: this build cannot reach a push service yet"
        );
    }
    none(subscribers::NO_CARRIER)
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

/// The key files of the home whose `web` folder is `folder`, its
/// subscriptions, and those of them whose browser is paired.
fn subscribed(folder: &Path) -> io::Result<(KeyStore, Vec<Subscription>, Vec<Subscription>)> {
    let store = KeyStore::open(folder)?;
    let paired = browsers::read(folder)?;
    let subscriptions = subscriptions::read(&store)?;
    let counting = subscriptions.iter().filter(|one| one.of(&paired));
    let counting = counting.cloned().collect();
    Ok((store, subscriptions, counting))
}

/// What the serving machine's terminal says of notifications when the
/// web monitor starts (resolution #927, item 33; resolution #1130, items
/// 14 and 16): how many of `counting`, the subscriptions of paired
/// browsers, there are, where notifications go by `hosts`, and each of
/// them that is not working because its push host is no longer known.
/// Each of those is one record too.
fn opening(hosts: &Hosts, counting: &[Subscription]) -> Vec<String> {
    let browsers = counting.len();
    let mut lines = vec![format!(
        "notifications: browsers that have them on: {browsers}. {}",
        hosts.said()
    )];
    let setting = hosts::SETTING;
    for one in counting {
        let (browser, host) = (one.browser.browser_id(), one.endpoint.host());
        if hosts.allow(host) {
            continue;
        }
        tracing::warn!(
            browser,
            host,
            setting,
            "notifications not working: the push host is not known"
        );
        lines.push(format!(
            "notifications of browser {browser} are not working: its push host {host} is not \
             known. To allow it, add it to {setting} and start c2 web again."
        ));
    }
    lines
}

/// Starts what sends the notifications of the home whose `web` folder is
/// `folder` through `carrier`, and gives what the monitor library's
/// thread tells it by and what the web monitor's loop subscribes
/// browsers by. With no carrier nothing is offered, started or sent, and
/// the log says so once when a browser had subscribed. The same when the
/// home's files cannot be read as they are.
fn started(
    folder: &Path,
    carrier: Option<(Box<dyn Carrier>, &'static str)>,
    random: Random,
    wall: fn() -> Duration,
    hosts: Hosts,
) -> io::Result<(Notifier, Subscribers)> {
    let (store, subscriptions, counting) = match subscribed(folder) {
        Ok(subscribed) => subscribed,
        Err(error) => {
            tracing::warn!(%error, "notifications not offered");
            return Ok(none(error));
        }
    };
    let Some((carrier, through)) = carrier else {
        return Ok(unreachable_for(counting.len()));
    };
    tracing::info!(browsers = counting.len(), through, "notifications offered");
    let outbox = Outbox {
        store: KeyStore::open(folder)?,
        subscriptions: subscriptions.clone(),
        carrier,
        random,
        wall,
        key: None,
        tags: BTreeMap::new(),
        hosts: hosts.clone(),
    };
    let (news, told) = mpsc::channel();
    let dispatch = tracing::dispatcher::get_default(Clone::clone);
    let run = move || tracing::dispatcher::with_default(&dispatch, || outbox.run(&told));
    thread::Builder::new()
        .name("notifications".into())
        .spawn(run)?;
    let said = opening(&hosts, &counting);
    let mut subscribers = Subscribers::offered(store, random, subscriptions, news.clone(), hosts);
    subscribers.say(said);
    let notifier = Notifier {
        watch: Watch::default(),
        news: Some(news),
    };
    Ok((notifier, subscribers))
}

/// Starts the notifications of the home whose `web` folder is `folder`,
/// when the setting `web.notifications.enabled` `allowed` them. When it
/// did not, nothing is read, made, offered or sent.
pub(crate) fn start(
    folder: &Path,
    allowed: bool,
    hosts: Hosts,
) -> io::Result<(Notifier, Subscribers)> {
    if !allowed {
        return Ok(none(subscribers::TURNED_OFF));
    }
    started(folder, carrier(), randomness::fill, clock::wall, hosts)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::key_files;
    use climon2_test_term::give_up;
    use post::Post;
    use sealed::tests::{BROWSER_AUTH, BROWSER_PUBLIC, b64, opened};
    use serde_json::{Value, json};
    use std::sync::{Arc, Mutex};
    use subscriptions::tests::{ENDPOINT, HERE, entry, file, paired};

    /// The address and the keys of a subscription that a test gives.
    pub(crate) const SUBSCRIPTION: [&str; 3] = [ENDPOINT, BROWSER_PUBLIC, BROWSER_AUTH];
    pub(crate) const KEY_FILE: &str = token::FILE;
    pub(crate) const SUBSCRIPTIONS_FILE: &str = subscriptions::FILE;

    /// A carrier that keeps what it is given and answers with one status,
    /// or fails when it has none.
    #[derive(Clone)]
    pub(crate) struct Kept {
        posts: Arc<Mutex<Vec<Post>>>,
        status: Option<u16>,
    }

    impl Kept {
        pub(crate) fn answering(status: Option<u16>) -> Self {
            let posts = Arc::default();
            Self { posts, status }
        }

        pub(crate) fn carrier(&self) -> Option<(Box<dyn Carrier>, &'static str)> {
            Some((Box::new(self.clone()), "a test"))
        }

        pub(crate) fn posts(&self) -> Vec<Post> {
            self.posts.lock().unwrap().clone()
        }

        /// The posts, once there are `count` of them.
        pub(crate) fn awaited(&self, count: usize) -> Vec<Post> {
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

    /// The rule of these tests: the known push hosts, and the host that
    /// the subscriptions of the tests name, listed.
    pub(crate) fn hosts() -> Hosts {
        hosts::tests::listing(&["push.example.net"])
    }

    pub(crate) const NOW: Duration = Duration::from_secs(1_800_000_000);

    pub(crate) fn wall() -> Duration {
        NOW
    }

    /// A `web` folder with a browser paired at [`HERE`] and the
    /// subscriptions `entries`, and no file of them when there are none.
    pub(crate) fn home(entries: &[Value]) -> (tempfile::TempDir, std::path::PathBuf) {
        let folder = tempfile::tempdir().unwrap();
        let web = folder.path().join("web");
        let store = KeyStore::open(&web).unwrap();
        browsers::add(&web, &paired(HERE).browser, Duration::from_secs(5)).unwrap();
        if !entries.is_empty() {
            store.store(subscriptions::FILE, &file(entries)).unwrap();
        }
        (folder, web)
    }

    pub(crate) fn sighting(session: &str, standing: Standing, label: &str) -> Sighting {
        Sighting {
            session: session.to_owned(),
            standing,
            label: label.to_owned(),
        }
    }

    /// What the browser reads in `post`: the payload.
    pub(crate) fn read(post: &Post) -> Value {
        let (clear, _) = opened(&post.body).expect("the browser opens it");
        serde_json::from_slice(&clear).unwrap()
    }

    /// The claims of `post`'s token, whose signature is its own key's.
    pub(crate) fn claims(post: &Post) -> Value {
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
        let (mut notifier, _subscribers) =
            started(&web, kept.carrier(), randomness::fill, wall, hosts()).unwrap();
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
        let (mut notifier, _subscribers) =
            started(&web, kept.carrier(), randomness::fill, wall, hosts()).unwrap();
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

    /// Notifications of the `web` folder `web`, offered through a carrier
    /// that keeps what it is given and answers that it took it: who is
    /// subscribed there, and the carrier.
    pub(crate) fn offered(web: &Path) -> (Subscribers, Kept) {
        let kept = Kept::answering(Some(201));
        let (_, subscribers) =
            started(web, kept.carrier(), randomness::fill, wall, hosts()).unwrap();
        (subscribers, kept)
    }

    /// WPUSH-01 (N4, N14, N21, N29): with browsers paired and events
    /// raised, nothing is sent and the home has no key until a browser
    /// turns notifications on. Asking for the key makes it, owner-only.
    /// Turning them on sends that browser one test notification, signed
    /// with that key, and from then on it is told of events. Turned off,
    /// it is told of none.
    #[test]
    fn wpush_01_nothing_is_sent_and_no_key_is_made_until_a_browser_turns_them_on() {
        let (_folder, web) = home(&[]);
        let browser = paired(HERE).browser;
        let kept = Kept::answering(Some(201));
        let (mut notifier, mut subscribers) =
            started(&web, kept.carrier(), randomness::fill, wall, hosts()).unwrap();
        assert!(subscribers.is_offered());
        notifier.saw(|| vec![sighting("a", Standing::NeedsAttention, "before")]);
        assert!(!web.join(token::FILE).exists(), "no key before the first");
        assert!(!web.join(subscriptions::FILE).exists());

        let key = subscribers.key().unwrap();
        key_files::assert_owner_only_file(&web.join(token::FILE));
        assert_eq!(subscribers.key().unwrap(), key, "one key for the home");
        let [endpoint, public, secret] = SUBSCRIPTION;
        let turned = subscribers.turn_on(&browser, endpoint, public, secret);
        assert_eq!(turned, Some(Ok(())));
        key_files::assert_owner_only_file(&web.join(subscriptions::FILE));
        let posts = kept.awaited(1);
        assert_eq!(posts.len(), 1, "the earlier event was told to nobody");
        let test = read(&posts[0]);
        assert_eq!(test["notification"]["title"], "climon2");
        assert_eq!(test["notification"]["body"], "Notifications are on");
        claims(&posts[0]);
        assert!(posts[0].authorization.ends_with(&format!(", k={key}")));

        notifier.saw(|| vec![sighting("b", Standing::NeedsAttention, "after")]);
        let posts = kept.awaited(2);
        assert_eq!(read(&posts[1])["notification"]["title"], "after");

        // Turned off, it is told of nothing: the next thing sent is the
        // test of turning them on again.
        assert_eq!(subscribers.turn_off(&browser), Ok(()));
        notifier.saw(|| vec![sighting("c", Standing::NeedsAttention, "while off")]);
        let turned = subscribers.turn_on(&browser, endpoint, public, secret);
        assert_eq!(turned, Some(Ok(())));
        let posts = kept.awaited(3);
        assert_eq!(posts.len(), 3);
        assert_eq!(
            read(&posts[2])["notification"]["body"],
            "Notifications are on"
        );
    }

    /// A subscription that the home held when the web monitor started is
    /// told of events from the start.
    #[test]
    fn a_subscription_the_home_held_is_told_from_the_start() {
        let (_folder, web) = home(&[entry(HERE)]);
        let kept = Kept::answering(Some(201));
        let (mut notifier, subscribers) =
            started(&web, kept.carrier(), randomness::fill, wall, hosts()).unwrap();
        assert!(subscribers.is_offered());
        notifier.saw(|| vec![sighting("a", Standing::NeedsAttention, "make")]);
        assert_eq!(kept.awaited(1).len(), 1);
    }

    /// N29, N33: where notifications are not offered nobody is told
    /// anything, no browser can turn them on and the home gets no key:
    /// in a build that has no carrier, and when the home's files are
    /// damaged. Each refusal says why.
    #[test]
    fn wpush_01_nothing_is_offered_made_or_sent_without_a_carrier_or_with_damaged_files() {
        let unasked = || -> Vec<Sighting> { panic!("nobody is told") };
        let kept = Kept::answering(Some(201));
        let browser = paired(HERE).browser;
        let refused = |web: &Path, carrier, why: &str| {
            let (mut notifier, mut subscribers) =
                started(web, carrier, randomness::fill, wall, hosts()).unwrap();
            notifier.saw(unasked);
            assert!(!subscribers.is_offered());
            let unavailable = Refused::Unavailable(why.to_owned());
            assert_eq!(subscribers.key(), Err(unavailable));
            let [endpoint, public, secret] = SUBSCRIPTION;
            let turned = subscribers.turn_on(&browser, endpoint, public, secret);
            assert!(matches!(turned, Some(Err(Refused::Unavailable(_)))));
            assert!(!web.join(token::FILE).exists());
        };
        let no_carrier = "This version of climon2 cannot send notifications yet.";
        let (_folder, web) = home(&[]);
        refused(&web, None, no_carrier);
        assert!(!web.join(subscriptions::FILE).exists());
        let (_folder, web) = home(&[entry(HERE)]);
        refused(&web, None, no_carrier);
        std::fs::write(web.join(subscriptions::FILE), "{").unwrap();
        let damaged = "subscriptions.json is damaged: no notification is sent";
        refused(&web, kept.carrier(), damaged);
        assert_eq!(std::fs::read(web.join(subscriptions::FILE)).unwrap(), b"{");
        std::fs::write(web.join("browsers.json"), "{").unwrap();
        std::fs::write(web.join(subscriptions::FILE), file(&[entry(HERE)])).unwrap();
        let damaged = "browsers.json is damaged: no browser was added or removed";
        refused(&web, kept.carrier(), damaged);
        Notifier::silent().saw(unasked);
        assert!(kept.posts().is_empty());
    }

    /// A build with no carrier says once, when it starts, that a browser
    /// which subscribed is sent nothing, and says nothing when none did.
    #[test]
    fn a_build_without_a_carrier_says_that_subscribed_browsers_are_sent_nothing() {
        use crate::log::tests::{Held, logged};
        let said = |entries: &[Value]| {
            let (_folder, web) = home(entries);
            let held = Held::with_room(usize::MAX);
            logged(&held, |_| {
                started(&web, None, randomness::fill, wall, hosts()).map(|_| ())
            })
            .unwrap();
            held.text()
        };
        assert_eq!(said(&[]), "");
        assert_eq!(said(&[entry("http://localhost:1")]), "", "not paired");
        let log = said(&[entry(HERE)]);
        assert_eq!(log.lines().count(), 1, "{log}");
        assert!(log.contains(" WARN "), "{log}");
        let record =
            "notifications not sent: this build cannot reach a push service yet browsers=1";
        assert!(log.trim_end().ends_with(record), "{log}");
        // With a carrier the start says how many browsers are subscribed.
        let (_folder, web) = home(&[entry(HERE), entry("http://localhost:1")]);
        let held = Held::with_room(usize::MAX);
        let kept = Kept::answering(Some(201));
        logged(&held, |_| {
            started(&web, kept.carrier(), randomness::fill, wall, hosts()).map(|_| ())
        })
        .unwrap();
        let log = held.text();
        assert_eq!(log.lines().count(), 1, "{log}");
        assert!(log.contains(" INFO "), "{log}");
        let record = "notifications offered browsers=1 through=\"a test\"";
        assert!(log.trim_end().ends_with(record), "{log}");
    }

    /// WPUSH-03 (N33; K14, K16): when it starts, the serving machine's
    /// terminal says how many browsers have notifications on and where
    /// notifications go: the companies and each listed host. A
    /// subscription of a paired browser whose push host is no longer
    /// known is kept, and named as not working with its host and the
    /// setting, on the terminal and in one record. Nothing else of its
    /// address is said.
    #[test]
    fn wpush_03_the_start_says_where_notifications_go_and_which_do_not_work() {
        use crate::log::tests::{Held, logged};
        let at = |address: &str, endpoint: &str| {
            let mut entry = entry(address);
            entry["endpoint"] = json!(endpoint);
            entry
        };
        let gone = at(HERE, "https://gone.example.org:8443/secret-path");
        let unpaired = at("http://localhost:1", "https://unpaired.example.org/a");
        let (_folder, web) = home(&[entry(HERE), gone, unpaired]);
        let held = Held::with_room(usize::MAX);
        let kept = Kept::answering(Some(201));
        let (mut notifier, mut subscribers) = logged(&held, |_| {
            started(&web, kept.carrier(), randomness::fill, wall, hosts())
        })
        .unwrap();
        let id = paired(HERE).browser.key.browser_id();
        let lines = [
            "notifications: browsers that have them on: 2. They go only to the push services \
             of Apple, Google, Microsoft and Mozilla and to the hosts that \
             web.notifications.extra_push_hosts lists: push.example.net."
                .to_owned(),
            format!(
                "notifications of browser {id} are not working: its push host gone.example.org \
                 is not known. To allow it, add it to web.notifications.extra_push_hosts and \
                 start c2 web again."
            ),
        ];
        assert_eq!(subscribers.lines(), lines);
        let log = held.text();
        let records: Vec<&str> = log.lines().collect();
        assert_eq!(records.len(), 2, "{log}");
        let record = format!(
            "notifications not working: the push host is not known browser=\"{id}\" \
             host=\"gone.example.org\" setting=\"web.notifications.extra_push_hosts\""
        );
        assert!(
            records[1].contains(" WARN ") && records[1].ends_with(&record),
            "{log}"
        );
        assert!(
            !log.contains("secret-path") && !log.contains("8443"),
            "{log}"
        );
        // It is kept, and sent nothing.
        let file = std::fs::read_to_string(web.join(subscriptions::FILE)).unwrap();
        assert!(file.contains("gone.example.org"), "{file}");
        notifier.saw(|| vec![sighting("a", Standing::NeedsAttention, "make")]);
        notifier.saw(|| vec![sighting("a", Standing::Failed, "make")]);
        let posts = kept.awaited(2);
        assert_eq!(posts.len(), 2);
        for post in posts {
            assert_eq!(post.endpoint, post::Endpoint::read(ENDPOINT).unwrap());
        }

        // With nothing listed and nobody subscribed it says so, and where
        // notifications would go.
        let (_folder, web) = home(&[]);
        let (_, mut subscribers) = started(
            &web,
            kept.carrier(),
            randomness::fill,
            wall,
            Hosts::default(),
        )
        .unwrap();
        let line = "notifications: browsers that have them on: 0. They go only to the push \
                    services of Apple, Google, Microsoft and Mozilla.";
        assert_eq!(subscribers.lines(), [line]);
        // Where nothing is offered, nothing is said.
        let (_, mut subscribers) = started(&web, None, randomness::fill, wall, hosts()).unwrap();
        assert!(subscribers.lines().is_empty());
    }

    /// C19: with the setting off nothing is read, so not even a damaged
    /// file is told of, nobody is told anything and nothing is offered.
    #[test]
    fn wpush_01_with_the_setting_off_nothing_is_read_offered_or_sent() {
        let folder = tempfile::tempdir().unwrap();
        let missing = folder.path().join("web");
        let (mut notifier, mut subscribers) = start(&missing, false, hosts()).unwrap();
        notifier.saw(|| panic!("nobody is told"));
        assert!(!subscribers.is_offered());
        let off = "Notifications are turned off on the serving machine.";
        let unavailable = || Refused::Unavailable(off.to_owned());
        let browser = paired(HERE).browser;
        assert_eq!(subscribers.key(), Err(unavailable()));
        let [endpoint, public, secret] = SUBSCRIPTION;
        let turned = subscribers.turn_on(&browser, endpoint, public, secret);
        assert_eq!(turned, Some(Err(unavailable())));
        // Not even a request that is no subscription's is looked at.
        let turned = subscribers.turn_on(&browser, "", "", "");
        assert_eq!(turned, Some(Err(unavailable())));
        assert_eq!(subscribers.turn_off(&browser), Err(unavailable()));
        assert_eq!(subscribers.hide_names(&browser, true), Err(unavailable()));
        assert!(!missing.exists(), "not even the folder is opened");
        // Allowed, the home is read: this build names no carrier here.
        let (_folder, web) = home(&[]);
        let (mut notifier, _) = start(&web, true, hosts()).unwrap();
        if std::env::var_os("CLIMON2_WEB_PUSH_STAND_IN").is_none() {
            notifier.saw(|| panic!("nobody is told"));
        }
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
