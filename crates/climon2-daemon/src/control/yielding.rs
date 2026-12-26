//! Yield and Retake (ADR 0019): a monitor gives up a session it stops
//! showing, and takes it back when it shows it again only if nobody has
//! controlled the session since.
use super::{
    Authority, ConnectionId, Effect, Fresh, Grants, Issued, Period, Stage,
    attachments::Departure,
    open::{Open, convert},
    succession::Registrations,
};
use climon2_core::wire::GrantReason;

/// A yield by `conn`. An attachment stops being one, as by a detach: its
/// presentation is released, and control it held is handed back to the
/// most recently controlling remaining attachment. Nobody is promoted in
/// its place, so with no attachment left the session is detached, and it
/// is registered afresh, the newest passive monitor connection. `None`
/// when `conn` is no attachment: it has nothing to yield.
pub(super) fn yield_control(
    open: Open,
    conn: ConnectionId,
    grants: &mut Grants,
    registrations: &mut Registrations,
) -> (Stage, Option<Vec<Effect>>) {
    match open {
        Open::Attached(attachments) if attachments.holds(conn) => {
            let (open, effects) = attachments.depart(conn, Departure::Detach, grants);
            registrations.register(conn);
            (Stage::Open(open), Some(effects))
        }
        other => (Stage::Open(other), None),
    }
}

/// The connection that yielded control of the session last, and the period
/// it yielded (#1913): the one connection a session that ends with nobody
/// in control since sends its last screen.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Yielder(Option<(ConnectionId, Period)>);

impl Yielder {
    /// `conn` yielded; `period` is the control period it held, if it was
    /// the controller. An attachment that yields without control yielded
    /// none, and leaves whoever yielded control before it as it was.
    pub(super) fn yielded(&mut self, conn: ConnectionId, period: Option<Period>) {
        if let Some(period) = period {
            self.0 = Some((conn, period));
        }
    }

    /// The session's last screen, for the connection it goes to, once:
    /// the one that yielded control last, while no control period has
    /// started since and it is still a passive monitor connection. It is
    /// a new restoration of the period that connection yielded, and
    /// brings no control. `None` when nobody is owed it, when the screen
    /// is not `settled`, or when no new restoration can be issued.
    pub(super) fn last_screen(
        &mut self,
        issued: &mut Issued,
        registrations: &Registrations,
        settled: bool,
    ) -> Option<(ConnectionId, Authority)> {
        let (conn, period) = self.0.take()?;
        let owed = period == issued.period && registrations.holds(conn);
        (owed && settled && issued.can_restore()).then(|| (conn, issued.restore(period)))
    }
}

/// Whether the control yielded in `period` is still there to take back:
/// nobody controls the session, and no control period has started since.
pub(super) fn unclaimed(open: &Open, issued: Issued, period: Period) -> bool {
    !matches!(open, Open::Attached(_)) && issued.period == period
}

/// A Retake that found its control [`unclaimed`]: the passive monitor
/// connection `conn` becomes an attachment in control, as by its Acquire.
/// A connection that is not registered takes nothing.
pub(super) fn retake(
    mut open: Open,
    conn: ConnectionId,
    fresh: Fresh,
    grants: &mut Grants,
    registrations: &mut Registrations,
) -> (Stage, Vec<Effect>) {
    let effects = if registrations.remove(conn) {
        convert(&mut open, conn, GrantReason::Retake, fresh, grants)
    } else {
        Vec::new()
    };
    (Stage::Open(open), effects)
}

#[cfg(test)]
mod tests {
    use crate::control::{tests::support::*, *};
    use climon2_core::lifetime::Lifetime;

    const DECLINED: (Result<Retaken, OperationalCode>, Vec<Effect>) =
        (Ok(Retaken::Declined), Vec::new());

    /// The passive monitor connection `conn` registers, takes control with
    /// an Acquire and confirms readiness.
    fn acquiring(control: &mut Control, conn: ConnectionId) -> Authority {
        control.register(conn);
        let (acquired, _) = control.acquire(conn);
        let authority = acquired.unwrap().authority;
        control.apply_pending();
        restore(control, conn, authority);
        authority
    }

    /// A controller's yield: its unwritten input is left to the command and
    /// its presentation is released, as by a detach.
    fn yielded(conn: ConnectionId) -> Vec<Effect> {
        detached(conn).to_vec()
    }

