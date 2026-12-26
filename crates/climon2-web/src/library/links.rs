//! The relays of the monitor as web views are told of them (#1408;
//! resolutions #1135 and #1139, items 26 and 27; web view protocol,
//! `relays`), and the toast of a link that went down (toasts.md, "Link
//! toasts").
//!
//! - A relay is named to a web view by its public key, which is also the
//!   first half of the session reference of each of its sessions, and by
//!   the name that this web monitor remembers it by. Nothing a session
//!   says is in the message.
//! - What the links dialog shows of a relay is told with it (#1409): the
//!   state of its link as the library words it, the release, the address,
//!   the days, the key fingerprint, why its link is down, and which relay
//!   commands apply to it now. Which apply is decided here and nowhere in
//!   the page. Each text is cut so that every relay a home remembers fits
//!   one message.
//! - Whether a relay's link is down is decided here and nowhere in the
//!   page, by the terminal interface's rule (chrome.md, "The links slot"):
//!   one its user disconnected is not down, nor is one that is dialled.
//! - A link that was up and went down, for any reason but its user's
//!   disconnect, raises one toast for every web view, as does a relay
//!   that is marked `Pair again`. The toast names the relay apart from
//!   its text. The toast of a pairing store that cannot be read is not
//!   raised yet: web views are told that changes are not followed.
use super::{
    library::{
        Action, HolderId, Look, Monitor, Offers, PublicKey, RelayView, SessionState,
        Toasting as Does,
    },
    stepped::Stepped,
    viewers::Viewers,
    word,
};
use crate::{board::within, socket::MESSAGE_MOST};
use climon2_core::pairing::MAX_PAIRINGS;
use serde_json::{Value, json};

/// The most bytes that a relay's name takes in a message, as JSON.
pub(super) const NAME_MOST: usize = 256;

/// The most bytes that a relay's address takes in a message, as JSON: an
/// address as long as a web view may send one is told whole.
const ADDRESS_MOST: usize = 256;

/// The most bytes of why a link is down, and what happens next.
const REASON_MOST: usize = 120;

/// The most bytes of the release that a relay named.
const VERSION_MOST: usize = 24;

/// The most bytes of a key fingerprint, and of a day.
const FINGERPRINT_MOST: usize = 40;
const DAY_MOST: usize = 12;

/// More than a row takes without those texts: the key, the state in both
/// its forms, the commands and the names of the fields.
const ROW_REST: usize = 300;

/// A row at its largest.
const ROW_MOST: usize = NAME_MOST
    + ADDRESS_MOST
    + REASON_MOST
    + VERSION_MOST
    + FINGERPRINT_MOST
    + 2 * DAY_MOST
    + ROW_REST;

/// More than a message takes around its rows.
const AROUND: usize = 64;

/// Every relay that a home remembers fits one message, each row at its
/// largest.
const _: () = assert!(MAX_PAIRINGS * ROW_MOST + AROUND <= MESSAGE_MOST);

/// The public key of `relay` as web views name it: in hexadecimal.
pub(super) fn key(relay: &PublicKey) -> String {
    let bytes = relay.as_bytes().iter();
    bytes.map(|byte| format!("{byte:02x}")).collect()
}

/// Whether `relay`'s link is down. One its user disconnected is not, though
/// the library says why it is not linked.
fn down(relay: &RelayView) -> bool {
    relay.down.is_some() && relay.value != Some(SessionState::LinkDisconnected)
}

/// What the monitor says of its relays that web views are told of.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(super) struct Links {
    /// Every remembered relay, in the links dialog's order.
    relays: Vec<RelayView>,
    /// Whether the monitor cannot follow changes to its pairing store.
    notice: bool,
}

impl Links {
    pub(super) fn of(monitor: &Monitor) -> Self {
        Self {
            relays: monitor.relays(),
            notice: monitor.store_notice().is_some(),
        }
    }

    /// The `relays` message.
    pub(super) fn message(&self) -> String {
        let rows: Vec<Value> = self.relays.iter().map(row).collect();
        json!({ "type": "relays", "rows": rows, "notice": self.notice }).to_string()
    }
}

/// The state of `relay`'s link as one word of a closed set, by which a
/// web view colours it.
fn state(relay: &RelayView) -> &'static str {
    relay.value.map_or("linked", word)
}

