//! `relay_pair`, `relay_edit`, `relay_disconnect`, `relay_reconnect` and
//! `relay_forget` (web view protocol): what a web view asks of the relays
//! that the home remembers, as the links dialog of a terminal monitor does
//! (resolution #1135, "The links dialog").
//!
//! What a browser sends is read here, once. A relay is named by its key,
//! as `relays` names it, and a key that is none is no message of the
//! protocol. A PIN is taken as the digits it holds, or as none when it is
//! no PIN, and what was typed is dropped with the message: nothing here
//! keeps it, shows it or writes it to a record (THR-04). Whether a relay
//! is still remembered, and whether a name or an address can be used, is
//! decided where the change is made ([`crate::library`]).
use crate::{
    asked::{Field, Refusal},
    library::Pin,
    supplied::Supplied,
};
use serde::{Deserialize, Deserializer, de::Error};

/// The most bytes of a relay's name or address that a web view may send.
/// The page's fields take no more, so more is no message of the protocol.
pub(crate) const TYPED_MOST: usize = 255;

/// Why a second pairing is not started while one runs: the monitor
/// library's words.
pub(crate) const UNDER_WAY: &str = "a pairing is already under way";

/// The key of a relay, as `relays` names it: 64 lowercase hexadecimal
/// digits.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Key(pub(crate) [u8; 32]);

impl Key {
    /// The key that `text` names, when it is written as `relays` writes
    /// one.
    fn parse(text: &str) -> Option<Self> {
        let mut key = <[u8; 32]>::default();
        let digits = text.as_bytes().chunks(2);
        if text.len() != 64 {
            return None;
        }
        for (byte, pair) in key.iter_mut().zip(digits) {
            *byte = (digit(pair[0])? << 4) | digit(pair[1])?;
        }
        Some(Self(key))
    }
}

/// What the lowercase hexadecimal digit `digit` counts.
fn digit(digit: u8) -> Option<u8> {
    match digit {
        b'0'..=b'9' => Some(digit - b'0'),
        b'a'..=b'f' => Some(digit - b'a' + 10),
        _ => None,
    }
}

impl<'de> Deserialize<'de> for Key {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Self::parse(&text).ok_or_else(|| D::Error::custom("no relay's key"))
    }
}

/// The PIN that a user typed into a web view, or none when what was typed
/// is no PIN. Its `Debug` form hides the digits, as [`Pin`]'s does.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Entered(pub(crate) Option<Pin>);

impl<'de> Deserialize<'de> for Entered {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let typed = String::deserialize(deserializer)?;
        Ok(Self(Pin::parse(&typed)))
    }
}

/// Text that a user typed for a relay: a name or an address. No more than
/// [`TYPED_MOST`] bytes of it is a message of the protocol.
fn typed<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<String>, D::Error> {
    let typed = Option::<String>::deserialize(deserializer)?;
    match typed {
        Some(text) if text.len() > TYPED_MOST => Err(D::Error::custom("too long")),
        typed => Ok(typed),
    }
}

/// `relay_pair`: pairs with the relay at `address`, or again with the
/// remembered relay `relay` at the address it is remembered at. One of the
/// two is null.
#[derive(Debug, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct RelayPair {
    pub(crate) id: u64,
    #[serde(deserialize_with = "Option::deserialize")]
    pub(crate) relay: Option<Key>,
    #[serde(deserialize_with = "typed")]
    pub(crate) address: Option<String>,
    pub(crate) pin: Entered,
}

/// `relay_edit`: changes the name, the address or both of the relay
/// `relay`. One that is null stays as it is.
#[derive(Debug, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct RelayEdit {
    pub(crate) id: u64,
    pub(crate) relay: Key,
    #[serde(deserialize_with = "typed")]
    pub(crate) name: Option<String>,
    #[serde(deserialize_with = "typed")]
    pub(crate) address: Option<String>,
}

/// A change to a remembered relay.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Change {
    Edit {
        name: Option<String>,
        address: Option<String>,
    },
    Disconnect,
    Reconnect,
    Forget,
}

