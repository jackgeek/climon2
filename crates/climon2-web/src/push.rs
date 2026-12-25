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
//! A request leaves the machine by HTTPS alone, to a known push host or
//! one the user listed ([`hosts`], `https`). A test build reaches only the
//! push service stand-in that a test names, and no real push service
//! (`stand_in`).
//!
//! A notification names its session by a number alone ([`tags`]), which
//! a page that a tap opened gives back once it has signed in
//! ([`Subscribers::tapped`]). The notification itself proves nothing and
//! grants nothing (THR-16).
//!
//! A notification is sent only when nobody is looking ([`holding`]): who
//! looks is said by the thread that owns the monitor library, at every turn
//! ([`Notifier::turn`]).
//!
//! How many one browser is sent, and what is told again, is judged by the
//! [`lane`] of that browser; what is sent when, and how often it is tried, by
//! the [`queue`] of them all. What became of an event after it was told is
//! followed ([`past`]), so that one that was dealt with is not tried again.
//!
//! **What is not here yet.** What follows a pairing's end comes with its own
//! ticket.
mod composer;
mod holding;
mod hosts;
mod https;
mod lane;
mod news;
mod outbox;
mod outcome;
mod past;
mod post;
mod queue;
mod sealed;
#[cfg(feature = "test-hooks")]
mod stand_in;
mod subscribers;
mod subscriptions;
mod tags;
mod text;
mod token;

pub(crate) use holding::{Answered, Looking, Viewed};
pub(crate) use hosts::Hosts;
pub(crate) use https::LIMIT as SENT_WITHIN;
pub(crate) use lane::{AGAIN, MOST, WAITING_MOST};
pub(crate) use news::{Sighting, Standing};
pub(crate) use outbox::Clock;
pub(crate) use post::HOLD_SECONDS;
pub(crate) use queue::AT_ONCE;
pub(crate) use subscribers::{Refused, Stands, Subscribers};
pub(crate) use text::Kind;

use crate::{browsers, pairing::Whose, state};
use climon2_platform::{clock, key_storage::KeyStore, randomness};
use composer::Composer;
use holding::Holding;
use news::Watch;
use outbox::{Carriers, Links, Outbox, Sends, Told};
use past::Past;
use std::{
    fs, io,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Sender},
    },
    thread,
    time::Duration,
};
use subscriptions::{Kept, Subscription};
use tags::Tags;
use token::Random;

/// The bytes of every request's body, whatever the notification says.
pub(crate) const BODY: usize = 2048;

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

/// Notifications that are not offered because of `why`: nobody is told
/// anything, and no browser can turn them on.
fn none(why: impl ToString) -> (Notifier, Subscribers) {
    (Notifier::silent(), Subscribers::none(why))
}

/// What gives a carrier for each request to a push service in this build,
/// and what that is called in the log. A shipped web monitor's speak HTTPS to
/// the push host a subscription names. A test build's speak HTTPS to the push
/// service stand-in that a test names, and to nothing else.
fn carriers() -> (Carriers, &'static str) {
    #[cfg(feature = "test-hooks")]
    return stand_in::carriers();
    #[cfg(not(feature = "test-hooks"))]
    return (Box::new(|| Arc::new(https::Https::shipped())), "https");
}

/// What the web monitor gives its notifications.
pub(crate) struct Given {
    /// Where they may go.
    pub(crate) hosts: Hosts,
    /// How long an event is held while a web view is in front.
    pub(crate) hold: Duration,
    pub(crate) clock: Clock,
}

