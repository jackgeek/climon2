//! The pure control state machine of one session.
//!
//! It owns the lifecycle, the attachments, the controller and its hand-back
//! recency order, the passive monitor connections that may inherit control,
//! the control period, the restoration and readiness, the controller's
//! desired application focus, each attachment's latest host size, the
//! applied session geometry, the end of input admission and the shutdown
//! sequence, and it authorizes requests against them. It performs no I/O:
//! each method takes one event and returns the effects the daemon loop must
//! perform, in order. A monitor's Yield and Retake of a session it stops and
//! starts showing (ADR 0019) are transitions of it too.
//!
//! Call protocol for one loop iteration:
//!
//! 1. Feed every event received this iteration to its method, in acceptance
//!    order, and perform the effects each returns. Every attach, takeover,
//!    hand-back and promotion is granted at once: its [`Effect::Grant`] names
//!    the new authority. [`Control::resize`] only records a pending size.
//! 2. Call [`Control::apply_pending`] exactly once, before reading the PTY and
//!    before any snapshot for a grant. It applies the controller's latest size
//!    at most once and replaces at most one restoration.
//! 3. Report each restoration whose every byte was sent with
//!    [`Control::restored`].
//! 4. Restore a ready controller that fell behind the session's output, and
//!    caught up, with [`Control::redraw`].
//! 5. Admit an attachment's application input only as [`Control::authorize`]
//!    allows.

mod attachments;
mod authority;
mod open;
mod shutdown;
mod sizes;
mod succession;
mod yielding;

use attachments::{Attachment, Attachments, Departure};
pub use attachments::{Needs, Target};
pub use authority::{Authority, Authorized, Period, Restoration};
use authority::{Controlling, Fresh, Issued};
use climon2_core::{
    lifetime::Lifetime,
    protocol::TerminalSize,
    wire::{GrantReason, OperationalCode},
};
use open::{Open, acquire, begin_shutdown, command_exited, initial_deadline};
use shutdown::Shutdown;
pub use shutdown::{CleanupResult, CommandEnd, SessionEnd};
use sizes::Sizes;
pub use sizes::geometry;
use succession::{Registrations, depart};

/// Identifies one daemon connection: an attachment, a passive monitor
/// connection, a probe or a kill requester.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct ConnectionId(pub u64);

/// An accepted Acquire: whether control changed hands, and the authority
/// the requester holds.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Acquisition {
    pub changed: bool,
    pub authority: Authority,
}

/// An accepted Retake: granted, with the authority the requester holds, or
/// declined with nothing changed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Retaken {
    Granted(Authority),
    Declined,
}

/// Work the daemon loop performs for the state machine, in the order given.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Effect {
    /// An attachment was admitted: answer its Open.
    Admit { conn: ConnectionId },
    /// A passive monitor connection became an attachment, by its Acquire or
    /// a promotion: its output is canonical from its grant, which follows.
    Convert { conn: ConnectionId },
    /// `conn` controls under `authority`, a new period and its first
    /// restoration, for `reason`: report the grant, then, once the pending
    /// size is applied, snapshot for a host of size `host` (a canonical
    /// attachment's is the session geometry) and send the restoration.
    Grant {
        conn: ConnectionId,
        authority: Authority,
        host: TerminalSize,
        reason: GrantReason,
    },
    /// The size the controller's restoration is serialized for changed,
    /// before readiness or, for a canonical controller, at a new session
    /// geometry, or the controller fell behind the session's output and is
    /// redrawn: its current restoration ends now, and `authority` replaces
    /// it within the same period, snapshotted for a host of size `host`.
    Restore {
        conn: ConnectionId,
        authority: Authority,
        host: TerminalSize,
    },
    /// The controller confirmed readiness for its current restoration.
    EnableInput { conn: ConnectionId },
    /// Admission ended: drop this attachment's unwritten input.
    DiscardPendingInput { conn: ConnectionId },
    /// This attachment leaves on purpose: its unwritten input stays, ahead of
    /// any later controller's (#2251).
    LeavePendingInput { conn: ConnectionId },
    /// Admission ended: once the input that stays is written, close an
    /// application paste it leaves open.
    ClosePaste,
    /// End this attachment's presentation: commit its release bytes.
    Release { conn: ConnectionId },
    /// A takeover ended this attachment's control: report the revocation;
    /// send no further session output to this attachment.
    Revoke { conn: ConnectionId },
    /// Close this attachment; it has already been treated as lost.
    Disconnect { conn: ConnectionId },
    /// Resize the PTY and the virtual terminal to this session geometry.
    ResizeSession { size: TerminalSize },
    /// The ready controller's host size changed (its presentation mode may change).
    ResizeHost {
        conn: ConnectionId,
        host: TerminalSize,
    },
    /// Hang up the PTY and start the bounded shutdown.
    BeginShutdown,
    /// Remove metadata and the socket, keeping connections open; then report
    /// [`Control::cleanup_finished`] or [`Control::authoritative_failure`].
    Cleanup,
    /// The session ended: this attachment's control ends with it.
    EndAttachment { conn: ConnectionId },
    /// Answer a kill requester with how the session ended.
    ConfirmKill { conn: ConnectionId, end: SessionEnd },
    /// Flush connections under the shared short deadline, then exit.
    Finish,
}

