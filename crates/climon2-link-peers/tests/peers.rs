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

/// A proxy that refuses takes a connection and closes it at once, carrying
/// nothing and recording nothing, so a test can keep a dropped link down
/// for as long as it looks at the gap. Once it stops refusing it carries
/// again.
#[test]
fn a_refusing_proxy_closes_each_connection_and_records_none() {
    use climon2_link_peers::proxy::Proxy;
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};

    let relay = TcpListener::bind("127.0.0.1:0").unwrap();
    let proxy = Proxy::faithful(relay.local_addr().unwrap());
    proxy.refuse(true);
    let mut refused = TcpStream::connect(proxy.address()).unwrap();
    let mut byte = [0];
    // A reset or an end, as the platform closes it; never a byte.
    assert!(matches!(refused.read(&mut byte), Ok(0) | Err(_)));
    assert!(proxy.carried().is_empty(), "nothing is recorded");
    assert!(proxy.accepted().is_empty(), "nothing is recorded");

    proxy.refuse(false);
    let mut carried = TcpStream::connect(proxy.address()).unwrap();
    carried.write_all(b"x").unwrap();
    let (mut arrived, _) = relay.accept().unwrap();
    arrived.read_exact(&mut byte).unwrap();
    assert_eq!(&byte, b"x");
    assert_eq!(proxy.carried().len(), 1);
    assert_eq!(proxy.accepted().len(), 1);
}
