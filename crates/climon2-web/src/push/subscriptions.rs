//! The subscriptions a web monitor holds (resolution #927, item 21): what
//! each paired browser gave so that it can be sent notifications. They
//! are in one owner-only file in the home's `web` folder, read and
//! written through the platform's key storage.
//!
//! A browser has at most one, for the address it was paired at. A
//! subscription counts only while its browser is paired at that address:
//! who is paired is asked each time one is to be used ([`Subscription::of`]).
//!
//! The file also holds the browsers whose subscription a push service said is
//! gone ([`Ended`]; resolution #927, item 32): not the subscription, which is
//! deleted, but that the browser had one and is to make another.
//!
//! The file is changed by the web monitor and by `c2 web edit` and `c2 web
//! revoke`, which work whether a web monitor runs or not. So whoever
//! changes it reads it, changes it and writes it back under the lock of the
//! file of paired browsers ([`changed`]), and no change of one is lost to
//! another's. Each change leaves only what is of a browser that file holds:
//! a subscription never outlives its pairing in a file that was changed
//! since (THR-18).
//!
//! A subscription also holds for which last use of its pairing the browser
//! was warned that the pairing ends ([`Subscription::warned`]; resolution
//! #927, item 13), so that a web monitor that starts again does not warn
//! twice.
//!
//! A file that is missing means that no browser subscribed. One that is
//! not a whole, valid file is damage: an error, never read as empty and
//! never repaired.
use super::{post::Endpoint, sealed::Receiver};
use crate::{
    browsers::{self, Paired},
    json,
    key::PublicKey,
    lock,
    pairing::Whose,
};
use climon2_platform::key_storage::KeyStore;
use serde_json::{Value, json};
use std::io;

/// The file of subscriptions.
pub(crate) const FILE: &str = "subscriptions.json";
/// The one version of the file so far.
const VERSION: u64 = 1;

/// One browser's subscription.
#[derive(Clone)]
pub(crate) struct Subscription {
    /// The key of its browser.
    pub(crate) browser: PublicKey,
    /// The address its browser was paired at, such as
    /// `http://localhost:7280`: where a tap on a notification goes.
    pub(crate) address: String,
    /// Where its notifications are sent.
    pub(crate) endpoint: Endpoint,
    /// The keys its notifications are sealed for.
    pub(crate) to: Receiver,
    /// Whether its notifications say fixed words and no session's name.
    pub(crate) hide_names: bool,
    /// The last use of its pairing, in seconds since the Unix epoch, for
    /// which its browser was warned that the pairing ends. None when it was
    /// never warned.
    pub(crate) warned: Option<u64>,
}

impl Subscription {
    /// Whether it is the one of the browser with the key `browser` that
    /// was paired at `address`.
    pub(crate) fn is_of(&self, browser: &PublicKey, address: &str) -> bool {
        (&self.browser, self.address.as_str()) == (browser, address)
    }

    /// Whether it is `other`, and not one that the same browser made since.
    pub(crate) fn is_same(&self, other: &Self) -> bool {
        self.whose() == other.whose() && self.endpoint == other.endpoint
    }

    /// The browser it is of.
    pub(crate) fn whose(&self) -> Whose {
        Whose::of(self.browser, &self.address)
    }

    /// Whether its browser is among `paired`, at the address it was
    /// paired at.
    pub(crate) fn of(&self, paired: &[Paired]) -> bool {
        let same = |paired: &Paired| self.is_of(&paired.browser.key, &paired.browser.address);
        paired.iter().any(same)
    }

    /// It as the file holds it.
    fn written(&self) -> Value {
        let (key, secret) = self.to.texts();
        let mut written = json!({
            "browser": self.browser.text(),
            "address": self.address,
            "endpoint": self.endpoint.text(),
            "key": key,
            "secret": secret,
            "hide_names": self.hide_names,
        });
        if let Some(warned) = self.warned {
            written["warned"] = warned.into();
        }
        written
    }
}

/// A browser whose subscription ended at its push service. It is told so,
/// and makes another when it is next open.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Ended {
    pub(crate) whose: Whose,
    /// Whether its notifications hid session names, as the next ones will.
    pub(crate) hide_names: bool,
}

