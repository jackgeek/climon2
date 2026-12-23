//! Everything that can refuse the web monitor, checked in order: the one
//! configuration snapshot, the home's lock, the listeners, the command
//! socket and the state file. A web monitor that started holds the lock,
//! the bound listeners and the socket until it ends.
use crate::{
    board::Board,
    control::Control,
    listen::{self, Bind},
    preferences::Preferences,
    push::Subscribers,
    serve::Doors,
    settings,
    setup::Setup,
    state::{self, LOCK, Running, StateFile},
};
use climon2_core::{
    config::{ConfigSource, web::WebConfig},
    layout::HomeLayout,
};
use climon2_platform::{
    home_lock::{self, Held, Taken},
    private,
    runtime::RuntimeDirectory,
};
use serde_json::Value;
use std::{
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
    /// The one configuration snapshot.
    config: WebConfig,
    /// The home's `web` folder.
    folder: PathBuf,
    /// Where the monitor library's thread puts its newest state.
    board: Board,
    /// What each web view is told of the configuration.
    setup: Setup,
    /// The web view preferences, read once the lock was held.
    preferences: Preferences,
    _state: StateFile,
    /// One web monitor per climon2 home.
    _lock: Held,
}

impl Serving {
    #[cfg(test)]
    pub(crate) fn listeners(&self) -> &[TcpListener] {
        &self.listeners
    }

    /// Where it is reached and where it keeps what it remembers, for the
    /// loop that serves.
    pub(crate) fn doors<'a>(&'a mut self, notifications: &'a mut Subscribers) -> Doors<'a> {
        Doors {
            listeners: &self.listeners,
            control: &mut self.control,
            folder: &self.folder,
            board: &self.board,
            setup: &self.setup,
            preferences: &mut self.preferences,
            notifications,
        }
    }

    pub(crate) fn board(&self) -> &Board {
        &self.board
    }

    /// The addresses listened on, as text.
    pub(crate) fn listening(&self) -> io::Result<String> {
        listen::listed(&self.listeners)
    }

    pub(crate) fn config(&self) -> &WebConfig {
        &self.config
    }

    pub(crate) fn preferences(&self) -> &Preferences {
        &self.preferences
    }
}

/// Starts the web monitor of the canonical climon2 home `home`, at the
/// wall-clock time `now`, binding its listeners with `bind`.
pub(crate) fn start(home: &Path, bind: Bind<'_>, now: Duration) -> io::Result<Serving> {
    let home = HomeLayout::at(home).map_err(io::Error::other)?;
    let config = configuration(&home)?;
    let running = Running {
        pid: std::process::id(),
        port: config.web().port,
        since: now.as_secs(),
        socket: socket(&home, &config)?,
    };
    let settings = settings::effective(&config)?;
    Serving::begin(&home, config, &settings, &running, bind)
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
    /// `home`: the lock, then the listeners, then the command socket, then
    /// the state file, which names that socket. `settings` are the
    /// effective ones of `config`.
    fn begin(
        home: &HomeLayout,
        config: WebConfig,
        settings: &Value,
        running: &Running,
        bind: Bind<'_>,
    ) -> io::Result<Self> {
        let folder = home.web();
        let setup = Setup::of(&config);
        let lock = locked(&folder, running)?;
        let listeners = listen::loopback(running.port, bind)?;
        let control = Control::listen(Path::new(&running.socket))?;
        let state = StateFile::write(&folder, running)?;
        Ok(Self {
            listeners,
            control,
            config,
            folder,
            board: Board::default(),
            setup,
            preferences: Preferences::read(home, settings),
            _state: state,
            _lock: lock,
        })
    }
}

/// The one configuration snapshot: every table of the file is checked, and
/// the monitor's limits must hold one session, as `c2 config` checks them
/// for the web monitor. Nothing reads the file again.
fn configuration(home: &HomeLayout) -> io::Result<WebConfig> {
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
    use crate::{key_files, listen::tests::any_port};
    use climon2_platform::runtime::SocketStream;
    use std::{fs, net::TcpStream};

    const NOW: Duration = Duration::from_secs(1_797_498_720);

    /// A climon2 home of a test's own, whose runtime directory goes when
    /// it does.
    pub(crate) struct Home(tempfile::TempDir);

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

    impl Drop for Home {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(self.runtime());
        }
    }

    pub(crate) fn home() -> Home {
        Home(tempfile::tempdir().unwrap())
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
    /// which name this process and that port. Stopping removes the state
    /// file and frees the home for the next start.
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
        assert_eq!(
            state(&home),
            format!(
                "{{\"pid\":{pid},\"port\":7280,\"since\":1797498720,\"socket\":{:?},\
                 \"version\":\"{}\"}}\n",
                socket.to_str().unwrap(),
                env!("CARGO_PKG_VERSION")
            )
        );
        for listener in serving.listeners() {
            TcpStream::connect(listener.local_addr().unwrap()).expect("it listens");
        }
        key_files::assert_owner_only_folder(&home.runtime());
        SocketStream::connect(&socket).expect("its command socket listens");
        drop(serving);
        assert!(!web.join("state.json").exists());
        assert!(!socket.exists(), "the command socket is left behind");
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
        drop((serving.listeners, serving._state, serving._lock));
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
        let refused = refusal(start(home.path(), &any_port, NOW));
        assert!(refused.contains("unsafe"), "{refused}");
        assert!(!web.join("web.lock").exists());
    }
}
