//! What the terminal's input means to the bridge: input for the session, the
//! detach keys and the take-control key. Keys are read outside pastes only.

use crate::library::clock;
use climon2_core::keys::ClientSettings;
use std::time::{Duration, Instant};

const PASTE_START: &[u8] = b"\x1b[200~";
const PASTE_END: &[u8] = b"\x1b[201~";

pub(super) enum FilterAction {
    Input(Vec<u8>),
    Detach,
    TakeControl,
}

/// The local terminal's paste stream: never reset by role changes (section 1.4).
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum Paste {
    #[default]
    Outside,
    Open,
    /// Began before the current role: discarded through its closing marker.
    Stale,
}

impl Paste {
    fn toggled(self) -> Self {
        match self {
            Self::Outside => Self::Open,
            _ => Self::Outside,
        }
    }

    fn forwards(self, controlling: bool) -> bool {
        controlling && self != Self::Stale
    }
}

/// Starts with no prefix pending, outside a paste, with no partial marker.
#[derive(Default)]
pub(super) struct InputFilter {
    escape: Option<u8>,
    take_control: Option<u8>,
    prefix_pending: bool,
    paste: Paste,
    marker: Vec<u8>,
    /// How long held bytes wait for the next byte before they go on as keys;
    /// `None` holds them until it comes (`terminal::LONE_ESCAPE`).
    release_after: Option<Duration>,
    /// When the last read left bytes held outside a paste.
    held_since: Option<Instant>,
}

impl InputFilter {
    pub(super) fn new(settings: ClientSettings) -> Self {
        Self {
            escape: settings.escape_prefix().map(|key| key.byte()),
            take_control: settings.take_control_key().map(|key| key.byte()),
            ..Self::default()
        }
    }

    /// Held bytes go on as keys once they waited `after` for the next byte.
    pub(super) fn releasing_after(mut self, after: Option<Duration>) -> Self {
        self.release_after = after;
        self
    }

    /// Resets the key state; a paste still open is no longer this role's input.
    pub(super) fn role_changed(&mut self) {
        self.prefix_pending = false;
        if self.paste == Paste::Open {
            self.paste = Paste::Stale;
        }
    }

    pub(super) fn feed(&mut self, bytes: &[u8], controlling: bool) -> Vec<FilterAction> {
        let mut actions = Vec::new();
        for byte in bytes {
            self.marker.push(*byte);
            if self.settle(controlling, &mut actions) {
                self.marker.clear();
                break;
            }
        }
        let held = self.paste == Paste::Outside && !self.marker.is_empty();
        self.held_since = held.then(clock::now);
        actions
    }

    /// Once held bytes have waited `release_after` with no byte after them,
    /// passes them on as the keys they are: a lone Escape, or a paste
    /// marker's start that no marker followed. Until then a test build's log
    /// says that the release was kept at `now` (`clock::kept`), so a test
    /// that moves the client's clock knows the bytes were held by then.
    pub(super) fn release_due(&mut self, now: Instant, controlling: bool) -> Vec<FilterAction> {
        let release = self
            .release_after
            .zip(self.held_since)
            .map(|(after, since)| since + after);
        let mut actions = Vec::new();
        match release {
            Some(release) if now >= release => {
                self.held_since = None;
                // A paste marker's start holds no `d`, so nothing here detaches.
                for byte in std::mem::take(&mut self.marker) {
                    self.pass(byte, controlling, &mut actions);
                }
            }
            Some(_) => clock::kept("lone escape", now),
            None => {}
        }
        actions
    }

    /// Passes on every pending byte that cannot start the next paste marker;
    /// true once a key asked to detach, which discards the rest of the read.
    fn settle(&mut self, controlling: bool, actions: &mut Vec<FilterAction>) -> bool {
        while !self.expected().starts_with(&self.marker) {
            let first = self.marker.remove(0);
            if self.pass(first, controlling, actions) {
                return true;
            }
        }
        self.complete_marker(controlling, actions);
        false
    }

