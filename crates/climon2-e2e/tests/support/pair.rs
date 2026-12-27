//! The Pair layer's harness (spec #488; acceptance, Evidence policy): a
//! packaged relay and packaged hub monitors on one host, each in its own
//! climon2 home, joined over loopback TCP, with a real session daemon behind
//! the relay. Each home is a [`Package`] of the one installed release.

use super::{Package, library::archive, scripted};
use climon2_link_peers::stand_in::LinkClock;
use climon2_test_term::{Terminal, give_up, hook_clock::StillClock, process_command};
use portable_pty::CommandBuilder;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Write,
    net::SocketAddr,
    path::PathBuf,
    process::{Command, Output, Stdio},
};

const ROWS: u16 = 24;
/// A relay's terminal: wide enough that every row a test waits for is
/// shown whole when this machine's name is the longest a name may be, 64
/// bytes (#1038). A row wider than the relay's terminal ends in `…`
/// (#1049): at 120 columns the on-hold detail and the event lines lost
/// their ends on a hosted runner with a long host name.
const COLS: u16 = 200;
/// The key bar of a relay nobody is linked to.
const KEYS: &str = " p Pair  f Forget  s Stop";
/// A hub monitor's terminal: wide enough that its status bar shows the
/// control beside a remote session's machine and long command label
/// (#855: a bar too narrow drops its items from the end), and that its
/// large sessions drawer is as wide as it gets, 110 cells (#1484), and
/// shows those labels whole.
pub const HUB_ROWS: u16 = 30;
pub const HUB_COLS: u16 = 300;
/// Its small sessions drawer's default width, 15% of the host.
pub const HUB_SMALL: usize = 45;

/// The line a [`super::remote`] session prints once sized to a hub
/// monitor's whole host but its status bar.
pub fn hub_size() -> String {
    format!("SIZE {} {HUB_COLS}", HUB_ROWS - 1)
}
/// The preference file a release writes once Don't show again is checked,
/// with chrome off, or on for a framed hub monitor.
const SUPPRESSED: [&str; 2] = [
    "version = 1\nfirst_run_hint_shown = true\nchrome = false\n",
    "version = 1\nfirst_run_hint_shown = true\n",
];

