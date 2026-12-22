//! Sizes: the session geometry a host size gives, and the sizes applied
//! last.
use super::Effect;
use climon2_core::protocol::TerminalSize;

/// The largest session geometry; larger hosts use Derived presentation.
const MAX_COLS: u16 = 500;
const MAX_ROWS: u16 = 200;
/// Alacritty's minimum width.
const MIN_COLS: u16 = 2;

/// The session geometry for a host with nonzero dimensions.
pub fn geometry(host: TerminalSize) -> TerminalSize {
    TerminalSize {
        cols: host.cols.clamp(MIN_COLS, MAX_COLS),
        rows: host.rows.min(MAX_ROWS),
    }
}

/// The controller's host size as last applied, and the session geometry it gave.
pub(super) struct Sizes {
    pub(super) host: TerminalSize,
    pub(super) session: TerminalSize,
}

impl Sizes {
    /// Returns `None` when `host` is already applied.
    pub(super) fn apply(&mut self, host: TerminalSize) -> Option<Vec<Effect>> {
        if host == self.host {
            return None;
        }
        let session = geometry(host);
        let resize = (session != self.session).then_some(Effect::ResizeSession { size: session });
        *self = Self { host, session };
        Some(resize.into_iter().collect())
    }
}

#[cfg(test)]
mod tests {
    use crate::control::{tests::support::*, *};

    #[test]
    fn a_zero_initial_size_falls_back_to_80x24() {
        assert_eq!(ordinary(size(0, 30)).session_size(), host());
    }

    #[test]
    fn session_geometry_is_clamped_to_the_budget() {
        assert_eq!(ordinary(size(501, 201)).session_size(), size(500, 200));
        assert_eq!(ordinary(size(500, 200)).session_size(), size(500, 200));
        assert_eq!(ordinary(size(1, 1)).session_size(), size(2, 1));
    }

    #[test]
    fn a_grant_applies_the_attaching_host_size_before_its_snapshot() {
        let mut control = ordinary(host());
        assert_eq!(
            control.attach(A, size(100, 30)).unwrap(),
            [Admit { conn: A }, grant(A, (1, 1), size(100, 30), Attach)]
        );
        assert_eq!(
            control.apply_pending(),
            [ResizeSession {
                size: size(100, 30)
            }]
        );
        assert_eq!(control.session_size(), size(100, 30));
    }

    #[test]
    fn a_resize_is_only_recorded_until_applied() {
        let mut control = session(&[A]);
        control.resize(A, size(100, 30)).unwrap();
        assert_eq!(control.session_size(), host());
        assert_eq!(
            control.apply_pending(),
            [
                ResizeSession {
                    size: size(100, 30)
                },
                ResizeHost {
                    conn: A,
                    host: size(100, 30)
                }
            ]
        );
        assert_eq!(control.session_size(), size(100, 30));
        assert!(control.admits_input(A));
        assert_eq!(control.controlling(A), controlling(1, 1, Phase::Ready));
    }

    #[test]
    fn a_burst_of_resizes_applies_only_the_latest_once() {
        let mut control = session(&[A]);
        control.resize(A, size(90, 30)).unwrap();
        control.resize(A, size(100, 40)).unwrap();
        control.resize(A, size(110, 50)).unwrap();
        assert_eq!(
            control.apply_pending(),
            [
                ResizeSession {
                    size: size(110, 50)
                },
                ResizeHost {
                    conn: A,
                    host: size(110, 50)
                }
            ]
        );
        assert_eq!(control.apply_pending(), NONE);
    }

    #[test]
    fn equal_and_zero_sized_resizes_apply_nothing() {
        let mut control = session(&[A]);
        control.resize(A, host()).unwrap();
        assert_eq!(control.apply_pending(), NONE);
        control.resize(A, size(0, 30)).unwrap();
        control.resize(A, size(100, 0)).unwrap();
        assert_eq!(control.apply_pending(), NONE);
    }

