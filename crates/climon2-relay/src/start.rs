//! Everything that can refuse the relay, checked in order before the
//! terminal changes: a terminal to own, a session that is not nested, the
//! one configuration snapshot, the home's lock, the pairing store and the
//! listeners, one per address. A relay that started
//! holds the lock and the bound listeners until it ends, or hands them all
//! to the relay it restarts into for an upgrade (#509), which takes them in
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
    enclosing::{inherited_depth, inherited_id},
    keys::ClientSettings,
    layout::{ExecutableHome, HomeLayout, VersionBinary},
    pairing::{self, Keypair, PrivateKey, PublicKey as StoredKey, RelayPairings},
    relay::RelayArgs,
};
use climon2_embed::load::{self, Load, Refusal};
use climon2_link::{StaticKey, display_name};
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
    /// Bound once, for the relay's whole life: one per address, in the
    /// order the addresses were given.
    listeners: Vec<LinkListener>,
    /// The address each listener is bound to.
    addresses: Vec<SocketAddr>,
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
    pub(crate) addresses: Vec<SocketAddr>,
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
    /// gives the listeners and the lock up for the relay that takes this
    /// one's place.
    pub(crate) fn restart(self) -> io::Result<(Vec<LinkListener>, Held)> {
        let listeners = self.links.restart()?;
        Ok((listeners, self.lock))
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
        let own = came_from(environment)?;
        let home = HomeLayout::at(home).map_err(io::Error::other)?;
        let config = configuration(&home)?;
        let addresses = arguments.listen(remembered::read(&home));
        let start = Start {
            arguments,
            own,
            restarted: false,
            config,
        };
        start.claimed(home, &addresses, crate::native::handed(environment))
    }
}

/// What a start is told: its arguments, the session it runs in, whether a
/// relay restarting for an upgrade started it, and the configuration.
struct Start {
    arguments: RelayArgs,
    own: Option<SessionId>,
    restarted: bool,
    config: RelayConfig,
}

impl Start {
    /// The start once it has claimed the home and its listeners: the lock
    /// and a listener on each of `addresses`, or the ones `handed` hands
    /// over from the relay this one replaces.
    fn claimed(
        self,
        home: HomeLayout,
        addresses: &[SocketAddr],
        handed: Option<&OsString>,
    ) -> io::Result<Startup> {
        match handed {
            None => {
                let lock = lock(&home)?;
                let startup = self.locked(lock, home.clone(), || listen(addresses))?;
                // Only now, every one bound, are the addresses worth
                // remembering, as bound: with port 0 asked for, the port the
                // system picked, which the hub monitors paired with this
                // relay dial. The relay is up either way: addresses it could
                // not remember only mean the next start uses the old ones.
                let _ = remembered::write(&home, startup.addresses());
                Ok(startup)
            }
            Some(value) => self.taken_over(value, home),
        }
    }

    /// The start that takes over what `value` hands over.
    fn taken_over(self, value: &OsString, home: HomeLayout) -> io::Result<Startup> {
        let (listeners, lock) = take_over(value, &home)?;
        let restarted = Self {
            restarted: true,
            ..self
        };
        restarted.locked(lock, home, || bound(listeners))
    }

    /// The start once the home is this relay's: it reads the pairing store
    /// and gets its listeners from `listen`.
    fn locked(
        self,
        lock: Held,
        home: HomeLayout,
        listen: impl FnOnce() -> io::Result<(Vec<LinkListener>, Vec<SocketAddr>)>,
    ) -> io::Result<Startup> {
        let (identity, remembered) = keys(&home, self.restarted)?;
        let embedding = embedding(&home, &self.config)?;
        let (listeners, addresses) = listen()?;
        Startup {
            listeners,
            addresses,
            lock,
            identity,
            remembered,
            home,
            own: self.own,
            embedding,
            limits: self.config.limits,
            arguments: self.arguments,
        }
        .noted()
    }
}

impl Startup {
    /// Notes on the lock, once the listeners are bound, what a second
    /// start names.
    fn noted(mut self) -> io::Result<Self> {
        self.lock
            .note(&running(std::process::id(), &self.addresses))?;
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
                self.listeners,
                self.identity,
                &name,
                self.remembered,
                sessions,
                self.embedding,
            ),
            addresses: self.addresses,
            executables,
            arguments: self.arguments,
            lock: self.lock,
        }
    }

    /// The address each listener is bound to, in the order given: with
    /// port 0 asked for, the port the system picked.
    pub(crate) fn addresses(&self) -> &[SocketAddr] {
        &self.addresses
    }

    /// The descriptor limit this relay needs, as
    /// [`Admitting::descriptors_needed`] counts it.
    pub(crate) fn descriptors_needed(&self) -> u64 {
        let Embedding {
            admitting, limits, ..
        } = &self.embedding;
        admitting.descriptors_needed(limits)
    }

    /// The effective `relay.limits`.
    pub(crate) fn limits(&self) -> &RelayLimits {
        &self.limits
    }
}

