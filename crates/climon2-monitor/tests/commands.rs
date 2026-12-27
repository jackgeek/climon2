//! #513 (CMD-02, CMD-03, DLG-03; resolution #478, items 7-8 and 16-20;
//! resolution #474, items 9, 11-12 and 15): the link commands that change a
//! remembered relay without dialling it, through the monitor library's own
//! interface, as `c2 monitor edit`, `disconnect` and `reconnect` and the
//! links dialog's actions use it. Each reads and writes the home's
//! `links/relays.json` and nothing else.

#[path = "common/give_up.rs"]
#[allow(dead_code)]
mod give_up;

use climon2_core::{
    layout::HomeLayout,
    monitor::Edit,
    pairing::{self, Pairings, PrivateKey, PublicKey as StoredKey, Relay},
};
use climon2_link::PublicKey;
use climon2_monitor::{
    links::{Unchanged, Unnamed},
    remembered::{self, Refused},
};
use climon2_platform::{home_lock, key_storage::KeyStore};
use std::thread;

fn home() -> (tempfile::TempDir, HomeLayout) {
    let directory = tempfile::tempdir().unwrap();
    let home = HomeLayout::at(directory.path()).unwrap();
    (directory, home)
}

/// A record of a relay named `name` with key bytes `key`.
fn relay(name: &str, key: u8) -> Relay {
    Relay {
        name: name.to_owned(),
        address: format!("10.0.0.{key}:7222"),
        relay_public_key: StoredKey::new([key; 32]),
        public_key: StoredKey::new([key ^ 0xff; 32]),
        private_key: PrivateKey::new([key ^ 0xff; 32]),
        paired_at: 7,
        last_linked_at: Some(9),
        disconnected: false,
        forgotten_by_relay: false,
        reconnects: 0,
        transport: None,
    }
}

fn store(home: &HomeLayout) -> KeyStore {
    KeyStore::open(&home.links()).unwrap()
}

fn remember(home: &HomeLayout, records: &[Relay]) {
    let mut relays = Pairings::default();
    for record in records {
        relays.insert(record.clone()).unwrap();
    }
    pairing::save_relays(&store(home), &relays).unwrap();
}

fn records(home: &HomeLayout) -> Vec<Relay> {
    pairing::load_relays(&store(home))
        .unwrap()
        .records()
        .to_vec()
}

/// Every field of a record, its private key included, to compare whole.
type Fields = (
    String,
    String,
    [u8; 32],
    [u8; 32],
    [u8; 32],
    u64,
    Option<u64>,
    bool,
    bool,
    u64,
);

fn fields(record: &Relay) -> Fields {
    (
        record.name.clone(),
        record.address.clone(),
        *record.relay_public_key.as_bytes(),
        *record.public_key.as_bytes(),
        *record.private_key.expose(),
        record.paired_at,
        record.last_linked_at,
        record.disconnected,
        record.forgotten_by_relay,
        record.reconnects,
    )
}

/// The records `home` keeps, whole.
fn kept(home: &HomeLayout) -> Vec<Fields> {
    records(home).iter().map(fields).collect()
}

fn whole(records: &[Relay]) -> Vec<Fields> {
    records.iter().map(fields).collect()
}

/// The key fingerprint of the relay with key bytes `key`.
fn print(key: u8) -> String {
    PublicKey::from_bytes([key; 32]).fingerprint()
}

fn edit_name(name: &str) -> Edit {
    Edit::Name(name.to_owned())
}

/// CM16, CM19, DLG-03 (D12): `disconnect` marks the relay it names
/// disconnected and `reconnect` clears the mark, by name or by fingerprint
/// prefix; a disconnect again changes nothing and succeeds. Each reconnect
/// raises the relay's reconnects counter by one, whatever the record said
/// before, so that a reconnect of a relay that is only waiting to redial
/// changes it too (#790; #776, item 1). Every other field, and every other
/// relay, is kept.
#[test]
fn cmd_03_disconnect_and_reconnect_mark_only_the_relay_named() {
    let (_directory, home) = home();
    remember(&home, &[relay("buildbox", 1), relay("laptop", 2)]);
    remembered::disconnect(&home, "buildbox").unwrap();
    let mut expected = relay("buildbox", 1);
    expected.disconnected = true;
    assert_eq!(kept(&home), whole(&[expected.clone(), relay("laptop", 2)]));
    remembered::disconnect(&home, "buildbox").unwrap();
    assert_eq!(kept(&home), whole(&[expected, relay("laptop", 2)]));

    let typed = print(1)[..9].to_uppercase();
    remembered::reconnect(&home, &typed).unwrap();
    let mut reconnected = relay("buildbox", 1);
    reconnected.reconnects = 1;
    assert_eq!(
        kept(&home),
        whole(&[reconnected.clone(), relay("laptop", 2)])
    );
    remembered::reconnect(&home, "buildbox").unwrap();
    reconnected.reconnects = 2;
    assert_eq!(kept(&home), whole(&[reconnected, relay("laptop", 2)]));
}

