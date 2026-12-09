//! The Pair layer of SEC-01, SEC-02, SEC-06, SEC-07-W and STO-01 on
//! Windows (#550; spec #488). A packaged relay and packaged hub monitors,
//! each in its own climon2 home, over loopback, with a real session daemon
//! behind the relay, under the Windows Terminal model. The on-path proxy
//! watches or edits what crosses. The Link layer of SEC-01 and SEC-02, and
//! STO-01's interrupted writes, are `climon2-link`'s and the pairing store's
//! (`climon2-platform`'s `pairing_store`) to prove; here the packaged
//! programs show the same over a real connection.
//!
//! cargo runs tests in a job that refuses breakaway, and so does the CI
//! runner, so each test runs again outside every job
//! (`climon2_test_term::rerun_outside`).
#![cfg(windows)]
// Each test binary uses part of it.
#[allow(dead_code)]
mod support;

use climon2_link_peers::proxy::{Direction, Proxy};
use climon2_test_term::HostModel;
use serde_json::{Value, json};
use std::{
    collections::BTreeSet,
    ffi::OsStr,
    fs, io,
    io::{Read, Write},
    net::TcpStream,
    os::windows::{
        ffi::OsStrExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    path::{Path, PathBuf},
    ptr,
    time::Duration,
};
use support::{
    Home,
    hub::{Hub, lists},
    pair::{RELAYED, RelayHome, host_name, links_file, outside, says, times},
};
use windows_sys::Win32::{
    Foundation::FALSE,
    Security::{
        ImpersonateLoggedOnUser, LOGON32_LOGON_NETWORK, LOGON32_PROVIDER_DEFAULT, LogonUserW,
        RevertToSelf,
    },
};

climon2_test_term::outside_relay!();

const MODEL: HostModel = HostModel::WindowsTerminal;
const LINKED: &str = " p Pair  c Cut the link  f Forget  s Stop";
/// The opening request's and reply's sizes; each side's handshake message
/// follows, the hub monitor's 98 bytes and the relay's 50, and then its
/// transport units.
const REQUEST: usize = 26;
const REPLY: usize = 20;
const TO_RELAY_UNITS: usize = REQUEST + 98;
const TO_HUB_UNITS: usize = REPLY + 50;
/// Redials 200 to 400 ms apart.
fn fast() -> Value {
    json!({"limits": {"retry": {"initial_ms": 200, "cap_ms": 400, "jitter_percent": 0}}})
}

/// Pairs `hub` with `relay`, as `c2 monitor pair` does.
fn pair(hub: &Hub, relay: &mut RelayHome) {
    let pin = relay.mint();
    hub.pair(&relay.listen().to_string(), &pin);
}

/// The one relay `hub` remembers.
fn record(hub: &Hub) -> Value {
    let relays = links_file(&hub.home, "relays.json").expect("relays.json");
    let [relay] = relays["relays"]
        .as_array()
        .unwrap()
        .clone()
        .try_into()
        .unwrap();
    relay
}

/// The names of `value`'s fields.
fn fields(value: &Value) -> BTreeSet<&str> {
    value
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect()
}

/// Sets the address of the one relay `hub` remembers to `address`.
fn edit_address(hub: &Hub, address: &str) {
    hub.ran(&["monitor", "edit", &host_name(), "--address", address]);
}

/// STO-01 at the Pair layer (ST2-5): once paired, the relay holds
/// `relay-identity.json` and `hub-monitors.json` and the hub monitor
/// `relays.json`, each with exactly the specified fields, the keys as plain
/// hexadecimal, and no temporary file is left. The blanket checks hold each
/// to the private descriptor.
#[test]
fn sto_01_each_side_keeps_its_pairing_in_its_own_files() {
    outside(
        "sto_01_each_side_keeps_its_pairing_in_its_own_files",
        || {
            let Some(mut relay) = RelayHome::start(MODEL) else {
                return;
            };
            let hub = Hub::new(json!({})).unwrap();
            pair(&hub, &mut relay);
            let names = |home: &Home| -> BTreeSet<String> {
                fs::read_dir(home.home().join("links"))
                    .unwrap()
                    .map(|entry| entry.unwrap().file_name().into_string().unwrap())
                    .filter(|name| !name.ends_with(".lock"))
                    .collect()
            };
            assert_eq!(
                names(&relay.home),
                BTreeSet::from(["hub-monitors.json".into(), "relay-identity.json".into()])
            );
            assert_eq!(names(&hub.home), BTreeSet::from(["relays.json".into()]));

            let hex = |value: &Value| {
                let text = value.as_str().unwrap();
                text.len() == 64 && text.bytes().all(|byte| byte.is_ascii_hexdigit())
            };
            let identity = links_file(&relay.home, "relay-identity.json").unwrap();
            assert_eq!(
                fields(&identity),
                BTreeSet::from(["version", "public_key", "private_key"])
            );
            assert!(hex(&identity["public_key"]) && hex(&identity["private_key"]));
            let remembered = links_file(&relay.home, "hub-monitors.json").unwrap();
            assert_eq!(
                fields(&remembered),
                BTreeSet::from(["version", "hold", "hub_monitors"])
            );
            let [hub_monitor] = remembered["hub_monitors"]
                .as_array()
                .unwrap()
                .clone()
                .try_into()
                .unwrap();
            assert_eq!(
                fields(&hub_monitor),
                BTreeSet::from(["public_key", "name", "paired_at", "last_linked_at"])
            );
            let relays = links_file(&hub.home, "relays.json").unwrap();
            assert_eq!(fields(&relays), BTreeSet::from(["version", "relays"]));
            let kept = record(&hub);
            assert_eq!(
                fields(&kept),
                BTreeSet::from([
                    "name",
                    "address",
                    "relay_public_key",
                    "public_key",
                    "private_key",
                    "paired_at",
                    "last_linked_at",
                    "disconnected",
                    "forgotten_by_relay",
                    "reconnects",
                ])
            );
            assert!(hex(&kept["private_key"]));
            assert_eq!(kept["relay_public_key"], identity["public_key"]);
            assert_eq!(kept["public_key"], hub_monitor["public_key"]);
            assert_eq!(hub_monitor["name"], host_name());
            relay.stop();
        },
    );
}

/// SEC-01 at the Pair layer (T2-3, W1-2): the hub monitor links twice with
/// the same remembered pairing, through the on-path proxy. Each connection
/// draws a fresh ephemeral key, and the two share no stretch of
/// ciphertext.
#[test]
fn sec_01_two_links_of_one_pairing_share_no_key_or_ciphertext() {
    outside(
        "sec_01_two_links_of_one_pairing_share_no_key_or_ciphertext",
        || {
            let Some(mut relay) = RelayHome::start(MODEL) else {
                return;
            };
            let hub = Hub::new(json!({})).unwrap();
            pair(&hub, &mut relay);
            let proxy = Proxy::faithful(relay.listen());
            edit_address(&hub, &proxy.address().to_string());
            for _ in 0..2 {
                let mut monitor = hub.monitor(MODEL);
                lists(&mut monitor, &[&[RELAYED]]);
                relay.wait_for(LINKED);
                hub.leave(monitor);
                relay.wait_for(" Listening");
            }
            let carried = proxy.carried();
            let [first, second] = &carried[..] else {
                panic!("{} connections", carried.len());
            };
            let ephemeral = |bytes: &[u8]| bytes[REQUEST + 2..REQUEST + 34].to_vec();
            assert_ne!(ephemeral(&first.to_relay), ephemeral(&second.to_relay));
            let reply = |bytes: &[u8]| bytes[REPLY + 2..REPLY + 34].to_vec();
            assert_ne!(reply(&first.to_hub), reply(&second.to_hub));
            for (one, other, after) in [
                (&first.to_relay, &second.to_relay, REQUEST),
                (&first.to_hub, &second.to_hub, REPLY),
            ] {
                let theirs: BTreeSet<&[u8]> = other[after..].windows(16).collect();
                assert!(
                    one[after..]
                        .windows(16)
                        .all(|window| !theirs.contains(window)),
                    "the two links share ciphertext"
                );
            }
            drop(proxy);
            relay.stop();
        },
    );
}

/// SEC-02 at the Pair layer (T2): the on-path proxy flips a bit in the
/// relay's first transport unit on one link, and injects a forged unit
/// ahead of the hub monitor's first on the next. Each link ends, and the
/// hub monitor redials until a link the proxy leaves alone is up.
#[test]
fn sec_02_an_altered_unit_ends_the_link_and_the_hub_monitor_redials() {
    outside(
        "sec_02_an_altered_unit_ends_the_link_and_the_hub_monitor_redials",
        || {
            let Some(mut relay) = RelayHome::start(MODEL) else {
                return;
            };
            let hub = Hub::new(fast()).unwrap();
            pair(&hub, &mut relay);
            let proxy = Proxy::tampering(relay.listen(), |chunk, bytes| {
                let range = chunk.offset..chunk.offset + bytes.len();
                let mut bytes = bytes.to_vec();
                match (chunk.connection, chunk.direction) {
                    (0, Direction::ToHub) if range.contains(&(TO_HUB_UNITS + 9)) => {
                        bytes[TO_HUB_UNITS + 9 - chunk.offset] ^= 0x10;
                    }
                    (1, Direction::ToRelay) if range.contains(&TO_RELAY_UNITS) => {
                        let mut forged = vec![0x00, 0x15];
                        forged.extend([0x5a; 21]);
                        let at = TO_RELAY_UNITS - chunk.offset;
                        bytes.splice(at..at, forged);
                    }
                    _ => {}
                }
                bytes
            });
            edit_address(&hub, &proxy.address().to_string());
            let mut monitor = hub.monitor(MODEL);
            lists(&mut monitor, &[&[RELAYED]]);
            relay.wait_for(LINKED);
            assert!(proxy.carried().len() >= 3, "{}", proxy.carried().len());
            // A third connection shows the hub monitor redialled after each
            // altered one ended, as a link lost or a dial failed by whether
            // it had counted it up yet. An archive logs only the first
            // failed dial after a loss, at INFO.
            let ended = times(&hub.home, "monitor", "relay link ended")
                + times(&hub.home, "monitor", "relay dial failed");
            assert!(
                ended >= 1,
                "{}",
                support::pair::logged(&hub.home, "monitor")
            );
            hub.leave(monitor);
            drop(proxy);
            relay.stop();
        },
    );
}

/// SEC-06 at the Pair layer (T13-14, ST12): an address is never evidence
/// of identity. The relay moves to another port, and once its address is
/// edited it links with no PIN. A different relay at the remembered address
/// fails the handshake and the record is unchanged. A link that succeeds
/// on a second address, edited in, leaves that address stored.
#[test]
fn sec_06_only_the_pinned_key_links_wherever_the_relay_is() {
    outside(
        "sec_06_only_the_pinned_key_links_wherever_the_relay_is",
        || {
            let Some(mut relay) = RelayHome::start(MODEL) else {
                return;
            };
            let hub = Hub::new(fast()).unwrap();
            pair(&hub, &mut relay);
            let before = record(&hub);
            let first = relay.listen().to_string();
            relay.press_stop();
            relay.exited(0);
            relay.start_again_on("127.0.0.1:0");
            let moved = relay.listen().to_string();
            assert_ne!(moved, first);
            edit_address(&hub, &moved);
            let mut monitor = hub.monitor(MODEL);
            lists(&mut monitor, &[&[RELAYED]]);
            relay.wait_for(LINKED);
            assert_eq!(record(&hub)["address"], moved.as_str());
            hub.leave(monitor);
            relay.press_stop();
            relay.exited(0);

            let mut impostor = RelayHome::start_on(MODEL, &moved).unwrap();
            assert_eq!(impostor.listen().to_string(), moved);
            let monitor = hub.monitor(MODEL);
            says(&hub.home, "monitor", "relay dial failed", 1);
            let kept = record(&hub);
            assert_eq!(kept["relay_public_key"], before["relay_public_key"]);
            assert_eq!(kept["address"], moved.as_str());
            assert!(links_file(&impostor.home, "hub-monitors.json").is_none());
            assert_eq!(times(&impostor.home, "relay", "linked to "), 0);
            assert!(impostor.screen().contains(" Listening"));
            hub.leave(monitor);
            impostor.press_stop();
            impostor.exited(0);
            impostor.finish();

            relay.start_again_on(&moved);
            let proxy = Proxy::faithful(relay.listen());
            let second = proxy.address().to_string();
            edit_address(&hub, &second);
            let mut monitor = hub.monitor(MODEL);
            lists(&mut monitor, &[&[RELAYED]]);
            relay.wait_for(LINKED);
            assert_eq!(record(&hub)["address"], second.as_str());
            hub.leave(monitor);
            drop(proxy);
            relay.stop();
        },
    );
}

const ACCOUNT: &str = "CLIMON2_SECOND_ACCOUNT";
const PASSWORD: &str = "CLIMON2_SECOND_ACCOUNT_PASSWORD";
const ERROR_ACCESS_DENIED: i32 = 5;

/// The second account's name and password, or `None`, after saying why,
/// where it was not created: CI's Windows jobs create it.
fn second_account() -> Option<(String, String)> {
    match (std::env::var(ACCOUNT), std::env::var(PASSWORD)) {
        (Ok(account), Ok(password)) => Some((account, password)),
        _ if std::env::var_os("GITHUB_ACTIONS").is_some() => {
            panic!("CI must create the second account and set {ACCOUNT} and {PASSWORD}")
        }
        _ => {
            eprintln!(
                "skipped: no second account; {ACCOUNT} and {PASSWORD} name the \
                 non-administrator account CI's Windows jobs create"
            );
            None
        }
    }
}

/// Runs `work` on this thread as `account`, logged on as from the network,
/// which every account may be.
fn as_account<T>(account: &str, password: &str, work: impl FnOnce() -> T) -> T {
    let wide = |text: &str| -> Vec<u16> { OsStr::new(text).encode_wide().chain([0]).collect() };
    let (account, domain, password) = (wide(account), wide("."), wide(password));
    let mut token = ptr::null_mut();
    // The names are NUL-terminated; the token is written on success.
    let logged_on = unsafe {
        LogonUserW(
            account.as_ptr(),
            domain.as_ptr(),
            password.as_ptr(),
            LOGON32_LOGON_NETWORK,
            LOGON32_PROVIDER_DEFAULT,
            &mut token,
        )
    };
    assert_ne!(logged_on, FALSE, "logon: {}", io::Error::last_os_error());
    // LogonUserW returned a new handle this call owns.
    let token = unsafe { OwnedHandle::from_raw_handle(token) };
    // The token is a logged-on user's.
    assert_ne!(
        unsafe { ImpersonateLoggedOnUser(token.as_raw_handle()) },
        FALSE
    );
    let result = work();
    // This thread impersonates; reverting has no other precondition.
    assert_ne!(unsafe { RevertToSelf() }, FALSE);
    result
}

/// Every file under `folder`, at any depth.
fn files(folder: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for entry in fs::read_dir(folder).into_iter().flatten() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            found.extend(files(&path));
        } else {
            found.push(path);
        }
    }
    found
}

