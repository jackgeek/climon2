//! What a web view that has signed in may send so far (web view protocol,
//! Messages from the web view): `hello` once, and after it `ping`, `pong`,
//! `preference_set`, `pairing_start`, `pairing_approve`,
//! `pairing_cancel`, `browser_rename`, `browser_revoke`, `notifications_key`,
//! `notifications_on`, `notifications_off`, `notifications_hide_names`,
//! `passkey_begin`, `passkey_add` and `passkey_revoke`. A message that is none of these, or
//! that is not exactly what the protocol says of its fields, is a protocol
//! violation.
//!
//! What a `hello` says is read and checked here and acted on by the
//! tickets that show a session, from
//! [#1339](https://github.com/jackgeek/climon2/issues/1339) on.
use serde::Deserialize;
use serde_json::Value;
use std::num::NonZeroU16;

/// A message of a web view.
#[derive(Debug, Deserialize, Eq, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum Message {
    Hello(Hello),
    // With braces: a unit variant would let unknown fields pass.
    Ping {},
    Pong {},
    PreferenceSet(PreferenceSet),
    /// A request to start pairing another browser, for `address`.
    PairingStart {
        id: u64,
        address: String,
    },
    /// A request to approve the browser that waits, under `name`.
    PairingApprove {
        id: u64,
        name: String,
    },
    /// A request to cancel the pairing this paired browser started.
    PairingCancel {
        id: u64,
    },
    /// A request to give the paired browser with the browser ID
    /// `browser`, which may be the web view's own, the name `name`.
    BrowserRename {
        id: u64,
        browser: String,
        name: String,
    },
    /// A request to revoke the paired browser with the browser ID
    /// `browser`, which may be the web view's own.
    BrowserRevoke {
        id: u64,
        browser: String,
    },
    /// A request for the key this browser subscribes with.
    NotificationsKey {
        id: u64,
    },
    /// A request to turn this browser's notifications on: where they are
    /// sent, and the keys they are sealed for.
    NotificationsOn {
        id: u64,
        endpoint: String,
        key: String,
        secret: String,
    },
    /// A request to turn this browser's notifications off.
    NotificationsOff {
        id: u64,
    },
    /// A request to say fixed words, or session names again, in this
    /// browser's notifications.
    NotificationsHideNames {
        id: u64,
        hide: bool,
    },
    /// A request to begin a passkey: for what a device needs to make one.
    PasskeyBegin {
        id: u64,
    },
    /// A request to add the passkey a device made, under `name`: what
    /// the browser returned, each part as base64url text.
    PasskeyAdd {
        id: u64,
        name: String,
        credential: String,
        client_data: String,
        attestation: String,
    },
    /// A request to remove the passkey with the passkey ID `passkey`.
    PasskeyRevoke {
        id: u64,
        passkey: String,
    },
}

/// A request to change one web view preference. Whether there is one of
/// that name that may have that value is [`crate::preferences`]'s to say.
///
/// Like every request it has `id`, its number, which
/// [`crate::asked::Requests`] holds to the rule of all requests.
#[derive(Debug, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct PreferenceSet {
    pub(crate) id: u64,
    pub(crate) name: String,
    pub(crate) value: Value,
}

/// Why and how a web view connected.
#[derive(Debug, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Hello {
    opened: Opened,
    /// The session it showed last. A field that may be null must still be
    /// there, here and below.
    #[serde(deserialize_with = "Option::deserialize")]
    session: Option<String>,
    #[serde(deserialize_with = "Option::deserialize")]
    notification: Option<u64>,
    report: Report,
}

/// Why the page connected.
#[derive(Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Opened {
    User,
    Notification,
    Itself,
}

/// How the web view presents its session.
#[derive(Debug, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
struct Report {
    visible: bool,
    focused: bool,
    presence: Presence,
    #[serde(deserialize_with = "Option::deserialize")]
    size: Option<Size>,
    scrolled: bool,
    #[serde(deserialize_with = "Option::deserialize")]
    highlighted: Option<String>,
}

#[derive(Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Presence {
    Covered,
    Glanced,
    Viewed,
}

#[derive(Debug, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
struct Size {
    columns: NonZeroU16,
    rows: NonZeroU16,
}