/// Pairs `hub` with `relay`, as `c2 monitor pair` does.
pub fn pair(hub: &Package, relay: &mut RelayHome) {
    let pin = relay.mint();
    let output = pair_piped(hub, &relay.listen().to_string(), &format!("{pin}\n"), &[]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
}

/// Renames the relays `hub` remembers, in the order they were paired: the
/// name a hub monitor's user chose for each.
pub fn rename(hub: &Package, names: &[&str]) {
    let mut file = links_file(hub, "relays.json").unwrap();
    let relays = file["relays"].as_array_mut().unwrap();
    assert_eq!(relays.len(), names.len());
    for (relay, name) in relays.iter_mut().zip(names) {
        relay["name"] = Value::from(*name);
    }
    fs::write(links(hub).join("relays.json"), file.to_string()).unwrap();
}

/// Marks the relay `hub` remembers at `index`, in the order they were
/// paired, disconnected or not, as the links dialog and `c2 monitor
/// disconnect` and `reconnect` will (#512, #513): the store is where that
/// decision lives, and a running monitor acts on it.
pub fn disconnect(hub: &Package, index: usize, disconnected: bool) {
    let mut file = links_file(hub, "relays.json").unwrap();
    file["relays"][index]["disconnected"] = Value::from(disconnected);
    fs::write(links(hub).join("relays.json"), file.to_string()).unwrap();
}

/// The packaged hub monitor in a terminal of its own, without its
/// first-run toast, with chrome and key hints off, and with its large
/// sessions drawer open.
pub fn hub_monitor(hub: &Package) -> Terminal {
    hub_monitor_with(hub, serde_json::json!({}))
}

/// [`hub_monitor`] with the `monitor` section `monitor` adds.
pub fn hub_monitor_with(hub: &Package, monitor: Value) -> Terminal {
    hub_monitor_in(hub, monitor, &[])
}

/// [`hub_monitor`] with chrome and key hints on, so the links dialog has
/// its frame and key bar and a test can find them (#863).
pub fn framed_monitor(hub: &Package) -> Terminal {
    framed_monitor_in(hub, serde_json::json!({}), &[])
}

/// [`framed_monitor`] with the `monitor` section `monitor` adds.
pub fn framed_monitor_with(hub: &Package, monitor: Value) -> Terminal {
    framed_monitor_in(hub, monitor, &[])
}

/// [`hub_monitor_in`] with chrome on.
pub fn framed_monitor_in(hub: &Package, monitor: Value, env: &[(&str, &str)]) -> Terminal {
    spawn_hub(hub, (monitor, env), (true, HUB_COLS), serde_json::json!({}))
}

/// [`framed_monitor`] on a host `cols` wide: the links dialog's columns
/// grow with the host. Its process is given the environment `env` adds.
pub fn framed_monitor_on(hub: &Package, cols: u16, env: &[(&str, &str)]) -> Terminal {
    spawn_hub(hub, (serde_json::json!({}), env), (true, cols), Value::Null)
}

/// How long a hub monitor here lets its clients take to shut down, unless a test
/// sets `limits.deadlines.shutdown_ms` itself: the default is ten seconds, which a
/// loaded machine can pass with nothing wrong, and the monitor then exits 125.
const SHUTDOWN_MS: u32 = 300_000;

/// How long a hub monitor here lets its final host phase take, the host's
/// release and its root clear after the shutdown, unless a test sets
/// `limits.deadlines.final_host_ms` itself: the default is one second, which a
/// loaded machine can pass with nothing wrong. The monitor then exits 125 with
/// the host already released and nothing printed, a blank screen (#1074).
const FINAL_HOST_MS: u32 = 300_000;

/// [`hub_monitor_with`], its process given the environment `env` adds.
pub fn hub_monitor_in(hub: &Package, monitor: Value, env: &[(&str, &str)]) -> Terminal {
    spawn_hub(
        hub,
        (monitor, env),
        (false, HUB_COLS),
        serde_json::json!({}),
    )
}

/// [`hub_monitor`], or [`framed_monitor`] with `chrome`, whose
/// configuration sets the settings `tui` under `tui` (#1474).
pub fn themed_monitor(hub: &Package, tui: Value, chrome: bool) -> Terminal {
    spawn_hub(hub, (serde_json::json!({}), &[]), (chrome, HUB_COLS), tui)
}

/// [`framed_monitor_in`] with no `monitor` section, whose configuration
/// sets the settings `tui` under `tui` (#2068).
pub fn framed_themed_monitor(hub: &Package, tui: Value, env: &[(&str, &str)]) -> Terminal {
    spawn_hub(hub, (serde_json::json!({}), env), (true, HUB_COLS), tui)
}

/// A hub monitor as [`hub_monitor_in`] starts it, with chrome and key
/// hints on if `chrome`, on a host `cols` wide, and with the other `tui`
/// settings `tui` sets.
fn spawn_hub(
    hub: &Package,
    (mut monitor, env): (Value, &[(&str, &str)]),
    (chrome, cols): (bool, u16),
    mut tui: Value,
) -> Terminal {
    let home = hub.isolation.climon2_home();
    let preferences = SUPPRESSED[usize::from(chrome)];
    fs::write(home.join("monitor-preferences.toml"), preferences).unwrap();
    let deadlines = &mut monitor["limits"]["deadlines"];
    for (name, generous) in [
        ("shutdown_ms", SHUTDOWN_MS),
        ("final_host_ms", FINAL_HOST_MS),
    ] {
        if deadlines[name].is_null() {
            deadlines[name] = Value::from(generous);
        }
    }
    tui["show_key_hints"] = Value::from(chrome);
    tui["show_tips"] = Value::from(false);
    let config = serde_json::json!({ "monitor": monitor, "tui": tui });
    fs::write(home.join("config.toml"), toml::to_string(&config).unwrap()).unwrap();
    let mut command = hub.command("c2");
    command.arg("monitor");
    for (name, value) in env {
        command.env(name, value);
    }
    let mut terminal = Terminal::spawn(command, HUB_ROWS, cols).unwrap();
    #[cfg(unix)]
    let checked = hub.isolation.climon2_home();
    // No hub monitor in a terminal runs here on Windows.
    #[cfg(unix)]
    terminal
        .check_on_drop(move |output| climon2_test_term::blanket::check_output(&checked, output));
    terminal.send("\x07").unwrap();
    terminal
        .wait_for_screen(|screen| drawn(screen).is_some())
        .unwrap();
    terminal
}

/// The large sessions drawer's rows on `screen`; none while it is closed
/// or half drawn.
pub fn rows(screen: &str) -> Vec<String> {
    drawn(screen).unwrap_or_default()
}

/// The large drawer's rows on `screen` once it is drawn whole. A hub
/// monitor's status strip (#511) is not a row.
fn drawn(screen: &str) -> Option<Vec<String>> {
    super::drawer::large(screen).map(|large| large.texts())
}

/// The status strip of a hub monitor's large drawer on `screen`, once it
/// is drawn whole: its last line, which starts with a relay's state mark
/// (#511).
pub fn strip(screen: &str) -> Option<String> {
    super::drawer::large(screen)?.strip
}

/// Waits until the large drawer lists exactly one row with each of `wanted`'s
/// texts and no other row, and gives the rows of the screen that listed them
/// (#1170). A row's texts are its status, its machine and its title, those
/// that matter: the row draws them the other way about, from its title to
/// its status (#1490). A wait given up panics where `lists` was called, with
/// [`listing`]'s report (#2185).
#[track_caller]
pub fn lists(terminal: &mut Terminal, wanted: &[&[&str]]) -> Vec<String> {
    match listing(terminal, wanted) {
        Ok(rows) => rows,
        Err(report) => panic!("{report}"),
    }
}

/// [`lists`], for a hub monitor of `hub` whose rows are sessions of
/// `relay`'s home: a wait given up also reports what the hub's monitors and
/// the home's relays logged, which says whether the link was up (#2185).
#[track_caller]
pub fn lists_relayed(
    terminal: &mut Terminal,
    wanted: &[&[&str]],
    (hub, relay): (&Package, &Package),
) -> Vec<String> {
    match listing(terminal, wanted) {
        Ok(rows) => rows,
        Err(report) => panic!(
            "{report}\nthe hub's monitors logged:\n{}\nthe home's relays logged:\n{}",
            logged(hub, "monitor-"),
            logged(relay, "relay-")
        ),
    }
}

/// What [`lists`] waits for, or the report of a wait given up: the rows
/// wanted and those listed, whether the drawer's key was pressed, and the
/// whole screen, as `listed []` alone is a drawer that lists nothing, one
/// that is closed and one half drawn (#2185). An open drawer's last line is
/// the status strip, which gives each relay's link.
fn listing(terminal: &mut Terminal, wanted: &[&[&str]]) -> Result<Vec<String>, String> {
    let matches = |row: &str, texts: &[&str]| {
        let mut rest = row;
        texts.iter().rev().all(|text| match rest.find(text) {
            Some(at) => {
                rest = &rest[at + text.len()..];
                true
            }
            None => false,
        })
    };
    let listed = |screen: &str| {
        drawn(screen).filter(|rows| {
            rows.len() == wanted.len()
                && wanted
                    .iter()
                    .all(|texts| rows.iter().filter(|row| matches(row, texts)).count() == 1)
        })
    };
    // The links dialog does not open over the large drawer (KEY-04, #851),
    // so once it closes the drawer is opened again; over an open drawer or
    // dialog Ctrl+G does nothing.
    let trimmed = |screen: &str| -> String {
        let lines: Vec<_> = screen.lines().map(str::trim_end).collect();
        lines.join("\n")
    };
    let first = terminal.screen();
    let pressed = drawn(&first).is_none();
    if pressed {
        terminal.send("\x07").unwrap();
    }
    super::found(terminal, listed).map_err(|_| {
        let screen = terminal.screen();
        let key = ["not pressed: a whole drawer was drawn", "pressed"][usize::from(pressed)];
        format!(
            "wanted {wanted:?}, listed {:?}\nthe drawer's key was {key}\n\
             the screen as the wait began:\n{}\nthe screen as it was given up:\n{}",
            rows(&screen),
            trimmed(&first),
            trimmed(&screen)
        )
    })
}

/// Leaves the hub monitor with prefix+x. A failed exit shows the screen,
/// where the monitor printed why it failed (#831).
pub fn leave(mut terminal: Terminal) {
    terminal.send("\x1dx").unwrap();
    let status = terminal.wait_exit().unwrap();
    assert_eq!(status, 0, "{}", terminal.screen());
}

/// `c2 <args>` in `package`'s home, with `env` set over its environment.
fn relay_command(package: &Package, args: &[&str], env: &[(String, String)]) -> CommandBuilder {
    let mut relay = package.command("c2");
    relay.args(args);
    for (name, value) in env {
        relay.env(name, value);
    }
    relay
}

/// A relay running in a terminal of its own, in a home of its own that has
/// one live session.
pub struct RelayHome {
    pub package: Package,
    terminal: Terminal,
    listen: SocketAddr,
    session: String,
    /// What the relay's environment adds each time it starts, such as a
    /// test hook it reads.
    env: Vec<(String, String)>,
}

impl RelayHome {
    /// Starts a kept session, then `c2 relay` on any loopback port, and
    /// waits until the relay shows the address it listens on.
    pub fn start() -> Self {
        Self::started(&["relay", "--listen", "127.0.0.1:0"])
    }

    /// As [`RelayHome::start`], but the relay runs inside a session of its
    /// own at depth 1, as `c2 exec c2 relay` starts it.
    pub fn start_in_session() -> Self {
        Self::started(&["exec", "c2", "relay", "--listen", "127.0.0.1:0"])
    }

    /// As [`RelayHome::start`], with `config` as the relay home's
    /// `config.toml`, written before anything runs there.
    pub fn start_configured(config: &str) -> Self {
        Self::start_configured_with(config, &[])
    }

    /// As [`RelayHome::start_configured`], with `env` set for the relay,
    /// such as a test hook it reads.
    pub fn start_configured_with(config: &str, env: &[(&str, &str)]) -> Self {
        let package = Package::new();
        let home = package.isolation.climon2_home();
        fs::create_dir_all(&home).unwrap();
        fs::write(home.join("config.toml"), config).unwrap();
        Self::launched(package, &["relay", "--listen", "127.0.0.1:0"], env)
    }

    /// As [`RelayHome::start`], in an installation of its own, which the
    /// test may break without disturbing any other.
    pub fn start_private() -> Self {
        Self::start_private_after(|_| ())
    }

    /// As [`RelayHome::start_private`], once `prepare` has changed the
    /// installation.
    pub fn start_private_after(prepare: impl FnOnce(&Package)) -> Self {
        let package = Package::private();
        prepare(&package);
        Self::started_in(package, &["relay", "--listen", "127.0.0.1:0"])
    }

    /// As [`RelayHome::start_private`], with `env` set for the relay.
    pub fn start_private_with(env: &[(&str, &str)]) -> Self {
        let args = ["relay", "--listen", "127.0.0.1:0"];
        Self::launched(Package::private(), &args, env)
    }

    fn started(args: &[&str]) -> Self {
        Self::started_in(Package::new(), args)
    }

    fn started_in(package: Package, args: &[&str]) -> Self {
        Self::launched(package, args, &[])
    }

    /// As [`RelayHome::start`], with `env` set for the relay, such as a
    /// test hook it reads.
    pub fn start_with(env: &[(&str, &str)]) -> Self {
        let args = ["relay", "--listen", "127.0.0.1:0"];
        Self::launched(Package::new(), &args, env)
    }

    /// As [`RelayHome::start_private`], from a shell whose soft limit on
    /// open descriptors is `soft`.
    pub fn start_private_limited(soft: u32) -> Self {
        let package = Package::private();
        let mut shell = package.command("/bin/sh");
        let relay = format!("ulimit -Sn {soft} && exec c2 relay --listen 127.0.0.1:0");
        shell.args(["-c", &relay]);
        Self::shown(package, shell, Vec::new())
    }

    fn launched(package: Package, args: &[&str], env: &[(&str, &str)]) -> Self {
        let owned = |&(name, value): &(&str, &str)| (name.to_owned(), value.to_owned());
        let env: Vec<_> = env.iter().map(owned).collect();
        let relay = relay_command(&package, args, &env);
        Self::shown(package, relay, env)
    }

    /// The home whose relay the command `relay` starts, once the relay
    /// shows the address it listens on.
    fn shown(package: Package, relay: CommandBuilder, env: Vec<(String, String)>) -> Self {
        let session = kept_session(&package);
        let mut terminal = Terminal::spawn(relay, ROWS, COLS).unwrap();
        let listen = listening(&mut terminal);
        Self {
            package,
            terminal,
            listen,
            session,
            env,
        }
    }

    /// Starts the relay again on the address it listened on, with the
    /// environment it first started with.
    fn relaunch(&mut self, pause: impl FnOnce(&mut Terminal)) {
        let listen = self.listen.to_string();
        let args = ["relay", "--listen", &listen];
        let relay = relay_command(&self.package, &args, &self.env);
        self.terminal = Terminal::spawn(relay, ROWS, COLS).unwrap();
        pause(&mut self.terminal);
        if let Some(address) = listening_or_linked(&mut self.terminal) {
            assert_eq!(address, self.listen);
        }
    }

    /// The clock of a stand-in hub monitor that links with this relay: the
    /// relay's own ([`LinkClock::of_relay`]), so the relay runs on one that
    /// stands still.
    pub fn link_clock(&self) -> LinkClock {
        LinkClock::of_relay(&self.env)
    }

    /// The kept session the home started with.
    pub fn session(&self) -> &str {
        &self.session
    }

    /// Stops the relay from its menu and starts it again on the address it
    /// listened on: every link to it drops, and its hub monitors redial.
    /// `between` runs while it is stopped.
    pub fn restart(&mut self, between: impl FnOnce(&Package)) {
        self.quit();
        between(&self.package);
        self.relaunch(|_| ());
    }

    /// Kills the relay outright, as a crash or a power loss ends it: it
    /// leaves nothing and closes nothing deliberately.
    #[cfg(unix)]
    pub fn kill(&mut self) {
        let relay = self.package.pid_of("climon2-relay");
        nix::sys::signal::kill(
            nix::unistd::Pid::from_raw(relay),
            nix::sys::signal::Signal::SIGKILL,
        )
        .unwrap();
        assert_eq!(self.terminal.wait_exit().unwrap(), 137);
    }

    /// As on macOS and Linux. The launcher and the CLI, which wait for it on
    /// Windows, end with the status that Windows gives a process so ended.
    #[cfg(windows)]
    pub fn kill(&mut self) {
        let relay = climon2_test_term::held::below(self.terminal.pid(), "climon2-relay.exe");
        climon2_test_term::web::kill(relay);
        assert_eq!(self.terminal.wait_exit().unwrap(), 1);
    }

    /// Starts the relay again on the address it listened on, after it was
    /// killed.
    pub fn start_again(&mut self) {
        self.start_again_after(|_| ());
    }

    /// As [`RelayHome::start_again`], with `pause` run on the new relay's
    /// terminal before the test first looks at its screen: a test that
    /// holds it there until a hub monitor has redialled stands for a
    /// loaded machine that looks late (#1821).
    pub fn start_again_after(&mut self, pause: impl FnOnce(&mut Terminal)) {
        self.relaunch(pause);
    }

    /// The relay's process, by its ID.
    #[cfg(unix)]
    pub fn pid(&self) -> i32 {
        self.package.pid_of("climon2-relay")
    }

    /// The command line the relay's process runs: its program, as it was
    /// started, and its arguments.
    #[cfg(unix)]
    pub fn command_line(&self) -> String {
        command_line(self.pid())
    }

    /// Waits until `done` holds of the relay's whole screen.
    pub fn wait_for_screen(&mut self, done: impl Fn(&str) -> bool) {
        if self.terminal.wait_for_screen(done).is_err() {
            panic!("the relay's screen is {:?}", self.screen());
        }
    }

    /// Waits until the relay's terminal closes, and gives its status and
    /// what is left on its screen.
    pub fn exited(&mut self) -> (i32, String) {
        let status = self.terminal.wait_exit().unwrap();
        #[cfg(windows)]
        let status = i32::try_from(status).unwrap();
        (status, self.terminal.screen())
    }

    /// Ends the home's session, once the relay has ended, and checks that
    /// nothing the home ran is left.
    pub fn finish(self) {
        self.end_session();
        self.package.assert_clean();
    }

    /// Has the home's kept session, and every session the test ran there
    /// that waits for `$HOME/finish` (`remote::watched`), end by itself:
    /// each command goes on until its file appears, with no time limit, so
    /// a slow machine never sees one end in the middle of a test. A kill
    /// would hang its terminal up, and the daemon then always waits out its
    /// five-second hang-up grace.
    fn end_session(&self) {
        let home = self.package.isolation.home();
        fs::write(home.join(SESSION_DONE), b"").unwrap();
        fs::write(home.join(FINISH), b"").unwrap();
    }

    /// The address the relay listens on, as its screen shows it.
    pub fn listen(&self) -> SocketAddr {
        self.listen
    }

    /// Presses the pair key and gives the PIN the pair box shows, over
    /// the listen address as a hint: a new one, as minting again revokes
    /// the PIN shown before.
    pub fn mint(&mut self) -> String {
        let minted = climon2_test_term::invitation::mint(&mut self.terminal);
        let pin = minted.unwrap_or_else(|error| panic!("no new PIN shown: {error}"));
        self.wait_for(&format!("│ Address {} (a hint)", self.listen));
        climon2_test_term::blanket::pin(&pin);
        pin
    }

    /// Stops the relay from its menu, confirming the stop while a hub
    /// monitor is linked (RT13), and waits for it to exit cleanly.
    fn quit(&mut self) {
        self.press_stop();
        assert_eq!(self.terminal.wait_exit().unwrap(), 0);
    }

    /// Presses the stop key, and confirms the stop if the relay asks,
    /// as it does while a hub monitor is linked (RT13): waits until the
    /// relay has either drawn its stop box or left its screen. Whether a
    /// hub monitor is linked is not read from the screen, which may be
    /// half drawn: a link established as the key is pressed opens the box.
    pub fn press_stop(&mut self) {
        self.terminal.send("s").unwrap();
        let asked = give_up::poll_for(|| {
            if !self.terminal.modes().alternate_screen {
                return Some(false);
            }
            self.screen().contains("┌ Stop the relay? ").then_some(true)
        });
        match asked {
            Some(true) => {
                self.terminal.send("\x1b[C").unwrap();
                self.wait_for("│   Cancel     [ Stop ]");
                self.terminal.send("\r").unwrap();
            }
            Some(false) => {}
            None => panic!("the relay neither stopped nor asked:\n{}", self.screen()),
        }
    }

    /// Row `row` of the relay's screen, without trailing blanks.
    pub fn row(&self, row: usize) -> String {
        self.terminal.row(row).trim_end().to_owned()
    }

    pub fn wait_for(&mut self, text: &str) {
        if self.terminal.wait_for_text(text).is_err() {
            panic!("{text:?} never shown:\n{}", self.terminal.screen());
        }
    }

    /// Forgets, from the relay's forget box, the hub monitor whose key
    /// fingerprint starts with `print`: opens the box, moves the highlight
    /// down to it, chooses it, moves to Forget and confirms.
    pub fn forget(&mut self, print: &str) {
        self.press("f");
        // The box's key line is its last: the box is whole once it shows.
        self.wait_for("│ ↑/↓ Choose  Enter Forget  Esc Cancel");
        let highlighted = |screen: &str| {
            let lines: Vec<_> = screen.lines().collect();
            lines
                .windows(2)
                .any(|pair| pair[0].contains("│ > ") && pair[1].contains(print))
        };
        // Each Down is pressed once the box shows where the one before it
        // moved the highlight, so none is pressed past the hub monitor.
        let chosen = |screen: &str| {
            screen
                .lines()
                .find(|line| line.contains("│ > "))
                .map(str::to_owned)
        };
        while !highlighted(&self.screen()) {
            let before = chosen(&self.screen());
            self.press("\x1b[B");
            let moved = give_up::poll_for(|| {
                let screen = self.screen();
                (highlighted(&screen) || chosen(&screen) != before).then_some(())
            });
            if moved.is_none() {
                panic!("the highlight never moved:\n{}", self.screen());
            }
        }
        self.press("\r");
        self.wait_for("│ Are you sure you want to forget ");
        self.press("\x1b[C");
        self.wait_for("│   Cancel     [ Forget ]");
        self.press("\r");
        if give_up::poll_for(|| (!self.screen().contains("Are you sure")).then_some(())).is_none() {
            panic!("{}", self.screen());
        }
    }

    /// Types `keys` at the relay's terminal.
    pub fn press(&mut self, keys: &str) {
        self.terminal.send(keys).unwrap();
    }

    /// The last `bytes` bytes the relay wrote to its terminal.
    pub fn written(&self, bytes: usize) -> Vec<u8> {
        self.terminal.received_tail(bytes)
    }

    pub fn screen(&self) -> String {
        self.terminal.screen()
    }

    /// Stops the relay from its menu, ends the session and checks that
    /// nothing the home ran is left.
    pub fn stop(self) {
        drop(self.stopped());
    }

    /// [`RelayHome::stop`], giving back the home to read what it left.
    pub fn stopped(mut self) -> Package {
        self.quit();
        self.end_session();
        self.package.assert_clean();
        self.package
    }
}

/// The hook clocks of the links between a hub's monitors and their relay,
/// in a test build: each stands still from before its process starts, so
/// that no wait on a link's clock runs out however slow the machine is: a
/// refusing relay's minute, a backoff, or 15 seconds of silence. A relay
/// on a still clock sends no keepalives, so the two stand still together
/// (#1600). A link peer stand-in's clock stands still in a test build too
/// (#1798), so every hub monitor that faces one runs on these (#1877).
/// Against a release archive there are none, and time is real (#1715,
/// #1746).
pub struct StillLinks {
    /// The clock of the hub monitors' links.
    monitor: Option<StillClock>,
    /// Where the scenario last set the monitors' clock.
    monitor_at: std::cell::Cell<u64>,
    /// The relay's clock.
    relay: Option<StillClock>,
}

/// Further on the links' clock than any wait of the default backoff, whose
/// cap is 8 seconds.
const PAST_BACKOFF: u64 = 30_000;

/// Further on the links' clock than the first delay of a backoff that
/// starts at 1 second or less, with its jitter of up to 20 percent, and
/// short of the 15 seconds of silence that lose a link.
const PAST_FIRST_DELAY: u64 = 5_000;

impl StillLinks {
    /// Both clocks, their files in `hub`'s home.
    pub fn new(hub: &Package) -> Self {
        let still =
            |name: &str| (!archive()).then(|| StillClock::stopped(hub.isolation.home().join(name)));
        Self {
            monitor: still("monitor-link-clock"),
            monitor_at: std::cell::Cell::new(0),
            relay: still("relay-clock"),
        }
    }

    /// The hub monitors' links' clock, which a scenario moves; none
    /// against a release archive.
    pub fn monitor_clock(&self) -> Option<&StillClock> {
        self.monitor.as_ref()
    }

    /// The relay's clock, which a scenario moves; none against a release
    /// archive.
    pub fn relay_clock(&self) -> Option<&StillClock> {
        self.relay.as_ref()
    }

    /// Holds that a hub monitor of `hub`, whose record of its relay waits
    /// for a new pairing or a reconnect, does not dial it however long it
    /// waits. In a test build the monitors' links' clock moves past any
    /// backoff, and the scenario waits until the relay's link thread has
    /// looked at the record at that reading and still waited (its `record
    /// wait` line): a dial on a timer would have come by then. A release
    /// archive has no hook, so there this holds nothing: the real-time quiet
    /// window belongs to the release-timing suite (#1820).
    pub fn record_waits(&self, hub: &Package) {
        let Some(clock) = &self.monitor else {
            return;
        };
        let at = self.monitor_at.get() + PAST_BACKOFF;
        clock.set(at);
        self.monitor_at.set(at);
        let line = format!("test hook: record wait kept at {at} ms on a clock standing still");
        says(hub, "monitor", &line, 1);
    }

    /// Lets a hub monitor of `hub` dial again a relay whose link it lost
    /// on a backoff that starts at 1 second or less. In a test build the
    /// backoff waits on the monitors' links' clock, so once the log shows
    /// the wait at the clock's reading (moved sooner, the wait would start
    /// from the new one), the clock moves past its first delay but stays
    /// short of the 15 seconds of silence after which the monitor drops
    /// its other links. A release archive has no hook, and its backoff runs
    /// out in real time.
    pub fn redial(&self, hub: &Package) {
        self.redial_all(hub, 1);
    }

    /// [`StillLinks::redial`] for a monitor that waits to dial `waiting`
    /// relays again, once each of them waits.
    pub fn redial_all(&self, hub: &Package, waiting: usize) {
        let Some(clock) = &self.monitor else {
            return;
        };
        let at = self.monitor_at.get();
        let line = format!("test hook: redial wait kept at {at} ms on a clock standing still");
        says(hub, "monitor", &line, waiting);
        let at = at + PAST_FIRST_DELAY;
        clock.set(at);
        self.monitor_at.set(at);
    }

    /// What names the links' clock to a hub monitor: nothing against a
    /// release archive, whose binaries read no hook.
    pub fn monitor(&self) -> Vec<(&str, &str)> {
        if archive() {
            return Vec::new();
        }
        hook("CLIMON2_MONITOR_LINK_CLOCK", self.monitor.as_ref())
    }

    /// What names its clock to a relay: nothing against a release archive.
    pub fn relay_hook(&self) -> Vec<(&str, &str)> {
        if archive() {
            return Vec::new();
        }
        hook("CLIMON2_RELAY_CLOCK", self.relay.as_ref())
    }

    /// A relay, in a home of its own, whose clock stands still with the
    /// monitors' (kept by [`RelayHome::start_again`]); against a release
    /// archive, whose binaries read no hook, a relay on real time.
    pub fn relay(&self) -> RelayHome {
        RelayHome::start_with(&self.relay_hook())
    }
}

/// The hook variable `name` naming `clock`'s file, if there is a clock.
fn hook<'a>(name: &'a str, clock: Option<&'a StillClock>) -> Vec<(&'a str, &'a str)> {
    let file = clock.map(|clock| clock.file().to_str().unwrap());
    file.map(|file| (name, file)).into_iter().collect()
}

