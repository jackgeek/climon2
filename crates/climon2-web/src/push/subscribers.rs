//! Who is subscribed, as the web monitor's loop holds it (resolution
//! #927, items 21 and 23): a paired browser turns its own notifications
//! on and off and chooses whether they name sessions, and nobody does
//! that for another browser. Every method here acts for the one browser
//! it is given, which is the browser of the signed-in connection that
//! asked.
//!
//! Each change is made to the home's file of subscriptions as it is at
//! that moment, under the lock of the file of paired browsers
//! ([`subscriptions::changed`]), before it counts, and is then told to the
//! thread that sends. A change that cannot be written is not made. A turn
//! waits for that lock only a moment ([`crate::lock::briefly`]).
//!
//! What follows a pairing is in [`pairing`]: its end, by whatever means,
//! ends its subscription, another browser's notifications can be turned
//! off and never on, the other browsers are told of a pairing, and a
//! browser is warned once before its pairing ends.
//!
//! The home's notification key is made here, the first time a browser
//! asks for it or turns notifications on. Until then the home has none.
//!
//! A subscription that a push service says is gone is deleted here
//! ([`Subscribers::settles`]; resolution #927, item 32). Only that its
//! browser had one is kept, with its choice of names, until the browser
//! subscribes again or turns notifications off.
//!
//! Where notifications are not offered nothing is read, made, written or
//! sent, and every request is refused with the reason: the setting
//! `web.notifications.enabled` is off, or the file of subscriptions or of
//! paired browsers is damaged.
use super::{
    hosts::{self, Hosts},
    outbox::Told,
    outcome::Sent,
    post::Endpoint,
    sealed::Receiver,
    stands::Stands,
    subscriptions::{self, Kept, Subscription},
    tags::Tags,
    token::{Key, Random},
    working::{Refusals, Working},
};
use crate::{browsers, lock, pairing::Browser, request::Addresses};
use climon2_platform::key_storage::KeyStore;
use std::sync::{
    Arc,
    mpsc::{Receiver as Gone, Sender},
};

mod pairing;

/// Why nothing is offered with the setting off.
pub(crate) const TURNED_OFF: &str = "Notifications are turned off on the serving machine.";
/// Why a browser without a subscription cannot choose what its
/// notifications say.
pub(crate) const NOT_ON: &str = "Notifications are not on in this browser.";

/// Why a request about notifications was not done.
#[derive(Debug, Eq, PartialEq)]
pub(crate) enum Refused {
    /// It cannot be done now, for this reason.
    Unavailable(String),
    /// The browser's push service is not one that is sent to.
    PushHost,
}

impl Refused {
    fn unavailable(why: impl ToString) -> Self {
        Self::Unavailable(why.to_string())
    }
}

/// Where the thread that sends is told things, and where it says which
/// subscriptions are gone.
pub(super) type Wires = (Arc<Sender<Told>>, Gone<Subscription>);

/// The subscriptions while notifications are offered.
struct Offered {
    store: KeyStore,
    random: Random,
    /// Every subscription of the file, in its order, and the browsers whose
    /// subscription ended.
    kept: Kept,
    /// Where the thread that sends is told who is subscribed.
    outbox: Arc<Sender<Told>>,
    /// The subscriptions that a push service said are gone.
    gone: Gone<Subscription>,
    /// The number that stands for each session in its notifications, as
    /// the thread that sends drew them. They are only read here.
    tags: Tags,
    /// How many notifications each browser was sent, as the thread that
    /// sends counted them. They are only read here.
    sent: Sent,
    /// The hosts a subscription may name.
    hosts: Hosts,
    /// What the serving machine's terminal is still to say.
    lines: Vec<String>,
    /// The push hosts that were refused, which `c2 web status` names.
    refused: Refusals,
    /// The addresses the web monitor is served at, as the thread that sends
    /// was told last.
    served: Addresses,
    /// The second of the date at which the pairings were last judged for
    /// the warning of their end.
    judged: Option<u64>,
}

impl Offered {
    /// Changes what is kept as `change` does, on the file as it is now:
    /// written first, and held from then on. What `change` made of it. When
    /// it cannot be read or written nothing changes.
    fn keep<T>(&mut self, change: impl FnOnce(&mut Kept) -> T) -> Result<T, Refused> {
        let changed = subscriptions::changed(&self.store, &mut lock::briefly(), change);
        let (made, kept) = changed.map_err(Refused::unavailable)?;
        self.kept = kept;
        Ok(made)
    }

    /// Tells the thread that sends who is subscribed now, and the one that
    /// is to get the test notification.
    fn tells(&self, test: Option<Subscription>) {
        let all = self.kept.held.clone();
        let test = test.map(Box::new);
        // The thread that sends ends only with the web monitor.
        let _ = self.outbox.send(Told::Subscribed { all, test });
    }

    /// The address `endpoint` that `browser` gave, when it is one that is
    /// sent to: an `https` address of a known push host or of a host the
    /// setting lists. Any other is refused, and the serving machine's
    /// record and terminal say which browser it was. They name the host
    /// and the setting that would allow it, and nothing else of the
    /// address. The host is remembered for `c2 web status`.
    fn sent_to(&mut self, browser: &Browser, endpoint: &str) -> Result<Endpoint, Refused> {
        let (id, name) = (browser.key.browser_id(), &browser.name);
        let Some(endpoint) = Endpoint::read(endpoint) else {
            tracing::warn!(
                browser = id,
                "notifications not turned on: the browser's push address is no https address of a host name with no port"
            );
            self.lines.push(format!(
                "notifications not turned on in {name} ({id}): its push address is not an https \
                 address of a host name with no port."
            ));
            return Err(Refused::PushHost);
        };
        let host = endpoint.host();
        if !self.hosts.allow(host) {
            let setting = hosts::SETTING;
            tracing::warn!(
                browser = id,
                host,
                setting,
                "notifications not turned on: the push host is not known"
            );
            self.lines.push(format!(
                "notifications not turned on in {name} ({id}): the push host {host} is not \
                 known. To allow it, add it to {setting} and start c2 web again."
            ));
            self.refused.refused(id, host);
            return Err(Refused::PushHost);
        }
        Ok(endpoint)
    }

