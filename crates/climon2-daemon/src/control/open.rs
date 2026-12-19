//! A session that still accepts attachments: its attachments, the grants
//! that an attach, an Acquire and a conversion make, and its transitions
//! into shutdown.
use super::{
    ConnectionId, Effect, Fresh, Grants, Lifecycle, Stage, State,
    attachments::{Attachment, Attachments, Target},
    shutdown::{CommandEnd, Members, Shutdown},
    succession::Registrations,
};
use climon2_core::{lifetime::Lifetime, wire::GrantReason};

/// A session that still accepts attachments.
pub(super) enum Open {
    /// An ordinary session awaiting its initial attachment.
    Starting,
    Attached(Attachments),
    /// No attachments: after an accepted explicit detach or, in a kept
    /// session, from startup on and after any departure.
    Detached,
}

impl Open {
    /// Before anything attaches.
    pub(super) fn unattached(lifetime: Lifetime) -> Self {
        match lifetime {
            Lifetime::Ordinary => Self::Starting,
            Lifetime::Kept => Self::Detached,
        }
    }

    pub(super) fn snapshot(&self) -> State {
        match self {
            Self::Starting => State::new(Lifecycle::Starting, 0),
            Self::Attached(attachments) => State::new(Lifecycle::Attached, attachments.count()),
            Self::Detached => State::new(Lifecycle::Detached, 0),
        }
    }

    /// An accepted attach request: admitted, then granted at once.
    pub(super) fn attach(
        &mut self,
        attachment: Attachment,
        fresh: Fresh,
        grants: &mut Grants,
    ) -> Vec<Effect> {
        let admit = Effect::Admit {
            conn: attachment.conn,
        };
        let grant = self.grant(attachment, GrantReason::Attach, fresh, grants);
        [vec![admit], grant].concat()
    }

    /// `attachment` takes control at once for `reason`; a previous
    /// controller stays, non-controlling.
    pub(super) fn grant(
        &mut self,
        attachment: Attachment,
        reason: GrantReason,
        fresh: Fresh,
        grants: &mut Grants,
    ) -> Vec<Effect> {
        match self {
            Self::Attached(attachments) => attachments.grant(attachment, reason, fresh, grants),
            _ => {
                let (attachments, grant) = Attachments::new(attachment, reason, fresh, grants);
                *self = Self::Attached(attachments);
                vec![grant]
            }
        }
    }

    /// A non-controlling attachment takes control at once.
    pub(super) fn take_control(
        &mut self,
        conn: ConnectionId,
        fresh: Fresh,
        grants: &mut Grants,
    ) -> Vec<Effect> {
        match self {
            Self::Attached(attachments) => attachments.take_control(conn, fresh, grants),
            _ => Vec::new(),
        }
    }

    pub(super) fn into_members(self) -> (Members, Vec<Effect>) {
        match self {
            Self::Attached(attachments) => attachments.into_members(),
            _ => (Members::default(), Vec::new()),
        }
    }
}

pub(super) fn begin_shutdown(open: Open, killers: Vec<ConnectionId>) -> (Stage, Vec<Effect>) {
    let (members, mut effects) = open.into_members();
    effects.push(Effect::BeginShutdown);
    let shutdown = Shutdown::begin(members, killers);
    (Stage::Terminating(shutdown), effects)
}

pub(super) fn command_exited(open: Open, command: CommandEnd) -> (Stage, Vec<Effect>) {
    let (members, mut effects) = open.into_members();
    effects.push(Effect::Cleanup);
    (
        Stage::Terminating(Shutdown::exited(members, command)),
        effects,
    )
}

pub(super) fn initial_deadline(open: Open) -> (Stage, Vec<Effect>) {
    match open {
        Open::Starting => begin_shutdown(open, Vec::new()),
        _ => (Stage::Open(open), Vec::new()),
    }
}

/// Acquire: a non-controlling attachment takes control at once, and so
/// does a passive monitor connection, which becomes an attachment; the
/// controller's own changes nothing.
pub(super) fn acquire(
    mut open: Open,
    conn: ConnectionId,
    fresh: Fresh,
    grants: &mut Grants,
    registrations: &mut Registrations,
) -> (Stage, Vec<Effect>) {
    let effects = if registrations.remove(conn) {
        convert(&mut open, conn, GrantReason::Acquire, fresh, grants)
    } else {
        open.take_control(conn, fresh, grants)
    };
    (Stage::Open(open), effects)
}

