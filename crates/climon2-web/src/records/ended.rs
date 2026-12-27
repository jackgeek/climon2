//! A web view that ended, as it is recorded and printed (resolution #1132,
//! items 2, 12 and 14).
//!
//! Each web view's last record names its paired browser by its name and
//! its browser ID, says why its connection is over, with the close code if
//! the web monitor closed it, and holds its counters in that one line: how
//! long it was connected, the bytes and messages each way, the
//! restorations it was sent, how often its acknowledged window stalled,
//! how often input was discarded, and the notifications its browser was
//! sent meanwhile. They are numbers, and nothing of a session. When it was
//! the browser's last web view, the terminal says that the browser left.
use super::Records;
use crate::{
    clock::Now,
    views::{Counters, Ended},
};

impl Records {
    /// The web view `ended` is over at `now`.
    pub(crate) fn ended(&mut self, now: Now, ended: &Ended) {
        let Ended {
            browser,
            views,
            reason,
            counted,
        } = ended;
        let Counters {
            connected,
            received,
            sent,
            drawn,
            notifications,
        } = counted;
        let (name, id) = (&browser.browser.name, browser.id());
        tracing::info!(
            browser = %name,
            %id,
            reason = reason.word(),
            code = reason.code(),
            views,
            connected_ms = connected.as_millis(),
            received_bytes = received.bytes,
            received_messages = received.messages,
            sent_bytes = sent.bytes,
            sent_messages = sent.messages,
            restorations = drawn.restorations,
            window_stalls = drawn.stalls,
            input_discarded = drawn.discarded,
            notifications,
            "web view ended"
        );
        if *views == 0 {
            self.say(now, &format!("{name} ({id}) left"));
        }
        self.tell_trouble(now);
    }
}

#[cfg(test)]
mod tests {
    // WLOG-01 and WLOG-05 of the web monitor acceptance documents, in the
    // crate: what is recorded and printed of a web view that ended. Each
    // expectation is written from those rows and from resolution #1132,
    // items 2, 12 and 14.
    use super::super::tests::{after, recorded};
    use super::*;
    use crate::{
        browsers::Paired,
        key::tests::{BASE_POINT, ID_OF_BASE},
        pairing::tests::browser,
        views::Reason,
    };
    use std::time::Duration;

    const HOUR: u64 = 60 * 60;

    fn ended(views: usize, reason: Reason) -> Ended {
        use crate::views::{Carried, Drawn};
        let carried = |bytes, messages| Carried { bytes, messages };
        Ended {
            browser: Paired::at(browser(BASE_POINT, "My \"phone\"\u{1b}[2J"), 5),
            views,
            reason,
            counted: Counters {
                connected: Duration::from_millis(61_250),
                received: carried(11, 2),
                sent: carried(4096, 7),
                drawn: Drawn {
                    restorations: 3,
                    stalls: 1,
                    discarded: 5,
                },
                notifications: 6,
            },
        }
    }

    /// The record of `ended` without its date, and what was printed.
    fn left(ended: &Ended) -> (String, String) {
        let (log, printed) = recorded(usize::MAX, |records| records.ended(after(HOUR), ended));
        assert_eq!(log.lines().count(), 1, "{log}");
        let (_, record) = log
            .split_once(" INFO climon2_web::records::ended: ")
            .expect("INFO");
        (record.to_owned(), printed)
    }

    /// D2, D12: a web view that ended is one record with its browser's
    /// cleaned name and browser ID, its close reason, its close code and
    /// its counters, each under its own name.
    #[test]
    fn wlog_01_a_web_view_that_ended_is_one_record_with_its_reason_and_counters() {
        let (record, _) = left(&ended(1, Reason::Closed(4005)));
        assert_eq!(
            record,
            format!(
                "web view ended browser=\"My \\\"phone\\\"[2J\" id={ID_OF_BASE} \
                 reason=\"displaced\" code=4005 views=1 connected_ms=61250 received_bytes=11 \
                 received_messages=2 sent_bytes=4096 sent_messages=7 restorations=3 \
                 window_stalls=1 input_discarded=5 notifications=6\n"
            )
        );
        // One that the web monitor did not close has no close code.
        let (record, _) = left(&ended(1, Reason::Left));
        let (_, rest) = record.split_once(" reason=").unwrap();
        assert!(rest.starts_with("\"left\" views=1 connected_ms="), "{rest}");
    }

    /// D14: the terminal says that a browser left when its last web view
    /// ended, and nothing of one that leaves others behind.
    #[test]
    fn wlog_05_a_browsers_last_web_view_that_ends_is_one_line() {
        let line =
            format!("2026-12-23 01:05:09 c2 web: \"My \\\"phone\\\"[2J\" ({ID_OF_BASE}) left\n");
        assert_eq!(left(&ended(0, Reason::Left)).1, line);
        assert_eq!(left(&ended(0, Reason::Closed(4002))).1, line);
        assert_eq!(left(&ended(1, Reason::Left)).1, "");
        assert_eq!(left(&ended(2, Reason::Closed(4002))).1, "");
    }

    /// D13: a log that fails at this record is told of after the line.
    #[test]
    fn a_log_that_fails_at_an_ended_web_view_is_told() {
        let (_, printed) = recorded(0, |records| {
            records.ended(after(HOUR), &ended(0, Reason::Left));
        });
        let lines: Vec<&str> = printed.lines().collect();
        assert_eq!(lines.len(), 2, "{printed}");
        assert!(lines[0].ends_with(" left"), "{printed}");
        assert!(lines[1].contains("the log cannot be written"), "{printed}");
    }
}