    /// Subscribes `browser` at `endpoint` with the keys `to`. It is sent
    /// the test notification unless this is a `renewal`: a subscription
    /// that its page made again by itself, which no user asked for.
    fn subscribe(
        &mut self,
        browser: &Browser,
        (endpoint, to): (&str, Receiver),
        renewal: bool,
    ) -> Answer {
        let id = browser.key.browser_id();
        let endpoint = self.sent_to(browser, endpoint)?;
        // The home has its key before it has a subscription.
        Key::of(&self.store, self.random).map_err(Refused::unavailable)?;
        let subscription = self.keep(|kept| with(kept, browser, endpoint, to))?;
        let host = subscription.endpoint.host().to_owned();
        // One whose browser is paired no more was not kept, and is not sent
        // to.
        let kept = self.place(browser).map(|_| subscription);
        self.tells(if renewal { None } else { kept });
        tracing::info!(browser = id, host, "notifications turned on");
        Ok(())
    }

    /// Where the subscription of `browser` is among those held.
    fn place(&self, browser: &Browser) -> Option<usize> {
        place(&self.kept, browser)
    }

    /// The push service said that `gone` is gone: it is deleted, unless its
    /// browser has made another since. When that cannot be written the next
    /// notification finds it gone again.
    fn ends(&mut self, gone: &Subscription) {
        let browser = gone.browser.browser_id();
        match self.keep(|kept| kept.ends(gone)) {
            Ok(true) => {
                self.tells(None);
                tracing::info!(browser, "subscription gone and removed");
            }
            Ok(false) => {}
            Err(error) => {
                tracing::warn!(browser, ?error, "subscription gone and not removed");
            }
        }
    }
}

/// Where the subscription of `browser` is among those that `kept` holds.
fn place(kept: &Kept, browser: &Browser) -> Option<usize> {
    let same = |held: &Subscription| held.is_of(&browser.key, &browser.address);
    kept.held.iter().position(same)
}

/// Subscribes `browser` at `endpoint` with the keys `to` in `kept`, and
/// gives that subscription: it takes the place of the one the browser had,
/// also of one that ended, and keeps its choice of names and what its
/// browser was warned of.
fn with(kept: &mut Kept, browser: &Browser, endpoint: Endpoint, to: Receiver) -> Subscription {
    let place = place(kept, browser);
    let ended = kept.takes_ended(&browser.whose());
    let had = place.map(|place| &kept.held[place]);
    let subscription = Subscription {
        browser: browser.key,
        address: browser.address.clone(),
        endpoint,
        to,
        hide_names: had.map_or(ended == Some(true), |had| had.hide_names),
        warned: had.and_then(|had| had.warned),
    };
    match place {
        Some(place) => kept.held[place] = subscription.clone(),
        None => kept.held.push(subscription.clone()),
    }
    subscription
}

/// What a request came to.
type Answer = Result<(), Refused>;

/// Who is subscribed, or why notifications are not offered.
pub(crate) struct Subscribers(Result<Offered, String>);

impl Subscribers {
    /// Notifications are not offered, because of `why`.
    pub(crate) fn none(why: impl ToString) -> Self {
        Self(Err(why.to_string()))
    }

    /// Notifications are offered: `kept` is what the file in `store`
    /// holds, `outbox` is told of each change, and `gone` gives the
    /// subscriptions that are gone. `tags` are the numbers that the thread
    /// that sends draws for the sessions, and `sent` is its count of what
    /// each browser was sent.
    pub(super) fn offered(
        store: KeyStore,
        random: Random,
        kept: Kept,
        ((outbox, gone), (tags, sent)): (Wires, (Tags, Sent)),
        (hosts, served): (Hosts, Addresses),
    ) -> Self {
        Self(Ok(Offered {
            store,
            random,
            kept,
            outbox,
            gone,
            tags,
            sent,
            hosts,
            lines: Vec::new(),
            refused: Refusals::default(),
            served,
            judged: None,
        }))
    }

    /// How the notifications of `browser` stand. They are off where
    /// notifications are not offered.
    pub(crate) fn stands(&self, browser: &Browser) -> Stands {
        let Ok(offered) = &self.0 else {
            return Stands::Off;
        };
        Stands::of(&offered.kept, &offered.hosts, browser)
    }

    /// How many notifications the browser with the browser ID `browser`
    /// was sent since the web monitor started (resolution #1132, item 12).
    /// None where notifications are not offered.
    pub(crate) fn sent_to(&self, browser: &str) -> u64 {
        let offered = self.0.as_ref().ok();
        offered.map_or(0, |offered| offered.sent.to(browser))
    }

    /// Deletes each subscription that a push service said is gone since this
    /// was last asked.
    pub(crate) fn settles(&mut self) {
        let Ok(offered) = &mut self.0 else {
            return;
        };
        while let Ok(gone) = offered.gone.try_recv() {
            offered.ends(&gone);
        }
    }

    /// How notifications stand, as `c2 web status` says it: in how many
    /// of the browsers that are paired now they are on, which of those
    /// are not working, and the push hosts that were refused. While who
    /// is paired cannot be read, they are on in no browser: nothing is
    /// sent then.
    pub(crate) fn working(&self) -> Working {
        let offered = match &self.0 {
            Ok(offered) => offered,
            Err(why) => return Working::none(why),
        };
        let paired = browsers::read(offered.store.directory()).unwrap_or_default();
        let counting = offered.kept.held.iter().filter(|one| one.of(&paired));
        Working::of(&offered.hosts, counting, &offered.refused)
    }

    /// The session reference of the session whose notification carried
    /// `number`, which a page that a tap opened gives back (resolution
    /// #927, item 27). None for a number that stands for no session of
    /// this run of the web monitor, and where notifications are not
    /// offered. Whether that session is still there, and who may go to
    /// it, is judged where the sessions are.
    pub(crate) fn tapped(&self, number: u64) -> Option<String> {
        let offered = self.0.as_ref().ok()?;
        offered.tags.session(number)
    }

    /// What the serving machine's terminal is to say of notifications
    /// since this was last asked: each line once.
    pub(crate) fn lines(&mut self) -> Vec<String> {
        let offered = self.0.as_mut().ok();
        offered.map_or_else(Vec::new, |offered| std::mem::take(&mut offered.lines))
    }

    /// Has the serving machine's terminal say `lines`, where
    /// notifications are offered.
    pub(super) fn say(&mut self, lines: Vec<String>) {
        if let Ok(offered) = &mut self.0 {
            offered.lines.extend(lines);
        }
    }

    /// Whether a browser can turn notifications on here.
    pub(crate) fn is_offered(&self) -> bool {
        self.0.is_ok()
    }

    fn open(&mut self) -> Result<&mut Offered, Refused> {
        self.0.as_mut().map_err(Refused::unavailable)
    }

