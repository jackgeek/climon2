//! How the relay's screen gives moments and spans of time: how long a hub
//! monitor has been linked or a link has been lost (RT6-8), how long an
//! invitation has left (RT10), and the day a hub monitor paired or last
//! linked (RT12), in UTC, as `climon2-core` works it out.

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

/// The day `wall`, in seconds since the Unix epoch, falls on in UTC, as
/// `2026-11-28`: as the hub monitor's `c2 monitor list` shows it too.
pub(crate) use climon2_core::pairing::utc_day as date;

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
}
