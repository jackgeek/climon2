//! When a pairing is close to its end (resolution #927, item 13): three
//! days before it ends without use, its browser is warned once, where it
//! has notifications on ([`crate::push`]).
//!
//! - A pairing ends when it was not used for its life, counted from its
//!   last use as the file has it ([`Paired::ended`]). It is close to its
//!   end from [`WARNED`] before that moment until that moment.
//! - Where a pairing's whole life is no longer than [`WARNED`], it is never
//!   close to its end: the warning would say what is not so.
use super::{Life, Paired};
use std::time::Duration;

/// How long before its end a pairing is close to it.
pub(crate) const WARNED: Duration = Duration::from_secs(3 * 24 * 60 * 60);

impl Paired {
    /// Whether it is close to its end at the wall-clock time `now`, where
    /// a pairing lasts `life` without use: it ends in [`WARNED`] or less,
    /// and has not ended.
    pub(crate) fn ends_soon(&self, life: Life, now: Duration) -> bool {
        if life.seconds <= WARNED.as_secs() {
            return false;
        }
        let unused = now.as_secs().saturating_sub(self.last_used());
        let soon = life.seconds - WARNED.as_secs();
        unused >= soon && unused < life.seconds
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{key::tests::BASE_POINT, pairing::tests::browser};

    const DAY: u64 = 24 * 60 * 60;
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
        assert!(!paired.ends_soon(life, at(0)));
        assert!(!paired.ends_soon(life, at(27 * DAY - 1)));
        assert!(paired.ends_soon(life, at(27 * DAY)));
        assert!(paired.ends_soon(life, at(30 * DAY - 1)));
        assert!(!paired.ends_soon(life, at(30 * DAY)), "it has ended");
        assert!(!paired.ends_soon(life, at(400 * DAY)));
        assert!(!paired.ends_soon(life, Duration::ZERO), "used later");
        let week = Life::days(7);
        assert!(!paired.ends_soon(week, at(4 * DAY - 1)));
        assert!(paired.ends_soon(week, at(4 * DAY)));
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
                assert!(!paired.ends_soon(life, at(seconds)), "{days} {seconds}");
            }
        }
        assert!(paired.ends_soon(Life::days(4), at(DAY)));
    }
}