    /// The public half of the home's notification key, which a browser
    /// subscribes with. A home that has no key gets one made.
    pub(crate) fn key(&mut self) -> Result<String, Refused> {
        let offered = self.open()?;
        let key = Key::of(&offered.store, offered.random).map_err(Refused::unavailable)?;
        Ok(key.public())
    }

    /// Turns the notifications of `browser` on: they go to `endpoint`,
    /// sealed for `key` and `secret`. The subscription takes the place of
    /// the one the browser had, and keeps that one's choice of what its
    /// notifications say. The browser is then sent one test notification,
    /// unless this is a `renewal`: a subscription that its page made again
    /// by itself for one that its push service ended.
    /// None when `key` and `secret` are not a subscription's keys: nothing
    /// is changed then.
    pub(crate) fn turn_on(
        &mut self,
        browser: &Browser,
        (endpoint, key, secret): (&str, &str, &str),
        renewal: bool,
    ) -> Option<Answer> {
        let offered = match self.open() {
            Ok(offered) => offered,
            Err(refused) => return Some(Err(refused)),
        };
        let to = Receiver::read(key, secret)?;
        Some(offered.subscribe(browser, (endpoint, to), renewal))
    }

    /// Turns the notifications of `browser` off: its subscription goes.
    /// One that has none stays as it is.
    pub(crate) fn turn_off(&mut self, browser: &Browser) -> Answer {
        let offered = self.open()?;
        let whose = browser.whose();
        if !offered.keep(|kept| kept.forgets(&whose))? {
            return Ok(());
        }
        offered.tells(None);
        let browser = browser.key.browser_id();
        tracing::info!(browser, "notifications turned off");
        Ok(())
    }

    /// A command changed the home's files: holds the subscriptions that
    /// the file has now, and has the thread that sends take them and let
    /// go of the notification key it held. So what `c2 web revoke --all`
    /// removed is not written back by a later change, and no notification
    /// is signed with a key the home has no longer. While the file cannot
    /// be read nobody is subscribed, and notifications are offered no
    /// more, as at a start. Where they are not offered nothing is read.
    pub(crate) fn read_again(&mut self) {
        let Ok(offered) = &mut self.0 else {
            return;
        };
        // What is of a browser that is paired no more goes first.
        if let Err(error) = offered.keep(|_| ()) {
            tracing::debug!(?error, "the file of subscriptions is taken as it is");
        }
        let read = subscriptions::read(&offered.store);
        offered.kept = read.as_ref().map_or_else(|_| Kept::default(), Clone::clone);
        // The thread that sends ends only with the web monitor.
        let held = offered.kept.held.clone();
        let _ = offered.outbox.send(Told::Reread(held));
        if let Err(error) = read {
            tracing::warn!(%error, "notifications no longer offered");
            self.0 = Err(error.to_string());
        }
    }

    /// Chooses whether the notifications of `browser` say fixed words and
    /// no session's name. Only a browser whose notifications are on has
    /// the choice.
    pub(crate) fn hide_names(&mut self, browser: &Browser, hide: bool) -> Answer {
        let offered = self.open()?;
        let hides = |kept: &mut Kept| {
            let place = place(kept, browser)?;
            kept.held[place].hide_names = hide;
            Some(())
        };
        offered
            .keep(hides)?
            .ok_or_else(|| Refused::unavailable(NOT_ON))?;
        offered.tells(None);
        Ok(())
    }
}

#[cfg(test)]
impl Subscribers {
    /// Has `number` stand for `session`, as the thread that sends does
    /// when it first tells of that session.
    pub(crate) fn numbers(&self, session: &str, number: u64) {
        let offered = self.0.as_ref().expect("notifications are offered");
        offered.tags.of(session, || Ok(number)).unwrap();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        key::PublicKey,
        key_files,
        log::tests::{Held, logged},
        push::{
            hosts::tests::listing,
            sealed::tests::{BROWSER_AUTH, BROWSER_PUBLIC},
            subscriptions::tests::{ENDPOINT, HERE, entry, file, paired},
            token::{self, tests::store},
        },
    };
    use climon2_platform::{home_lock, randomness};
    use serde_json::{Value, json};
    use std::{
        fs, io,
        path::PathBuf,
        sync::mpsc::{self, Receiver as Told_},
    };

    pub(super) const THERE: &str = "https://c2.example.org";
    /// When the browsers of these tests were paired.
    const PAIRED: std::time::Duration = std::time::Duration::from_secs(5);
    pub(super) const OTHER: &str = "https://push.example.net/push/two";
    /// The hosts that the setting lists in these tests.
    const LISTED: [&str; 1] = ["push.example.net"];

    /// A home, who is subscribed in it as `entries` say, and what the
    /// thread that sends is told.
    pub(super) struct Home {
        _folder: tempfile::TempDir,
        pub(super) web: PathBuf,
        pub(super) subscribers: Subscribers,
        pub(super) told: Told_<Told>,
        /// Where the thread that sends says what is gone.
        gone: Sender<Subscription>,
        /// Where the thread that sends counts what each browser was sent.
        sent: Sent,
    }

    fn home_with(entries: &[Value], random: Random) -> Home {
        let (folder, store) = store();
        let web = store.directory().to_owned();
        for address in [HERE, THERE] {
            browsers::add(&web, &paired(address).browser, PAIRED).unwrap();
        }
        if !entries.is_empty() {
            store.store(subscriptions::FILE, &file(entries)).unwrap();
        }
        let held = subscriptions::read(&store).unwrap();
        let (outbox, told) = mpsc::channel();
        let (gone, ended) = mpsc::channel();
        let sent = Sent::default();
        Home {
            _folder: folder,
            web,
            subscribers: Subscribers::offered(
                store,
                random,
                held,
                ((Arc::new(outbox), ended), (Tags::default(), sent.clone())),
                (listing(&LISTED), Addresses::new(1, &[])),
            ),
            told,
            gone,
            sent,
        }
    }

    pub(super) fn home(entries: &[Value]) -> Home {
        home_with(entries, randomness::fill)
    }

    impl Home {
        /// The file of subscriptions. None without one.
        fn whole(&self) -> Option<Value> {
            let text = fs::read(self.web.join(subscriptions::FILE)).ok()?;
            Some(serde_json::from_slice(&text).unwrap())
        }

        /// The entries of the file of subscriptions, which holds nothing
        /// else. None without a file.
        pub(super) fn file(&self) -> Option<Value> {
            let file = self.whole()?;
            assert_eq!(file["version"], 1);
            assert_eq!(file.as_object().unwrap().len(), 2);
            Some(file["subscriptions"].clone())
        }