/// SEC-07-W (T6, M48, M119): as a second account that is not an
/// administrator, opening `links\`, each file in it, the hub monitor's
/// status folder with its status file and lock, and the relay's logs is
/// denied on both machines. Each home is in a folder under the system
/// drive's root, which that account may enter, so
/// only the private descriptors keep it out, and an ordinary file there
/// shows it can read what they do not cover. The relay's listener gives it
/// no more than any network attacker: a bad opening is closed without a
/// byte in reply.
#[test]
fn sec_07_w_a_second_account_opens_nothing_of_either_home() {
    let Some((account, password)) = second_account() else {
        return;
    };
    outside(
        "sec_07_w_a_second_account_opens_nothing_of_either_home",
        || {
            let drive = PathBuf::from(format!("{}\\", std::env::var("SystemDrive").unwrap()));
            let root = tempfile::Builder::new()
                .prefix("climon2-sec-07-w-")
                .tempdir_in(drive)
                .unwrap();
            let ordinary = root.path().join("ordinary.txt");
            fs::write(&ordinary, "anyone may read this").unwrap();
            let Some(mut relay) =
                RelayHome::start_in(MODEL, Home::under(root.path()), "127.0.0.1:0")
            else {
                return;
            };
            let hub = Hub::new_in(json!({}), Home::under(root.path())).unwrap();
            pair(&hub, &mut relay);
            let mut monitor = hub.monitor(MODEL);
            lists(&mut monitor, &[&[RELAYED]]);
            relay.wait_for(LINKED);
            // The monitor wrote its status file as it listed the relayed
            // session: each monitor keeps one, with its lock (#792).
            let status = hub.home.home().join("links").join("status");
            let written = files(&status);
            let json = written
                .iter()
                .filter(|path| path.extension() == Some("json".as_ref()));
            assert_eq!(
                json.count(),
                1,
                "the monitor writes its status file: {written:?}"
            );

            // Only the hub runs a monitor, so only its home has a status folder.
            let mut denied = vec![status.clone()];
            for home in [&relay.home, &hub.home] {
                let links = home.home().join("links");
                denied.push(links.clone());
                denied.extend(files(&links));
                denied.push(home.home().join("logs"));
            }
            denied.extend(files(&relay.home.home().join("logs")));
            let results = as_account(&account, &password, || {
                let ordinary = fs::read(&ordinary).map(drop);
                let opened: Vec<_> = denied
                    .iter()
                    .map(|path| {
                        let result = if path.is_dir() {
                            fs::read_dir(path).map(drop)
                        } else {
                            fs::read(path).map(drop)
                        };
                        (path.clone(), result)
                    })
                    .collect();
                (ordinary, opened)
            });
            let (ordinary, opened) = results;
            assert!(ordinary.is_ok(), "an ordinary file: {ordinary:?}");
            assert!(opened.iter().any(|(path, _)| path == &status));
            for (path, result) in opened {
                let error = result
                    .err()
                    .unwrap_or_else(|| panic!("the account opened {}", path.display()));
                assert_eq!(
                    error.raw_os_error(),
                    Some(ERROR_ACCESS_DENIED),
                    "{}: {error}",
                    path.display()
                );
            }

            let mut stranger = TcpStream::connect(relay.listen()).unwrap();
            stranger
                .set_read_timeout(Some(Duration::from_secs(15)))
                .unwrap();
            stranger
                .write_all(b"not an opening request at all")
                .unwrap();
            let mut reply = Vec::new();
            let _ = stranger.read_to_end(&mut reply);
            assert!(reply.is_empty(), "the relay answered: {reply:?}");
            relay.wait_for(LINKED);

            hub.leave(monitor);
            relay.stop();
        },
    );
}
