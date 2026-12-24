//! #1626 (spec #488): the Pair layer of STO-01, SEC-01, SEC-02 and SEC-06.
//! A packaged relay and packaged hub monitors, each in its own climon2
//! home, over loopback, with a real session daemon behind the relay. The
//! on-path proxy watches or edits what crosses. The Link layer of SEC-01
//! and SEC-02, and STO-01's interrupted writes, are `climon2-link`'s and
//! the pairing store's (`climon2-platform`'s `pairing_store`) to prove;
//! here the packaged programs show the same over a real connection.
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use climon2_test_term::{Terminal, give_up};
use serde_json::Value;
use std::{collections::BTreeSet, fs, net::SocketAddr};
use support::{
    Package,
    pair::{
        RelayHome, host_name, hub_monitor, leave, links_file, lists, lists_relayed, pair, times,
    },
    proxy::{Direction, Proxy},
    remote::RELAYED,
    scripted,
};

/// The relay's status bar while a hub monitor is linked.
const LINKED: &str = " Linked with ";
/// The opening request's and reply's sizes; each side's handshake message
/// follows, the hub monitor's 98 bytes and the relay's 50, and then its
/// transport units.
const REQUEST: usize = 26;
const REPLY: usize = 20;
const TO_RELAY_UNITS: usize = REQUEST + 98;
const TO_HUB_UNITS: usize = REPLY + 50;

