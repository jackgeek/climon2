//! LLIM-07's remote sessions (spec #488): a relay of the candidate in a user
//! of its own, whose home holds the remote sessions, paired with the case's
//! hub monitor through a [`Forwarder`] that carries the relay's bytes
//! slowly. The relay runs at the default `relay.limits`.

use super::{
    Probes, SETUP,
    candidate::{Candidate, Session, User},
    forward::Forwarder,
    options,
    sampler::{Baseline, Streaks},
    selector, switch,
};
use crate::{
    evaluate::Probe,
    relay::{Relayed, Streams, total_bytes},
    sample::Usage,
};
use climon2_core::config::RelayLimits;
use climon2_test_term::Terminal;
use std::{
    fs, io,
    net::SocketAddr,
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};

/// The bytes a second the link carries from the relay to the hub monitor:
/// a quarter of what one remote session writes.
pub const LINK_RATE: u32 = 64 * 1024;
/// How long a remote session must hold a client to be a target.
const SETTLED: Duration = Duration::from_secs(1);
const ROWS: u16 = 24;
const COLS: u16 = 120;
/// The key bar of a relay nobody is linked to.
const KEYS: &str = " p Pair  f Forget  s Stop";

/// A relay, its remote sessions and the forwarder its hub monitor dials;
/// all ended when dropped.
pub struct Remote {
    terminal: Terminal,
    forwarder: Forwarder,
    pub sessions: Vec<Session>,
    /// The remote sessions with a client once the hub monitor was ready,
    /// which it takes control of in turn: one waiting for the relay's
    /// resources is listed by its command line, not its title.
    pub targets: Vec<Session>,
    user: User,
}

impl Remote {
    /// Starts the remote sessions `titles`, each writing `rate` bytes a
    /// second, then the relay, and pairs `hub` with it through the
    /// forwarder, as `c2 monitor pair` does.
    pub fn start(
        candidate: &Candidate,
        measure: &Path,
        hub: &User,
        titles: &[String],
        rate: u32,
    ) -> io::Result<Self> {
        let user = User::new(candidate, None)?;
        let mut sessions = Vec::new();
        let linked = (|| {
            for title in titles {
                sessions.push(user.start(measure, title, rate, false, false)?);
            }
            link(&user, hub)
        })();
        match linked {
            Ok((terminal, forwarder)) => Ok(Self {
                terminal,
                forwarder,
                sessions,
                targets: Vec::new(),
                user,
            }),
            Err(error) => {
                user.end(&sessions);
                Err(error)
            }
        }
    }

    pub fn daemons(&self) -> Vec<i32> {
        self.sessions.iter().map(|session| session.daemon).collect()
    }

    /// Records as the targets the remote sessions that have held a client,
    /// by `baseline`, for [`SETTLED`], once one has or [`SETUP`] has passed,
    /// and gives how many: the relay connects only briefly to a session it
    /// then refuses as out of resources, and a loaded hub monitor's streams
    /// may open after its local sessions' clients.
    pub fn settle(&mut self, baseline: Baseline) -> u32 {
        let mut streaks = Streaks::default();
        let start = Instant::now();
        loop {
            let at = start.elapsed();
            let daemons = self.sessions.iter().map(|session| session.daemon);
            streaks.observe(
                at,
                daemons.map(|daemon| (daemon, baseline.connected(daemon))),
            );
            let held = streaks.held(at);
            let settled: Vec<i32> = held
                .into_iter()
                .filter(|(_, began)| at.saturating_sub(*began) >= SETTLED)
                .map(|(daemon, _)| daemon)
                .collect();
            if !settled.is_empty() || at >= SETUP {
                let sessions = self.sessions.iter();
                let targets = sessions.filter(|session| settled.contains(&session.daemon));
                self.targets = targets.cloned().collect();
                return self.targets.len() as u32;
            }
            thread::sleep(Duration::from_millis(50));
        }
    }

    /// The relay's root process.
    pub fn pid(&self) -> i32 {
        self.terminal.pid()
    }

    /// The relay's side of the run at the window's end, before the hub
    /// monitor leaves and so ends every stream: `admitted` of its sessions
    /// had a client once the hub monitor was ready. Its usage is the
    /// sampler's, added once the sampler has finished.
    pub fn relayed(&self, admitted: u32) -> Relayed {
        Relayed {
            usage: Usage::default(),
            total_bytes: total_bytes(&RelayLimits::default()),
            link_rate: LINK_RATE,
            link_bytes: self.forwarder.carried(),
            offered: self.sessions.len() as u32,
            admitted,
            streams: Streams::of(&self.logged()),
        }
    }

    /// Every general log of the relay.
    fn logged(&self) -> String {
        let mut files = Vec::new();
        collect(&self.user.climon2_home().join("logs"), &mut files);
        files.retain(|path| {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            name.starts_with("relay-")
        });
        files
            .iter()
            .filter_map(|path| fs::read_to_string(path).ok())
            .collect()
    }
}

