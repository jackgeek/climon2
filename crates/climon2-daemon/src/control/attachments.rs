use super::{
    Authority, ConnectionId, Controlling, Effect, Fresh, Grants, Issued, Open, geometry,
    shutdown::Members,
};
use climon2_core::{
    protocol::TerminalSize,
    wire::{GrantReason, OperationalCode},
};
use std::{iter, mem};

/// One accepted attachment and its latest valid host size.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Attachment {
    pub conn: ConnectionId,
    pub host: TerminalSize,
    pub target: Target,
}

/// What an attachment's output is presented for.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Target {
    /// Its host: an interactive attachment's.
    Host,
    /// A fresh terminal of the session geometry, which each of its grants
    /// keeps: a monitor-mode attachment's canonical presentation.
    Canonical,
}

impl Attachment {
    /// As a grant finds it: a canonical attachment's host is the session
    /// geometry, so its grant resizes nothing.
    fn granted_at(self, session: TerminalSize) -> Self {
        match self.target {
            Target::Canonical => Self {
                host: session,
                ..self
            },
            Target::Host => self,
        }
    }

    /// The size its restorations are serialized for: its host, or for a
    /// canonical attachment the session geometry its host gives.
    fn restoration_size(&self) -> TerminalSize {
        match self.target {
            Target::Canonical => geometry(self.host),
            Target::Host => self.host,
        }
    }
}

/// What a request needs of its connection's control beyond current
/// authority.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Needs {
    /// Control, even before readiness: Resize.
    Control,
    /// A complete restoration: Ready.
    Restored,
    /// Readiness: Input and Focus.
    Readiness,
}

impl Needs {
    pub(super) fn met(self, phase: Phase) -> bool {
        match (self, phase) {
            (Self::Control, _) | (_, Phase::Ready) => true,
            (Self::Restored, Phase::Restoring { complete }) => complete,
            _ => false,
        }
    }
}

/// What the controller's current restoration awaits.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Phase {
    /// Its bytes are being sent; `complete` once every one of them was.
    Restoring { complete: bool },
    /// Its host changed before readiness: the next apply step replaces it
    /// within the same period.
    Replacing,
    /// Readiness confirmed: application input is admitted.
    Ready,
}

pub(super) struct Controller {
    attachment: Attachment,
    authority: Authority,
    /// The size its current restoration is serialized for.
    restored_for: TerminalSize,
    phase: Phase,
    /// While a redraw catches a controller up that fell behind: the
    /// restoration it was ready under. Input stays admitted meanwhile.
    open_since: Option<super::Restoration>,
    /// The desired application focus in this control period, once known.
    focus: Option<bool>,
    /// The latest viewing this control period reported; a new period, of
    /// a grant, a takeover or a hand-back, starts not viewing.
    viewing: bool,
}

impl Controller {
    /// Grants control at once under a new period and its first restoration.
    fn granted(
        attachment: Attachment,
        reason: GrantReason,
        fresh: Fresh,
        grants: &mut Grants,
    ) -> (Self, Effect) {
        let attachment = attachment.granted_at(grants.sizes.session);
        let authority = grants.issued.grant(fresh);
        let restored_for = attachment.restoration_size();
        let grant = Effect::Grant {
            conn: attachment.conn,
            authority,
            host: restored_for,
            reason,
        };
        let controller = Self {
            attachment,
            authority,
            restored_for,
            phase: Phase::Restoring { complete: false },
            open_since: None,
            focus: None,
            viewing: false,
        };
        (controller, grant)
    }

    fn conn(&self) -> ConnectionId {
        self.attachment.conn
    }

    fn controlling(&self) -> Controlling {
        Controlling {
            authority: self.authority,
            phase: self.phase,
            open_since: self.open_since,
        }
    }

    pub fn admits(&self, conn: ConnectionId) -> bool {
        self.conn() == conn && Needs::Readiness.met(self.phase)
    }

    /// Whether `conn` controls under `authority` and has not confirmed
    /// readiness for it.
    pub fn restoring(&self, conn: ConnectionId, authority: Authority) -> bool {
        self.conn() == conn
            && self.authority == authority
            && matches!(self.phase, Phase::Restoring { .. })
    }

    /// Every byte of the restoration of `authority` was sent.
    pub fn restored(&mut self, conn: ConnectionId, authority: Authority) {
        if self.restoring(conn, authority) {
            self.phase = Phase::Restoring { complete: true };
        }
    }

