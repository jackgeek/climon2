//! Everything that can refuse the relay, checked in order before the
//! terminal changes: a terminal to own, a session that is not nested, the
//! one configuration snapshot, the home's lock, the pairing store and the
//! listener. A relay that started
//! holds the lock and the bound listener until it ends, or hands both to
//! the relay it restarts into for an upgrade (#509), which takes them in
//! place of locking and binding its own.
use crate::{
    admit::Admitting,
    discover::Discovery,
    links::{Links, Remembered, Sessions},
    remembered,
    streams::Embedding,
};
use climon2_core::{
    SessionId,
    config::{ConfigSource, RelayConfig, RelayLimits},
    keys::ClientSettings,
    layout::{ExecutableHome, HomeLayout, VersionBinary},
    pairing::{self, Keypair, PrivateKey, PublicKey as StoredKey, RelayPairings},
    relay::RelayArgs,
    session::enclosing_depth,
};
use climon2_embed::load::{self, Load, Refusal};
use climon2_link::{Hello, StaticKey, display_name};
use climon2_platform::{
    home,
    home_lock::{self, Held, Taken},
    host_name,
    key_storage::KeyStore,
    library::Failure,
    link_socket::{self, LinkListener},
    private, randomness, runtime, terminal,
};
use std::{ffi::OsString, io, net::SocketAddr, path::Path, sync::Arc};

/// The lock's file in a home's links folder.
const LOCK: &str = "relay.lock";

/// A validated start: nothing has touched the terminal yet.
pub(crate) struct Startup {
    /// Bound once, for the relay's whole life.
    listener: LinkListener,
    address: SocketAddr,
    /// One relay per climon2 home.
    lock: Held,
    /// The relay's one identity key (P16, ST5).
    identity: StaticKey,
    /// The hub monitors it remembers.
    remembered: Remembered,
    /// The home whose sessions it serves.
    home: HomeLayout,
    /// The session it runs in, never served (U3).
    own: Option<SessionId>,
    /// What each session stream's client is made from (#503).
    embedding: Embedding,
    /// What it was started with, which its upgrade restart starts it with
    /// again.
    arguments: RelayArgs,
    /// `relay.limits`, read once at the start.
    limits: RelayLimits,
}

/// A relay that has started: it accepts connections, and holds its home's
/// lock, until this is dropped.
pub(crate) struct Serving {
    pub(crate) links: Links,
    pub(crate) address: SocketAddr,
    /// The installation it runs from, if it runs from one.
    pub(crate) executables: Option<ExecutableHome>,
    /// What the upgrade restart starts the new relay with; Windows restarts
    /// in #551.
    #[cfg_attr(not(unix), allow(dead_code))]
    pub(crate) arguments: RelayArgs,
    lock: Held,
}

impl Serving {
    /// Closes every link for an upgrade, as [`Links::restart`] does, and
    /// gives the listener and the lock up for the relay that takes this
    /// one's place.
    pub(crate) fn restart(self) -> io::Result<(LinkListener, Held)> {
        let listener = self.links.restart()?;
        Ok((listener, self.lock))
    }
}

impl Startup {
    /// `home` is the canonical climon2 home.
    pub(crate) fn read(arguments: RelayArgs, home: &Path) -> io::Result<Self> {
        terminal::require_ttys().map_err(|_| io::Error::other("c2 relay needs a terminal"))?;
        let environment: Vec<_> = std::env::vars_os().collect();
        Self::in_home(arguments, home, &environment)
    }

    /// The start once a terminal is known to be there, in `environment`.
    pub(crate) fn in_home(
        arguments: RelayArgs,
        home: &Path,
        environment: &[(OsString, OsString)],
    ) -> io::Result<Self> {
        let own = enclosing(environment)?;
        let home = HomeLayout::at(home).map_err(io::Error::other)?;
        let config = configuration(&home)?;
        let address = arguments.listen(remembered::read(&home));
        let start = Start {
            arguments,
            own,
            restarted: false,
            limits: config.limits,
        };
        start.claimed(home, address, crate::native::handed(environment))
    }
}

