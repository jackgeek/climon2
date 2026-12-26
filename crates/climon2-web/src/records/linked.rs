//! What a web view did to a relay, as it is recorded and printed
//! (resolution #1135, "Records"; resolution #1132, items 3 and 14).
//!
//! Each pair, edit, disconnect, reconnect and forget that a web view asked
//! for is one record, done or not, beside what the monitor library
//! records of it. It names the paired browser by its name and its browser
//! ID, and the relay by the name it is remembered by and its key
//! fingerprint. A relay that was paired with or forgotten is one line on
//! the terminal as well. Neither holds a PIN or a key, and a name or a
//! reason is cleaned and cut on its way ([`crate::supplied`]).
use super::Records;
use crate::{clock::Now, linking::Done, supplied::Supplied};

/// What is printed, besides recorded, when it was done.
const PRINTED: [&str; 2] = ["paired", "forgotten"];

impl Records {
    /// A web view asked for `done`, which the library's thread answered
    /// by `now`.
    pub(crate) fn linked(&mut self, now: Now, done: &Done) {
        let Done {
            by,
            did,
            relay,
            fingerprint,
            refused,
        } = done;
        let (browser, id) = (&by.name, &by.id);
        let named = relay.as_ref().map(Supplied::text);
        let fingerprint = fingerprint.as_deref();
        match refused {
            None => tracing::info!(
                %browser, %id, relay = named, fingerprint, "relay {did} from a web view"
            ),
            Some(why) => tracing::info!(
                %browser, %id, relay = named, fingerprint, %why, "relay not {did} from a web view"
            ),
        }
        if let (None, Some(relay), true) = (refused, relay, PRINTED.contains(did)) {
            self.say(now, &format!("relay {relay} {did} in {browser} ({id})"));
        }
        self.tell_trouble(now);
    }
}

#[cfg(test)]
mod tests {
    // WLINK-03 and WLINK-04 of the web monitor acceptance documents, in the
    // crate: what is recorded and printed of a change to a relay. Each
    // expectation is written from resolution #1135, "Records".
    use super::super::tests::{after, recorded};
    use super::*;
    use crate::linking::tests::who;

    fn done(did: &'static str, relay: Option<&str>, refused: Option<&str>) -> Done {
        Done {
            by: who(),
            did,
            relay: relay.map(Supplied::new),
            fingerprint: relay.map(|_| "630d:cd29".to_owned()),
            refused: refused.map(Supplied::new),
        }
    }

    /// What each line of `printed` says after its time.
    fn said(printed: &str) -> Vec<&str> {
        let lines = printed.lines();
        lines
            .map(|line| line.split_once(" c2 web: ").expect("a line of c2 web").1)
            .collect()
    }

    /// Each change that was made is one record with the browser, its
    /// browser ID, the relay and its fingerprint. A pairing and a
    /// forgetting are one line each, and no other change is.
    #[test]
    fn wlink_04_each_change_is_one_record_and_a_pairing_and_a_forgetting_one_line() {
        let all = [
            "paired",
            "edited",
            "disconnected",
            "reconnected",
            "forgotten",
        ];
        let (log, printed) = recorded(usize::MAX, |records| {
            for did in all {
                records.linked(after(0), &done(did, Some("yak"), None));
            }
        });
        let records: Vec<&str> = log.lines().collect();
        assert_eq!(records.len(), 5, "{log}");
        for (record, did) in records.iter().zip(all) {
            assert!(record.contains(" INFO "), "{record}");
            let said = format!(
                "relay {did} from a web view browser=\"Phone\" id=5f2c91ab \
                 relay=\"yak\" fingerprint=\"630d:cd29\""
            );
            assert!(record.ends_with(&said), "{record}");
        }
        assert_eq!(
            said(&printed),
            [
                "relay \"yak\" paired in \"Phone\" (5f2c91ab)",
                "relay \"yak\" forgotten in \"Phone\" (5f2c91ab)",
            ]
        );
    }

    /// WLINK-03: what was refused is one record that says why, and no
    /// line. A relay that is not known is not named, and one that was no
    /// longer remembered when it was forgotten is no line.
    #[test]
    fn wlink_03_what_was_not_done_is_a_record_with_its_reason_and_no_line() {
        let (log, printed) = recorded(usize::MAX, |records| {
            let wrong = Some("pairing failed: wrong PIN or interference");
            records.linked(after(0), &done("paired", None, wrong));
            let gone = Some("this relay is no longer remembered");
            records.linked(after(0), &done("edited", Some("yak"), gone));
            records.linked(after(0), &done("forgotten", None, None));
        });
        let records: Vec<&str> = log.lines().collect();
        assert_eq!(records.len(), 3, "{log}");
        assert!(
            records[0].ends_with(
                "relay not paired from a web view browser=\"Phone\" id=5f2c91ab \
                 why=\"pairing failed: wrong PIN or interference\""
            ),
            "{log}"
        );
        assert!(
            records[1].ends_with(
                "relay not edited from a web view browser=\"Phone\" id=5f2c91ab \
                 relay=\"yak\" fingerprint=\"630d:cd29\" \
                 why=\"this relay is no longer remembered\""
            ),
            "{log}"
        );
        assert!(
            records[2].ends_with("relay forgotten from a web view browser=\"Phone\" id=5f2c91ab"),
            "{log}"
        );
        assert_eq!(printed, "");
    }

    /// A name that a relay suggested and a reason that holds what a user
    /// typed cannot end their line or their field.
    #[test]
    fn a_name_and_a_reason_are_cleaned_and_cut() {
        let (log, printed) = recorded(usize::MAX, |records| {
            records.linked(
                after(0),
                &done("paired", Some("yak\"\nrelay x paired"), None),
            );
            let long = "n".repeat(100);
            records.linked(after(0), &done("edited", Some("yak"), Some(&long)));
        });
        assert_eq!(log.lines().count(), 2, "{log}");
        assert_eq!(
            said(&printed),
            ["relay \"yak\\\"relay x paired\" paired in \"Phone\" (5f2c91ab)"]
        );
        assert!(
            log.contains(&format!("why=\"{}\"", "n".repeat(64))),
            "{log}"
        );
    }

    /// A log that cannot be written is said on the terminal once, here
    /// too.
    #[test]
    fn a_full_log_is_said_once() {
        let (_, printed) = recorded(0, |records| {
            records.linked(after(0), &done("edited", Some("yak"), None));
            records.linked(after(0), &done("edited", Some("yak"), None));
        });
        assert_eq!(printed.matches("The web monitor keeps serving.").count(), 1);
    }
}