/// The session the relay's `environment` came from (U3): none if it came
/// from none. A relay refuses to start when its environment came through more
/// than one, so a hub monitor can never reach the relay's own screen through
/// a parent session's.
///
/// It trusts what it inherited, not only a session whose own terminal it's on
/// as `enclosing::current` does (#681): a relay in a terminal program inside
/// a session is drawn on that session's screen too.
fn came_from(environment: &[(OsString, OsString)]) -> io::Result<Option<SessionId>> {
    let depth = inherited_depth(environment);
    if depth > 1 {
        return Err(io::Error::other(format!(
            "c2 relay cannot start in a nested session (its environment came through {depth} sessions)"
        )));
    }
    Ok(inherited_id(environment).and_then(|id| id.to_str()?.parse().ok()))
}

/// The one configuration snapshot: what the relay reads of the file. Nothing
/// reads the file again.
fn configuration(home: &HomeLayout) -> io::Result<RelayConfig> {
    ConfigSource::read(home)
        .and_then(|source| source.relay())
        .map_err(io::Error::other)
}

/// The home's relay lock, in its owner-only links folder. A home whose relay
/// is running refuses, naming that relay.
fn lock(home: &HomeLayout) -> io::Result<Held> {
    let links = home.links();
    private::private_directory(&links)?;
    home_lock::take(&links.join(LOCK)).and_then(held)
}

