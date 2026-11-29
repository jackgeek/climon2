//! The calendar day a moment falls on, as both ends of a monitor link show
//! when a pairing was made or last linked: the relay's screen (RT12) and
//! the hub monitor's links dialog (#474, items 2 and 3), in UTC.

/// Days from 0000-03-01 to 1970-01-01 in the proleptic Gregorian calendar,
/// whose years are counted from March so that a leap day ends each one.
const EPOCH_DAYS: u64 = 719_468;
/// Days in 400 years, which repeat exactly.
const ERA_DAYS: u64 = 146_097;

/// The day `wall`, in seconds since the Unix epoch, falls on in UTC, as
/// `2026-11-28`.
pub fn date(wall: u64) -> String {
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
