//! #511 (SEL-05, SEL-06, SEL-07): link state in the selector, through the
//! monitor library's own interface. A relay made from the link code plays
//! a session's client, then the link goes down for each reason: the
//! relay's rows say why, the status strip names the relay, the reason and
//! what happens next, and the selected row's history stays read-only under
//! the overlay its relay's state calls for. The links run on a clock the
//! test moves by hand, so every countdown is exact. Expectations come from
//! the selector resolution of #199, items 2 to 4.

mod common;

use climon2_link::{PublicKey, RelayClose};
use climon2_monitor::{
    Action, Canvas, Choice, Monitor, Recovery, SessionAt, SessionState, System as Clock,
};
use common::*;
use std::{
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

/// No jitter and a first delay of 1 second, so every wait is exact.
const STEADY: &str = r#"{"monitor": {"limits": {"retry":
    {"initial_ms": 1000, "cap_ms": 8000, "jitter_percent": 0}}}}"#;
const SECOND: Duration = Duration::from_secs(1);

/// A hub monitor that remembers one relay, `buildbox`, which plays its
/// sessions' clients, on a links' clock the test moves.
struct Hub {
    _directory: tempfile::TempDir,
    root: std::path::PathBuf,
    monitor: Monitor,
    clock: Manual,
    relay: TestRelay,
    stored: climon2_core::pairing::Relay,
    /// The monitor's key for the relay.
    own: PublicKey,
    /// The relay's one session.
    remote: SessionAt,
}

impl Hub {
    fn new() -> Self {
        let (directory, root) = home();
        let relay = TestRelay::answering(Streams::PLAY);
        let (stored, own) = record(&relay, "buildbox");
        remember(&root, std::slice::from_ref(&stored));
        let clock = Manual::new();
        let monitor = started_on(&root, STEADY, Arc::new(clock.clone()));
        let remote = SessionAt::remote(relay.identity.public(), id(1));
        Self {
            _directory: directory,
            root,
            monitor,
            clock,
            relay,
            stored,
            own: own.public(),
            remote,
        }
    }

    /// The relay takes the next dial and advertises its session, whose
    /// client then runs.
    fn linked(&mut self) -> Served {
        let served = self.relay.serve(self.own);
        served.say(session(1, "vim"));
        self.rows(&["Running|buildbox|remote-title"]);
        served
    }

    /// Steps the monitor until `done` holds of it.
    fn until(&mut self, done: impl Fn(&Monitor) -> bool) {
        let deadline = Instant::now() + WAIT;
        while !done(&self.monitor) {
            assert!(Instant::now() < deadline, "rows {:?}", self.monitor.rows());
            self.monitor.step(&Clock, &Fake);
            self.monitor.frame(Instant::now(), &Fake);
            self.monitor.painted(&Fake);
            thread::sleep(Duration::from_millis(5));
        }
    }

    /// Steps the monitor until its rows, as `status|machine|label`, are
    /// `rows`.
    fn rows(&mut self, rows: &[&str]) {
        let wanted: Vec<String> = rows.iter().map(|row| (*row).to_owned()).collect();
        self.until(|monitor| monitor.rows().into_iter().map(shown).collect::<Vec<_>>() == wanted);
    }

    /// Steps the monitor until the strip over the relay's row says `said`.
    fn strip(&mut self, said: &str) {
        let remote = self.remote.clone();
        self.until(|monitor| monitor.strip(Some(&remote)).as_deref() == Some(said));
    }

    /// The strip with nothing highlighted.
    fn summary(&self) -> Option<String> {
        self.monitor.strip(None)
    }

    /// Steps the monitor until the selected row shows `status`, in
    /// `state`, and the error `error` on its top row, and its retained
    /// history read-only under `recovery`'s overlay.
    fn shows(&mut self, (status, state): (&str, SessionState), error: &str, recovery: &Recovery) {
        self.until(|monitor| {
            let rows = monitor.rows();
            monitor.session(&rows).is_some_and(|session| {
                let retained = matches!(
                    session.canvas,
                    Canvas::Retained(_, Some(shown)) if shown == recovery
                );
                let labelled = (session.status, session.state) == (status, state);
                retained && labelled && session.error == Some(error)
            })
        });
    }

    fn leave(mut self) {
        leave(&mut self.monitor);
    }
}