/// What each session stream's client is made from: the releases
/// installed beside the relay, the runtime directory `config` chooses for the
/// home, prepared now, the default client keys and its limits.
fn embedding(home: &HomeLayout, config: &RelayConfig) -> io::Result<Embedding> {
    let runtime = runtime::RuntimeDirectory::configured(home.root(), &config.runtime)?;
    let executables = home::executable_layout(VersionBinary::Relay)?
        .ok()
        .map(|layout| layout.home());
    let keys = ClientSettings::default();
    let limits = &config.limits;
    let library = limits.library();
    Ok(Embedding {
        load: executables
            .clone()
            .map_or_else(uninstalled, load::loader)
            .into(),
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
fn running(pid: u32, addresses: &[SocketAddr]) -> String {
    format!("pid {pid}, listening on {}", listed(addresses))
}

/// `addresses`, a comma between each two, as the relay shows and logs them.
pub(crate) fn listed(addresses: &[SocketAddr]) -> String {
    let addresses: Vec<_> = addresses.iter().map(SocketAddr::to_string).collect();
    addresses.join(", ")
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

/// The listeners and the lock that `value` hands over to this relay from
/// the one it replaces. One that is not them all is a start failure.
fn take_over(value: &OsString, home: &HomeLayout) -> io::Result<(Vec<LinkListener>, Held)> {
    crate::native::take_over(value, &home.links().join(LOCK)).map_err(|error| {
        io::Error::new(
            error.kind(),
            format!("cannot take over from the relay that restarted for an upgrade: {error}"),
        )
    })
}

/// Listeners handed over, bound already, and the address each is bound to.
fn bound(listeners: Vec<LinkListener>) -> io::Result<(Vec<LinkListener>, Vec<SocketAddr>)> {
    let addresses = listeners
        .iter()
        .map(LinkListener::local_address)
        .collect::<io::Result<_>>()?;
    Ok((listeners, addresses))
}

/// Binds a listener on each of `addresses`, once, all or nothing: a bind
/// failure is a start failure that names the address asked for, and every
/// listener bound before it closes again.
fn listen(addresses: &[SocketAddr]) -> io::Result<(Vec<LinkListener>, Vec<SocketAddr>)> {
    let mut listeners = Vec::new();
    let mut bound = Vec::new();
    for &address in addresses {
        let refused = |error: io::Error| {
            io::Error::new(error.kind(), format!("cannot listen on {address}: {error}"))
        };
        let listener = link_socket::listen(address).map_err(refused)?;
        bound.push(listener.local_address().map_err(refused)?);
        listeners.push(listener);
    }
    Ok((listeners, bound))
}

#[cfg(test)]
mod tests {
    use super::*;
    use climon2_core::relay;
    #[cfg(unix)]
    use std::os::unix::fs::PermissionsExt;
    use std::{
        fs,
        net::{Ipv4Addr, Ipv6Addr, TcpListener, TcpStream},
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
            listen: vec![SocketAddr::from((Ipv4Addr::LOCALHOST, 0))],
        }
    }

    fn refusal(start: io::Result<Startup>) -> String {
        start.err().expect("the start is refused").to_string()
    }

    /// The loader refuses a relay record ceiling below the least a link's
    /// Hello may state, and that least is the link's own (#1056).
    #[test]
    fn the_loaders_least_record_ceiling_is_the_links() {
        let least = climon2_core::config::LINK_RECORD_LEAST;
        assert!(climon2_link::Hello::new("0.1.0", "", least).is_some());
        assert!(climon2_link::Hello::new("0.1.0", "", least - 1).is_none());
    }

    #[test]
    fn a_start_binds_the_listener_and_reports_the_port_it_got() {
        let home = home();
        let startup = Startup::in_home(any_port(), home.path(), &[]).unwrap();
        let [address] = startup.addresses()[..] else {
            panic!("one address");
        };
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
                first.addresses()[0]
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
        let listen = vec![address];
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
        let home = home();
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
        let home = home();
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
        let home = home();
        let first = Startup::in_home(any_port(), home.path(), &[]).unwrap();
        let bound = only(&first);
        drop(first);
        assert_eq!(
            fs::read_to_string(home.path().join("links/relay.listen")).unwrap(),
            format!("{bound}\n")
        );
        assert_eq!(only(&started(home.path(), &[]).unwrap()), bound);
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
        let home = home();
        drop(Startup::in_home(any_port(), home.path(), &[]).unwrap());
        let mode = fs::metadata(home.path().join("links/relay.listen"))
            .unwrap()
            .permissions()
            .mode();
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
        let home = home();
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
            refusal(started(home.path(), &asked)),
            format!("a relay is already running in this climon2 home ({note})")
        );
        drop(startup);
        assert_eq!(
            fs::read_to_string(home.path().join("links/relay.listen")).unwrap(),
            relay::remembered_text(&bound)
        );
        assert_eq!(started(home.path(), &[]).unwrap().addresses(), bound);
    }

    /// CM3: all or nothing. One address the relay cannot listen on refuses
    /// the start, naming that address; every other is let go again, the
    /// home is free, and nothing is remembered.
    #[test]
    fn one_address_that_cannot_be_listened_on_refuses_them_all() {
        let home = home();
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

    #[test]
    fn bad_configuration_refuses_the_start_before_anything_is_locked_or_bound() {
        let home = home();
        fs::write(home.path().join("config.toml"), "relay = []").unwrap();
        let text = refusal(Startup::in_home(any_port(), home.path(), &[]));
        assert!(text.starts_with("config.toml is invalid: "), "{text}");
        assert!(!home.path().join("links").exists());
    }

    /// #134: the relay uses the folder `runtime.directory` names, so one that
    /// cannot be made refuses the start, and the home is free again.
    #[test]
    fn a_chosen_runtime_directory_that_cannot_be_made_refuses_the_start() {
        let home = home();
        let folder =
            [r"C:\c2-no-such-folder\run", "/c2-no-such-folder/run"][usize::from(cfg!(unix))];
        let config = home.path().join("config.toml");
        fs::write(&config, format!("runtime.directory = '{folder}'")).unwrap();
        let text = refusal(Startup::in_home(any_port(), home.path(), &[]));
        let named = format!("cannot use runtime.directory {folder}: ");
        assert!(text.starts_with(&named), "{text}");
        fs::remove_file(config).unwrap();
        Startup::in_home(any_port(), home.path(), &[]).unwrap();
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
            running(7, &[SocketAddr::from((Ipv4Addr::LOCALHOST, 7222))]),
            "pid 7, listening on 127.0.0.1:7222"
        );
        assert_eq!(
            running(
                7,
                &[
                    SocketAddr::from((Ipv4Addr::LOCALHOST, 7222)),
                    SocketAddr::from((Ipv6Addr::LOCALHOST, 7222)),
                ]
            ),
            "pid 7, listening on 127.0.0.1:7222, [::1]:7222"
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

    /// #1256: a relay with the default limits needs 511 descriptors, for
    /// the 36 streams they admit.
    #[test]
    fn a_relay_with_the_default_limits_needs_511_descriptors() {
        let home = home();
        let startup = Startup::in_home(any_port(), home.path(), &[]).unwrap();
        assert_eq!(startup.descriptors_needed(), 511);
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
        let (listeners, lock) = serving.restart().unwrap();
        climon2_platform::handover::Handover::new(listeners, lock)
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
        let address = only(&first);
        let environment = handed_over(first.serve());
        assert_eq!(environment[0].0, climon2_platform::handover::VARIABLE);
        let early = TcpStream::connect(address).unwrap();

        let next = Startup::in_home(any_port(), home.path(), &environment).unwrap();
        assert_eq!(only(&next), address);
        assert!(
            next.listeners[0]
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
             CLIMON2_RELAY_HANDOVER does not name a listener and a lock: \"3\""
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
            "c2 relay cannot start in a nested session (its environment came through 2 sessions)"
        );
        assert!(!elsewhere.path().join("links").exists());
    }

    /// #681: a session started in a terminal that only inherited another's
    /// variables is at depth 1, and the relay still refuses to start there:
    /// that terminal may be drawn on the other session's screen.
    #[test]
    fn a_relay_refuses_by_every_session_its_environment_came_through() {
        let elsewhere = tempfile::tempdir().unwrap();
        let handed_down = environment(&[
            ("CLIMON2_SESSION_ID", ID),
            ("CLIMON2_SESSION_DEPTH", "1"),
            ("CLIMON2_SESSION_INHERITED_DEPTH", "2"),
        ]);
        assert_eq!(
            refusal(Startup::in_home(any_port(), elsewhere.path(), &handed_down)),
            "c2 relay cannot start in a nested session (its environment came through 2 sessions)"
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