impl Change {
    /// What it does to a relay, as a record says it.
    pub(crate) fn done(&self) -> &'static str {
        match self {
            Self::Edit { .. } => "edited",
            Self::Disconnect => "disconnected",
            Self::Reconnect => "reconnected",
            Self::Forget => "forgotten",
        }
    }
}

/// Whom to pair with: a new relay at this address, or again the
/// remembered relay with this key.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum With {
    New(String),
    Again(Key),
}

/// What a web view asks of the relays.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Linking {
    /// The `relay_pair` with the number `id`. Without a relay or an
    /// address, or without a PIN, nothing is dialled.
    Pair {
        id: u64,
        with: Option<With>,
        pin: Entered,
    },
    Relay(Key, Change),
}

/// The paired browser whose web view asks, as a record names it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Who {
    /// Its browser ID.
    pub(crate) id: String,
    pub(crate) name: Supplied,
}

/// What the web view of a paired browser asks of the relays.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Asked {
    pub(crate) by: Who,
    pub(crate) linking: Linking,
}

impl RelayPair {
    /// What it asks, when it names not both a relay and an address: one
    /// that does is no message of the protocol.
    pub(crate) fn linking(self) -> Option<Linking> {
        let Self {
            id,
            relay,
            address,
            pin,
        } = self;
        let with = match (relay, address) {
            (Some(_), Some(_)) => return None,
            (Some(relay), None) => Some(With::Again(relay)),
            (None, address) => address.map(With::New),
        };
        Some(Linking::Pair { id, with, pin })
    }
}

/// What a `relay_pair` came to: the fields of its `result` when the relay
/// is paired with, or why it is not.
pub(crate) type Outcome = Result<Vec<Field>, Refusal>;

/// What a web view's request did to a relay, or did not, for the record
/// (resolution #1135, "Records"). It holds no PIN and no key.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Done {
    pub(crate) by: Who,
    /// `paired`, `edited`, `disconnected`, `reconnected` or `forgotten`.
    pub(crate) did: &'static str,
    /// The name the relay is remembered by, when it is remembered.
    pub(crate) relay: Option<Supplied>,
    /// Its key fingerprint, when its key is known.
    pub(crate) fingerprint: Option<String>,
    /// Why it was not done, if it was not.
    pub(crate) refused: Option<Supplied>,
}

#[cfg(test)]
pub(crate) mod tests {
    // Each expectation is written from the web view protocol's pages of the
    // five requests and from links-dialog.md, "Forms".
    use super::*;
    use serde_json::{Value, json};

    /// The browser that the web views of these tests are of.
    pub(crate) fn who() -> Who {
        Who {
            id: "5f2c91ab".to_owned(),
            name: Supplied::new("Phone"),
        }
    }

    fn pair(said: Value) -> Result<RelayPair, serde_json::Error> {
        serde_json::from_value(said)
    }

    fn edit(said: Value) -> Result<RelayEdit, serde_json::Error> {
        serde_json::from_value(said)
    }

    /// A relay is named by 64 lowercase hexadecimal digits, each pair one
    /// byte of its key, and by nothing else.
    #[test]
    fn a_relay_is_named_by_its_key_as_relays_writes_it() {
        let text = "00017f80a9afb0f9".to_owned() + &"ff".repeat(24);
        let mut key = [0xff; 32];
        key[..8].copy_from_slice(&[0x00, 0x01, 0x7f, 0x80, 0xa9, 0xaf, 0xb0, 0xf9]);
        assert_eq!(Key::parse(&text), Some(Key(key)));
        assert_eq!(
            serde_json::from_value::<Key>(json!(text)).unwrap(),
            Key(key)
        );
        for other in [
            "ab".repeat(31),
            "ab".repeat(33),
            "AB".repeat(32),
            "0g".repeat(32),
            "g0".repeat(32),
            "0/".repeat(32),
            "0:".repeat(32),
            "0`".repeat(32),
            "é".repeat(32),
            String::new(),
        ] {
            assert_eq!(Key::parse(&other), None, "{other}");
            assert!(serde_json::from_value::<Key>(json!(other)).is_err());
        }
        assert!(serde_json::from_value::<Key>(json!(7)).is_err());
    }