    /// CTL-06 (pure decision): a yielding controller hands control back to
    /// the most recently controlling remaining attachment, and no
    /// registration is promoted. It is a passive monitor connection again,
    /// the newest: a later departure that leaves no attachment promotes it
    /// before one registered earlier.
    #[test]
    fn a_yield_hands_back_to_the_most_recent_controller_and_promotes_nobody() {
        let mut control = session(&[A, B]);
        control.register(N);
        assert_eq!(acquiring(&mut control, M), authority(3, 3));
        assert_eq!(control.snapshot(), state(Attached, 3, true));

        let handed_back = grant(B, (4, 4), host(), HandBack);
        assert_eq!(
            control.yield_control(M),
            (Ok(true), [yielded(M), vec![handed_back]].concat())
        );
        assert_eq!(control.snapshot(), state(Attached, 2, true));
        assert_eq!(control.controlling(M), Err(OperationalCode::NotAttached));
        assert_eq!(control.controlling(A), Err(OperationalCode::NotController));

        restore(&mut control, B, authority(4, 4));
        let handed_back = grant(A, (5, 5), host(), HandBack);
        assert_eq!(
            control.detach(B),
            [&detached(B)[..], &[handed_back]].concat()
        );
        restore(&mut control, A, authority(5, 5));
        let promoted = [Convert { conn: M }, grant(M, (6, 6), host(), Successor)];
        assert_eq!(control.detach(A), [&detached(A)[..], &promoted].concat());
    }

    /// CTL-06 (pure decision): with no attachment left, a yield promotes
    /// nobody: the session is detached, with no controller, ordinary or
    /// kept. The later loss of every monitor ends neither.
    #[test]
    fn a_yield_with_no_attachment_left_leaves_the_session_without_a_controller() {
        for lifetime in [Lifetime::Ordinary, Lifetime::Kept] {
            let mut control = Control::new(host(), lifetime);
            control.register(N);
            acquiring(&mut control, M);
            assert_eq!(control.yield_control(M), (Ok(true), yielded(M)));
            assert_eq!(control.snapshot(), state(Detached, 0, false));
            assert_eq!(control.controlling(N), Err(OperationalCode::NotAttached));
            assert!(!control.admits_input(M));
            assert_eq!(control.lost(M), NONE);
            assert_eq!(control.lost(N), NONE);
            assert_eq!(control.snapshot(), state(Detached, 0, false));
        }
    }

    /// CTL-06 (pure decision): a controller that is not ready yields as a
    /// ready one does, since what it typed before a new restoration began
    /// may still wait (#2251), and an attachment whose control was revoked
    /// yields its attachment with no effect on the controller.
    #[test]
    fn a_yield_releases_only_what_the_attachment_still_has() {
        let mut control = ordinary(host());
        control.register(M);
        control.acquire(M).0.unwrap();
        assert_eq!(control.yield_control(M), (Ok(true), yielded(M)));

        let mut control = ordinary(host());
        acquiring(&mut control, M);
        let mut control = with_attachments(control, &[A]);
        assert_eq!(control.snapshot(), state(Attached, 2, true));
        assert_eq!(control.yield_control(M), (Ok(true), Vec::new()));
        assert_eq!(control.snapshot(), state(Attached, 1, true));
        assert_eq!(control.controlling(M), Err(OperationalCode::NotAttached));
        assert_eq!(control.controlling(A), controlling(2, 2, Phase::Ready));
        assert_eq!(
            control.detach(A),
            [
                &detached(A)[..],
                &[Convert { conn: M }, grant(M, (3, 3), host(), Successor)]
            ]
            .concat()
        );
    }

    /// CTL-06 (pure decision): a connection that is no attachment yields
    /// nothing, whether registered or unknown, and a registration keeps
    /// its place: the newest one is still promoted first.
    #[test]
    fn a_connection_that_is_no_attachment_yields_nothing() {
        let mut control = session(&[A]);
        control.register(M);
        control.register(N);
        assert_eq!(control.yield_control(M), (Ok(false), Vec::new()));
        assert_eq!(control.yield_control(C), (Ok(false), Vec::new()));
        assert_eq!(control.snapshot(), state(Attached, 1, true));
        let promoted = [Convert { conn: N }, grant(N, (2, 2), host(), Successor)];
        assert_eq!(control.detach(A), [&detached(A)[..], &promoted].concat());

        let mut control = ordinary(host());
        assert_eq!(control.yield_control(C), (Ok(false), Vec::new()));
        assert_eq!(control.snapshot(), state(Starting, 0, false));
    }

    /// CTL-06 and CTL-07 (pure decision): committed termination refuses
    /// both requests, and nothing changes.
    #[test]
    fn committed_termination_refuses_a_yield_and_a_retake() {
        let mut control = ordinary(host());
        acquiring(&mut control, M);
        control.kill(K);
        let refused = OperationalCode::SessionTerminating;
        assert_eq!(control.yield_control(M), (Err(refused), Vec::new()));
        assert_eq!(control.retake(M, Period(1)), (Err(refused), Vec::new()));
        assert_eq!(control.snapshot(), state(Terminating, 1, true));
    }

