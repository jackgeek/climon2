//! A process's internet sockets on macOS, as `lsof` lists them.
use super::Held;
use std::{
    io,
    net::{IpAddr, Ipv4Addr, SocketAddr},
    process::Command,
};

pub(super) fn listeners(pid: u32) -> Vec<SocketAddr> {
    // -a: all of the conditions; -n -P: addresses and ports as numbers;
    // -Fn: one field to a line, each file's name on a line that begins `n`.
    let output = Command::new("/usr/sbin/lsof")
        .args(["-a", "-n", "-P", "-iTCP", "-sTCP:LISTEN", "-Fn", "-p"])
        .arg(pid.to_string())
        .output()
        .expect("run lsof");
    // lsof fails when it lists no file: a process without a listener.
    listed(&String::from_utf8_lossy(&output.stdout))
}

/// Every internet socket that `pid` holds: none for a process that has
/// ended, of which lsof lists nothing. Always `Some`: lsof names every
/// socket it lists.
///
/// # Errors
///
/// When lsof cannot be run.
pub(super) fn held(pid: u32) -> io::Result<Option<Vec<Held>>> {
    // As for the listeners, with every internet socket: -i alone.
    let output = Command::new("/usr/sbin/lsof")
        .args(["-a", "-n", "-P", "-i", "-Fn", "-p"])
        .arg(pid.to_string())
        .output()?;
    Ok(Some(sockets(&String::from_utf8_lossy(&output.stdout))))
}

/// The socket on each name line of `lsof -Fn` output.
fn sockets(output: &str) -> Vec<Held> {
    output
        .lines()
        .filter_map(|line| line.strip_prefix('n'))
        .map(|name| socket(name).unwrap_or_else(|| panic!("lsof names {name:?}")))
        .collect()
}

/// The socket lsof names: the address it is bound to, and after `->` the
/// one it is connected to. A socket bound to no address or no port, which
/// lsof writes with `*`, is given as bound to every address or to port 0.
fn socket(name: &str) -> Option<Held> {
    let (local, remote) = match name.split_once("->") {
        Some((local, remote)) => (local, Some(remote)),
        None => (name, None),
    };
    let remote = match remote {
        Some(remote) => Some(remote.parse().ok()?),
        None => None,
    };
    let (host, port) = local.rsplit_once(':')?;
    let port = if port == "*" { 0 } else { port.parse().ok()? };
    let local = match host {
        "*" => SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), port),
        host => format!("{host}:{port}").parse().ok()?,
    };
    Some(Held { local, remote })
}

/// The address on each name line of `lsof -Fn` output.
fn listed(output: &str) -> Vec<SocketAddr> {
    output
        .lines()
        .filter_map(|line| line.strip_prefix('n'))
        .map(|name| address(name).unwrap_or_else(|| panic!("lsof names {name:?}")))
        .collect()
}

/// The address lsof names: `127.0.0.1:7280`, `[::1]:7280`, or `*:7280` for
/// a listener on every address, which is given as the IPv4 one.
fn address(name: &str) -> Option<SocketAddr> {
    if let Some(port) = name.strip_prefix("*:") {
        let every = IpAddr::V4(Ipv4Addr::UNSPECIFIED);
        return Some(SocketAddr::new(every, port.parse().ok()?));
    }
    name.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_name_line_is_an_address() {
        let output = "p4242\nf7\nn127.0.0.1:7280\nf8\nn[::1]:7280\nf9\nn*:8080\n";
        let listed: Vec<_> = listed(output).iter().map(ToString::to_string).collect();
        assert_eq!(listed, ["127.0.0.1:7280", "[::1]:7280", "0.0.0.0:8080"]);
        assert_eq!(super::listed(""), []);
    }

    #[test]
    fn each_name_line_is_a_socket_with_what_it_is_connected_to() {
        let output = "p4242\nf7\nn127.0.0.1:7280\nf8\nn[::1]:7280\nf9\n\
            n127.0.0.1:7280->127.0.0.1:50000\nf10\nn[::1]:50001->[2001:db8::1]:443\n\
            f11\nn*:8080\nf12\nn*:*\n";
        let shown: Vec<_> = sockets(output)
            .iter()
            .map(|held| (held.local.to_string(), held.remote.map(|to| to.to_string())))
            .collect();
        let expected = [
            ("127.0.0.1:7280", None),
            ("[::1]:7280", None),
            ("127.0.0.1:7280", Some("127.0.0.1:50000")),
            ("[::1]:50001", Some("[2001:db8::1]:443")),
            ("0.0.0.0:8080", None),
            ("0.0.0.0:0", None),
        ]
        .map(|(local, remote)| (local.to_owned(), remote.map(str::to_owned)));
        assert_eq!(shown, expected);
        assert_eq!(sockets(""), []);
        for wrong in ["7280", "127.0.0.1:x", "127.0.0.1:1->there"] {
            assert_eq!(socket(wrong), None, "{wrong}");
        }
    }
}
