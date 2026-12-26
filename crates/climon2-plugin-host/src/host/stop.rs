//! How a plugin's process ends (#905, items 4, 22, 23 and 30): the host
//! stops it, or kills it. Either way [`Pipes::kill`] is the last thing the
//! host does with it, once, so nothing it started is left running: a
//! [`Host`] that is dropped kills a process it has not killed yet. Its
//! standard error is read here too, for as long as the process is the
//! host's.
use super::{Event, Host, State};
use crate::{Pipes, Read, Unloaded, diagnostics::Diagnostics};
use std::time::Duration;

/// How long a stopped plugin has to exit before the host kills it and
/// everything it started (#905, item 22).
pub const STOP_WITHIN: Duration = Duration::from_secs(5);

/// The host's last message. JSON by hand: it carries nothing.
const STOP: &[u8] = b"{\"jsonrpc\":\"2.0\",\"method\":\"stop\"}\n";

/// Where a plugin's process is on its way out.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum Stage {
    #[default]
    Running,
    /// `stop` is sent and standard input closed. The host acts on nothing
    /// the plugin writes now, and kills it at this time.
    Stopping { kill_at: Duration },
    /// Killed, and everything it started with it. A turn has yet to tell
    /// the host's caller what that ended.
    Killed,
    /// Killed, and nothing more will come of it.
    Ended,
}

/// What a [`Host`] holds of its plugin's process, beside the contract.
#[derive(Debug, Default)]
pub(super) struct Life {
    stage: Stage,
    diagnostics: Diagnostics,
    /// When the plugin acknowledged `start`.
    pub(super) loaded_at: Option<Duration>,
}

impl<P: Pipes> Host<P> {
    /// Stops the plugin at the time `now`: sends `stop`, closes its
    /// standard input and gives it [`STOP_WITHIN`] to exit. From here the
    /// host acts on nothing the plugin writes, and answers nothing it
    /// asked. The turns that follow kill it once it has exited or the time
    /// is up. A plugin already stopped or ended is left as it is.
    pub fn stop(&mut self, now: Duration) {
        self.now = now;
        if self.halt() {
            self.wind_down();
        }
    }

    /// Kills the plugin and everything it started, at once and with no
    /// warning, wherever the host is with it. The events that ends, such
    /// as an open prompt's, come from the next [`Host::turn`].
    pub fn kill(&mut self) {
        self.halt();
        self.finish();
    }

    /// Whether the plugin's process has been killed and a turn since has
    /// given every event it owed. Until then the host's loop keeps calling
    /// [`Host::turn`], whatever [`Host::state`] says and however the
    /// process ended.
    pub fn finished(&self) -> bool {
        self.life.stage == Stage::Ended
    }

    /// Whether the plugin's process has been killed.
    fn killed(&self) -> bool {
        matches!(self.life.stage, Stage::Killed | Stage::Ended)
    }

    /// How many more bytes of the plugin's standard error may be kept.
    pub(crate) fn diagnostics_left(&self) -> usize {
        self.life.diagnostics.left()
    }

    /// Lets the plugin's process have only `left` bytes of its standard
    /// error kept: what the process before it left.
    pub(crate) fn allow_diagnostics(&mut self, left: usize) {
        self.life.diagnostics = Diagnostics::allowing(left);
    }

    /// When the plugin acknowledged `start`, if it has: its good start.
    pub fn loaded_at(&self) -> Option<Duration> {
        self.life.loaded_at
    }

    /// Marks a plugin the host still talked to as stopped by its host.
    /// One that ended for a reason of its own keeps that reason.
    fn halt(&mut self) -> bool {
        let talking = !self.ended();
        if talking {
            self.state = State::Stopped;
        }
        talking
    }

    /// The host does not go on with the plugin: it is stopped as any
    /// other is, and stays `Not loaded` for `refusal`.
    pub(super) fn refuse(&mut self, refusal: Unloaded) {
        self.state = State::NotLoaded(refusal);
        self.wind_down();
    }

    /// A plugin that no longer takes input has gone, and is killed at
    /// once with whatever it left behind.
    fn wind_down(&mut self) {
        if self.pipes.write(STOP).is_err() {
            return self.finish();
        }
        self.pipes.close();
        let kill_at = self.now + STOP_WITHIN;
        self.life.stage = Stage::Stopping { kill_at };
    }

    /// The part of a turn that is about the process, not the contract:
    /// its diagnostics, and the wait after `stop`. It is the last part, so
    /// a turn that comes to it with the process killed has told its caller
    /// everything.
    pub(super) fn wait(&mut self, events: &mut Vec<Event>) {
        self.listen();
        if let Stage::Stopping { kill_at } = self.life.stage {
            self.stopping(kill_at);
        }
        let lines = self.life.diagnostics.take();
        events.extend(lines.into_iter().map(Event::Diagnostic));
        if self.killed() {
            self.life.stage = Stage::Ended;
        }
    }

    /// What a stopping plugin writes is taken off its pipe and dropped
    /// unread, so only the closing of its output is seen.
    fn stopping(&mut self, kill_at: Duration) {
        let exited = self.pipes.read() == Read::Closed;
        if exited || self.now >= kill_at {
            self.finish();
        }
    }

    /// Takes what the plugin's standard error holds, while the process is
    /// the host's.
    fn listen(&mut self) {
        if self.killed() {
            return;
        }
        if let Read::Bytes(bytes) = self.pipes.diagnostics() {
            self.life.diagnostics.push(&bytes);
        }
    }

    /// Kills the plugin and everything it started, once, after a last look
    /// at its standard error.
    pub(super) fn finish(&mut self) {
        if self.killed() {
            return;
        }
        self.listen();
        self.life.diagnostics.end_line();
        self.life.stage = Stage::Killed;
        self.pipes.kill();
    }
}

/// A host that goes away takes its plugin with it: a process not yet
/// killed is killed now, with everything it started.
impl<P: Pipes> Drop for Host<P> {
    fn drop(&mut self) {
        self.finish();
    }
}
