//! #2403 (spec #2370, #901 items 18, 19 and 22, #938 item 25): a relay whose
//! stored address only its transport plugin can use, at the Monitor and Pair
//! layers (TLK-08, TLK-13). While the packaged monitor cannot load the
//! plugin it dials nothing and says what it needs; once it can, the link
//! comes back in the same monitor, by the same pairing. The minute between
//! two looks passes on the links' clock; a release archive has no such
//! clock, and there the user presses Reconnect instead.
use super::*;
use climon2_test_term::dialog::LINKS;
use support::{
    links_dialog::{close, open, row, shows},
    pair::{strip, times},
};

/// The other name the plugin alone understands.
const OTHER_ADDRESS: &str = "yak-2.tailnet.example";

/// What the monitor says such a relay needs of the plugin `name`, for `why`
/// that is not loaded.
fn needs(name: &str, why: &str) -> String {
    format!("needs transport {name}: {why}; checking again every minute")
}

/// Waits, with give-up code, until `run` has been asked for `address`.
/// The monitor may ask for the address it knew before that.
fn asked_of(run: &Run, address: &str) {
    give_up::wait_for(&format!("a resolve request for {address}"), || {
        let asked = resolves(run);
        let of_it = |asked: &Value| asked["params"]["address"] == address;
        asked.iter().any(of_it).then_some(())
    });
}

impl Paired {
    fn plugins(&self) -> std::path::PathBuf {
        self.hub.isolation.climon2_home().join("plugins")
    }

    /// The plugin's next start leads to `address`.
    fn leads_to(&self, address: &str) {
        let offered = Resolve::Candidates(candidates(&[address.to_owned()]));
        self.stand_in.next(Behaviour::exact().resolving(offered));
    }

    /// The hub's record of the relay without what a link or its user may
    /// change: what the pairing made.
    fn pairing(&self) -> Value {
        let mut record = self.record_file()["relays"][0].clone();
        for field in ["address", "transport", "last_linked_at"] {
            record.as_object_mut().unwrap().remove(field);
        }
        record
    }

    /// The hub monitors the relay remembers, without when each last linked.
    fn remembered(&self) -> Value {
        let mut file = links_file(&self.relay.package, "hub-monitors.json").unwrap();
        for hub in file["hub_monitors"].as_array_mut().unwrap() {
            hub.as_object_mut().unwrap().remove("last_linked_at");
        }
        file
    }

    fn links_made(&self) -> usize {
        times(&self.hub, "monitor", "relay linked")
    }
}

/// TLK-08 at the Monitor layer (R18, D25): a linked relay's record comes to
/// name a plugin that is not installed, at an address only that can use.
/// When the link is lost the relay shows `No transport`, and its reason is
/// worded the same in the links dialog and in the status strip over its row,
/// which reads `Disconnected`. The plugin is installed, the monitor looks a
/// minute later, and the link returns.
#[test]
fn tlk_08_a_relay_without_its_plugin_says_so_and_returns_once_that_is_installed() {
    let mut paired = Paired::new();
    paired.through_foo_at(TRANSPORT_ADDRESS);
    paired.leads_to(&paired.relay.listen().to_string());
    let mut monitor = paired.framed();
    paired.linked(&mut monitor);
    paired.edited(0, |record| record["transport"] = Value::from("bar"));
    open(&mut monitor);
    shows(&mut monitor, LINKS, &["Transport bar"]);
    close(&mut monitor);

    // Its record changed since it was dialled, so nothing waits first.
    paired.relay.kill();
    paired.relay.start_again();
    lists(&mut monitor, &[&["Disconnected", "yak", RELAYED]]);
    let said = format!("○ yak: {}", needs("bar", "not installed"));
    let explained = |screen: &str| strip(screen).as_deref() == Some(said.as_str());
    if monitor.wait_for_screen(explained).is_err() {
        panic!("{said:?} never in the strip:\n{}", monitor.screen());
    }
    open(&mut monitor);
    row(&mut monitor, &["yak", "No transport"]);
    let line = "Transport bar · Not loaded: not installed";
    shows(&mut monitor, LINKS, &[line, &needs("bar", "not installed")]);
    assert_eq!(times(&paired.hub, "monitor", "relay dial failed"), 0);

    paired.leads_to(&paired.relay.listen().to_string());
    paired
        .stand_in
        .install(&paired.plugins(), "bar", EVERYTHING);
    if !paired.still.next_minute(&paired.hub) {
        monitor.send("r").unwrap();
    }
    row(&mut monitor, &["yak", "Linked"]);
    assert_eq!(times(&paired.hub, "monitor", "monitor started"), 1);
    close(&mut monitor);
    paired.linked(&mut monitor);
    paired.finish(monitor);
}

