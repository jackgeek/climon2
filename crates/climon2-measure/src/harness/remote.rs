//! LIM-13's remote sessions (spec #488): a relay of the candidate in a user
//! of its own, whose home holds the remote sessions, paired with the case's
//! hub monitor through a [`Forwarder`] that carries the relay's bytes
//! slowly. The relay runs at the default `relay.limits`.

use super::{
    NO_COLOURS, Probes, SETUP,
    candidate::{Candidate, Session, User},
    drawer::{sessions_list, switch},
    forward::Forwarder,
    host, links, logs, options,
    sampler::{Baseline, Streaks},
};
use crate::harness::within::Within;
use crate::{
    evaluate::Probe,
    relay::{Relayed, Streams, total_bytes},
    sample::Usage,
};
use climon2_core::config::RelayLimits;
use climon2_test_term::{Terminal, invitation};
use std::{
    io,
    net::SocketAddr,
    path::Path,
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
/// The name the hub monitor gives the relay, no wider than the `local` the
/// large sessions drawer shows beside this machine's sessions: the relay
/// suggests its host name, which can leave a row no room for its title
/// (#1214).
const NAME: &str = "relay";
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
    pub fn settle(&mut self, baseline: &Baseline) -> u32 {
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
        host::pid(&self.terminal)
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
        logs(&self.user.climon2_home(), "relay-")
    }
}

impl Drop for Remote {
    /// Ends the relay outright, then its sessions: the hub monitor has
    /// left, so no session is controlled through it.
    fn drop(&mut self) {
        host::end_all(&self.terminal);
        self.user.end(&self.sessions);
    }
}

/// One second of a relay flood's window: every fifth the hub monitor
/// selects the next of the remote targets, and so takes control of it, so
/// that its flood crosses the link; two seconds later its links dialog
/// opens and closes; otherwise the sessions list opens and closes. Typed
/// input is not probed: its echo scrolls away between frames.
pub(super) fn step(remote: &Remote, terminal: &mut Terminal, probes: &mut Probes, second: u32) {
    let targets = &remote.targets;
    if second % 5 == 2 {
        return links::dialog(terminal, probes);
    }
    if targets.is_empty() {
        probes.leave_out(Probe::Switch);
    }
    if !second.is_multiple_of(5) || targets.is_empty() {
        return sessions_list(terminal, probes);
    }
    let next = (second / 5 + 1) as usize % targets.len();
    switch(terminal, &targets[next].title, false, probes);
}

/// `user`'s relay, started, and `hub` paired with it through a new
/// forwarder.
fn link(user: &User, hub: &User) -> io::Result<(Terminal, Forwarder)> {
    let args = ["relay", "--listen", "127.0.0.1:0"];
    let mut terminal = Terminal::spawn_with(
        user.terminal_command(&args),
        ROWS,
        COLS,
        options(NO_COLOURS),
    )?;
    let listen = listening(&mut terminal)?;
    let forwarder = Forwarder::start(listen, LINK_RATE)?;
    let pin = invitation::mint(&mut terminal)?;
    let address = forwarder.address().to_string();
    hub.piped(&pairing(&address), &format!("{pin}\n"))?;
    Ok((terminal, forwarder))
}

/// The hub monitor's `c2` arguments that pair it with the relay at
/// `address`, as [`NAME`].
pub(super) fn pairing(address: &str) -> [&str; 5] {
    ["monitor", "pair", address, "--name", NAME]
}

/// Waits until the relay shows the address it listens on, and gives it,
/// read from the very screen the wait ended on.
fn listening(terminal: &mut Terminal) -> io::Result<SocketAddr> {
    let shown = std::cell::Cell::new(None);
    terminal.wait_for_screen_within(SETUP, |screen| {
        let rows: Vec<_> = screen.lines().map(str::trim_end).collect();
        let whole = rows.first() == Some(&" Listening") && rows.last() == Some(&KEYS);
        let detail = rows.get(1).filter(|_| whole);
        shown.set(detail.and_then(|detail| listen_address(detail)));
        shown.get().is_some()
    })?;
    shown
        .get()
        .ok_or_else(|| io::Error::other(format!("no listen address:\n{}", terminal.screen())))
}

/// The listen address a relay's detail row starts with, once the row has
/// all arrived: it ends with the count of hub monitors remembered. A row
/// cut in the middle of its port still starts with an address (#2185).
fn listen_address(detail: &str) -> Option<SocketAddr> {
    let detail = detail.trim();
    let whole = detail.ends_with(" remembered");
    let address = detail.split(" · ").next().filter(|_| whole)?;
    address.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The relay's detail row starts with its address, before its first
    /// separator; a row without one gives none, and so does a row that
    /// has not all arrived, though what is there is an address (#2185).
    #[test]
    fn the_listen_address_leads_the_whole_detail_row() {
        assert_eq!(
            listen_address(" 127.0.0.1:40123 · 0 hub monitors remembered"),
            Some("127.0.0.1:40123".parse().unwrap())
        );
        assert_eq!(listen_address(" 127.0.0.1:4"), None);
        assert_eq!(listen_address(" 127.0.0.1:40123 · 0 hub"), None);
        assert_eq!(listen_address(" Listening remembered"), None);
    }
}