/// The `lifecycle` value of the hello `state` object.
pub use climon2_core::hello::Lifecycle;

/// One consistent point-in-time view for the hello `state` object.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct State {
    pub lifecycle: Lifecycle,
    pub attachments: usize,
    pub controlled: bool,
}

/// Session-wide state outside the stage that grants draw on: the authority
/// issued last and the applied sizes, whose session geometry every grant of
/// a canonical attachment keeps.
struct Grants {
    issued: Issued,
    sizes: Sizes,
}

impl State {
    fn new(lifecycle: Lifecycle, attachments: usize) -> Self {
        Self {
            lifecycle,
            attachments,
            controlled: attachments > 0,
        }
    }
}

enum Stage {
    Open(Open),
    Terminating(Shutdown),
}

fn attached(stage: &mut Stage) -> Option<&mut Attachments> {
    match stage {
        Stage::Open(Open::Attached(attachments)) => Some(attachments),
        _ => None,
    }
}

pub struct Control {
    stage: Stage,
    grants: Grants,
    registrations: Registrations,
    lifetime: Lifetime,
    /// Who yielded control of the session last (#1913).
    yielder: yielding::Yielder,
}

impl Control {
    /// A new session whose PTY has the session geometry for `initial`.
    pub fn new(initial: TerminalSize, lifetime: Lifetime) -> Self {
        let host = initial.initial();
        let sizes = Sizes {
            host,
            session: geometry(host),
        };
        Self {
            stage: Stage::Open(Open::unattached(lifetime)),
            grants: Grants {
                issued: Issued::default(),
                sizes,
            },
            registrations: Registrations::default(),
            lifetime,
            yielder: yielding::Yielder::default(),
        }
    }

    /// Test hooks only: the session starts as if `last` were the control
    /// period and restoration issued last, to bring them near exhaustion.
    #[cfg(any(test, feature = "test-hooks"))]
    pub fn issued_after(mut self, last: Authority) -> Self {
        self.grants.issued = Issued {
            period: last.period,
            restoration: last.restoration,
        };
        self
    }

    /// The applied session geometry: the PTY and virtual terminal size.
    pub fn session_size(&self) -> TerminalSize {
        self.grants.sizes.session
    }

    /// Whether the session's termination is committed.
    pub fn terminating(&self) -> bool {
        matches!(self.stage, Stage::Terminating(_))
    }

    pub fn snapshot(&self) -> State {
        match &self.stage {
            Stage::Open(open) => open.snapshot(),
            Stage::Terminating(shutdown) => State::new(Lifecycle::Terminating, shutdown.count()),
        }
    }

    /// Whether `conn` is the controller and has confirmed readiness for its
    /// current restoration. While a redraw catches it up it has not, though
    /// its input is still admitted ([`Control::authorize`]).
    pub fn admits_input(&self, conn: ConnectionId) -> bool {
        match &self.stage {
            Stage::Open(Open::Attached(attachments)) => attachments.controller.admits(conn),
            _ => false,
        }
    }