/// The one relay `hub` remembers.
fn record(hub: &Package) -> Value {
    let relays = links_file(hub, "relays.json").expect("relays.json");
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

/// Sets the address of the one relay `hub` remembers to `address`, as
/// `c2 monitor edit` does.
fn edit_address(hub: &Package, address: &str) {
    let edit = ["monitor", "edit", &host_name(), "--address", address];
    let output = scripted(hub, "c2", &edit);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
}

/// Waits until the relay on `terminal` lists no hub monitor: its status
/// bar says it is listening.
fn listening(terminal: &Terminal) {
    give_up::wait_for("the relay listening", || {
        let screen = terminal.screen();
        (screen.lines().next().map(str::trim_end) == Some(" Listening")).then_some(())
    });
}

/// `c2 relay --listen <listen>` in `package`'s home, in a terminal of its
/// own, once it shows the address it listens on, whole: that address.
fn relay_on(package: &Package, listen: &str) -> (Terminal, SocketAddr) {
    let mut command = package.command("c2");
    command.args(["relay", "--listen", listen]);
    let mut terminal = Terminal::spawn(command, 24, 200).unwrap();
    let address = support::pair::listening(&mut terminal);
    (terminal, address)
}

/// Stops a relay [`relay_on`] started, which no hub monitor is linked to,
/// from its menu: it ends with 0.
fn stop(mut terminal: Terminal) {
    listening(&terminal);
    terminal.send("s").unwrap();
    assert_eq!(terminal.wait_exit().unwrap(), 0);
}

/// Waits until `terminal`, a relay's, shows `text`.
fn shows(terminal: &mut Terminal, text: &str) {
    if terminal.wait_for_text(text).is_err() {
        panic!("{text:?} never shown:\n{}", terminal.screen());
    }
}

/// A relay's listen address is taken only from a Listening screen that
/// has all arrived (#2185): a detail row cut in the middle of its port
/// still starts with an address, another relay's or nobody's, and a hub
/// monitor pointed at it never links. The screen here arrives in two
/// parts, the second only once the test has seen the first.
#[test]
fn a_listen_address_is_read_only_from_a_whole_listening_screen() {
    let package = Package::new();
    let mut shell = package.command("/bin/bash");
    let script = r"printf ' Listening\r\n 127.0.0.1:3'; read -r _; \
        printf '\033[2;13H2961 · 0 hub monitors remembered\033[24;1H p Pair  f Forget  s Stop'; \
        read -r _";
    shell.args(["-c", script]);
    let mut terminal = Terminal::spawn(shell, 24, 200).unwrap();
    shows(&mut terminal, " 127.0.0.1:3");
    let cut = terminal.screen();
    let detail = cut.lines().nth(1).unwrap().trim();
    assert_eq!(detail.parse(), Ok(SocketAddr::from(([127, 0, 0, 1], 3))));
    assert_eq!(support::pair::listening_at(&cut), None, "{cut}");
    terminal.send("\n").unwrap();
    let whole = SocketAddr::from(([127, 0, 0, 1], 32961));
    assert_eq!(support::pair::listening(&mut terminal), whole);
    terminal.send("\n").unwrap();
    assert_eq!(terminal.wait_exit().unwrap(), 0);
}

/// STO-01 at the Pair layer (ST2-5): once paired, the relay holds
/// `relay-identity.json`, `hub-monitors.json` and `relay.listen` (where it
/// last listened) and the hub monitor `relays.json`, each with exactly the
/// specified fields, the keys as plain hexadecimal, and no temporary file
/// is left.
#[test]
fn sto_01_each_side_keeps_its_pairing_in_its_own_files() {
    let mut relay = RelayHome::start();
    let hub = Package::new();
    pair(&hub, &mut relay);
    let names = |home: &Package| -> BTreeSet<String> {
        fs::read_dir(support::pair::links(home))
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .filter(|name| !name.ends_with(".lock"))
            .collect()
    };
    assert_eq!(
        names(&relay.package),
        BTreeSet::from([
            "hub-monitors.json".into(),
            "relay-identity.json".into(),
            "relay.listen".into(),
        ])
    );
    assert_eq!(names(&hub), BTreeSet::from(["relays.json".into()]));

    let hex = |value: &Value| {
        let text = value.as_str().unwrap();
        text.len() == 64 && text.bytes().all(|byte| byte.is_ascii_hexdigit())
    };
    let identity = links_file(&relay.package, "relay-identity.json").unwrap();
    assert_eq!(
        fields(&identity),
        BTreeSet::from(["version", "public_key", "private_key"])
    );
    assert!(hex(&identity["public_key"]) && hex(&identity["private_key"]));
    let remembered = links_file(&relay.package, "hub-monitors.json").unwrap();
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
    let relays = links_file(&hub, "relays.json").unwrap();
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
    hub.assert_clean();
}

/// SEC-01 at the Pair layer (T2-3, W1-2): the hub monitor links twice with
/// the same remembered pairing, through the on-path proxy. Each connection
/// draws a fresh ephemeral key, and the two share no stretch of
/// ciphertext.
#[test]
fn sec_01_two_links_of_one_pairing_share_no_key_or_ciphertext() {
    let mut relay = RelayHome::start();
    let hub = Package::new();
    pair(&hub, &mut relay);
    let proxy = Proxy::faithful(relay.listen());
    edit_address(&hub, &proxy.address().to_string());
    for _ in 0..2 {
        let mut monitor = hub_monitor(&hub);
        lists(&mut monitor, &[&[RELAYED]]);
        relay.wait_for(LINKED);
        leave(monitor);
        relay.wait_for_screen(|screen| {
            screen.lines().next().map(str::trim_end) == Some(" Listening")
        });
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
    hub.assert_clean();
}

/// SEC-02 at the Pair layer (T2): the on-path proxy flips a bit in the
/// relay's first transport unit on one link, and injects a forged unit
/// ahead of the hub monitor's first on the next. Each link ends, and the
/// hub monitor redials until a link the proxy leaves alone is up.
#[test]
fn sec_02_an_altered_unit_ends_the_link_and_the_hub_monitor_redials() {
    let mut relay = RelayHome::start();
    let hub = Package::new();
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
    let mut monitor = hub_monitor(&hub);
    lists(&mut monitor, &[&[RELAYED]]);
    relay.wait_for(LINKED);
    assert!(proxy.carried().len() >= 3, "{}", proxy.carried().len());
    // A third connection shows the hub monitor redialled after each
    // altered one ended, as a link lost or a dial failed by whether it had
    // counted it up yet.
    let ended =
        times(&hub, "monitor-", "relay link ended") + times(&hub, "monitor-", "relay dial failed");
    assert!(ended >= 1, "{}", support::pair::logged(&hub, "monitor-"));
    leave(monitor);
    drop(proxy);
    relay.stop();
    hub.assert_clean();
}

/// SEC-06 at the Pair layer (T13-14, ST12): an address is never evidence
/// of identity. The relay moves to another port, and once its address is
/// edited it links with no PIN. A different relay at the remembered address
/// fails the handshake and the record is unchanged. A link that succeeds
/// on a second address, edited in, leaves that address stored.
#[test]
fn sec_06_only_the_pinned_key_links_wherever_the_relay_is() {
    let mut relay = RelayHome::start();
    let hub = Package::new();
    pair(&hub, &mut relay);
    let before = record(&hub);
    let first = relay.listen();
    relay.press_stop();
    assert_eq!(relay.exited().0, 0);

    let (mut moved_relay, moved) = relay_on(&relay.package, "127.0.0.1:0");
    assert_ne!(moved, first);
    let moved = moved.to_string();
    edit_address(&hub, &moved);
    let mut monitor = hub_monitor(&hub);
    lists_relayed(&mut monitor, &[&[RELAYED]], (&hub, &relay.package));
    shows(&mut moved_relay, LINKED);
    assert_eq!(record(&hub)["address"], moved.as_str());
    leave(monitor);
    stop(moved_relay);

    let impostor_home = Package::new();
    let (impostor, at) = relay_on(&impostor_home, &moved);
    assert_eq!(at.to_string(), moved);
    let monitor = hub_monitor(&hub);
    give_up::wait_for("a failed dial", || {
        (times(&hub, "monitor-", "relay dial failed") >= 1).then_some(())
    });
    let kept = record(&hub);
    assert_eq!(kept["relay_public_key"], before["relay_public_key"]);
    assert_eq!(kept["address"], moved.as_str());
    assert!(links_file(&impostor_home, "hub-monitors.json").is_none());
    assert_eq!(times(&impostor_home, "relay-", "linked to "), 0);
    leave(monitor);
    stop(impostor);
    impostor_home.assert_clean();

    let (mut again, _) = relay_on(&relay.package, &moved);
    let proxy = Proxy::faithful(moved.parse().unwrap());
    let second = proxy.address().to_string();
    edit_address(&hub, &second);
    let mut monitor = hub_monitor(&hub);
    lists_relayed(&mut monitor, &[&[RELAYED]], (&hub, &relay.package));
    shows(&mut again, LINKED);
    assert_eq!(record(&hub)["address"], second.as_str());
    leave(monitor);
    drop(proxy);
    stop(again);
    relay.finish();
    hub.assert_clean();
}