/// What a start is told: its arguments, the session it runs in, whether a
/// relay restarting for an upgrade started it, and `relay.limits`.
struct Start {
    arguments: RelayArgs,
    own: Option<SessionId>,
    restarted: bool,
    limits: RelayLimits,
}

impl Start {
    /// The start once it has claimed the home and a listener: the lock and
    /// a listener on `address`, or the ones `handed` hands over from the
    /// relay this one replaces.
    fn claimed(
        self,
        home: HomeLayout,
        address: SocketAddr,
        handed: Option<&OsString>,
    ) -> io::Result<Startup> {
        match handed {
            None => {
                let lock = lock(&home)?;
                let startup = self.locked(lock, home.clone(), || listen(address))?;
                // Only now, bound, is the address worth remembering, as
                // bound: with port 0 asked for, the port the system picked,
                // which the hub monitors paired with this relay dial. The
                // relay is up either way: an address it could not remember
                // only means the next start uses the old one.
                let _ = remembered::write(&home, startup.address());
                Ok(startup)
            }
            Some(value) => self.taken_over(value, home),
        }
    }

    /// The start that takes over what `value` hands over.
    fn taken_over(self, value: &OsString, home: HomeLayout) -> io::Result<Startup> {
        let (listener, lock) = take_over(value, &home)?;
        let restarted = Self {
            restarted: true,
            ..self
        };
        restarted.locked(lock, home, || bound(listener))
    }

    /// The start once the home is this relay's: it reads the pairing store
    /// and gets its listener from `listen`.
    fn locked(
        self,
        lock: Held,
        home: HomeLayout,
        listen: impl FnOnce() -> io::Result<(LinkListener, SocketAddr)>,
    ) -> io::Result<Startup> {
        let (identity, remembered) = keys(&home, self.restarted)?;
        let embedding = embedding(&home, &self.limits)?;
        let (listener, address) = listen()?;
        Startup {
            listener,
            address,
            lock,
            identity,
            remembered,
            home,
            own: self.own,
            embedding,
            limits: self.limits,
            arguments: self.arguments,
        }
        .noted()
    }
}

impl Startup {
    /// Notes on the lock, once the listener is bound, what a second start
    /// names.
    fn noted(mut self) -> io::Result<Self> {
        self.lock.note(&running(std::process::id(), self.address))?;
        Ok(self)
    }

    /// Starts accepting connections, as the relay serves until it ends.
    pub(crate) fn serve(self) -> Serving {
        let name = display_name(&host_name::get().unwrap_or_default());
        let executables = self.embedding.executables.clone();
        let home = self.home;
        let discovery = self.limits.discovery();
        let sessions = Sessions {
            own: self.own,
            discover: Box::new(move || Discovery::start(home.clone(), &discovery)),
        };
        Serving {
            links: Links::start(
                self.listener,
                self.identity,
                &name,
                self.remembered,
                sessions,
                self.embedding,
            ),
            address: self.address,
            executables,
            arguments: self.arguments,
            lock: self.lock,
        }
    }

    /// The address the listener is bound to: with port 0 asked for, the port
    /// the system picked.
    pub(crate) fn address(&self) -> SocketAddr {
        self.address
    }

    /// The effective `relay.limits`.
    pub(crate) fn limits(&self) -> &RelayLimits {
        &self.limits
    }
}

/// The session the relay runs in, from its `environment` (U3): none
/// outside a session. A relay refuses to start in a nested session, so a
/// hub monitor can never reach the relay's own screen through a parent
/// session's.
fn enclosing(environment: &[(OsString, OsString)]) -> io::Result<Option<SessionId>> {
    match enclosing_depth(environment) {
        None => Ok(None),
        Some(1) => Ok(own_session(environment)),
        Some(depth) => Err(io::Error::other(format!(
            "c2 relay cannot start in a nested session (this one is at depth {depth})"
        ))),
    }
}

