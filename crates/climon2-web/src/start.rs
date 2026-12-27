//! Everything that can refuse the web monitor, checked in order: the one
//! configuration snapshot, with what the flags put in place of a setting
//! for this run, the transport plugin it names, the home's lock, the
//! listeners, the command socket and the state file. A web monitor that
//! started holds the lock, the bound listeners and the socket until it
//! ends. The transport is started once the listeners are bound, so it
//! never carries to a port that another program holds.
//!
//! A web monitor that a web monitor restarting in place for an upgrade
//! started (#1415; resolution #238, item 9) takes neither the lock nor a
//! port: it is handed that web monitor's lock, still held, and its
//! listeners, still bound (`climon2_platform::handover`). It checks them
//! as any start checks what it is given, serves on the port they have in
//! place of `web.port`, and makes everything else anew: the command
//! socket, the state file and the lock's note. A web monitor that gives
//! its place up lets go of all but the lock and the listeners first
//! ([`Serving::restarts`]), so from then until the new one has started a
//! command finds no web monitor, and a second start still finds the home
//! locked.
use crate::{
    board::Board,
    browsers::Life,
    control::Control,
    described,
    library::Keys,
    listen::{self, Bind},
    preferences::Preferences,
    push::Subscribers,
    request::Addresses,
    serve::{self, Doors},
    settings,
    setup::Setup,
    state::{self, LOCK, Running, StateFile},
    status::Facts,
    transport::{self, Carrier, Chosen, Plugins, Reported},
};
use climon2_core::{
    config::{
        ConfigSource,
        web::{Origin, Transport, WebConfig},
    },
    layout::HomeLayout,
    web::Replaced,
};
use climon2_platform::{
    handover::Handover,
    home_lock::{self, Held, Taken},
    private,
    runtime::RuntimeDirectory,
};
use serde_json::Value;
use std::{
    ffi::OsStr,
    io,
    net::TcpListener,
    path::{Path, PathBuf},
    time::Duration,
};

/// The command socket's name in the runtime directory. A session's socket
/// there is named by its session ID, which this is not.
const SOCKET: &str = "web.sock";

/// A web monitor that has started. Field order is drop order: the
/// listeners close, the command socket and the state file go, and then
/// the home's lock does.
#[derive(Debug)]
pub(crate) struct Serving {
    /// Bound once, for the web monitor's whole life.
    listeners: Vec<TcpListener>,
    /// The command socket, in the private runtime directory.
    control: Control,
    /// The one configuration snapshot, as it is for this run.
    config: WebConfig,
    /// What the transport reported, for this run only.
    reported: Vec<Reported>,
    /// Every public address served: those the settings list, and those
    /// of `reported`. The state file names them while this run lasts, and
    /// no setting ever takes them.
    served: Vec<Origin>,
    /// The transport, which carries as long as this runs.
    carrier: Carrier,
    /// The home's `web` folder.
    folder: PathBuf,
    /// Where the monitor library's thread puts its newest state.
    board: Board,
    /// What each web view is told of the configuration.
    setup: Setup,
    /// The keys of the commands, read once the lock was held.
    keys: Keys,
    /// The web view preferences, read once the lock was held.
    preferences: Preferences,
    /// Where it runs, for `c2 web status`.
    facts: Facts,
    _state: StateFile,
    /// One web monitor per climon2 home.
    lock: Held,
}

impl Serving {
    #[cfg(test)]
    pub(crate) fn listeners(&self) -> &[TcpListener] {
        &self.listeners
    }

    /// Every address it is served at as it starts: `localhost` on its
    /// port, and each public address.
    pub(crate) fn addresses(&self) -> io::Result<Addresses> {
        Ok(Addresses::new(serve::port(&self.listeners)?, &self.served))
    }

    /// Where it is reached and where it keeps what it remembers, for the
    /// loop that serves.
    pub(crate) fn doors<'a>(&'a mut self, notifications: &'a mut Subscribers) -> Doors<'a> {
        Doors {
            listeners: &self.listeners,
            control: &mut self.control,
            folder: &self.folder,
            addresses: &self.served,
            listed: &self.config.web().addresses,
            carrier: &mut self.carrier,
            life: Life::days(self.config.web().pairing_days),
            board: &self.board,
            setup: &self.setup,
            keys: &mut self.keys,
            preferences: &mut self.preferences,
            notifications,
            facts: &self.facts,
        }
    }

    pub(crate) fn board(&self) -> &Board {
        &self.board
    }

    /// Nobody reaches the web monitor from now on: its port is free, and
    /// its command socket and its state file are gone, so a command finds
    /// that none runs. Gives the home's lock, with which no other web
    /// monitor starts until this one has left its sessions.
    pub(crate) fn closes(self) -> Held {
        self.lock
    }

    /// The web monitor gives its place up to the one that it restarts
    /// into: its command socket and its state file are gone and its
    /// transport carries no more, as when it closes. Gives its listeners,
    /// still bound, so that the port never closes, and the home's lock,
    /// still held.
    pub(crate) fn restarts(self) -> (Vec<TcpListener>, Held) {
        (self.listeners, self.lock)
    }

    /// The addresses listened on, as text.
    pub(crate) fn listening(&self) -> io::Result<String> {
        listen::listed(&self.listeners)
    }

    pub(crate) fn config(&self) -> &WebConfig {
        &self.config
    }

    pub(crate) fn keys(&self) -> &Keys {
        &self.keys
    }

    pub(crate) fn preferences(&self) -> &Preferences {
        &self.preferences
    }