/// The key files of the home whose `web` folder is `folder`, what it keeps
/// of subscriptions, and those of them whose browser is paired.
fn subscribed(folder: &Path) -> io::Result<(KeyStore, Kept, Vec<Subscription>)> {
    let store = KeyStore::open(folder)?;
    let paired = browsers::read(folder)?;
    let kept = subscriptions::read(&store)?;
    let counting = kept.held.iter().filter(|one| one.of(&paired));
    let counting = counting.cloned().collect();
    Ok((store, kept, counting))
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
/// `folder` through `carriers`, and gives what the monitor library's
/// thread tells it by and what the web monitor's loop subscribes
/// browsers by. When the home's files cannot be read as they are, nothing
/// is offered, started or sent, and the log says why.
fn started(
    folder: &Path,
    (carriers, through): (Carriers, &'static str),
    random: Random,
    wall: fn() -> Duration,
    Given { hosts, hold, clock }: Given,
) -> io::Result<(Notifier, Subscribers)> {
    let (store, kept, counting) = match subscribed(folder) {
        Ok(subscribed) => subscribed,
        Err(error) => {
            tracing::warn!(%error, "notifications not offered");
            return Ok(none(error));
        }
    };
    tracing::info!(browsers = counting.len(), through, "notifications offered");
    let tags = Tags::default();
    let (news, told) = mpsc::channel();
    let (gone, ended) = mpsc::channel();
    let (news, wake) = (Arc::new(news), Arc::<AtomicBool>::default());
    let links = Links {
        told: Arc::downgrade(&news),
        gone,
        clock,
        wake: Arc::clone(&wake),
    };
    let outbox = Outbox {
        subscriptions: kept.held.clone(),
        carriers,
        composer: Composer {
            store: KeyStore::open(folder)?,
            random,
            wall,
            key: None,
            tags: tags.clone(),
        },
        hosts: hosts.clone(),
        links,
        sends: Sends::default(),
    };
    let dispatch = tracing::dispatcher::get_default(Clone::clone);
    let run = move || tracing::dispatcher::with_default(&dispatch, || outbox.run(&told));
    thread::Builder::new()
        .name("notifications".into())
        .spawn(run)?;
    let said = opening(&hosts, &counting);
    let told = ((Arc::clone(&news), ended), tags);
    let mut subscribers = Subscribers::offered(store, random, kept, told, hosts);
    subscribers.say(said);
    let telling = Telling {
        watch: Watch::default(),
        holding: Holding::new(hold),
        past: Past::default(),
        looked: Default::default(),
        news,
        wake,
    };
    Ok((Notifier(Some(telling)), subscribers))
}

/// Removes what the home whose `web` folder is `folder` keeps to send
/// notifications with: its file of subscriptions, and then its
/// notification key. Each removal stands for itself: one that fails does
/// not keep the other from being done. True when either was there. A web
/// monitor that runs holds both until it is told to read its files again
/// ([`Subscribers::read_again`]).
pub(crate) fn forget(folder: &Path) -> io::Result<bool> {
    let subscriptions = state::gone(fs::remove_file(folder.join(subscriptions::FILE)));
    let key = state::gone(fs::remove_file(folder.join(token::FILE)));
    Ok(subscriptions? | key?)
}

/// Starts the notifications of the home whose `web` folder is `folder`,
/// when the setting `web.notifications.enabled` `allowed` them. When it
/// did not, nothing is read, made, offered or sent.
pub(crate) fn start(
    folder: &Path,
    allowed: bool,
    given: Given,
) -> io::Result<(Notifier, Subscribers)> {
    if !allowed {
        return Ok(none(subscribers::TURNED_OFF));
    }
    started(folder, carriers(), randomness::fill, clock::wall, given)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::key_files;
    use climon2_test_term::give_up;
    use post::{Carrier, Post};
    use sealed::tests::{BROWSER_AUTH, BROWSER_PUBLIC, b64, opened};
    use serde_json::{Value, json};
    use std::sync::Mutex;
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

        /// Each request is carried by this.
        pub(super) fn carriers(&self) -> (Carriers, &'static str) {
            let kept = self.clone();
            (Box::new(move || Arc::new(kept.clone())), "a test")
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
        fn carry(&self, post: &Post) -> io::Result<u16> {
            self.posts.lock().unwrap().push(post.clone());
            self.status.ok_or_else(|| io::Error::other("unreachable"))
        }

        /// It never waits, so there is nothing to give up.
        fn cut(&self) {}
    }

    /// The rule of these tests: the known push hosts, and the host that
    /// the subscriptions of the tests name, listed.
    pub(crate) fn hosts() -> Hosts {
        hosts::tests::listing(&["push.example.net"])
    }

    pub(crate) const NOW: Duration = Duration::from_secs(1_800_000_000);

    /// How long an event is held in these tests while a web view is in
    /// front.
    const HOLD: Duration = Duration::from_secs(15);

    /// What these tests give notifications that may go to `hosts`: their clock
    /// stands still.
    pub(super) fn given(hosts: Hosts) -> Given {
        Given {
            hosts,
            hold: HOLD,
            clock: Arc::new(|| NOW),
        }
    }

    /// The monitor lists `sightings`, and nobody is looking: what is news is
    /// told at once.
    fn tells<const COUNT: usize>(notifier: &mut Notifier, sightings: [Sighting; COUNT]) {
        notifier.saw(NOW, || sightings.into());
        notifier.turn(NOW, Looking::default);
    }

    pub(crate) fn wall() -> Duration {
        NOW
    }

    /// The address of a second paired browser ([`pairs`]).
    pub(crate) const THERE: &str = "https://c2.example.org";

    /// Pairs a browser at `address` in the `web` folder `web`.
    pub(super) fn pairs(web: &Path, address: &str) {
        browsers::add(web, &paired(address).browser, Duration::from_secs(5)).unwrap();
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

    /// WREV-02 (N29, C14): the file of subscriptions and the notification
    /// key go, each whether or not the other is there, and it is said
    /// whether anything went. What cannot be removed is a failure, and
    /// the other is removed all the same.
    #[test]
    fn wrev_02_the_subscriptions_and_the_key_are_removed() {
        let (_folder, web) = home(&[entry(HERE)]);
        let (subscriptions, key) = (web.join(subscriptions::FILE), web.join(token::FILE));
        let keyed = || std::fs::write(&key, [7; 32]).unwrap();
        keyed();
        assert!(forget(&web).unwrap());
        assert!(!subscriptions.exists() && !key.exists());
        assert!(!forget(&web).unwrap(), "nothing was there");
        keyed();
        assert!(forget(&web).unwrap(), "the key alone");
        assert!(!key.exists());
        std::fs::write(&subscriptions, "{").unwrap();
        assert!(forget(&web).unwrap(), "a damaged file alone");
        assert!(!subscriptions.exists());
        assert!(!forget(&web.join("no such folder")).unwrap());

        // A folder is no file: it stays, and the other goes all the same.
        std::fs::create_dir(&subscriptions).unwrap();
        keyed();
        assert!(forget(&web).is_err());
        assert!(!key.exists());
        std::fs::remove_dir(&subscriptions).unwrap();
        std::fs::create_dir(&key).unwrap();
        std::fs::write(&subscriptions, "{").unwrap();
        assert!(forget(&web).is_err());
        assert!(!subscriptions.exists());
    }

    /// What is at `folder` and in it, at any depth, in order: each name
    /// below `folder`, and whether it is a file. The log of a run is named
    /// `web.log`, whatever its date and its process. Each file and each
    /// folder is judged as it is found: it is its user's alone. A socket
    /// is listed and not judged: what holds for it differs by platform,
    /// and the Web layer shows it.
    fn listed(folder: &std::path::Path, below: &str) -> Vec<(String, bool)> {
        let mut entries: Vec<_> = std::fs::read_dir(folder)
            .unwrap()
            .map(|entry| entry.unwrap())
            .collect();
        entries.sort_by_key(std::fs::DirEntry::file_name);
        let mut found = Vec::new();
        for entry in entries {
            let (path, kind) = (entry.path(), entry.file_type().unwrap());
            let name = entry.file_name().into_string().unwrap();
            let log = below == "logs/general/" && name.starts_with("web-");
            let name = if log { "web.log".to_owned() } else { name };
            let name = format!("{below}{name}");
            if kind.is_file() {
                key_files::assert_owner_only_file(&path);
            }
            if kind.is_dir() {
                key_files::assert_owner_only_folder(&path);
            }
            found.push((name.clone(), kind.is_file()));
            if kind.is_dir() {
                found.extend(listed(&path, &format!("{name}/")));
            }
        }
        found
    }

    /// WREV-07 (P1, P14; "owner-only files"): a web monitor that started,
    /// paired a browser, added a passkey, made its notification key, took
    /// a subscription, saved a preference and opened its log keeps each
    /// in a file that is its user's alone, in folders that are its user's
    /// alone, beside its locks and its state file, and its command socket
    /// is in such a folder. The home and the socket's folder are listed:
    /// what is there is exactly this, so a file that is kept later is
    /// judged here too.
    #[test]
    fn wrev_07_everything_a_web_monitor_keeps_is_its_users_alone() {
        use crate::{
            log,
            passkeys::{self, Passkeys},
            preferences::{Choice, tests::preferences_in},
            start::tests::{home, plain},
        };
        let home = home();
        let serving = plain(home.path());
        let web = home.path().join("web");
        let browser = paired(HERE).browser;
        browsers::add(&web, &browser, NOW).unwrap();
        let passkey = passkeys::tests::passkey(b"credential", "Key");
        let passkeys = Passkeys::of(&web, passkeys::tests::counted);
        passkeys.begin().unwrap();
        passkeys.add(passkey).unwrap();
        let kept = Kept::answering(Some(201));
        let (_notifier, mut subscribers) = started(
            &web,
            kept.carriers(),
            randomness::fill,
            wall,
            given(hosts()),
        )
        .unwrap();
        subscribers.key().unwrap();
        let [endpoint, key, secret] = SUBSCRIPTION;
        let turned_on = subscribers.turn_on(&browser, endpoint, key, secret);
        turned_on.expect("a subscription").expect("kept");
        let bell = Choice::of("bell", json!(true)).unwrap();
        preferences_in(home.path()).choose(bell).unwrap();
        let (_records, _log) = log::open(home.path(), None);

        let files = [
            "logs/general/web.log",
            "web-preferences.toml",
            "web/browsers.json",
            "web/browsers.lock",
            "web/notification.key",
            "web/passkeys.json",
            "web/passkeys.lock",
            "web/state.json",
            "web/subscriptions.json",
            "web/web.lock",
        ];
        let folders = ["logs", "logs/general", "web"];
        let mut expected: Vec<(String, bool)> = files
            .into_iter()
            .map(|file| (file.to_owned(), true))
            .chain(folders.into_iter().map(|folder| (folder.to_owned(), false)))
            .collect();
        expected.sort();
        let mut found = listed(home.path(), "");
        found.sort();
        assert_eq!(found, expected);

        // The command socket, alone in a folder that is its user's alone.
        let state = std::fs::read(web.join("state.json")).unwrap();
        let state: Value = serde_json::from_slice(&state).unwrap();
        let socket = std::path::PathBuf::from(state["socket"].as_str().unwrap());
        let runtime = socket.parent().unwrap();
        key_files::assert_owner_only_folder(runtime);
        assert_eq!(listed(runtime, ""), [("web.sock".to_owned(), false)]);
        drop(serving);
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
        let (mut notifier, _subscribers) = started(
            &web,
            kept.carriers(),
            randomness::fill,
            wall,
            given(hosts()),
        )
        .unwrap();
        assert!(!web.join(token::FILE).exists(), "no key before the first");
        let long = "x".repeat(4000);
        tells(
            &mut notifier,
            [
                sighting("a", Standing::NeedsAttention, "web \u{2022} npm run dev"),
                sighting("b", Standing::Unremarkable, "laptop: make"),
                sighting("c", Standing::Unremarkable, &long),
            ],
        );
        tells(
            &mut notifier,
            [
                sighting("a", Standing::Succeeded, "web \u{2022} npm run dev"),
                sighting("b", Standing::Failed, "laptop: make"),
                sighting("c", Standing::NeedsAttention, &long),
            ],
        );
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
        let mut hidden = entry(THERE);
        hidden["hide_names"] = json!(true);
        hidden["endpoint"] = json!("https://push.example.net/push/two");
        let (_folder, web) = home(&[entry(HERE), hidden]);
        pairs(&web, THERE);
        let kept = Kept::answering(Some(201));
        let (mut notifier, _subscribers) = started(
            &web,
            kept.carriers(),
            randomness::fill,
            wall,
            given(hosts()),
        )
        .unwrap();
        tells(
            &mut notifier,
            [sighting("a", Standing::NeedsAttention, "secret-project")],
        );
        let mut posts = kept.awaited(2);
        assert_eq!(posts.len(), 2);
        posts.sort_by_key(|post| post.endpoint.text().to_owned());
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
        (offered_by(web, &kept), kept)
    }

    /// Who is subscribed in the `web` folder `web`, whose notifications
    /// `kept` carries.
    pub(crate) fn offered_by(web: &Path, kept: &Kept) -> Subscribers {
        let offered = started(web, kept.carriers(), randomness::fill, wall, given(hosts()));
        offered.unwrap().1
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
        let (mut notifier, mut subscribers) = started(
            &web,
            kept.carriers(),
            randomness::fill,
            wall,
            given(hosts()),
        )
        .unwrap();
        assert!(subscribers.is_offered());
        tells(
            &mut notifier,
            [sighting("a", Standing::NeedsAttention, "before")],
        );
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

        tells(
            &mut notifier,
            [sighting("b", Standing::NeedsAttention, "after")],
        );
        let posts = kept.awaited(2);
        assert_eq!(read(&posts[1])["notification"]["title"], "after");

        // Turned off, it is told of nothing: the next thing sent is the
        // test of turning them on again.
        assert_eq!(subscribers.turn_off(&browser), Ok(()));
        tells(
            &mut notifier,
            [sighting("c", Standing::NeedsAttention, "while off")],
        );
        let turned = subscribers.turn_on(&browser, endpoint, public, secret);
        assert_eq!(turned, Some(Ok(())));
        let posts = kept.awaited(3);
        assert_eq!(posts.len(), 3);
        assert_eq!(
            read(&posts[2])["notification"]["body"],
            "Notifications are on"
        );
    }

    /// WPUSH-04 (N18): an event is judged by who looks at the end of the turn
    /// it was found in, and held for the time that the start was given. Who
    /// looks is asked only where notifications are offered.
    #[test]
    fn wpush_04_an_event_is_sent_when_nobody_looks_or_its_time_is_up() {
        let (_folder, web) = home(&[entry(HERE)]);
        let kept = Kept::answering(Some(201));
        let (mut notifier, _subscribers) = started(
            &web,
            kept.carriers(),
            randomness::fill,
            wall,
            given(hosts()),
        )
        .unwrap();
        let in_front = || Looking {
            in_front: true,
            ..Looking::default()
        };
        let finds = |notifier: &mut Notifier, now, session| {
            notifier.saw(now, || {
                vec![sighting(session, Standing::NeedsAttention, session)]
            });
        };
        // What is held of a session that left the list goes with it, so
        // nothing of the first is sent.
        finds(&mut notifier, NOW, "a");
        notifier.turn(NOW, in_front);
        finds(&mut notifier, NOW, "b");
        notifier.turn(NOW + HOLD - Duration::from_millis(1), in_front);
        notifier.turn(NOW + HOLD, in_front);
        finds(&mut notifier, NOW + HOLD, "c");
        notifier.turn(NOW + HOLD, Looking::default);
        let posts = kept.awaited(2);
        let titles = posts
            .iter()
            .map(|post| read(post)["notification"]["title"].clone());
        assert_eq!(titles.collect::<Vec<_>>(), ["b", "c"]);
        Notifier::silent().turn(NOW, || panic!("nothing is offered"));
    }

    /// A subscription that the home held when the web monitor started is
    /// told of events from the start.
    #[test]
    fn a_subscription_the_home_held_is_told_from_the_start() {
        let (_folder, web) = home(&[entry(HERE)]);
        let kept = Kept::answering(Some(201));
        let (mut notifier, subscribers) = started(
            &web,
            kept.carriers(),
            randomness::fill,
            wall,
            given(hosts()),
        )
        .unwrap();
        assert!(subscribers.is_offered());
        tells(
            &mut notifier,
            [sighting("a", Standing::NeedsAttention, "make")],
        );
        assert_eq!(kept.awaited(1).len(), 1);
    }

    /// N29: when the home's files are damaged nobody is told anything, no
    /// browser can turn notifications on and the home gets no key. Each
    /// refusal says why, and the files are left as they are.
    #[test]
    fn wpush_01_nothing_is_offered_made_or_sent_with_damaged_files() {
        let unasked = || -> Vec<Sighting> { panic!("nobody is told") };
        let kept = Kept::answering(Some(201));
        let browser = paired(HERE).browser;
        let refused = |web: &Path, why: &str| {
            let (mut notifier, mut subscribers) =
                started(web, kept.carriers(), randomness::fill, wall, given(hosts())).unwrap();
            notifier.saw(NOW, unasked);
            assert!(!subscribers.is_offered());
            let unavailable = Refused::Unavailable(why.to_owned());
            assert_eq!(subscribers.key(), Err(unavailable));
            let [endpoint, public, secret] = SUBSCRIPTION;
            let turned = subscribers.turn_on(&browser, endpoint, public, secret);
            assert!(matches!(turned, Some(Err(Refused::Unavailable(_)))));
            assert!(!web.join(token::FILE).exists());
            assert!(subscribers.lines().is_empty(), "nothing is said either");
        };
        let (_folder, web) = home(&[entry(HERE)]);
        std::fs::write(web.join(subscriptions::FILE), "{").unwrap();
        let damaged = "subscriptions.json is damaged: no notification is sent";
        refused(&web, damaged);
        assert_eq!(std::fs::read(web.join(subscriptions::FILE)).unwrap(), b"{");
        std::fs::write(web.join("browsers.json"), "{").unwrap();
        std::fs::write(web.join(subscriptions::FILE), file(&[entry(HERE)])).unwrap();
        let damaged = "browsers.json is damaged: no browser was added or removed";
        refused(&web, damaged);
        Notifier::silent().saw(NOW, unasked);
        assert!(kept.posts().is_empty());
    }

    /// The start is one record: how many paired browsers are subscribed,
    /// and what carries their notifications.
    #[test]
    fn the_start_records_how_many_paired_browsers_are_subscribed() {
        use crate::log::tests::{Held, logged};
        let (_folder, web) = home(&[entry(HERE), entry("http://localhost:1")]);
        let held = Held::with_room(usize::MAX);
        let kept = Kept::answering(Some(201));
        logged(&held, |_| {
            started(
                &web,
                kept.carriers(),
                randomness::fill,
                wall,
                given(hosts()),
            )
            .map(|_| ())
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
        let gone = at(THERE, "https://gone.example.org:8443/secret-path");
        let unpaired = at("http://localhost:1", "https://unpaired.example.org/a");
        let (_folder, web) = home(&[entry(HERE), gone, unpaired]);
        pairs(&web, THERE);
        let held = Held::with_room(usize::MAX);
        let kept = Kept::answering(Some(201));
        let (mut notifier, mut subscribers) = logged(&held, |_| {
            started(
                &web,
                kept.carriers(),
                randomness::fill,
                wall,
                given(hosts()),
            )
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
            !log.contains("secret-path") && !log.contains(":8443"),
            "{log}"
        );
        // It is kept, and sent nothing.
        let file = std::fs::read_to_string(web.join(subscriptions::FILE)).unwrap();
        assert!(file.contains("gone.example.org"), "{file}");
        tells(
            &mut notifier,
            [sighting("a", Standing::NeedsAttention, "make")],
        );
        tells(&mut notifier, [sighting("a", Standing::Failed, "make")]);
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
            kept.carriers(),
            randomness::fill,
            wall,
            given(Hosts::default()),
        )
        .unwrap();
        let line = "notifications: browsers that have them on: 0. They go only to the push \
                    services of Apple, Google, Microsoft and Mozilla.";
        assert_eq!(subscribers.lines(), [line]);
    }

    /// C19: with the setting off nothing is read, so not even a damaged
    /// file is told of, nobody is told anything and nothing is offered.
    #[test]
    fn wpush_01_with_the_setting_off_nothing_is_read_offered_or_sent() {
        let folder = tempfile::tempdir().unwrap();
        let missing = folder.path().join("web");
        let (mut notifier, mut subscribers) = start(&missing, false, given(hosts())).unwrap();
        notifier.saw(NOW, || panic!("nobody is told"));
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
        assert!(subscribers.lines().is_empty(), "and nothing is said");
        // Allowed, the home is read and notifications are offered.
        let (_folder, web) = home(&[]);
        let (_, subscribers) = start(&web, true, given(hosts())).unwrap();
        assert!(subscribers.is_offered());
    }

    /// WPUSH-05, WPUSH-06 (M33, M34, M36): the thread that sends is told what
    /// became of what it was told of, who looks, once for each change, and
    /// that the clock went on when it asked for that, each in the order the
    /// turn found it.
    #[test]
    fn the_thread_that_sends_is_told_what_is_over_and_who_looks() {
        let (news, told) = mpsc::channel();
        let wake = Arc::<AtomicBool>::default();
        let mut notifier = Notifier(Some(Telling {
            watch: Watch::default(),
            holding: Holding::new(HOLD),
            past: Past::default(),
            looked: Default::default(),
            news: Arc::new(news),
            wake: Arc::clone(&wake),
        }));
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