/// The relay commands that apply to `relay` now, in the order of the links
/// dialog's buttons (links-dialog.md, "Relay commands"). One that forgot
/// this home is paired with again, in place of pairing with a new one.
fn commands(relay: &RelayView) -> Vec<&'static str> {
    let Offers {
        disconnect,
        reconnect,
        pair_again,
    } = relay.offers;
    let offered = [
        (!pair_again, "pair"),
        (pair_again, "pair_again"),
        (true, "edit"),
        (disconnect, "disconnect"),
        (reconnect, "reconnect"),
        (true, "forget"),
    ];
    let applying = offered.into_iter().filter(|(applies, _)| *applies);
    applying.map(|(_, command)| command).collect()
}

fn row(relay: &RelayView) -> Value {
    let cut = |text: &Option<String>, most| text.as_deref().map(|text| within(text, most));
    json!({
        "relay": key(&relay.relay),
        "name": within(&relay.name, NAME_MOST),
        "down": down(relay),
        "state": state(relay),
        "label": relay.state,
        "version": cut(&relay.release, VERSION_MOST),
        "address": within(&relay.address, ADDRESS_MOST),
        "last_linked": within(&relay.last_linked, DAY_MOST),
        "fingerprint": within(&relay.fingerprint, FINGERPRINT_MOST),
        "paired": within(&relay.paired, DAY_MOST),
        "reason": cut(&relay.down, REASON_MOST),
        "commands": commands(relay),
    })
}

/// The states a link that was up never goes down to on its own: its
/// user's disconnect and a dial its user asked for.
const ASKED: [SessionState; 2] = [SessionState::LinkDisconnected, SessionState::Dialling];

/// What the state of each relay's link was when last heard, none for one
/// that was linked.
#[derive(Debug, Default)]
pub(super) struct Watch(Vec<(PublicKey, Option<SessionState>)>);

impl Watch {
    /// The relays of `relays` whose toast is to be raised, against what
    /// was heard before, each by its name and the state its link is in
    /// now; then remembers them.
    pub(super) fn heard(&mut self, relays: &[RelayView]) -> Vec<(String, SessionState)> {
        let fell = relays.iter().filter_map(|relay| {
            let state = self.went_down(relay)?;
            Some((relay.name.clone(), state))
        });
        let fell = fell.collect();
        let states = relays.iter().map(|relay| (relay.relay, relay.value));
        self.0 = states.collect();
        fell
    }

    /// The state that `relay`'s link went down to, if it was linked and is
    /// down now, not as its user asked, or has just been marked `Pair
    /// again`.
    fn went_down(&self, relay: &RelayView) -> Option<SessionState> {
        let (_, before) = self.0.iter().find(|(key, _)| *key == relay.relay)?;
        let now = relay.value?;
        fell(*before, now).then_some(now)
    }
}

/// Whether a link whose state was `before`, none for linked, and is `now`
/// went down by itself or has just been marked `Pair again`.
fn fell(before: Option<SessionState>, now: SessionState) -> bool {
    let lost = before.is_none() && !ASKED.contains(&now);
    let marked = now == SessionState::PairAgain && before != Some(now);
    lost || marked
}

impl Stepped {
    /// Raises the toast of each link that went down since the step before.
    pub(super) fn links(&mut self, views: &Viewers<HolderId>) {
        let fell = self.watch.heard(&self.monitor.relays());
        for (name, state) in fell {
            self.raises(name, state, views);
        }
    }

    /// Has every web view show that the link of the relay `name` is in
    /// `state` now: one toast for all of them. With no web view there is
    /// nobody to show it.
    fn raises(&mut self, name: String, state: SessionState, views: &Viewers<HolderId>) {
        let Some(viewer) = views.views.values().next() else {
            return;
        };
        let link = Does::Link(within(&name, NAME_MOST), state);
        let events = self.acts(viewer.holder, Action::Look(Look::Toast(link)), views);
        self.hears(events);
    }
}