/// The ID the environment names as its session's, if it is one.
fn own_session(environment: &[(OsString, OsString)]) -> Option<SessionId> {
    let (_, id) = environment
        .iter()
        .rev()
        .find(|(name, _)| name == "CLIMON2_SESSION_ID")?;
    id.to_str()?.parse().ok()
}

/// The one configuration snapshot: the `relay` section. Nothing reads the
/// file again.
fn configuration(home: &HomeLayout) -> io::Result<RelayConfig> {
    let config = ConfigSource::read(home)
        .and_then(|source| source.relay())
        .map_err(io::Error::other)?;
    receivable(&config.limits).map(|()| config)
}

/// Refuses `limits` whose `payload.wire_frame_bytes`, the longest record
/// the relay's Hello says it accepts, is below the least link revision 1
/// allows a Hello to state.
fn receivable(limits: &RelayLimits) -> io::Result<()> {
    let largest = limits.library().wire_frame_bytes;
    match Hello::new(env!("CARGO_PKG_VERSION"), "", largest) {
        Some(_) => Ok(()),
        None => Err(io::Error::other(format!(
            "config.jsonc is invalid: relay.limits.payload.wire_frame_bytes ({largest}) \
             must be at least 4096, the least record ceiling a link allows"
        ))),
    }
}

/// The home's relay lock, in its owner-only links folder. A home whose relay
/// is running refuses, naming that relay.
fn lock(home: &HomeLayout) -> io::Result<Held> {
    let links = home.links();
    private::private_directory(&links)?;
    home_lock::take(&links.join(LOCK)).and_then(held)
}

/// What each session stream's client is made from: the releases
/// installed beside the relay, the home's runtime directory, prepared now,
/// the default client keys and `limits`.
fn embedding(home: &HomeLayout, limits: &RelayLimits) -> io::Result<Embedding> {
    let runtime = runtime::RuntimeDirectory::prepare(home.root())?;
    let executables = home::executable_layout(VersionBinary::Relay)?
        .ok()
        .map(|layout| layout.home());
    let keys = ClientSettings::default();
    let library = limits.library();
    Ok(Embedding {
        load: executables.clone().map_or_else(uninstalled, load::loader),
        executables,
        home: home.clone(),
        runtime: runtime.path().to_owned(),
        escape: keys.escape_prefix().expect("the default escape prefix"),
        take_control: keys.take_control_key(),
        limits: library,
        admitting: Arc::new(Admitting::new(limits.admission(), library.wire_frame_bytes)),
        unsent_bytes: limits.queue_bytes_total(),
        filter: std::env::var("CLIMON2_LOG").unwrap_or_else(|_| "info".to_owned()),
    })
}

/// A relay that runs from no version folder loads no library.
fn uninstalled() -> Load {
    Box::new(|_| {
        let why = "the relay does not run from an installed version folder";
        Err(Refusal::Library(Failure::MissingLibrary, why.to_owned()))
    })
}

/// The relay's identity, made on its first start (ST5), and the hub
/// monitors it remembers. A relay its user starts always accepts links, so
/// a recorded hold is lifted (U9, RT14); only the upgrade restart, which
/// `restarted` says this start is, keeps one (#509). A damaged store
/// refuses the start.
fn keys(home: &HomeLayout, restarted: bool) -> io::Result<(StaticKey, Remembered)> {
    let files = KeyStore::open(&home.links())?;
    let identity = pairing::relay_identity_at_start(&files, new_identity)?;
    let remembered = pairing::load_hub_monitors(&files)?;
    let remembered = lifted(&files, remembered, restarted)?;
    let identity = StaticKey::from_private(*identity.private_key.expose());
    Ok((identity, Remembered::new(files, remembered)))
}

/// `remembered`, with any hold it records lifted and written to `files`,
/// unless the relay `restarted` for an upgrade.
fn lifted(
    files: &KeyStore,
    mut remembered: RelayPairings,
    restarted: bool,
) -> io::Result<RelayPairings> {
    if remembered.hold && !restarted {
        remembered.hold = false;
        pairing::save_hub_monitors(files, &remembered)?;
    }
    Ok(remembered)
}