/// The command line process `pid` runs: its program, as it was started,
/// and its arguments. A relay restarting for an upgrade keeps its pid
/// while the launcher and the CLI run in it on the way to the new relay.
#[cfg(unix)]
pub fn command_line(pid: i32) -> String {
    let output = Command::new("/bin/ps")
        .args(["-p", &pid.to_string(), "-o", "args="])
        .output()
        .unwrap();
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

/// As on macOS and Linux, and written as there: without the quotation marks
/// and the `.exe` of a program on Windows, and with `/` in paths.
#[cfg(windows)]
pub fn command_line(pid: i32) -> String {
    let line = climon2_test_term::held::command_line(pid.cast_unsigned());
    let line = line.unwrap_or_default().replace('"', "");
    line.replace('\\', "/").replace(".exe", "")
}

/// Whether process `pid` runs a command line that ends with `end`. Once
/// the process has ended, as a relay does whose upgrade restart could not
/// run the new version, the test fails at once, not at the give-up of the
/// wait that asks (#1594).
pub fn runs(pid: i32, end: &str) -> bool {
    let line = command_line(pid);
    assert!(
        !line.is_empty() && !line.ends_with("<defunct>"),
        "process {pid} ended before it ran {end:?}"
    );
    line.ends_with(end)
}

/// The address a relay's Listening screen shows, once `screen` shows it
/// whole: the key bar, drawn last, is on the last row, and the detail row
/// ends with the count of hub monitors remembered. A detail row that has
/// not all arrived can end in the middle of the port, and what is there
/// is still an address (#2185; #1010).
pub fn listening_at(screen: &str) -> Option<SocketAddr> {
    let rows: Vec<_> = screen.lines().map(str::trim_end).collect();
    let whole = rows.first() == Some(&" Listening") && rows.last() == Some(&KEYS);
    let detail = rows
        .get(1)
        .filter(|row| whole && row.ends_with(" remembered"))?;
    detail.trim().split(" · ").next()?.parse().ok()
}

/// Waits until a relay shows the address it listens on, and gives it, read
/// from the very screen the wait ended on ([`listening_at`]).
#[track_caller]
pub fn listening(terminal: &mut Terminal) -> SocketAddr {
    match super::found(terminal, listening_at) {
        Ok(address) => address,
        Err(_) => panic!("no whole listening screen:\n{}", terminal.screen()),
    }
}

/// Waits until a relay started again shows the address it listens on, and
/// gives it, or shows a hub monitor linked, and gives none. Its hub
/// monitors redial it by themselves, and one may link before the test
/// first looks: the Listening screen is gone by then, and the relay may
/// even link before it first draws (#1821). A hub monitor reaches only the
/// address it paired with, the one the relay was started again on, itself
/// or through a test's proxy to it, so a link shows that the relay listens
/// there.
fn listening_or_linked(terminal: &mut Terminal) -> Option<SocketAddr> {
    let shown = |screen: &str| {
        let linked = screen.starts_with(" Linked with ");
        let address = listening_at(screen);
        (linked || address.is_some()).then_some(address)
    };
    super::found(terminal, shown).unwrap()
}

/// A kept session that runs until the test ends it
/// ([`RelayHome::end_session`]): a real session daemon in `package`'s home.
fn kept_session(package: &Package) -> String {
    // With no name it is listed by its command, the long path of the test
    // binary, whose letters match many a search. A title would be a change
    // that the daemon sees: by its own clock, which a release archive runs
    // on, the session would then ask for attention after ten quiet seconds.
    #[cfg(windows)]
    return super::remote::kept_with(
        package,
        &["--name", "Waiting"],
        &super::programs::named("until", SESSION_DONE),
    );
    #[cfg(unix)]
    {
        let script = format!(r#"until [ -e "$HOME/{SESSION_DONE}" ]; do sleep 0.1; done"#);
        kept(package, &["/bin/bash", "-c", &script])
    }
}

/// The file in a relay home's `HOME` that ends its kept session.
const SESSION_DONE: &str = "relay-home-session-done";

/// The file in a home's `HOME` that ends the sessions a test ran there
/// (`remote::finish`).
const FINISH: &str = "finish";

/// A kept session running `command` in `package`'s home, by its ID.
pub fn kept(package: &Package, command: &[&str]) -> String {
    let mut args = vec!["exec", "--detached"];
    args.extend_from_slice(command);
    let output = scripted(package, "c2", &args);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    String::from_utf8(output.stdout)
        .unwrap()
        .trim_end()
        .to_owned()
}

/// `c2 monitor pair <address>` in `hub`'s home with stdin a pipe holding
/// `stdin`, and `env` set over the isolated environment.
pub fn pair_piped(hub: &Package, address: &str, stdin: &str, env: &[(&str, &str)]) -> Output {
    piped(hub, &["monitor", "pair", address], stdin, env)
}

/// `c2 <args>` in `hub`'s home with stdin a pipe holding `stdin`, and
/// `env` set over the isolated environment.
pub fn piped(hub: &Package, args: &[&str], stdin: &str, env: &[(&str, &str)]) -> Output {
    let isolated = hub.command("c2");
    let mut command = process_command(hub.executable_home().join("c2"));
    command
        .args(args)
        .env_clear()
        .envs(isolated.iter_full_env_as_str())
        .envs(env.iter().copied())
        .current_dir(hub.isolation.home())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    finished(command, stdin)
}

fn finished(mut command: Command, stdin: &str) -> Output {
    let mut child = command.spawn().unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(stdin.as_bytes())
        .unwrap();
    if give_up::poll_for(|| child.try_wait().unwrap()).is_none() {
        child.kill().unwrap();
        panic!("c2 monitor pair was still running when its wait was given up");
    }
    child.wait_with_output().unwrap()
}

/// `c2 monitor forget <relay>` in `hub`'s home.
pub fn forget(hub: &Package, relay: &str) -> Output {
    scripted(hub, "c2", &["monitor", "forget", relay])
}

/// `c2 m p <address>` in `hub`'s home, in a terminal of its own.
pub fn pair_in_terminal(hub: &Package, address: &str) -> Terminal {
    let mut command = hub.command("c2");
    command.args(["m", "p", address]);
    Terminal::spawn(command, ROWS, COLS).unwrap()
}

/// The contents of every general log `package` wrote whose name starts
/// with `role`.
pub fn logged(package: &Package, role: &str) -> String {
    let logs = package.logs().into_iter().filter(|path| {
        let name = path.file_name().unwrap().to_string_lossy();
        name.starts_with(role)
    });
    logs.map(|path| fs::read_to_string(path).unwrap()).collect()
}

/// How many times `package`'s `role` logs say `text`.
pub fn times(package: &Package, role: &str, text: &str) -> usize {
    logged(package, role).matches(text).count()
}

/// Waits until `package`'s `role` logs say `text` `count` times.
pub fn says(package: &Package, role: &str, text: &str, count: usize) {
    if give_up::poll_for(|| (times(package, role, text) >= count).then_some(())).is_none() {
        panic!(
            "{text:?} logged {} times, not {count}:\n{}",
            times(package, role, text),
            logged(package, role)
        );
    }
}

/// The file `name` of `package`'s `links/` folder, parsed, if it exists.
pub fn links_file(package: &Package, name: &str) -> Option<Value> {
    let path = links(package).join(name);
    let text = fs::read(&path).ok()?;
    Some(serde_json::from_slice(&text).unwrap())
}

pub fn links(package: &Package) -> PathBuf {
    package
        .isolation
        .climon2_home()
        .canonicalize()
        .unwrap()
        .join("links")
}

/// The key fingerprint of the key written as 64 hexadecimal digits, as
/// the pairing resolution's display needs it: the first 16 bytes of its
/// SHA-256, as colon-joined groups of four lowercase hexadecimal digits.
pub fn fingerprint(hex: &str) -> String {
    let bytes: Vec<u8> = (0..hex.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&hex[at..at + 2], 16).unwrap())
        .collect();
    let digest = Sha256::digest(&bytes);
    let hex: String = digest[..16]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let groups: Vec<_> = hex
        .as_bytes()
        .chunks(4)
        .map(|group| std::str::from_utf8(group).unwrap())
        .collect();
    groups.join(":")
}

/// `name` as the sessions list's machine chip shows it (#1474): whole in
/// up to 14 cells, otherwise its first 13 and `…`. For a name of one cell
/// to a character, as a host name is.
pub fn chip(name: &str) -> String {
    if name.chars().count() <= 14 {
        return name.to_owned();
    }
    name.chars().take(13).chain(['…']).collect()
}

/// The name both sides suggest for themselves: this machine's host name,
/// cut at a character boundary to the 64 bytes a name may have (the link
/// protocol's Hello). It is worked out here, apart from the link code, so
/// that a longer host name shows whether climon2 cuts it there (#1038).
pub fn host_name() -> String {
    let output = Command::new("uname").arg("-n").output().unwrap();
    let mut name = String::from_utf8(output.stdout)
        .unwrap()
        .trim_end()
        .to_owned();
    while name.len() > 64 {
        name.pop();
    }
    name
}

/// The name a hub monitor gives a second relay that suggests
/// [`host_name`]: that name and `-2`, the name shortened so that the two
/// together are no longer than a name may be (CM12).
pub fn second_host_name() -> String {
    let mut name = host_name();
    while name.len() > 62 {
        name.pop();
    }
    format!("{name}-2")
}

/// The pairing messages in `bytes`: each a big-endian `u16` length and that
/// many bytes, as the pairing pages lay them out. `bytes` must hold whole
/// messages only.
pub fn messages(mut bytes: &[u8]) -> Vec<usize> {
    let mut lengths = Vec::new();
    while let [high, low, rest @ ..] = bytes {
        let length = usize::from(u16::from_be_bytes([*high, *low]));
        assert!(rest.len() >= length, "a partial message: {bytes:?}");
        lengths.push(length);
        bytes = &rest[length..];
    }
    assert!(bytes.is_empty(), "a stray byte");
    lengths
}