/// The passive monitor connection `conn`, no longer registered, becomes a
/// monitor-mode attachment: canonical, at the session geometry, and in
/// control at once for `reason`.
pub(super) fn convert(
    open: &mut Open,
    conn: ConnectionId,
    reason: GrantReason,
    fresh: Fresh,
    grants: &mut Grants,
) -> Vec<Effect> {
    let attachment = Attachment {
        conn,
        host: grants.sizes.session,
        target: Target::Canonical,
    };
    let grant = open.grant(attachment, reason, fresh, grants);
    [vec![Effect::Convert { conn }], grant].concat()
}

#[cfg(test)]
mod tests {
    use crate::control::{tests::support::*, *};

    #[test]
    fn the_first_attach_is_admitted_and_granted_at_once() {
        let mut control = ordinary(host());
        assert_eq!(
            control.attach(A, host()).unwrap(),
            [Admit { conn: A }, grant(A, (1, 1), host(), Attach)]
        );
        assert_eq!(control.snapshot(), state(Attached, 1, true));
        assert_eq!(control.controlling(A), controlling(1, 1, RESTORING));
        assert_eq!(control.apply_pending(), NONE);
    }

    #[test]
    fn an_attach_without_a_size_uses_80x24() {
        let mut control = ordinary(size(100, 30));
        assert_eq!(
            control.attach(A, size(0, 0)).unwrap(),
            [Admit { conn: A }, grant(A, (1, 1), host(), Attach)]
        );
        assert_eq!(control.apply_pending(), [ResizeSession { size: host() }]);
    }

    #[test]
    fn an_attach_takes_control_from_a_ready_controller() {
        let mut control = session(&[A]);
        assert_eq!(
            control.attach(B, host()).unwrap(),
            [
                Admit { conn: B },
                DiscardPendingInput { conn: A },
                ClosePaste,
                Release { conn: A },
                Revoke { conn: A },
                grant(B, (2, 2), host(), Attach)
            ]
        );
        assert!(!control.admits_input(A));
        assert_eq!(control.snapshot(), state(Attached, 2, true));
        assert_eq!(control.controlling(A), Err(OperationalCode::NotController));
        assert_eq!(control.apply_pending(), NONE);
    }

    #[test]
    fn revoking_a_controller_that_was_never_ready_closes_no_paste() {
        let mut control = ordinary(host());
        control.attach(A, host()).unwrap();
        control.apply_pending();
        assert_eq!(
            control.attach(B, host()).unwrap(),
            [
                Admit { conn: B },
                Release { conn: A },
                Revoke { conn: A },
                grant(B, (2, 2), host(), Attach)
            ]
        );
    }

    #[test]
    fn attaches_in_one_iteration_are_each_granted_and_the_last_wins() {
        let mut control = ordinary(host());
        assert_eq!(
            control.attach(A, host()).unwrap(),
            [Admit { conn: A }, grant(A, (1, 1), host(), Attach)]
        );
        assert_eq!(
            control.attach(B, host()).unwrap(),
            [
                Admit { conn: B },
                Release { conn: A },
                Revoke { conn: A },
                grant(B, (2, 2), host(), Attach)
            ]
        );
        assert_eq!(control.apply_pending(), NONE);
        assert_eq!(control.controlling(B), controlling(2, 2, RESTORING));
    }

    #[test]
    fn an_acquire_moves_control_to_the_requester_in_a_new_period() {
        let mut control = session(&[A, B]);
        assert_eq!(
            control.acquire(A).1,
            [
                DiscardPendingInput { conn: B },
                ClosePaste,
                Release { conn: B },
                Revoke { conn: B },
                grant(A, (3, 3), host(), Acquire)
            ]
        );
        assert_eq!(control.apply_pending(), NONE);
        control.restored(A, authority(3, 3));
        assert_eq!(control.ready(A, Restoration(1)), NONE);
        assert_eq!(control.ready(A, Restoration(3)), [EnableInput { conn: A }]);
    }

    #[test]
    fn an_acquire_by_the_controller_is_a_no_op() {
        let mut control = session(&[A]);
        assert_eq!(control.acquire(A).1, NONE);
        assert_eq!(control.apply_pending(), NONE);
        assert!(control.admits_input(A));
        assert_eq!(control.controlling(A), controlling(1, 1, Phase::Ready));
    }

    #[test]
    fn an_acquire_from_an_unknown_connection_changes_nothing() {
        assert_eq!(ordinary(host()).acquire(C).1, NONE);
        let mut control = session(&[A]);
        assert_eq!(control.acquire(C).1, NONE);
        assert_eq!(control.apply_pending(), NONE);
        assert_eq!(control.snapshot(), state(Attached, 1, true));
    }

