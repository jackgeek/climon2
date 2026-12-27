//! Pairing from the links dialog at the Fault layer (LNK-04, #2068;
//! docs/for-humans/behaviour/monitor/links-dialog.md, "Pairing"): what the
//! form refuses before it dials, relays whose suggested name none can
//! have, the longest name one can suggest, and the keys pressed while a
//! pairing runs. A listener that never answers holds a pairing open, so
//! what a key did meanwhile is read from every frame the host received
//! ([`support::frames`]).
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use climon2_link_peers::hostile::{HostileRelay, Plan};
use climon2_test_term::{
    dialog::{LINKS, LINKS_ROOM, fitted},
    give_up,
};
use std::{
    io::ErrorKind,
    net::{TcpListener, TcpStream},
};
use support::{
    Package, frames,
    links_dialog::{ESCAPE, names, open, paired, row, shows},
    pair::{StillLinks, framed_monitor, framed_monitor_in, leave, rename},
    remote::{finish, report_state, watched},
    stand_in::StandInRelay,
};

/// An address that takes connections and says nothing on them.
struct Silent(TcpListener);

impl Silent {
    fn listening() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        Self(listener)
    }

    fn address(&self) -> String {
        self.0.local_addr().unwrap().to_string()
    }

    /// The next connection made to it that has not been taken.
    fn dialled(&self) -> Option<TcpStream> {
        match self.0.accept() {
            Ok((stream, _)) => Some(stream),
            Err(error) => {
                assert_eq!(error.kind(), ErrorKind::WouldBlock, "{error}");
                None
            }
        }
    }

    /// Waits for a connection.
    fn dial(&self) -> TcpStream {
        give_up::wait_for("a dial", || self.dialled())
    }
}

/// The pairing form's rows holding `address` and as many PIN digits as
/// `digits`, which it never shows.
fn holding(address: &str, digits: usize) -> [String; 2] {
    let dots = "•".repeat(digits);
    [
        format!("Address    [ {address} "),
        format!("PIN        [ {dots} "),
    ]
}

/// LNK-04 (Fault): the pairing form refuses a PIN that is not eight digits,
/// too short, too long or not digits, and a missing address, says why and
/// stays filled, before it dials anything: the relay's address hears from
/// the monitor only once the PIN is right.
#[test]
fn lnk_04_a_bad_pin_or_no_address_is_refused_before_anything_is_dialled() {
    let hub = Package::new();
    let relay = Silent::listening();
    let address = relay.address();
    let mut monitor = framed_monitor(&hub);
    open(&mut monitor);
    monitor.send("p").unwrap();
    shows(&mut monitor, LINKS, &["Pair with a relay", "Address    ["]);

    monitor.send("\t\t12345678\r").unwrap();
    let wanted = "type the address that reaches the relay";
    let [_, pin] = holding("", 8);
    shows(&mut monitor, LINKS, &["Pair with a relay", &pin, wanted]);
    // A new form each time: the reason stays on a form while it is typed
    // in, so there the last one would show already.
    for bad in ["1234567", "123456789", "1234567x"] {
        monitor.send(ESCAPE).unwrap();
        shows(&mut monitor, LINKS, &["[ P Pair ]"]);
        monitor.send(format!("p{address}\t\t{bad}\r")).unwrap();
        let [address, pin] = holding(&address, bad.len());
        let wanted = "a PIN is 8 digits; hyphens and spaces are ignored";
        let refused = ["Pair with a relay", &address, &pin, wanted];
        shows(&mut monitor, LINKS, &refused);
    }
    monitor.send("\x7f".repeat(8)).unwrap();
    monitor.send("12345678\r").unwrap();
    // The first connection it hears of is this one, and it is the last.
    drop(relay.dial());
    let failed = format!("pairing with the relay at {address} failed: ");
    shows(&mut monitor, LINKS, &["Pair with a relay", &failed]);
    assert!(relay.dialled().is_none(), "dialled with a bad PIN");
    leave(monitor);
    hub.assert_clean();
}