/// A new identity keypair, from the operating system's generator.
fn new_identity() -> io::Result<Keypair> {
    let mut private = <[u8; 32]>::default();
    randomness::fill(&mut private)?;
    let public = StaticKey::from_private(private).public();
    Ok(Keypair {
        public_key: StoredKey::new(*public.as_bytes()),
        private_key: PrivateKey::new(private),
    })
}

fn held(taken: Taken) -> io::Result<Held> {
    match taken {
        Taken::Held(held) => Ok(held),
        Taken::Busy(holder) => Err(io::Error::other(already_running(&holder))),
    }
}

/// What the running relay notes on its lock, for a second start to name it.
fn running(pid: u32, address: SocketAddr) -> String {
    format!("pid {pid}, listening on {address}")
}

/// The refusal of a second start; `holder` is the running relay's note,
/// empty when it has not written one yet.
fn already_running(holder: &str) -> String {
    let relay = "a relay is already running in this climon2 home";
    if holder.is_empty() {
        return relay.to_owned();
    }
    format!("{relay} ({holder})")
}

/// The listener and the lock that `value` hands over to this relay from
/// the one it replaces. One that is not both is a start failure.
fn take_over(value: &OsString, home: &HomeLayout) -> io::Result<(LinkListener, Held)> {
    crate::native::take_over(value, &home.links().join(LOCK)).map_err(|error| {
        io::Error::new(
            error.kind(),
            format!("cannot take over from the relay that restarted for an upgrade: {error}"),
        )
    })
}

/// A listener handed over, bound already, and the address it is bound to.
fn bound(listener: LinkListener) -> io::Result<(LinkListener, SocketAddr)> {
    let address = listener.local_address()?;
    Ok((listener, address))
}

/// Binds the listener, once. A bind failure is a start failure that names
/// the address asked for.
fn listen(address: SocketAddr) -> io::Result<(LinkListener, SocketAddr)> {
    let refused = |error: io::Error| {
        io::Error::new(error.kind(), format!("cannot listen on {address}: {error}"))
    };
    let listener = link_socket::listen(address).map_err(refused)?;
    let bound = listener.local_address().map_err(refused)?;
    Ok((listener, bound))
}

#[cfg(test)]
mod tests {
    use super::*;
    use climon2_core::relay;
    #[cfg(unix)]
    use std::os::unix::fs::PermissionsExt;
    use std::{
        fs,
        net::{Ipv4Addr, TcpListener, TcpStream},
    };

    /// How the platform's key storage suites make a key file unreadable,
    /// on each platform (#789).
    mod unreadable {
        include!("../../climon2-platform/tests/support/unreadable.rs");
    }

    fn home() -> tempfile::TempDir {
        tempfile::tempdir().unwrap()
    }

    fn any_port() -> RelayArgs {
        RelayArgs {
            listen: Some(SocketAddr::from((Ipv4Addr::LOCALHOST, 0))),
        }
    }

    fn refusal(start: io::Result<Startup>) -> String {
        start.err().expect("the start is refused").to_string()
    }

    #[test]
    fn a_start_binds_the_listener_and_reports_the_port_it_got() {
        let home = home();
        let startup = Startup::in_home(any_port(), home.path(), &[]).unwrap();
        let address = startup.address();
        assert_eq!(address.ip(), Ipv4Addr::LOCALHOST);
        assert_ne!(address.port(), 0);
        TcpStream::connect(address).expect("the listener is bound");
        drop(startup);
        assert!(TcpStream::connect(address).is_err());
    }

    #[test]
    fn a_second_start_in_the_home_names_the_running_relay() {
        let home = home();
        let first = Startup::in_home(any_port(), home.path(), &[]).unwrap();
        assert_eq!(
            refusal(Startup::in_home(any_port(), home.path(), &[])),
            format!(
                "a relay is already running in this climon2 home (pid {}, listening on {})",
                std::process::id(),
                first.address()
            )
        );
        let elsewhere = self::home();
        Startup::in_home(any_port(), elsewhere.path(), &[])
            .expect("another home runs its own relay");
        drop(first);
        Startup::in_home(any_port(), home.path(), &[]).expect("the home is free again");
    }