    /// The control `conn` holds, or why it holds none: membership,
    /// termination and control come first.
    fn controlling(&self, conn: ConnectionId) -> Result<Controlling, OperationalCode> {
        match &self.stage {
            Stage::Open(Open::Attached(attachments)) => attachments.controlling(conn),
            Stage::Open(_) => Err(OperationalCode::NotAttached),
            Stage::Terminating(shutdown) => Err(shutdown.refusal(conn)),
        }
    }

    /// The control a request from `conn` under `requested` authority has,
    /// or why it has none: `not_attached`, `session_terminating`,
    /// `not_controller`, `stale_period`, `stale_restoration`, then
    /// `not_ready` when the current restoration does not meet `needs`.
    pub fn authorize(
        &self,
        conn: ConnectionId,
        requested: Authority,
        needs: Needs,
    ) -> Result<Authorized, OperationalCode> {
        self.controlling(conn)?.authorize(requested, needs)
    }

    /// An attach request: admitted and granted at once, or refused without
    /// effects because the session is terminating (`session_terminating`)
    /// or no new control period and restoration can be issued
    /// (`resource_limit`). Each connection attaches at most once.
    pub fn attach(
        &mut self,
        conn: ConnectionId,
        size: TerminalSize,
    ) -> Result<Vec<Effect>, OperationalCode> {
        let attachment = Attachment {
            conn,
            host: size.initial(),
            target: Target::Host,
        };
        let Stage::Open(open) = &mut self.stage else {
            return Err(OperationalCode::SessionTerminating);
        };
        let fresh = (self.grants.issued.next_grant()).ok_or(OperationalCode::ResourceLimit)?;
        Ok(open.attach(attachment, fresh, &mut self.grants))
    }

    /// A passive monitor connection registered: never an attachment, nor
    /// in control, until its Acquire or a promotion.
    pub fn register(&mut self, conn: ConnectionId) {
        self.registrations.register(conn);
    }

    /// Acquire: a non-controlling attachment takes control at once, and so
    /// does a passive monitor connection, which becomes an attachment; the
    /// controller's own changes nothing. Committed termination refuses it,
    /// and so does the lack of a new period for anyone but the controller.
    /// Its outcome, then its effects.
    pub fn acquire(
        &mut self,
        conn: ConnectionId,
    ) -> (Result<Acquisition, OperationalCode>, Vec<Effect>) {
        if let Stage::Terminating(_) = self.stage {
            return (Err(OperationalCode::SessionTerminating), Vec::new());
        }
        match self.take(conn) {
            Ok(effects) => (self.acquisition(conn, &effects), effects),
            Err(code) => (Err(code), Vec::new()),
        }
    }

    /// The effects of `conn` taking control: none for the controller, and
    /// otherwise a grant under a fresh authority, unless none can be issued.
    fn take(&mut self, conn: ConnectionId) -> Result<Vec<Effect>, OperationalCode> {
        if self.controlling(conn).is_ok() {
            return Ok(Vec::new());
        }
        let fresh = (self.grants.issued.next_grant()).ok_or(OperationalCode::ResourceLimit)?;
        Ok(self
            .open(|open, grants, registrations| acquire(open, conn, fresh, grants, registrations)))
    }

    /// The authority `conn` holds after its Acquire, and whether it changed.
    fn acquisition(
        &self,
        conn: ConnectionId,
        effects: &[Effect],
    ) -> Result<Acquisition, OperationalCode> {
        self.controlling(conn).map(|controlling| Acquisition {
            changed: !effects.is_empty(),
            authority: controlling.authority,
        })
    }

    /// Yield: the attachment `conn` becomes a passive monitor connection
    /// again, the newest. Control it held is handed back to the most
    /// recently controlling remaining attachment and nobody is promoted:
    /// with no attachment left the session runs on with no controller,
    /// ordinary or kept. A connection that is no attachment yields nothing.
    /// Committed termination refuses it. Whether anything changed, then
    /// the effects.
    pub fn yield_control(
        &mut self,
        conn: ConnectionId,
    ) -> (Result<bool, OperationalCode>, Vec<Effect>) {
        if self.terminating() {
            return (Err(OperationalCode::SessionTerminating), Vec::new());
        }
        let controlling = self.controlling(conn).ok();
        let yielded = self.open(|open, grants, registrations| {
            yielding::yield_control(open, conn, grants, registrations)
        });
        if yielded.is_some() {
            let period = controlling.map(|controlling| controlling.authority.period);
            self.yielder.yielded(conn, period);
        }
        (Ok(yielded.is_some()), yielded.unwrap_or_default())
    }

