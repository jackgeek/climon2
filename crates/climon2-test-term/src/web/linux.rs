//! A process's TCP listeners on Linux, from procfs: the sockets among its
//! open files, and the listening sockets of its network namespace.
use std::{
    collections::HashSet,
    fs,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
};

/// The state of a listening socket in `/proc/net/tcp`.
const LISTEN: &str = "0A";

pub(super) fn listeners(pid: u32) -> Vec<SocketAddr> {
    let held = sockets(pid);
    ["tcp", "tcp6"]
        .into_iter()
        .flat_map(|table| {
            let path = format!("/proc/{pid}/net/{table}");
            let text = fs::read_to_string(&path).unwrap_or_else(|error| panic!("{path}: {error}"));
            listening(&text)
        })
        .filter(|(inode, _)| held.contains(inode))
        .map(|(_, address)| address)
        .collect()
}

/// The inode of each socket among the open files of `pid`.
fn sockets(pid: u32) -> HashSet<u64> {
    let folder = format!("/proc/{pid}/fd");
    fs::read_dir(&folder)
        .unwrap_or_else(|error| panic!("{folder}: {error}"))
        .filter_map(|entry| fs::read_link(entry.ok()?.path()).ok())
        .filter_map(|target| {
            let inode = target
                .to_str()?
                .strip_prefix("socket:[")?
                .strip_suffix(']')?;
            inode.parse().ok()
        })
        .collect()
}

/// Each listening socket of a `/proc/net/tcp` or `tcp6` table: its inode
/// and the address it is bound to.
fn listening(table: &str) -> Vec<(u64, SocketAddr)> {
    table
        .lines()
        .skip(1)
        .filter_map(|line| {
            let fields: Vec<_> = line.split_whitespace().collect();
            if *fields.get(3)? != LISTEN {
                return None;
            }
            let address = address(fields.get(1)?).expect("a socket's local address");
            Some((fields.get(9)?.parse().expect("a socket's inode"), address))
        })
        .collect()
}

/// The address procfs writes as `text`: the address's 32-bit words in
/// hexadecimal, each in this machine's byte order, then the port.
fn address(text: &str) -> Option<SocketAddr> {
    let (ip, port) = text.split_once(':')?;
    let port = u16::from_str_radix(port, 16).ok()?;
    let mut bytes = Vec::new();
    for word in ip.as_bytes().chunks(8) {
        if word.len() != 8 {
            return None;
        }
        let word = u32::from_str_radix(std::str::from_utf8(word).ok()?, 16).ok()?;
        bytes.extend(word.to_ne_bytes());
    }
    let ip = match bytes.len() {
        4 => IpAddr::V4(Ipv4Addr::from(<[u8; 4]>::try_from(bytes).ok()?)),
        16 => IpAddr::V6(Ipv6Addr::from(<[u8; 16]>::try_from(bytes).ok()?)),
        _ => return None,
    };
    Some(SocketAddr::new(ip, port))
}

#[cfg(all(test, target_endian = "little"))]
mod tests {
    use super::*;

    #[test]
    fn an_address_is_read_from_its_words() {
        let read = |text| address(text).map(|address| address.to_string());
        assert_eq!(read("0100007F:1C70").as_deref(), Some("127.0.0.1:7280"));
        assert_eq!(read("00000000:0050").as_deref(), Some("0.0.0.0:80"));
        assert_eq!(
            read("00000000000000000000000001000000:1C70").as_deref(),
            Some("[::1]:7280")
        );
        assert_eq!(
            read("00000000000000000000000000000000:1C70").as_deref(),
            Some("[::]:7280")
        );
        for wrong in ["", "0100007F", "0100007F:", "01007F:1C70", "0100007G:1C70"] {
            assert_eq!(address(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn only_listening_sockets_are_listed() {
        let table = "  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode\n   \
            0: 0100007F:1C70 00000000:0000 0A 00000000:00000000 00:00000000 00000000  1000        0 5551 1 0000000000000000 100 0 0 10 0\n   \
            1: 0100007F:9C40 0100007F:1C70 01 00000000:00000000 00:00000000 00000000  1000        0 5552 1 0000000000000000 20 4 30 10 -1\n";
        assert_eq!(
            listening(table),
            [(5551, "127.0.0.1:7280".parse().unwrap())]
        );
    }
}