        fn has_key(&self) -> bool {
            self.web.join(token::FILE).exists()
        }

        /// What the thread that sends was told once and no more: the
        /// address each subscription is sent to with what it hides, and
        /// the address of the one to test.
        pub(super) fn told(&self) -> (Vec<(String, bool)>, Option<String>) {
            let Ok(Told::Subscribed { all, test }) = self.told.try_recv() else {
                panic!("the thread was not told who is subscribed");
            };
            assert!(self.told.try_recv().is_err(), "told once");
            let sent = |one: &Subscription| one.endpoint.text();
            let all = all.iter().map(|one| (sent(one), one.hide_names));
            (all.collect(), test.as_deref().map(sent))
        }

        pub(super) fn untold(&self) -> bool {
            self.told.try_recv().is_err()
        }

        fn on(&mut self, address: &str, endpoint: &str) -> Option<Answer> {
            let browser = paired(address).browser;
            self.subscribers
                .turn_on(&browser, (endpoint, BROWSER_PUBLIC, BROWSER_AUTH), false)
        }
    }

    pub(super) fn sent_to(address: &str, endpoint: &str, hide: bool) -> Value {
        let mut entry = entry(address);
        entry["endpoint"] = json!(endpoint);
        entry["hide_names"] = json!(hide);
        entry
    }

    fn unavailable(why: &str) -> Refused {
        Refused::Unavailable(why.to_owned())
    }

    /// N29: the home's key is made the first time a browser asks for it,
    /// owner-only, and is the same from then on. Without random bytes
    /// none is made, and the browser is told why.
    #[test]
    fn wpush_01_the_key_is_made_when_a_browser_first_asks_for_it() {
        let mut home = home(&[]);
        assert!(home.subscribers.is_offered());
        assert!(!home.has_key());
        let key = home.subscribers.key().unwrap();
        key_files::assert_owner_only_file(&home.web.join(token::FILE));
        // An uncompressed point of 65 bytes, as base64url.
        assert_eq!(key.len(), 87);
        assert!(key.starts_with('B'));
        assert_eq!(home.subscribers.key().unwrap(), key);
        assert!(home.untold());
        assert_eq!(home.file(), None);

        let mut dry = home_with(&[], |_| Err(io::Error::other("no random bytes")));
        assert_eq!(dry.subscribers.key(), Err(unavailable("no random bytes")));
        assert!(!dry.has_key());
        assert_eq!(
            dry.on(HERE, ENDPOINT),
            Some(Err(unavailable("no random bytes")))
        );
        assert!(!dry.has_key() && dry.untold());
        assert_eq!(dry.file(), None);
    }

    /// D12: what the thread that sends counted for a browser is read here,
    /// by that browser's ID. Where notifications are not offered nobody was
    /// sent any.
    #[test]
    fn what_a_browser_was_sent_is_read_as_the_thread_that_sends_counted_it() {
        use super::super::outcome::Outcome;
        let home = home(&[entry(HERE)]);
        let id = paired(HERE).browser.key.browser_id();
        assert_eq!(home.subscribers.sent_to(&id), 0);
        let all = subscriptions::read(&home.subscribers.0.as_ref().ok().unwrap().store);
        let to = all.unwrap().held[0].clone();
        home.sent.notes(&to, &Outcome::Accepted);
        home.sent.notes(&to, &Outcome::Refused);
        home.sent.notes(&to, &Outcome::Accepted);
        assert_eq!(home.subscribers.sent_to(&id), 2);
        assert_eq!(home.subscribers.sent_to("00000000"), 0);
        assert_eq!(Subscribers::none("off").sent_to(&id), 0);
    }

    /// WPUSH-06: a subscription that a page made again by itself is kept
    /// as any other, and nobody gets a test notification for it. The same
    /// browser is tested when its user turns notifications on.
    #[test]
    fn wpush_06_a_renewal_is_kept_and_is_sent_no_test_notification() {
        let mut home = home(&[]);
        let browser = paired(HERE).browser;
        let renewed = (ENDPOINT, BROWSER_PUBLIC, BROWSER_AUTH);
        let turned = home.subscribers.turn_on(&browser, renewed, true);
        assert_eq!(turned, Some(Ok(())));
        assert_eq!(home.file(), Some(json!([entry(HERE)])));
        assert_eq!(home.told(), (vec![(ENDPOINT.to_owned(), false)], None));
        assert_eq!(home.on(HERE, ENDPOINT), Some(Ok(())));
        assert_eq!(home.told().1, Some(ENDPOINT.to_owned()));
    }

    /// N21: a browser that turns notifications on has one subscription,
    /// written to the file before the thread that sends is told, and is
    /// the one to get the test notification. The home has its key by
    /// then. Each browser has its own, in the order they subscribed.
    #[test]
    fn wpush_01_turning_on_keeps_one_subscription_for_the_browser_and_tests_it() {
        let mut home = home(&[]);
        assert_eq!(home.on(HERE, ENDPOINT), Some(Ok(())));
        assert!(home.has_key(), "the key comes before the subscription");
        key_files::assert_owner_only_file(&home.web.join(subscriptions::FILE));
        assert_eq!(home.file(), Some(json!([entry(HERE)])));
        let one = (ENDPOINT.to_owned(), false);
        assert_eq!(home.told(), (vec![one.clone()], Some(ENDPOINT.to_owned())));

        assert_eq!(home.on(THERE, OTHER), Some(Ok(())));
        let both = json!([entry(HERE), sent_to(THERE, OTHER, false)]);
        assert_eq!(home.file(), Some(both));
        let two = (OTHER.to_owned(), false);
        assert_eq!(
            home.told(),
            (vec![one, two.clone()], Some(OTHER.to_owned()))
        );

        // The same browser again: its subscription is replaced in place.
        let newer = "https://push.example.net/push/three";
        assert_eq!(home.on(HERE, newer), Some(Ok(())));
        let both = json!([sent_to(HERE, newer, false), sent_to(THERE, OTHER, false)]);
        assert_eq!(home.file(), Some(both));
        let told = home.told();
        assert_eq!(told.0, [(newer.to_owned(), false), two]);
        assert_eq!(told.1.as_deref(), Some(newer));
    }

