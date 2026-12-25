//! Authority: the control periods and restorations a session issues, and
//! the check of a request's authority against the controller's.
use super::attachments::{Needs, Phase};
use climon2_core::wire::OperationalCode;

/// One uninterrupted period of control, numbered monotonically from 1.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct Period(pub u64);

/// One restoration, numbered monotonically from 1 across the session: the
/// first of a grant or a replacement within its period.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct Restoration(pub u64);

/// The control period and restoration that a controller's requests and
/// output carry. A restoration belongs to exactly one period.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Authority {
    pub period: Period,
    pub restoration: Restoration,
}

/// The controller's current authority and how far its restoration is.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Controlling {
    pub(super) authority: Authority,
    pub(super) phase: Phase,
    /// While a redraw catches it up, the restoration it was ready under.
    pub(super) open_since: Option<Restoration>,
}

impl Controlling {
    /// A request's authority must be current: an earlier period is stale, as
    /// is a superseded restoration of the current period. Then the
    /// restoration must be far enough along for what the request needs.
    /// A redraw changes nothing the controller asked for, so until it is
    /// ready again its requests go on under the restoration it was ready
    /// under, or any since (ADR 0027).
    pub(super) fn authorize(
        self,
        requested: Authority,
        needs: Needs,
    ) -> Result<Authorized, OperationalCode> {
        if requested.period != self.authority.period {
            return Err(OperationalCode::StalePeriod);
        }
        if self.redrawn(requested.restoration, needs) {
            return Ok(Authorized {
                authority: self.authority,
                ready: true,
            });
        }
        if requested.restoration != self.authority.restoration {
            return Err(OperationalCode::StaleRestoration);
        }
        if !needs.met(self.phase) {
            return Err(OperationalCode::NotReady);
        }
        Ok(Authorized {
            authority: self.authority,
            ready: self.phase == Phase::Ready,
        })
    }

    /// Whether a redraw leaves a request under `restoration` as it was.
    /// Ready is for the current restoration alone.
    fn redrawn(self, restoration: Restoration, needs: Needs) -> bool {
        let since = self.open_since.filter(|_| needs != Needs::Restored);
        since.is_some_and(|since| (since..=self.authority.restoration).contains(&restoration))
    }
}

/// The control a request has: the controller's current authority, and
/// whether it already confirmed readiness for that restoration.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Authorized {
    pub authority: Authority,
    pub ready: bool,
}

/// The most recently issued period and restoration. Both only increase and
/// never wrap: once either has issued its largest value, work that needs a
/// new one is refused before its effects (`resource_limit`).
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Issued {
    pub(super) period: Period,
    pub(super) restoration: Restoration,
}

/// A new period and its first restoration, not yet issued. Only
/// [`Issued::next_grant`] makes one, so a grant never reuses a counter.
pub(super) struct Fresh(Authority);

impl Issued {
    /// The authority of a new grant, unless a counter is exhausted.
    pub(super) fn next_grant(self) -> Option<Fresh> {
        Some(Fresh(Authority {
            period: Period(self.period.0.checked_add(1)?),
            restoration: Restoration(self.restoration.0.checked_add(1)?),
        }))
    }

    /// Issues a new period and its first restoration.
    pub(super) fn grant(&mut self, Fresh(authority): Fresh) -> Authority {
        self.period = authority.period;
        self.restoration = authority.restoration;
        authority
    }

    /// Whether a new restoration can still be issued.
    pub(super) fn can_restore(self) -> bool {
        self.restoration.0.checked_add(1).is_some()
    }

