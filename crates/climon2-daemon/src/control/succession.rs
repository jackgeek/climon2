//! Succession: the passive monitor connections that may inherit control,
//! and what follows an attachment's departure: a hand-back, else a
//! promotion, then the leave policy.
use super::{
    ConnectionId, Effect, Grants, Stage,
    attachments::Departure,
    open::{Open, begin_shutdown, convert},
};
use climon2_core::{lifetime::Lifetime, wire::GrantReason};

/// The passive monitor connections that may inherit control, in the order
/// their Opens were accepted.
#[derive(Default)]
pub(super) struct Registrations(Vec<ConnectionId>);

impl Registrations {
    pub(super) fn register(&mut self, conn: ConnectionId) {
        self.0.push(conn);
    }

    /// Ends `conn`'s registration; true when it had one.
    pub(super) fn remove(&mut self, conn: ConnectionId) -> bool {
        let registered = self.0.len();
        self.0.retain(|other| *other != conn);
        self.0.len() != registered
    }

    /// Whether `conn` is registered.
    pub(super) fn holds(&self, conn: ConnectionId) -> bool {
        self.0.contains(&conn)
    }

    /// Ends the newest registration, the one a promotion picks.
    pub(super) fn newest(&mut self) -> Option<ConnectionId> {
        self.0.pop()
    }
}

/// With no attachment left, the newest registration becomes one, with a
/// successor's grant, unless no new period can be issued: then every
/// registration stays one.
fn promote(open: &mut Open, grants: &mut Grants, registrations: &mut Registrations) -> Vec<Effect> {
    let successor = match (&open, grants.issued.next_grant()) {
        (Open::Detached, Some(fresh)) => registrations.newest().zip(Some(fresh)),
        _ => None,
    };
    successor
        .map(|(conn, fresh)| convert(open, conn, GrantReason::Successor, fresh, grants))
        .unwrap_or_default()
}

/// The leave policy, after succession: a hand-back, or else the promotion
/// of the newest passive monitor connection. Only the unexpected loss of an
/// ordinary session's last attachment then ends it; a kept session
/// survives with zero clients.
pub(super) fn depart(
    lifetime: Lifetime,
    open: Open,
    conn: ConnectionId,
    departure: Departure,
    grants: &mut Grants,
    registrations: &mut Registrations,
) -> (Stage, Vec<Effect>) {
    let Open::Attached(attachments) = open else {
        return (Stage::Open(open), Vec::new());
    };
    let (mut open, mut effects) = attachments.depart(conn, departure, grants);
    effects.extend(promote(&mut open, grants, registrations));
    match (open, departure, lifetime) {
        (Open::Detached, Departure::Lost, Lifetime::Ordinary) => {
            let (stage, shutdown) = begin_shutdown(Open::Detached, Vec::new());
            (stage, [effects, shutdown].concat())
        }
        (open, _, _) => (Stage::Open(open), effects),
    }
}

#[cfg(test)]
mod tests {
    use crate::control::{tests::support::*, *};

    #[test]
    fn controller_departure_hands_back_to_the_most_recent_controller() {
        let mut control = session(&[A, B, C]);
        let authority = granted(control.acquire(A).1);
        restore(&mut control, A, authority);
        assert_eq!(
            control.detach(A),
            [
                DiscardPendingInput { conn: A },
                ClosePaste,
                Release { conn: A },
                grant(C, (5, 5), host(), HandBack)
            ]
        );
        assert_eq!(control.lost(C), [grant(B, (6, 6), host(), HandBack)]);
        assert_eq!(control.snapshot(), state(Attached, 1, true));
    }

    #[test]
    fn losing_a_ready_controller_ends_its_admission_and_hands_back() {
        let mut control = session(&[A, B]);
        assert_eq!(
            control.lost(B),
            [
                DiscardPendingInput { conn: B },
                ClosePaste,
                grant(A, (3, 3), host(), HandBack)
            ]
        );
        assert!(!control.admits_input(B));
        assert_eq!(control.apply_pending(), NONE);
    }

    #[test]
    fn a_hand_back_applies_the_recipients_latest_size() {
        let mut control = session(&[A, B]);
        control.resize(A, size(120, 40)).unwrap();
        assert_eq!(control.apply_pending(), NONE);
        assert_eq!(
            control.lost(B),
            [
                DiscardPendingInput { conn: B },
                ClosePaste,
                grant(A, (3, 3), size(120, 40), HandBack)
            ]
        );
        assert_eq!(
            control.apply_pending(),
            [ResizeSession {
                size: size(120, 40)
            }]
        );
    }