#[cfg(test)]
pub(super) mod tests {
    // WLINK-01 and WLINK-02 of the web monitor acceptance documents, in the
    // crate: what web views are told of the relays, and which toasts a
    // change of them raises, against relays as the monitor library lists
    // them and against a monitor of a home of the test's own, which
    // remembers a relay that it never dials. That a real link goes down is
    // proved at the Web layer (`climon2-e2e/tests/web_links.rs`). Each
    // expectation is written from chrome.md, "The links slot", toasts.md,
    // "Link toasts", and the web view protocol's `relays`.
    use super::super::{library::toast::Kind, stepped::tests::Stood, tests::uncertain};
    use super::*;
    use crate::showing::{Line, tests::VIEWED};
    use SessionState::{
        Dialling, LinkDisconnected, LinkLost, OnHold, PairAgain, RelayFull, Upgrade,
    };
    use climon2_core::pairing::{self, Pairings, PrivateKey, Relay};
    use climon2_platform::key_storage::KeyStore;
    use climon2_test_term::give_up;
    use std::path::Path;

    /// The relay with key `byte`, named `name`, as the library lists it
    /// while its link is in `value`, or linked without one: a relay that
    /// is not linked or being dialled says why, one its user disconnected
    /// too.
    fn relay(byte: u8, name: &str, value: Option<SessionState>) -> RelayView {
        let quiet = [None, Some(Dialling)].contains(&value);
        RelayView {
            relay: PublicKey::from_bytes([byte; 32]),
            name: name.to_owned(),
            state: "",
            value,
            release: None,
            address: String::new(),
            last_linked: String::new(),
            fingerprint: String::new(),
            paired: String::new(),
            down: (!quiet).then(|| "why; what next".to_owned()),
            offers: Offers::default(),
        }
    }

    fn links(relays: Vec<RelayView>, notice: bool) -> Links {
        Links { relays, notice }
    }

    fn told(links: &Links) -> Value {
        serde_json::from_str(&links.message()).unwrap()
    }

    /// What `links` tells of where a session comes from: each relay's key,
    /// name and whether its link is down, and the notice.
    fn slot(links: &Links) -> Value {
        let mut told = told(links);
        for row in told["rows"].as_array_mut().unwrap() {
            let row = row.as_object_mut().unwrap();
            row.retain(|field, _| ["relay", "name", "down"].contains(&field.as_str()));
        }
        told
    }

    /// WLINK-01, WLINK-02 (crate): web views are told of each relay by its
    /// key in hexadecimal and its remembered name, in the monitor's order,
    /// and whether its link is down: not while it is linked or dialled,
    /// nor when its user disconnected it. They are told whether changes to
    /// the pairing store are not followed.
    #[test]
    fn wlink_02_web_views_are_told_each_relay_and_whether_its_link_is_down() {
        assert_eq!(
            told(&Links::default()),
            json!({ "type": "relays", "rows": [], "notice": false })
        );
        let states = [
            (None, false),
            (Some(Dialling), false),
            (Some(LinkDisconnected), false),
            (Some(LinkLost), true),
            (Some(OnHold), true),
            (Some(RelayFull), true),
            (Some(Upgrade), true),
            (Some(PairAgain), true),
        ];
        let named = |byte: u8| format!("relay {byte}");
        let relays = states.iter().zip(1..);
        let relays = relays.map(|((value, _), byte)| relay(byte, &named(byte), *value));
        let rows = states.iter().zip(1..).map(|((_, down), byte)| {
            let key = format!("{byte:02x}").repeat(32);
            json!({ "relay": key, "name": named(byte), "down": down })
        });
        assert_eq!(
            slot(&links(relays.collect(), true)),
            json!({ "type": "relays", "rows": rows.collect::<Vec<_>>(), "notice": true })
        );
        // The library says why a relay is not linked: without that, none is down.
        let mut unexplained = relay(1, "yak", Some(LinkLost));
        unexplained.down = None;
        let unexplained = links(vec![unexplained], false);
        assert_eq!(told(&unexplained)["rows"][0]["down"], false);
    }

