//! The hook clocks of the links between a hub's monitors and their relays
//! (#1864), as `climon2-e2e`'s `StillLinks` keeps them on macOS and Linux.
use super::{
    hub::Hub,
    pair::{RelayHome, says},
};
use climon2_test_term::{HostModel, hook_clock::StillClock};

/// Further on the links' clock than the first delay of a backoff that
/// starts at 1 second or less, with its jitter of up to 20 percent, and
/// short of the 15 seconds of silence that lose a link.
const PAST_FIRST_DELAY: u64 = 5_000;

/// The links' clocks of a scenario's hub monitors and of its packaged relay
/// in a test build: each stands still from before its process starts, so no
/// wait on a link's clock runs out however slow the machine is. A link peer
/// stand-in's clock stands still in a test build too and sends no
/// keepalives, so a hub monitor on real time would drop it after 15 seconds
/// of silence; and a packaged relay on real time would drop a hub monitor
/// that stands still, so all of them stand still together. Against a release
/// archive there are none, and time is real for all.
pub struct StillLinks {
    monitor: Option<StillClock>,
    relay: Option<StillClock>,
    _folder: tempfile::TempDir,
}

impl StillLinks {
    /// Both clocks, or none against a release `archive`, whose binaries
    /// read no hook.
    pub fn new(archive: bool) -> Self {
        let folder = tempfile::tempdir().unwrap();
        let still = |name: &str| (!archive).then(|| StillClock::stopped(folder.path().join(name)));
        Self {
            monitor: still("monitor-link-clock"),
            relay: still("relay-clock"),
            _folder: folder,
        }
    }

    /// What names the links' clock to a hub monitor.
    pub fn monitor(&self) -> Vec<(&str, &str)> {
        hook("CLIMON2_MONITOR_LINK_CLOCK", self.monitor.as_ref())
    }

    /// What names its clock to a relay.
    pub fn relay_hook(&self) -> Vec<(&str, &str)> {
        hook("CLIMON2_RELAY_CLOCK", self.relay.as_ref())
    }

    /// [`RelayHome::start`], its relay's clock standing still with the
    /// monitors' each time it starts.
    pub fn relay(&self, model: HostModel) -> Option<RelayHome> {
        RelayHome::start_hooked(model, &self.relay_hook())
    }

    /// Lets a hub monitor of `hub` that waits to dial `waiting` relays
    /// again redial those whose link it lost on a backoff that starts at 1
    /// second or less; called once at most. In a test build, once the log
    /// shows each wait at the clock's origin (moved sooner, a wait would
    /// start from the new reading), the clock moves past the backoff's first
    /// delay but stays short of the silence that would lose the monitor's
    /// other links. Against a release archive the backoff runs out in real
    /// time.
    pub fn redial(&self, hub: &Hub, waiting: usize) {
        let Some(clock) = &self.monitor else {
            return;
        };
        let line = "test hook: redial wait kept at 0 ms on a clock standing still";
        says(&hub.home, "monitor", line, waiting);
        clock.set(PAST_FIRST_DELAY);
    }
}

/// The hook variable `name` naming `clock`'s file, if there is a clock.
fn hook<'a>(name: &'a str, clock: Option<&'a StillClock>) -> Vec<(&'a str, &'a str)> {
    let file = clock.map(|clock| clock.file().to_str().unwrap());
    file.map(|file| (name, file)).into_iter().collect()
}
