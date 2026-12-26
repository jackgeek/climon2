//! The subscriptions a web monitor holds (resolution #927, item 21): what
//! each paired browser gave so that it can be sent notifications. They
//! are in one owner-only file in the home's `web` folder, read and
//! written through the platform's key storage.
//!
//! A browser has at most one, for the address it was paired at. A
//! subscription counts only while its browser is paired at that address:
//! who is paired is asked each time one is to be used ([`Subscription::of`]).
//!
//! A file that is missing means that no browser subscribed. One that is
//! not a whole, valid file is damage: an error, never read as empty and
//! never repaired.
use super::{post::Endpoint, sealed::Receiver};
use crate::{browsers::Paired, json, key::PublicKey, pairing::Whose};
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
}

impl Subscription {
    /// Whether it is the one of the browser with the key `browser` that
    /// was paired at `address`.
    pub(crate) fn is_of(&self, browser: &PublicKey, address: &str) -> bool {
        (&self.browser, self.address.as_str()) == (browser, address)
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
        json!({
            "browser": self.browser.text(),
            "address": self.address,
            "endpoint": self.endpoint.text(),
            "key": key,
            "secret": secret,
            "hide_names": self.hide_names,
        })
    }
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
        hide_names: entry.get("hide_names").and_then(Value::as_bool)?,
    })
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

/// The subscriptions that the file's `bytes` hold.
fn parsed(bytes: &[u8]) -> Option<Vec<Subscription>> {
    let file = json::object(bytes)?;
    let known = json::number(&file, "version") == Some(VERSION);
    let entries = file.get("subscriptions")?.as_array()?;
    let subscriptions: Option<Vec<_>> = entries.iter().map(subscription).collect();
    subscriptions.filter(|_| known)
}

/// The damage that a file which is not a whole, valid one is.
fn damaged() -> io::Error {
    let message = format!("{FILE} is damaged: no notification is sent");
    io::Error::new(io::ErrorKind::InvalidData, message)
}

/// Every subscription of the home whose key files `store` keeps, in the
/// file's order, whether or not its browser is still paired.
pub(crate) fn read(store: &KeyStore) -> io::Result<Vec<Subscription>> {
    let Some(bytes) = store.load(FILE)? else {
        return Ok(Vec::new());
    };
    parsed(&bytes).ok_or_else(damaged)
}

/// Makes `subscriptions` the subscriptions of the home whose key files
/// `store` keeps: the file is replaced whole, owner-only.
pub(crate) fn write(store: &KeyStore, subscriptions: &[Subscription]) -> io::Result<()> {
    let entries: Vec<Value> = subscriptions.iter().map(Subscription::written).collect();
    let file = json!({ "version": VERSION, "subscriptions": entries });
    store.store(FILE, file.to_string().as_bytes())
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
        assert!(read(&store).unwrap().is_empty());
    }

    #[test]
    fn a_subscription_is_read_with_its_browser_address_keys_and_switch() {
        let (_folder, store) = store();
        let mut hidden = entry("https://c2.example.org");
        hidden["hide_names"] = json!(true);
        hidden["endpoint"] = json!("https://push.example.net/push/two");
        store.store(FILE, &file(&[entry(HERE), hidden])).unwrap();
        let read = read(&store).unwrap();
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
        let read = read(&store).unwrap();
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
        write(&store, &held[1..]).unwrap();
        let left = read(&store).unwrap();
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].address, "https://c2.example.org");
        write(&store, &[]).unwrap();
        assert!(read(&store).unwrap().is_empty());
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
        assert!(read(&store).unwrap().is_empty());
    }
}