    /// WLINK-01 (crate): the message fits one message of the protocol
    /// whatever the relays are called, with as many as a home remembers. A
    /// name is cut with `…`.
    #[test]
    fn the_relays_always_fit_a_message() {
        let long = "\u{1}".repeat(10_000);
        let largest = |byte: u8| RelayView {
            state: "Disconnected",
            value: Some(LinkDisconnected),
            release: Some(long.clone()),
            address: long.clone(),
            last_linked: long.clone(),
            fingerprint: long.clone(),
            paired: long.clone(),
            down: Some(long.clone()),
            offers: Offers {
                disconnect: true,
                reconnect: true,
                pair_again: true,
            },
            ..relay(byte, &long, None)
        };
        let relays = (0..MAX_PAIRINGS).map(|byte| largest(byte as u8));
        let all = links(relays.collect(), true);
        let size = all.message().len();
        assert!(size <= MESSAGE_MOST, "{size}");
        let rows = told(&all)["rows"].as_array().unwrap().clone();
        assert_eq!(rows.len(), MAX_PAIRINGS);
        let name = rows[0]["name"].as_str().unwrap();
        assert_eq!(name, format!("{}…", "\u{1}".repeat(42)));
        let short = "\"".repeat(NAME_MOST / 2);
        let whole = links(vec![relay(1, &short, None)], false);
        assert_eq!(told(&whole)["rows"][0]["name"], short);
        // A row at its largest is within what the limit counts for it.
        let row = row(&largest(1));
        let size = row.to_string().len();
        assert!(size <= ROW_MOST, "{size}");
        // Each text is cut to its own most, and says so.
        let cut = |most: usize| format!("{}…", "\u{1}".repeat((most - 3) / 6));
        for (field, most) in [
            ("address", ADDRESS_MOST),
            ("reason", REASON_MOST),
            ("version", VERSION_MOST),
            ("fingerprint", FINGERPRINT_MOST),
            ("last_linked", DAY_MOST),
            ("paired", DAY_MOST),
        ] {
            assert_eq!(row[field], cut(most), "{field}");
        }
        // An address as long as a web view may send one is told whole.
        let typed = "a".repeat(crate::linking::TYPED_MOST);
        let whole = RelayView {
            address: typed.clone(),
            ..relay(1, "yak", None)
        };
        assert_eq!(super::row(&whole)["address"], typed);
    }

    /// WLINK-04 (crate): a row holds what the links dialog shows of a
    /// relay, as the library says it: the state in its words and as one
    /// word of the closed set, the release, the address, the days, the key
    /// fingerprint and why the link is down. What it has not is null.
    #[test]
    fn wlink_04_a_row_holds_what_the_links_dialog_shows() {
        let lost = RelayView {
            state: "Link lost",
            release: Some("0.9.0".to_owned()),
            address: "yak.lan:7222".to_owned(),
            last_linked: "2026-12-10".to_owned(),
            fingerprint: "630d:cd29".to_owned(),
            paired: "2026-11-30".to_owned(),
            offers: Offers {
                disconnect: true,
                ..Offers::default()
            },
            ..relay(1, "yak", Some(LinkLost))
        };
        assert_eq!(
            row(&lost),
            json!({
                "relay": "01".repeat(32), "name": "yak", "down": true,
                "state": "link_lost", "label": "Link lost", "version": "0.9.0",
                "address": "yak.lan:7222", "last_linked": "2026-12-10",
                "fingerprint": "630d:cd29", "paired": "2026-11-30",
                "reason": "why; what next",
                "commands": ["pair", "edit", "disconnect", "forget"],
            })
        );
        let linked = RelayView {
            state: "Linked",
            last_linked: "never".to_owned(),
            ..relay(2, "desk", None)
        };
        let told = row(&linked);
        assert_eq!(told["state"], "linked");
        assert_eq!(told["label"], "Linked");
        assert_eq!(told["version"], Value::Null);
        assert_eq!(told["reason"], Value::Null);
        assert_eq!(told["last_linked"], "never");
        let words = [
            (Dialling, "dialling"),
            (LinkDisconnected, "link_disconnected"),
            (OnHold, "on_hold"),
            (RelayFull, "relay_full"),
            (Upgrade, "upgrade"),
            (PairAgain, "pair_again"),
        ];
        for (value, word) in words {
            assert_eq!(row(&relay(1, "yak", Some(value)))["state"], word);
        }
    }