impl Drop for Remote {
    /// Ends the relay outright, then its sessions: the hub monitor has
    /// left, so no session is controlled through it.
    fn drop(&mut self) {
        // SAFETY: the relay's terminal leads a process group of its own.
        unsafe { libc::killpg(self.pid(), libc::SIGKILL) };
        self.user.end(&self.sessions);
    }
}

/// One second of a relay flood's window: every fifth the hub monitor
/// selects the next of the remote targets, and so takes control of it, so
/// that its flood crosses the link; otherwise the selector opens and
/// closes. Typed input is not probed: its echo scrolls away between frames.
pub(super) fn step(remote: &Remote, terminal: &mut Terminal, probes: &mut Probes, second: u32) {
    let targets = &remote.targets;
    if !second.is_multiple_of(5) || targets.is_empty() {
        return selector(terminal, probes);
    }
    let next = (second / 5 + 1) as usize % targets.len();
    let switched = switch(terminal, &targets[next].title, false, probes);
    probes.record(Probe::Switch, switched);
}

/// `user`'s relay, started, and `hub` paired with it through a new
/// forwarder.
fn link(user: &User, hub: &User) -> io::Result<(Terminal, Forwarder)> {
    let args = ["relay", "--listen", "127.0.0.1:0"];
    let mut terminal = Terminal::spawn_with(user.terminal_command(&args), ROWS, COLS, options())?;
    let listen = listening(&mut terminal)?;
    let forwarder = Forwarder::start(listen, LINK_RATE)?;
    let pin = mint(&mut terminal, listen)?;
    let address = forwarder.address().to_string();
    hub.piped(&["monitor", "pair", &address], &format!("{pin}\n"))?;
    Ok((terminal, forwarder))
}

/// The files below `directory`, recursively.
fn collect(directory: &Path, files: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(directory) else {
        return;
    };
    for path in entries.filter_map(|entry| Some(entry.ok()?.path())) {
        if path.is_dir() {
            collect(&path, files);
        } else {
            files.push(path);
        }
    }
}

/// Waits until the relay shows the address it listens on, and gives it.
fn listening(terminal: &mut Terminal) -> io::Result<SocketAddr> {
    terminal.wait_for_screen(SETUP, |screen| {
        let rows: Vec<_> = screen.lines().map(str::trim_end).collect();
        rows.first() == Some(&" Listening") && rows.last() == Some(&KEYS)
    })?;
    listen_address(&terminal.row(1))
        .ok_or_else(|| io::Error::other(format!("no listen address:\n{}", terminal.screen())))
}

/// The listen address a relay's detail row starts with.
fn listen_address(detail: &str) -> Option<SocketAddr> {
    let address = detail.trim().split(" · ").next()?;
    address.parse().ok()
}

/// Presses the pair key and gives the PIN the pair box shows, once two
/// reads apart agree: the screen redraws only the cells that change, so a
/// PIN read while it is drawn can be half drawn.
fn mint(terminal: &mut Terminal, listen: SocketAddr) -> io::Result<String> {
    terminal.send("p")?;
    let hint = format!("│ Address {listen} (a hint)");
    terminal.wait_for_screen(SETUP, |screen| {
        screen.contains(&hint) && pin_shown(screen).is_some()
    })?;
    let deadline = Instant::now() + SETUP;
    let mut pin = pin_shown(&terminal.screen());
    while Instant::now() < deadline {
        thread::sleep(Duration::from_millis(100));
        let again = pin_shown(&terminal.screen());
        if again == pin {
            return pin.ok_or_else(|| io::Error::other("the PIN went away"));
        }
        pin = again;
    }
    Err(io::Error::other("the PIN never settled"))
}

/// The PIN the pair box on `screen` shows, if it is open.
fn pin_shown(screen: &str) -> Option<String> {
    let at = screen.find("│ PIN ")? + "│ PIN ".len();
    let pin = screen.get(at..at + 9)?;
    let digits = pin.chars().filter(char::is_ascii_digit).count();
    (digits == 8 && pin.as_bytes()[4] == b'-').then(|| pin.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The relay's detail row starts with its address, before its first
    /// separator; a row without one gives none.
    #[test]
    fn the_listen_address_leads_the_detail_row() {
        assert_eq!(
            listen_address(" 127.0.0.1:40123 · no hub monitor linked"),
            Some("127.0.0.1:40123".parse().unwrap())
        );
        assert_eq!(
            listen_address("127.0.0.1:7222"),
            Some("127.0.0.1:7222".parse().unwrap())
        );
        assert_eq!(listen_address(" Listening"), None);
    }

    /// The pair box's PIN is eight digits in two groups; a box half drawn,
    /// or none, gives none.
    #[test]
    fn the_pin_is_read_from_the_pair_box() {
        let screen =
            "  │ PIN 1234-5678                     │\n  │ Address 127.0.0.1:7222 (a hint)   │";
        assert_eq!(pin_shown(screen), Some("1234-5678".to_owned()));
        assert_eq!(pin_shown("  │ PIN 1234-56"), None);
        assert_eq!(pin_shown("  │ PIN 1234 5678 │"), None);
        assert_eq!(pin_shown("  │ PIN 12345678x │"), None);
        assert_eq!(pin_shown("no box"), None);
    }
}
