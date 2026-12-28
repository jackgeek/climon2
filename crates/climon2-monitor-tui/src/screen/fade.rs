//! Fades (#911; docs/tui/drawers.md, "Animation"): the sessions list's text
//! fades in where it opens and out before it goes. Pure: every moment is an
//! [`Instant`] the caller passes.
//!
//! A drawer that covers the session never resizes it, so unlike a slide
//! ([`super::slide::Extent`]) a fade here only says what to draw.
use ratatui::{buffer::Buffer, layout::Rect};
use std::time::{Duration, Instant};

/// A fade of the sessions list's text, in or out.
#[derive(Clone, Copy, Debug)]
pub(super) struct Fade {
    into: bool,
    started: Instant,
    lasts: Duration,
}

impl Fade {
    /// A fade `into` view or out of it, from `now`, that `lasts` so long;
    /// none if that is no time.
    pub(super) fn new(into: bool, now: Instant, lasts: Duration) -> Option<Self> {
        let fade = Self {
            into,
            started: now,
            lasts,
        };
        (!lasts.is_zero()).then_some(fade)
    }

    /// How far the text has faded away at `now`, 0 to 1; nothing once the
    /// fade is over.
    pub(super) fn at(&self, now: Instant) -> Option<f64> {
        let elapsed = now.saturating_duration_since(self.started);
        let share = elapsed.as_secs_f64() / self.lasts.as_secs_f64();
        let faded = [share, 1.0 - share][usize::from(self.into)];
        (elapsed < self.lasts).then_some(faded)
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
mod tests {
    use super::*;

    /// DRW-11 (pure supplement, #911): a fade out goes from nothing faded to
    /// all of it in proportion to the time elapsed, a fade in the other way,
    /// each over once its time is; one of no time is no fade.
    #[test]
    fn drw_11_a_fade_goes_with_the_time_elapsed_and_ends() {
        let start = super::super::frame::tests::instant();
        let ms = Duration::from_millis;
        let phases = |into| {
            let fade = Fade::new(into, start, ms(100)).unwrap();
            let hundredths = |share: f64| (share * 100.0).round() as u8;
            [0, 25, 75, 99, 100].map(|at| fade.at(start + ms(at)).map(hundredths))
        };
        assert_eq!(phases(false), [Some(0), Some(25), Some(75), Some(99), None]);
        assert_eq!(phases(true), [Some(100), Some(75), Some(25), Some(1), None]);
        assert!(Fade::new(true, start, Duration::ZERO).is_none());
    }
}
