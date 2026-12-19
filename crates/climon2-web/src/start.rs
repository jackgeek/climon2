//! Everything that can refuse the web monitor, checked in order: the one
//! configuration snapshot, the home's lock, the listeners and the state
//! file. A web monitor that started holds the lock and the bound listeners
//! until it ends.
use crate::{
    listen::{self, Bind},
    state::{self, LOCK, Running, StateFile},
};
use climon2_core::{
    config::{ConfigSource, web::WebConfig},
    layout::HomeLayout,
};
use climon2_platform::{
    home_lock::{self, Held, Taken},
    private,
};
use std::{io, net::TcpListener, path::Path, time::Duration};

/// A web monitor that has started. Field order is drop order: the
/// listeners close and the state file goes before the home's lock does.
#[derive(Debug)]
pub(crate) struct Serving {
    /// Bound once, for the web monitor's whole life.
    listeners: Vec<TcpListener>,
    _state: StateFile,
    /// One web monitor per climon2 home.
    _lock: Held,
}

impl Serving {
    pub(crate) fn listeners(&self) -> &[TcpListener] {
        &self.listeners
    }

    /// The line the web monitor prints once it listens.
    pub(crate) fn announcement(&self) -> io::Result<String> {
        let listed = listen::listed(&self.listeners)?;
        Ok(format!(
            "c2 web: listening on {listed}. Press Ctrl+C to stop."
        ))
    }
}

/// Starts the web monitor of the canonical climon2 home `home`, at the
/// wall-clock time `now`, binding its listeners with `bind`.
pub(crate) fn start(home: &Path, bind: Bind<'_>, now: Duration) -> io::Result<Serving> {
    let home = HomeLayout::at(home).map_err(io::Error::other)?;
    let port = configuration(&home)?.web().port;
    let running = Running {
        pid: std::process::id(),
        port,
        since: now.as_secs(),
    };
    Serving::begin(&home.web(), &running, bind)
}

impl Serving {
    /// Takes what a web monitor holds while it runs, in the home's `web`
    /// folder `folder`: the lock, then the listeners, then the state file.
    fn begin(folder: &Path, running: &Running, bind: Bind<'_>) -> io::Result<Self> {
        private::private_directory(folder)?;
        let lock = lock(folder, running)?;
        let listeners = listen::loopback(running.port, bind)?;
        let state = StateFile::write(folder, running)?;
        Ok(Self {
            listeners,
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
mod tests {
    use super::*;
    use crate::listen::tests::any_port;
    use std::{fs, net::TcpStream, os::unix::fs::PermissionsExt};

    const NOW: Duration = Duration::from_secs(1_797_498_720);

    fn home() -> tempfile::TempDir {
        tempfile::tempdir().unwrap()
    }

    fn configured(home: &tempfile::TempDir, text: &str) {
        fs::write(home.path().join("config.toml"), text).unwrap();
    }

    fn refusal(started: io::Result<Serving>) -> String {
        started.expect_err("the start is refused").to_string()
    }

    fn state(home: &tempfile::TempDir) -> String {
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
        let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o7777;
        assert_eq!(mode(&web), 0o700);
        assert_eq!(mode(&web.join("web.lock")), 0o600);
        assert_eq!(mode(&web.join("state.json")), 0o600);
        let pid = std::process::id();
        assert_eq!(
            fs::read_to_string(web.join("web.lock")).unwrap(),
            format!("process {pid}, port 7280")
        );
        assert_eq!(
            state(&home),
            format!(
                "{{\"pid\":{pid},\"port\":7280,\"since\":1797498720,\"version\":\"{}\"}}\n",
                env!("CARGO_PKG_VERSION")
            )
        );
        for listener in serving.listeners() {
            TcpStream::connect(listener.local_addr().unwrap()).expect("it listens");
        }
        drop(serving);
        assert!(!web.join("state.json").exists());
        start(home.path(), &any_port, NOW).expect("the home is free again");
    }

    /// The start line names each address listened on.
    #[test]
    fn the_start_line_names_each_address() {
        let home = home();
        let serving = start(home.path(), &any_port, NOW).unwrap();
        let addresses: Vec<_> = serving
            .listeners()
            .iter()
            .map(|listener| listener.local_addr().unwrap().to_string())
            .collect();
        assert_eq!(
            serving.announcement().unwrap(),
            format!(
                "c2 web: listening on {}. Press Ctrl+C to stop.",
                addresses.join(" and ")
            )
        );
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
        fs::create_dir(&web).unwrap();
        fs::set_permissions(&web, fs::Permissions::from_mode(0o777)).unwrap();
        let refused = refusal(start(home.path(), &any_port, NOW));
        assert!(refused.contains("unsafe"), "{refused}");
        assert!(!web.join("web.lock").exists());
    }
}
