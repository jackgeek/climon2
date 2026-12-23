//! The blanket check "one origin" for the web monitor's own process (spec
//! #1300, Testing Decisions; THR-09): it contacted nothing outside the
//! machine.
//!
//! The harness asks the operating system for every internet socket the
//! process holds, each time it signals the web monitor and when it ends a
//! web monitor that its test left running. Each must be bound to a
//! loopback address, and one that is connected must be connected to a
//! loopback address. The push service stand-in and every other stand-in
//! listen on loopback addresses, so they pass.
//!
//! **What it does not show.** It sees the sockets the process holds at
//! those moments. A connection that was opened and closed before is not
//! seen.
use std::net::SocketAddr;

/// An internet socket a process holds.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Held {
    /// The address it is bound to.
    pub local: SocketAddr,
    /// The address it is connected to, if it is connected.
    pub remote: Option<SocketAddr>,
}

/// The first of `held` that reaches beyond the machine, said in words:
/// one that is not bound to a loopback address, or is connected to an
/// address that is not one. `None` when all stay inside.
pub fn beyond(held: &[Held]) -> Option<String> {
    held.iter().find_map(|socket| {
        if !inside(socket.local) {
            return Some(format!(
                "holds a socket at {}, which is not a loopback address",
                socket.local
            ));
        }
        let remote = socket.remote.filter(|remote| !inside(*remote))?;
        Some(format!(
            "is connected to {remote}, which is outside the machine"
        ))
    })
}

/// Whether `address` is a loopback address, written as IPv4 or as IPv6.
fn inside(address: SocketAddr) -> bool {
    address.ip().to_canonical().is_loopback()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn held(local: &str, remote: Option<&str>) -> Held {
        Held {
            local: local.parse().unwrap(),
            remote: remote.map(|remote| remote.parse().unwrap()),
        }
    }

    #[test]
    fn loopback_sockets_stay_inside_the_machine() {
        let inside = [
            held("127.0.0.1:7280", None),
            held("[::1]:7280", None),
            held("127.0.0.1:7280", Some("127.0.0.1:50000")),
            held("[::1]:50001", Some("[::1]:7280")),
            held("[::ffff:127.0.0.1]:7280", Some("[::ffff:127.0.0.1]:50002")),
            held("127.8.9.10:7280", None),
        ];
        assert_eq!(beyond(&inside), None);
        assert_eq!(beyond(&[]), None);
    }

    #[test]
    fn a_socket_bound_or_connected_elsewhere_reaches_beyond() {
        for (socket, said) in [
            (
                held("0.0.0.0:7280", None),
                "holds a socket at 0.0.0.0:7280, which is not a loopback address",
            ),
            (
                held("[::]:7280", None),
                "holds a socket at [::]:7280, which is not a loopback address",
            ),
            (
                held("192.0.2.7:50000", Some("192.0.2.1:443")),
                "holds a socket at 192.0.2.7:50000, which is not a loopback address",
            ),
            (
                held("127.0.0.1:50000", Some("192.0.2.1:443")),
                "is connected to 192.0.2.1:443, which is outside the machine",
            ),
            (
                held("[::1]:50000", Some("[2001:db8::1]:443")),
                "is connected to [2001:db8::1]:443, which is outside the machine",
            ),
        ] {
            let all = [held("127.0.0.1:7280", None), socket];
            assert_eq!(beyond(&all).as_deref(), Some(said));
        }
    }
}