impl Ended {
    /// That `subscription` ended.
    pub(crate) fn of(subscription: &Subscription) -> Self {
        Self {
            whose: subscription.whose(),
            hide_names: subscription.hide_names,
        }
    }

    /// It as the file holds it.
    fn written(&self) -> Value {
        let (browser, address) = self.whose.texts();
        json!({ "browser": browser, "address": address, "hide_names": self.hide_names })
    }

    fn read(entry: &Value) -> Option<Self> {
        let (browser, address) = browser(entry)?;
        Some(Self {
            whose: Whose::of(browser, &address),
            hide_names: hidden(entry)?,
        })
    }
}

/// Whether `entry` hides session names.
fn hidden(entry: &Value) -> Option<bool> {
    entry.get("hide_names").and_then(Value::as_bool)
}

/// The subscription `entry` holds.
fn subscription(entry: &Value) -> Option<Subscription> {
    let (browser, address) = browser(entry)?;
    let (endpoint, to) = sent(entry)?;
    Some(Subscription {
        browser,
        address,
        endpoint,
        to,
        hide_names: hidden(entry)?,
        warned: warned(entry)?,
    })
}

/// For which last use `entry` says its browser was warned: none when it
/// says nothing of it. None when what it says is no number.
fn warned(entry: &Value) -> Option<Option<u64>> {
    match entry.get("warned") {
        Some(_) => json::number(entry, "warned").map(Some),
        None => Some(None),
    }
}

/// The key of the browser `entry` is for, and the address it was paired
/// at.
fn browser(entry: &Value) -> Option<(PublicKey, String)> {
    let [browser, address] = json::texts(entry, ["browser", "address"])?;
    Some((PublicKey::read(browser)?, address.to_owned()))
}

/// Where the notifications of `entry` are sent and the keys they are
/// sealed for, named as the message that subscribes names them.
fn sent(entry: &Value) -> Option<(Endpoint, Receiver)> {
    let [endpoint, key, secret] = json::texts(entry, ["endpoint", "key", "secret"])?;
    Some((Endpoint::read(endpoint)?, Receiver::read(key, secret)?))
}

/// What the file holds: every subscription, and the browsers whose
/// subscription ended.
#[derive(Clone, Default)]
pub(crate) struct Kept {
    pub(crate) held: Vec<Subscription>,
    pub(crate) ended: Vec<Ended>,
}

impl Kept {
    /// Whether the subscription of `whose` ended at its push service.
    pub(crate) fn has_ended(&self, whose: &Whose) -> bool {
        self.ended.iter().any(|ended| ended.whose == *whose)
    }

    /// Takes out that the subscription of `whose` ended, if it did: whether
    /// its notifications hid session names.
    pub(crate) fn takes_ended(&mut self, whose: &Whose) -> Option<bool> {
        let place = self.ended.iter().position(|ended| ended.whose == *whose)?;
        Some(self.ended.remove(place).hide_names)
    }

    /// `gone` ended at its push service: only that is kept of it. Whether it
    /// was still held.
    pub(crate) fn ends(&mut self, gone: &Subscription) -> bool {
        let Some(place) = self.held.iter().position(|held| held.is_same(gone)) else {
            return false;
        };
        let ended = Ended::of(&self.held.remove(place));
        self.ended.push(ended);
        true
    }

    /// Keeps nothing of `whose`. Whether anything was kept.
    pub(crate) fn forgets(&mut self, whose: &Whose) -> bool {
        let held = self.held.len();
        self.held.retain(|held| held.whose() != *whose);
        self.takes_ended(whose).is_some() || self.held.len() < held
    }

    /// Keeps only what is of a browser among `paired`, at the address it
    /// was paired at.
    pub(crate) fn follows(&mut self, paired: &[Paired]) {
        let paired: Vec<Whose> = paired.iter().map(|one| one.browser.whose()).collect();
        self.held.retain(|held| paired.contains(&held.whose()));
        self.ended.retain(|ended| paired.contains(&ended.whose));
    }
}