    /// The session is ending: the connection its last screen goes to, and
    /// the authority that screen is sent under, once (#1913). Only the
    /// connection that yielded control last receives it, and only while
    /// nobody has controlled the session since and it is still connected
    /// as a passive monitor connection. The authority is a new restoration
    /// of the period it yielded. It admits nothing: the connection stays
    /// passive, with no control, no attachment and no input. `settled`
    /// says that no synchronized update is pending: a screen in the
    /// middle of one is never sent.
    pub fn last_screen(&mut self, settled: bool) -> Option<(ConnectionId, Authority)> {
        let (issued, registrations) = (&mut self.grants.issued, &self.registrations);
        self.yielder.last_screen(issued, registrations, settled)
    }

    /// Retake: the passive monitor connection `conn` takes back the control
    /// it yielded in `period`, at once and as its Acquire would, but only
    /// while nobody controls the session and no control period has started
    /// since `period`; otherwise it is declined and nothing changes.
    /// Committed termination refuses it, and so does the lack of a new
    /// period for a Retake that would be granted. Its outcome, then its
    /// effects.
    pub fn retake(
        &mut self,
        conn: ConnectionId,
        period: Period,
    ) -> (Result<Retaken, OperationalCode>, Vec<Effect>) {
        match self.retakes(period) {
            Ok(Some(fresh)) => {
                let effects = self.open(|open, grants, registrations| {
                    yielding::retake(open, conn, fresh, grants, registrations)
                });
                (Ok(self.retaken(conn)), effects)
            }
            Ok(None) => (Ok(Retaken::Declined), Vec::new()),
            Err(code) => (Err(code), Vec::new()),
        }
    }

    /// The authority a Retake naming `period` would be granted under, or
    /// `None` when it is declined.
    fn retakes(&self, period: Period) -> Result<Option<Fresh>, OperationalCode> {
        let Stage::Open(open) = &self.stage else {
            return Err(OperationalCode::SessionTerminating);
        };
        if !yielding::unclaimed(open, self.grants.issued, period) {
            return Ok(None);
        }
        let fresh = self.grants.issued.next_grant();
        fresh.map(Some).ok_or(OperationalCode::ResourceLimit)
    }

    /// What `conn`'s Retake came to, once its transition ran.
    fn retaken(&self, conn: ConnectionId) -> Retaken {
        (self.controlling(conn)).map_or(Retaken::Declined, |controlling| {
            Retaken::Granted(controlling.authority)
        })
    }

    /// Every byte of the restoration of `authority` was sent to `conn`.
    pub fn restored(&mut self, conn: ConnectionId, authority: Authority) {
        if let Some(attachments) = attached(&mut self.stage) {
            attachments.controller.restored(conn, authority);
        }
    }

    /// Readiness for `restoration`, which must be the controller's current,
    /// complete restoration.
    pub fn ready(&mut self, conn: ConnectionId, restoration: Restoration) -> Vec<Effect> {
        attached(&mut self.stage)
            .map(|attachments| attachments.controller.ready(conn, restoration))
            .unwrap_or_default()
    }

    /// Records the controller's desired application focus for its period;
    /// true when it changed, from unknown too.
    pub fn focus(&mut self, conn: ConnectionId, focused: bool) -> bool {
        attached(&mut self.stage)
            .is_some_and(|attachments| attachments.controller.focus(conn, focused))
    }

    /// The current controller's desired application focus, once known in
    /// its period.
    pub fn desired_focus(&self) -> Option<bool> {
        match &self.stage {
            Stage::Open(Open::Attached(attachments)) => attachments.controller.desired_focus(),
            _ => None,
        }
    }

