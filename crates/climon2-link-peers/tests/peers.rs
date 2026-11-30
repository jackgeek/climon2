//! The link peers run on every platform (#550): the stand-in hub monitor
//! pairs with the link peer stand-in over loopback and dials it.

use climon2_link_peers::{
    Link,
    hub::{self, HubLink},
    stand_in::{Defect, StandInRelay},
};
use std::time::Duration;

const WAIT: Duration = Duration::from_secs(30);

/// The hub stand-in pairs from the relay stand-in's PIN and learns its
/// identity; its dial reaches the relay stand-in, whose link is made with
/// another key, so the handshake fails and the link ends on its own
/// instead of staying established.
#[test]
fn the_hub_stand_in_pairs_with_the_relay_stand_in_and_dials_it() {
    let relay = StandInRelay::start(Defect::LinksWithAnotherKey);
    let paired = hub::pair(relay.address(), relay.pin(), WAIT).unwrap();
    assert_eq!(paired.relay(), relay.identity());

    let link: HubLink = hub::link(relay.address(), paired, WAIT).join().unwrap();
    assert!(matches!(link, Link::Ended(_)), "{link:?}");
    relay.finish();
}

/// A PIN that is no PIN is refused before anything is dialled.
#[test]
fn a_hub_stand_in_refuses_a_malformed_pin() {
    let relay = StandInRelay::start(Defect::Exact);
    let refused = hub::pair(relay.address(), "not a pin", WAIT);
    assert!(refused.is_err());
}
