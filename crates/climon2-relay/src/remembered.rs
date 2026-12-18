//! The addresses a home's relay last listened on (CM3): read before a start
//! picks its addresses, written once a start has bound them all. One relay runs
//! per home, under its lock, so only one ever writes it. A start that finds the
//! file but cannot read it does not know what it holds, so it never replaces
//! it (#1279), as the monitor never replaces a saved file it could not read
//! (#1259).
use climon2_core::{
    layout::HomeLayout,
    relay::{remembered_listen, remembered_text},
};
use climon2_platform::{patience::Patience, private};
use std::{
    fs,
    io::{self, Read, Write},
    net::SocketAddr,
    path::Path,
};

/// Room for many listen values, so a stray large file is never read whole.
const MOST: u64 = 64 * 1024;

/// The remembered addresses, if the file is there and holds some: a missing
/// file, or one that was read but is damaged, has none. One that is there
/// and cannot be read, after up to a second on Windows (#1259), is an error.
pub(crate) fn read(home: &HomeLayout) -> io::Result<Option<Vec<SocketAddr>>> {
    let path = home.relay_listen();
    match Patience::default().attempt(&path, || contents(&path)) {
        Ok(bytes) => Ok(remembered_listen(&bytes)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

/// What the plain file at `path` holds, up to [`MOST`] of it.
fn contents(path: &Path) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    let file = private::open_plain_file(path)?;
    file.take(MOST).read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// Remembers `addresses`, all or nothing: written to a new owner-only
/// file, then renamed over the old one, which waits for a program that
/// holds it as a read does.
pub(crate) fn write(home: &HomeLayout, addresses: &[SocketAddr]) -> io::Result<()> {
    let path = home.relay_listen();
    let temporary = path.with_extension("listen.new");
    remove_stale(&temporary)?;
    let mut file = private::create_private_file(&temporary)?;
    file.write_all(remembered_text(addresses).as_bytes())?;
    file.sync_all()?;
    drop(file);
    Patience::default().attempt(&path, || fs::rename(&temporary, &path))
}

/// Removes a file an interrupted write left at `temporary`, if any.
fn remove_stale(temporary: &Path) -> io::Result<()> {
    match fs::remove_file(temporary) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::start::Startup;
    use climon2_core::relay::{self, RelayArgs};
    #[cfg(unix)]
    use std::os::unix::fs::PermissionsExt;
    use std::{
        net::{Ipv4Addr, Ipv6Addr, TcpListener, TcpStream},
        path::PathBuf,
    };

    /// How the platform's key storage suites make a key file unreadable,
    /// on each platform (#789).
    mod unreadable {
        include!("../../climon2-platform/tests/support/unreadable.rs");
    }

    const ANY_PORT: SocketAddr = SocketAddr::new(std::net::IpAddr::V4(Ipv4Addr::LOCALHOST), 0);

    /// The home's remembered-address file.
    fn file(home: &tempfile::TempDir) -> PathBuf {
        home.path().join("links/relay.listen")
    }

    /// A port nothing listens on, free when asked.
    fn free() -> SocketAddr {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        listener.local_addr().unwrap()
    }

    fn started(home: &Path, listen: &[SocketAddr]) -> io::Result<Startup> {
        let listen = listen.to_vec();
        Startup::in_home(RelayArgs { listen }, home, &[])
    }

    /// The one address `startup` listens on.
    fn only(startup: &Startup) -> SocketAddr {
        let [address] = startup.addresses()[..] else {
            panic!("one address: {:?}", startup.addresses());
        };
        address
    }

    /// CM3: with no flag, a relay listens where the last one in its home
    /// did; a flag overrides that and becomes the address remembered.
    #[test]
    fn the_last_address_listened_on_is_the_default_and_the_flag_overrides_it() {
        let home = tempfile::tempdir().unwrap();
        let first = free();
        drop(started(home.path(), &[first]).unwrap());
        let again = started(home.path(), &[]).unwrap();
        assert_eq!(only(&again), first);
        drop(again);
        let second = free();
        drop(started(home.path(), &[second]).unwrap());
        assert_eq!(only(&started(home.path(), &[]).unwrap()), second);
    }

    /// CM3: an address is remembered only once a relay listened on it, so
    /// a port in use never becomes the default.
    #[test]
    fn an_address_that_could_not_be_listened_on_is_not_remembered() {
        let home = tempfile::tempdir().unwrap();
        let first = free();
        drop(started(home.path(), &[first]).unwrap());
        let taken = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let busy = taken.local_addr().unwrap();
        assert!(started(home.path(), &[busy]).is_err());
        drop(taken);
        assert_eq!(only(&started(home.path(), &[]).unwrap()), first);
    }

    /// CM3: with port 0 asked for, the port the system picked is what is
    /// remembered, so the next relay listens on that same port and the hub
    /// monitors paired with it still reach it.
    #[test]
    fn port_zero_is_remembered_as_the_port_bound() {
        let home = tempfile::tempdir().unwrap();
        let first = started(home.path(), &[ANY_PORT]).unwrap();
        let bound = only(&first);
        drop(first);
        assert_eq!(
            fs::read_to_string(file(&home)).unwrap(),
            format!("{bound}\n")
        );
        assert_eq!(only(&started(home.path(), &[]).unwrap()), bound);
    }

    /// CM3: a damaged remembered address is no address: the relay falls
    /// back to the default rather than refusing to start over it.
    #[test]
    fn a_damaged_remembered_address_falls_back_to_the_default() {
        let home = tempfile::tempdir().unwrap();
        drop(started(home.path(), &[ANY_PORT]).unwrap());
        fs::write(file(&home), "localhost:1\n").unwrap();
        // The default port may be taken on this machine: either outcome
        // shows the relay tried the default.
        match started(home.path(), &[]) {
            Ok(startup) => assert_eq!(only(&startup), relay::DEFAULT_LISTEN),
            Err(error) => assert!(
                error
                    .to_string()
                    .starts_with(&format!("cannot listen on {}: ", relay::DEFAULT_LISTEN)),
                "{error}"
            ),
        }
    }

    #[cfg(unix)]
    #[test]
    fn the_remembered_address_is_an_owner_only_file() {
        let home = tempfile::tempdir().unwrap();
        drop(started(home.path(), &[ANY_PORT]).unwrap());
        let mode = fs::metadata(file(&home)).unwrap().permissions().mode();
        assert_eq!(mode & 0o7777, 0o600);
    }

    /// Whether this host has an IPv6 loopback to listen on.
    fn ipv6() -> bool {
        let has = TcpListener::bind((Ipv6Addr::LOCALHOST, 0)).is_ok();
        if !has {
            eprintln!("skipped the IPv6 part: this host has no IPv6 loopback");
        }
        has
    }

    /// CM3: a relay told several addresses listens on each, an IPv4 and an
    /// IPv6 loopback together, takes a connection on every one, and
    /// remembers them all, in order, with the ports it got.
    #[test]
    fn a_relay_listens_on_every_address_given_and_remembers_them_all() {
        let home = tempfile::tempdir().unwrap();
        let mut asked = vec![SocketAddr::from((Ipv4Addr::LOCALHOST, 0))];
        if ipv6() {
            asked.push(SocketAddr::from((Ipv6Addr::LOCALHOST, 0)));
        }
        let startup = started(home.path(), &asked).unwrap();
        let bound = startup.addresses().to_vec();
        assert_eq!(bound.len(), asked.len());
        for (bound, asked) in bound.iter().zip(&asked) {
            assert_eq!(bound.ip(), asked.ip());
            assert_ne!(bound.port(), 0);
            TcpStream::connect(bound).expect("every listener is bound");
        }
        let note = format!(
            "pid {}, listening on {}",
            std::process::id(),
            bound
                .iter()
                .map(SocketAddr::to_string)
                .collect::<Vec<_>>()
                .join(", ")
        );
        assert_eq!(
            started(home.path(), &asked).err().unwrap().to_string(),
            format!("a relay is already running in this climon2 home ({note})")
        );
        drop(startup);
        assert_eq!(
            fs::read_to_string(file(&home)).unwrap(),
            relay::remembered_text(&bound)
        );
        assert_eq!(started(home.path(), &[]).unwrap().addresses(), bound);
    }

    /// CM3: all or nothing. One address the relay cannot listen on refuses
    /// the start, naming that address; every other is let go again, the
    /// home is free, and nothing is remembered.
    #[test]
    fn one_address_that_cannot_be_listened_on_refuses_them_all() {
        let home = tempfile::tempdir().unwrap();
        let first = free();
        drop(started(home.path(), &[first]).unwrap());
        let taken = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let busy = taken.local_addr().unwrap();
        let open = free();
        let error = started(home.path(), &[open, busy]).err().unwrap();
        assert_eq!(error.kind(), io::ErrorKind::AddrInUse);
        assert!(
            error
                .to_string()
                .starts_with(&format!("cannot listen on {busy}: ")),
            "{error}"
        );
        TcpListener::bind(open).expect("the address that was bound is let go");
        drop(taken);
        assert_eq!(only(&started(home.path(), &[]).unwrap()), first);
    }

    /// #1279: a home whose remembered address is `first`, and what refuses
    /// every read of the file until it is dropped. None as root, which
    /// reads any file.
    fn unreadable_file(
        home: &tempfile::TempDir,
        first: SocketAddr,
    ) -> Option<unreadable::Unreadable> {
        drop(started(home.path(), &[first]).unwrap());
        unreadable::make_unreadable(&file(home))
    }

    /// What the events pane of `startup`'s relay says once it serves.
    fn events(startup: Startup) -> String {
        startup.serve().links.shown().events.join("\n")
    }

    /// #1279: remembered addresses that cannot be read are never replaced.
    /// The addresses given are listened on and not remembered, which the
    /// events pane says, and the next relay that can read the file listens
    /// where the old one did.
    #[test]
    fn addresses_given_do_not_replace_remembered_ones_that_cannot_be_read() {
        let home = tempfile::tempdir().unwrap();
        let first = free();
        let Some(unreadable) = unreadable_file(&home, first) else {
            return;
        };
        let refused = fs::read(file(&home)).unwrap_err();
        let startup = started(home.path(), &[ANY_PORT]).unwrap();
        assert_ne!(only(&startup), first);
        let events = events(startup);
        drop(unreadable);
        assert_eq!(
            fs::read_to_string(file(&home)).unwrap(),
            format!("{first}\n")
        );
        let said = format!(
            "these addresses are not remembered: cannot read links/relay.listen: {refused}"
        );
        assert!(events.contains(&said), "{events}");
        let next = started(home.path(), &[]).unwrap();
        assert_eq!(only(&next), first);
        assert_eq!(self::events(next), "", "nothing to say once it is read");
    }

    /// #1279: with no address given, a relay that cannot read its
    /// remembered ones uses the default for that run, says so and leaves
    /// the file alone. The log says so even when the default cannot be
    /// listened on, as when another relay on this machine has the port.
    #[test]
    fn remembered_addresses_that_cannot_be_read_give_the_default_for_one_run() {
        let home = tempfile::tempdir().unwrap();
        let first = free();
        let Some(unreadable) = unreadable_file(&home, first) else {
            return;
        };
        let refused = fs::read(file(&home)).unwrap_err();
        let log = crate::tests::logged(|| match started(home.path(), &[]) {
            Ok(startup) => {
                assert_eq!(only(&startup), relay::DEFAULT_LISTEN);
                let said =
                    format!("using the default address: cannot read links/relay.listen: {refused}");
                let events = events(startup);
                assert!(events.contains(&said), "{events}");
            }
            Err(error) => {
                let expected = format!("cannot listen on {}: ", relay::DEFAULT_LISTEN);
                assert!(error.to_string().starts_with(&expected), "{error}");
            }
        });
        let warned = format!(
            "WARN climon2_relay::logs: relay cannot read its remembered addresses; \
             they are left as they are error={refused}"
        );
        assert!(log.contains(&warned), "{log}");
        drop(unreadable);
        assert_eq!(
            fs::read_to_string(file(&home)).unwrap(),
            format!("{first}\n")
        );
    }
}