/// LNK-04 (Fault): while a pairing runs, typing, Escape, the jump to
/// attention, the palette and the dialog's own key do nothing: the form
/// keeps what it held, nothing opens or closes, and the session needing
/// attention keeps it. Once the pairing has failed the form is still
/// filled, and the same jump works. Exit works while a pairing runs.
#[test]
fn lnk_04_only_exit_acts_while_a_pairing_runs() {
    let hub = Package::new();
    watched(&hub, "asks");
    let relay = Silent::listening();
    let address = relay.address();
    let mut monitor = framed_monitor(&hub);
    support::remote::shows(&mut monitor, "Running");
    report_state(&hub, "asks", "blocked");
    support::remote::shows(&mut monitor, "Needs attention");
    open(&mut monitor);
    monitor.send("p").unwrap();
    shows(&mut monitor, LINKS, &["Pair with a relay", "Address    ["]);
    monitor.send(format!("{address}\t\t12345678")).unwrap();
    let [address_row, pin_row] = holding(&address, 8);
    shows(&mut monitor, LINKS, &[&address_row, &pin_row]);

    let mark = monitor.received_total();
    // One write with the Enter that starts it, so that they all come while
    // it runs, however slow the machine is.
    let keys = ["9", "\x7f", "\t", ESCAPE, "\x06", "\x10", "\x0c", "p"].concat();
    monitor.send(format!("\r{keys}")).unwrap();
    let held = relay.dial();
    let pairing = format!("Pairing with the relay at {address}...");
    give_up::wait_for("the pairing to say it runs", || {
        let frames = frames::since(&monitor, mark);
        frames
            .iter()
            .any(|frame| frame.contains(&pairing))
            .then_some(())
    });
    monitor.wait_for_unread_input(0).unwrap();
    drop(held);
    let failed = format!("pairing with the relay at {address} failed: ");
    shows(
        &mut monitor,
        LINKS,
        &["Pair with a relay", &address_row, &pin_row, &failed],
    );
    for frame in frames::since(&monitor, mark) {
        assert!(frame.contains("Pair with a relay"), "{frame}");
        assert!(!frame.contains("Type a command"), "{frame}");
        assert!(!frame.contains("Acknowledged"), "{frame}");
    }
    monitor.send("\x06").unwrap();
    support::remote::shows(&mut monitor, "Acknowledged");
    assert!(!monitor.screen().contains("Pair with a relay"));

    open(&mut monitor);
    monitor.send("p").unwrap();
    shows(&mut monitor, LINKS, &["Pair with a relay", "Address    ["]);
    monitor.send(format!("{address}\t\t12345678\r")).unwrap();
    let held = relay.dial();
    shows(&mut monitor, LINKS, &[&pairing]);
    leave(monitor);
    drop(held);
    finish(&hub);
    hub.assert_clean();
}

/// A relay that suggests `name` and holds the link it then gets.
fn suggesting(name: &str) -> HostileRelay {
    let held = Plan::Held {
        advertised: Vec::new(),
        answer: Box::new(|_| Vec::new()),
    };
    HostileRelay::start(name, vec![held])
}