    /// Windows' private descriptor is the platform seam's to check
    /// (`key_storage_windows`, `home_lock_windows`).
    #[cfg(unix)]
    #[test]
    fn the_lock_is_an_owner_only_file_in_an_owner_only_links_folder() {
        let home = home();
        let _startup = Startup::in_home(any_port(), home.path(), &[]).unwrap();
        let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o7777;
        assert_eq!(mode(&home.path().join("links")), 0o700);
        assert_eq!(mode(&home.path().join("links/relay.lock")), 0o600);
    }

    #[test]
    fn a_port_in_use_refuses_the_start_and_frees_the_home() {
        let home = home();
        let taken = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let address = taken.local_addr().unwrap();
        let listen = Some(address);
        let error = Startup::in_home(RelayArgs { listen }, home.path(), &[])
            .err()
            .unwrap();
        assert_eq!(error.kind(), io::ErrorKind::AddrInUse);
        let text = error.to_string();
        assert!(
            text.starts_with(&format!("cannot listen on {address}: ")),
            "{text}"
        );
        Startup::in_home(any_port(), home.path(), &[]).expect("the failed start left no lock");
    }

    /// A port nothing listens on, free when asked.
    fn free() -> SocketAddr {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        listener.local_addr().unwrap()
    }

    fn started(home: &Path, listen: Option<SocketAddr>) -> io::Result<Startup> {
        Startup::in_home(RelayArgs { listen }, home, &[])
    }

    /// CM3: with no flag, a relay listens where the last one in its home
    /// did; a flag overrides that and becomes the address remembered.
    #[test]
    fn the_last_address_listened_on_is_the_default_and_the_flag_overrides_it() {
        let home = home();
        let first = free();
        drop(started(home.path(), Some(first)).unwrap());
        let again = started(home.path(), None).unwrap();
        assert_eq!(again.address(), first);
        drop(again);
        let second = free();
        drop(started(home.path(), Some(second)).unwrap());
        assert_eq!(started(home.path(), None).unwrap().address(), second);
    }

    /// CM3: an address is remembered only once a relay listened on it, so
    /// a port in use never becomes the default.
    #[test]
    fn an_address_that_could_not_be_listened_on_is_not_remembered() {
        let home = home();
        let first = free();
        drop(started(home.path(), Some(first)).unwrap());
        let taken = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let busy = taken.local_addr().unwrap();
        assert!(started(home.path(), Some(busy)).is_err());
        drop(taken);
        assert_eq!(started(home.path(), None).unwrap().address(), first);
    }

    /// CM3: with port 0 asked for, the port the system picked is what is
    /// remembered, so the next relay listens on that same port and the hub
    /// monitors paired with it still reach it.
    #[test]
    fn port_zero_is_remembered_as_the_port_bound() {
        let home = home();
        let first = Startup::in_home(any_port(), home.path(), &[]).unwrap();
        let bound = first.address();
        drop(first);
        assert_eq!(
            fs::read_to_string(home.path().join("links/relay.listen")).unwrap(),
            format!("{bound}\n")
        );
        assert_eq!(started(home.path(), None).unwrap().address(), bound);
    }