    /// WLINK-04 (crate): the relay commands that apply to a relay are told
    /// in the order of the dialog's buttons. Pair, Edit and Forget always
    /// apply, Disconnect and Reconnect as the library offers them, and a
    /// relay that forgot this home is paired with again.
    #[test]
    fn wlink_04_the_commands_that_apply_are_told_in_the_dialogs_order() {
        let offered = |disconnect, reconnect, pair_again| {
            let offers = Offers {
                disconnect,
                reconnect,
                pair_again,
            };
            let relay = RelayView {
                offers,
                ..relay(1, "yak", None)
            };
            commands(&relay)
        };
        assert_eq!(offered(false, false, false), ["pair", "edit", "forget"]);
        assert_eq!(
            offered(true, false, false),
            ["pair", "edit", "disconnect", "forget"]
        );
        assert_eq!(
            offered(false, true, false),
            ["pair", "edit", "reconnect", "forget"]
        );
        assert_eq!(
            offered(false, false, true),
            ["pair_again", "edit", "forget"]
        );
        assert_eq!(
            offered(true, true, true),
            ["pair_again", "edit", "disconnect", "reconnect", "forget"]
        );
    }

    fn fell(name: &str, state: SessionState) -> (String, SessionState) {
        (name.to_owned(), state)
    }

    /// LNK-08, WLINK-02 (crate): a linked relay going down for each reason
    /// raises a toast of its name and its state, and one marked `Pair
    /// again` does once. A disconnect, a dial, a forget, a link coming
    /// back, a failed redial and a relay new to the list raise none.
    #[test]
    fn lnk_08_a_link_going_down_raises_a_toast() {
        let linked = [relay(1, "buildbox", None), relay(2, "yak", None)];
        let mut watch = Watch::default();
        assert_eq!(watch.heard(&linked), [], "new to the list");
        let mut new = Watch::default();
        assert_eq!(new.heard(&[relay(1, "buildbox", Some(LinkLost))]), []);
        for state in [LinkLost, OnHold, RelayFull, Upgrade, PairAgain] {
            let mut watch = Watch::default();
            watch.heard(&linked);
            let down = [relay(1, "buildbox", Some(state)), linked[1].clone()];
            assert_eq!(watch.heard(&down), [fell("buildbox", state)]);
            assert_eq!(watch.heard(&down), [], "a failed redial");
            assert_eq!(watch.heard(&linked), [], "the link back");
        }
        for state in ASKED {
            let asked = [relay(1, "buildbox", Some(state)), linked[1].clone()];
            assert_eq!(watch.heard(&asked), [], "{state:?}");
            let lost = [relay(1, "buildbox", Some(LinkLost)), linked[1].clone()];
            assert_eq!(watch.heard(&lost), [], "it was not up");
            watch.heard(&linked);
        }
        assert_eq!(watch.heard(&linked[1..]), [], "a forget");
        watch.heard(&[relay(2, "yak", Some(LinkLost))]);
        let marked = [relay(2, "yak", Some(PairAgain))];
        assert_eq!(watch.heard(&marked), [fell("yak", PairAgain)]);
        assert_eq!(watch.heard(&marked), []);
        // Both of two that go down at once, in the list's order.
        watch.heard(&linked);
        let both = [
            relay(1, "buildbox", Some(OnHold)),
            relay(2, "yak", Some(LinkLost)),
        ];
        let raised = [fell("buildbox", OnHold), fell("yak", LinkLost)];
        assert_eq!(watch.heard(&both), raised);
    }

    /// The key of the relay that the homes of these tests remember.
    pub(in crate::library) const KEY: [u8; 32] = [7; 32];

    /// Has the home at `home` remember one relay, `laptop`, which no monitor
    /// dials: its user disconnected it, or else it has `forgotten` this
    /// home.
    pub(in crate::library) fn remembers(home: &Path, forgotten: bool) {
        let record = Relay {
            name: "laptop".to_owned(),
            address: "relay.example.net:7222".to_owned(),
            relay_public_key: pairing::PublicKey::new(KEY),
            public_key: pairing::PublicKey::new([8; 32]),
            private_key: PrivateKey::new([9; 32]),
            paired_at: 1_795_000_000,
            last_linked_at: None,
            disconnected: !forgotten,
            forgotten_by_relay: forgotten,
            reconnects: 0,
        };
        let mut relays = Pairings::default();
        relays.insert(record).unwrap();
        let store = KeyStore::open(&home.join("links")).unwrap();
        pairing::save_relays(&store, &relays).unwrap();
    }

