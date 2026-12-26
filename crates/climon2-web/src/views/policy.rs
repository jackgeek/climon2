//! What a web view reports of its content security policy (web view
//! protocol, `policy_violation`). A report has no answer, changes nothing
//! that a web view is told and is shown nowhere: it is a record of the
//! log, or one more in a number ([`crate::policy`]).
use super::{Member, News, Open};
use crate::{hello::Message, policy::Case, records};

impl Open {
    /// Takes `message` when it is a report of a policy violation by a
    /// web view of `browser`. Gives that it was taken, as an error, and
    /// otherwise the message back.
    pub(super) fn reports(
        &mut self,
        message: Message,
        browser: &Member,
        news: &mut News<'_>,
    ) -> Result<Message, bool> {
        match message {
            Message::PolicyViolation { directive, blocked } => {
                let case = Case::of(&directive, &blocked);
                let listed = news.violations.reported(&mut self.violations, case);
                if let Some(case) = listed {
                    records::policy_violation(&browser.paired.id(), &case);
                }
                Err(true)
            }
            other => Ok(other),
        }
    }
}

#[cfg(test)]
mod tests {
    // WREQ-17 of the web monitor acceptance documents, in the crate. Each
    // expectation is written from the web view protocol's page of
    // `policy_violation` and from resolution #1132, item 10.
    use super::super::tests::{AT, Frame, Hall, quiet, said};
    use crate::{
        clock::Now,
        hello::tests::HELLO,
        log::tests::{Held, logged},
        records::tests::unread,
        signin::tests::{HERE, paired_at},
        socket::tests::browser as reading,
    };
    use serde_json::{Value, json};
    use std::{net::TcpStream, time::Duration};
    use tungstenite::WebSocket;

    fn violation(directive: &str, blocked: &str) -> Value {
        json!({ "type": "policy_violation", "directive": directive, "blocked": blocked })
    }

    /// The one web view's browser sends `messages`, and a turn reads them.
    fn sends(hall: &mut Hall, browser: &WebSocket<TcpStream>, messages: &[Value]) {
        let messages = messages.iter();
        let messages = messages.map(|message| Frame::text(message.to_string()));
        hall.sent(browser.get_ref(), messages.collect(), AT);
    }

    /// The records of `log`, each from its message on.
    fn records(log: &str) -> Vec<&str> {
        let record = |line| {
            let line: &str = line;
            assert!(line.contains(" INFO "), "{line}");
            let at = line.find("policy violation").expect(line);
            &line[at..]
        };
        log.lines().map(record).collect()
    }

    /// Each record of `log`, which is of a violation of the protocol, from
    /// what it says on.
    fn broken(log: &str) -> Vec<&str> {
        let record = |line| {
            let line: &str = line;
            &line[line.find("protocol violation").expect(line)..]
        };
        log.lines().map(record).collect()
    }

    /// What is recorded of a violation of the protocol by these tests' web
    /// view: its browser, and nothing it sent.
    fn the_violation() -> String {
        format!("protocol violation browser=\"Phone\" id={}", id())
    }

    /// The browser ID of these tests' web view.
    fn id() -> String {
        paired_at(HERE, "Phone").browser.key.browser_id()
    }

    fn reported(directive: &str, blocked: &str) -> String {
        format!(
            "policy violation reported browser=\"{}\" directive=\"{directive}\" blocked=\"{blocked}\"",
            id()
        )
    }

    /// The count that leaves at the first whole minute of `hall`.
    fn counted(hall: &mut Hall) {
        let minute = Now {
            monotonic: Duration::from_secs(60),
            wall: Duration::from_secs(60),
        };
        let started = Now {
            monotonic: Duration::ZERO,
            wall: Duration::ZERO,
        };
        unread(started).violations(minute, &mut hall.violations);
    }

