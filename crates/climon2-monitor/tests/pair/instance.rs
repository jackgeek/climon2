//! #707 (HOME-03 at the Contract layer; spec #705, R2 and R8): the monitor
//! instance a pairer states on the check connection that follows its
//! pairing, as the test's relay sees it.

use super::*;
use climon2_monitor::{Action, LinkNews, Linking};

impl TestRelay {
    /// Takes the next link connection, from the hub monitor `seen` paired
    /// as, and gives the monitor instance its Hello states.
    fn greeted(&self, seen: &Seen) -> MonitorInstance {
        let Invitation::Paired(hub) = &seen.paired else {
            panic!("a relay that paired");
        };
        let hello = Hello::new("9.9.9", &self.name, LARGEST_RECORD).unwrap();
        let mut linking = RelayEnd::new(Revisions::published(), self.invitations.clone()).linking(
            self.identity.clone(),
            vec![PublicKey::from_bytes(*hub.key())],
            hello,
        );
        let stream = self.listener.accept(WAIT).unwrap();
        let mut instance = None;
        drive(&mut linking, &mut Wire(stream), &mut System, |end| {
            instance = stated(end);
            Ok([Next::Wait, Next::Stop][usize::from(instance.is_some())])
        })
        .unwrap();
        instance.expect("a link")
    }
}

/// HOME-03 (Contract; R2, R8): a pairer's check connection sends an
/// ordinary Hello with the monitor instance of its own process. A pairing
/// command states one random value however many relays it pairs with, and
/// another process another; a relay never sees 16 zero bytes.
#[test]
fn home_03_a_pairing_command_states_its_own_monitor_instance() {
    let (_directory, home) = home();
    let greeting = Greeting::starting(LARGEST_RECORD);
    let mut seen = Vec::new();
    for (name, greeting) in [
        ("buildbox", greeting),
        ("yak", greeting),
        ("zebu", Greeting::starting(LARGEST_RECORD)),
    ] {
        let (mut relay, pin) = invited(name);
        let address = relay.address.to_string();
        let planned = links::plan(&home, &address, None, None).unwrap();
        planned
            .pair(&pin, greeting, &climon2_monitor::System)
            .unwrap();
        seen.push(relay.seen().instance.expect("a first link"));
    }
    assert_eq!(seen[0], seen[1], "one process, one instance");
    assert_ne!(seen[0], seen[2], "another process, another instance");
    assert!(!seen.contains(&MonitorInstance::RELAY), "{seen:?}");
}

/// HOME-03 (Contract; R2, R8): a running monitor that pairs from its links
/// dialog states its own monitor instance on the check connection, the
/// one it then states when it dials the relay it paired with.
#[test]
fn home_03_a_dialog_pairing_states_the_monitors_own_instance() {
    let (_directory, home) = home();
    let mut monitor = common::started(home.root());
    let (mut relay, pin) = invited("buildbox");
    let address = relay.address.to_string();
    let asked = Action::Link(Linking::Pair {
        address,
        pin,
        transport: None,
    });
    monitor.act(asked, common::now(), &common::Fake);
    assert!(matches!(news(&mut monitor), LinkNews::Paired(_)));
    let seen = relay.seen();
    let checked = seen.instance.expect("a first link");
    assert_ne!(checked, MonitorInstance::RELAY);
    let greeted = stepped(&mut monitor, || relay.greeted(&seen));
    assert_eq!(greeted, checked, "the monitor's own dial");
    common::leave(&mut monitor);
}
