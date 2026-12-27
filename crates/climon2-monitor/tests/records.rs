//! #513 (LOG-06; resolution #479, item 14): what `c2 monitor edit`,
//! `disconnect` and `reconnect` did is recorded in the log of the process
//! that ran them, as the links dialog's changes are: the relay changed, by
//! name, address and key fingerprint, or why none was. One test only, so that the
//! one dispatcher this binary installs sees every callsite.

use climon2_core::{
    layout::HomeLayout,
    monitor::Edit,
    pairing::{self, Pairings, PrivateKey, PublicKey as StoredKey, Relay},
};
use climon2_link::PublicKey;
use climon2_monitor::remembered;
use climon2_platform::{key_storage::KeyStore, logging::LogFile};

fn relay(forgotten: bool) -> Relay {
    Relay {
        name: "buildbox".to_owned(),
        address: "127.0.0.1:9".to_owned(),
        relay_public_key: StoredKey::new([1; 32]),
        public_key: StoredKey::new([2; 32]),
        private_key: PrivateKey::new([2; 32]),
        paired_at: 1,
        last_linked_at: None,
        disconnected: false,
        forgotten_by_relay: forgotten,
        reconnects: 0,
        transport: None,
    }
}

#[test]
fn log_06_each_commands_result_is_recorded() {
    let directory = tempfile::tempdir().unwrap();
    let home = HomeLayout::at(directory.path()).unwrap();
    let store = KeyStore::open(&home.links()).unwrap();
    let mut relays = Pairings::default();
    relays.insert(relay(false)).unwrap();
    pairing::save_relays(&store, &relays).unwrap();
    let log = LogFile::general(directory.path()).unwrap();
    let dispatch = log.dispatch(Some("info")).unwrap();
    tracing::dispatcher::with_default(&dispatch, || {
        remembered::disconnect(&home, "buildbox").unwrap();
        remembered::reconnect(&home, "buildbox").unwrap();
        let renamed = Edit::Name("yak".to_owned());
        remembered::edit(&home, "buildbox", &renamed).unwrap();
        remembered::disconnect(&home, "laptop").unwrap_err();
        remembered::edit(&home, "laptop", &renamed).unwrap_err();
        let mut forgotten = Pairings::default();
        forgotten.insert(relay(true)).unwrap();
        pairing::save_relays(&store, &forgotten).unwrap();
        remembered::reconnect(&home, "buildbox").unwrap_err();
    });
    let written = std::fs::read_to_string(log.path()).unwrap();
    let print = PublicKey::from_bytes([1; 32]).fingerprint();
    let said = |line: &str| written.lines().any(|logged| logged.contains(line));
    for line in [
        format!(
            "relay disconnected relay=\"buildbox\" address=\"127.0.0.1:9\" fingerprint=\"{print}\""
        ),
        format!(
            "relay reconnected relay=\"buildbox\" address=\"127.0.0.1:9\" fingerprint=\"{print}\""
        ),
        format!("relay edited relay=\"yak\" address=\"127.0.0.1:9\" fingerprint=\"{print}\""),
        "relay not disconnected named=\"laptop\" refused=no remembered relay is named laptop"
            .to_owned(),
        "relay not edited named=\"laptop\"".to_owned(),
        "relay not reconnected named=\"buildbox\" refused=the relay buildbox no longer remembers"
            .to_owned(),
    ] {
        assert!(said(&line), "{line:?} not in:\n{written}");
    }
}
