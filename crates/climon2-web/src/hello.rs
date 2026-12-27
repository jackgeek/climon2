//! What a web view that has signed in may send so far (web view protocol,
//! Messages from the web view): `hello` once, and after it `ping`, `pong`,
//! `report`, `acted`, `ack`, `break`, `policy_violation`, `session_select`, `attention_jump`, `session_take_control`, `session_acknowledge`, `paste` with its `part`,
//! `snapshot_take` and `clipboard_pull` with their `part_ack`,
//! `annotations_set`, `session_delete`,
//! `binding_set`, `binding_remove`, `binding_reset`,
//! `preference_set`, `relay_pair`, `relay_edit`, `relay_disconnect`,
//! `relay_reconnect`, `relay_forget`, `pairing_start`, `pairing_approve`, `pairing_cancel`, `browser_rename`, `browser_revoke`, `browser_mute`, `notifications_key`,
//! `notifications_on`, `notifications_off`, `notifications_hide_names`,
//! `toast_shown`, `toast_blocked`, `toast_dismissed`, `notification_tap`,
//! `passkey_begin`, `passkey_add` and `passkey_revoke`. A message that is none of these, or
//! that is not exactly what the protocol says of its fields, is a protocol
//! violation.
//!
//! Of what a `hello` says, its report is acted on
//! ([`crate::showing`]), and so are why the page connected, which page it
//! is and the session it says it showed last (`views::remembering`), and
//! the number of the notification whose tap opened it. That number is
//! read here as a number and nothing more: it proves nothing, and which
//! session it stands for is known to the web monitor alone
//! (`push::Subscribers::tapped`).
use crate::{
    annotating::AnnotationsSet,
    deleting::Offered,
    linking::{Key, RelayEdit, RelayPair},
    showing,
};
use serde::Deserialize;
use serde_json::Value;

