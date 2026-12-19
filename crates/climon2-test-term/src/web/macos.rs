//! A process's TCP listeners on macOS, as `lsof` lists them.
use std::{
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
}
