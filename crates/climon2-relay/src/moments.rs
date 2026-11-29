//! How the relay's screen gives moments and spans of time: how long a hub
//! monitor has been linked or a link has been lost (RT6-8), how long an
//! invitation has left (RT10), and the day a hub monitor paired or last
//! linked (RT12), in UTC, as `climon2-core` works it out; and when each
//! event line happened, in the relay machine's local time (R5).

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

/// The day a moment falls on in UTC, as `2026-11-28`.
pub(crate) use climon2_core::calendar::date;

/// How many seconds local time is ahead of UTC at a moment, in seconds
/// since the Unix epoch; behind is negative.
pub(crate) type Offset = fn(u64) -> i64;

/// When an event line at `wall` happened, as the events pane shows it at
/// `now` (R5): its local time of day, `HH:MM:SS`, after its local date when
/// that is earlier than today's, both in seconds since the Unix epoch
/// with `offset` the local time's.
pub(crate) fn stamp(wall: u64, now: u64, offset: Offset) -> String {
    let local = |at: u64| at.saturating_add_signed(offset(at));
    let (then, today) = (local(wall), local(now));
    let day = then % 86_400;
    let time = format!("{:02}:{:02}:{:02}", day / 3600, day / 60 % 60, day % 60);
    if then / 86_400 < today / 86_400 {
        return format!("{} {time}", date(then));
    }
    time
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

    /// 23:59:59 UTC on 2026-11-28.
    const LATE: u64 = 20_785 * 86_400 + 86_399;

    /// LOG-02 (R5): a line of today shows its time; one of an earlier day,
    /// its date too, each in local time, however far ahead of or behind
    /// UTC that is.
    #[test]
    fn an_event_line_shows_its_local_time_and_its_date_once_a_day_has_passed() {
        let utc: Offset = |_| 0;
        assert_eq!(stamp(LATE, LATE, utc), "23:59:59");
        assert_eq!(stamp(LATE, LATE + 1, utc), "2026-11-28 23:59:59");
        assert_eq!(stamp(LATE + 1, LATE + 1, utc), "00:00:00");
        let tokyo: Offset = |_| 9 * 3600;
        assert_eq!(stamp(LATE, LATE, tokyo), "08:59:59");
        assert_eq!(stamp(LATE - 9 * 3600, LATE - 9 * 3600, tokyo), "23:59:59");
        assert_eq!(
            stamp(LATE - 9 * 3600, LATE - 9 * 3600 + 1, tokyo),
            "2026-11-28 23:59:59"
        );
        let new_york: Offset = |_| -5 * 3600;
        assert_eq!(stamp(LATE, LATE, new_york), "18:59:59");
        assert_eq!(
            stamp(LATE, LATE + 5 * 3600 + 1, new_york),
            "2026-11-28 18:59:59"
        );
        // The offset is each moment's own: a line from before a change of
        // summer time keeps the time it had.
        let changed: Offset = |at| if at < LATE { 3600 } else { 0 };
        assert_eq!(stamp(LATE - 7200, LATE, changed), "22:59:59");
        assert_eq!(stamp(0, 0, |_| -3600), "00:00:00", "never before the epoch");
    }
}