    /// Records the controller's latest reported viewing for its period;
    /// true when it changed.
    pub fn set_viewing(&mut self, conn: ConnectionId, viewing: bool) -> bool {
        attached(&mut self.stage)
            .is_some_and(|attachments| attachments.controller.set_viewing(conn, viewing))
    }

    /// Whether the current controller's latest reported viewing is true.
    pub fn viewing(&self) -> bool {
        matches!(
            &self.stage,
            Stage::Open(Open::Attached(attachments)) if attachments.controller.viewing()
        )
    }

    /// Records a pending host size; [`Control::apply_pending`] applies it.
    /// A size that would need a new restoration when none can be issued is
    /// refused (`resource_limit`) and not recorded.
    pub fn resize(
        &mut self,
        conn: ConnectionId,
        size: TerminalSize,
    ) -> Result<(), OperationalCode> {
        let issued = self.grants.issued;
        if let (Some(host), Some(attachments)) = (size.resize(), attached(&mut self.stage)) {
            attachments.resize(conn, host, issued)?;
        }
        Ok(())
    }

    /// An attachment's accepted Leave while the session is open.
    fn detach(&mut self, conn: ConnectionId) -> Vec<Effect> {
        let lifetime = self.lifetime;
        self.open(|open, grants, registrations| {
            depart(
                lifetime,
                open,
                conn,
                Departure::Detach,
                grants,
                registrations,
            )
        })
    }

    /// An accepted departure: a passive monitor connection's registration
    /// ends, and an attachment's departure is a detach, which a terminating
    /// session accepts too, releasing a presentation the attachment still
    /// has.
    pub fn leave(&mut self, conn: ConnectionId) -> Vec<Effect> {
        self.unregister(conn);
        match &mut self.stage {
            Stage::Terminating(shutdown) => shutdown.leave(conn),
            Stage::Open(_) => self.detach(conn),
        }
    }

    /// The connection closed or failed without an accepted detach.
    pub fn lost(&mut self, conn: ConnectionId) -> Vec<Effect> {
        self.unregister(conn);
        if let Stage::Terminating(shutdown) = &mut self.stage {
            shutdown.lost(conn);
        }
        let lifetime = self.lifetime;
        self.open(|open, grants, registrations| {
            depart(lifetime, open, conn, Departure::Lost, grants, registrations)
        })
    }

    /// A departing connection is removed before any succession.
    fn unregister(&mut self, conn: ConnectionId) {
        self.registrations.remove(conn);
    }

    pub fn kill(&mut self, conn: ConnectionId) -> Vec<Effect> {
        match &mut self.stage {
            Stage::Terminating(shutdown) => shutdown.kill(conn),
            Stage::Open(_) => self.open(|open, _, _| begin_shutdown(open, vec![conn])),
        }
    }

    pub fn initial_deadline(&mut self) -> Vec<Effect> {
        self.open(|open, _, _| initial_deadline(open))
    }

    /// The restoration deadline of `authority` expired.
    pub fn restore_deadline(&mut self, conn: ConnectionId, authority: Authority) -> Vec<Effect> {
        let restoring = attached(&mut self.stage)
            .is_some_and(|attachments| attachments.controller.restoring(conn, authority));
        if !restoring {
            return Vec::new();
        }
        self.fail(conn)
    }

    /// The controller `conn`, ready, fell behind the session's output and
    /// has caught up: a new restoration within its period, or its loss when
    /// none can be issued.
    pub fn redraw(&mut self, conn: ConnectionId) -> Vec<Effect> {
        if !self.admits_input(conn) {
            return Vec::new();
        }
        if !self.grants.issued.can_restore() {
            return self.fail(conn);
        }
        attached(&mut self.stage)
            .map(|attachments| attachments.controller.redraw(&mut self.grants.issued))
            .unwrap_or_default()
    }

    /// Closes `conn`, which counts as lost.
    fn fail(&mut self, conn: ConnectionId) -> Vec<Effect> {
        [vec![Effect::Disconnect { conn }], self.lost(conn)].concat()
    }