    /// WREQ-17 (A10, D10): a web view that reports a violation twice in
    /// one way and once in another, with control characters and a path in
    /// what was blocked, leaves one record for each case, cleaned and
    /// without the path, and then a number. It is told nothing, no other
    /// web view is, and it stays.
    #[test]
    fn wreq_17_each_case_is_one_cleaned_record_and_then_a_count() {
        let mut hall = Hall::new();
        let mut browser = hall.opened();
        let held = Held::with_room(usize::MAX);
        logged(&held, |_| {
            let first = violation("img-src", "https://oth\u{1b}er.example/a\r\npath?q#f");
            let second = violation("connect-src", "wss://other.example:8443");
            let again = violation("img-src", "https://other.example/another");
            sends(&mut hall, &browser, &[first, second, again]);
            assert!(quiet(browser.get_ref()), "a report has no answer");
            counted(&mut hall);
        });
        let log = held.text();
        assert_eq!(
            records(&log),
            [
                reported("img-src", "https://other.example"),
                reported("connect-src", "wss://other.example:8443"),
                "policy violations counted count=1".to_owned(),
            ],
            "{log}"
        );
        assert!(!log.contains("path") && !log.contains("another"), "{log}");
        assert!(!log.contains("Phone"), "{log}");
        assert_eq!(hall.views.len(), 1);
        sends(&mut hall, &browser, &[json!({ "type": "ping" })]);
        assert_eq!(said(&mut browser), "pong");
    }

    /// D10: a case is recorded once for each connection, so a second web
    /// view of the same browser has its own record of it.
    #[test]
    fn wreq_17_each_connection_has_its_own_cases() {
        let (mut one, mut other) = (Hall::new(), Hall::new());
        let (first, second) = (one.opened(), other.opened());
        let held = Held::with_room(usize::MAX);
        logged(&held, |_| {
            sends(&mut one, &first, &[violation("img-src", "inline")]);
            // The other connection reports to the same numbers.
            std::mem::swap(&mut one.violations, &mut other.violations);
            sends(&mut other, &second, &[violation("img-src", "inline")]);
            sends(&mut other, &second, &[violation("img-src", "inline")]);
            counted(&mut other);
        });
        let log = held.text();
        let once = reported("img-src", "inline");
        assert_eq!(
            records(&log),
            [
                once.clone(),
                once,
                "policy violations counted count=1".to_owned()
            ],
            "{log}"
        );
    }

    /// A10: a report is read only from a web view that said `hello`.
    /// Before that it is a violation of the protocol, which closes the
    /// socket and is recorded as one, with nothing of the report.
    #[test]
    fn wreq_17_a_report_before_hello_is_not_read() {
        let mut hall = Hall::new();
        let stream = hall.signs_in();
        let held = Held::with_room(usize::MAX);
        logged(&held, |_| {
            let report = Frame::text(violation("img-src", "inline").to_string());
            hall.sent(&stream, vec![report, Frame::text(HELLO)], AT);
            counted(&mut hall);
        });
        assert_eq!(
            broken(&held.text()),
            [the_violation()],
            "nothing of the report"
        );
        let mut browser = reading(stream);
        let Frame::Close(Some(frame)) = browser.read().unwrap() else {
            panic!("no close");
        };
        assert_eq!(u16::from(frame.code), 4007);
    }

    /// A report that is not as the protocol has it closes the socket, and
    /// is recorded as a violation of the protocol, with nothing of it.
    #[test]
    fn wmsg_02_a_report_that_is_not_as_the_protocol_has_it_is_a_violation() {
        for (why, message) in [
            (
                "no blocked",
                json!({ "type": "policy_violation", "directive": "img-src" }),
            ),
            (
                "no directive",
                json!({ "type": "policy_violation", "blocked": "inline" }),
            ),
            (
                "a number",
                json!({ "type": "policy_violation", "directive": 1, "blocked": "inline" }),
            ),
            (
                "null",
                json!({ "type": "policy_violation", "directive": "img-src", "blocked": null }),
            ),
            (
                "one field more",
                json!({ "type": "policy_violation", "directive": "img-src", "blocked": "inline", "id": 1 }),
            ),
        ] {
            let mut hall = Hall::new();
            let mut browser = hall.opened();
            let held = Held::with_room(usize::MAX);
            logged(&held, |_| {
                sends(&mut hall, &browser, &[message, json!({ "type": "ping" })]);
                counted(&mut hall);
            });
            assert_eq!(broken(&held.text()), [the_violation()], "{why}");
            let Frame::Close(Some(frame)) = browser.read().unwrap() else {
                panic!("no close: {why}");
            };
            assert_eq!(u16::from(frame.code), 4007, "{why}");
        }
    }
}