/// CM19 (CMD-03): `reconnect` on a relay that forgot this hub monitor, shown
/// as `Pair again`, fails, says to pair, and changes nothing, even when its
/// user had also disconnected it. `disconnect` still marks it.
#[test]
fn cmd_03_reconnecting_a_relay_to_pair_again_says_to_pair() {
    let (_directory, home) = home();
    let mut forgotten = relay("buildbox", 1);
    forgotten.forgotten_by_relay = true;
    remember(&home, &[forgotten.clone()]);
    let refused = remembered::reconnect(&home, "build").unwrap_err();
    assert!(
        matches!(refused, Refused::Named(Unnamed::None(_))),
        "{refused:?}"
    );
    let refused = remembered::reconnect(&home, "buildbox").unwrap_err();
    assert!(matches!(refused, Refused::PairAgain { .. }), "{refused:?}");
    assert_eq!(
        refused.to_string(),
        "the relay buildbox no longer remembers this monitor: \
         run c2 monitor pair buildbox to pair with it again"
    );
    assert_eq!(kept(&home), whole(&[forgotten.clone()]));
    remembered::disconnect(&home, "buildbox").unwrap();
    forgotten.disconnected = true;
    assert_eq!(kept(&home), whole(&[forgotten.clone()]));
    let typed = print(1)[..4].to_owned();
    let refused = remembered::reconnect(&home, &typed).unwrap_err();
    assert_eq!(
        refused.to_string(),
        format!(
            "the relay buildbox no longer remembers this monitor: \
             run c2 monitor pair {typed} to pair with it again"
        )
    );
    assert_eq!(kept(&home), whole(&[forgotten]));
}

/// CM7, DLG-03 (D9, D11): `edit` changes the name, the address or both of
/// the relay it names, and nothing else; an edit to the stored values
/// changes nothing and succeeds.
#[test]
fn cmd_02_an_edit_changes_the_name_the_address_or_both() {
    let (_directory, home) = home();
    remember(&home, &[relay("buildbox", 1), relay("laptop", 2)]);
    remembered::edit(&home, "buildbox", &edit_name("yak")).unwrap();
    let mut expected = relay("yak", 1);
    assert_eq!(kept(&home), whole(&[expected.clone(), relay("laptop", 2)]));

    let address = Edit::Address("buildbox.lan:7222".to_owned());
    remembered::edit(&home, "yak", &address).unwrap();
    expected.address = "buildbox.lan:7222".to_owned();
    assert_eq!(kept(&home), whole(&[expected.clone(), relay("laptop", 2)]));

    let both = Edit::Both {
        name: "ox".to_owned(),
        address: "[::1]:7222".to_owned(),
    };
    remembered::edit(&home, &print(1)[..9], &both).unwrap();
    expected.name = "ox".to_owned();
    expected.address = "[::1]:7222".to_owned();
    assert_eq!(kept(&home), whole(&[expected.clone(), relay("laptop", 2)]));

    remembered::edit(&home, "ox", &both).unwrap();
    assert_eq!(kept(&home), whole(&[expected, relay("laptop", 2)]));
}

/// D9, D15 (DLG-03): a name another relay already has is refused, case
/// and all, and nothing changes; a name that differs only in case is
/// another name.
#[test]
fn dlg_03_an_edit_keeps_every_name_unique() {
    let (_directory, home) = home();
    remember(&home, &[relay("buildbox", 1), relay("laptop", 2)]);
    let refused = remembered::edit(&home, "buildbox", &edit_name("laptop")).unwrap_err();
    assert!(
        matches!(refused, Refused::Unchanged(Unchanged::Taken(_))),
        "{refused:?}"
    );
    assert_eq!(refused.to_string(), "another relay is already named laptop");
    let both = Edit::Both {
        name: "laptop".to_owned(),
        address: "elsewhere:1".to_owned(),
    };
    remembered::edit(&home, "buildbox", &both).unwrap_err();
    assert_eq!(
        kept(&home),
        whole(&[relay("buildbox", 1), relay("laptop", 2)])
    );
    remembered::edit(&home, "buildbox", &edit_name("Laptop")).unwrap();
    assert_eq!(records(&home)[0].name, "Laptop");
}

/// R16, D11: a name is taken as the links dialog takes it, without
/// surrounding spaces and as a display name: no control character and at
/// most 64 bytes. One that is empty then is refused and nothing changes;
/// so is an address of spaces only.
#[test]
fn a_name_is_kept_as_a_display_name_and_never_empty() {
    let (_directory, home) = home();
    remember(&home, &[relay("buildbox", 1)]);
    for bad in [" ", "\x07", " \t "] {
        let refused = remembered::edit(&home, "buildbox", &edit_name(bad)).unwrap_err();
        assert!(
            matches!(refused, Refused::Unchanged(Unchanged::Unnamed)),
            "{bad:?}: {refused:?}"
        );
        assert_eq!(refused.to_string(), "a relay needs a name");
    }
    let spaces = Edit::Address("  ".to_owned());
    let refused = remembered::edit(&home, "buildbox", &spaces).unwrap_err();
    assert_eq!(refused.to_string(), "a relay needs an address");
    assert_eq!(kept(&home), whole(&[relay("buildbox", 1)]));
    let longest = "é".repeat(32);
    let typed = format!(" ya\x1b[2Jk{longest} ");
    remembered::edit(&home, "buildbox", &edit_name(&typed)).unwrap();
    let mut expected = format!("ya[2Jk{longest}");
    while expected.len() > 64 {
        expected.pop();
    }
    assert_eq!(records(&home)[0].name, expected);
}