    /// Readiness needs the complete current restoration.
    pub fn ready(&mut self, conn: ConnectionId, restoration: super::Restoration) -> Vec<Effect> {
        let complete = Phase::Restoring { complete: true };
        if self.conn() != conn
            || self.authority.restoration != restoration
            || self.phase != complete
        {
            return Vec::new();
        }
        self.phase = Phase::Ready;
        self.open_since = None;
        vec![Effect::EnableInput { conn }]
    }

    /// A new restoration of the ready controller, which fell behind the
    /// session's output, within its period: what it sends under the one it
    /// has is accepted until it is ready again.
    pub fn redraw(&mut self, issued: &mut Issued) -> Vec<Effect> {
        self.open_since = Some(self.authority.restoration);
        self.replace(issued)
    }

    /// Records the desired application focus; true when it changed, from
    /// unknown too.
    pub fn focus(&mut self, conn: ConnectionId, focused: bool) -> bool {
        let changed = self.conn() == conn && self.focus != Some(focused);
        if changed {
            self.focus = Some(focused);
        }
        changed
    }

    pub fn desired_focus(&self) -> Option<bool> {
        self.focus
    }

    /// Records the latest reported viewing; true when it changed.
    pub fn set_viewing(&mut self, conn: ConnectionId, viewing: bool) -> bool {
        let changed = self.conn() == conn && self.viewing != viewing;
        if changed {
            self.viewing = viewing;
        }
        changed
    }

    pub fn viewing(&self) -> bool {
        self.viewing
    }

    pub fn host(&self) -> TerminalSize {
        self.attachment.host
    }

    /// Replaces a restoration whose host changed, or reports a ready
    /// controller's new host size.
    pub fn settle(&mut self, resized: bool, issued: &mut Issued) -> Vec<Effect> {
        match self.phase {
            Phase::Replacing => self.replace(issued),
            Phase::Ready if resized => self.presented(issued),
            _ => Vec::new(),
        }
    }

    /// A ready controller's new host size applied: its presentation follows
    /// it, and a canonical one at a new session geometry is restored afresh
    /// at that geometry within the same period.
    fn presented(&mut self, issued: &mut Issued) -> Vec<Effect> {
        let mut effects = vec![Effect::ResizeHost {
            conn: self.conn(),
            host: self.host(),
        }];
        let canonical = self.attachment.target == Target::Canonical;
        if canonical && self.attachment.restoration_size() != self.restored_for {
            effects.extend(self.replace(issued));
        }
        effects
    }

    fn replace(&mut self, issued: &mut Issued) -> Vec<Effect> {
        self.authority = issued.restore(self.authority.period);
        self.restored_for = self.attachment.restoration_size();
        self.phase = Phase::Restoring { complete: false };
        vec![Effect::Restore {
            conn: self.conn(),
            authority: self.authority,
            host: self.restored_for,
        }]
    }

    /// Whether recording `host` would need a new restoration: while
    /// restoring when the size its restoration is serialized for changes,
    /// and once ready for a canonical one at a new geometry. A replacement
    /// already pending needs no other.
    fn restores_for(&self, host: TerminalSize) -> bool {
        let restores = !matches!(
            (self.phase, self.attachment.target),
            (Phase::Replacing, _) | (Phase::Ready, Target::Host)
        );
        let size = Attachment {
            host,
            ..self.attachment
        }
        .restoration_size();
        restores && size != self.restored_for
    }

    /// A host size for `conn` that would need a new restoration of the
    /// controller is refused once none can be issued.
    fn recordable(
        &self,
        conn: ConnectionId,
        host: TerminalSize,
        issued: Issued,
    ) -> Result<(), OperationalCode> {
        let exhausted = self.conn() == conn && self.restores_for(host) && !issued.can_restore();
        (!exhausted)
            .then_some(())
            .ok_or(OperationalCode::ResourceLimit)
    }

    /// A restoration no longer matches the size it is serialized for after
    /// a host change before readiness.
    fn invalidate(&mut self) {
        let restoring = matches!(self.phase, Phase::Restoring { .. });
        if restoring && self.attachment.restoration_size() != self.restored_for {
            self.phase = Phase::Replacing;
        }
    }

    pub fn end_admission(&self) -> Vec<Effect> {
        if self.phase != Phase::Ready && self.open_since.is_none() {
            return Vec::new();
        }
        vec![
            Effect::DiscardPendingInput { conn: self.conn() },
            Effect::ClosePaste,
        ]
    }