/// A message of a web view.
#[derive(Debug, Deserialize, Eq, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum Message {
    Hello(Hello),
    // With braces: a unit variant would let unknown fields pass.
    Ping {},
    Pong {},
    /// How the web view presents its session from now on.
    Report(Report),
    /// The user did something in the web view that sends nothing else.
    Acted {},
    /// The web view has drawn `bytes` bytes since the `show` with the
    /// restoration number `restoration`.
    Ack {
        restoration: u32,
        bytes: u64,
    },
    /// The user pressed Ctrl+Break on the picture of the `show` with the
    /// restoration number `restoration`. The key has no byte, so it is no
    /// binary message.
    Break {
        restoration: u32,
    },
    /// The browser refused the page something under its content security
    /// policy: the rule, and where what it refused would have come from.
    /// Both are a page's text, of any length that a message has: what is
    /// kept of them is [`crate::policy`]'s to say.
    PolicyViolation {
        directive: String,
        blocked: String,
    },
    /// A request to select the session with the session reference
    /// `session`, and to take it.
    SessionSelect {
        id: u64,
        session: String,
    },
    /// A request to select the newest session that needs attention, and to
    /// take it. The page names none: which it is, the library says.
    AttentionJump {
        id: u64,
    },
    /// A request to take control of the session with the session
    /// reference `session`, made on its take control screen.
    SessionTakeControl {
        id: u64,
        session: String,
    },
    /// A request to acknowledge the attention of the session with the
    /// session reference `session`, to which its user came back, once it is
    /// viewed.
    SessionAcknowledge {
        id: u64,
        session: String,
    },
    /// A request to paste into the session `session`, as the `show` with
    /// the number `restoration` drew it. Its text follows in a [`Part`].
    Paste {
        id: u64,
        session: String,
        restoration: u32,
    },
    Part(Part),
    /// A request for the screen and history of the session with the
    /// session reference `session`, as plain text in parts.
    SnapshotTake {
        id: u64,
        session: String,
    },
    /// A request for the clipboard copy of the session with the session
    /// reference `session`, as text in parts.
    ClipboardPull {
        id: u64,
        session: String,
    },
    /// The web view took the part `number` of what the request `id` gives,
    /// and every one before it.
    PartAck {
        id: u64,
        number: u32,
    },
    /// A request to save one field of a session's annotations.
    AnnotationsSet(AnnotationsSet),
    /// A request to delete the session with the session reference
    /// `session`, as `offer`, which its confirmation showed.
    SessionDelete {
        id: u64,
        session: String,
        offer: Offered,
    },
    /// A request to give the command with the ID `command` the key named
    /// `key`, taking it from the command that has it only to `replace` it.
    BindingSet {
        id: u64,
        command: String,
        key: String,
        replace: bool,
    },
    /// A request to take the key named `key` from the command with the ID
    /// `command`.
    BindingRemove {
        id: u64,
        command: String,
        key: String,
    },
    /// A request to give the command with the ID `command` its default keys
    /// again, or every command when it is null.
    BindingReset {
        id: u64,
        #[serde(deserialize_with = "Option::deserialize")]
        command: Option<String>,
    },
    PreferenceSet(PreferenceSet),
    /// A request to pair with a relay.
    RelayPair(RelayPair),
    /// A request to change a relay's name, its address or both.
    RelayEdit(RelayEdit),
    /// A request to close the link of the relay with the key `relay`, and
    /// to dial it no more.
    RelayDisconnect {
        id: u64,
        relay: Key,
    },
    /// A request to dial the relay with the key `relay` now.
    RelayReconnect {
        id: u64,
        relay: Key,
    },
    /// A request to forget the relay with the key `relay`.
    RelayForget {
        id: u64,
        relay: Key,
    },
    /// The web view shows the toast with the number `toast` in full.
    ToastShown {
        toast: u64,
    },
    /// The web view has no clear spot for the toast with the number
    /// `toast`. It is `held` back when its Snapshot mode is why.
    ToastBlocked {
        toast: u64,
        held: bool,
    },
    /// The user of the web view dismissed the toast with the number
    /// `toast`.
    ToastDismissed {
        toast: u64,
    },
    /// The user of the web view tapped the notification that carried the
    /// number `notification`, while its page was open.
    NotificationTap {
        notification: u64,
    },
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
    /// A request to turn off the notifications of the paired browser with
    /// the browser ID `browser`, which may be the web view's own. No
    /// request turns another browser's notifications on.
    BrowserMute {
        id: u64,
        browser: String,
    },
    /// A request for the key this browser subscribes with.
    NotificationsKey {
        id: u64,
    },
    /// A request to turn this browser's notifications on: where they are
    /// sent, the keys they are sealed for, and whether the page made the
    /// subscription again by itself, for one that its push service ended.
    NotificationsOn {
        id: u64,
        endpoint: String,
        key: String,
        secret: String,
        renewal: bool,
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

/// One part of the content of the request with the number `id`.
#[derive(Debug, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Part {
    pub(crate) id: u64,
    /// Which part it is, from 0.
    pub(crate) number: u32,
    pub(crate) text: String,
    /// No part follows it.
    pub(crate) last: bool,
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
    /// Which page it is.
    page: PageId,
    /// The session it showed last. A field that may be null must still be
    /// there, here and below.
    #[serde(deserialize_with = "Option::deserialize")]
    session: Option<String>,
    #[serde(deserialize_with = "Option::deserialize")]
    notification: Option<u64>,
    report: Report,
}

impl Hello {
    /// What the web view reports of itself as it starts.
    pub(crate) fn report(&self) -> showing::Report {
        self.report.shown()
    }

    /// Whether the user opened the page, or reloaded it by hand.
    pub(crate) fn by_user(&self) -> bool {
        self.opened == Opened::User
    }

    /// Whether the page connected again by itself, and no user opened it.
    pub(crate) fn by_itself(&self) -> bool {
        self.opened == Opened::Itself
    }

    /// Whether the page can be seen as it starts.
    pub(crate) fn visible(&self) -> bool {
        self.report.visible()
    }

    /// The identifier that the page made for itself.
    pub(crate) fn page(&self) -> &str {
        &self.page.0
    }

    /// The number of the notification whose tap opened the page, when
    /// the page says that one did. A number that comes with any other
    /// reason to connect is not acted on.
    pub(crate) fn tapped(&self) -> Option<u64> {
        self.notification
            .filter(|_| self.opened == Opened::Notification)
    }

