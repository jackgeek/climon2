//! When a pairing is close to its end (resolution #927, item 13): three
//! days before it ends without use, its browser is warned once, where it
//! has notifications on ([`crate::push`]).
//!
//! - A pairing ends when it was not used for its life, counted from its
//!   last use as the file has it ([`Paired::ended`]). It is close to its
//!   end from [`WARNED`] before that moment until that moment.
//! - What is left is said in whole days ([`DaysLeft`]). It is not rounded up, so
//!   nobody is told of more time than there is, but for the hour of
//!   [`LATE`]: a web monitor that ran all the time, and looks a moment after
//!   the three days began, still says three.
//! - Where a pairing's whole life is no longer than [`WARNED`], it is never
//!   close to its end: the warning would say what is not so.
use super::{Life, Paired};
use std::time::Duration;

const HOUR: u64 = 60 * 60;
const DAY: u64 = 24 * HOUR;
/// How long before its end a pairing is close to it.
pub(crate) const WARNED: Duration = Duration::from_secs(3 * DAY);
/// How much of a day may be over, in seconds, while it is still counted.
const LATE: u64 = HOUR;

/// How long a pairing that is close to its end still has.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum DaysLeft {
    ThreeDays,
    TwoDays,
    OneDay,
    /// Less than a day.
    Hours,
}

impl DaysLeft {
    /// What `seconds` are, of [`WARNED`] at most.
    fn of(seconds: u64) -> Self {
        match (seconds + LATE) / DAY {
            0 => Self::Hours,
            1 => Self::OneDay,
            2 => Self::TwoDays,
            _ => Self::ThreeDays,
        }
    }
}

impl Paired {
    /// What it has left at the wall-clock time `now`, where a pairing lasts
    /// `life` without use, if it is close to its end: it ends in [`WARNED`]
    /// or less, and has not ended.
    pub(crate) fn ends_soon(&self, life: Life, now: Duration) -> Option<DaysLeft> {
        if life.seconds <= WARNED.as_secs() {
            return None;
        }
        let unused = now.as_secs().saturating_sub(self.last_used());
        let left = life.seconds.checked_sub(unused)?;
        (1..=WARNED.as_secs())
            .contains(&left)
            .then(|| DaysLeft::of(left))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{key::tests::BASE_POINT, pairing::tests::browser};

    /// When the pairing of these tests was last used.
    const USED: u64 = 1_797_498_720;

    fn at(seconds: u64) -> Duration {
        Duration::from_secs(USED + seconds)
    }

    /// WPUSH-08 (N13): a pairing is close to its end from three days
    /// before it, to the second, until it has ended.
    #[test]
    fn wpush_08_a_pairing_is_close_to_its_end_three_days_before_it() {
        let paired = Paired::at(browser(BASE_POINT, "Phone"), USED);
        let life = Life::days(30);
        assert_eq!(paired.ends_soon(life, at(0)), None);
        assert_eq!(paired.ends_soon(life, at(27 * DAY - 1)), None);
        assert!(paired.ends_soon(life, at(27 * DAY)).is_some());
        assert!(paired.ends_soon(life, at(30 * DAY - 1)).is_some());
        assert_eq!(paired.ends_soon(life, at(30 * DAY)), None, "it has ended");
        assert_eq!(paired.ends_soon(life, at(400 * DAY)), None);
        assert_eq!(paired.ends_soon(life, Duration::ZERO), None, "used later");
        let week = Life::days(7);
        assert_eq!(paired.ends_soon(week, at(4 * DAY - 1)), None);
        assert!(paired.ends_soon(week, at(4 * DAY)).is_some());
    }

    /// WPUSH-08 (#2285): what is left is said in whole days, and never as
    /// more than there is but for an hour: a web monitor that looks a moment
    /// late still says three days. Less than one day is no day.
    #[test]
    fn wpush_08_what_is_left_is_said_in_whole_days() {
        let paired = Paired::at(browser(BASE_POINT, "Phone"), USED);
        let said = |before: u64| paired.ends_soon(Life::days(30), at(30 * DAY - before));
        for (before, left) in [
            (3 * DAY, DaysLeft::ThreeDays),
            (3 * DAY - 1, DaysLeft::ThreeDays),
            (3 * DAY - HOUR, DaysLeft::ThreeDays),
            (3 * DAY - HOUR - 1, DaysLeft::TwoDays),
            (2 * DAY, DaysLeft::TwoDays),
            (2 * DAY - HOUR, DaysLeft::TwoDays),
            (2 * DAY - HOUR - 1, DaysLeft::OneDay),
            (DAY, DaysLeft::OneDay),
            (DAY - HOUR, DaysLeft::OneDay),
            (DAY - HOUR - 1, DaysLeft::Hours),
            (1, DaysLeft::Hours),
        ] {
            assert_eq!(said(before), Some(left), "{before}");
        }
        assert_eq!(said(3 * DAY + 1), None);
        assert_eq!(said(0), None, "it has ended");
    }

    /// A life of three days or less has no time that is three days before
    /// its end and after its beginning: such a pairing is never close to
    /// its end.
    #[test]
    fn wpush_08_a_pairing_of_three_days_or_less_is_never_close_to_its_end() {
        let paired = Paired::at(browser(BASE_POINT, "Phone"), USED);
        for days in [1, 2, 3] {
            let life = Life::days(days);
            for seconds in [0, 1, DAY, u64::from(days) * DAY - 1, 3 * DAY] {
                assert_eq!(
                    paired.ends_soon(life, at(seconds)),
                    None,
                    "{days} {seconds}"
                );
            }
        }
        assert!(paired.ends_soon(Life::days(4), at(DAY)).is_some());
    }
}