    fn revoke(&self) -> Vec<Effect> {
        let conn = self.conn();
        let mut effects = self.end_admission();
        effects.extend([Effect::Release { conn }, Effect::Revoke { conn }]);
        effects
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Departure {
    Detach,
    Lost,
}

impl Departure {
    /// A controller that detaches leaves its unwritten input to the command,
    /// also what it typed before a restoration it has not confirmed, and
    /// its presentation is released. A lost one's input is dropped, and it
    /// has nothing left to release its presentation to. A non-controlling
    /// attachment was released when it was revoked.
    fn of_controller(self, controller: &Controller) -> Vec<Effect> {
        let conn = controller.conn();
        match self {
            Self::Detach => vec![
                Effect::LeavePendingInput { conn },
                Effect::ClosePaste,
                Effect::Release { conn },
            ],
            Self::Lost => controller.end_admission(),
        }
    }
}

/// At least one attachment, exactly one of which controls.
pub(super) struct Attachments {
    pub controller: Controller,
    /// Non-controlling attachments, most recently controlling first.
    others: Vec<Attachment>,
}

impl Attachments {
    /// The first attachment, granted at once for `reason`.
    pub fn new(
        attachment: Attachment,
        reason: GrantReason,
        fresh: Fresh,
        grants: &mut Grants,
    ) -> (Self, Effect) {
        let (controller, grant) = Controller::granted(attachment, reason, fresh, grants);
        let attachments = Self {
            controller,
            others: Vec::new(),
        };
        (attachments, grant)
    }

    pub fn count(&self) -> usize {
        1 + self.others.len()
    }

    pub fn controlling(&self, conn: ConnectionId) -> Result<Controlling, OperationalCode> {
        if self.controller.conn() == conn {
            return Ok(self.controller.controlling());
        }
        match self.position(conn) {
            Some(_) => Err(OperationalCode::NotController),
            None => Err(OperationalCode::NotAttached),
        }
    }

    /// Whether `conn` is one of the attachments, controlling or not.
    pub fn holds(&self, conn: ConnectionId) -> bool {
        self.controller.conn() == conn || self.position(conn).is_some()
    }

    /// A non-controlling attachment takes control at once; nothing changes
    /// for anyone else.
    pub fn take_control(
        &mut self,
        conn: ConnectionId,
        fresh: Fresh,
        grants: &mut Grants,
    ) -> Vec<Effect> {
        let Some(index) = self.position(conn) else {
            return Vec::new();
        };
        let attachment = self.others.remove(index);
        self.grant(attachment, GrantReason::Acquire, fresh, grants)
    }

    /// Makes `attachment` the controller at once; the previous one stays,
    /// non-controlling.
    pub fn grant(
        &mut self,
        attachment: Attachment,
        reason: GrantReason,
        fresh: Fresh,
        grants: &mut Grants,
    ) -> Vec<Effect> {
        let (controller, grant) = Controller::granted(attachment, reason, fresh, grants);
        let previous = mem::replace(&mut self.controller, controller);
        self.others.insert(0, previous.attachment);
        let mut effects = previous.revoke();
        effects.push(grant);
        effects
    }

    fn position(&self, conn: ConnectionId) -> Option<usize> {
        self.others.iter().position(|other| other.conn == conn)
    }

    /// Records `conn`'s host size, unless the controller would need a new
    /// restoration for it that cannot be issued.
    pub fn resize(
        &mut self,
        conn: ConnectionId,
        host: TerminalSize,
        issued: Issued,
    ) -> Result<(), OperationalCode> {
        self.controller.recordable(conn, host, issued)?;
        let controller = &mut self.controller.attachment;
        for attachment in std::iter::once(controller).chain(&mut self.others) {
            if attachment.conn == conn {
                attachment.host = host;
            }
        }
        self.controller.invalidate();
        Ok(())
    }

    /// The remaining attachments after `conn` departs.
    pub fn depart(
        mut self,
        conn: ConnectionId,
        departure: Departure,
        grants: &mut Grants,
    ) -> (Open, Vec<Effect>) {
        if self.controller.conn() == conn {
            return self.hand_back(departure, grants);
        }
        if let Some(index) = self.position(conn) {
            self.others.remove(index);
        }
        (Open::Attached(self), Vec::new())
    }

    /// The most recently controlling remaining attachment is granted at
    /// once. When no new period can be issued, no attachment can control
    /// again, so the remaining ones are explicitly failed: their
    /// connections close, each already released when its control was
    /// revoked.
    fn hand_back(self, departure: Departure, grants: &mut Grants) -> (Open, Vec<Effect>) {
        let mut effects = departure.of_controller(&self.controller);
        let mut others = self.others.into_iter();
        let remaining = match (others.next(), grants.issued.next_grant()) {
            (Some(recent), Some(fresh)) => {
                let reason = GrantReason::HandBack;
                let (controller, grant) = Controller::granted(recent, reason, fresh, grants);
                effects.push(grant);
                Open::Attached(Self {
                    controller,
                    others: others.collect(),
                })
            }
            (Some(recent), None) => {
                let failed = iter::once(recent).chain(others);
                effects.extend(failed.map(|other| Effect::Disconnect { conn: other.conn }));
                Open::Detached
            }
            (None, _) => Open::Detached,
        };
        (remaining, effects)
    }

    /// Shutdown ends admission; only the controller's presentation remains to release.
    pub fn into_members(self) -> (Members, Vec<Effect>) {
        let effects = self.controller.end_admission();
        let released = self.others.iter().map(|other| other.conn).collect();
        (Members::new(self.controller.conn(), released), effects)
    }
}

#[cfg(test)]
mod tests {
    use crate::control::{tests::support::*, *};

    #[test]
    fn input_is_admitted_only_after_ready_for_the_complete_current_restoration() {
        let mut control = ordinary(host());
        let authority = granted(control.attach(A, host()).unwrap());
        assert_eq!(control.ready(A, authority.restoration), NONE);
        control.restored(A, authority);
        assert_eq!(control.controlling(A), controlling(1, 1, RESTORED));
        assert!(!control.admits_input(A));
        assert_eq!(control.ready(A, Restoration(2)), NONE);
        assert_eq!(control.ready(B, authority.restoration), NONE);
        assert_eq!(
            control.ready(A, authority.restoration),
            [EnableInput { conn: A }]
        );
        assert!(control.admits_input(A));
        assert!(!control.admits_input(B));
        assert_eq!(control.ready(A, authority.restoration), NONE);
        assert_eq!(control.controlling(A), controlling(1, 1, Phase::Ready));
    }

    #[test]
    fn only_the_current_restoration_of_the_controller_completes() {
        let mut control = ordinary(host());
        let current = granted(control.attach(A, host()).unwrap());
        control.restored(B, current);
        control.restored(A, authority(1, 2));
        control.restored(A, authority(2, 1));
        assert_eq!(control.controlling(A), controlling(1, 1, RESTORING));
        control.restored(A, current);
        assert_eq!(control.controlling(A), controlling(1, 1, RESTORED));
    }

    #[test]
    fn a_stale_or_foreign_ready_is_ignored() {
        let mut control = session(&[A]);
        let authority = granted(control.attach(B, host()).unwrap());
        control.restored(B, authority);
        assert_eq!(control.ready(B, Restoration(1)), NONE);
        assert_eq!(control.ready(A, Restoration(2)), NONE);
        assert!(!control.admits_input(A));
        assert!(!control.admits_input(B));
        assert_eq!(control.ready(B, Restoration(2)), [EnableInput { conn: B }]);
    }

    #[test]
    fn desired_focus_is_known_for_the_control_period_and_reported_when_it_changes() {
        let mut control = session(&[A, B]);
        assert_eq!(control.desired_focus(), None);
        assert!(!control.focus(A, true));
        assert_eq!(control.desired_focus(), None);
        assert!(control.focus(B, true));
        assert!(!control.focus(B, true));
        assert!(control.focus(B, false));
        assert_eq!(control.desired_focus(), Some(false));
        control.resize(B, size(100, 30)).unwrap();
        control.apply_pending();
        assert_eq!(control.desired_focus(), Some(false));
        let authority = granted(control.acquire(A).1);
        assert_eq!(control.desired_focus(), None);
        assert!(control.focus(A, false));
        control.resize(A, size(90, 30)).unwrap();
        assert!(matches!(
            control.apply_pending()[..],
            [ResizeSession { .. }, Restore { .. }]
        ));
        assert_eq!(control.desired_focus(), Some(false));
        assert_eq!(
            control.controlling(A),
            controlling(authority.period.0, 4, RESTORING)
        );
    }

    /// #2114, ADR 0027: a ready controller that fell behind gets a new
    /// restoration in its period. Until it is ready again its requests are
    /// accepted under the restoration it was ready under and any since, but
    /// Ready only under the current one; then the earlier ones are stale.
    #[test]
    fn a_redraw_keeps_admitting_input_under_the_authority_it_replaces() {
        let mut control = session(&[B, A]);
        let ready = authority(2, 2);
        assert_eq!(control.redraw(B), NONE);
        assert_eq!(
            control.redraw(A),
            [Restore {
                conn: A,
                authority: authority(2, 3),
                host: host()
            }]
        );
        assert_eq!(control.redraw(A), NONE, "one at a time");
        assert!(!control.admits_input(A));
        let ask = |control: &Control, restoration, needs| {
            let asked = control.authorize(A, authority(2, restoration), needs);
            asked.map(|authorized| (authorized.authority, authorized.ready))
        };
        for needs in [Needs::Readiness, Needs::Control] {
            for restoration in [2, 3] {
                assert_eq!(
                    ask(&control, restoration, needs),
                    Ok((authority(2, 3), true))
                );
            }
            for restoration in [1, 4] {
                let stale = Err(OperationalCode::StaleRestoration);
                assert_eq!(ask(&control, restoration, needs), stale);
            }
        }
        let stale = Err(OperationalCode::StaleRestoration);
        assert_eq!(ask(&control, 2, Needs::Restored), stale);
        let early = Err(OperationalCode::NotReady);
        assert_eq!(ask(&control, 3, Needs::Restored), early);

        // Its host changes meanwhile: the authority it was ready under
        // still holds.
        control.resize(A, size(90, 30)).unwrap();
        control.apply_pending();
        let current = authority(2, 4);
        assert!(ask(&control, ready.restoration.0, Needs::Readiness).is_ok());
        restore(&mut control, A, current);
        assert_eq!(ask(&control, 4, Needs::Readiness), Ok((current, true)));
        assert_eq!(ask(&control, 3, Needs::Readiness), stale);
    }

    /// #2114: a controller that departs while it is redrawn had input
    /// admitted, which its departure ends.
    #[test]
    fn a_departure_during_a_redraw_ends_admission() {
        let mut control = session(&[A]);
        control.redraw(A);
        assert_eq!(control.leave(A), detached(A));
    }

    /// #2114: with no restoration left to issue, a controller that fell
    /// behind is lost.
    #[test]
    fn a_redraw_that_cannot_be_issued_loses_the_controller() {
        let mut control = with_attachments(issued(1, LAST - 1), &[A]);
        assert_eq!(control.controlling(A), controlling(2, LAST, Phase::Ready));
        let mut lost = vec![Disconnect { conn: A }];
        lost.extend(ended_admission(A));
        lost.push(BeginShutdown);
        assert_eq!(control.redraw(A), lost);
    }

    #[test]
    fn a_restoration_deadline_loses_the_restoring_controller() {
        let mut control = session(&[A]);
        let authority = granted(control.attach(B, host()).unwrap());
        control.restored(B, authority);
        assert_eq!(
            control.restore_deadline(B, authority),
            [Disconnect { conn: B }, grant(A, (3, 3), host(), HandBack)]
        );
        assert_eq!(control.snapshot(), state(Attached, 1, true));
    }

    #[test]
    fn a_restoration_deadline_of_the_only_attachment_begins_shutdown() {
        let mut control = ordinary(host());
        let authority = granted(control.attach(A, host()).unwrap());
        assert_eq!(
            control.restore_deadline(A, authority),
            [Disconnect { conn: A }, BeginShutdown]
        );
        assert_eq!(control.snapshot(), state(Terminating, 0, false));
    }

    #[test]
    fn a_stale_restoration_deadline_is_ignored() {
        assert_eq!(ordinary(host()).restore_deadline(A, authority(1, 1)), NONE);
        let mut control = session(&[A]);
        assert_eq!(control.restore_deadline(A, authority(1, 1)), NONE);
        let current = granted(control.attach(B, host()).unwrap());
        assert_eq!(control.restore_deadline(A, current), NONE);
        assert_eq!(control.restore_deadline(B, authority(1, 1)), NONE);
        assert_eq!(control.restore_deadline(B, authority(2, 1)), NONE);
        assert_eq!(control.snapshot(), state(Attached, 2, true));
    }
}