    /// The command ended, as the daemon learned it. After a natural exit,
    /// report it once the output drained.
    pub fn command_exited(&mut self, command: CommandEnd) -> Vec<Effect> {
        match &mut self.stage {
            Stage::Terminating(shutdown) => shutdown.command_exited(command),
            Stage::Open(_) => self.open(|open, _, _| command_exited(open, command)),
        }
    }

    pub fn cleanup_finished(&mut self) -> Vec<Effect> {
        match &mut self.stage {
            Stage::Terminating(shutdown) => shutdown.cleanup_finished(),
            Stage::Open(_) => Vec::new(),
        }
    }

    /// A PTY, command or cleanup failure (section 1.18).
    pub fn authoritative_failure(&mut self) -> Vec<Effect> {
        match &mut self.stage {
            Stage::Terminating(shutdown) => shutdown.authoritative_failure(),
            Stage::Open(_) => self.open(|open, _, _| begin_shutdown(open, Vec::new())),
        }
    }

    /// Applies the controller's latest pending size once, then replaces a
    /// restoration that size invalidated.
    pub fn apply_pending(&mut self) -> Vec<Effect> {
        let Some(attachments) = attached(&mut self.stage) else {
            return Vec::new();
        };
        let applied = self.grants.sizes.apply(attachments.controller.host());
        let resized = applied.is_some();
        let mut effects = applied.unwrap_or_default();
        effects.extend(
            attachments
                .controller
                .settle(resized, &mut self.grants.issued),
        );
        effects
    }