    /// CM3: a damaged remembered address is no address: the relay falls
    /// back to the default rather than refusing to start over it.
    #[test]
    fn a_damaged_remembered_address_falls_back_to_the_default() {
        let home = home();
        drop(Startup::in_home(any_port(), home.path(), &[]).unwrap());
        fs::write(home.path().join("links/relay.listen"), "localhost:1\n").unwrap();
        // The default port may be taken on this machine: either outcome
        // shows the relay tried the default.
        match started(home.path(), None) {
            Ok(startup) => assert_eq!(startup.address(), relay::DEFAULT_LISTEN),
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
        let home = home();
        drop(Startup::in_home(any_port(), home.path(), &[]).unwrap());
        let mode = fs::metadata(home.path().join("links/relay.listen"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o7777, 0o600);
    }

    #[test]
    fn bad_configuration_refuses_the_start_before_anything_is_locked_or_bound() {
        let home = home();
        fs::write(home.path().join("config.jsonc"), r#"{"relay": []}"#).unwrap();
        let text = refusal(Startup::in_home(any_port(), home.path(), &[]));
        assert!(text.starts_with("config.jsonc is invalid: "), "{text}");
        assert!(!home.path().join("links").exists());
    }

    #[test]
    fn a_relay_that_has_noted_nothing_yet_is_still_named_as_running() {
        assert_eq!(
            already_running(""),
            "a relay is already running in this climon2 home"
        );
        assert_eq!(
            already_running("pid 7, listening on [::1]:9"),
            "a relay is already running in this climon2 home (pid 7, listening on [::1]:9)"
        );
        assert_eq!(
            running(7, SocketAddr::from((Ipv4Addr::LOCALHOST, 7222))),
            "pid 7, listening on 127.0.0.1:7222"
        );
    }

    fn identity(home: &Path) -> Keypair {
        let files = KeyStore::open(&home.join("links")).unwrap();
        pairing::relay_identity_at_start(&files, || panic!("an identity exists")).unwrap()
    }

    /// ST5, P16: the first start makes the relay's one identity, and every
    /// later start keeps it.
    #[test]
    fn the_first_start_makes_the_identity_and_later_starts_keep_it() {
        let home = home();
        drop(Startup::in_home(any_port(), home.path(), &[]).unwrap());
        let first = identity(home.path());
        let public = StaticKey::from_private(*first.private_key.expose()).public();
        assert_eq!(
            public.as_bytes(),
            first.public_key.as_bytes(),
            "a whole keypair"
        );
        let startup = Startup::in_home(any_port(), home.path(), &[]).unwrap();
        assert_eq!(
            startup.identity.public().as_bytes(),
            first.public_key.as_bytes()
        );
        drop(startup);
        assert_eq!(identity(home.path()).public_key, first.public_key);
        let elsewhere = self::home();
        drop(Startup::in_home(any_port(), elsewhere.path(), &[]).unwrap());
        assert_ne!(identity(elsewhere.path()).public_key, first.public_key);
    }

    /// ST5, STO-02: a damaged store refuses the start and is never
    /// replaced, and the refused start leaves the home free.
    #[test]
    fn a_damaged_store_refuses_the_start() {
        for file in ["relay-identity.json", "hub-monitors.json"] {
            let home = home();
            drop(Startup::in_home(any_port(), home.path(), &[]).unwrap());
            let path = home.path().join("links").join(file);
            // Created owner-only, as the store creates its files.
            let _ = fs::remove_file(&path);
            private::create_new_file(&path)
                .and_then(|mut damaged| std::io::Write::write_all(&mut damaged, b"{"))
                .unwrap();
            let text = refusal(Startup::in_home(any_port(), home.path(), &[]));
            assert!(
                text.starts_with(&format!("damaged pairing file {file}")),
                "{text}"
            );
            assert_eq!(fs::read_to_string(&path).unwrap(), "{");
            fs::remove_file(&path).unwrap();
            Startup::in_home(any_port(), home.path(), &[]).expect("the refused start left no lock");
        }
    }

    /// STO-02 (#778, item 1): an unreadable store refuses the start with
    /// the operating system's error, naming the file. It is not called
    /// damaged, no new identity replaces it, and the relay starts with the
    /// identity it had once the file reads again. The test support makes
    /// the file unreadable as each platform allows (#789).
    #[test]
    fn an_unreadable_store_refuses_the_start_and_is_not_damaged() {
        for file in ["relay-identity.json", "hub-monitors.json"] {
            let home = home();
            let remembered = RelayPairings::default();
            let store = KeyStore::open(&home.path().join("links")).unwrap();
            pairing::save_hub_monitors(&store, &remembered).unwrap();
            drop(Startup::in_home(any_port(), home.path(), &[]).unwrap());
            let first = identity(home.path());
            let path = home.path().join("links").join(file);
            let Some(unreadable) = unreadable::make_unreadable(&path) else {
                // Root reads any file, so nothing makes it unreadable.
                return;
            };
            let refused = fs::read(&path).unwrap_err();
            let text = refusal(Startup::in_home(any_port(), home.path(), &[]));
            let expected = format!("cannot read key file {}: {refused}", path.display());
            assert!(text.starts_with(&expected), "{text}");
            assert!(!text.contains("damaged"), "{text}");
            drop(unreadable);
            Startup::in_home(any_port(), home.path(), &[]).expect("the refused start left no lock");
            assert_eq!(identity(home.path()).public_key, first.public_key);
        }
    }

    /// What a restarting relay hands over, named as its environment names
    /// it to the relay that takes its place.
    #[cfg(unix)]
    fn handed_over(serving: Serving) -> Vec<(OsString, OsString)> {
        let mut command = std::process::Command::new("/bin/true");
        let (listener, lock) = serving.restart().unwrap();
        climon2_platform::handover::Handover::new(listener, lock)
            .pass(&mut command)
            .unwrap();
        command
            .get_envs()
            .map(|(name, value)| (name.to_owned(), value.unwrap().to_owned()))
            .collect()
    }

    /// REV-08 (#509): a relay started by one restarting for an upgrade
    /// takes over its listener, whatever its own arguments ask for, and its
    /// home's lock, which it notes as its own.
    #[cfg(unix)]
    #[test]
    fn rev_08_a_relay_handed_over_takes_the_listener_and_the_lock() {
        let home = home();
        let first = Startup::in_home(any_port(), home.path(), &[]).unwrap();
        let address = first.address();
        let environment = handed_over(first.serve());
        assert_eq!(environment[0].0, climon2_platform::handover::VARIABLE);
        let early = TcpStream::connect(address).unwrap();

        let next = Startup::in_home(any_port(), home.path(), &environment).unwrap();
        assert_eq!(next.address(), address);
        assert!(
            next.listener
                .accept(std::time::Duration::from_secs(5))
                .is_ok()
        );
        drop(early);
        assert_eq!(
            refusal(Startup::in_home(any_port(), home.path(), &[])),
            format!(
                "a relay is already running in this climon2 home (pid {}, listening on {address})",
                std::process::id(),
            )
        );
        drop(next);
        Startup::in_home(any_port(), home.path(), &[]).expect("the home is free again");
    }

    /// REV-08 (RT14): a hold survives the upgrade restart: the relay
    /// handed over keeps the hold its store records, and every pairing.
    #[cfg(unix)]
    #[test]
    fn rev_08_a_relay_handed_over_keeps_a_recorded_hold() {
        let home = home();
        let first = Startup::in_home(any_port(), home.path(), &[]).unwrap();
        let files = KeyStore::open(&home.path().join("links")).unwrap();
        let mut remembered = pairing::load_hub_monitors(&files).unwrap();
        remembered.hold = true;
        let hub = pairing::HubMonitor {
            public_key: StoredKey::new([5; 32]),
            name: "laptop".into(),
            paired_at: 1,
            last_linked_at: None,
        };
        remembered.hub_monitors.insert(hub.clone()).unwrap();
        pairing::save_hub_monitors(&files, &remembered).unwrap();

        let environment = handed_over(first.serve());
        drop(Startup::in_home(any_port(), home.path(), &environment).unwrap());
        let kept = pairing::load_hub_monitors(&files).unwrap();
        assert!(kept.hold);
        assert_eq!(kept.hub_monitors.records(), [hub]);
    }

    /// A hand-over that names no listener and lock refuses the start; it
    /// never falls back to locking and binding afresh.
    #[cfg(unix)]
    #[test]
    fn a_hand_over_that_is_not_one_refuses_the_start() {
        let home = home();
        let environment = environment(&[(climon2_platform::handover::VARIABLE, "3")]);
        assert_eq!(
            refusal(Startup::in_home(any_port(), home.path(), &environment)),
            "cannot take over from the relay that restarted for an upgrade: \
             CLIMON2_RELAY_HANDOVER does not name two descriptors: \"3\""
        );
        Startup::in_home(any_port(), home.path(), &[]).expect("nothing was locked");
    }

    /// AUTH-03 (U9, RT14): a relay its user starts lifts a recorded hold
    /// and keeps every pairing.
    #[test]
    fn a_started_relay_lifts_a_recorded_hold() {
        let home = home();
        drop(Startup::in_home(any_port(), home.path(), &[]).unwrap());
        let files = KeyStore::open(&home.path().join("links")).unwrap();
        let mut remembered = pairing::load_hub_monitors(&files).unwrap();
        remembered.hold = true;
        let hub = pairing::HubMonitor {
            public_key: StoredKey::new([5; 32]),
            name: "laptop".into(),
            paired_at: 1,
            last_linked_at: None,
        };
        remembered.hub_monitors.insert(hub.clone()).unwrap();
        pairing::save_hub_monitors(&files, &remembered).unwrap();
        drop(Startup::in_home(any_port(), home.path(), &[]).unwrap());
        let remembered = pairing::load_hub_monitors(&files).unwrap();
        assert!(!remembered.hold);
        assert_eq!(remembered.hub_monitors.records(), [hub]);
    }

    /// The test harness runs with no terminal on its standard input.
    #[test]
    fn a_start_without_a_terminal_is_refused_before_the_home_is_read() {
        if terminal::require_ttys().is_ok() {
            return;
        }
        let home = home();
        assert_eq!(
            refusal(Startup::read(any_port(), home.path())),
            "c2 relay needs a terminal"
        );
        assert!(!home.path().join("links").exists());
    }

    fn environment(pairs: &[(&str, &str)]) -> Vec<(OsString, OsString)> {
        pairs
            .iter()
            .map(|(name, value)| ((*name).into(), (*value).into()))
            .collect()
    }

    const ID: &str = "0d5c0000-0000-4000-8000-000000000001";

    /// ADV-03 (U3): outside a session the relay serves every session; in
    /// one at depth 1 it knows its own; in a nested one it refuses to
    /// start, before the home is touched.
    #[test]
    fn adv_03_a_relay_knows_its_own_session_and_refuses_a_nested_one() {
        let home = home();
        let outside = Startup::in_home(any_port(), home.path(), &[]).unwrap();
        assert_eq!(outside.own, None);
        drop(outside);
        let depth_1 = environment(&[("CLIMON2_SESSION_ID", ID)]);
        let inside = Startup::in_home(any_port(), home.path(), &depth_1).unwrap();
        assert_eq!(inside.own, Some(ID.parse().unwrap()));
        drop(inside);
        let stated = environment(&[("CLIMON2_SESSION_ID", ID), ("CLIMON2_SESSION_DEPTH", "1")]);
        let inside = Startup::in_home(any_port(), home.path(), &stated).unwrap();
        assert_eq!(inside.own, Some(ID.parse().unwrap()));
        drop(inside);

        let elsewhere = tempfile::tempdir().unwrap();
        let nested = environment(&[("CLIMON2_SESSION_ID", ID), ("CLIMON2_SESSION_DEPTH", "2")]);
        assert_eq!(
            refusal(Startup::in_home(any_port(), elsewhere.path(), &nested)),
            "c2 relay cannot start in a nested session (this one is at depth 2)"
        );
        assert!(!elsewhere.path().join("links").exists());
    }

    /// A session ID that is not one names no session to leave out.
    #[test]
    fn an_unreadable_session_id_names_no_own_session() {
        let home = home();
        let unreadable = environment(&[("CLIMON2_SESSION_ID", "not-an-id")]);
        let startup = Startup::in_home(any_port(), home.path(), &unreadable).unwrap();
        assert_eq!(startup.own, None);
    }
}