    /// WREV-02 (N29, C14): after a command removed the file of
    /// subscriptions, a web monitor that runs holds none, tells the
    /// thread that sends so, and writes none of them back with the next
    /// change. A file that cannot be read leaves nobody subscribed and
    /// nothing offered, and is left as it is. Where nothing is offered
    /// nothing is read or told.
    #[test]
    fn wrev_02_what_a_command_removed_is_held_no_more() {
        let mut home = home(&[entry(HERE), sent_to(THERE, OTHER, true)]);
        home.subscribers.read_again();
        let Ok(Told::Reread(all)) = home.told.try_recv() else {
            panic!("the thread was not told of the file");
        };
        assert_eq!(all.len(), 2, "the file is as it was");

        fs::remove_file(home.web.join(subscriptions::FILE)).unwrap();
        home.subscribers.read_again();
        let Ok(Told::Reread(all)) = home.told.try_recv() else {
            panic!("the thread was not told of the file");
        };
        assert!(all.is_empty() && home.untold());
        assert_eq!(home.on(THERE, ENDPOINT), Some(Ok(())));
        let only = json!([sent_to(THERE, ENDPOINT, false)]);
        assert_eq!(home.file(), Some(only), "what was removed stays gone");
        home.told();

        fs::write(home.web.join(subscriptions::FILE), "{").unwrap();
        let held = Held::with_room(usize::MAX);
        logged(&held, |_| home.subscribers.read_again());
        let Ok(Told::Reread(all)) = home.told.try_recv() else {
            panic!("the thread was not told of the file");
        };
        assert!(all.is_empty());
        let log = held.text();
        let record = "notifications no longer offered error=subscriptions.json is damaged: no \
                      notification is sent";
        assert!(
            log.contains(" WARN ") && log.trim_end().ends_with(record),
            "{log}"
        );
        assert!(!home.subscribers.is_offered());
        let damaged = unavailable("subscriptions.json is damaged: no notification is sent");
        assert_eq!(home.on(HERE, ENDPOINT), Some(Err(damaged)));
        let left = fs::read_to_string(home.web.join(subscriptions::FILE)).unwrap();
        assert_eq!(left, "{", "the damaged file is left as it is");
        home.subscribers.read_again();
        assert!(home.untold(), "nothing is offered, so nothing is read");
    }

    /// N23, LK7: a browser's notifications are on while it has a
    /// subscription, and hide session names when it chose so. A browser
    /// is its key at its address. Where notifications are not offered
    /// they are on for nobody.
    #[test]
    fn a_browser_has_notifications_on_while_it_is_subscribed() {
        let (here, there) = (paired(HERE).browser, paired(THERE).browser);
        let mut home = home(&[sent_to(THERE, OTHER, true)]);
        assert_eq!(home.subscribers.stands(&here), Stands::Off);
        assert_eq!(
            home.subscribers.stands(&there),
            Stands::On { hide_names: true }
        );
        assert_eq!(home.on(HERE, ENDPOINT), Some(Ok(())));
        assert_eq!(
            home.subscribers.stands(&here),
            Stands::On { hide_names: false }
        );
        assert_eq!(home.subscribers.hide_names(&here, true), Ok(()));
        assert_eq!(
            home.subscribers.stands(&here),
            Stands::On { hide_names: true }
        );
        assert_eq!(home.subscribers.hide_names(&there, false), Ok(()));
        assert_eq!(
            home.subscribers.stands(&there),
            Stands::On { hide_names: false }
        );
        assert_eq!(home.subscribers.turn_off(&here), Ok(()));
        assert_eq!(home.subscribers.stands(&here), Stands::Off);
        assert_eq!(
            home.subscribers.stands(&there),
            Stands::On { hide_names: false }
        );
        assert_eq!(Subscribers::none("off").stands(&there), Stands::Off);
    }

    /// WPUSH-06 (N32): a subscription that the push service says is gone is
    /// deleted, with its address and keys, and its browser is told that it
    /// ended, also by a web monitor that starts later. The browser's next one
    /// hides names as that one did. One that the browser made since is not
    /// what is gone, and nothing is written for it.
    #[test]
    fn wpush_06_a_subscription_that_is_gone_is_deleted_and_its_browser_told() {
        let (here, there) = (paired(HERE).browser, paired(THERE).browser);
        let hidden = sent_to(THERE, OTHER, true);
        let mut home = home(&[entry(HERE), hidden]);
        let all = subscriptions::read(&home.subscribers.0.as_ref().ok().unwrap().store);
        let gone = all.unwrap().held[1].clone();
        home.gone.send(gone.clone()).unwrap();
        let held = Held::with_room(usize::MAX);
        logged(&held, |_| home.subscribers.settles());
        let id = there.key.browser_id();
        let record = format!("subscription gone and removed browser=\"{id}\"");
        assert!(held.text().trim_end().ends_with(&record), "{}", held.text());
        let ended = json!({
            "browser": PublicKey::nobody().text(),
            "address": THERE,
            "hide_names": true,
        });
        let file = json!({ "version": 1, "subscriptions": [entry(HERE)], "ended": [ended] });
        assert_eq!(home.whole(), Some(file));
        assert_eq!(home.told(), (vec![(ENDPOINT.to_owned(), false)], None));
        assert_eq!(home.subscribers.stands(&there), Stands::Ended);
        assert_eq!(
            home.subscribers.stands(&here),
            Stands::On { hide_names: false }
        );
        home.subscribers.read_again();
        assert!(matches!(home.told.try_recv(), Ok(Told::Reread(all)) if all.len() == 1));
        assert_eq!(home.subscribers.stands(&there), Stands::Ended);

        let newer = "https://push.example.net/push/three";
        assert_eq!(home.on(THERE, newer), Some(Ok(())));
        assert_eq!(
            home.subscribers.stands(&there),
            Stands::On { hide_names: true }
        );
        let both = json!([entry(HERE), sent_to(THERE, newer, true)]);
        assert_eq!(home.file(), Some(both), "nothing says that it ended");
        home.told();
        home.gone.send(gone).unwrap();
        home.subscribers.settles();
        assert_eq!(
            home.subscribers.stands(&there),
            Stands::On { hide_names: true }
        );
        assert!(home.untold());
    }