/// LNK-04 (Fault): relays that suggest `local`, which is this machine, and
/// no name at all are shown as `relay` and remembered as `relay` and
/// `relay-2`. The naming form refuses `local` in any letter case, with
/// spaces round it or with characters that are not shown in it, an empty
/// name and another relay's, says why, and Escape keeps the name the relay
/// was remembered under, its suffix included.
#[test]
fn lnk_04_a_relay_that_suggests_local_or_nothing_is_named_relay() {
    let hub = Package::new();
    let still = StillLinks::new(&hub);
    let ox = StandInRelay::advertising(Vec::new());
    paired(&hub, &ox);
    rename(&hub, &["ox"]);
    let relays = ["local", ""].map(suggesting);
    let mut monitor = framed_monitor_in(&hub, serde_json::json!({}), &still.monitor());
    open(&mut monitor);
    let remembered = [&["ox", "relay"][..], &["ox", "relay", "relay-2"]];
    for (relay, remembered) in relays.iter().zip(remembered) {
        monitor.send("p").unwrap();
        shows(&mut monitor, LINKS, &["Pair with a relay", "Address    ["]);
        let (address, pin) = (relay.address(), relay.pin());
        monitor.send(format!("{address}\t\t{pin}\r")).unwrap();
        let form = [
            "Name the relay",
            "Paired. Suggested name: relay.",
            "Name       [ relay ",
        ];
        shows(&mut monitor, LINKS, &form);
        assert_eq!(names(&hub), remembered);

        let mut typed = "relay".chars().count();
        let local = "a relay cannot be named local: that name is this machine's";
        // No reason follows itself, as the last one stays while the next
        // name is typed.
        let refused = [
            ("local", local),
            ("", "a relay needs a name"),
            (" LoCaL ", local),
            ("ox", "another relay is already named ox"),
            ("lo\u{200b}cal", local),
        ];
        for (name, why) in refused {
            let clear = "\x7f".repeat(typed);
            monitor.send(format!("{clear}{name}\r")).unwrap();
            shows(&mut monitor, LINKS, &["Name the relay", why]);
            typed = name.chars().count();
        }
        monitor.send(ESCAPE).unwrap();
        row(&mut monitor, &[remembered.last().unwrap(), "Linked"]);
        assert_eq!(names(&hub), remembered);
    }
    leave(monitor);
    for relay in relays {
        relay.finish();
    }
    ox.finish();
    hub.assert_clean();
}

/// PAIR-09 (Fault; #2310): the longest name a relay can suggest, 64 bytes,
/// is too long for the two lines of the naming form that quote it: each is
/// cut with `…` to the dialog's width. The name field and the hub monitor's
/// record hold it whole, and Enter offers it whole, so that another
/// relay's name is refused by its last character.
#[test]
fn pair_09_the_longest_suggested_name_is_cut_only_where_it_is_quoted() {
    let hub = Package::new();
    let still = StillLinks::new(&hub);
    let name = format!("{}z", "n".repeat(63));
    let ox = StandInRelay::advertising(Vec::new());
    paired(&hub, &ox);
    rename(&hub, &[&name]);
    let relay = suggesting(&name);
    let mut monitor = framed_monitor_in(&hub, serde_json::json!({}), &still.monitor());
    open(&mut monitor);
    monitor.send("p").unwrap();
    shows(&mut monitor, LINKS, &["Pair with a relay", "Address    ["]);
    let (address, pin) = (relay.address(), relay.pin());
    monitor.send(format!("{address}\t\t{pin}\r")).unwrap();
    let suggests = fitted(&format!("Paired. Suggested name: {name}."));
    let refused = fitted(&format!("another relay is already named {name}"));
    for line in [&suggests, &refused] {
        assert!(line.ends_with("n…"), "{line}");
        assert_eq!(line.chars().count(), LINKS_ROOM, "{line}");
    }
    let held = format!("Name       [ {name} ");
    shows(&mut monitor, LINKS, &["Name the relay", &suggests, &held]);
    let second = format!("{}-2", "n".repeat(62));
    assert_eq!(names(&hub), [name.clone(), second.clone()]);
    monitor.send("\r").unwrap();
    shows(&mut monitor, LINKS, &["Name the relay", &refused, &held]);
    // One character less is a name no relay has.
    monitor.send("\x7f\r").unwrap();
    give_up::wait_for("the name without its last character", || {
        (names(&hub) == [name.clone(), "n".repeat(63)]).then_some(())
    });
    leave(monitor);
    relay.finish();
    ox.finish();
    hub.assert_clean();
}