/// What each entry of the list `entries` holds, by `read`.
fn each<T>(entries: &Value, read: fn(&Value) -> Option<T>) -> Option<Vec<T>> {
    entries.as_array()?.iter().map(read).collect()
}

/// What the file's `bytes` hold.
fn parsed(bytes: &[u8]) -> Option<Kept> {
    let file = json::object(bytes)?;
    let known = json::number(&file, "version") == Some(VERSION);
    let kept = Kept {
        held: each(file.get("subscriptions")?, subscription)?,
        ended: each(file.get("ended").unwrap_or(&json!([])), Ended::read)?,
    };
    known.then_some(kept)
}

/// The damage that a file which is not a whole, valid one is.
fn damaged() -> io::Error {
    let message = format!("{FILE} is damaged: no notification is sent");
    io::Error::new(io::ErrorKind::InvalidData, message)
}

/// Every subscription of the home whose key files `store` keeps, in the
/// file's order, whether or not its browser is still paired, and the browsers
/// whose subscription ended.
pub(crate) fn read(store: &KeyStore) -> io::Result<Kept> {
    let Some(bytes) = store.load(FILE)? else {
        return Ok(Kept::default());
    };
    parsed(&bytes).ok_or_else(damaged)
}

/// The file's content that holds `kept`.
fn text(kept: &Kept) -> String {
    let held: Vec<Value> = kept.held.iter().map(Subscription::written).collect();
    let ended: Vec<Value> = kept.ended.iter().map(Ended::written).collect();
    let mut file = json!({ "version": VERSION, "subscriptions": held });
    if !ended.is_empty() {
        file["ended"] = ended.into();
    }
    file.to_string()
}

/// Makes `kept` what the home whose key files `store` keeps has: the file is
/// replaced whole, owner-only.
pub(crate) fn write(store: &KeyStore, kept: &Kept) -> io::Result<()> {
    store.store(FILE, text(kept).as_bytes())
}

/// Who is paired in the home whose key files `store` keeps, and what it
/// keeps of subscriptions, as the two files are now.
fn held(store: &KeyStore) -> io::Result<(Vec<Paired>, Kept)> {
    Ok((browsers::read(store.directory())?, read(store)?))
}

/// Changes what the home whose key files `store` keeps of subscriptions as
/// `change` does, and gives what `change` made of it and what is kept from
/// now on.
///
/// - Only one process at a time is here: it holds the lock of the file of
///   paired browsers, which is waited for as `waits` says
///   ([`lock::had`]). Nothing is read or changed without it.
/// - What `change` is given is what the file holds now, so no change of
///   another process is lost.
/// - Whatever `change` did, nothing is kept of a browser that the file of
///   paired browsers does not hold at that moment.
/// - The file is written only when it would hold something else than
///   before. A file that cannot be read, of subscriptions or of paired
///   browsers, is a failure, and nothing is changed.
pub(crate) fn changed<T>(
    store: &KeyStore,
    waits: &mut dyn FnMut() -> bool,
    change: impl FnOnce(&mut Kept) -> T,
) -> io::Result<(T, Kept)> {
    let folder = store.directory();
    let _alone = lock::had(&browsers::lock(folder), waits)?;
    let (paired, were) = held(store)?;
    let mut kept = were.clone();
    let made = change(&mut kept);
    kept.follows(&paired);
    if text(&kept) != text(&were) {
        write(store, &kept)?;
    }
    Ok((made, kept))
}

