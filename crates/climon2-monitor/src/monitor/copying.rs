//! What the monitor does about sessions' clipboard copies (`clipboard-v1`,
//! #476, ADR 0023): a notice of a newer copy raises a toast, and only the
//! copy command pulls a copy, from the session's daemon, each time it
//! runs. The whole copy goes to the consumer for the user's clipboard, and
//! the notice says how any other run ended.
use super::{Event, HolderId, Monitor};
use crate::{
    clipboard::{Ended, Heard, Notice, Reach, Uncopied},
    consumer::{self, Consumer},
    machine::SessionAt,
    terminal::Presentation,
};
use climon2_embed::request::Request;
use std::time::Instant;

impl Monitor {
    /// What `id`'s client said of its copy: a notice may raise a toast,
    /// and anything else belongs to a pull.
    pub(super) fn copied(&mut self, id: &SessionAt, heard: Heard) {
        match heard {
            Heard::Notice(notice) => self.noticed(id, &notice),
            Heard::Pull(pulled) => self.clipboard.pulling(id, pulled),
        }
        self.pull();
    }

    /// A notice from `id`: its toast, if it is news, names the session and
    /// the size, never the text, and a remote session's machine apart from
    /// them (#1474).
    fn noticed(&mut self, id: &SessionAt, notice: &Notice) {
        let label = self.registry.label(id).unwrap_or_default();
        if let Some(offered) = self.clipboard.noticed(id, notice, &label) {
            let machine = id.machine.relay().map(|relay| self.remote.name(&relay));
            self.toasts
                .copied(id, machine, (offered.label, offered.hint));
        }
    }

    /// The answer to `id`'s Pull clipboard, told to the clipboard; any
    /// other presentation is none.
    pub(super) fn pulled(&mut self, id: &SessionAt, presentation: &Presentation) {
        if let Presentation::Answered(Request::PullClipboard, answer) = presentation {
            let reach = self.reach(id);
            self.clipboard.answered(id, answer.is_ok(), reach);
            self.pull();
        }
    }

    /// Whether `id` can be asked for its copy. A session's outcome is known
    /// a moment before its client ends, and its copy goes with it (#2575).
    pub(super) fn reach(&self, id: &SessionAt) -> Reach {
        if self.registry.finished(id) {
            Reach::Finished
        } else if self.registry.connected(id) {
            Reach::Connected
        } else {
            Reach::Unreachable
        }
    }

    /// Sends the Pull clipboard a run waits to send, if its session's
    /// connection is free for one.
    fn pull(&mut self) {
        if let Some(id) = self.clipboard.due() {
            self.supervisor.request(&id, Request::PullClipboard);
        }
    }

    /// The session the copy command copies from: the session list's
    /// highlighted row while it is open, else the selected session.
    fn active(&self, holder: HolderId, listing: Option<Option<SessionAt>>) -> Option<SessionAt> {
        listing.unwrap_or_else(|| self.selected_for(holder).cloned())
    }

    /// The copy command at `now`: the active session's daemon is asked
    /// for its copy, unless the monitor already knows how that would end.
    /// With no active session, nothing happens.
    pub(super) fn copy(&mut self, holder: HolderId, now: Instant, consumer: &dyn Consumer) {
        let view = consumer::view(consumer, holder);
        let Some(id) = self.active(holder, view.highlighted(&self.registry.rows())) else {
            return;
        };
        let reach = self.reach(&id);
        self.clipboard.run(&id, reach, now);
        self.pull();
        self.copy_ended(now);
    }

    /// A run of the copy command that ended since the last time says how
    /// at `now`: its whole copy goes to the consumer, which writes it and
    /// says so, and any other ending is the notice.
    pub(super) fn copy_ended(&mut self, now: Instant) {
        match self.clipboard.ended() {
            Some(Ended::Copy(bytes)) => self.events.push(Event::Clipboard(bytes)),
            Some(Ended::Said(_, said)) => self.notice.say(now, said),
            None => {}
        }
    }

    /// Why the copy command's last run that handed no copy over did not,
    /// with the notice that says so, once: for a consumer that tells the
    /// cases apart, as one that answers a request with it. `None` when no
    /// run ended so since the last call.
    pub fn uncopied(&mut self) -> Option<(Uncopied, String)> {
        self.clipboard.uncopied()
    }

    /// The number and the size, in bytes, of the newest copy `id` gave
    /// notice of: never its bytes, which only the copy command pulls.
    /// `None` while it gave notice of none.
    pub fn copy_held(&self, id: &SessionAt) -> Option<(u64, u64)> {
        self.clipboard.known(id)
    }
}