    /// N32: a browser that turns notifications off after its subscription
    /// ended is not told any more that it did. While the file cannot be
    /// written the subscription is kept, which one record says.
    #[test]
    fn a_browser_whose_subscription_ended_can_turn_notifications_off() {
        let here = paired(HERE).browser;
        let mut home = home(&[entry(HERE)]);
        let store = &home.subscribers.0.as_ref().ok().unwrap().store;
        let gone = subscriptions::read(store).unwrap().held[0].clone();
        // Somebody else changes the files meanwhile, and does not let go.
        let alone = home_lock::wait(&browsers::lock(&home.web)).unwrap();
        home.gone.send(gone.clone()).unwrap();
        let held = Held::with_room(usize::MAX);
        logged(&held, |_| home.subscribers.settles());
        let log = held.text();
        assert!(log.contains(" WARN ") && log.contains("subscription gone and not removed"));
        assert_eq!(
            home.subscribers.stands(&here),
            Stands::On { hide_names: false }
        );
        assert!(home.untold());
        drop(alone);
        home.gone.send(gone).unwrap();
        home.subscribers.settles();
        assert_eq!(home.subscribers.stands(&here), Stands::Ended);
        assert_eq!(home.told(), (vec![], None));
        assert_eq!(home.subscribers.turn_off(&here), Ok(()));
        assert_eq!(home.subscribers.stands(&here), Stands::Off);
        assert_eq!(home.file(), Some(json!([])));
        home.told();
        assert_eq!(home.subscribers.turn_off(&here), Ok(()));
        assert!(home.untold(), "nothing was left to turn off");
        Subscribers::none("off").settles();
    }

    /// A subscription that takes another's place keeps what that one
    /// chose to hide.
    #[test]
    fn a_new_subscription_keeps_the_browsers_choice_to_hide_names() {
        let mut home = home(&[sent_to(HERE, ENDPOINT, true), sent_to(THERE, OTHER, false)]);
        assert_eq!(home.on(HERE, OTHER), Some(Ok(())));
        assert_eq!(home.on(THERE, ENDPOINT), Some(Ok(())));
        let both = json!([sent_to(HERE, OTHER, true), sent_to(THERE, ENDPOINT, false)]);
        assert_eq!(home.file(), Some(both));
    }

    /// What is no subscription changes nothing: keys that are not a
    /// subscription's are a violation, and an address that is not sent
    /// to is refused as the push host. Neither makes the home's key, is
    /// written or is told to the thread that sends. The record of the
    /// refusal names the browser and nothing of the address.
    #[test]
    fn wpush_01_what_is_no_subscription_is_not_kept_and_makes_no_key() {
        let mut home = home(&[]);
        let browser = paired(HERE).browser;
        let mut on = |endpoint: &str, key: &str, secret: &str| {
            home.subscribers
                .turn_on(&browser, (endpoint, key, secret), false)
        };
        assert_eq!(on(ENDPOINT, BROWSER_AUTH, BROWSER_AUTH), None);
        assert_eq!(on(ENDPOINT, BROWSER_PUBLIC, BROWSER_PUBLIC), None);
        assert_eq!(on(ENDPOINT, "", ""), None);
        // The keys are looked at first.
        assert_eq!(on("http://push.example.net/secret-path", "", ""), None);
        let held = Held::with_room(usize::MAX);
        for refused in [
            "http://push.example.net/secret-path",
            "https://Push.example.net/a",
            "",
        ] {
            let turned = logged(&held, |_| on(refused, BROWSER_PUBLIC, BROWSER_AUTH));
            assert_eq!(turned, Some(Err(Refused::PushHost)), "{refused}");
        }
        let log = held.text();
        assert_eq!(log.lines().count(), 3, "{log}");
        let id = PublicKey::nobody().browser_id();
        let record = format!(
            "notifications not turned on: the browser's push address is no https address of a \
             host name with no port browser=\"{id}\""
        );
        for line in log.lines() {
            assert!(line.contains(" WARN ") && line.ends_with(&record), "{log}");
        }
        // The terminal says it of each, and nothing of the address.
        let line = format!(
            "notifications not turned on in \"phone\" ({id}): its push address is not an https \
             address of a host name with no port."
        );
        assert_eq!(home.subscribers.lines(), [line.as_str(); 3]);
        assert!(home.subscribers.lines().is_empty(), "each line once");
        assert!(!home.has_key());
        assert_eq!(home.file(), None);
        assert!(home.untold());
    }

    /// WPUSH-09 (N27): the number that a tap gives back is read as the
    /// session it was drawn for, and as no other. A number that was never
    /// drawn is no session, and where notifications are not offered no
    /// number is.
    #[test]
    fn wpush_09_a_tapped_number_is_the_session_it_was_drawn_for_and_no_other() {
        let home = home(&[]);
        assert_eq!(home.subscribers.tapped(7), None);
        home.subscribers.numbers("0b7c", 7);
        home.subscribers.numbers("0b7d", 9_007_199_254_740_991);
        assert_eq!(home.subscribers.tapped(7).as_deref(), Some("0b7c"));
        let other = home.subscribers.tapped(9_007_199_254_740_991);
        assert_eq!(other.as_deref(), Some("0b7d"));
        for made_up in [0, 6, 8, u64::MAX] {
            assert_eq!(home.subscribers.tapped(made_up), None, "{made_up}");
        }
        assert!(home.untold(), "reading a number tells the sender nothing");
        assert!(!home.has_key(), "and makes no key");
        assert_eq!(Subscribers::none("off").tapped(7), None);
    }