    /// What is said of its addresses when it starts: who can read the
    /// traffic of each, and the advice.
    pub(crate) fn described(&self) -> Vec<String> {
        let web = self.config.web();
        described::lines(web.port, &web.addresses, &self.reported)
    }

    /// What the transport reported.
    pub(crate) fn reported(&self) -> &[Reported] {
        &self.reported
    }
}

/// What a start is given besides its home: what the flags of `c2 web` put
/// in place of a setting for this run, the transport plugins that are
/// installed, and what a web monitor that restarted in place hands over,
/// as its environment names it (`climon2_platform::handover`).
pub(crate) struct Given<'a> {
    pub(crate) replaced: &'a Replaced,
    pub(crate) plugins: &'a dyn Plugins,
    pub(crate) handed: Option<&'a OsStr>,
}

/// How a start comes by its home's lock and its listeners.
enum Claim<'a> {
    /// It takes the lock and binds the listeners.
    Afresh(Bind<'a>),
    /// It was handed both by the web monitor that it takes the place of.
    Handed(Vec<TcpListener>, Held),
}

impl Claim<'_> {
    /// The lock of the `web` folder `folder`, noted with what a second
    /// start names of `running`, and the listeners.
    fn made(self, folder: &Path, running: &Running) -> io::Result<(Held, Vec<TcpListener>)> {
        match self {
            Self::Afresh(bind) => afresh(folder, running, bind),
            Self::Handed(listeners, mut lock) => {
                let noted = lock.note(&running.note());
                noted.map(|()| (lock, listeners))
            }
        }
    }
}

/// Takes the lock of the `web` folder `folder` for `running`, and then
/// binds its listeners with `bind`.
fn afresh(
    folder: &Path,
    running: &Running,
    bind: Bind<'_>,
) -> io::Result<(Held, Vec<TcpListener>)> {
    let lock = locked(folder, running)?;
    Ok((lock, listen::loopback(running.port, bind)?))
}

/// Starts the web monitor of the canonical climon2 home `home`, at the
/// wall-clock time `now`, binding its listeners with `bind`, with what it
/// is `given`.
pub(crate) fn start(
    home: &Path,
    bind: Bind<'_>,
    now: Duration,
    given: &Given<'_>,
) -> io::Result<Serving> {
    let home = HomeLayout::at(home).map_err(io::Error::other)?;
    let ready = given.ready(&home)?;
    let (config, claim) = given.claimed(&home, ready.config, bind)?;
    let running = Running {
        pid: std::process::id(),
        port: config.web().port,
        since: now.as_secs(),
        started: ready.started,
        socket: ready.socket,
    };
    let settings = settings::effective(&config)?;
    Serving::begin(&home, config, &settings, &running, (claim, ready.transport))
}

/// What the settings of a home come to: everything that they can refuse a
/// start for was checked.
struct Ready {
    /// The configuration as it is for this run.
    config: WebConfig,
    /// The transport plugin it names, found installed and not yet started.
    transport: Option<Chosen>,
    /// Where the command socket goes.
    socket: String,
    /// When this process started.
    started: u64,
}

impl Given<'_> {
    /// The settings of `home`, read now, with the flags over them.
    fn ready(&self, home: &HomeLayout) -> io::Result<Ready> {
        let config = self.replaced.applied(configuration(home)?);
        let transport = transport::chosen(&config.web().transport, self.plugins)?;
        let socket = socket(home, &config)?;
        let started = state::own_start()?;
        Ok(Ready {
            config,
            transport,
            socket,
            started,
        })
    }

    /// The public addresses that a web monitor started now in the canonical
    /// climon2 home `home` would serve, or why its settings would refuse
    /// the start (#1416). Nothing is started. What a transport will report
    /// is not known before it is: one that the settings still name is
    /// taken to report again what it did for the web monitor that runs,
    /// which `reported` holds.
    pub(crate) fn serves_next(
        &self,
        home: &Path,
        reported: &[Reported],
    ) -> io::Result<Vec<Origin>> {
        let home = HomeLayout::at(home).map_err(io::Error::other)?;
        let config = self.ready(&home)?.config;
        let web = config.web();
        let again = |one: &&Reported| web.transport == Transport::Plugin(one.transport.clone());
        let reported = reported.iter().filter(again);
        let reported = reported.filter_map(|one| one.address.as_ref());
        Ok(web.addresses.iter().chain(reported).cloned().collect())
    }

    /// How this start comes by the lock and the listeners, and `config`
    /// as it is for this run then. A start that is handed them keeps the
    /// port that they have, in place of `web.port`: the browsers know the
    /// web monitor by it.
    fn claimed<'a>(
        &self,
        home: &HomeLayout,
        config: WebConfig,
        bind: Bind<'a>,
    ) -> io::Result<(WebConfig, Claim<'a>)> {
        let Some(value) = self.handed else {
            return Ok((config, Claim::Afresh(bind)));
        };
        let (listeners, lock) = taken_over(value, &home.web()).map_err(not_taken)?;
        let kept = Replaced {
            port: Some(listen::handed(&listeners).map_err(not_taken)?),
            ..Replaced::default()
        };
        Ok((kept.applied(config), Claim::Handed(listeners, lock)))
    }
}

/// The listeners and the lock that `value` hands over, the lock being the
/// one of the owner-only `web` folder `folder`.
fn taken_over(value: &OsStr, folder: &Path) -> io::Result<(Vec<TcpListener>, Held)> {
    private::private_directory(folder)?;
    Handover::take(value, &folder.join(LOCK)).map(Handover::into_sockets)
}