/// SEL-05 and SEL-06 through the library (#199, items 2 and 3): the
/// relay's rows say `On hold` after a cut, `Link lost` after a lost link,
/// `On hold` while it refuses as busy, `Relay full` while it refuses this
/// monitor as one too many of its home (HOME-04 and DLG-01; spec #705, A4
/// and R6), its reason naming `c2 monitor list` (#781, item 3), redialled
/// a minute later, `Upgrade` while it shares no link
/// revision and `Disconnected` once it no longer remembers this monitor,
/// sorting where Disconnected rows sort. Over its row the strip names the
/// relay, the reason and what happens next, counting down on the links'
/// clock; otherwise, and over a row whose link is up, it marks each relay
/// linked or not.
#[test]
fn sel_05_and_sel_06_each_reason_is_labelled_and_explained() {
    let mut hub = Hub::new();
    let served = hub.linked();
    assert_eq!(hub.summary().as_deref(), Some("● buildbox"));
    hub.strip("● buildbox");

    served.close(RelayClose::Cut);
    hub.rows(&["On hold|buildbox|remote-title"]);
    hub.strip("○ buildbox: cut; retrying every minute, next attempt in 60s");
    hub.clock.advance(18 * SECOND);
    hub.strip("○ buildbox: cut; retrying every minute, next attempt in 42s");
    assert_eq!(hub.summary().as_deref(), Some("○ buildbox"));

    hub.clock.advance(42 * SECOND);
    let served = hub.linked();
    hub.strip("● buildbox");
    served.drop_link();
    hub.rows(&["Link lost|buildbox|remote-title"]);
    hub.strip("○ buildbox: link lost; redialling, next attempt in 1s");

    hub.clock.advance(SECOND);
    hub.relay.refuse(hub.own, RelayClose::Busy);
    hub.strip("○ buildbox: busy; retrying every minute, next attempt in 60s");
    hub.rows(&["On hold|buildbox|remote-title"]);

    hub.clock.advance(60 * SECOND);
    hub.relay.refuse(hub.own, RelayClose::Full);
    hub.strip(
        "○ buildbox: relay full (see c2 monitor list); retrying every minute, next attempt in 60s",
    );
    hub.rows(&["Relay full|buildbox|remote-title"]);
    let listed = hub.monitor.relays().remove(0);
    assert_eq!(listed.state, "Relay full", "the links dialog's state");
    assert_eq!(listed.value, Some(SessionState::RelayFull));
    hub.clock.advance(59 * SECOND);
    hub.strip(
        "○ buildbox: relay full (see c2 monitor list); retrying every minute, next attempt in 1s",
    );

    hub.clock.advance(SECOND);
    hub.relay.incompatible(hub.own);
    hub.strip("○ buildbox: incompatible; upgrade climon2 on this machine, next attempt in 60s");
    hub.rows(&["Upgrade|buildbox|remote-title"]);

    hub.clock.advance(60 * SECOND);
    hub.relay.refuse(hub.own, RelayClose::NotPaired);
    hub.strip(
        "○ buildbox: the relay no longer remembers this monitor; \
         not dialling until you pair again",
    );
    hub.rows(&["Disconnected|buildbox|remote-title"]);
    hub.leave();
}

/// SEL-07 through the library (#199, item 4): a selected row whose link
/// is lost keeps its history read-only under `Reconnecting...` while the
/// relay is redialled, its top row naming the relay and the reason. Once
/// its user disconnects the relay, which is not redialled, the overlay
/// names the reason instead. A local row's strip is the summary.
#[test]
fn sel_07_a_down_row_shows_its_history_under_its_relays_state() {
    let mut hub = Hub::new();
    let served = hub.linked();
    let select = Action::Choose(Choice::Select(hub.remote.clone()));
    hub.monitor.act(select.clone(), Instant::now(), &Fake);
    hub.until(|monitor| monitor.taking(&Fake).is_some());

    served.drop_link();
    let lost = Recovery::Retrying("buildbox: link lost".to_owned());
    let link_lost = ("Link lost", SessionState::LinkLost);
    hub.shows(link_lost, "buildbox: link lost", &lost);

    hub.clock.advance(SECOND);
    let served = hub.linked();
    hub.monitor.act(select, Instant::now(), &Fake);
    hub.until(|monitor| monitor.taking(&Fake).is_some());
    hub.stored.disconnected = true;
    remember(&hub.root, std::slice::from_ref(&hub.stored));
    drop(served.ended());
    let over = Recovery::Rejected("buildbox: disconnected".to_owned());
    let disconnected = ("Disconnected", SessionState::LinkDisconnected);
    hub.shows(disconnected, "buildbox: disconnected", &over);
    hub.strip("○ buildbox: disconnected; not dialling until you reconnect it");
    let local = SessionAt::local(id(9));
    assert_eq!(
        hub.monitor.strip(Some(&local)).as_deref(),
        Some("○ buildbox")
    );
    hub.leave();
}

/// SEL-06: a monitor that remembers no relay has no strip.
#[test]
fn sel_06_a_monitor_without_relays_has_no_strip() {
    let (_directory, root) = home();
    let mut monitor = started(&root);
    monitor.step(&Clock, &Fake);
    assert_eq!(monitor.strip(None), None);
    leave(&mut monitor);
}