    /// A new restoration within `period`. Only a resize that
    /// [`Issued::can_restore`] admitted needs one, and nothing else issues
    /// a restoration before it is applied.
    pub(super) fn restore(&mut self, period: Period) -> Authority {
        self.restoration.0 = (self.restoration.0.checked_add(1))
            .expect("a resize needing a restoration is admitted only while one remains");
        Authority {
            period,
            restoration: self.restoration,
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::control::{tests::support::*, *};

    fn authorized(
        period: u64,
        restoration: u64,
        ready: bool,
    ) -> Result<Authorized, OperationalCode> {
        Ok(Authorized {
            authority: authority(period, restoration),
            ready,
        })
    }

    #[test]
    fn authorize_checks_membership_control_period_restoration_then_needs() {
        let mut control = session(&[A, B]);
        let current = authority(2, 2);
        let refused = |code| Err::<Authorized, _>(code);
        assert_eq!(
            control.authorize(C, current, Needs::Control),
            refused(OperationalCode::NotAttached)
        );
        assert_eq!(
            control.authorize(A, current, Needs::Control),
            refused(OperationalCode::NotController)
        );
        for stale in [authority(1, 1), authority(1, 2)] {
            assert_eq!(
                control.authorize(B, stale, Needs::Control),
                refused(OperationalCode::StalePeriod)
            );
        }
        assert_eq!(
            control.authorize(B, authority(2, 1), Needs::Control),
            refused(OperationalCode::StaleRestoration)
        );
        assert_eq!(
            control.authorize(B, current, Needs::Readiness),
            authorized(2, 2, true)
        );

        let restoring = granted(control.attach(C, host()).unwrap());
        assert_eq!(
            control.authorize(C, restoring, Needs::Control),
            authorized(3, 3, false)
        );
        for needs in [Needs::Restored, Needs::Readiness] {
            assert_eq!(
                control.authorize(C, restoring, needs),
                refused(OperationalCode::NotReady)
            );
        }
        control.restored(C, restoring);
        assert_eq!(
            control.authorize(C, restoring, Needs::Restored),
            authorized(3, 3, false)
        );
        assert_eq!(
            control.authorize(C, restoring, Needs::Readiness),
            refused(OperationalCode::NotReady)
        );
        assert_eq!(
            control.ready(C, restoring.restoration),
            [EnableInput { conn: C }]
        );
        assert_eq!(
            control.authorize(C, restoring, Needs::Restored),
            authorized(3, 3, true)
        );

        control.kill(K);
        assert_eq!(
            control.authorize(C, restoring, Needs::Control),
            refused(OperationalCode::SessionTerminating)
        );
        assert_eq!(
            control.authorize(K, restoring, Needs::Control),
            refused(OperationalCode::NotAttached)
        );
    }

    /// LIM-05 (Contract and Fault, pure decision): the last control period
    /// and restoration ID are issued, and then an attach, which needs a new
    /// pair, is refused with `resource_limit` without effects: no counter
    /// wraps or is reused, and the controller keeps its authority.
    #[test]
    fn the_last_counters_are_issued_then_an_attach_is_refused_without_effects() {
        let mut control = issued(LAST - 1, LAST - 1);
        assert_eq!(
            control.attach(A, host()).unwrap(),
            [Admit { conn: A }, grant(A, (LAST, LAST), host(), Attach)]
        );
        let refused = Err(OperationalCode::ResourceLimit);
        assert_eq!(control.attach(B, host()), refused);
        assert_eq!(control.snapshot(), state(Attached, 1, true));
        assert_eq!(control.controlling(A), controlling(LAST, LAST, RESTORING));
        assert_eq!(control.controlling(B), Err(OperationalCode::NotAttached));
    }

    /// LIM-05 (pure decision): a grant needs a new restoration ID as well as
    /// a new period, so an exhausted restoration counter refuses it even
    /// with periods left.
    #[test]
    fn an_exhausted_restoration_counter_refuses_a_grant_with_periods_left() {
        let mut control = issued(7, LAST);
        let refused = Err(OperationalCode::ResourceLimit);
        assert_eq!(control.attach(A, host()), refused);
        assert_eq!(control.snapshot(), state(Starting, 0, false));
    }

    /// LIM-05 (pure decision): once exhausted, an Acquire that needs a new
    /// period, by a non-controlling attachment or a registration, is
    /// refused with `resource_limit` without effects, while the
    /// controller's own Acquire still keeps its authority.
    #[test]
    fn an_acquire_that_needs_new_counters_is_refused_once_they_are_exhausted() {
        let mut control = with_attachments(issued(LAST - 2, LAST - 2), &[A, B]);
        control.register(M);
        let refused = (Err(OperationalCode::ResourceLimit), Vec::new());
        assert_eq!(control.acquire(A), refused);
        assert_eq!(control.acquire(M), refused);
        assert_eq!(control.acquire(A).1, NONE);
        let kept = Acquisition {
            changed: false,
            authority: authority(LAST, LAST),
        };
        assert_eq!(control.acquire(B), (Ok(kept), Vec::new()));
        assert_eq!(
            control.controlling(B),
            controlling(LAST, LAST, Phase::Ready)
        );
    }

    /// LIM-05 (pure decision, at the limit and one past): a resize before
    /// readiness that needs a replacement restoration takes the last
    /// restoration ID; the next such resize is refused with
    /// `resource_limit` and not recorded, while one that needs no new
    /// restoration is still accepted.
    #[test]
    fn a_resize_that_needs_a_new_restoration_is_refused_once_none_remains() {
        let mut control = issued(5, LAST - 2);
        assert_eq!(
            granted(control.attach(A, host()).unwrap()),
            authority(6, LAST - 1)
        );
        control.apply_pending();
        assert_eq!(control.resize(A, size(100, 30)), Ok(()));
        let replaced = Restore {
            conn: A,
            authority: authority(6, LAST),
            host: size(100, 30),
        };
        let resized = ResizeSession {
            size: size(100, 30),
        };
        assert_eq!(control.apply_pending(), [resized, replaced]);
        assert_eq!(
            control.resize(A, size(90, 30)),
            Err(OperationalCode::ResourceLimit)
        );
        assert_eq!(control.apply_pending(), NONE);
        assert_eq!(control.controlling(A), controlling(6, LAST, RESTORING));
        assert_eq!(control.resize(A, size(100, 30)), Ok(()));
        restore(&mut control, A, authority(6, LAST));
        assert_eq!(control.resize(A, size(90, 30)), Ok(()));
        let host_only = [
            ResizeSession { size: size(90, 30) },
            ResizeHost {
                conn: A,
                host: size(90, 30),
            },
        ];
        assert_eq!(control.apply_pending(), host_only);
    }

    /// LIM-05 (pure decision): only the controller's own restoration can
    /// need a new restoration ID, so once none remains a non-controlling
    /// attachment's host size is still recorded.
    #[test]
    fn once_exhausted_only_the_controllers_resize_is_refused() {
        let mut control = issued(LAST - 2, LAST - 2);
        control.attach(A, host()).unwrap();
        assert_eq!(
            granted(control.attach(B, host()).unwrap()),
            authority(LAST, LAST)
        );
        control.apply_pending();
        assert_eq!(control.resize(A, size(100, 30)), Ok(()));
        assert_eq!(
            control.resize(B, size(100, 30)),
            Err(OperationalCode::ResourceLimit)
        );
        assert_eq!(control.apply_pending(), NONE);
    }

    /// LIM-05 (pure decision): a ready canonical controller's resize to a
    /// new geometry needs a new restoration, so it is refused once none
    /// remains; one that keeps the geometry is accepted.
    #[test]
    fn a_canonical_resize_to_a_new_geometry_is_refused_once_no_restoration_remains() {
        let mut control = issued(LAST - 1, LAST - 1);
        control.register(M);
        assert_eq!(granted(control.acquire(M).1), authority(LAST, LAST));
        control.apply_pending();
        restore(&mut control, M, authority(LAST, LAST));
        assert_eq!(
            control.resize(M, size(100, 30)),
            Err(OperationalCode::ResourceLimit)
        );
        assert_eq!(control.apply_pending(), NONE);
        assert_eq!(control.resize(M, host()), Ok(()));
        assert_eq!(control.apply_pending(), NONE);
        assert!(control.admits_input(M));
    }
}