/// The start failure of a web monitor that could not take what it was
/// handed, for the reason `error`. Nothing falls back: it takes no lock
/// and binds no port of its own.
fn not_taken(error: io::Error) -> io::Error {
    let whom = "cannot take over from the web monitor that restarted for an upgrade";
    io::Error::new(error.kind(), format!("{whom}: {error}"))
}

/// Where the command socket goes: in the runtime directory that the
/// configuration chooses for the home, which is made private when it is
/// missing and refused, never repaired, when it is not this user's alone.
fn socket(home: &HomeLayout, config: &WebConfig) -> io::Result<String> {
    let runtime = RuntimeDirectory::configured(home.root(), config.monitor().runtime())?;
    let path = runtime.path().join(SOCKET).into_os_string();
    let unwritable = |_| io::Error::other("the runtime directory's path is not Unicode text");
    path.into_string().map_err(unwritable)
}

impl Serving {
    /// Takes what a web monitor holds while it runs, in the `web` folder of
    /// `home`: the lock, then the listeners, as `claim` says, then what the
    /// `transport` reports once it is started, then the command socket,
    /// then the state file, which names that socket. `settings` are the
    /// effective ones of `config`.
    fn begin(
        home: &HomeLayout,
        config: WebConfig,
        settings: &Value,
        running: &Running,
        (claim, transport): (Claim<'_>, Option<Chosen>),
    ) -> io::Result<Self> {
        let folder = home.web();
        let setup = Setup::of(&config);
        let (lock, listeners) = claim.made(&folder, running)?;
        let reported = transport.map(|transport| transport.start(running.port));
        let (reported, carrier) = reported.unwrap_or_default();
        let control = Control::listen(Path::new(&running.socket))?;
        let listed = config.web().addresses.iter();
        let served: Vec<Origin> = listed
            .chain(transport::served(&reported))
            .cloned()
            .collect();
        let facts = Facts::of(running, config.web(), &reported);
        let keys = Keys::read(home, &config);
        let state = StateFile::write(&folder, running, &served)?;
        Ok(Self {
            listeners,
            control,
            config,
            reported,
            served,
            carrier,
            folder,
            board: Board::default(),
            setup,
            keys,
            preferences: Preferences::read(home, settings),
            facts,
            _state: state,
            lock,
        })
    }
}

/// The one configuration snapshot: every table of the file is checked, and
/// the monitor's limits must hold one session, as `c2 config` checks them
/// for the web monitor. Nothing reads the file again.
pub(crate) fn configuration(home: &HomeLayout) -> io::Result<WebConfig> {
    ConfigSource::read(home)
        .and_then(|source| source.web())
        .and_then(|config| config.admitted(climon2_config::admissible))
        .map_err(io::Error::other)
}

/// The home's web monitor lock, in its `web` folder `folder`, which is made
/// owner-only when it is missing and refused when it is not.
fn locked(folder: &Path, running: &Running) -> io::Result<Held> {
    private::private_directory(folder)?;
    lock(folder, running)
}

/// The home's web monitor lock, in its owner-only `web` folder `folder`,
/// noted at once with what a second start names. A home whose web monitor
/// is running refuses, naming that web monitor.
fn lock(folder: &Path, running: &Running) -> io::Result<Held> {
    match home_lock::take(&folder.join(LOCK))? {
        Taken::Held(mut held) => {
            held.note(&running.note())?;
            Ok(held)
        }
        Taken::Busy(holder) => Err(io::Error::other(state::already_running(&holder))),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::{
        key_files,
        listen::tests::any_port,
        request::Addresses,
        transport::{
            NoPlugins, Reach, Reads, Report,
            tests::{StandIn, report},
        },
    };
    use climon2_core::web::WebArgs;
    use climon2_platform::runtime::SocketStream;
    use std::{fs, net::TcpStream};

    const NOW: Duration = Duration::from_secs(1_797_498_720);

    /// A start with no flag and no plugin installed, as `c2 web` alone
    /// starts.
    fn start(home: &Path, bind: Bind<'_>, now: Duration) -> io::Result<Serving> {
        let given = Given {
            replaced: &Replaced::default(),
            plugins: &NoPlugins,
            handed: None,
        };
        super::start(home, bind, now, &given)
    }

    /// A start with no flag and no plugin installed, by a web monitor that
    /// is handed what `handed` names. It binds nothing.
    fn handed(home: &Path, handed: &OsStr) -> io::Result<Serving> {
        let given = Given {
            replaced: &Replaced::default(),
            plugins: &NoPlugins,
            handed: Some(handed),
        };
        let bind = |_, _| panic!("a web monitor that takes over binds nothing");
        super::start(home, &bind, NOW, &given)
    }

    /// What a web monitor that gives its place up hands over, named as the
    /// environment of the one that it restarts into names it.
    fn handing(serving: Serving) -> std::ffi::OsString {
        let (listeners, lock) = serving.restarts();
        let mut command = std::process::Command::new("climon2-web-never-run");
        Handover::of_sockets(listeners, lock)
            .pass(&mut command)
            .unwrap();
        let (_, value) = command.get_envs().next().expect("it is named");
        value.unwrap().to_owned()
    }

    /// WLIFE-03 (PS9): a web monitor that gives its place up lets go of
    /// its command socket and its state file, and keeps the port open and
    /// the home locked. The web monitor that is handed its listeners and
    /// its lock serves on that port, whatever `web.port` says, accepts who
    /// connected meanwhile, and writes the state file and the lock's note
    /// anew.
    #[test]
    fn wlife_03_a_start_takes_the_listeners_and_the_lock_it_is_handed() {
        let home = home();
        // One address, so that the system chooses one port.
        let fourth = |family, port| match family {
            climon2_platform::loopback::Loopback::V4 => any_port(family, port),
            climon2_platform::loopback::Loopback::V6 => Ok(None),
        };
        let serving = start(home.path(), &fourth, Duration::ZERO).unwrap();
        let addresses: Vec<_> = serving.listeners().iter().map(local).collect();
        let port = addresses[0].port();
        assert_ne!(port, 7280, "the system chose it");
        let socket = home.runtime().join("web.sock");
        let value = handing(serving);
        assert!(!home.path().join("web/state.json").exists());
        assert!(!socket.exists(), "the command socket is left behind");
        let meanwhile = TcpStream::connect(addresses[0]).expect("the port never closes");
        let second = refusal(start(home.path(), &any_port, NOW));
        assert!(
            second.contains("a web monitor is already running"),
            "{second}"
        );

        let serving = handed(home.path(), &value).expect("it takes over");
        let taken: Vec<_> = serving.listeners().iter().map(local).collect();
        assert_eq!(taken, addresses);
        assert_eq!(serving.config().web().port, port);
        let (_, from) = serving.listeners()[0]
            .accept()
            .expect("who connected meanwhile");
        assert_eq!(from, meanwhile.local_addr().unwrap());
        let pid = std::process::id();
        let web = home.path().join("web");
        assert_eq!(
            fs::read_to_string(web.join("web.lock")).unwrap(),
            format!("process {pid}, port {port}")
        );
        let state: Value = serde_json::from_str(&state(&home)).unwrap();
        assert_eq!(state["port"], port);
        assert_eq!(state["since"], NOW.as_secs());
        let started = climon2_platform::process::start_time(pid).unwrap();
        assert_eq!(
            state["started"].as_u64(),
            started,
            "its process, not its serving"
        );
        SocketStream::connect(&socket).expect("its command socket listens");
        let lock = serving.closes();
        let third = refusal(start(home.path(), &any_port, NOW));
        assert!(third.contains(&format!("port {port}")), "{third}");
        drop(lock);
        start(home.path(), &any_port, NOW).expect("the home is free again");
    }

    fn local(listener: &TcpListener) -> std::net::SocketAddr {
        listener.local_addr().unwrap()
    }

    /// WLIFE-03: a web monitor that cannot take what it is handed does not
    /// start, and says why: a value that names no listener and lock, and
    /// listeners that are not on loopback at one port. It takes no lock
    /// and binds no port of its own, and leaves no state file.
    #[test]
    fn wlife_03_a_start_that_cannot_take_what_it_is_handed_is_refused() {
        let whom = "cannot take over from the web monitor that restarted for an upgrade: ";
        let home = home();
        let refused = refusal(handed(home.path(), OsStr::new("3")));
        assert_eq!(
            refused,
            format!("{whom}CLIMON2_RELAY_HANDOVER does not name a listener and a lock: \"3\"")
        );
        key_files::assert_owner_only_folder(&home.path().join("web"));

        let lock = plain(home.path()).closes();
        let every = TcpListener::bind("0.0.0.0:0").unwrap();
        let mut command = std::process::Command::new("climon2-web-never-run");
        Handover::of_sockets(vec![every], lock)
            .pass(&mut command)
            .unwrap();
        let (_, value) = command.get_envs().next().expect("it is named");
        let refused = refusal(handed(home.path(), value.unwrap()));
        let expected = format!(
            "{whom}what was handed over does not listen on loopback at one port: [0.0.0.0:"
        );
        assert!(refused.starts_with(&expected), "{refused}");
        assert!(!home.path().join("web/state.json").exists());
        start(home.path(), &any_port, NOW).expect("the lock went with what was refused");
    }

    /// A start of the home at `home` whose flag names the transport
    /// `name`, which is installed and reports `reports`.
    pub(crate) fn reporting(home: &Path, name: &'static str, reports: Vec<Report>) -> Serving {
        let replaced = flags(&["--transport", name]);
        let plugins = StandIn::named(name, reports);
        let given = Given {
            replaced: &replaced,
            plugins: &plugins,
            handed: None,
        };
        super::start(home, &any_port, NOW, &given).unwrap()
    }

    /// What the flags `flags` put in place of a setting.
    fn flags(flags: &[&str]) -> Replaced {
        let flags = flags.iter().map(std::ffi::OsString::from);
        match WebArgs::parse(flags).unwrap() {
            WebArgs::Run(replaced) => replaced,
            _ => panic!("flags, not a verb"),
        }
    }

    /// Whether `serving` is served at `address`, as a browser names it.
    fn serves(serving: &Serving, address: &str) -> bool {
        Addresses::new(7280, &serving.served).serves(address)
    }

    /// A start of the home at `home` with no flag and no plugin installed.
    pub(crate) fn plain(home: &Path) -> Serving {
        start(home, &any_port, Duration::ZERO).unwrap()
    }

    /// Why a second start of the home at `home` is refused.
    pub(crate) fn refused(home: &Path) -> String {
        refusal(start(home, &any_port, Duration::ZERO))
    }

    /// A climon2 home of a test's own, whose runtime directory goes when
    /// it does.
    pub(crate) struct Home(climon2_test_home::TempHome);

    impl Home {
        pub(crate) fn path(&self) -> &Path {
            self.0.path()
        }

        /// Where its runtime directory is, made or not.
        fn runtime(&self) -> PathBuf {
            let runtime = RuntimeDirectory::prepare(self.path()).unwrap();
            runtime.path().to_owned()
        }
    }

    pub(crate) fn home() -> Home {
        Home(climon2_test_home::temp_home())
    }

    fn configured(home: &Home, text: &str) {
        fs::write(home.path().join("config.toml"), text).unwrap();
    }

    fn refusal(started: io::Result<Serving>) -> String {
        started.expect_err("the start is refused").to_string()
    }

    fn state(home: &Home) -> String {
        fs::read_to_string(home.path().join("web/state.json")).unwrap()
    }

    /// A start with no `config.toml` uses the default port, 7280, and
    /// leaves an owner-only folder holding the lock and the state file,
    /// which name this process and that port. Once it closes nobody reaches
    /// it: the state file and the command socket are gone and the port is
    /// free. The home is free for the next start when its lock goes.
    #[test]
    fn a_start_holds_the_lock_and_writes_the_state_file() {
        let home = home();
        let asked = std::cell::Cell::new(0);
        let serving = start(
            home.path(),
            &|family, port| {
                asked.set(port);
                any_port(family, port)
            },
            NOW,
        )
        .unwrap();
        assert_eq!(asked.get(), 7280);
        let web = home.path().join("web");
        key_files::assert_owner_only_folder(&web);
        key_files::assert_owner_only_file(&web.join("web.lock"));
        key_files::assert_owner_only_file(&web.join("state.json"));
        let pid = std::process::id();
        assert_eq!(
            fs::read_to_string(web.join("web.lock")).unwrap(),
            format!("process {pid}, port 7280")
        );
        let socket = home.runtime().join("web.sock");
        let started = climon2_platform::process::start_time(pid).unwrap();
        let started = started.expect("this process runs");
        assert_eq!(
            state(&home),
            format!(
                "{{\"addresses\":[],\"pid\":{pid},\"port\":7280,\"since\":1797498720,\
                 \"socket\":{:?},\"started\":{started},\"version\":\"{}\"}}\n",
                socket.to_str().unwrap(),
                env!("CARGO_PKG_VERSION")
            )
        );
        for listener in serving.listeners() {
            TcpStream::connect(listener.local_addr().unwrap()).expect("it listens");
        }
        key_files::assert_owner_only_folder(&home.runtime());
        SocketStream::connect(&socket).expect("its command socket listens");
        let port = serving.listeners()[0].local_addr().unwrap();
        let lock = serving.closes();
        assert!(!web.join("state.json").exists());
        assert!(!socket.exists(), "the command socket is left behind");
        assert!(TcpStream::connect(port).is_err(), "nobody listens");
        let second = refusal(start(home.path(), &any_port, NOW));
        assert!(second.contains(&format!("process {pid}")), "{second}");
        drop(lock);
        start(home.path(), &any_port, NOW).expect("the home is free again");
    }

    /// The command socket goes in the runtime directory that the
    /// configuration names. A socket that a killed web monitor left there
    /// is replaced; anything else at its path refuses the start, is left
    /// as it is, and leaves no state file.
    #[test]
    fn the_command_socket_is_in_the_configured_runtime_directory() {
        let (home, runtime) = (home(), tempfile::tempdir().unwrap());
        let chosen = runtime.path().join("sockets");
        configured(&home, &format!("[runtime]\ndirectory = {chosen:?}\n"));
        let socket = chosen.join("web.sock");
        let serving = start(home.path(), &any_port, NOW).unwrap();
        key_files::assert_owner_only_folder(&chosen);
        assert!(state(&home).contains(&format!("\"socket\":{socket:?},")));
        // Killed: its socket stays.
        std::mem::forget(serving.control);
        drop((serving.listeners, serving._state, serving.lock));
        assert!(socket.exists());
        let again = start(home.path(), &any_port, NOW).expect("the stale socket is replaced");
        SocketStream::connect(&socket).expect("the new socket listens");
        drop(again);

        fs::write(&socket, "not a socket").unwrap();
        let refused = start(home.path(), &any_port, NOW);
        assert!(refused.is_err(), "{refused:?}");
        assert_eq!(fs::read_to_string(&socket).unwrap(), "not a socket");
        assert!(!home.path().join("web/state.json").exists());
    }

    /// What it listens on names each address, and the configuration it
    /// started with is kept.
    #[test]
    fn a_start_keeps_its_addresses_and_its_configuration() {
        let home = home();
        let serving = start(home.path(), &any_port, NOW).unwrap();
        let addresses: Vec<_> = serving
            .listeners()
            .iter()
            .map(|listener| listener.local_addr().unwrap().to_string())
            .collect();
        assert_eq!(serving.listening().unwrap(), addresses.join(" and "));
        assert_eq!(serving.config().web().port, 7280);
    }

    /// C17: the port is the one `web.port` sets.
    #[test]
    fn the_port_is_the_one_the_setting_names() {
        let home = home();
        configured(&home, "[web]\nport = 7399\n");
        let asked = std::cell::Cell::new(0);
        let serving = start(
            home.path(),
            &|family, port| {
                asked.set(port);
                any_port(family, port)
            },
            NOW,
        )
        .unwrap();
        assert_eq!(asked.get(), 7399);
        assert!(state(&home).contains("\"port\":7399,"), "{}", state(&home));
        drop(serving);
    }

    /// WCMD-09 (C6): each flag replaces its setting for that run: the port
    /// listened on and named in the state file, and the public addresses
    /// served. A setting with no flag stays. Nothing is written to
    /// `config.toml`, and none is made where there was none.
    #[test]
    fn wcmd_09_a_flag_replaces_its_setting_for_that_run_and_writes_no_config() {
        let file = "[web]\nport = 7301\naddresses = [\"https://file.example\"]\n";
        for config in [Some(file), None] {
            let home = home();
            let path = home.path().join("config.toml");
            if let Some(text) = config {
                configured(&home, text);
            }
            let replaced = flags(&[
                "--port",
                "7399",
                "--address",
                "https://flag.example",
                "--address",
                "https://other.example:8443",
                "--transport",
                "none",
            ]);
            let asked = std::cell::Cell::new(0);
            let bind = |family, port| {
                asked.set(port);
                any_port(family, port)
            };
            let given = Given {
                replaced: &replaced,
                plugins: &NoPlugins,
                handed: None,
            };
            let serving = super::start(home.path(), &bind, NOW, &given).unwrap();
            assert_eq!(asked.get(), 7399, "{config:?}");
            assert!(state(&home).contains("\"port\":7399,"), "{}", state(&home));
            assert!(serves(&serving, "https://flag.example"));
            assert!(serves(&serving, "https://other.example:8443"));
            assert!(!serves(&serving, "https://file.example"));
            assert_eq!(serving.config().web().port, 7399);
            drop(serving);
            assert_eq!(fs::read_to_string(&path).ok().as_deref(), config);

            // The next run has no flag: the settings are as the file has them.
            let address_only = flags(&["--address", "https://flag.example"]);
            let given = Given {
                replaced: &address_only,
                plugins: &NoPlugins,
                handed: None,
            };
            let next = super::start(home.path(), &bind, NOW, &given).unwrap();
            let filed = config.map_or(7280, |_| 7301);
            assert_eq!(asked.get(), filed, "{config:?}");
            assert!(serves(&next, "https://flag.example"));
            drop(next);
            let plain = start(home.path(), &bind, NOW).unwrap();
            assert_eq!(asked.get(), filed, "{config:?}");
            assert!(!serves(&plain, "https://flag.example"));
            assert_eq!(serves(&plain, "https://file.example"), config.is_some());
            assert_eq!(fs::read_to_string(&path).ok().as_deref(), config);
        }
    }

    /// WCMD-09 (C18) and WREQ-06 (R10), the plugin halves, through the
    /// seam: the transport the settings or the flag name is started, with
    /// the loopback port and once. An address it reports is served for
    /// that run beside the listed ones, and described. It is never written
    /// to `config.toml`, and the next run does not serve it. The web
    /// monitor starts whatever the transport reports, a port open to
    /// anyone included.
    #[test]
    fn wcmd_09_a_reported_address_is_served_and_described_for_that_run_only() {
        let listed = "[web]\naddresses = [\"https://file.example\"]\n";
        let named = "[web]\naddresses = [\"https://file.example\"]\ntransport = \"mytunnel\"\n";
        for (config, flag) in [(listed, &["--transport", "mytunnel"][..]), (named, &[])] {
            let home = home();
            configured(&home, config);
            let reports = vec![
                report(
                    "https://open.example",
                    Some(Reads::Provider("ngrok".to_owned())),
                    Some(Reach::Open),
                ),
                report("not an address", Some(Reads::Devices), Some(Reach::Gated)),
            ];
            let plugins = StandIn::named("mytunnel", reports);
            let replaced = flags(flag);
            let given = Given {
                replaced: &replaced,
                plugins: &plugins,
                handed: None,
            };
            let mut serving = super::start(home.path(), &any_port, NOW, &given).unwrap();
            assert_eq!(*plugins.started.lock().unwrap(), [7280], "{config:?}");
            assert!(serves(&serving, "https://open.example"));
            assert!(serves(&serving, "https://file.example"));
            assert!(serves(&serving, "http://localhost:7280"));
            assert!(!serves(&serving, "https://not an address"));
            assert_eq!(serving.served.len(), 2);
            // The state file names both while the run lasts, listed first,
            // for `c2 web pair` to offer.
            let both = "{\"addresses\":[\"https://file.example\",\"https://open.example\"],";
            assert!(state(&home).starts_with(both), "{}", state(&home));
            let described = serving.described();
            let at = described
                .iter()
                .position(|line| line == "  https://open.example        transport mytunnel")
                .expect("the reported address is described");
            assert_eq!(
                described[at + 1..at + 3],
                [
                    "      ngrok can read and change everything sent through this address.",
                    "      Anyone who knows this address can reach it; only a paired browser \
                     gets in."
                ]
            );
            assert!(described.contains(&"  https://file.example".to_owned()));
            assert_eq!(serving.reported().len(), 2);
            // The loop hears what that transport withdraws, and knows which
            // address the settings list.
            let open = "https://open.example".to_owned();
            plugins.withdraws.lock().unwrap().push(open);
            let mut subscribers = Subscribers::none("not in this test");
            let doors = serving.doors(&mut subscribers);
            assert_eq!(doors.carrier.withdrawn(), doors.addresses[1..]);
            assert_eq!(doors.listed, &doors.addresses[..1]);
            drop(serving);
            let file = fs::read_to_string(home.path().join("config.toml")).unwrap();
            assert_eq!(file, config);

            // The next run, with no transport: the address is gone.
            let none = flags(&["--transport", "none"]);
            let given = Given {
                replaced: &none,
                plugins: &plugins,
                handed: None,
            };
            let next = super::start(home.path(), &any_port, NOW, &given).unwrap();
            assert_eq!(
                plugins.started.lock().unwrap().len(),
                1,
                "started no second time"
            );
            assert!(!serves(&next, "https://open.example"));
            assert!(serves(&next, "https://file.example"));
            assert!(next.reported().is_empty());
            let described = next.described().join("\n");
            assert!(!described.contains("open.example"), "{described}");
        }
    }

    /// A `web.transport` or a `--transport` that names no installed
    /// plugin stops the start with an error that names the setting,
    /// before the home's `web` folder is made. `--transport none` in
    /// place of such a setting starts.
    #[test]
    fn a_transport_that_is_not_installed_stops_the_start_naming_the_setting() {
        let message = "no transport plugin named \"tailscale\" is installed (the web.transport \
                       setting, or --transport, names it; \"none\" starts no transport)";
        for (config, flag) in [
            ("web.transport = \"tailscale\"\n", &[][..]),
            ("", &["--transport", "tailscale"]),
            ("web.transport = \"none\"\n", &["--transport", "tailscale"]),
        ] {
            let home = home();
            configured(&home, config);
            let replaced = flags(flag);
            let other = StandIn::named("ngrok", Vec::new());
            let plugins: [&dyn Plugins; 2] = [&NoPlugins, &other];
            for plugins in plugins {
                let given = Given {
                    replaced: &replaced,
                    plugins,
                    handed: None,
                };
                let refused = refusal(super::start(home.path(), &any_port, NOW, &given));
                assert_eq!(refused, message, "{config:?} {flag:?}");
                assert!(!home.path().join("web").exists(), "{config:?} {flag:?}");
            }
            assert!(other.started.lock().unwrap().is_empty());
        }
        let home = home();
        configured(&home, "web.transport = \"tailscale\"\n");
        let replaced = flags(&["--transport", "none"]);
        let given = Given {
            replaced: &replaced,
            plugins: &NoPlugins,
            handed: None,
        };
        super::start(home.path(), &any_port, NOW, &given).expect("none starts no transport");
    }

    /// WLIFE-04 and WLIFE-05 (C26-27): what a web monitor started now would
    /// serve is what the settings list now, with the flags over them, and
    /// what the running transport reported while the settings still name
    /// it. Settings that would refuse the start are refused with the words
    /// of the start. Nothing is started, and the home's `web` folder is not
    /// made.
    #[test]
    fn wlife_05_the_next_start_is_judged_as_a_start_is() {
        const REPORTED: &str = "https://open.example";
        let next = |config: &str, flag: &[&str]| {
            let home = home();
            configured(&home, config);
            let replaced = flags(flag);
            let plugins = StandIn::named("mytunnel", Vec::new());
            let given = Given {
                replaced: &replaced,
                plugins: &plugins,
                handed: None,
            };
            let name = Transport::parse("mytunnel").unwrap();
            let Transport::Plugin(transport) = name else {
                panic!("a plugin's name");
            };
            let reports = [Origin::parse(REPORTED), None].map(|address| Reported {
                transport: transport.clone(),
                address,
                reads: None,
                reach: None,
            });
            let serves = given.serves_next(home.path(), &reports);
            assert!(plugins.started.lock().unwrap().is_empty());
            assert!(!home.path().join("web").exists());
            let named = |one: &Origin| one.to_string();
            let serves = serves.map_err(|error| error.to_string());
            serves.map(|serves| serves.iter().map(named).collect::<Vec<_>>())
        };
        let served = |addresses: &[&str]| Ok(addresses.iter().map(|&one| one.to_owned()).collect());
        let listed = "web.addresses = [\"https://file.example\"]\n";
        assert_eq!(next("", &[]), served(&[]));
        assert_eq!(next(listed, &[]), served(&["https://file.example"]));
        assert_eq!(
            next(listed, &["--transport", "mytunnel"]),
            served(&["https://file.example", REPORTED])
        );
        assert_eq!(
            next(listed, &["--address", "https://flag.example"]),
            served(&["https://flag.example"])
        );
        let refused = |text: &str| Err(text.to_owned());
        assert_eq!(
            next("web.port = 0\n", &["--port", "7300"]),
            refused("config.toml is invalid: web.port must be an integer from 1 to 65535")
        );
        let missing = next("web.transport = \"other\"\n", &[]).unwrap_err();
        assert!(missing.starts_with("no transport plugin named \"other\""));
        assert_eq!(
            next("web.transport = \"other\"\n", &["--transport", "none"]),
            served(&[])
        );
    }

    /// WLIFE-05: a runtime directory that another user could change would
    /// refuse the next start, so it is refused when that is judged.
    #[test]
    fn wlife_05_an_unsafe_runtime_directory_refuses_the_next_start_too() {
        let (home, runtime) = (home(), tempfile::tempdir().unwrap());
        let chosen = runtime.path().join("sockets");
        key_files::owner_only_folder(&chosen);
        key_files::expose_folder(&chosen);
        configured(&home, &format!("[runtime]\ndirectory = {chosen:?}\n"));
        let replaced = Replaced::default();
        let given = Given {
            replaced: &replaced,
            plugins: &NoPlugins,
            handed: None,
        };
        let exposed = key_files::access(&chosen);
        let next = given.serves_next(home.path(), &[]).unwrap_err();
        let refused = refusal(start(home.path(), &any_port, NOW));
        assert_eq!(next.to_string(), refused);
        // WCMD-07: it is named, left as it is, and nothing is made in it.
        assert!(refused.contains(chosen.to_str().unwrap()), "{refused}");
        assert!(refused.contains(key_files::LOOSE), "{refused}");
        assert_eq!(key_files::access(&chosen), exposed);
        assert_eq!(fs::read_dir(&chosen).unwrap().count(), 0);
    }

    /// The transport is started only once the web monitor holds its port:
    /// a start that the home's lock or a taken port refuses starts none.
    #[test]
    fn a_refused_start_starts_no_transport() {
        let home = home();
        let plugins = StandIn::named("mytunnel", Vec::new());
        let replaced = flags(&["--transport", "mytunnel"]);
        let given = Given {
            replaced: &replaced,
            plugins: &plugins,
            handed: None,
        };
        let taken = |_, _| Err(io::Error::from(io::ErrorKind::AddrInUse));
        assert!(super::start(home.path(), &taken, NOW, &given).is_err());
        assert!(
            plugins.started.lock().unwrap().is_empty(),
            "the port was taken"
        );
        let first = start(home.path(), &any_port, NOW).unwrap();
        assert!(super::start(home.path(), &any_port, NOW, &given).is_err());
        assert!(
            plugins.started.lock().unwrap().is_empty(),
            "the home was locked"
        );
        drop(first);
        super::start(home.path(), &any_port, NOW, &given).unwrap();
        assert_eq!(*plugins.started.lock().unwrap(), [7280]);
    }

    /// PS2-3 (WLIFE-01): a second start in a home fails naming the first
    /// one's process and port, whatever port it was told, before it binds
    /// anything, and changes nothing.
    #[test]
    fn a_second_start_in_a_home_names_the_first_and_changes_nothing() {
        let home = home();
        let first = start(home.path(), &any_port, NOW).unwrap();
        let before = state(&home);
        let pid = std::process::id();
        let named = format!(
            "a web monitor is already running in this climon2 home (process {pid}, port 7280)"
        );
        for config in ["", "[web]\nport = 7399\n"] {
            configured(&home, config);
            let bound = std::cell::Cell::new(false);
            let second = start(
                home.path(),
                &|family, port| {
                    bound.set(true);
                    any_port(family, port)
                },
                NOW + Duration::from_secs(60),
            );
            assert_eq!(refusal(second), named, "{config:?}");
            assert!(!bound.get(), "{config:?}");
            assert_eq!(state(&home), before, "{config:?}");
            let lock = fs::read_to_string(home.path().join("web/web.lock")).unwrap();
            assert_eq!(lock, format!("process {pid}, port 7280"), "{config:?}");
        }
        drop(first);
    }

    /// Two homes do not affect each other.
    #[test]
    fn two_homes_each_run_a_web_monitor() {
        let (one, other) = (home(), home());
        let first = start(one.path(), &any_port, NOW).unwrap();
        let second = start(other.path(), &any_port, NOW).unwrap();
        drop((first, second));
    }

    /// C22, C24 (WCMD-08): a mistake in any table stops the start with the
    /// config registry's message, before the home's `web` folder is made.
    #[test]
    fn a_mistake_in_any_table_stops_the_start_with_the_registrys_message() {
        for (config, message) in [
            (
                "[web]\nport = 0\n",
                "config.toml is invalid: web.port must be an integer from 1 to 65535",
            ),
            (
                "[tui]\nshow_key_hints = 1\n",
                "config.toml is invalid: tui.show_key_hints must be true or false",
            ),
            (
                "[scrollback]\nmax_rows = 100001\n",
                "config.toml is invalid: scrollback.max_rows must be an integer from 0 to 100000",
            ),
            (
                "[monitor.limits.payload]\nwire_frame_bytes = 16383\n",
                "config.toml is invalid: monitor.limits.payload.wire_frame_bytes (16383) must \
                 be at least 16384, the least record ceiling a link allows",
            ),
            (
                "[relay.limits.payload]\nwire_frame_bytes = 16383\n",
                "config.toml is invalid: relay.limits.payload.wire_frame_bytes (16383) must be \
                 at least 16384, the least record ceiling a link allows",
            ),
            ("web = [", "config.toml is malformed: "),
        ] {
            let home = home();
            configured(&home, config);
            let refused = refusal(start(home.path(), &any_port, NOW));
            assert!(refused.starts_with(message), "{config:?}: {refused}");
            assert!(!home.path().join("web").exists(), "{config:?}");
        }
    }

    /// R3: a port that is taken refuses the start, which leaves no state
    /// file and frees the home's lock.
    #[test]
    fn a_taken_port_refuses_the_start_and_leaves_no_state_file() {
        let home = home();
        let taken = |_, _| Err(io::Error::from(io::ErrorKind::AddrInUse));
        let refused = refusal(start(home.path(), &taken, NOW));
        assert_eq!(
            refused,
            "cannot listen on 127.0.0.1:7280: another program is using the port, and c2 web \
             uses no other (the web.port setting chooses it)"
        );
        assert!(!home.path().join("web/state.json").exists());
        start(home.path(), &any_port, NOW).expect("the lock is free again");
    }

    /// A home whose path is not absolute, or whose `web` folder another
    /// user could change, refuses the start.
    #[test]
    fn an_unsafe_web_folder_refuses_the_start() {
        assert!(start(Path::new("relative"), &any_port, NOW).is_err());
        let home = home();
        let web = home.path().join("web");
        key_files::owner_only_folder(&web);
        key_files::expose_folder(&web);
        let exposed = key_files::access(&web);
        let refused = refusal(start(home.path(), &any_port, NOW));
        assert!(refused.contains("unsafe"), "{refused}");
        // WREV-07: it is named, and left as it is.
        assert!(refused.contains(web.to_str().unwrap()), "{refused}");
        assert_eq!(key_files::access(&web), exposed);
        assert!(!web.join("web.lock").exists());
    }
}