    /// CTL-06 and LIM-05 (pure decision): once the counters are exhausted
    /// a yielding controller hands control back to nobody, and the
    /// remaining attachments are failed, as after any other departure.
    #[test]
    fn once_exhausted_a_yielding_controller_hands_back_nothing() {
        let mut control = with_attachments(issued(LAST - 2, LAST - 2), &[A]);
        assert_eq!(acquiring(&mut control, M), authority(LAST, LAST));
        let failed = vec![Disconnect { conn: A }];
        assert_eq!(
            control.yield_control(M),
            (Ok(true), [yielded(M), failed].concat())
        );
        assert_eq!(control.snapshot(), state(Detached, 0, false));
    }

    /// #1913 (pure decision): the session's last screen goes to the
    /// connection that yielded control last, once, under a new restoration
    /// of the period it yielded. It grants nothing: the connection stays a
    /// passive monitor connection, with no control and no input, and the
    /// session has no attachment.
    #[test]
    fn the_last_screen_goes_once_to_who_yielded_control_last_and_grants_nothing() {
        let mut control = ordinary(host());
        control.register(N);
        assert_eq!(control.last_screen(true), None, "nobody yielded");
        acquiring(&mut control, M);
        control.yield_control(M).0.unwrap();
        assert_eq!(control.last_screen(true), Some((M, authority(1, 2))));
        assert_eq!(control.last_screen(true), None, "it goes once");
        assert_eq!(control.snapshot(), state(Detached, 0, false));
        assert_eq!(control.controlling(M), Err(OperationalCode::NotAttached));
        assert!(!control.admits_input(M));
        let ready = control.ready(M, Restoration(2));
        assert_eq!(ready, NONE, "its restoration admits nothing");
        assert!(!control.admits_input(M));
    }

    /// #1913 (pure decision): nobody is owed the last screen once a control
    /// period has started since the yield, whoever holds it and whether it
    /// ended too, nor a connection that is gone, nor one that yielded an
    /// attachment without control.
    #[test]
    fn the_last_screen_is_owed_only_while_nobody_controlled_since_the_yield() {
        let mut taken = ordinary(host());
        acquiring(&mut taken, M);
        taken.yield_control(M).0.unwrap();
        taken.register(N);
        taken.acquire(N).0.unwrap();
        assert_eq!(taken.last_screen(true), None, "another client controls");

        let mut retaken = ordinary(host());
        acquiring(&mut retaken, M);
        retaken.yield_control(M).0.unwrap();
        retaken.retake(M, Period(1)).0.unwrap();
        assert_eq!(retaken.last_screen(true), None, "it controls again");

        let mut later = ordinary(host());
        acquiring(&mut later, M);
        later.yield_control(M).0.unwrap();
        acquiring(&mut later, N);
        later.yield_control(N).0.unwrap();
        assert_eq!(later.last_screen(true), Some((N, authority(2, 3))));

        for gone in [Control::lost, Control::leave] {
            let mut control = ordinary(host());
            acquiring(&mut control, M);
            control.yield_control(M).0.unwrap();
            gone(&mut control, M);
            assert_eq!(control.last_screen(true), None, "it is gone");
        }

        let mut revoked = session(&[A, B]);
        acquiring(&mut revoked, M);
        acquiring(&mut revoked, N);
        revoked.yield_control(M).0.unwrap();
        assert_eq!(revoked.last_screen(true), None, "it yielded no control");
    }

    /// #1913 and LIM-05 (pure decision): with no restoration left to
    /// issue, no last screen is sent; with one left, it is the last.
    #[test]
    fn the_last_screen_needs_a_restoration_left_to_issue() {
        for (start, owed) in [(LAST - 1, None), (LAST - 2, Some(LAST))] {
            let mut control = with_attachments(issued(start, start), &[]);
            assert_eq!(acquiring(&mut control, M), authority(start + 1, start + 1));
            control.yield_control(M).0.unwrap();
            let owed = owed.map(|restoration| (M, authority(start + 1, restoration)));
            assert_eq!(control.last_screen(true), owed);
        }
    }

    /// #1913 and COM-05 (pure decision): a screen in the middle of a
    /// synchronized update is not sent, and none is owed afterwards.
    #[test]
    fn the_last_screen_is_not_sent_while_the_screen_is_not_settled() {
        let mut control = with_attachments(issued(0, 0), &[]);
        assert_eq!(acquiring(&mut control, M), authority(1, 1));
        control.yield_control(M).0.unwrap();
        assert_eq!(control.last_screen(false), None);
        assert_eq!(control.last_screen(true), None, "it was owed once");
    }