/// TLK-08 at the Monitor layer (R19): others may write the plugin's file, so
/// the monitor does not start it, and `c2 monitor list` says so too. With
/// the permission fixed, Reconnect starts it at once and the relay links:
/// the clock stands still all the while.
#[test]
fn tlk_08_a_fixed_permission_is_seen_at_a_reconnect() {
    let paired = Paired::new();
    paired.through_foo_at(TRANSPORT_ADDRESS);
    paired.leads_to(&paired.relay.listen().to_string());
    let executable = paired.plugins().join("climon2-transport-foo");
    let mode = |mode| fs::set_permissions(&executable, fs::Permissions::from_mode(mode)).unwrap();
    mode(0o775);
    let mut monitor = paired.framed();
    open(&mut monitor);
    row(&mut monitor, &["yak", "No transport"]);
    let why = "writable by group or others";
    shows(&mut monitor, LINKS, &[&needs("foo", why), "[ P Pair ]"]);
    paired.a_second_passes();
    paired.gives(&json!({
        "state": "No transport",
        "why": format!("needs transport foo: {why}"),
        "transport_state": "Not loaded",
        "transport_why": why,
    }));
    assert!(paired.list(&[]).contains(" No transport "));
    assert_eq!(paired.stand_in.runs().len(), 0);

    mode(0o755);
    monitor.send("r").unwrap();
    row(&mut monitor, &["yak", "Linked"]);
    assert_eq!(paired.stand_in.runs().len(), 1);
    close(&mut monitor);
    paired.finish(monitor);
}

/// TLK-13 at the Pair layer (O2-3), the hub end: a relay is remembered at a
/// transport address. The plugin is handed that address as it is stored, and
/// the link comes back with no new pairing when what it leads to moves, and
/// when the stored address is edited. A hub monitor without the plugin says
/// the address needs it, and dials nothing. What the pairing made is the
/// same at both ends throughout, and the relay is never told the address.
#[test]
fn tlk_13_a_link_returns_with_no_new_pairing_when_its_address_or_candidates_move() {
    let paired = Paired::new();
    paired.through_foo_at(TRANSPORT_ADDRESS);
    let made = (paired.pairing(), paired.remembered());
    let first = Proxy::faithful(paired.relay.listen());
    paired.leads_to(&first.address().to_string());
    let mut monitor = paired.monitor();
    paired.linked(&mut monitor);
    let run = paired.stand_in.wait_for_run(1);
    assert_eq!(asked(&run, 1)["params"]["address"], TRANSPORT_ADDRESS);
    assert_eq!(first.accepted().len(), 1);
    leave(monitor);
    drop(first);

    // What the address leads to moved.
    let second = Proxy::faithful(paired.relay.listen());
    paired.leads_to(&second.address().to_string());
    let mut monitor = paired.framed();
    paired.linked(&mut monitor);
    let run = paired.stand_in.wait_for_run(2);
    assert_eq!(asked(&run, 1)["params"]["address"], TRANSPORT_ADDRESS);
    assert_eq!(second.accepted().len(), 1);

    // The user edits the address, the monitor sees that, and the link breaks.
    // Its record changed since it was dialled, so nothing waits first.
    let edit = ["monitor", "edit", "yak", "--address", OTHER_ADDRESS];
    let output = support::pair::piped(&paired.hub, &edit, "", &[]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    open(&mut monitor);
    monitor.wait_for_text(OTHER_ADDRESS).unwrap();
    close(&mut monitor);
    let linked = paired.links_made();
    second.inject(0, Direction::ToHub, &[0xff; 64]);
    asked_of(&run, OTHER_ADDRESS);
    says(&paired.hub, "monitor", "relay linked", linked + 1);
    paired.linked(&mut monitor);
    assert_eq!(second.accepted().len(), 2);
    leave(monitor);

    // A hub monitor that has no such plugin.
    fs::remove_dir_all(paired.plugins()).unwrap();
    let (dials, linked) = (second.accepted().len(), paired.links_made());
    let mut monitor = paired.framed();
    open(&mut monitor);
    row(&mut monitor, &["yak", "No transport", "-", OTHER_ADDRESS]);
    shows(&mut monitor, LINKS, &[&needs("foo", "not installed")]);
    assert_eq!(second.accepted().len(), dials);
    assert_eq!(paired.links_made(), linked);
    close(&mut monitor);

    assert_eq!((paired.pairing(), paired.remembered()), made);
    let theirs = paired.relay.package.isolation.climon2_home().join("links");
    let told = fs::read_to_string(theirs.join("hub-monitors.json")).unwrap();
    let log = support::pair::logged(&paired.relay.package, "relay-");
    assert!(!format!("{told}{log}").contains("tailnet.example"));
    drop(second);
    paired.finish(monitor);
}
