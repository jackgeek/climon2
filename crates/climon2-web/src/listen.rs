//! The web monitor's listeners (ADR 0017; resolution #235, items 1 to 3):
//! TCP on loopback only, IPv4 and IPv6, on one port. A port that is taken
//! refuses the start, and no other is tried.
use climon2_platform::loopback::Loopback;
use std::{
    io,
    net::{SocketAddr, TcpListener},
};

/// How a listener is bound on one loopback address at a port: the
/// platform's [`Loopback::listen`], or a test's stand-in for it.
pub(crate) type Bind<'a> = &'a dyn Fn(Loopback, u16) -> io::Result<Option<TcpListener>>;

/// A listener on each loopback address this machine has, at `port`, all or
/// nothing: one that cannot be bound is a start failure that names the
/// address asked for, and every listener bound before it closes again. A
/// machine without one of the two addresses gets the other alone.
pub(crate) fn loopback(port: u16, bind: Bind<'_>) -> io::Result<Vec<TcpListener>> {
    let mut listeners = Vec::new();
    for family in Loopback::BOTH {
        let bound = bind(family, port).map_err(|error| refused(family.address(port), &error))?;
        listeners.extend(bound);
    }
    if listeners.is_empty() {
        return Err(io::Error::other(format!(
            "cannot listen on port {port}: this machine has no loopback address"
        )));
    }
    Ok(listeners)
}

/// The one port of `listeners`, which a web monitor that restarted in
/// place for an upgrade handed over (#1415): each must be bound to one of
/// this machine's two loopback addresses, all at one port, as
/// [`loopback`] binds them. Anything else refuses the start: the web
/// monitor serves on loopback only, whatever it is handed.
pub(crate) fn handed(listeners: &[TcpListener]) -> io::Result<u16> {
    let addresses = listeners.iter().map(TcpListener::local_addr);
    let addresses = addresses.collect::<io::Result<Vec<_>>>()?;
    let port = addresses.first().map(SocketAddr::port);
    let ours = |address: &SocketAddr| {
        let both = Loopback::BOTH.iter();
        port.is_some_and(|port| both.clone().any(|family| family.address(port) == *address))
    };
    match port {
        Some(port) if addresses.iter().all(ours) => Ok(port),
        _ => Err(io::Error::other(format!(
            "what was handed over does not listen on loopback at one port: {addresses:?}"
        ))),
    }
}

/// The start failure for `address`, which could not be bound.
fn refused(address: SocketAddr, error: &io::Error) -> io::Error {
    let why = if error.kind() == io::ErrorKind::AddrInUse {
        "another program is using the port, and c2 web uses no other (the web.port setting \
         chooses it)"
            .to_owned()
    } else {
        error.to_string()
    };
    io::Error::new(error.kind(), format!("cannot listen on {address}: {why}"))
}