    fn expected(&self) -> &'static [u8] {
        if self.paste == Paste::Outside {
            PASTE_START
        } else {
            PASTE_END
        }
    }

    fn complete_marker(&mut self, controlling: bool, actions: &mut Vec<FilterAction>) {
        let expected = self.expected();
        if self.marker.len() == expected.len() {
            self.marker.clear();
            push_input(actions, expected, self.paste.forwards(controlling));
            self.paste = self.paste.toggled();
        }
    }

    /// Paste payload is never interpreted as keys.
    fn pass(&mut self, byte: u8, controlling: bool, actions: &mut Vec<FilterAction>) -> bool {
        if self.paste != Paste::Outside {
            push_input(actions, &[byte], self.paste.forwards(controlling));
            return false;
        }
        self.key(byte, controlling, actions);
        matches!(actions.last(), Some(FilterAction::Detach))
    }

    fn key(&mut self, byte: u8, controlling: bool, actions: &mut Vec<FilterAction>) {
        let prefixed = std::mem::take(&mut self.prefix_pending);
        match self.escape {
            Some(escape) if prefixed => self.prefixed(escape, byte, controlling, actions),
            Some(escape) if byte == escape => self.prefix_pending = true,
            _ => self.plain(byte, controlling, actions),
        }
    }

    /// After the escape prefix: `d` detaches, the prefix again is itself, and
    /// anything else is the prefix followed by that byte as a plain key.
    fn prefixed(&self, escape: u8, byte: u8, controlling: bool, actions: &mut Vec<FilterAction>) {
        if byte == b'd' {
            return actions.push(FilterAction::Detach);
        }
        push_input(actions, &[escape], controlling);
        if byte != escape {
            self.plain(byte, controlling, actions);
        }
    }

    fn plain(&self, byte: u8, controlling: bool, actions: &mut Vec<FilterAction>) {
        if !controlling && Some(byte) == self.take_control {
            actions.push(FilterAction::TakeControl);
        } else {
            push_input(actions, &[byte], controlling);
        }
    }
}

fn push_input(actions: &mut Vec<FilterAction>, bytes: &[u8], controlling: bool) {
    if !controlling {
        return;
    }
    match actions.last_mut() {
        Some(FilterAction::Input(previous)) => previous.extend_from_slice(bytes),
        _ => actions.push(FilterAction::Input(bytes.to_vec())),
    }
}

#[cfg(test)]
mod tests {
    use super::{FilterAction, InputFilter};
    use climon2_core::keys::ClientSettings;
    use std::time::Duration;

    fn actions(actions: Vec<FilterAction>) -> Vec<String> {
        actions
            .into_iter()
            .map(|action| match action {
                FilterAction::Input(bytes) => format!("input:{bytes:?}"),
                FilterAction::Detach => "detach".into(),
                FilterAction::TakeControl => "take-control".into(),
            })
            .collect()
    }

    #[test]
    fn escape_prefix_detaches_and_double_prefix_is_literal() {
        let mut filter = InputFilter::new(ClientSettings::default());
        assert_eq!(
            actions(filter.feed(b"\x1d\x1d\x1dX\x1dd", true)),
            ["input:[29, 29, 88]", "detach"]
        );
    }

    #[test]
    fn paste_markers_survive_role_change_without_interpreting_payload() {
        let mut filter = InputFilter::new(ClientSettings::default());
        assert!(filter.feed(b"\x1b[20", true).is_empty());
        assert_eq!(
            actions(filter.feed(b"0~hello", true)),
            ["input:[27, 91, 50, 48, 48, 126, 104, 101, 108, 108, 111]"]
        );
        assert!(filter.feed(b"\x1d", false).is_empty());
        assert!(filter.feed(b"dworld\x1b[201", false).is_empty());
        assert!(filter.feed(b"~", false).is_empty());
        assert_eq!(actions(filter.feed(b"x", true)), ["input:[120]"]);
    }