    #[test]
    fn a_non_controlling_detach_needs_no_second_release() {
        let mut control = session(&[A, B]);
        assert_eq!(control.detach(A), NONE);
        assert_eq!(control.apply_pending(), NONE);
        assert!(control.admits_input(B));
        assert_eq!(control.snapshot(), state(Attached, 1, true));
    }

    #[test]
    fn losing_a_non_controlling_attachment_keeps_control() {
        let mut control = session(&[A, B]);
        assert_eq!(control.lost(A), NONE);
        assert_eq!(control.apply_pending(), NONE);
        assert!(control.admits_input(B));
        assert_eq!(control.snapshot(), state(Attached, 1, true));
    }

    #[test]
    fn the_final_explicit_detach_keeps_the_session_detached_at_its_last_size() {
        let mut control = ordinary(host());
        let authority = granted(control.attach(A, size(100, 30)).unwrap());
        control.apply_pending();
        restore(&mut control, A, authority);
        assert_eq!(
            control.detach(A),
            [
                DiscardPendingInput { conn: A },
                ClosePaste,
                Release { conn: A },
            ]
        );
        assert_eq!(control.snapshot(), state(Detached, 0, false));
        assert_eq!(control.apply_pending(), NONE);
        assert_eq!(control.initial_deadline(), NONE);
        assert_eq!(control.session_size(), size(100, 30));
    }

    #[test]
    fn a_detach_is_not_sticky_after_reattachment() {
        let mut control = session(&[A]);
        control.detach(A);
        assert_eq!(
            control.attach(B, host()).unwrap(),
            [Admit { conn: B }, grant(B, (2, 2), host(), Attach)]
        );
        assert_eq!(control.apply_pending(), NONE);
        assert_eq!(control.lost(B), [BeginShutdown]);
        assert_eq!(control.snapshot(), state(Terminating, 0, false));
    }

    #[test]
    fn the_final_unexpected_loss_begins_shutdown() {
        let mut control = session(&[A]);
        assert_eq!(
            control.lost(A),
            [DiscardPendingInput { conn: A }, ClosePaste, BeginShutdown]
        );
        assert_eq!(control.snapshot(), state(Terminating, 0, false));
    }

    #[test]
    fn leaving_an_open_session_is_a_detach() {
        let mut control = session(&[A, B]);
        assert_eq!(control.leave(A), NONE);
        assert_eq!(
            control.leave(B),
            [
                DiscardPendingInput { conn: B },
                ClosePaste,
                Release { conn: B },
            ]
        );
        assert_eq!(control.snapshot(), state(Detached, 0, false));
    }

    #[test]
    fn leaving_a_terminating_session_releases_a_presentation_then_confirms() {
        let mut control = session(&[A, B]);
        control.kill(K);
        assert_eq!(
            control.controlling(A),
            Err(OperationalCode::SessionTerminating)
        );
        assert_eq!(
            control.controlling(B),
            Err(OperationalCode::SessionTerminating)
        );
        assert_eq!(control.controlling(C), Err(OperationalCode::NotAttached));
        assert_eq!(control.leave(C), NONE);
        assert_eq!(control.leave(B), [Release { conn: B }]);
        assert_eq!(control.leave(A), NONE);
        assert_eq!(control.leave(A), NONE);
        assert_eq!(control.controlling(A), Err(OperationalCode::NotAttached));
        assert_eq!(control.snapshot(), state(Terminating, 0, false));
        control.command_exited(exit(0));
        assert_eq!(
            control.cleanup_finished(),
            [confirmed(K, ended(exit(0))), Finish]
        );
    }

    /// HDL-01 (pure decision; developer decision of 2026-11-08): a kept
    /// session is `detached` from startup, and its initial deadline ends nothing.
    #[test]
    fn a_new_kept_session_is_detached_and_outlives_its_initial_deadline() {
        let mut control = Control::new(host(), Lifetime::Kept);
        assert_eq!(control.snapshot(), state(Detached, 0, false));
        assert_eq!(control.initial_deadline(), NONE);
        assert_eq!(control.snapshot(), state(Detached, 0, false));
    }

    /// HDL-01 (pure decision): a kept session stays `detached` after its
    /// last attachment detaches and after its last attachment is lost; Kill
    /// still ends it.
    #[test]
    fn a_kept_session_survives_the_departure_of_its_last_attachment() {
        let mut control = with_attachments(Control::new(host(), Lifetime::Kept), &[A]);
        assert_eq!(
            control.detach(A),
            [
                DiscardPendingInput { conn: A },
                ClosePaste,
                Release { conn: A },
            ]
        );
        assert_eq!(control.snapshot(), state(Detached, 0, false));
        let mut control = with_attachments(control, &[B]);
        assert_eq!(
            control.lost(B),
            [DiscardPendingInput { conn: B }, ClosePaste]
        );
        assert_eq!(control.snapshot(), state(Detached, 0, false));
        assert_eq!(control.kill(K), [BeginShutdown]);
    }