    /// The session that the page showed last, when it connected again by
    /// itself.
    pub(crate) fn returns_to(&self) -> Option<&str> {
        self.session.as_deref().filter(|_| self.by_itself())
    }
}

/// The identifier of a page: 32 hexadecimal digits in lower case, which
/// the page makes at random for each web view that it shows. No other page
/// is told it.
#[derive(Debug, Deserialize, Eq, PartialEq)]
#[serde(try_from = "String")]
struct PageId(String);

impl TryFrom<String> for PageId {
    type Error = &'static str;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        let digit = |byte: u8| matches!(byte, b'0'..=b'9' | b'a'..=b'f');
        let is = text.len() == 32 && text.bytes().all(digit);
        is.then_some(Self(text)).ok_or("no identifier of a page")
    }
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
pub(crate) struct Report {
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

/// The size a web view has room for: one that a session can have, so
/// that a session is shown at exactly the size its web view reported.
#[derive(Debug, Deserialize, Eq, PartialEq)]
#[serde(try_from = "Room")]
struct Size {
    columns: u16,
    rows: u16,
}

/// The fewest and the most columns, and the most rows, of a session: the
/// session daemon's own bounds, which a session of any size is held to.
const COLUMNS: (u16, u16) = (2, 500);
const ROWS_MOST: u16 = 200;

/// A size as a web view writes it.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Room {
    columns: u16,
    rows: u16,
}

impl TryFrom<Room> for Size {
    type Error = &'static str;

    fn try_from(Room { columns, rows }: Room) -> Result<Self, Self::Error> {
        let (fewest, most) = COLUMNS;
        let fits = (fewest..=most).contains(&columns) && (1..=ROWS_MOST).contains(&rows);
        fits.then_some(Self { columns, rows })
            .ok_or("no session has this size")
    }
}

impl Report {
    /// Whether the page can be seen, whatever covers its session.
    pub(crate) fn visible(&self) -> bool {
        self.visible
    }

    /// It as the monitor library is told of it. A page that cannot be
    /// seen covers its session whatever else it says, and has no focus.
    /// One that is scrolled back shows older output, so its session is
    /// seen at most.
    pub(crate) fn shown(&self) -> showing::Report {
        showing::Report {
            presence: self.presence.said().min(self.most()),
            focused: self.focused && self.visible,
            size: self.size.as_ref().map(|size| (size.columns, size.rows)),
            visible: self.visible,
        }
    }

    /// The most that the page shows of its session, whatever it says.
    fn most(&self) -> showing::Presence {
        match (self.visible, self.scrolled) {
            (false, _) => showing::Presence::Covered,
            (true, true) => showing::Presence::Glanced,
            (true, false) => showing::Presence::Viewed,
        }
    }
}

impl Presence {
    /// What the page says of its session, as the monitor library is told.
    fn said(&self) -> showing::Presence {
        match self {
            Self::Covered => showing::Presence::Covered,
            Self::Glanced => showing::Presence::Glanced,
            Self::Viewed => showing::Presence::Viewed,
        }
    }
}