    /// A monitor whose home remembers the relay, with two web views.
    pub(in crate::library) fn two() -> (Stood, [Line; 2]) {
        let mut stood = Stood::on(|home| {
            uncertain(home);
            remembers(home, false);
        });
        let lines = [(); 2].map(|()| stood.exchange.line(VIEWED));
        stood.turn();
        (stood, lines)
    }

    /// What each web view is to show as a toast: its kind, its machine and
    /// its text.
    fn shown(stood: &Stood) -> Vec<Option<(Kind, Option<String>, String)>> {
        let monitor = &stood.stepped.monitor;
        let said = |viewer: &super::super::viewers::Viewer<HolderId>| {
            let (_, toast) = monitor.toast_for(viewer.holder)?;
            Some((toast.kind, toast.machine.clone(), toast.label.clone()))
        };
        stood.views.views.values().map(said).collect()
    }

    /// WLINK-01, WLINK-02 (crate): web views are told of the relay that the
    /// monitor's home remembers, by the key that its sessions' references
    /// begin with. When it is marked `Pair again`, that is one toast in
    /// every web view, which names the relay apart from the label of the
    /// state, once.
    #[test]
    fn wlink_02_a_relay_that_forgot_this_home_is_one_toast_in_every_web_view() {
        let (mut stood, _lines) = two();
        let listed = json!({ "relay": "07".repeat(32), "name": "laptop", "down": false });
        assert_eq!(
            slot(&Links::of(&stood.stepped.monitor)),
            json!({ "type": "relays", "rows": [listed], "notice": false })
        );
        assert_eq!(shown(&stood), [None, None]);
        remembers(stood.home(), true);
        give_up::wait_for("the relay to be marked", || {
            stood.turn();
            let relays = stood.stepped.monitor.relays();
            (relays[0].value == Some(PairAgain)).then_some(())
        });
        stood.turn();
        let toast = Some((
            Kind::Link(PairAgain),
            Some("laptop".to_owned()),
            "Pair again".to_owned(),
        ));
        assert_eq!(shown(&stood), [toast.clone(), toast]);
        let began = |view: usize| {
            let holder = stood.views.views.values().nth(view).unwrap().holder;
            stood.stepped.monitor.toast_for(holder).unwrap().0
        };
        assert_eq!(began(0), began(1), "one toast, not two");
        assert_eq!(
            told(&Links::of(&stood.stepped.monitor))["rows"][0]["down"],
            true
        );
    }

    /// WLINK-02 (crate): the name in a link toast is cut as in `relays`,
    /// and with no web view nothing is raised for anyone.
    #[test]
    fn a_link_toast_names_its_relay_within_the_limit_and_needs_a_web_view() {
        let mut none = Stood::new();
        let long = "m".repeat(NAME_MOST + 1);
        none.stepped.raises(long.clone(), LinkLost, &none.views);
        none.turn();
        let holders = none.stepped.monitor.holders();
        let toasts = holders
            .iter()
            .map(|holder| none.stepped.monitor.toast_for(*holder));
        assert_eq!(toasts.flatten().count(), 0);
        let (mut stood, _lines) = two();
        stood.stepped.raises(long, LinkLost, &stood.views);
        stood.turn();
        let machine = format!("{}…", "m".repeat(NAME_MOST - 3));
        let toast = Some((Kind::Link(LinkLost), Some(machine), "Link lost".to_owned()));
        assert_eq!(shown(&stood), [toast.clone(), toast]);
    }

    /// WLINK-01 (crate): a monitor whose pairing store is damaged tells web
    /// views that changes are not followed.
    #[test]
    fn a_damaged_pairing_store_is_told_as_changes_not_followed() {
        let (mut stood, _lines) = two();
        assert!(!Links::of(&stood.stepped.monitor).notice);
        std::fs::write(stood.home().join("links/relays.json"), "damaged").unwrap();
        give_up::wait_for("the store notice", || {
            stood.turn();
            stood.stepped.monitor.store_notice()
        });
        assert_eq!(told(&Links::of(&stood.stepped.monitor))["notice"], true);
    }
}