    /// WPUSH-03 (N30; K7, K10-13): a subscription is taken only at a
    /// known push host or one the setting lists by its exact name. At any
    /// other, such as a name that only resembles a known one, a loopback
    /// or a private address, nothing is kept, made or told to the thread
    /// that sends. The answer says only that the push host is not one
    /// that is sent to. The serving machine's record and its terminal
    /// name the host and the setting that would allow it, and nothing
    /// else of the address.
    #[test]
    fn wpush_03_a_subscription_is_taken_only_at_a_known_or_listed_host() {
        let mut home = home(&[]);
        let id = PublicKey::nobody().browser_id();
        for (endpoint, host) in [
            ("https://push.example.org/secret-path", "push.example.org"),
            ("https://webpush.apple.com/secret-path", "webpush.apple.com"),
            ("https://push.apple.com/secret-path", "push.apple.com"),
            (
                "https://fcm.googleapis.com.example.org/secret-path",
                "fcm.googleapis.com.example.org",
            ),
            (
                "https://a.push.example.net/secret-path",
                "a.push.example.net",
            ),
            ("https://localhost/secret-path", "localhost"),
        ] {
            let held = Held::with_room(usize::MAX);
            let turned = logged(&held, |_| home.on(HERE, endpoint));
            assert_eq!(turned, Some(Err(Refused::PushHost)), "{endpoint}");
            assert!(!home.has_key(), "{endpoint}");
            assert_eq!(home.file(), None, "{endpoint}");
            assert!(home.untold(), "{endpoint}");
            let log = held.text();
            assert_eq!(log.lines().count(), 1, "{log}");
            let record = format!(
                "notifications not turned on: the push host is not known browser=\"{id}\" \
                 host=\"{host}\" setting=\"web.notifications.extra_push_hosts\""
            );
            assert!(
                log.contains(" WARN ") && log.trim_end().ends_with(&record),
                "{log}"
            );
            let line = format!(
                "notifications not turned on in \"phone\" ({id}): the push host {host} is not \
                 known. To allow it, add it to web.notifications.extra_push_hosts and start c2 \
                 web again."
            );
            assert_eq!(home.subscribers.lines(), [line], "{endpoint}");
            assert!(!log.contains("secret-path"), "{log}");
        }
        // Each is remembered for `c2 web status`, with nothing else of
        // its address.
        let standing = serde_json::to_value(home.subscribers.working()).unwrap();
        let at = |host: &str| json!({ "browser": id, "host": host });
        let refused = [
            "push.example.org",
            "webpush.apple.com",
            "push.apple.com",
            "fcm.googleapis.com.example.org",
            "a.push.example.net",
            "localhost",
        ];
        assert_eq!(standing["refused"], json!(refused.map(at)));
        assert_eq!(standing["on"], 0);
        assert!(!standing.to_string().contains("secret-path"));

        // What is no https address of a host name in the one form names
        // no host that could be listed: an address written as numbers,
        // one with a port, a dot at the end or a capital, and plain HTTP,
        // at a known push host as at any other. The serving machine says
        // which browser it was, and nothing of the address.
        for endpoint in [
            "https://127.0.0.1/secret-path",
            "https://192.168.1.5/secret-path",
            "https://10.0.0.1:8443/secret-path",
            "https://[::1]/secret-path",
            "https://fcm.googleapis.com:8443/secret-path",
            "https://fcm.googleapis.com:443/secret-path",
            "https://push.example.net:443/secret-path",
            "https://web.push.apple.com./secret-path",
            "https://push.example.net./secret-path",
            "https://Web.push.apple.com/secret-path",
            "https://PUSH.example.net/secret-path",
            "http://web.push.apple.com/secret-path",
            "http://push.example.net/secret-path",
        ] {
            let held = Held::with_room(usize::MAX);
            let turned = logged(&held, |_| home.on(HERE, endpoint));
            assert_eq!(turned, Some(Err(Refused::PushHost)), "{endpoint}");
            assert!(!home.has_key(), "{endpoint}");
            assert_eq!(home.file(), None, "{endpoint}");
            assert!(home.untold(), "{endpoint}");
            let log = held.text();
            assert_eq!(log.lines().count(), 1, "{log}");
            let record = format!(
                "notifications not turned on: the browser's push address is no https address \
                 of a host name with no port browser=\"{id}\""
            );
            assert!(
                log.contains(" WARN ") && log.trim_end().ends_with(&record),
                "{log}"
            );
            let line = format!(
                "notifications not turned on in \"phone\" ({id}): its push address is not an \
                 https address of a host name with no port."
            );
            assert_eq!(home.subscribers.lines(), [line], "{endpoint}");
        }
        let after = serde_json::to_value(home.subscribers.working()).unwrap();
        assert_eq!(after, standing, "none of them is a host to name");
        for endpoint in [
            "https://web.push.apple.com/a",
            "https://fcm.googleapis.com/fcm/send/a",
            "https://jmt17.google.com/fcm/send/a",
            "https://wns2-by3p.notify.windows.com/w/?token=a",
            "https://updates.push.services.mozilla.com/wpush/v2/a",
            "https://push.example.net/a",
        ] {
            assert_eq!(home.on(HERE, endpoint), Some(Ok(())), "{endpoint}");
            assert_eq!(home.told().1.as_deref(), Some(endpoint));
            assert!(home.subscribers.lines().is_empty(), "{endpoint}");
        }
    }

    /// WCMD-02 (C11, C12; K14): notifications are on in the browsers
    /// that are paired now and have a subscription. One whose push host
    /// is no longer known is not working, and is on again under a rule
    /// that lists its host. A subscription of a browser that is not
    /// paired counts for nothing, and neither does any while who is
    /// paired cannot be read. Where notifications are not offered, the
    /// reason is all there is.
    #[test]
    fn wcmd_02_notifications_are_on_in_the_paired_browsers_whose_host_is_known() {
        let gone = "https://gone.example.org/push/two";
        let entries = [
            entry(HERE),
            sent_to(THERE, gone, false),
            entry("http://localhost:1"),
        ];
        let mut home = home(&entries);
        let id = PublicKey::nobody().browser_id();
        browsers::remove(&home.web, &id, &mut || false).unwrap();
        let standing = |home: &Home| serde_json::to_value(home.subscribers.working()).unwrap();
        assert_eq!(standing(&home)["on"], 0, "nobody is paired");
        assert_eq!(standing(&home)["not_working"], json!([]));
        for address in [HERE, THERE] {
            browsers::add(
                &home.web,
                &paired(address).browser,
                std::time::Duration::from_secs(5),
            )
            .unwrap();
        }
        let expected = json!({
            "offered": true, "why": null, "on": 1,
            "not_working": [{ "browser": id, "host": "gone.example.org" }],
            "refused": [], "setting": "web.notifications.extra_push_hosts",
        });
        assert_eq!(standing(&home), expected);
        // Its host listed, it is on as the other is.
        let Ok(offered) = &mut home.subscribers.0 else {
            panic!("notifications are offered");
        };
        offered.hosts = listing(&["push.example.net", "gone.example.org"]);
        assert_eq!(standing(&home)["on"], 2);
        assert_eq!(standing(&home)["not_working"], json!([]));
        crate::key_files::owner_only_file_anew(home.web.join("browsers.json"), "{");
        assert_eq!(standing(&home)["on"], 0, "who is paired is not known");

        let none = Subscribers::none("Notifications are turned off on the serving machine.");
        let expected = json!({
            "offered": false, "why": "Notifications are turned off on the serving machine.",
            "on": 0, "not_working": [], "refused": [],
            "setting": "web.notifications.extra_push_hosts",
        });
        assert_eq!(serde_json::to_value(none.working()).unwrap(), expected);
    }

    /// Where notifications are not offered the terminal has nothing to
    /// say of them.
    #[test]
    fn where_nothing_is_offered_the_terminal_says_nothing() {
        let mut none = Subscribers::none("not offered");
        none.say(vec!["a line".to_owned()]);
        assert!(none.lines().is_empty());
        let mut home = home(&[]);
        home.subscribers.say(vec!["a line".to_owned()]);
        home.subscribers.say(vec!["another".to_owned()]);
        assert_eq!(home.subscribers.lines(), ["a line", "another"]);
        assert!(home.subscribers.lines().is_empty());
    }