/// The message `text` holds. None for a protocol violation.
pub(crate) fn read(text: &str) -> Option<Message> {
    serde_json::from_str(text).ok()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// The `hello` of the protocol's example.
    pub(crate) const HELLO: &str = r#"{"type":"hello","opened":"user","session":null,"notification":null,"report":{"visible":true,"focused":true,"presence":"viewed","size":{"columns":120,"rows":40},"scrolled":false,"highlighted":null}}"#;

    /// Whether `kind` is the type of a message that is read so far,
    /// whatever fields it must have.
    pub(crate) fn knows(kind: &str) -> bool {
        let message = serde_json::json!({ "type": kind }).to_string();
        let read = serde_json::from_str::<Message>(&message);
        read.map_or_else(
            |error| !error.to_string().starts_with("unknown variant"),
            |_| true,
        )
    }

    /// The types that are read so far are known, with or without fields
    /// of their own, and no other is.
    #[test]
    fn the_types_that_are_read_are_known() {
        let read = [
            "hello",
            "ping",
            "pong",
            "preference_set",
            "pairing_start",
            "pairing_approve",
            "pairing_cancel",
            "browser_rename",
            "browser_revoke",
            "notifications_key",
            "notifications_on",
            "notifications_off",
            "notifications_hide_names",
            "passkey_begin",
            "passkey_add",
            "passkey_revoke",
        ];
        for kind in read {
            assert!(knows(kind), "{kind}");
        }
        for kind in ["sign_in", "session_select", "report", "result", ""] {
            assert!(!knows(kind), "{kind}");
        }
    }

    /// The protocol's own example of a `hello` is read as it says, and so
    /// is each other value its fields may have.
    #[test]
    fn a_hello_is_read_as_the_protocol_says() {
        let report = |presence, size, highlighted: Option<&str>| Report {
            visible: true,
            focused: true,
            presence,
            size,
            scrolled: false,
            highlighted: highlighted.map(str::to_owned),
        };
        let size = |columns, rows| Size {
            columns: NonZeroU16::new(columns).unwrap(),
            rows: NonZeroU16::new(rows).unwrap(),
        };
        let user = Hello {
            opened: Opened::User,
            session: None,
            notification: None,
            report: report(Presence::Viewed, Some(size(120, 40)), None),
        };
        assert_eq!(read(HELLO), Some(Message::Hello(user)));
        let other = HELLO
            .replace("\"user\"", "\"notification\"")
            .replace("\"session\":null", "\"session\":\"0b7c\"")
            .replace("\"notification\":null", "\"notification\":7")
            .replace("viewed", "covered")
            .replace("{\"columns\":120,\"rows\":40}", "null")
            .replace("\"highlighted\":null", "\"highlighted\":\"1c\"");
        let notified = Hello {
            opened: Opened::Notification,
            session: Some("0b7c".to_owned()),
            notification: Some(7),
            report: report(Presence::Covered, None, Some("1c")),
        };
        assert_eq!(read(&other), Some(Message::Hello(notified)));
        let itself = HELLO.replace("\"user\"", "\"itself\"");
        assert!(read(&itself.replace("viewed", "glanced")).is_some());
    }

    /// `ping` and `pong` have no field but their type.
    #[test]
    fn a_ping_and_a_pong_have_no_fields() {
        assert_eq!(read("{\"type\":\"ping\"}"), Some(Message::Ping {}));
        assert_eq!(read(" {\"type\": \"pong\"} "), Some(Message::Pong {}));
        assert_eq!(read("{\"type\":\"ping\",\"id\":1}"), None);
        assert_eq!(read("{\"type\":\"pong\",\"type\":\"pong\"}"), None);
    }

    /// A request to change a preference has a number, a name and a value,
    /// each once and nothing else.
    #[test]
    fn a_preference_set_is_read_as_the_protocol_says() {
        let text = r#"{"type":"preference_set","id":7,"name":"bell","value":true}"#;
        let set = PreferenceSet {
            id: 7,
            name: "bell".to_owned(),
            value: Value::Bool(true),
        };
        assert_eq!(read(text), Some(Message::PreferenceSet(set)));
        for (part, wrong) in [
            ("\"id\":7,", ""),
            ("\"name\":\"bell\",", ""),
            (",\"value\":true", ""),
            ("\"id\":7", "\"id\":-1"),
            ("\"id\":7", "\"id\":\"7\""),
            ("\"bell\"", "null"),
            ("true", "true,\"value\":true"),
            ("true", "true,\"other\":1"),
        ] {
            let changed = text.replacen(part, wrong, 1);
            assert_ne!(changed, text);
            assert_eq!(read(&changed), None, "{changed}");
        }
    }

    /// A request to rename a browser has a number, a browser ID and a
    /// name, each once and nothing else.
    #[test]
    fn a_browser_rename_is_read_as_the_protocol_says() {
        let text = r#"{"type":"browser_rename","id":7,"browser":"5f2c91ab","name":"Desk"}"#;
        let rename = Message::BrowserRename {
            id: 7,
            browser: "5f2c91ab".to_owned(),
            name: "Desk".to_owned(),
        };
        assert_eq!(read(text), Some(rename));
        for (part, wrong) in [
            ("\"id\":7,", ""),
            ("\"browser\":\"5f2c91ab\",", ""),
            (",\"name\":\"Desk\"", ""),
            ("\"id\":7", "\"id\":-1"),
            ("\"id\":7", "\"id\":7,\"id\":8"),
            ("\"5f2c91ab\"", "1"),
            ("\"Desk\"", "null"),
            ("\"Desk\"", "7"),
            ("\"Desk\"", "\"Desk\",\"name\":\"Desk\""),
            ("\"Desk\"", "\"Desk\",\"all\":true"),
        ] {
            let changed = text.replacen(part, wrong, 1);
            assert_ne!(changed, text);
            assert_eq!(read(&changed), None, "{changed}");
        }
    }

    /// A request to revoke a browser has a number and a browser ID, each
    /// once and nothing else.
    #[test]
    fn a_browser_revoke_is_read_as_the_protocol_says() {
        let text = r#"{"type":"browser_revoke","id":7,"browser":"5f2c91ab"}"#;
        let revoke = Message::BrowserRevoke {
            id: 7,
            browser: "5f2c91ab".to_owned(),
        };
        assert_eq!(read(text), Some(revoke));
        for (part, wrong) in [
            ("\"id\":7,", ""),
            (",\"browser\":\"5f2c91ab\"", ""),
            ("\"id\":7", "\"id\":-1"),
            ("\"id\":7", "\"id\":7,\"id\":8"),
            ("\"5f2c91ab\"", "null"),
            ("\"5f2c91ab\"", "1"),
            ("\"5f2c91ab\"", "\"5f2c91ab\",\"browser\":\"5f2c91ab\""),
            ("\"5f2c91ab\"", "\"5f2c91ab\",\"all\":true"),
        ] {
            let changed = text.replacen(part, wrong, 1);
            assert_ne!(changed, text);
            assert_eq!(read(&changed), None, "{changed}");
        }
    }

    /// The three requests of a pairing have a number, the first the
    /// address and the second the name, each once and as text, and
    /// nothing else.
    #[test]
    fn the_requests_of_a_pairing_are_read_as_the_protocol_says() {
        let start = r#"{"type":"pairing_start","id":3,"address":"http://localhost:7280"}"#;
        let approve = r#"{"type":"pairing_approve","id":4,"name":"My phone"}"#;
        let cancel = r#"{"type":"pairing_cancel","id":18446744073709551615}"#;
        let started = Message::PairingStart {
            id: 3,
            address: "http://localhost:7280".to_owned(),
        };
        assert_eq!(read(start), Some(started));
        let approved = Message::PairingApprove {
            id: 4,
            name: "My phone".to_owned(),
        };
        assert_eq!(read(approve), Some(approved));
        let empty = approve.replace("My phone", "");
        assert!(read(&empty).is_some(), "a name may be empty");
        let cancelled = Message::PairingCancel { id: u64::MAX };
        assert_eq!(read(cancel), Some(cancelled));
        for (whole, part, wrong) in [
            (start, "\"id\":3,", ""),
            (start, ",\"address\":\"http://localhost:7280\"", ""),
            (start, "\"http://localhost:7280\"", "null"),
            (start, "\"http://localhost:7280\"", "7280"),
            (start, "\"id\":3", "\"id\":3,\"id\":4"),
            (start, "}", ",\"name\":\"\"}"),
            (start, "\"id\":3", "\"id\":-3"),
            (approve, "\"id\":4,", ""),
            (approve, ",\"name\":\"My phone\"", ""),
            (approve, "\"My phone\"", "null"),
            (approve, "\"My phone\"", "[\"My phone\"]"),
            (approve, "}", ",\"address\":\"\"}"),
            (approve, "\"id\":4", "\"id\":\"4\""),
            (
                cancel,
                "\"id\":18446744073709551615",
                "\"id\":18446744073709551616",
            ),
            (cancel, ",\"id\":18446744073709551615", ""),
            (cancel, "}", ",\"name\":\"\"}"),
            (cancel, "}", ",\"id\":1}"),
        ] {
            assert!(whole.contains(part), "{part}");
            let changed = whole.replacen(part, wrong, 1);
            assert_eq!(read(&changed), None, "{changed}");
        }
    }

    /// The four requests of notifications have a number, the one that
    /// turns them on the address and the two keys as text, and the one
    /// that hides names its choice, each once and nothing else.
    #[test]
    fn the_requests_of_notifications_are_read_as_the_protocol_says() {
        let key = r#"{"type":"notifications_key","id":1}"#;
        let on = r#"{"type":"notifications_on","id":2,"endpoint":"https://a/b","key":"BA","secret":"cQ"}"#;
        let off = r#"{"type":"notifications_off","id":3}"#;
        let hide = r#"{"type":"notifications_hide_names","id":4,"hide":true}"#;
        assert_eq!(read(key), Some(Message::NotificationsKey { id: 1 }));
        let turned_on = Message::NotificationsOn {
            id: 2,
            endpoint: "https://a/b".to_owned(),
            key: "BA".to_owned(),
            secret: "cQ".to_owned(),
        };
        assert_eq!(read(on), Some(turned_on));
        assert_eq!(read(off), Some(Message::NotificationsOff { id: 3 }));
        let hidden = Message::NotificationsHideNames { id: 4, hide: true };
        assert_eq!(read(hide), Some(hidden));
        let shown = Message::NotificationsHideNames { id: 4, hide: false };
        assert_eq!(read(&hide.replace("true", "false")), Some(shown));
        for (whole, part, wrong) in [
            (key, "\"id\":1", "\"id\":-1"),
            (key, ",\"id\":1", ""),
            (key, "}", ",\"browser\":\"5f2c91ab\"}"),
            (key, "}", ",\"id\":2}"),
            (on, "\"id\":2,", ""),
            (on, "\"endpoint\":\"https://a/b\",", ""),
            (on, "\"key\":\"BA\",", ""),
            (on, ",\"secret\":\"cQ\"", ""),
            (on, "\"https://a/b\"", "null"),
            (on, "\"BA\"", "7"),
            (on, "\"cQ\"", "[\"cQ\"]"),
            (on, "}", ",\"hide\":true}"),
            (on, "}", ",\"browser\":\"5f2c91ab\"}"),
            (on, "}", ",\"key\":\"BA\"}"),
            (off, ",\"id\":3", ""),
            (off, "\"id\":3", "\"id\":3.5"),
            (off, "}", ",\"browser\":\"5f2c91ab\"}"),
            (hide, "\"id\":4,", ""),
            (hide, ",\"hide\":true", ""),
            (hide, "true", "\"true\""),
            (hide, "true", "1"),
            (hide, "true", "null"),
            (hide, "}", ",\"browser\":\"5f2c91ab\"}"),
            (hide, "}", ",\"hide\":false}"),
        ] {
            assert!(whole.contains(part), "{part}");
            let changed = whole.replacen(part, wrong, 1);
            assert_eq!(read(&changed), None, "{changed}");
        }
    }

    /// A request to remove a passkey has a number and a passkey ID, each
    /// once and nothing else.
    #[test]
    fn a_passkey_revoke_is_read_as_the_protocol_says() {
        let text = r#"{"type":"passkey_revoke","id":7,"passkey":"1fe5bd18"}"#;
        let revoke = Message::PasskeyRevoke {
            id: 7,
            passkey: "1fe5bd18".to_owned(),
        };
        assert_eq!(read(text), Some(revoke));
        for (part, wrong) in [
            ("\"id\":7,", ""),
            (",\"passkey\":\"1fe5bd18\"", ""),
            ("\"id\":7", "\"id\":-1"),
            ("\"id\":7", "\"id\":7,\"id\":8"),
            ("\"1fe5bd18\"", "null"),
            ("\"1fe5bd18\"", "1"),
            ("\"1fe5bd18\"", "\"1fe5bd18\",\"passkey\":\"1fe5bd18\""),
            ("\"1fe5bd18\"", "\"1fe5bd18\",\"browser\":\"5f2c91ab\""),
            ("\"1fe5bd18\"", "\"1fe5bd18\",\"all\":true"),
        ] {
            let changed = text.replacen(part, wrong, 1);
            assert_ne!(changed, text);
            assert_eq!(read(&changed), None, "{changed}");
        }
    }

    /// The two requests that add a passkey have a number, and the one
    /// that adds it the name and the three parts a browser returned as
    /// text, each once and nothing else.
    #[test]
    fn the_requests_of_a_passkey_are_read_as_the_protocol_says() {
        let begin = r#"{"type":"passkey_begin","id":1}"#;
        let add = r#"{"type":"passkey_add","id":2,"name":"Phone","credential":"AQ","client_data":"e30","attestation":"oA"}"#;
        assert_eq!(read(begin), Some(Message::PasskeyBegin { id: 1 }));
        let added = Message::PasskeyAdd {
            id: 2,
            name: "Phone".to_owned(),
            credential: "AQ".to_owned(),
            client_data: "e30".to_owned(),
            attestation: "oA".to_owned(),
        };
        assert_eq!(read(add), Some(added));
        for (whole, part, wrong) in [
            (begin, ",\"id\":1", ""),
            (begin, "\"id\":1", "\"id\":-1"),
            (begin, "}", ",\"browser\":\"5f2c91ab\"}"),
            (begin, "}", ",\"address\":\"http://localhost:7280\"}"),
            (begin, "}", ",\"id\":2}"),
            (add, "\"id\":2,", ""),
            (add, "\"name\":\"Phone\",", ""),
            (add, "\"credential\":\"AQ\",", ""),
            (add, "\"client_data\":\"e30\",", ""),
            (add, ",\"attestation\":\"oA\"", ""),
            (add, "\"Phone\"", "null"),
            (add, "\"AQ\"", "[1]"),
            (add, "\"e30\"", "{}"),
            (add, "\"oA\"", "160"),
            (add, "}", ",\"challenge\":\"AQ\"}"),
            (add, "}", ",\"browser\":\"5f2c91ab\"}"),
            (add, "}", ",\"credential\":\"AQ\"}"),
        ] {
            assert!(whole.contains(part), "{part}");
            let changed = whole.replacen(part, wrong, 1);
            assert_eq!(read(&changed), None, "{changed}");
        }
    }

    /// Anything else is a violation: no JSON, no object, another type or
    /// none, and a `hello` with a field that is missing, unknown, given
    /// twice or out of range.
    #[test]
    fn anything_else_is_a_violation() {
        for other in ["", "hello", "[]", "{}", "{\"type\":\"sign_in\"}", "null"] {
            assert_eq!(read(other), None, "{other}");
        }
        for (part, wrong) in [
            ("\"session\":null,", ""),
            ("\"notification\":null,", ""),
            ("\"opened\":\"user\",", ""),
            ("\"size\":{\"columns\":120,\"rows\":40},", ""),
            (",\"highlighted\":null", ""),
            ("\"scrolled\":false,", ""),
            ("\"session\":null,", "\"session\":null,\"session\":null,"),
            ("\"visible\":true,", "\"visible\":true,\"visible\":true,"),
            ("\"session\":null,", "\"session\":null,\"other\":1,"),
            ("\"visible\":true,", "\"visible\":true,\"other\":1,"),
            ("\"rows\":40", "\"rows\":40,\"other\":1"),
            ("\"user\"", "\"nobody\""),
            ("viewed", "seen"),
            ("\"rows\":40", "\"rows\":0"),
            ("\"columns\":120", "\"columns\":65536"),
            ("\"notification\":null", "\"notification\":-1"),
            ("\"session\":null", "\"session\":1"),
        ] {
            assert!(HELLO.contains(part), "{part}");
            let changed = HELLO.replacen(part, wrong, 1);
            assert_eq!(read(&changed), None, "{changed}");
        }
    }
}
