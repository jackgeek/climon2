//! Fades (#911; docs/tui/drawers.md, "Animation"): when a change of a
//! covering drawer or of the annotations editor shows its old text fading,
//! its edge moving and its new text fading in, and how far each covered
//! cell has faded. Pure: every moment is an [`Instant`] the caller passes.
//!
//! A drawer that covers the session never resizes it, so unlike a slide
//! ([`super::slide::Extent`]) a change here only says what to draw.
use ratatui::{buffer::Buffer, layout::Rect};
use std::time::{Duration, Instant};

/// How long each step of a change takes: the old text fading out, the
/// edge moving, the new text fading in. A step of no time is skipped.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct Times {
    pub(crate) out: Duration,
    pub(crate) slide: Duration,
    pub(crate) into: Duration,
}

impl Times {
    /// Only the edge moving: a drawer that appears or leaves, or the
    /// editor growing or shrinking back.
    pub(super) fn slide(self) -> Self {
        Self {
            out: Duration::ZERO,
            into: Duration::ZERO,
            ..self
        }
    }

    /// No step takes any time: animations are off.
    pub(super) fn is_zero(self) -> bool {
        (self.out + self.slide + self.into).is_zero()
    }
}

/// Where a change is at a moment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Phase {
    /// The old text has faded this share (0 to 1) of the way out.
    Out(f64),
    /// The edge is at this many cells.
    Moving(u16),
    /// The new text is still this share (1 to 0) faded.
    In(f64),
    /// It is over.
    Done,
}

/// One change of an edge's place along its axis, in cells.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Timeline {
    from: u16,
    to: u16,
    started: Instant,
    times: Times,
}

impl Timeline {
    pub(super) fn new((from, to): (u16, u16), now: Instant, times: Times) -> Self {
        Self {
            from,
            to,
            started: now,
            times,
        }
    }

    /// Where the change is at `now`: fading out, then moving in proportion
    /// to the time elapsed, then fading in.
    pub(super) fn at(&self, now: Instant) -> Phase {
        let Times { out, slide, into } = self.times;
        let elapsed = now.saturating_duration_since(self.started);
        if elapsed < out {
            return Phase::Out(share(elapsed, out));
        }
        let moved = elapsed - out;
        if moved < slide {
            let (from, to) = (f64::from(self.from), f64::from(self.to));
            return Phase::Moving((from + (to - from) * share(moved, slide)) as u16);
        }
        let arrived = moved - slide;
        if arrived < into {
            return Phase::In(1.0 - share(arrived, into));
        }
        Phase::Done
    }

    /// Where the edge shows at `now`.
    pub(super) fn shown(&self, now: Instant) -> u16 {
        match self.at(now) {
            Phase::Out(_) => self.from,
            Phase::Moving(cells) => cells,
            _ => self.to,
        }
    }

    /// The nearer and the farther of its two ends.
    pub(super) fn span(&self) -> (u16, u16) {
        (self.from.min(self.to), self.from.max(self.to))
    }
}

/// `part` as a share of `whole`, which is not zero.
fn share(part: Duration, whole: Duration) -> f64 {
    part.as_secs_f64() / whole.as_secs_f64()
}

/// How far a covered cell `at` cells along the axis has faded while the
/// edge is at `edge`, for a change whose nearer end is `base`: a cell is
/// unfaded while the edge is at the nearer end and wholly faded once the
/// edge reaches it, so each cell fades as the edge comes to it, and closing
/// reverses it.
pub(super) fn reached(edge: u16, base: u16, at: u16) -> f64 {
    let travelled = f64::from(edge.saturating_sub(base));
    let distance = f64::from(at.saturating_sub(base));
    if distance == 0.0 {
        return 0.0;
    }
    (travelled / distance).min(1.0)
}

/// The axis an edge moves along.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Axis {
    Columns,
    Rows,
}

/// Fades the cells of `region` that an edge at `edge`, moving along `axis`
/// from `base`, has yet to cover, each as far as [`reached`] says.
pub(super) fn ahead(
    buffer: &mut Buffer,
    region: Rect,
    (axis, edge, base): (Axis, u16, u16),
    colours: &crate::theme::Colours,
) {
    let region = region.intersection(buffer.area);
    for y in region.top()..region.bottom() {
        for x in region.left()..region.right() {
            let along = [x, y][usize::from(axis == Axis::Rows)];
            colours.fade(&mut buffer[(x, y)], reached(edge, base, along));
        }
    }
}

/// Fades every cell of `region` `share` of the way to the background.
pub(super) fn all(buffer: &mut Buffer, region: Rect, share: f64, colours: &crate::theme::Colours) {
    let region = region.intersection(buffer.area);
    for y in region.top()..region.bottom() {
        for x in region.left()..region.right() {
            colours.fade(&mut buffer[(x, y)], share);
        }
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    fn ms(start: Instant, ms: u64) -> Instant {
        start + Duration::from_millis(ms)
    }

    pub(in crate::screen) const TIMES: Times = Times {
        out: Duration::from_millis(100),
        slide: Duration::from_millis(150),
        into: Duration::from_millis(100),
    };

    /// DRW-11 (pure supplement, #911): between small and large the old
    /// text fades out over 100 ms, the edge then moves from 12 to 40 cells
    /// over 150 ms in proportion to the time elapsed, and the new text
    /// fades in over 100 ms; a step of no time is skipped.
    #[test]
    fn a_change_fades_out_then_moves_then_fades_in() {
        let start = super::super::frame::tests::instant();
        let change = Timeline::new((12, 40), start, TIMES);
        let phases = [0, 50, 100, 175, 249, 250, 300, 350].map(|at| change.at(ms(start, at)));
        assert_eq!(
            phases,
            [
                Phase::Out(0.0),
                Phase::Out(0.5),
                Phase::Moving(12),
                Phase::Moving(26),
                Phase::Moving(39),
                Phase::In(1.0),
                Phase::In(0.5),
                Phase::Done,
            ]
        );
        assert_eq!(change.shown(ms(start, 50)), 12);
        assert_eq!(change.shown(ms(start, 175)), 26);
        assert_eq!(change.shown(ms(start, 300)), 40);
        assert_eq!(change.span(), (12, 40));
        let slide = Timeline::new((40, 0), start, TIMES.slide());
        assert_eq!(slide.at(ms(start, 75)), Phase::Moving(20));
        assert_eq!(slide.at(ms(start, 150)), Phase::Done);
        assert_eq!(slide.span(), (0, 40));
        assert!(Times::default().is_zero());
        assert!(!TIMES.slide().is_zero());
    }

    /// CHR-12 (pure supplement, #911): a covered cell is unfaded while the
    /// edge is at its start, half faded when the edge has come half way to
    /// it and wholly faded once the edge reaches it.
    #[test]
    fn a_cell_fades_as_the_edge_reaches_it() {
        assert_eq!(reached(0, 0, 10), 0.0);
        assert_eq!(reached(5, 0, 10), 0.5);
        assert_eq!(reached(10, 0, 10), 1.0);
        assert_eq!(reached(12, 12, 20), 0.0);
        assert_eq!(reached(16, 12, 20), 0.5);
        assert_eq!(reached(12, 12, 12), 0.0);
        assert_eq!(reached(30, 12, 20), 1.0);
    }
}