    /// N23: a browser turns its own notifications off, and no other's.
    /// One that has none stays as it is, and nothing is written.
    #[test]
    fn wpush_01_turning_off_removes_the_browsers_own_subscription_alone() {
        let mut home = home(&[entry(HERE), sent_to(THERE, OTHER, true)]);
        let (here, there) = (paired(HERE).browser, paired(THERE).browser);
        assert_eq!(home.subscribers.turn_off(&here), Ok(()));
        assert_eq!(home.file(), Some(json!([sent_to(THERE, OTHER, true)])));
        assert_eq!(home.told(), (vec![(OTHER.to_owned(), true)], None));
        // Again: it has none. Nothing is written: a file that nothing can
        // be renamed over stays as it is.
        let file = home.web.join(subscriptions::FILE);
        let written = fs::metadata(&file).unwrap().modified().unwrap();
        assert_eq!(home.subscribers.turn_off(&here), Ok(()));
        assert!(home.untold());
        // The same address under another key is another browser.
        let mut other = there.clone();
        other.key = PublicKey::read(BROWSER_PUBLIC).unwrap();
        assert_eq!(home.subscribers.turn_off(&other), Ok(()));
        assert!(home.untold());
        assert_eq!(fs::metadata(&file).unwrap().modified().unwrap(), written);
        assert_eq!(home.file(), Some(json!([sent_to(THERE, OTHER, true)])));
        assert_eq!(home.subscribers.turn_off(&there), Ok(()));
        assert_eq!(home.file(), Some(json!([])));
        assert_eq!(home.told(), (Vec::new(), None));
        assert!(!home.has_key(), "turning off makes no key");
    }

    /// N10: a browser whose notifications are on chooses whether they
    /// name sessions, for itself alone. One whose notifications are off
    /// has no such choice.
    #[test]
    fn a_browser_chooses_what_its_own_notifications_say() {
        let mut home = home(&[entry(HERE), sent_to(THERE, OTHER, false)]);
        let (here, there) = (paired(HERE).browser, paired(THERE).browser);
        assert_eq!(home.subscribers.hide_names(&there, true), Ok(()));
        let both = json!([entry(HERE), sent_to(THERE, OTHER, true)]);
        assert_eq!(home.file(), Some(both));
        let told = vec![(ENDPOINT.to_owned(), false), (OTHER.to_owned(), true)];
        assert_eq!(home.told(), (told, None));
        assert_eq!(home.subscribers.hide_names(&there, false), Ok(()));
        let both = json!([entry(HERE), sent_to(THERE, OTHER, false)]);
        assert_eq!(home.file(), Some(both.clone()));
        home.told();

        assert_eq!(home.subscribers.turn_off(&here), Ok(()));
        home.told();
        let not_on = unavailable("Notifications are not on in this browser.");
        assert_eq!(home.subscribers.hide_names(&here, true), Err(not_on));
        assert!(home.untold());
        assert_eq!(home.file(), Some(json!([sent_to(THERE, OTHER, false)])));
    }

    /// A change that cannot be written is not made: the browser is told
    /// why, the thread that sends is told nothing, and who is subscribed
    /// stays as it was.
    #[test]
    fn a_change_that_cannot_be_written_is_not_made() {
        let mut home = home(&[entry(HERE)]);
        let here = paired(HERE).browser;
        // Somebody else changes the files meanwhile, and does not let go.
        let alone = home_lock::wait(&browsers::lock(&home.web)).unwrap();
        let refused = |answer: Answer| {
            let Err(Refused::Unavailable(why)) = answer else {
                panic!("{answer:?}");
            };
            assert!(!why.is_empty());
        };
        refused(home.on(THERE, OTHER).unwrap());
        refused(home.subscribers.hide_names(&here, true));
        refused(home.subscribers.turn_off(&here));
        assert!(home.untold());
        // What is held is what it was: the one subscription, unhidden.
        drop(alone);
        assert_eq!(home.file(), Some(json!([entry(HERE)])));
        assert_eq!(home.subscribers.hide_names(&here, false), Ok(()));
        assert_eq!(home.file(), Some(json!([entry(HERE)])));
    }

    /// Turning notifications on and off are each one record, with the
    /// browser's ID, and the push host when they are turned on.
    #[test]
    fn turning_on_and_off_are_each_one_record() {
        let mut home = home(&[]);
        let held = Held::with_room(usize::MAX);
        logged(&held, |_| {
            assert_eq!(home.on(HERE, "https://push.example.net/a/b"), Some(Ok(())));
            let here = paired(HERE).browser;
            assert_eq!(home.subscribers.turn_off(&here), Ok(()));
            assert_eq!(home.subscribers.turn_off(&here), Ok(()));
        });
        let log = held.text();
        let records: Vec<&str> = log.lines().collect();
        assert_eq!(records.len(), 2, "{log}");
        let id = PublicKey::nobody().browser_id();
        let on = format!("notifications turned on browser=\"{id}\" host=\"push.example.net\"");
        assert!(
            records[0].contains(" INFO ") && records[0].ends_with(&on),
            "{log}"
        );
        let off = format!("notifications turned off browser=\"{id}\"");
        assert!(
            records[1].contains(" INFO ") && records[1].ends_with(&off),
            "{log}"
        );
        assert!(!log.contains("/a/b"), "{log}");
    }

    /// Where notifications are not offered every request is refused with
    /// the reason, whatever it says.
    #[test]
    fn where_nothing_is_offered_every_request_is_refused_with_the_reason() {
        let mut none = Subscribers::none("why not");
        assert!(!none.is_offered());
        let here = paired(HERE).browser;
        assert_eq!(none.key(), Err(unavailable("why not")));
        let turned = none.turn_on(&here, (ENDPOINT, BROWSER_PUBLIC, BROWSER_AUTH), false);
        assert_eq!(turned, Some(Err(unavailable("why not"))));
        assert_eq!(
            none.turn_on(&here, ("", "", ""), false),
            Some(Err(unavailable("why not")))
        );
        assert_eq!(none.turn_off(&here), Err(unavailable("why not")));
        assert_eq!(none.hide_names(&here, false), Err(unavailable("why not")));
        assert_eq!(
            TURNED_OFF,
            "Notifications are turned off on the serving machine."
        );
    }
}