/// DLG-02 (#1199): `local` is what the monitor calls this machine, so no
/// relay takes it, in any letter case, nor a name that shows as it: spaces
/// around it and characters that take no cell do not let it through. A
/// name that only such characters make up is empty. Nothing changes.
#[test]
fn dlg_02_an_edit_never_names_a_relay_as_this_machine() {
    let (_directory, home) = home();
    remember(&home, &[relay("buildbox", 1)]);
    let refusal = |name: &str| {
        let refused = remembered::edit(&home, "buildbox", &edit_name(name)).unwrap_err();
        refused.to_string()
    };
    for local in [
        "local",
        "LOCAL",
        " Local ",
        "\x07 local",
        "local \x07",
        "lo\x1bcal",
        "lo\u{200b}cal",
        "\u{200b} local \u{2060}",
    ] {
        assert_eq!(
            refusal(local),
            "a relay cannot be named local: that name is this machine's",
            "{local:?}"
        );
    }
    for empty in ["", "\u{200b}", " \u{2060} \x07 "] {
        assert_eq!(refusal(empty), "a relay needs a name", "{empty:?}");
    }
    assert_eq!(kept(&home), whole(&[relay("buildbox", 1)]));
    for (typed, kept) in [
        ("localhost", "localhost"),
        ("lo cal", "lo cal"),
        ("\x07 yak \x07", "yak"),
    ] {
        remembered::edit(&home, &print(1), &edit_name(typed)).unwrap();
        assert_eq!(records(&home)[0].name, kept);
    }
}

/// CM8, CM20 (CMD-02, STO-02): each command needs one relay and a store
/// that can be read; none, several, or a damaged store fail and change
/// nothing. With no store at all, nothing is written.
#[test]
fn cmd_02_each_command_needs_one_relay_and_a_sound_store() {
    let (_directory, home) = home();
    type Command = fn(&HomeLayout, &str) -> Result<(), Refused>;
    let commands: [Command; 3] = [
        remembered::disconnect,
        remembered::reconnect,
        |home, relay| remembered::edit(home, relay, &edit_name("yak")),
    ];
    for command in commands {
        let unnamed = command(&home, "buildbox").unwrap_err();
        assert!(
            matches!(unnamed, Refused::Named(Unnamed::None(_))),
            "{unnamed:?}"
        );
        assert!(!home.links().join("relays.json").exists());
    }
    remember(&home, &[relay("box", 1), relay("box", 2)]);
    for command in commands {
        let unnamed = command(&home, "box").unwrap_err();
        assert_eq!(
            unnamed.to_string(),
            format!(
                "box names more than one relay: box ({}), box ({})",
                print(1),
                print(2)
            )
        );
    }
    assert_eq!(kept(&home), whole(&[relay("box", 1), relay("box", 2)]));
    store(&home).store("relays.json", b"{broken").unwrap();
    for command in commands {
        let unnamed = command(&home, "box").unwrap_err();
        assert!(
            unnamed
                .to_string()
                .starts_with("damaged pairing file relays.json"),
            "{unnamed}"
        );
    }
}

/// One writer at a time, across processes: a command waits while another
/// holds the store's lock, as a running monitor does while it records a
/// link, and then makes its change, so that neither loses the other's.
/// The command says when it finds the store busy; until the lock is let
/// go, it has changed nothing.
#[test]
fn a_command_waits_for_the_store_to_be_free() {
    let (_directory, home) = home();
    remember(&home, &[relay("buildbox", 1)]);
    let held = home_lock::wait(&home.links().join("relays.lock")).unwrap();
    let log = climon2_platform::logging::LogFile::general(home.root()).unwrap();
    let dispatch = log.dispatch(Some("debug")).unwrap();
    let waiting = home.clone();
    let command = thread::spawn(move || {
        tracing::dispatcher::with_default(&dispatch, || {
            remembered::disconnect(&waiting, "buildbox").unwrap();
        });
    });
    give_up::wait_for("the command to find the store busy", || {
        let logged = std::fs::read_to_string(log.path()).unwrap_or_default();
        logged
            .contains("the pairing store is busy: waiting for its lock")
            .then_some(())
    });
    assert!(!records(&home)[0].disconnected, "nothing changed yet");
    assert!(!command.is_finished(), "the command still waits");
    drop(held);
    command.join().unwrap();
    assert!(records(&home)[0].disconnected);
}
