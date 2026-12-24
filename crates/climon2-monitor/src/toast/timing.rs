//! When a toast is drawn, held, faded and erased, at the timings its
//! consumer gives (#859): pure sums of durations.
use std::time::Duration;

/// How long a toast's border takes to draw, and to erase, how long its text
/// holds and how long it fades (`tui.animation_ms`, #859). A zero step is
/// immediate.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Timings {
    pub border: Duration,
    pub hold: Duration,
    pub fade: Duration,
}

impl Default for Timings {
    /// The accepted timings (selector document, "Toasts and bell").
    fn default() -> Self {
        Self {
            border: Duration::from_millis(400),
            hold: Duration::from_millis(2000),
            fade: Duration::from_millis(300),
        }
    }
}

/// When a toast's border is drawn, its text fades, its border starts
/// erasing, and it has gone, after it began.
#[derive(Debug, Eq, PartialEq)]
pub struct Schedule {
    pub drawn: Duration,
    pub fade: Duration,
    pub erase: Duration,
    pub end: Duration,
}

/// The schedule at `timings` of a toast whose full title was shown when
/// `titled` says and that was dismissed when `dismissed` says: drawn, its
/// title shown until it has been, held from then, faded and erased in
/// turn. Dismissed before its title was shown, it erases what was drawn at
/// once, as fast as it drew it; dismissed while held, its text fades at
/// once. Dismissed later, it was already disappearing.
pub fn schedule(
    timings: Timings,
    titled: Option<Duration>,
    dismissed: Option<Duration>,
) -> Schedule {
    let drawn = timings.border;
    match (titled, dismissed) {
        (Some(titled), dismissed) => {
            let fade = dismissed
                .unwrap_or(Duration::MAX)
                .min(titled + timings.hold);
            Schedule {
                drawn,
                fade,
                erase: fade + timings.fade,
                end: fade + timings.fade + timings.border,
            }
        }
        (None, Some(at)) => Schedule {
            drawn,
            fade: at,
            erase: at,
            end: at + at.min(drawn),
        },
        (None, None) => Schedule {
            drawn,
            fade: Duration::MAX,
            erase: Duration::MAX,
            end: Duration::MAX,
        },
    }
}

/// How a toast's text shows.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Text {
    Hidden,
    Shown,
    Faded,
}

/// How a toast's text shows `elapsed` after it began, by `schedule`: from
/// when its border is drawn until it fades, then faded until its border
/// starts erasing.
pub fn text(elapsed: Duration, schedule: &Schedule) -> Text {
    if !(schedule.drawn..schedule.erase).contains(&elapsed) {
        Text::Hidden
    } else if elapsed < schedule.fade {
        Text::Shown
    } else {
        Text::Faded
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    pub(crate) fn ms(millis: u64) -> Duration {
        Duration::from_millis(millis)
    }

    pub(crate) const DRAW: Duration = Duration::from_millis(400);
    pub(crate) const HOLD: Duration = Duration::from_millis(2000);
    pub(crate) const T: Timings = Timings {
        border: DRAW,
        hold: HOLD,
        fade: Duration::from_millis(300),
    };

    /// The default schedule of a toast titled and dismissed as given.
    pub(crate) fn at_default(titled: Option<Duration>, dismissed: Option<Duration>) -> Schedule {
        schedule(Timings::default(), titled, dismissed)
    }

    /// The schedule of a toast titled as it was drawn whose text fades at
    /// `fade`.
    pub(crate) fn fading(fade: Duration) -> Schedule {
        Schedule {
            drawn: DRAW,
            fade,
            erase: fade + ms(300),
            end: fade + ms(700),
        }
    }

    /// NOT-02 (pure supplement): the accepted timings, at each boundary and
    /// one before it, for a title written as soon as it is drawn: no text
    /// while the border draws for 400 ms, the text then holds for 2,000 ms,
    /// fades for 300 ms, and is hidden while the border erases for 400 ms.
    #[test]
    fn a_toast_shows_holds_and_fades_its_text_on_time() {
        let at = |millis| text(ms(millis), &at_default(Some(DRAW), None));
        assert_eq!(at(0), Text::Hidden);
        assert_eq!(at(399), Text::Hidden);
        assert_eq!(at(400), Text::Shown);
        assert_eq!(at(2399), Text::Shown);
        assert_eq!(at(2400), Text::Faded);
        assert_eq!(at(2699), Text::Faded);
        assert_eq!(at(2700), Text::Hidden);
        assert_eq!(
            at_default(Some(DRAW), None),
            Schedule {
                drawn: ms(400),
                fade: ms(2400),
                erase: ms(2700),
                end: ms(3100),
            }
        );
    }

    /// NOT-02 (pure supplement): an early dismissal while the border draws
    /// erases only what was drawn, from then, as fast as it drew; one while
    /// the text holds fades it at once, then erases; one while it fades or
    /// erases changes nothing.
    #[test]
    fn an_early_dismissal_ends_a_toast_early() {
        let drawing = at_default(None, Some(ms(200)));
        assert_eq!(
            drawing,
            Schedule {
                drawn: ms(400),
                fade: ms(200),
                erase: ms(200),
                end: ms(400),
            }
        );
        let titled = |dismissed| at_default(Some(DRAW), Some(ms(dismissed)));
        assert_eq!(at_default(None, Some(ms(399))).end, ms(798));
        assert_eq!(titled(400), fading(ms(400)));
        assert_eq!(titled(1000).end, ms(1700));
        let held = |millis| text(ms(millis), &titled(1000));
        assert_eq!(held(999), Text::Shown);
        assert_eq!(held(1000), Text::Faded);
        assert_eq!(held(1300), Text::Hidden);
        assert_eq!(titled(2399).end, ms(3099));
        for late in [2400, 2900, 5000] {
            assert_eq!(titled(late), at_default(Some(DRAW), None));
        }
    }
}
