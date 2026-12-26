//! What a web view did with a session, as it is recorded (resolution
//! #1132, items 3, 9 and 14; resolution #1263, item 29).
//!
//! A session that a web view shows, one that passes between two web
//! views, control that is gained or lost, a Kill or a Delete that a user
//! confirmed and a clipboard copy that was handed over are one record
//! each. It names the paired browser by its name and its browser ID and
//! the session by its session reference, and holds nothing else of the
//! session: not its name, its command, its folder, its title, or
//! anything it wrote or was sent. None of it is printed on the terminal.
use super::Records;
use crate::{
    clock::Now,
    showing::{Activity, What},
};

/// What is recorded of a request that was refused: the protocol's word
/// for why.
fn word(code: crate::asked::Code) -> String {
    let word = serde_json::to_value(code).unwrap_or_default();
    word.as_str().unwrap_or_default().to_owned()
}

/// What a Delete that a user confirmed is called: a Kill when it ends the
/// session's program.
fn asked(kill: bool) -> &'static str {
    if kill { "kill" } else { "delete" }
}

/// What is recorded of `what`, which is how a web view stands towards a
/// session from now on.
fn stood(what: &What) -> &'static str {
    match what {
        What::Shown => "session shown",
        What::Gained => "control gained",
        _ => "control lost",
    }
}

impl Records {
    /// The web view of a paired browser did `activity`, which the
    /// library's thread said by `now`.
    pub(crate) fn acted(&mut self, now: Now, activity: &Activity) {
        let Activity { by, session, what } = activity;
        let (browser, id) = (&by.name, &by.id);
        let session = session.as_deref();
        match what {
            What::Taken(from) => {
                let (from, from_id) = (&from.name, &from.id);
                tracing::info!(%browser, %id, session, %from, %from_id, "session taken");
            }
            What::Asked { kill, refused } => {
                let (asked, refused) = (asked(*kill), refused.map(word));
                tracing::info!(%browser, %id, session, refused, "{asked} requested");
            }
            What::Pulled(bytes) => {
                tracing::info!(%browser, %id, session, bytes, "clipboard copy pulled");
            }
            stands => {
                let said = stood(stands);
                tracing::info!(%browser, %id, session, "{said}");
            }
        }
        self.tell_trouble(now);
    }
}

#[cfg(test)]
mod tests {
    // WLOG-02 and WLOG-05 of the web monitor acceptance documents, in the
    // crate: what is recorded of a session, and that none of it is
    // printed. Each expectation is written from resolution #1132, items 3
    // and 14, and resolution #1263, item 29.
    use super::super::tests::{after, recorded};
    use super::*;
    use crate::{asked::Code, linking::Who, linking::tests::who, supplied::Supplied};

    fn desk() -> Who {
        Who {
            id: "77aa01ff".to_owned(),
            name: Supplied::new("Desk"),
        }
    }

    /// What each record of `log` says after its level.
    fn said(log: &str) -> Vec<&str> {
        let records = log.lines();
        records
            .map(|record| record.split_once(" INFO ").expect("at INFO").1)
            .map(|record| record.split_once(": ").map_or(record, |(_, said)| said))
            .collect()
    }

    /// Each thing a web view did with a session is one record at INFO
    /// with the browser, its browser ID and the session reference, and a
    /// take names the browser it was taken from too. Nothing is printed.
    #[test]
    fn wlog_02_each_activity_is_one_record_and_no_line() {
        let asked = |kill, refused| What::Asked { kill, refused };
        let all = [
            What::Shown,
            What::Gained,
            What::Lost,
            What::Taken(desk()),
            asked(true, None),
            asked(false, Some(Code::Conflict)),
            What::Pulled(4096),
        ];
        let (log, printed) = recorded(usize::MAX, |records| {
            for what in all {
                let activity = Activity {
                    by: who(),
                    session: Some("laptop/0b7c".to_owned()),
                    what,
                };
                records.acted(after(0), &activity);
            }
        });
        const BY: &str = "browser=\"Phone\" id=5f2c91ab session=\"laptop/0b7c\"";
        let expected = [
            format!("session shown {BY}"),
            format!("control gained {BY}"),
            format!("control lost {BY}"),
            format!("session taken {BY} from=\"Desk\" from_id=77aa01ff"),
            format!("kill requested {BY}"),
            format!("delete requested {BY} refused=\"conflict\""),
            format!("clipboard copy pulled {BY} bytes=4096"),
        ];
        assert_eq!(said(&log), expected, "{log}");
        assert_eq!(printed, "", "no session activity is printed");
    }

    /// A request for a session that is not in the list is recorded
    /// without a session: what it named is the browser's own text.
    #[test]
    fn wlog_02_a_request_for_no_listed_session_names_none() {
        let (log, _) = recorded(usize::MAX, |records| {
            let activity = Activity {
                by: who(),
                session: None,
                what: What::Asked {
                    kill: true,
                    refused: Some(Code::Gone),
                },
            };
            records.acted(after(0), &activity);
        });
        let expected = "kill requested browser=\"Phone\" id=5f2c91ab refused=\"gone\"";
        assert_eq!(said(&log), [expected], "{log}");
    }

    /// D13: a log that cannot take the record is told of on the terminal.
    #[test]
    fn a_log_that_cannot_take_the_record_is_told_of() {
        let (_, printed) = recorded(1, |records| {
            for _ in 0..2 {
                let activity = Activity {
                    by: who(),
                    session: Some("0b7c".to_owned()),
                    what: What::Shown,
                };
                records.acted(after(0), &activity);
            }
        });
        assert!(printed.contains("the log cannot be written"), "{printed}");
    }
}
