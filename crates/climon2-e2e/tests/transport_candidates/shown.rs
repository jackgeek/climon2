//! #2404 (spec #2370, What the user sees; resolution #938) at the Monitor
//! layer: the transport line of the packaged monitor's links dialog, and
//! `c2 monitor list` beside it (TLK-07, TLK-14, WIRE-09). The plugin is the
//! plugin stand-in as a real program. A release archive has no clock hook,
//! so there the status file's second passes in real time.
use super::*;
use climon2_test_term::dialog::{LINKS, boxed};
use support::{
    links_dialog::{open, shows},
    pair::{framed_monitor_in, piped},
};

impl Paired {
    /// [`Paired::monitor`] with chrome, so that its dialog has a frame.
    pub(super) fn framed(&self) -> Terminal {
        framed_monitor_in(&self.hub, json!({}), &self.still.monitor())
    }

    /// What `c2 monitor list` prints with `flags`.
    pub(super) fn list(&self, flags: &[&str]) -> String {
        let args = [&["monitor", "list"], flags].concat();
        let output = piped(&self.hub, &args, "", &[]);
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        String::from_utf8(output.stdout).unwrap()
    }

    /// The one relay of `c2 monitor list --json`.
    fn json(&self) -> Value {
        let relays: Value = serde_json::from_str(&self.list(&["--json"])).unwrap();
        relays[0].clone()
    }

    /// Waits until the hub's one running monitor gives `fields` in
    /// `c2 monitor list --json`.
    pub(super) fn gives(&self, fields: &Value) {
        let wanted = fields.as_object().unwrap();
        give_up::wait_for(&format!("{fields} in the list"), || {
            let relay = self.json();
            let view = &relay["monitors"][0];
            let same = wanted.iter().all(|(field, value)| &view[field] == value);
            same.then_some(())
        });
    }

    /// The links' clock moves past the second between two writes of a
    /// plugin's state; in a release archive real time does.
    pub(super) fn a_second_passes(&self) {
        if let Some(clock) = self.still.monitor_clock() {
            clock.set(1_000);
        }
    }
}

/// TLK-07 at the Monitor layer (D24): linked through the second of three
/// candidates, the links dialog's transport line ends with that
/// candidate's address, and `c2 monitor list` gives it too. When the link
/// ends the ending goes, in both, and the link store never held it.
#[test]
fn tlk_07_the_transport_line_gains_and_loses_its_linked_through_ending() {
    let mut paired = Paired::new();
    paired.through_foo_at(TRANSPORT_ADDRESS);
    let refusing = Refusing::bind();
    let third = Proxy::faithful(paired.relay.listen());
    let candidate = paired.relay.listen().to_string();
    let order = [
        refusing.address().to_string(),
        candidate.clone(),
        third.address().to_string(),
    ];
    let silent = Behaviour::exact().resolving(Resolve::Silent);
    paired.stand_in.next(silent);
    let mut monitor = paired.framed();
    let run = paired.stand_in.wait_for_run(1);
    asked(&run, 1);
    run.notify("state", &json!({"state": "up"}));
    run.offer(&candidates(&order));
    paired.linked(&mut monitor);
    open(&mut monitor);
    let through = format!("Transport foo · Up · linked through {candidate}");
    shows(&mut monitor, LINKS, &[&through]);
    paired.a_second_passes();
    paired.gives(&json!({"transport_state": "Up", "linked_through": candidate}));

    paired.relay.kill();
    // The whole line: the one with its ending starts the same.
    let ended = |screen: &str| {
        let lines = boxed(screen, LINKS)?;
        let ended = |line: &String| line.trim_end() == "Transport foo · Up";
        lines.iter().any(ended).then_some(())
    };
    support::found(&mut monitor, ended).unwrap_or_else(|_| panic!("{}", monitor.screen()));
    paired.gives(&json!({
        "state": "Link lost", "transport_state": "Up", "linked_through": null
    }));
    assert!(!paired.record_file().to_string().contains(&candidate));
    drop(third);
    paired.relay.start_again();
    support::links_dialog::close(&mut monitor);
    paired.finish(monitor);
}