/// What the home whose key files `store` keeps has of subscriptions as a
/// web monitor starts: what is of a browser that is paired no more is
/// deleted ([`changed`]). A home that keeps nothing of such a browser is
/// only read, so that a start leaves no lock in it.
pub(crate) fn started(store: &KeyStore, waits: &mut dyn FnMut() -> bool) -> io::Result<Kept> {
    let were = read(store)?;
    let mut kept = were.clone();
    kept.follows(&browsers::read(store.directory())?);
    if text(&kept) == text(&were) {
        return Ok(were);
    }
    changed(store, waits, |_| ()).map(|(_, kept)| kept)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::{
        pairing::Browser,
        push::{
            sealed::tests::{BROWSER_AUTH, BROWSER_PUBLIC},
            token::tests::store,
        },
        supplied::Supplied,
    };
    use climon2_platform::patience::Patience;
    use serde_json::json;

    pub(crate) const HERE: &str = "http://localhost:7280";
    pub(crate) const ENDPOINT: &str = "https://push.example.net/push/one";

    /// A browser paired at `address`.
    pub(crate) fn paired(address: &str) -> Paired {
        let browser = Browser {
            key: PublicKey::nobody(),
            name: Supplied::name("phone").unwrap(),
            address: address.to_owned(),
        };
        Paired::at(browser, 5)
    }

    /// The entry of the subscription of [`paired`]'s browser at `address`.
    pub(crate) fn entry(address: &str) -> Value {
        json!({
            "browser": PublicKey::nobody().text(),
            "address": address,
            "endpoint": ENDPOINT,
            "key": BROWSER_PUBLIC,
            "secret": BROWSER_AUTH,
            "hide_names": false,
        })
    }

    /// The subscriptions that `entries` are.
    pub(in crate::push) fn listed(entries: &[Value]) -> Vec<Subscription> {
        entries
            .iter()
            .map(|entry| subscription(entry).unwrap())
            .collect()
    }

    /// The subscription of [`paired`]'s browser at `address`, which is
    /// sent to `endpoint`.
    pub(crate) fn subscription_at(address: &str, endpoint: &str) -> Subscription {
        let mut entry = entry(address);
        entry["endpoint"] = json!(endpoint);
        subscription(&entry).expect("a subscription")
    }

    pub(crate) fn file(entries: &[Value]) -> Vec<u8> {
        json!({ "version": 1, "subscriptions": entries })
            .to_string()
            .into_bytes()
    }

    #[test]
    fn a_home_with_no_file_has_no_subscription() {
        let (_folder, store) = store();
        assert!(read(&store).unwrap().held.is_empty());
    }

    #[test]
    fn a_subscription_is_read_with_its_browser_address_keys_and_switch() {
        let (_folder, store) = store();
        let mut hidden = entry("https://c2.example.org");
        hidden["hide_names"] = json!(true);
        hidden["endpoint"] = json!("https://push.example.net/push/two");
        store.store(FILE, &file(&[entry(HERE), hidden])).unwrap();
        let read = read(&store).unwrap().held;
        assert_eq!(read.len(), 2);
        assert!(read[0].browser == PublicKey::nobody());
        assert_eq!(read[0].address, HERE);
        assert_eq!(read[0].endpoint, Endpoint::read(ENDPOINT).unwrap());
        assert!(!read[0].hide_names);
        assert_eq!(read[1].address, "https://c2.example.org");
        assert_eq!(read[1].endpoint.origin(), "https://push.example.net");
        assert!(read[1].hide_names);
    }

    /// A subscription counts only for a browser that is paired, at the
    /// address it was paired at.
    #[test]
    fn a_subscription_counts_only_for_its_browser_paired_at_its_address() {
        let (_folder, store) = store();
        store
            .store(FILE, &file(&[entry(HERE), entry("http://localhost:1")]))
            .unwrap();
        let read = read(&store).unwrap().held;
        assert_eq!(read.len(), 2, "kept, whoever is paired");
        assert!(!read[0].of(&[]));
        assert!(read[0].of(&[paired("http://localhost:1"), paired(HERE)]));
        assert!(!read[1].of(&[paired(HERE)]));
        assert!(read[1].of(&[paired("http://localhost:1")]));
        let mut other = paired(HERE);
        other.browser.key = PublicKey::read(BROWSER_PUBLIC).unwrap();
        assert!(!read[0].of(&[other.clone()]));
        assert!(read[0].is_of(&PublicKey::nobody(), HERE));
        assert!(!read[0].is_of(&other.browser.key, HERE));
        assert!(!read[0].is_of(&PublicKey::nobody(), "http://localhost:1"));
    }

    /// What is written is what was read: the file is replaced whole,
    /// owner-only, with every subscription as it was given.
    #[test]
    fn subscriptions_are_written_as_they_are_read() {
        let (_folder, store) = store();
        let mut hidden = entry("https://c2.example.org");
        hidden["hide_names"] = json!(true);
        hidden["endpoint"] = json!("https://push.example.net/push/two?a=b");
        let entries = [entry(HERE), hidden];
        store.store(FILE, &file(&entries)).unwrap();
        let held = read(&store).unwrap();
        std::fs::remove_file(store.directory().join(FILE)).unwrap();
        write(&store, &held).unwrap();
        crate::key_files::assert_owner_only_file(&store.directory().join(FILE));
        let written = std::fs::read(store.directory().join(FILE)).unwrap();
        let written: Value = serde_json::from_slice(&written).unwrap();
        assert_eq!(written, json!({ "version": 1, "subscriptions": entries }));
        let one = Kept {
            held: held.held[1..].to_vec(),
            ended: Vec::new(),
        };
        write(&store, &one).unwrap();
        let left = read(&store).unwrap().held;
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].address, "https://c2.example.org");
        write(&store, &Kept::default()).unwrap();
        assert!(read(&store).unwrap().held.is_empty());
    }

    /// Anything that is not a whole, valid file is damage, with every
    /// subscription in it.
    #[test]
    fn a_damaged_file_gives_no_subscription_and_an_error() {
        let (_folder, store) = store();
        let without = |member: &str| {
            let mut entry = entry(HERE);
            entry.as_object_mut().unwrap().remove(member);
            file(&[entry])
        };
        let with = |member: &str, value: Value| {
            let mut changed = entry(HERE);
            changed[member] = value;
            file(&[entry(HERE), changed])
        };
        let twice = r#"{"version":1,"subscriptions":[],"version":1}"#.to_owned();
        let damages = [
            b"{".to_vec(),
            b"[]".to_vec(),
            twice.into_bytes(),
            json!({ "version": 2, "subscriptions": [] })
                .to_string()
                .into_bytes(),
            json!({ "subscriptions": [] }).to_string().into_bytes(),
            json!({ "version": 1 }).to_string().into_bytes(),
            json!({ "version": 1, "subscriptions": [], "ended": {} })
                .to_string()
                .into_bytes(),
            json!({ "version": 1, "subscriptions": [], "ended": [{ "address": HERE }] })
                .to_string()
                .into_bytes(),
            json!({ "version": 1, "subscriptions": {} })
                .to_string()
                .into_bytes(),
            without("browser"),
            without("address"),
            without("endpoint"),
            without("key"),
            without("secret"),
            without("hide_names"),
            with("hide_names", json!("no")),
            with("endpoint", json!("http://push.example.net/push/one")),
            with("key", json!(BROWSER_AUTH)),
            with("secret", json!(BROWSER_PUBLIC)),
            with("browser", json!(BROWSER_AUTH)),
        ];
        for damage in damages {
            store.store(FILE, &damage).unwrap();
            let error = read(&store).err().unwrap();
            assert_eq!(error.kind(), io::ErrorKind::InvalidData);
            assert_eq!(
                error.to_string(),
                "subscriptions.json is damaged: no notification is sent",
                "{}",
                String::from_utf8_lossy(&damage)
            );
            assert_eq!(std::fs::read(store.directory().join(FILE)).unwrap(), damage);
        }
        store.store(FILE, &file(&[])).unwrap();
        assert!(read(&store).unwrap().held.is_empty());
    }

    /// N32: which browsers had a subscription that ended is written and read
    /// with their choice of names, by address, and is no longer there once it
    /// is taken out.
    #[test]
    fn a_subscription_that_ended_leaves_its_browser_and_its_choice() {
        let (_folder, store) = store();
        let mut hidden = entry("https://c2.example.org");
        hidden["hide_names"] = json!(true);
        store.store(FILE, &file(&[entry(HERE), hidden])).unwrap();
        let mut kept = read(&store).unwrap();
        let [here, there] = [&kept.held[0], &kept.held[1]].map(Clone::clone);
        assert!(here.is_same(&here) && !here.is_same(&there));
        let newer = Subscription {
            endpoint: Endpoint::read("https://push.example.net/push/two").unwrap(),
            ..there.clone()
        };
        assert!(!newer.is_same(&there));
        assert!(!kept.ends(&newer), "another of the same browser");
        assert!(kept.ends(&there));
        assert!(!kept.ends(&there), "once");
        assert_eq!(kept.held.len(), 1);
        write(&store, &kept).unwrap();
        let mut kept = read(&store).unwrap();
        assert!(kept.has_ended(&there.whose()) && !kept.has_ended(&here.whose()));
        assert_eq!(kept.takes_ended(&here.whose()), None);
        assert_eq!(kept.takes_ended(&there.whose()), Some(true));
        assert_eq!(kept.takes_ended(&there.whose()), None);
        assert!(!kept.forgets(&there.whose()));
        assert!(kept.forgets(&here.whose()) && kept.held.is_empty());
    }

    /// The file of `store` as it is on disk. None without one.
    fn on_disk(store: &KeyStore) -> Option<Vec<u8>> {
        std::fs::read(store.directory().join(FILE)).ok()
    }

    /// N13: for which last use a browser was warned is kept with its
    /// subscription, and is not in the file of one that was not warned.
    /// What is no number makes the file damaged.
    #[test]
    fn what_a_browser_was_warned_for_is_kept_with_its_subscription() {
        let (_folder, store) = store();
        let mut warned = entry(HERE);
        warned["warned"] = json!(7);
        store
            .store(
                FILE,
                &file(&[warned.clone(), entry("https://c2.example.org")]),
            )
            .unwrap();
        let kept = read(&store).unwrap();
        assert_eq!((kept.held[0].warned, kept.held[1].warned), (Some(7), None));
        write(&store, &kept).unwrap();
        let written: Value = serde_json::from_slice(&on_disk(&store).unwrap()).unwrap();
        let both = json!([warned, entry("https://c2.example.org")]);
        assert_eq!(written["subscriptions"], both);
        for wrong in [json!("7"), json!(-1), json!(null), json!(1.5)] {
            let mut entry = entry(HERE);
            entry["warned"] = wrong.clone();
            store.store(FILE, &file(&[entry])).unwrap();
            assert!(read(&store).is_err(), "{wrong}");
        }
    }

    /// WPUSH-07 (N22): every change keeps only what is of a browser that
    /// is paired at that moment, at the address it was paired at, whatever
    /// the change did, and gives what is kept from then on.
    #[test]
    fn wpush_07_every_change_keeps_only_what_is_of_a_paired_browser() {
        let (_folder, store) = store();
        let folder = store.directory().to_owned();
        let there = "https://c2.example.org";
        browsers::add(
            &folder,
            &paired(HERE).browser,
            std::time::Duration::from_secs(5),
        )
        .unwrap();
        let mut ended = Kept {
            held: listed(&[entry(HERE), entry(there)]),
            ended: Vec::new(),
        };
        let gone = ended.held[1].clone();
        assert!(ended.ends(&gone));
        ended.held.push(gone.clone());
        write(&store, &ended).unwrap();
        let (made, kept) = changed(&store, &mut || false, |kept| kept.held.len()).unwrap();
        assert_eq!(made, 2, "the change is given what the file holds");
        assert_eq!(kept.held.len(), 1);
        assert_eq!(kept.held[0].address, HERE);
        assert!(kept.ended.is_empty(), "of a browser that is not paired");
        let read = read(&store).unwrap();
        assert_eq!((read.held.len(), read.ended.len()), (1, 0));

        // What a change adds for a browser that is not paired is not kept.
        let (_, kept) = changed(&store, &mut || false, |kept| kept.held.push(gone)).unwrap();
        assert_eq!(kept.held.len(), 1);
        // With nobody paired nothing is kept.
        browsers::clear(&folder, &mut || false, &mut Patience::default()).unwrap();
        let (_, kept) = changed(&store, &mut || false, |_| ()).unwrap();
        assert!(kept.held.is_empty());
        assert!(super::read(&store).unwrap().held.is_empty());
    }

    /// WPUSH-07 (N22): a web monitor that starts deletes what is kept of
    /// browsers that are paired no more, and touches nothing of a home
    /// that keeps nothing of them: such a home gets no lock.
    #[test]
    fn wpush_07_a_start_deletes_what_is_of_no_paired_browser_and_no_more() {
        let (_folder, store) = store();
        let folder = store.directory().to_owned();
        let lock = browsers::lock(&folder);
        assert!(started(&store, &mut || false).unwrap().held.is_empty());
        assert!(!lock.exists(), "a home that keeps nothing");
        browsers::add(
            &folder,
            &paired(HERE).browser,
            std::time::Duration::from_secs(5),
        )
        .unwrap();
        let kept = Kept {
            held: listed(&[entry(HERE)]),
            ended: Vec::new(),
        };
        write(&store, &kept).unwrap();
        let _ = std::fs::remove_file(&lock);
        assert_eq!(started(&store, &mut || false).unwrap().held.len(), 1);
        assert!(!lock.exists(), "a home whose browsers are all paired");

        browsers::clear(&folder, &mut || false, &mut Patience::default()).unwrap();
        assert!(started(&store, &mut || false).unwrap().held.is_empty());
        assert!(read(&store).unwrap().held.is_empty());
        // What cannot be deleted now is a failure, and stays.
        write(&store, &kept).unwrap();
        let held = climon2_platform::home_lock::wait(&lock).unwrap();
        assert!(started(&store, &mut || false).is_err());
        drop(held);
        assert_eq!(read(&store).unwrap().held.len(), 1);
    }

    /// A change that changes nothing writes nothing: the file stays as it
    /// is to the byte, and a home with none gets none.
    #[test]
    fn a_change_that_changes_nothing_writes_nothing() {
        let (_folder, store) = store();
        let folder = store.directory().to_owned();
        changed(&store, &mut || false, |_| ()).unwrap();
        assert_eq!(on_disk(&store), None);
        browsers::add(
            &folder,
            &paired(HERE).browser,
            std::time::Duration::from_secs(5),
        )
        .unwrap();
        // The same content, laid out as this program would not write it.
        let spaced = String::from_utf8(file(&[entry(HERE)]))
            .unwrap()
            .replace(',', ", ");
        store.store(FILE, spaced.as_bytes()).unwrap();
        let (_, kept) = changed(&store, &mut || false, |_| ()).unwrap();
        assert_eq!(kept.held.len(), 1);
        assert_eq!(on_disk(&store), Some(spaced.into_bytes()));
    }

    /// Nothing is changed without the lock of the file of paired browsers,
    /// nor when either file cannot be read: the change is not even made.
    #[test]
    fn nothing_is_changed_without_the_lock_or_what_the_files_hold() {
        let (_folder, store) = store();
        let folder = store.directory().to_owned();
        browsers::add(
            &folder,
            &paired(HERE).browser,
            std::time::Duration::from_secs(5),
        )
        .unwrap();
        store.store(FILE, &file(&[entry(HERE)])).unwrap();
        let before = on_disk(&store);
        let forgets = |kept: &mut Kept| -> () { panic!("changed {}", kept.held.len()) };

        let alone = climon2_platform::home_lock::wait(&browsers::lock(&folder)).unwrap();
        let mut waited = 0;
        let mut waits = || {
            waited += 1;
            waited < 3
        };
        let failed = changed(&store, &mut waits, forgets)
            .map(|_| ())
            .unwrap_err();
        assert!(lock::late(&failed).is_some(), "{failed}");
        assert_eq!(waited, 3);
        drop(alone);

        let pairings = std::fs::read(folder.join("browsers.json")).unwrap();
        crate::key_files::owner_only_file_anew(folder.join("browsers.json"), "{");
        assert!(changed(&store, &mut || false, forgets).is_err());
        crate::key_files::owner_only_file_anew(folder.join("browsers.json"), pairings);
        assert_eq!(on_disk(&store), before);

        store.store(FILE, b"{").unwrap();
        assert!(changed(&store, &mut || false, forgets).is_err());
        assert_eq!(on_disk(&store), Some(b"{".to_vec()));
    }
}