    #[test]
    fn acquire_takes_control_or_keeps_it_and_says_whether_it_changed_hands() {
        let mut control = session(&[A, B]);
        let (acquired, effects) = control.acquire(A);
        let changed = Acquisition {
            changed: true,
            authority: authority(3, 3),
        };
        assert_eq!(acquired, Ok(changed));
        assert_eq!(
            effects,
            [
                DiscardPendingInput { conn: B },
                ClosePaste,
                Release { conn: B },
                Revoke { conn: B },
                grant(A, (3, 3), host(), Acquire)
            ]
        );
        let kept = Acquisition {
            changed: false,
            authority: authority(3, 3),
        };
        assert_eq!(control.acquire(A), (Ok(kept), Vec::new()));
        assert_eq!(
            control.acquire(C),
            (Err(OperationalCode::NotAttached), Vec::new())
        );
        control.kill(K);
        assert_eq!(
            control.acquire(B),
            (Err(OperationalCode::SessionTerminating), Vec::new())
        );
    }

    #[test]
    fn a_registration_acquires_only_by_its_own_acquire_at_the_session_geometry() {
        let mut control = ordinary(host());
        let first = granted(control.attach(A, size(100, 30)).unwrap());
        control.apply_pending();
        restore(&mut control, A, first);
        control.detach(A);
        control.register(M);
        assert_eq!(control.snapshot(), state(Detached, 0, false));
        assert_eq!(control.apply_pending(), NONE);
        assert_eq!(
            control.acquire(B),
            (Err(OperationalCode::NotAttached), Vec::new())
        );

        let (acquired, effects) = control.acquire(M);
        assert_eq!(
            effects,
            [
                Convert { conn: M },
                grant(M, (2, 2), size(100, 30), Acquire)
            ]
        );
        let changed = Acquisition {
            changed: true,
            authority: authority(2, 2),
        };
        assert_eq!(acquired, Ok(changed));
        assert_eq!(control.apply_pending(), NONE);
        assert_eq!(control.snapshot(), state(Attached, 1, true));
        let kept = Acquisition {
            changed: false,
            authority: authority(2, 2),
        };
        assert_eq!(control.acquire(M), (Ok(kept), Vec::new()));
    }

    #[test]
    fn committed_termination_refuses_a_registrations_acquire_and_promotes_nobody() {
        let mut control = session(&[A]);
        control.register(M);
        control.kill(K);
        assert_eq!(
            control.acquire(M),
            (Err(OperationalCode::SessionTerminating), Vec::new())
        );
        assert_eq!(control.leave(A), [Release { conn: A }]);
        assert_eq!(control.snapshot(), state(Terminating, 0, false));
    }

    #[test]
    fn a_canonical_grant_keeps_the_session_geometry_whoever_sized_it_last() {
        let mut control = session(&[A]);
        control.register(M);
        let promoted = granted(control.acquire(M).1);
        restore(&mut control, M, promoted);
        control.resize(M, size(120, 40)).unwrap();
        control.apply_pending();
        restore(&mut control, M, authority(2, 3));
        let (_, effects) = control.acquire(A);
        assert_eq!(effects.last(), Some(&grant(A, (3, 4), host(), Acquire)));
        assert_eq!(control.apply_pending(), [ResizeSession { size: host() }]);
        restore(&mut control, A, authority(3, 4));
        let handed_back = grant(M, (4, 5), host(), HandBack);
        assert_eq!(
            control.detach(A),
            [&detached(A)[..], &[handed_back]].concat()
        );
        assert_eq!(control.apply_pending(), NONE);
    }

    #[test]
    fn a_canonical_controller_is_restored_afresh_only_at_a_new_session_geometry() {
        let mut control = ordinary(host());
        control.register(M);
        assert_eq!(granted(control.acquire(M).1), authority(1, 1));
        control.resize(M, size(600, 250)).unwrap();
        let replaced = Restore {
            conn: M,
            authority: authority(1, 2),
            host: size(500, 200),
        };
        let resized = ResizeSession {
            size: size(500, 200),
        };
        assert_eq!(control.apply_pending(), [resized, replaced]);
        control.resize(M, size(610, 260)).unwrap();
        assert_eq!(control.apply_pending(), NONE);
        restore(&mut control, M, authority(1, 2));

        control.resize(M, size(620, 270)).unwrap();
        let host_only = ResizeHost {
            conn: M,
            host: size(620, 270),
        };
        assert_eq!(control.apply_pending(), [host_only]);
        assert!(control.admits_input(M));
        control.resize(M, size(100, 30)).unwrap();
        let effects = [
            ResizeSession {
                size: size(100, 30),
            },
            ResizeHost {
                conn: M,
                host: size(100, 30),
            },
            Restore {
                conn: M,
                authority: authority(1, 3),
                host: size(100, 30),
            },
        ];
        assert_eq!(control.apply_pending(), effects);
        assert!(!control.admits_input(M));
    }
}