    #[test]
    fn probes_and_unknown_connections_never_trigger_the_leave_policy() {
        let mut control = ordinary(host());
        assert_eq!(control.lost(C), NONE);
        assert_eq!(control.detach(C), NONE);
        assert_eq!(control.snapshot(), state(Starting, 0, false));
        let mut control = session(&[A]);
        assert_eq!(control.lost(C), NONE);
        assert_eq!(control.detach(C), NONE);
        assert_eq!(control.snapshot(), state(Attached, 1, true));
        control.detach(A);
        assert_eq!(control.lost(C), NONE);
        assert_eq!(control.snapshot(), state(Detached, 0, false));
    }

    #[test]
    fn a_departure_hands_back_first_then_promotes_the_newest_registration() {
        let mut control = session(&[A, B]);
        control.register(M);
        control.register(N);
        assert_eq!(
            control.lost(B),
            [
                DiscardPendingInput { conn: B },
                ClosePaste,
                grant(A, (3, 3), host(), HandBack)
            ]
        );
        restore(&mut control, A, authority(3, 3));
        let promoted = [Convert { conn: N }, grant(N, (4, 4), host(), Successor)];
        assert_eq!(control.detach(A), [&detached(A)[..], &promoted].concat());
        assert_eq!(control.snapshot(), state(Attached, 1, true));
        assert_eq!(
            control.lost(N),
            [Convert { conn: M }, grant(M, (5, 5), host(), Successor)]
        );
        assert_eq!(control.lost(M), [BeginShutdown]);
    }

    #[test]
    fn leave_and_loss_remove_a_registration_before_any_succession() {
        let mut control = session(&[A]);
        control.register(M);
        control.register(N);
        assert_eq!(control.leave(N), NONE);
        assert_eq!(control.lost(M), NONE);
        assert_eq!(control.detach(A), detached(A));
        assert_eq!(control.snapshot(), state(Detached, 0, false));
    }

    /// LIM-05 (pure decision): once exhausted, a departing controller hands
    /// control back to nobody, since that needs a new period. No remaining
    /// attachment can ever control again, so each is explicitly failed: its
    /// connection closes, most recently controlling first. The leave policy
    /// then applies as to the last attachment's departure.
    #[test]
    fn once_exhausted_a_departing_controller_hands_back_nothing_and_the_rest_fail() {
        let mut control = with_attachments(issued(LAST - 2, LAST - 2), &[A, B]);
        let detached = [Release { conn: B }];
        let failed = [Disconnect { conn: A }];
        let effects = [ended_admission(B).as_slice(), &detached, &failed].concat();
        assert_eq!(control.detach(B), effects);
        assert_eq!(control.snapshot(), state(Detached, 0, false));
        assert_eq!(control.controlling(A), Err(OperationalCode::NotAttached));
        let refused = (Err(OperationalCode::ResourceLimit), Vec::new());
        assert_eq!(control.acquire(A), refused);

        let mut control = with_attachments(issued(LAST - 3, LAST - 3), &[A, B, C]);
        let failed = [Disconnect { conn: B }, Disconnect { conn: A }];
        let effects = [ended_admission(C).as_slice(), &failed, &[BeginShutdown]].concat();
        assert_eq!(control.lost(C), effects);
        assert_eq!(control.snapshot(), state(Terminating, 0, false));
    }

    /// LIM-05 (pure decision): once exhausted, no registration is promoted,
    /// since that needs a new period; it stays registered without control,
    /// and the leave policy applies as if there were none.
    #[test]
    fn once_exhausted_no_registration_is_promoted_and_the_leave_policy_applies() {
        let mut control = with_attachments(issued(LAST - 1, LAST - 1), &[A]);
        control.register(M);
        let detached = [ended_admission(A).to_vec(), vec![Release { conn: A }]].concat();
        assert_eq!(control.detach(A), detached);
        assert_eq!(control.snapshot(), state(Detached, 0, false));
        let refused = (Err(OperationalCode::ResourceLimit), Vec::new());
        assert_eq!(control.acquire(M), refused);

        let mut control = with_attachments(issued(LAST - 1, LAST - 1), &[A]);
        control.register(M);
        let ended = [ended_admission(A).to_vec(), vec![BeginShutdown]].concat();
        assert_eq!(control.lost(A), ended);
    }
}