    /// CTL-07 (pure decision): a Retake naming the period that was yielded
    /// is granted at once while no period has started since, as an Acquire
    /// would be, for reason `retake`. Any passive monitor connection may
    /// name it, as a monitor does on a new connection.
    #[test]
    fn a_retake_is_granted_while_no_period_has_started_since() {
        let mut control = ordinary(host());
        acquiring(&mut control, M);
        control.yield_control(M).0.unwrap();
        assert_eq!(
            control.retake(M, Period(1)),
            (
                Ok(Retaken::Granted(authority(2, 2))),
                vec![Convert { conn: M }, grant(M, (2, 2), host(), Retake)]
            )
        );
        assert_eq!(control.snapshot(), state(Attached, 1, true));
        assert_eq!(control.controlling(M), controlling(2, 2, RESTORING));

        control.yield_control(M).0.unwrap();
        control.register(N);
        assert_eq!(
            control.retake(N, Period(2)),
            (
                Ok(Retaken::Granted(authority(3, 3))),
                vec![Convert { conn: N }, grant(N, (3, 3), host(), Retake)]
            )
        );
        assert_eq!(control.controlling(M), Err(OperationalCode::NotAttached));
    }

    /// CTL-07 (pure decision): once another control period has started, a
    /// Retake naming the earlier one is declined with nothing changed,
    /// even when that later control has ended too. So is one naming a
    /// period that was never issued.
    #[test]
    fn a_retake_is_declined_once_another_period_has_started() {
        let mut control = ordinary(host());
        acquiring(&mut control, M);
        control.yield_control(M).0.unwrap();
        let mut control = with_attachments(control, &[A]);
        assert_eq!(control.retake(M, Period(1)), DECLINED);
        assert_eq!(control.controlling(A), controlling(2, 2, Phase::Ready));

        assert_eq!(control.leave(M), NONE);
        control.detach(A);
        control.register(M);
        assert_eq!(control.snapshot(), state(Detached, 0, false));
        assert_eq!(control.retake(M, Period(1)), DECLINED);
        assert_eq!(control.retake(M, Period(3)), DECLINED);
        assert_eq!(control.snapshot(), state(Detached, 0, false));
        let retaken = Ok(Retaken::Granted(authority(3, 3)));
        assert_eq!(control.retake(M, Period(2)).0, retaken);
    }

    /// CTL-07 (pure decision): while the session has a controller, a
    /// Retake is declined whatever period it names, the current one
    /// included: the controller's own, a non-controlling attachment's and
    /// a registration's alike.
    #[test]
    fn a_retake_is_declined_while_the_session_has_a_controller() {
        let mut control = ordinary(host());
        acquiring(&mut control, M);
        control.register(N);
        assert_eq!(control.retake(M, Period(1)), DECLINED);
        assert_eq!(control.retake(N, Period(1)), DECLINED);
        assert_eq!(control.controlling(M), controlling(1, 1, Phase::Ready));

        let mut control = with_attachments(control, &[A]);
        assert_eq!(control.retake(M, Period(2)), DECLINED);
        assert_eq!(control.retake(N, Period(2)), DECLINED);
        assert_eq!(control.controlling(A), controlling(2, 2, Phase::Ready));
        assert_eq!(control.snapshot(), state(Attached, 2, true));
    }

    /// CTL-07 (pure decision): a connection that is not registered takes
    /// nothing, though the period it names was yielded: no period is
    /// spent on it.
    #[test]
    fn a_retake_from_an_unregistered_connection_takes_nothing() {
        let mut control = ordinary(host());
        acquiring(&mut control, M);
        control.yield_control(M).0.unwrap();
        assert_eq!(control.retake(C, Period(1)), DECLINED);
        assert_eq!(control.snapshot(), state(Detached, 0, false));
        let retaken = Ok(Retaken::Granted(authority(2, 2)));
        assert_eq!(control.retake(M, Period(1)).0, retaken);
    }

    /// CTL-07 and LIM-05 (pure decision): a Retake that would be granted
    /// needs a new period and restoration: once the last is issued it is
    /// refused (`resource_limit`) without effects, while one that would be
    /// declined is still declined.
    #[test]
    fn a_retake_that_needs_new_counters_is_refused_once_they_are_exhausted() {
        let mut control = issued(LAST - 1, LAST - 1);
        assert_eq!(acquiring(&mut control, M), authority(LAST, LAST));
        control.yield_control(M).0.unwrap();
        assert_eq!(control.retake(M, Period(1)), DECLINED);
        let refused = (Err(OperationalCode::ResourceLimit), Vec::new());
        assert_eq!(control.retake(M, Period(LAST)), refused);
        assert_eq!(control.snapshot(), state(Detached, 0, false));
    }
}
