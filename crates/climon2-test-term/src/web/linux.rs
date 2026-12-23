//! A process's internet sockets on Linux, from procfs: the sockets among
//! its open files, and the socket tables of its network namespace.
use super::Held;
use std::{
    collections::{HashMap, HashSet},
    fs, io,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
};

/// The state of a listening socket in `/proc/net/tcp`.
const LISTEN: &str = "0A";

/// The tables of the internet sockets, which share their columns.
const INTERNET: [&str; 4] = ["tcp", "tcp6", "udp", "udp6"];

pub(super) fn listeners(pid: u32) -> Vec<SocketAddr> {
    let folder = format!("/proc/{pid}/fd");
    let held = sockets(pid).unwrap_or_else(|error| panic!("{folder}: {error}"));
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

/// Every internet socket that `pid` holds. `None` when it holds a socket
/// that no table lists, as one is that was made a moment ago and is not
/// yet bound or connected: the caller asks again.
///
/// # Errors
///
/// When procfs does not show the process, as it shows none that has ended.
pub(super) fn held(pid: u32) -> io::Result<Option<Vec<Held>>> {
    let before = sockets(pid)?;
    let mut listed = HashMap::new();
    for table in INTERNET {
        let text = fs::read_to_string(format!("/proc/{pid}/net/{table}"))?;
        listed.extend(rows(&text).map(|(inode, held)| (inode, Some(held))));
    }
    let local = fs::read_to_string(format!("/proc/{pid}/net/unix"))?;
    listed.extend(unix(&local).map(|inode| (inode, None)));
    Ok(settled(&before, &sockets(pid)?, &listed))
}

/// The internet sockets among those a process held `before` the tables
/// were read and `after`, where `listed` has each table's sockets by inode,
/// a Unix socket with nothing. A socket held both times was there while
/// the tables were read: `None` when no table lists it. One held only once
/// came or went meanwhile, and counts only when a table lists it.
fn settled(
    before: &HashSet<u64>,
    after: &HashSet<u64>,
    listed: &HashMap<u64, Option<Held>>,
) -> Option<Vec<Held>> {
    let mut held = Vec::new();
    for inode in before.union(after) {
        match listed.get(inode) {
            Some(socket) => held.extend(socket),
            None if before.contains(inode) && after.contains(inode) => return None,
            None => {}
        }
    }
    held.sort_by_key(|held: &Held| (held.local, held.remote));
    Some(held)
}

/// The inode of each socket among the open files of `pid`.
fn sockets(pid: u32) -> io::Result<HashSet<u64>> {
    let mut sockets = HashSet::new();
    for entry in fs::read_dir(format!("/proc/{pid}/fd"))? {
        // A file that was closed meanwhile is no socket.
        let Ok(target) = fs::read_link(entry?.path()) else {
            continue;
        };
        let inode = target
            .to_str()
            .and_then(|target| target.strip_prefix("socket:[")?.strip_suffix(']'));
        sockets.extend(inode.and_then(|inode| inode.parse::<u64>().ok()));
    }
    Ok(sockets)
}

/// Each socket of a `/proc/net/tcp`, `tcp6`, `udp` or `udp6` table: its
/// inode, and the addresses it is bound and connected to.
fn rows(table: &str) -> impl Iterator<Item = (u64, Held)> + '_ {
    table.lines().skip(1).filter_map(|line| {
        let fields: Vec<_> = line.split_whitespace().collect();
        let local = address(fields.get(1)?).expect("a socket's local address");
        let remote = address(fields.get(2)?).expect("a socket's remote address");
        // A socket that is not connected has the address of all zeros.
        let remote = Some(remote).filter(|remote| !remote.ip().is_unspecified());
        let inode = fields.get(9)?.parse().expect("a socket's inode");
        Some((inode, Held { local, remote }))
    })
}

/// The inode of each socket of a `/proc/net/unix` table.
fn unix(table: &str) -> impl Iterator<Item = u64> + '_ {
    table.lines().skip(1).filter_map(|line| {
        let inode = line.split_whitespace().nth(6)?;
        Some(inode.parse().expect("a socket's inode"))
    })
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

    const TCP: &str = "  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode\n   \
            0: 0100007F:1C70 00000000:0000 0A 00000000:00000000 00:00000000 00000000  1000        0 5551 1 0000000000000000 100 0 0 10 0\n   \
            1: 0100007F:9C40 010200C0:01BB 01 00000000:00000000 00:00000000 00000000  1000        0 5552 1 0000000000000000 20 4 30 10 -1\n";

    fn socket(local: &str, remote: Option<&str>) -> Held {
        Held {
            local: local.parse().unwrap(),
            remote: remote.map(|remote| remote.parse().unwrap()),
        }
    }

    #[test]
    fn each_row_is_a_socket_with_what_it_is_bound_and_connected_to() {
        let listed: Vec<_> = rows(TCP).collect();
        let expected = [
            (5551, socket("127.0.0.1:7280", None)),
            (5552, socket("127.0.0.1:40000", Some("192.0.2.1:443"))),
        ];
        assert_eq!(listed, expected);
        let udp6 = "  sl  local_address                         remote_address                        st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode ref pointer drops\n \
            2194: 00000000000000000000000000000000:14E9 00000000000000000000000000000000:0000 07 00000000:00000000 00:00000000 00000000   975        0 7001 2 0000000000000000 0\n";
        assert_eq!(
            rows(udp6).collect::<Vec<_>>(),
            [(7001, socket("[::]:5353", None))]
        );
        assert_eq!(rows("").count(), 0);
    }

    #[test]
    fn each_unix_socket_is_listed_by_its_inode() {
        let table = "Num       RefCount Protocol Flags    Type St Inode Path\n\
            0000000000000000: 00000002 00000000 00010000 0001 01 9001 /run/user/1000/climon2/web.sock\n\
            0000000000000000: 00000003 00000000 00000000 0001 03 9002\n";
        assert_eq!(unix(table).collect::<Vec<_>>(), [9001, 9002]);
    }

    /// A socket no table lists leaves the answer open only when it was
    /// held before and after the tables were read.
    #[test]
    fn a_socket_held_throughout_must_be_in_a_table() {
        let inside = socket("127.0.0.1:7280", None);
        let outside = socket("127.0.0.1:40000", Some("192.0.2.1:443"));
        let listed = HashMap::from([(1, Some(inside)), (2, Some(outside)), (3, None)]);
        let set = |inodes: &[u64]| inodes.iter().copied().collect::<HashSet<_>>();
        let all = set(&[1, 2, 3]);
        assert_eq!(settled(&all, &all, &listed), Some(vec![inside, outside]));
        // One that came or went while the tables were read counts.
        assert_eq!(
            settled(&set(&[1]), &set(&[1, 2]), &listed),
            Some(vec![inside, outside])
        );
        assert_eq!(
            settled(&set(&[2, 3]), &set(&[3]), &listed),
            Some(vec![outside])
        );
        assert_eq!(settled(&set(&[3]), &set(&[3]), &listed), Some(vec![]));
        // One that no table lists.
        assert_eq!(settled(&set(&[1, 9]), &set(&[1, 9]), &listed), None);
        assert_eq!(
            settled(&set(&[1, 9]), &set(&[1]), &listed),
            Some(vec![inside])
        );
        assert_eq!(
            settled(&set(&[1]), &set(&[1, 9]), &listed),
            Some(vec![inside])
        );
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