/// The message `text` holds. None for a protocol violation.
pub(crate) fn read(text: &str) -> Option<Message> {
    serde_json::from_str(text).ok()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// The `hello` of the protocol's example.
    pub(crate) const HELLO: &str = r#"{"type":"hello","opened":"user","page":"00112233445566778899aabbccddeeff","session":null,"notification":null,"report":{"visible":true,"focused":true,"presence":"viewed","size":{"columns":120,"rows":40},"scrolled":false,"highlighted":null}}"#;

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
            "report",
            "acted",
            "ack",
            "break",
            "policy_violation",
            "session_select",
            "attention_jump",
            "session_take_control",
            "paste",
            "part",
            "snapshot_take",
            "clipboard_pull",
            "part_ack",
            "annotations_set",
            "session_delete",
            "binding_set",
            "binding_remove",
            "binding_reset",
            "preference_set",
            "relay_pair",
            "relay_edit",
            "relay_disconnect",
            "relay_reconnect",
            "relay_forget",
            "pairing_start",
            "pairing_approve",
            "pairing_cancel",
            "browser_rename",
            "browser_revoke",
            "browser_mute",
            "session_acknowledge",
            "notifications_key",
            "notifications_on",
            "notifications_off",
            "notifications_hide_names",
            "passkey_begin",
            "passkey_add",
            "passkey_revoke",
            "toast_shown",
            "toast_blocked",
            "toast_dismissed",
            "notification_tap",
        ];
        for kind in read {
            assert!(knows(kind), "{kind}");
        }
        for kind in ["sign_in", "relay_list", "show", "result", ""] {
            assert!(!knows(kind), "{kind}");
        }
        // WSEL-10 (supplement): there is no other, so none that stops the
        // web monitor. A message of an unknown type names those there are.
        let unknown = serde_json::from_str::<Message>(r#"{"type":"stop"}"#).unwrap_err();
        let unknown = unknown.to_string();
        let mut known: Vec<_> = unknown.split('`').skip(3).step_by(2).collect();
        let mut read = read.to_vec();
        known.sort_unstable();
        read.sort_unstable();
        assert_eq!(known, read, "{unknown}");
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
        let size = |columns, rows| Size { columns, rows };
        let page = || PageId("00112233445566778899aabbccddeeff".to_owned());
        let user = Hello {
            opened: Opened::User,
            page: page(),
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
            page: page(),
            session: Some("0b7c".to_owned()),
            notification: Some(7),
            report: report(Presence::Covered, None, Some("1c")),
        };
        assert_eq!(read(&other), Some(Message::Hello(notified)));
        let itself = HELLO.replace("\"user\"", "\"itself\"");
        assert!(read(&itself.replace("viewed", "glanced")).is_some());
    }

    /// Only a page that connected again by itself comes back to a session:
    /// the one it names, if it names one. Each says which page it is.
    #[test]
    fn wloss_10_only_a_page_that_connects_by_itself_comes_back_to_its_session() {
        for (opened, session, back) in [
            ("itself", "\"0b7c\"", Some("0b7c")),
            ("itself", "null", None),
            ("user", "\"0b7c\"", None),
            ("notification", "\"0b7c\"", None),
        ] {
            let hello = HELLO
                .replace("\"user\"", &format!("\"{opened}\""))
                .replace("\"session\":null", &format!("\"session\":{session}"));
            let Some(Message::Hello(hello)) = read(&hello) else {
                panic!("{hello}");
            };
            assert_eq!(hello.returns_to(), back, "{opened} {session}");
            assert_eq!(hello.page(), "00112233445566778899aabbccddeeff");
        }
    }

    /// A `notification_tap` has the notification's number and nothing
    /// else: a whole number from 0.
    #[test]
    fn a_notification_tap_is_read_as_the_protocol_says() {
        let tap =
            |number: &str| format!(r#"{{"type":"notification_tap","notification":{number}}}"#);
        let read = |text: &str| serde_json::from_str::<Message>(text).ok();
        for number in [0, 7, 9_007_199_254_740_991] {
            let tapped = Message::NotificationTap {
                notification: number,
            };
            assert_eq!(read(&tap(&number.to_string())), Some(tapped));
        }
        for number in ["null", "-1", "1.5", "\"7\"", "[7]", "true"] {
            assert_eq!(read(&tap(number)), None, "{number}");
        }
        assert_eq!(read(r#"{"type":"notification_tap"}"#), None);
        let more = r#"{"type":"notification_tap","notification":7,"session":"0b7c"}"#;
        assert_eq!(read(more), None);
    }

    /// The number of a notification is acted on only when the page says
    /// that a tap on one opened it.
    #[test]
    fn a_notifications_number_counts_only_for_a_page_that_a_tap_opened() {
        for (opened, number, tapped) in [
            ("notification", "7", Some(7)),
            ("notification", "0", Some(0)),
            (
                "notification",
                "9007199254740991",
                Some(9_007_199_254_740_991),
            ),
            ("notification", "null", None),
            ("user", "7", None),
            ("itself", "7", None),
            ("user", "null", None),
        ] {
            let hello = HELLO.replace("\"user\"", &format!("\"{opened}\"")).replace(
                "\"notification\":null",
                &format!("\"notification\":{number}"),
            );
            let Some(Message::Hello(hello)) = read(&hello) else {
                panic!("no hello: {hello}");
            };
            assert_eq!(hello.tapped(), tapped, "{opened} {number}");
        }
    }

    /// `ping` and `pong` have no field but their type.
    #[test]
    fn a_ping_and_a_pong_have_no_fields() {
        assert_eq!(read("{\"type\":\"ping\"}"), Some(Message::Ping {}));
        assert_eq!(read(" {\"type\": \"pong\"} "), Some(Message::Pong {}));
        assert_eq!(read("{\"type\":\"ping\",\"id\":1}"), None);
        assert_eq!(read("{\"type\":\"pong\",\"type\":\"pong\"}"), None);
    }

    /// A `paste` has a number, a session and a restoration number, and a
    /// `part` a number, its place, its text and whether it is the last,
    /// each once and nothing else.
    #[test]
    fn a_paste_and_its_part_are_read_as_the_protocol_says() {
        let paste = r#"{"type":"paste","id":7,"session":"0b7c","restoration":2}"#;
        let begun = Message::Paste {
            id: 7,
            session: "0b7c".to_owned(),
            restoration: 2,
        };
        assert_eq!(read(paste), Some(begun));
        let part = r#"{"type":"part","id":7,"number":0,"text":"a\r\nb","last":true}"#;
        let one = Part {
            id: 7,
            number: 0,
            text: "a\r\nb".to_owned(),
            last: true,
        };
        assert_eq!(read(part), Some(Message::Part(one)));
        for (text, field, wrong) in [
            (paste, "\"id\":7,", ""),
            (paste, "\"session\":\"0b7c\",", ""),
            (paste, ",\"restoration\":2", ""),
            (paste, ":2", ":4294967296"),
            (paste, ":2", ":2,\"text\":\"a\""),
            (part, "\"id\":7,", ""),
            (part, "\"number\":0,", ""),
            (part, ",\"last\":true", ""),
            (part, "true", "null"),
            (part, "true", "true,\"rows\":[]"),
            (part, "a\\r", "\\ud800"),
        ] {
            let changed = text.replacen(field, wrong, 1);
            assert_ne!(changed, text, "{field}");
            assert_eq!(read(&changed), None, "{changed}");
        }
    }

    /// The requests that change the key bindings have a number, a command and
    /// what the protocol says of each, once and nothing else. Only a reset may
    /// name no command, and says so.
    #[test]
    fn the_binding_requests_are_read_as_the_protocol_says() {
        let (exit, key) = ("exit".to_owned(), "Ctrl+U".to_owned());
        let set = r#"{"type":"binding_set","id":7,"command":"exit","key":"Ctrl+U","replace":true}"#;
        let remove = r#"{"type":"binding_remove","id":7,"command":"exit","key":"Ctrl+U"}"#;
        let reset = r#"{"type":"binding_reset","id":7,"command":"exit"}"#;
        let reads = [
            (
                set,
                Message::BindingSet {
                    id: 7,
                    command: exit.clone(),
                    key: key.clone(),
                    replace: true,
                },
            ),
            (
                remove,
                Message::BindingRemove {
                    id: 7,
                    command: exit.clone(),
                    key,
                },
            ),
            (
                reset,
                Message::BindingReset {
                    id: 7,
                    command: Some(exit),
                },
            ),
        ];
        for (text, message) in reads {
            assert_eq!(read(text), Some(message));
        }
        let every = Message::BindingReset {
            id: 7,
            command: None,
        };
        assert_eq!(read(&reset.replace("\"exit\"", "null")), Some(every));
        for (text, part, wrong) in [
            (set, "\"id\":7,", ""),
            (set, "\"command\":\"exit\",", ""),
            (set, "\"key\":\"Ctrl+U\",", ""),
            (set, ",\"replace\":true", ""),
            (set, "\"exit\"", "null"),
            (set, "\"Ctrl+U\"", "null"),
            (set, "true", "null"),
            (set, "true", "true,\"other\":1"),
            (remove, "\"id\":7", "\"id\":-1"),
            (remove, ",\"key\":\"Ctrl+U\"", ""),
            (remove, "\"exit\"", "null"),
            (remove, "\"Ctrl+U\"", "\"Ctrl+U\",\"replace\":true"),
            (reset, "\"id\":7,", ""),
            (reset, ",\"command\":\"exit\"", ""),
            (reset, "\"exit\"", "7"),
            (reset, "\"exit\"", "\"exit\",\"key\":\"Ctrl+U\""),
        ] {
            let changed = text.replacen(part, wrong, 1);
            assert_ne!(changed, text);
            assert_eq!(read(&changed), None, "{changed}");
        }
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

    /// A request to turn a browser's notifications off has a number and a
    /// browser ID, each once and nothing else: nothing in it says on.
    #[test]
    fn a_browser_mute_is_read_as_the_protocol_says() {
        let text = r#"{"type":"browser_mute","id":7,"browser":"5f2c91ab"}"#;
        let mute = Message::BrowserMute {
            id: 7,
            browser: "5f2c91ab".to_owned(),
        };
        assert_eq!(read(text), Some(mute));
        for (part, wrong) in [
            ("\"id\":7,", ""),
            (",\"browser\":\"5f2c91ab\"", ""),
            ("\"id\":7", "\"id\":-1"),
            ("\"id\":7", "\"id\":7,\"id\":8"),
            ("\"5f2c91ab\"", "null"),
            ("\"5f2c91ab\"", "1"),
            ("\"5f2c91ab\"", "\"5f2c91ab\",\"browser\":\"5f2c91ab\""),
            ("\"5f2c91ab\"", "\"5f2c91ab\",\"on\":true"),
            ("\"5f2c91ab\"", "\"5f2c91ab\",\"notifications\":true"),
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
        let on = r#"{"type":"notifications_on","id":2,"endpoint":"https://a/b","key":"BA","secret":"cQ","renewal":false}"#;
        let off = r#"{"type":"notifications_off","id":3}"#;
        let hide = r#"{"type":"notifications_hide_names","id":4,"hide":true}"#;
        assert_eq!(read(key), Some(Message::NotificationsKey { id: 1 }));
        let turned_on = Message::NotificationsOn {
            id: 2,
            endpoint: "https://a/b".to_owned(),
            key: "BA".to_owned(),
            secret: "cQ".to_owned(),
            renewal: false,
        };
        assert_eq!(read(on), Some(turned_on));
        let renewed = read(&on.replace("false", "true"));
        assert!(matches!(
            renewed,
            Some(Message::NotificationsOn { renewal: true, .. })
        ));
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
            (on, ",\"renewal\":false", ""),
            (on, "false", "0"),
            (on, "false", "\"false\""),
            (on, "false", "null"),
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

    /// The report of [`HELLO`], alone.
    const REPORT: &str = r#"{"type":"report","visible":true,"focused":true,"presence":"viewed","size":{"columns":120,"rows":40},"scrolled":false,"highlighted":null}"#;

    /// A `report` has the six fields of a `hello`'s report and no other,
    /// and says what that one says.
    #[test]
    fn a_report_is_read_as_the_protocol_says() {
        let Some(Message::Hello(hello)) = read(HELLO) else {
            panic!("the protocol's hello");
        };
        let Some(Message::Report(report)) = read(REPORT) else {
            panic!("the protocol's report");
        };
        assert_eq!(report, hello.report);
        assert_eq!(report.shown(), hello.report());
        for (part, wrong) in [
            ("\"visible\":true,", ""),
            ("\"focused\":true,", ""),
            ("\"presence\":\"viewed\",", ""),
            ("\"size\":{\"columns\":120,\"rows\":40},", ""),
            ("\"scrolled\":false,", ""),
            (",\"highlighted\":null", ""),
            ("\"visible\":true,", "\"visible\":true,\"id\":1,"),
            ("\"visible\":true,", "\"visible\":1,"),
            ("viewed", "seen"),
            ("\"rows\":40", "\"rows\":40,\"rows\":40"),
        ] {
            assert!(REPORT.contains(part), "{part}");
            assert_eq!(read(&REPORT.replacen(part, wrong, 1)), None, "{wrong}");
        }
    }

    /// A size is one a session can have: 2 to 500 columns and 1 to 200
    /// rows. Any other is a violation, in a `report` and in a `hello`.
    #[test]
    fn a_size_is_one_that_a_session_can_have() {
        let sized = |text: &str, columns: u32, rows: u32| {
            let size = format!("{{\"columns\":{columns},\"rows\":{rows}}}");
            read(&text.replace("{\"columns\":120,\"rows\":40}", &size))
        };
        for (columns, rows) in [(2, 1), (500, 200), (2, 200), (500, 1), (80, 24)] {
            let Some(Message::Report(report)) = sized(REPORT, columns, rows) else {
                panic!("{columns} by {rows}");
            };
            let size = Some((columns as u16, rows as u16));
            assert_eq!(report.shown().size, size);
            assert!(sized(HELLO, columns, rows).is_some(), "{columns} by {rows}");
        }
        for (columns, rows) in [
            (1, 24),
            (0, 24),
            (501, 24),
            (80, 0),
            (80, 201),
            (65_536, 24),
        ] {
            assert_eq!(sized(REPORT, columns, rows), None, "{columns} by {rows}");
            assert_eq!(sized(HELLO, columns, rows), None, "{columns} by {rows}");
        }
        let none = REPORT.replace("{\"columns\":120,\"rows\":40}", "null");
        let Some(Message::Report(report)) = read(&none) else {
            panic!("no room");
        };
        assert_eq!(report.shown().size, None);
        let extra = "{\"columns\":120,\"rows\":40,\"pixels\":1}";
        let more = REPORT.replace("{\"columns\":120,\"rows\":40}", extra);
        assert_eq!(read(&more), None);
    }

    /// What a report says of the session's presence: as the page names
    /// it, but covered while the page cannot be seen, and seen at most
    /// while it is scrolled back. Focus needs a page that can be seen.
    #[test]
    fn a_page_that_is_hidden_or_scrolled_back_does_not_view_its_session() {
        use showing::Presence::{Covered, Glanced, Viewed};
        let shown = |presence: &str, visible: bool, scrolled: bool, focused: bool| {
            let report = REPORT
                .replace("viewed", presence)
                .replace("\"visible\":true", &format!("\"visible\":{visible}"))
                .replace("\"scrolled\":false", &format!("\"scrolled\":{scrolled}"))
                .replace("\"focused\":true", &format!("\"focused\":{focused}"));
            let Some(Message::Report(report)) = read(&report) else {
                panic!("{report}");
            };
            let shown = report.shown();
            assert_eq!(shown.size, Some((120, 40)));
            (shown.presence, shown.focused)
        };
        for (named, presence) in [
            ("covered", Covered),
            ("glanced", Glanced),
            ("viewed", Viewed),
        ] {
            assert_eq!(shown(named, true, false, true), (presence, true));
            assert_eq!(shown(named, true, false, false), (presence, false));
            assert_eq!(shown(named, false, false, true), (Covered, false));
            assert_eq!(shown(named, false, true, false), (Covered, false));
            let scrolled = presence.min(Glanced);
            assert_eq!(shown(named, true, true, true), (scrolled, true));
        }
    }

    /// An `ack` names a restoration and a count of bytes, and a
    /// `session_select`, a `session_take_control` and a
    /// `session_acknowledge` have a number and a session reference, each once and nothing else.
    #[test]
    fn an_ack_and_a_session_select_are_read_as_the_protocol_says() {
        let ack = r#"{"type":"ack","restoration":4294967295,"bytes":18211}"#;
        let select = r#"{"type":"session_select","id":7,"session":"0b7c"}"#;
        let acked = Message::Ack {
            restoration: u32::MAX,
            bytes: 18_211,
        };
        assert_eq!(read(ack), Some(acked));
        let selected = Message::SessionSelect {
            id: 7,
            session: "0b7c".to_owned(),
        };
        assert_eq!(read(select), Some(selected));
        let take = r#"{"type":"session_take_control","id":8,"session":"0b7c"}"#;
        let taken = Message::SessionTakeControl {
            id: 8,
            session: "0b7c".to_owned(),
        };
        assert_eq!(read(take), Some(taken));
        let back = r#"{"type":"session_acknowledge","id":9,"session":"0b7c"}"#;
        let acknowledged = Message::SessionAcknowledge {
            id: 9,
            session: "0b7c".to_owned(),
        };
        assert_eq!(read(back), Some(acknowledged));
        let jump = r#"{"type":"attention_jump","id":10}"#;
        assert_eq!(read(jump), Some(Message::AttentionJump { id: 10 }));
        for (whole, part, wrong) in [
            (jump, ",\"id\":10", ""),
            (jump, "10", "null"),
            (jump, "}", ",\"session\":\"0b7c\"}"),
            (take, "\"id\":8,", ""),
            (take, ",\"session\":\"0b7c\"", ""),
            (take, "\"0b7c\"", "null"),
            (take, "\"id\":8", "\"id\":-8"),
            (take, "}", ",\"session\":\"0b7c\"}"),
            (take, "}", ",\"restoration\":1}"),
            (back, "\"id\":9,", ""),
            (back, ",\"session\":\"0b7c\"", ""),
            (back, "\"0b7c\"", "null"),
            (back, "}", ",\"restoration\":1}"),
            (ack, "\"restoration\":4294967295,", ""),
            (ack, ",\"bytes\":18211", ""),
            (ack, "4294967295", "4294967296"),
            (ack, "4294967295", "-1"),
            (ack, "18211", "-1"),
            (ack, "18211", "1.5"),
            (ack, "18211", "\"18211\""),
            (ack, "}", ",\"id\":1}"),
            (ack, "}", ",\"bytes\":1}"),
            (select, "\"id\":7,", ""),
            (select, ",\"session\":\"0b7c\"", ""),
            (select, "\"0b7c\"", "null"),
            (select, "\"0b7c\"", "7"),
            (select, "\"id\":7", "\"id\":-7"),
            (select, "}", ",\"session\":\"0b7c\"}"),
            (select, "}", ",\"take\":true}"),
        ] {
            assert!(whole.contains(part), "{part}");
            assert_eq!(read(&whole.replacen(part, wrong, 1)), None, "{wrong}");
        }
    }

    /// WSEL-11: a `session_delete` has a number, a session reference and
    /// one of the two offers, each once and nothing else. Without an offer,
    /// or with a word that is none, it asks for nothing.
    #[test]
    fn wsel_11_a_delete_names_one_of_the_two_offers() {
        let delete = r#"{"type":"session_delete","id":7,"session":"0b7c","offer":"terminate"}"#;
        for (word, offer) in [
            ("terminate", Offered::Terminate),
            ("remove", Offered::Remove),
        ] {
            let deleted = Message::SessionDelete {
                id: 7,
                session: "0b7c".to_owned(),
                offer,
            };
            assert_eq!(read(&delete.replace("terminate", word)), Some(deleted));
        }
        for (part, wrong) in [
            (",\"offer\":\"terminate\"", ""),
            ("\"terminate\"", "\"pending\""),
            ("\"terminate\"", "\"Terminate and remove\""),
            ("\"terminate\"", "null"),
            ("\"id\":7,", ""),
            ("\"0b7c\"", "null"),
            ("}", ",\"offer\":\"remove\"}"),
            ("}", ",\"again\":true}"),
        ] {
            assert!(delete.contains(part), "{part}");
            assert_eq!(read(&delete.replacen(part, wrong, 1)), None, "{wrong}");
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
            ("\"columns\":120", "\"columns\":501"),
            ("\"notification\":null", "\"notification\":-1"),
            ("\"session\":null", "\"session\":1"),
            ("\"page\":\"00112233445566778899aabbccddeeff\",", ""),
            ("\"00112233445566778899aabbccddeeff\"", "null"),
            (
                "00112233445566778899aabbccddeeff",
                "00112233445566778899aabbccddeef",
            ),
            (
                "00112233445566778899aabbccddeeff",
                "00112233445566778899aabbccddeeff0",
            ),
            (
                "00112233445566778899aabbccddeeff",
                "00112233445566778899AABBCCDDEEFF",
            ),
            (
                "00112233445566778899aabbccddeeff",
                "00112233445566778899aabbccddeefg",
            ),
        ] {
            assert!(HELLO.contains(part), "{part}");
            let changed = HELLO.replacen(part, wrong, 1);
            assert_eq!(read(&changed), None, "{changed}");
        }
    }
}