/// The address each of `listeners` is bound to, an `and` before the last,
/// as the start line shows them.
pub(crate) fn listed(listeners: &[TcpListener]) -> io::Result<String> {
    let addresses = listeners
        .iter()
        .map(|listener| listener.local_addr().map(|address| address.to_string()))
        .collect::<io::Result<Vec<_>>>()?;
    Ok(addresses.join(" and "))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::{cell::RefCell, net::Ipv6Addr};

    /// Binds as the platform does, on a port of the system's choosing in
    /// place of the one asked for, so no test needs a port to be free.
    pub(crate) fn any_port(family: Loopback, _port: u16) -> io::Result<Option<TcpListener>> {
        family.listen(0)
    }

    /// #1415: listeners that were handed over are taken only when each is
    /// on a loopback address and all are at one port, which is theirs and
    /// not the settings'. Anything else is refused and named.
    #[test]
    fn handed_listeners_are_on_loopback_at_one_port_or_refused() {
        let fourth = Loopback::V4.listen(0).unwrap().expect("IPv4 loopback");
        let port = fourth.local_addr().unwrap().port();
        let mut ours = vec![fourth];
        // The port may be another program's on the other address.
        ours.extend(Loopback::V6.listen(port).ok().flatten());
        assert_eq!(handed(&ours).unwrap(), port);
        assert_eq!(handed(&ours[..1]).unwrap(), port);

        let other = Loopback::V4.listen(0).unwrap().expect("IPv4 loopback");
        let other_port = other.local_addr().unwrap().port();
        let refused = handed(&[ours.remove(0), other]).unwrap_err().to_string();
        assert_eq!(
            refused,
            format!(
                "what was handed over does not listen on loopback at one port: \
                 [127.0.0.1:{port}, 127.0.0.1:{other_port}]"
            )
        );
        let every = TcpListener::bind("0.0.0.0:0").unwrap();
        let refused = handed(&[every]).unwrap_err().to_string();
        assert!(refused.contains("[0.0.0.0:"), "{refused}");
        let nothing = handed(&[]).unwrap_err().to_string();
        assert!(nothing.ends_with("at one port: []"), "{nothing}");
    }

    fn failing(kind: io::ErrorKind) -> io::Result<Option<TcpListener>> {
        Err(io::Error::from(kind))
    }

    /// R2: one listener on each loopback address, IPv4 first, each asked
    /// for at the one port.
    #[test]
    fn it_listens_on_both_loopback_addresses_at_the_one_port() {
        let asked = RefCell::new(Vec::new());
        let listeners = loopback(7280, &|family, port| {
            asked.borrow_mut().push((family, port));
            any_port(family, port)
        })
        .unwrap();
        assert_eq!(
            asked.into_inner(),
            [(Loopback::V4, 7280), (Loopback::V6, 7280)]
        );
        assert!(listeners[0].local_addr().unwrap().ip().is_loopback());
        if let Some(sixth) = listeners.get(1) {
            assert_eq!(sixth.local_addr().unwrap().ip(), Ipv6Addr::LOCALHOST);
        }
        let ports: Vec<_> = listeners
            .iter()
            .map(|listener| listener.local_addr().unwrap().port())
            .collect();
        let expected = match ports.as_slice() {
            [fourth] => format!("127.0.0.1:{fourth}"),
            [fourth, sixth] => format!("127.0.0.1:{fourth} and [::1]:{sixth}"),
            other => panic!("one or two listeners: {other:?}"),
        };
        assert_eq!(listed(&listeners).unwrap(), expected);
    }

    /// R3: a port in use on either address refuses the start, saying that
    /// no other port is tried and which setting chooses it. Nothing stays
    /// bound.
    #[test]
    fn a_port_in_use_on_either_address_refuses_the_start() {
        let taken = "another program is using the port, and c2 web uses no other (the \
                     web.port setting chooses it)";
        let refused = loopback(7280, &|_, _| failing(io::ErrorKind::AddrInUse)).unwrap_err();
        assert_eq!(refused.kind(), io::ErrorKind::AddrInUse);
        assert_eq!(
            refused.to_string(),
            format!("cannot listen on 127.0.0.1:7280: {taken}")
        );
        let bound = RefCell::new(None);
        let refused = loopback(7281, &|family, port| match family {
            Loopback::V4 => {
                let listener = any_port(family, port)?.expect("IPv4 loopback");
                bound.replace(Some(listener.local_addr().unwrap()));
                Ok(Some(listener))
            }
            Loopback::V6 => failing(io::ErrorKind::AddrInUse),
        })
        .unwrap_err();
        assert_eq!(
            refused.to_string(),
            format!("cannot listen on [::1]:7281: {taken}")
        );
        let closed = bound.into_inner().expect("the IPv4 listener was bound");
        assert!(std::net::TcpStream::connect(closed).is_err());
    }

    /// Any other failure refuses the start with the system's own reason.
    #[test]
    fn any_other_failure_refuses_the_start_with_its_reason() {
        let refused = loopback(1, &|_, _| failing(io::ErrorKind::PermissionDenied)).unwrap_err();
        assert_eq!(refused.kind(), io::ErrorKind::PermissionDenied);
        assert_eq!(
            refused.to_string(),
            format!(
                "cannot listen on 127.0.0.1:1: {}",
                io::Error::from(io::ErrorKind::PermissionDenied)
            )
        );
    }

    /// A machine without one loopback address listens on the other alone,
    /// and one with neither cannot start.
    #[test]
    fn a_machine_without_one_address_listens_on_the_other_alone() {
        for missing in Loopback::BOTH {
            let listeners = loopback(7280, &|family, _| {
                if family == missing {
                    return Ok(None);
                }
                Ok(Some(TcpListener::bind("127.0.0.1:0")?))
            })
            .unwrap();
            assert_eq!(listeners.len(), 1, "{missing:?}");
        }
        let refused = loopback(7280, &|_, _| Ok(None)).unwrap_err();
        assert_eq!(
            refused.to_string(),
            "cannot listen on port 7280: this machine has no loopback address"
        );
    }
}
