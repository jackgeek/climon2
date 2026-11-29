//! Repeated records about one hub monitor, recorded once (#479, R9): the
//! first refusal of a hub monitor for a given reason is recorded, then
//! nothing until the reason changes or that hub monitor links. The repeats
//! are counted and reported in the next record about it. Repeated protocol
//! violations follow the same rule, so a hub monitor that redials into the
//! same refusal or breaks the same rule again cannot fill the log.

use climon2_link::PublicKey;
use std::collections::BTreeMap;

/// What each hub monitor was last recorded for, and how often it happened
/// again since.
#[derive(Default)]
pub(crate) struct Repeats(BTreeMap<[u8; 32], (String, u32)>);

impl Repeats {
    /// `what` happened about `hub` again. What to add to its record when
    /// it is recorded: once it differs from what was last recorded about
    /// it, the repeats of that; none when it is a repeat, which is counted
    /// and not recorded.
    pub(crate) fn again(&mut self, hub: &PublicKey, what: &str) -> Option<String> {
        if let Some((last, repeats)) = self.0.get_mut(hub.as_bytes())
            && last == what
        {
            *repeats += 1;
            return None;
        }
        let previous = self.0.insert(*hub.as_bytes(), (what.to_owned(), 0));
        Some(told(previous))
    }

    /// `hub` linked: what to add to the record that says so, the repeats
    /// of what was last recorded about it, which counts from nothing again.
    pub(crate) fn linked(&mut self, hub: &PublicKey) -> String {
        told(self.0.remove(hub.as_bytes()))
    }
}

/// How the repeats of what was last recorded read, after another record:
/// nothing when there were none.
fn told(previous: Option<(String, u32)>) -> String {
    match previous {
        Some((what, repeats)) if repeats > 0 => {
            let times = ["times", "time"][usize::from(repeats == 1)];
            format!(" ({what} {repeats} more {times} before)")
        }
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hub(byte: u8) -> PublicKey {
        PublicKey::from_bytes([byte; 32])
    }

    /// LOG-04 (R9): the first of each reason is recorded; repeats are
    /// counted and told with the next record, after a new reason or a link.
    #[test]
    fn a_repeat_is_counted_and_told_with_the_next_record_about_that_hub_monitor() {
        let mut repeats = Repeats::default();
        assert_eq!(repeats.again(&hub(1), "busy").as_deref(), Some(""));
        assert_eq!(repeats.again(&hub(1), "busy"), None);
        assert_eq!(
            repeats.again(&hub(2), "busy").as_deref(),
            Some(""),
            "another hub monitor"
        );
        assert_eq!(repeats.again(&hub(1), "busy"), None);
        assert_eq!(
            repeats.again(&hub(1), "on hold").as_deref(),
            Some(" (busy 2 more times before)")
        );
        assert_eq!(repeats.again(&hub(1), "on hold"), None);
        assert_eq!(repeats.linked(&hub(1)), " (on hold 1 more time before)");
        assert_eq!(repeats.linked(&hub(1)), "");
        assert_eq!(
            repeats.again(&hub(1), "on hold").as_deref(),
            Some(""),
            "counted afresh"
        );
        assert_eq!(repeats.linked(&hub(2)), "", "no repeats");
    }
}