    #[test]
    fn a_paste_begun_before_a_role_change_is_discarded_through_its_closing_marker() {
        let mut filter = InputFilter::new(ClientSettings::default());
        assert_eq!(
            actions(filter.feed(b"\x1b[200~a", true)),
            ["input:[27, 91, 50, 48, 48, 126, 97]"]
        );
        filter.role_changed();
        assert!(filter.feed(b"\x14\x1dd", true).is_empty());
        assert!(filter.feed(b"b\x1b[201", true).is_empty());
        assert_eq!(actions(filter.feed(b"~c", true)), ["input:[99]"]);

        assert!(filter.feed(b"\x1b[200~x", false).is_empty());
        filter.role_changed();
        filter.role_changed();
        assert!(filter.feed(b"y\x1b[201~", true).is_empty());
        assert_eq!(
            actions(filter.feed(b"\x1b[200~z\x1b[201~", true)),
            ["input:[27, 91, 50, 48, 48, 126, 122, 27, 91, 50, 48, 49, 126]"]
        );
    }

    const AFTER: Duration = Duration::from_millis(50);

    #[test]
    fn a_held_escape_goes_on_alone_once_it_waited_with_no_byte_after_it() {
        let mut filter = InputFilter::new(ClientSettings::default()).releasing_after(Some(AFTER));
        assert!(filter.feed(b"x\x1b", true).len() == 1);
        let held = filter.held_since.expect("the Escape is held");
        let early = held + AFTER - Duration::from_nanos(1);
        assert!(filter.release_due(early, true).is_empty());
        // Exactly the delay after the read is late enough.
        assert_eq!(
            actions(filter.release_due(held + AFTER, true)),
            ["input:[27]"]
        );
        // Released once.
        assert!(filter.release_due(held + AFTER * 2, true).is_empty());
    }

    #[test]
    fn a_held_marker_start_is_released_as_keys_and_a_whole_marker_is_not_held() {
        let mut filter = InputFilter::new(ClientSettings::default()).releasing_after(Some(AFTER));
        assert!(filter.feed(b"\x1b[20", true).is_empty());
        let later = filter.held_since.expect("the marker's start is held") + AFTER;
        assert_eq!(
            actions(filter.release_due(later, false)),
            Vec::<String>::new(),
            "an observer's held keys are not input"
        );
        assert_eq!(
            actions(filter.feed(b"\x1b[200~p", true)),
            ["input:[27, 91, 50, 48, 48, 126, 112]"]
        );
        // Inside a paste, a held end marker's start is payload in waiting.
        assert!(filter.feed(b"\x1b[20", true).is_empty());
        assert!(filter.release_due(later + AFTER, true).is_empty());
    }

    #[test]
    fn without_a_delay_a_held_escape_waits_for_the_next_byte() {
        let mut filter = InputFilter::new(ClientSettings::default());
        assert!(filter.feed(b"\x1b", true).is_empty());
        let held = filter.held_since.expect("the Escape is held");
        assert!(filter.release_due(held + AFTER * 100, true).is_empty());
        assert_eq!(actions(filter.feed(b":", true)), ["input:[27, 58]"]);
    }

    #[test]
    fn a_role_change_outside_a_paste_only_forgets_a_pending_prefix() {
        let mut filter = InputFilter::new(ClientSettings::default());
        assert!(filter.feed(b"\x1d", true).is_empty());
        filter.role_changed();
        assert_eq!(actions(filter.feed(b"d", true)), ["input:[100]"]);
    }

    #[test]
    fn an_observer_takes_control_after_the_escape_prefix_too() {
        let mut filter = InputFilter::new(ClientSettings::default());
        assert_eq!(actions(filter.feed(b"\x1dt", false)), ["take-control"]);
        assert_eq!(actions(filter.feed(b"\x1dt", true)), ["input:[29, 116]"]);
    }

    #[test]
    fn an_observer_takes_control_but_sends_no_keys_and_detach_drops_the_rest() {
        let mut filter = InputFilter::new(ClientSettings::default());
        assert_eq!(actions(filter.feed(b"atb", false)), ["take-control"]);
        assert_eq!(
            actions(filter.feed(b"ta\x1ddt", true)),
            ["input:[116, 97]", "detach"]
        );
    }
}