    /// A PIN is 8 digits, hyphens and spaces ignored. What is none is
    /// taken as none, and nothing that is shown of either holds a digit.
    #[test]
    fn a_pin_is_read_once_and_never_shown() {
        let said = json!({ "id": 3, "relay": null, "address": "yak.lan:7222", "pin": "1234-5678" });
        let asked = pair(said).unwrap();
        assert_eq!(asked.pin, Entered(Pin::parse("12345678")));
        assert!(asked.pin.0.is_some());
        let shown = format!("{asked:?}");
        assert!(
            !shown.contains("1234") && !shown.contains("5678"),
            "{shown}"
        );
        for none in ["1234567", "123456789", "1234567a", ""] {
            let said = json!({ "id": 3, "relay": null, "address": "a:1", "pin": none });
            assert_eq!(pair(said).unwrap().pin, Entered(None), "{none}");
        }
        let said = json!({ "id": 3, "relay": null, "address": "a:1", "pin": 12_345_678 });
        assert!(pair(said).is_err(), "a PIN is text");
    }

    /// `relay_pair` names an address, a remembered relay, or neither, and
    /// never both. Each field is there, and no other.
    #[test]
    fn a_pairing_is_with_an_address_or_a_remembered_relay() {
        let key = "07".repeat(32);
        let pin = || Entered(Pin::parse("12345678"));
        let asked = |relay: Value, address: Value| {
            let said = json!({ "id": 9, "relay": relay, "address": address, "pin": "12345678" });
            pair(said).unwrap().linking()
        };
        let new = With::New("yak.lan:7222".to_owned());
        assert_eq!(
            asked(json!(null), json!("yak.lan:7222")),
            Some(Linking::Pair {
                id: 9,
                with: Some(new),
                pin: pin()
            })
        );
        let again = With::Again(Key([7; 32]));
        assert_eq!(
            asked(json!(key), json!(null)),
            Some(Linking::Pair {
                id: 9,
                with: Some(again),
                pin: pin()
            })
        );
        assert_eq!(
            asked(json!(null), json!(null)),
            Some(Linking::Pair {
                id: 9,
                with: None,
                pin: pin()
            })
        );
        assert_eq!(asked(json!(key), json!("yak.lan:7222")), None);
        for said in [
            json!({ "id": 9, "address": "a:1", "pin": "12345678" }),
            json!({ "id": 9, "relay": null, "pin": "12345678" }),
            json!({ "id": 9, "relay": null, "address": "a:1" }),
            json!({ "id": 9, "relay": null, "address": "a:1", "pin": "12345678", "name": "x" }),
            json!({ "id": 9, "relay": "07", "address": null, "pin": "12345678" }),
        ] {
            assert!(pair(said.clone()).is_err(), "{said}");
        }
    }

    /// A name and an address are text of 255 bytes at most, or null.
    #[test]
    fn typed_text_is_within_what_a_field_of_the_page_takes() {
        let key = "07".repeat(32);
        let most = "a".repeat(TYPED_MOST);
        let said = json!({ "id": 1, "relay": key, "name": most, "address": null });
        let asked = edit(said).unwrap();
        assert_eq!(
            asked,
            RelayEdit {
                id: 1,
                relay: Key([7; 32]),
                name: Some(most.clone()),
                address: None
            }
        );
        let over = format!("{most}a");
        for said in [
            json!({ "id": 1, "relay": key, "name": over, "address": null }),
            json!({ "id": 1, "relay": key, "name": null, "address": over }),
            json!({ "id": 1, "relay": key, "name": null }),
            json!({ "id": 1, "relay": key, "address": null }),
            json!({ "id": 1, "relay": key, "name": null, "address": null, "pin": "1" }),
        ] {
            assert!(edit(said.clone()).is_err(), "{said}");
        }
        let said = json!({ "id": 1, "relay": null, "address": over, "pin": "12345678" });
        assert!(pair(said).is_err());
    }

    /// What each change does, as a record says it.
    #[test]
    fn each_change_is_named_for_the_record() {
        let edit = Change::Edit {
            name: None,
            address: None,
        };
        let done = [edit, Change::Disconnect, Change::Reconnect, Change::Forget];
        assert_eq!(
            done.map(|change| change.done()),
            ["edited", "disconnected", "reconnected", "forgotten"]
        );
    }
}
