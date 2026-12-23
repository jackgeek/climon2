//! The subscriptions a web monitor holds (resolution #927, item 21): what
//! each paired browser gave so that it can be sent notifications. They
//! are in one owner-only file in the home's `web` folder, read through
//! the platform's key storage when the web monitor starts.
//!
//! Nothing writes the file yet: a browser turns notifications on with
//! [#1419](https://github.com/jackgeek/climon2/issues/1419), which writes
//! it and may change what it holds. A subscription counts only for a
//! browser that is paired, at the address it was paired at.
//!
//! A file that is missing means that no browser subscribed. One that is
//! not a whole, valid file is damage: an error, never read as empty and
//! never repaired.
use super::{post::Endpoint, sealed::Receiver};
use crate::{browsers::Paired, json, key::PublicKey};
use climon2_platform::key_storage::KeyStore;
use serde_json::Value;
use std::io;

/// The file of subscriptions.
pub(crate) const FILE: &str = "subscriptions.json";
/// The one version of the file so far.
const VERSION: u64 = 1;

/// One browser's subscription.
#[derive(Clone)]
pub(crate) struct Subscription {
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

/// The subscription `entry` holds, and the key of its browser.
fn subscription(entry: &Value) -> Option<(PublicKey, Subscription)> {
    let (browser, address) = browser(entry)?;
    let (endpoint, to) = sent(entry)?;
    let subscription = Subscription {
        address,
        endpoint,
        to,
        hide_names: entry.get("hide_names").and_then(Value::as_bool)?,
    };
    Some((browser, subscription))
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
fn parsed(bytes: &[u8]) -> Option<Vec<(PublicKey, Subscription)>> {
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

/// The subscriptions of the home whose key files `store` keeps, of the
/// browsers in `paired` alone, in the file's order.
pub(crate) fn read(store: &KeyStore, paired: &[Paired]) -> io::Result<Vec<Subscription>> {
    let Some(bytes) = store.load(FILE)? else {
        return Ok(Vec::new());
    };
    let mut subscriptions = parsed(&bytes).ok_or_else(damaged)?;
    subscriptions.retain(|(key, subscription)| {
        let same = |paired: &Paired| {
            (&paired.browser.key, &paired.browser.address) == (key, &subscription.address)
        };
        paired.iter().any(same)
    });
    Ok(subscriptions.into_iter().map(|entry| entry.1).collect())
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
        Paired { browser, paired: 5 }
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

    pub(crate) fn file(entries: &[Value]) -> Vec<u8> {
        json!({ "version": 1, "subscriptions": entries })
            .to_string()
            .into_bytes()
    }

    #[test]
    fn a_home_with_no_file_has_no_subscription() {
        let (_folder, store) = store();
        assert!(read(&store, &[paired(HERE)]).unwrap().is_empty());
    }

    #[test]
    fn a_subscription_is_read_with_its_address_keys_and_switch() {
        let (_folder, store) = store();
        let mut hidden = entry("https://c2.example.org");
        hidden["hide_names"] = json!(true);
        hidden["endpoint"] = json!("https://push.example.net/push/two");
        store.store(FILE, &file(&[entry(HERE), hidden])).unwrap();
        let read = read(&store, &[paired(HERE), paired("https://c2.example.org")]).unwrap();
        assert_eq!(read.len(), 2);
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
    fn a_subscription_of_no_paired_browser_is_not_used() {
        let (_folder, store) = store();
        store
            .store(FILE, &file(&[entry(HERE), entry("http://localhost:1")]))
            .unwrap();
        assert!(read(&store, &[]).unwrap().is_empty());
        let read = read(&store, &[paired(HERE)]).unwrap();
        assert_eq!(read.len(), 1);
        assert_eq!(read[0].address, HERE);
        let mut other = paired(HERE);
        other.browser.key = PublicKey::read(BROWSER_PUBLIC).unwrap();
        assert!(super::read(&store, &[other]).unwrap().is_empty());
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
            let error = read(&store, &[paired(HERE)]).err().unwrap();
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
        assert!(read(&store, &[paired(HERE)]).unwrap().is_empty());
    }
}