    /// Runs a transition of an open session and returns what it came to,
    /// its effects as a rule; a terminating session ignores it.
    fn open<T: Default>(
        &mut self,
        transition: impl FnOnce(Open, &mut Grants, &mut Registrations) -> (Stage, T),
    ) -> T {
        let (stage, outcome) = match std::mem::replace(&mut self.stage, Stage::Open(Open::Starting))
        {
            Stage::Open(open) => transition(open, &mut self.grants, &mut self.registrations),
            terminating => (terminating, T::default()),
        };
        self.stage = stage;
        outcome
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use support::*;

    /// What the tests of the control state machine share, whichever of its
    /// modules holds them.
    pub(super) mod support {
        pub(in crate::control) use crate::control::Effect::*;
        pub(in crate::control) use crate::control::Lifecycle::*;
        pub(in crate::control) use crate::control::attachments::Phase;
        use crate::control::*;
        pub(in crate::control) use climon2_core::wire::CommandResult;
        pub(in crate::control) use climon2_core::wire::GrantReason::{
            self, Acquire, Attach, HandBack, Retake, Successor,
        };

        pub(in crate::control) const A: ConnectionId = ConnectionId(1);
        pub(in crate::control) const B: ConnectionId = ConnectionId(2);
        pub(in crate::control) const C: ConnectionId = ConnectionId(3);
        pub(in crate::control) const K: ConnectionId = ConnectionId(10);
        pub(in crate::control) const K2: ConnectionId = ConnectionId(11);
        /// Passive monitor connections.
        pub(in crate::control) const M: ConnectionId = ConnectionId(20);
        pub(in crate::control) const N: ConnectionId = ConnectionId(21);
        pub(in crate::control) const NONE: [Effect; 0] = [];

        pub(in crate::control) fn size(cols: u16, rows: u16) -> TerminalSize {
            TerminalSize { cols, rows }
        }

        pub(in crate::control) fn ordinary(initial: TerminalSize) -> Control {
            Control::new(initial, Lifetime::Ordinary)
        }

        pub(in crate::control) fn host() -> TerminalSize {
            size(80, 24)
        }

        pub(in crate::control) fn state(
            lifecycle: Lifecycle,
            attachments: usize,
            controlled: bool,
        ) -> State {
            State {
                lifecycle,
                attachments,
                controlled,
            }
        }

        pub(in crate::control) fn authority(period: u64, restoration: u64) -> Authority {
            Authority {
                period: Period(period),
                restoration: Restoration(restoration),
            }
        }

        pub(in crate::control) fn grant(
            conn: ConnectionId,
            (period, restoration): (u64, u64),
            host: TerminalSize,
            reason: GrantReason,
        ) -> Effect {
            Grant {
                conn,
                authority: authority(period, restoration),
                host,
                reason,
            }
        }

        pub(in crate::control) fn controlling(
            period: u64,
            restoration: u64,
            phase: Phase,
        ) -> Result<Controlling, OperationalCode> {
            Ok(Controlling {
                authority: authority(period, restoration),
                phase,
                open_since: None,
            })
        }

        pub(in crate::control) const RESTORING: Phase = Phase::Restoring { complete: false };
        pub(in crate::control) const RESTORED: Phase = Phase::Restoring { complete: true };

        pub(in crate::control) fn exit(code: u32) -> CommandEnd {
            CommandEnd::Confirmed(CommandResult::Exit { code })
        }

        pub(in crate::control) fn signal(number: u32) -> CommandEnd {
            let number = std::num::NonZeroU32::new(number).unwrap();
            CommandEnd::Confirmed(CommandResult::Signal { number, name: None })
        }

        /// A session that ended with `command` and cleaned up.
        pub(in crate::control) fn ended(command: CommandEnd) -> SessionEnd {
            SessionEnd {
                command,
                cleanup: CleanupResult::Complete,
            }
        }

        /// The largest counter value; none follows it.
        pub(in crate::control) const LAST: u64 = u64::MAX;

        /// An ordinary 80x24 session whose last issued control period and
        /// restoration are `period` and `restoration`, as the test hook makes it.
        pub(in crate::control) fn issued(period: u64, restoration: u64) -> Control {
            ordinary(host()).issued_after(authority(period, restoration))
        }

        /// A ready controller's loss, takeover or termination: its admission
        /// ends.
        pub(in crate::control) fn ended_admission(conn: ConnectionId) -> [Effect; 2] {
            [DiscardPendingInput { conn }, ClosePaste]
        }

        pub(in crate::control) fn confirmed(conn: ConnectionId, end: SessionEnd) -> Effect {
            ConfirmKill { conn, end }
        }

        pub(in crate::control) fn granted(effects: Vec<Effect>) -> Authority {
            match effects.last() {
                Some(Grant { authority, .. }) => *authority,
                other => panic!("expected a grant, got {other:?}"),
            }
        }

        /// Completes the restoration of `authority` and confirms readiness.
        pub(in crate::control) fn restore(
            control: &mut Control,
            conn: ConnectionId,
            authority: Authority,
        ) {
            control.restored(conn, authority);
            assert_eq!(
                control.ready(conn, authority.restoration),
                [EnableInput { conn }]
            );
        }

        /// Attaches each connection in turn at 80x24 and lets it confirm readiness.
        pub(in crate::control) fn session(conns: &[ConnectionId]) -> Control {
            with_attachments(ordinary(host()), conns)
        }

        pub(in crate::control) fn with_attachments(
            mut control: Control,
            conns: &[ConnectionId],
        ) -> Control {
            for conn in conns {
                let authority = granted(control.attach(*conn, host()).unwrap());
                control.apply_pending();
                restore(&mut control, *conn, authority);
            }
            control
        }

        /// The effects of a ready controller's deliberate detach, before
        /// succession.
        pub(in crate::control) fn detached(conn: ConnectionId) -> [Effect; 3] {
            [LeavePendingInput { conn }, ClosePaste, Release { conn }]
        }
    }

    #[test]
    fn a_new_session_is_starting_without_attachments() {
        let control = ordinary(size(100, 30));
        assert_eq!(control.snapshot(), state(Starting, 0, false));
        assert_eq!(control.session_size(), size(100, 30));
        assert_eq!(control.controlling(A), Err(OperationalCode::NotAttached));
    }

    #[test]
    fn control_tells_absent_other_and_controlling_attachments_apart() {
        let mut control = session(&[A, B]);
        assert_eq!(control.controlling(A), Err(OperationalCode::NotController));
        assert_eq!(control.controlling(B), controlling(2, 2, Phase::Ready));
        assert_eq!(control.controlling(C), Err(OperationalCode::NotAttached));
        control.detach(A);
        control.detach(B);
        assert_eq!(control.controlling(A), Err(OperationalCode::NotAttached));
        assert_eq!(control.controlling(B), Err(OperationalCode::NotAttached));
    }
}