/// TLK-07 at the Monitor layer (D24): a plugin that is not installed leaves
/// the relay its stored address, and the line says why the plugin does not
/// run and that the link goes through the stored address.
#[test]
fn tlk_07_a_link_at_the_stored_address_says_so() {
    let paired = Paired::new();
    paired.through_foo_at(&paired.relay.listen().to_string());
    let plugins = paired.hub.isolation.climon2_home().join("plugins");
    fs::remove_dir_all(plugins).unwrap();
    let mut monitor = paired.framed();
    paired.linked(&mut monitor);
    open(&mut monitor);
    let line = "Transport foo · Not loaded: not installed · linked through the stored address";
    shows(&mut monitor, LINKS, &[line]);
    support::links_dialog::close(&mut monitor);
    paired.finish(monitor);
}

/// WIRE-09 at the Monitor layer (W32-34, D8): the transport line gives the
/// host's own sentence for the code, an unknown one read as `internal`,
/// then the plugin's message in quotes. The message has 501 characters
/// besides its control characters: the line cuts it to its row, and
/// `c2 monitor list` gives it whole, its control characters gone and cut to
/// 500.
#[test]
fn wire_09_the_line_gives_the_hosts_sentence_then_the_plugins_words_in_quotes() {
    let paired = Paired::new();
    paired.through_foo_at(TRANSPORT_ADDRESS);
    let silent = Behaviour::exact().resolving(Resolve::Silent);
    paired.stand_in.next(silent);
    let mut monitor = paired.framed();
    let run = paired.stand_in.wait_for_run(1);
    asked(&run, 1);
    open(&mut monitor);
    shows(&mut monitor, LINKS, &["Transport foo · Starting"]);
    let message = format!("\u{7}\u{1b}]0;{}\r\n", "x".repeat(498));
    let words = format!("]0;{}", "x".repeat(497));
    let states = |code: &str| {
        let state = json!({"state": "retrying", "code": code, "message": message});
        run.notify("state", &state);
    };
    states("provider-error");
    let line = "Transport foo · Retrying: its provider reported a fault; the plugin says \"]0;xx";
    let lines = shows(&mut monitor, LINKS, &[line]);
    let shown = lines.iter().find(|shown| shown.starts_with(line)).unwrap();
    assert!(shown.ends_with("x…"), "{lines:#?}");
    states("solar-flare");
    let line = "Transport foo · Retrying: the plugin failed; the plugin says \"]0;xx";
    shows(&mut monitor, LINKS, &[line]);
    paired.a_second_passes();
    // Its link thread still waits for the plugin: the relay is dialling.
    paired.gives(&json!({
        "state": "Dialling",
        "transport_state": "Retrying",
        "transport_why": format!("the plugin failed; the plugin says \"{words}\""),
        "linked_through": null,
    }));
    support::links_dialog::close(&mut monitor);
    paired.finish(monitor);
}

/// TLK-14 for `c2 monitor list` (D44-46): the table has the transport's
/// name after the address and no other word of it. With no monitor running
/// the name is all there is, `-` for a relay with none, and the list starts
/// no plugin.
#[test]
fn tlk_14_the_list_names_each_relays_transport_and_starts_no_plugin() {
    let paired = Paired::new();
    let columns = || {
        let table = paired.list(&[]);
        let lines: Vec<_> = table.lines().map(str::to_owned).collect();
        let [headings, row] = &lines[..] else {
            panic!("{table}")
        };
        let at = |heading| headings.find(heading).unwrap_or_else(|| panic!("{table}"));
        let (address, transport, last) = (at("ADDRESS"), at("TRANSPORT"), at("LAST LINKED"));
        assert!(address < transport && transport < last, "{table}");
        (row[transport..last].trim().to_owned(), row.clone())
    };
    assert_eq!(columns().0, "-");
    assert_eq!(paired.json()["transport"], Value::Null);
    paired.through_foo_at(TRANSPORT_ADDRESS);
    assert_eq!(columns().0, "foo");
    let relay = paired.json();
    assert_eq!(
        (&relay["transport"], &relay["monitors"]),
        (&json!("foo"), &json!([]))
    );
    assert_eq!(paired.stand_in.runs().len(), 0);

    let monitor = paired.monitor();
    let run = paired.stand_in.wait_for_run(1);
    run.wait_for_message("resolve");
    paired.a_second_passes();
    paired.gives(&json!({
        "transport_state": "Starting", "transport_why": null, "linked_through": null
    }));
    let (transport, row) = columns();
    assert_eq!(transport, "foo");
    assert!(!row.contains("Starting"), "{row}");
    assert_eq!(paired.stand_in.runs().len(), 1);
    paired.finish(monitor);
}