    #[test]
    fn a_non_controller_resize_is_only_remembered() {
        let mut control = session(&[A, B]);
        control.resize(A, size(100, 30)).unwrap();
        assert_eq!(control.apply_pending(), NONE);
        assert_eq!(
            control.acquire(A).1,
            [
                DiscardPendingInput { conn: B },
                ClosePaste,
                Release { conn: B },
                Revoke { conn: B },
                grant(A, (3, 3), size(100, 30), Acquire)
            ]
        );
        assert_eq!(
            control.apply_pending(),
            [ResizeSession {
                size: size(100, 30)
            }]
        );
    }

    #[test]
    fn hosts_beyond_the_budget_resize_the_host_but_clamp_the_session() {
        let mut control = session(&[A]);
        control.resize(A, size(600, 300)).unwrap();
        assert_eq!(
            control.apply_pending(),
            [
                ResizeSession {
                    size: size(500, 200)
                },
                ResizeHost {
                    conn: A,
                    host: size(600, 300)
                }
            ]
        );
        control.resize(A, size(700, 250)).unwrap();
        assert_eq!(
            control.apply_pending(),
            [ResizeHost {
                conn: A,
                host: size(700, 250)
            }]
        );
        control.resize(A, size(1, 1)).unwrap();
        assert_eq!(
            control.apply_pending(),
            [
                ResizeSession { size: size(2, 1) },
                ResizeHost {
                    conn: A,
                    host: size(1, 1)
                }
            ]
        );
    }

    #[test]
    fn a_resize_before_readiness_replaces_the_restoration_within_the_period() {
        let mut control = ordinary(host());
        let first = granted(control.attach(A, host()).unwrap());
        control.apply_pending();
        control.restored(A, first);
        control.resize(A, size(100, 30)).unwrap();
        assert_eq!(control.controlling(A), controlling(1, 1, Phase::Replacing));
        control.restored(A, first);
        assert_eq!(control.controlling(A), controlling(1, 1, Phase::Replacing));
        assert_eq!(control.ready(A, first.restoration), NONE);
        assert_eq!(
            control.apply_pending(),
            [
                ResizeSession {
                    size: size(100, 30)
                },
                Restore {
                    conn: A,
                    authority: authority(1, 2),
                    host: size(100, 30)
                }
            ]
        );
        assert_eq!(control.apply_pending(), NONE);
        assert_eq!(control.restore_deadline(A, first), NONE);
        assert_eq!(control.ready(A, Restoration(2)), NONE);
        restore(&mut control, A, authority(1, 2));
    }

    #[test]
    fn a_host_only_resize_before_readiness_replaces_the_restoration() {
        let mut control = ordinary(size(600, 300));
        assert_eq!(
            control.attach(A, size(600, 300)).unwrap(),
            [Admit { conn: A }, grant(A, (1, 1), size(600, 300), Attach)]
        );
        assert_eq!(control.apply_pending(), NONE);
        control.resize(A, size(700, 300)).unwrap();
        assert_eq!(
            control.apply_pending(),
            [Restore {
                conn: A,
                authority: authority(1, 2),
                host: size(700, 300)
            }]
        );
    }

    #[test]
    fn a_resize_to_the_restored_size_before_readiness_keeps_the_restoration() {
        let mut control = ordinary(host());
        let authority = granted(control.attach(A, host()).unwrap());
        control.apply_pending();
        control.resize(A, host()).unwrap();
        assert_eq!(control.apply_pending(), NONE);
        restore(&mut control, A, authority);
    }

    #[test]
    fn a_non_controller_resize_keeps_the_restoring_controllers_restoration() {
        let mut control = session(&[A]);
        let authority = granted(control.attach(B, host()).unwrap());
        control.apply_pending();
        control.resize(A, size(100, 30)).unwrap();
        assert_eq!(control.apply_pending(), NONE);
        restore(&mut control, B, authority);
    }

    #[test]
    fn resizes_outside_an_attached_session_are_ignored() {
        let mut control = ordinary(host());
        control.resize(A, size(100, 30)).unwrap();
        assert_eq!(control.apply_pending(), NONE);
        let mut control = session(&[A]);
        control.kill(K);
        control.resize(A, size(100, 30)).unwrap();
        assert_eq!(control.apply_pending(), NONE);
        assert_eq!(control.session_size(), host());
    }
}
