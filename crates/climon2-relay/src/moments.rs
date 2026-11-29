//! How the relay's screen gives moments and spans of time: how long a hub
//! monitor has been linked or a link has been lost (RT6-8), how long an
//! invitation has left (RT10), and the day a hub monitor paired or last
//! linked (RT12), in UTC.

/// Each unit a span is given in, largest first, with the unit under it.
const UNITS: [(u64, &str, u64, &str); 3] = [
    (86_400, "d", 3600, "h"),
    (3600, "h", 60, "m"),
    (60, "m", 1, "s"),
];

/// A span of `seconds`, in its largest unit and the one under it: `45s`,
/// `3m 07s`, `2h 14m`, `3d 04h`.
pub(crate) fn span(seconds: u64) -> String {
    let unit = UNITS.iter().find(|(unit, ..)| seconds >= *unit);
    unit.map_or_else(
        || format!("{seconds}s"),
        |(unit, large, small, under)| {
            format!(
                "{}{large} {:02}{under}",
                seconds / unit,
                seconds % unit / small
            )
        },
    )
}

/// How long an invitation has left, `seconds`, as minutes and seconds:
/// `4:59`.
pub(crate) fn left(seconds: u64) -> String {
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

/// Days from 0000-03-01 to 1970-01-01 in the proleptic Gregorian calendar,
/// whose years are counted from March so that a leap day ends each one.
const EPOCH_DAYS: u64 = 719_468;
/// Days in 400 years, which repeat exactly.
const ERA_DAYS: u64 = 146_097;

/// The day `wall`, in seconds since the Unix epoch, falls on in UTC, as
/// `2026-11-28`.
pub(crate) fn date(wall: u64) -> String {
    let days = wall / 86_400 + EPOCH_DAYS;
    let (era, day_of_era) = (days / ERA_DAYS, days % ERA_DAYS);
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    // Months counted from March, 0 to 11.
    let from_march = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * from_march + 2) / 5 + 1;
    let month = (from_march + 2) % 12 + 1;
    let year = era * 400 + year_of_era + u64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_span_reads_in_its_largest_unit_and_the_one_under_it() {
        assert_eq!(span(0), "0s");
        assert_eq!(span(59), "59s");
        assert_eq!(span(60), "1m 00s");
        assert_eq!(span(187), "3m 07s");
        assert_eq!(span(3599), "59m 59s");
        assert_eq!(span(3600), "1h 00m");
        assert_eq!(span(2 * 3600 + 14 * 60 + 59), "2h 14m");
        assert_eq!(span(86_399), "23h 59m");
        assert_eq!(span(86_400), "1d 00h");
        assert_eq!(span(3 * 86_400 + 4 * 3600 + 3599), "3d 04h");
    }

    #[test]
    fn time_left_reads_as_minutes_and_seconds() {
        assert_eq!(left(300), "5:00");
        assert_eq!(left(299), "4:59");
        assert_eq!(left(61), "1:01");
        assert_eq!(left(9), "0:09");
        assert_eq!(left(0), "0:00");
    }

    /// Dates worked out by hand from the Gregorian rules: the epoch, the
    /// ends of months and years, leap days in a year divisible by 4, by
    /// 400 (the last day of an era) and none in 2100, which only 100
    /// divides.
    #[test]
    fn a_moment_falls_on_its_day_in_utc() {
        let day = |days: u64| date(days * 86_400);
        assert_eq!(date(0), "1970-01-01");
        assert_eq!(date(86_399), "1970-01-01");
        assert_eq!(date(86_400), "1970-01-02");
        assert_eq!(day(31), "1970-02-01");
        assert_eq!(day(58), "1970-02-28");
        assert_eq!(day(59), "1970-03-01");
        assert_eq!(day(364), "1970-12-31");
        assert_eq!(day(365), "1971-01-01");
        assert_eq!(day(789), "1972-02-29");
        assert_eq!(day(790), "1972-03-01");
        assert_eq!(day(10_956), "1999-12-31");
        assert_eq!(day(10_957), "2000-01-01");
        assert_eq!(day(11_016), "2000-02-29");
        assert_eq!(day(11_017), "2000-03-01");
        assert_eq!(day(20_420), "2025-11-28");
        assert_eq!(day(20_785), "2026-11-28");
        assert_eq!(day(47_540), "2100-02-28");
        assert_eq!(day(47_541), "2100-03-01");
        assert_eq!(day(157_113), "2400-02-29");
        assert_eq!(day(157_114), "2400-03-01");
    }
}
