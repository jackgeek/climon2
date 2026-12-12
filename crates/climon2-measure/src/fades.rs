//! #860's Measure case (#946; CHR-12, chrome.md "Animation"): at the frame
//! cap, on a 500x200 host with 100 sessions, drawer fades stay cheap, and
//! they are skipped when a frame overruns. What a run of the case shows of
//! the fades, and its findings. Everything here is pure.
//!
//! The monitor paints at most `monitor.limits.ui.fps` frames a second, and
//! skips a change's fades once a frame took longer than that interval
//! (#911), saying so in its log once per change. So "cheap" is that no
//! change's frame overran at the default cap on a host that answers the
//! colour queries. The skip itself is proven by the monitor's pure tests;
//! a run at the setting's highest cap records how often it happens there.

use crate::evaluate::Finding;
use climon2_core::config::Limits;

/// The highest `monitor.limits.ui.fps` the settings accept
/// (operational-limits.md, "UI, sampling and responsiveness").
pub const MOST_FPS: u32 = 120;

/// The default `monitor.limits.ui.fps`.
pub fn default_fps() -> u32 {
    Limits::default().cadence().fps
}

/// The message the monitor logs once per change whose frame overran.
pub const OVERRAN: &str = "frame overran; fades skipped until the change ends";

/// What one run showed of the sessions drawer's changes between small and
/// large.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Fades {
    /// The run's `monitor.limits.ui.fps`.
    pub fps: u32,
    /// Whether the host answered the colour queries, so the monitor could
    /// fade.
    pub colour_replies: bool,
    /// Changes measured.
    pub changes: u32,
    /// Changes during which the host showed a faded cell.
    pub faded: u32,
    /// Changes the monitor logged an overrun for: their fades were skipped
    /// from that frame on.
    pub overran: u32,
}

impl Fades {
    /// With colour replies at the default cap, a change whose frame
    /// overran (fades are not cheap there), and changes none of which
    /// showed a faded cell though not every one overran (nothing faded at
    /// all). Other runs are recorded with no target.
    pub fn findings(&self) -> Vec<Finding> {
        if !self.colour_replies || self.fps != default_fps() {
            return Vec::new();
        }
        let mut findings = Vec::new();
        if self.overran > 0 {
            findings.push(Finding::FadesOverran {
                overran: self.overran,
                changes: self.changes,
                fps: self.fps,
            });
        }
        if self.faded == 0 && self.overran < self.changes {
            findings.push(Finding::Unfaded {
                changes: self.changes,
            });
        }
        findings
    }

    /// How many changes the monitor's log `logged` says overran.
    pub fn overruns(logged: &str) -> u32 {
        u32::try_from(logged.matches(OVERRAN).count()).unwrap_or(u32::MAX)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fades(colour_replies: bool, fps: u32, faded: u32, overran: u32) -> Fades {
        Fades {
            fps,
            colour_replies,
            changes: 10,
            faded,
            overran,
        }
    }

    /// At the default cap of 30 with colour replies, any overrun is a
    /// finding, and so is a run where nothing faded while some change
    /// did not overrun; a run whose every change overran is only the
    /// overrun.
    #[test]
    fn fades_are_held_to_no_overrun_at_the_default_cap_with_colour_replies() {
        assert_eq!(default_fps(), 30);
        assert!(fades(true, 30, 10, 0).findings().is_empty());
        assert_eq!(
            fades(true, 30, 9, 1).findings(),
            [Finding::FadesOverran {
                overran: 1,
                changes: 10,
                fps: 30
            }]
        );
        assert_eq!(
            fades(true, 30, 0, 0).findings(),
            [Finding::Unfaded { changes: 10 }]
        );
        assert_eq!(fades(true, 30, 0, 10).findings().len(), 1);
    }

    /// At the highest cap, or without colour replies, the run is recorded
    /// with no target.
    #[test]
    fn other_runs_set_no_target() {
        assert!(fades(true, MOST_FPS, 0, 10).findings().is_empty());
        assert!(fades(false, 30, 0, 0).findings().is_empty());
    }

    /// Each logged overrun is one change's.
    #[test]
    fn the_log_counts_overruns() {
        let logged = format!(
            "x INFO climon2: monitor started\n\
             x INFO climon2: {OVERRAN} took_ms=41\n\
             x INFO climon2: {OVERRAN} took_ms=9\n"
        );
        assert_eq!(Fades::overruns(&logged), 2);
        assert_eq!(Fades::overruns(""), 0);
    }
}
