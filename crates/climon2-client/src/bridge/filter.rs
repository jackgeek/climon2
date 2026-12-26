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

/// The escape prefix, until its second key.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum Prefix {
    #[default]
    Absent,
    Pending,
    /// Typed before or during a restoration, which dropped it as a key: it
    /// still completes a detach, and before any other key it never was
    /// (#2213).
    Dropped,
}

impl Prefix {
    fn dropped(self) -> Self {
        match self {
            Self::Absent => Self::Absent,
            Self::Pending | Self::Dropped => Self::Dropped,
        }
    }
}

/// Starts with no prefix pending, outside a paste, with no partial marker.
#[derive(Default)]
pub(super) struct InputFilter {
    escape: Option<u8>,
    take_control: Option<u8>,
    prefix: Prefix,
    paste: Paste,
    marker: Vec<u8>,
    /// How many of the marker's first bytes were typed in an earlier role:
    /// they are never this one's keys.
    stale: usize,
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

    /// Forgets the keys typed so far, and a paste still open is no longer
    /// this role's input. Where the new role `restores`, or is ready after a
    /// restoration, a prefix still completes a detach.
    pub(super) fn role_changed(&mut self, restores: bool) {
        self.prefix = if restores {
            self.prefix.dropped()
        } else {
            Prefix::Absent
        };
        self.stale = self.marker.len();
        if self.paste == Paste::Open {
            self.paste = Paste::Stale;
        }
    }

    pub(super) fn feed(&mut self, bytes: &[u8], controlling: bool) -> Vec<FilterAction> {
        let mut actions = Vec::new();
        for byte in bytes {
            self.marker.push(*byte);
            if self.settle(controlling, &mut actions) {
                self.clear_marker();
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
                while !self.marker.is_empty() {
                    self.pass_first(controlling, &mut actions);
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
            if self.pass_first(controlling, actions) {
                return true;
            }
        }
        self.complete_marker(controlling, actions);
        false
    }

    /// Passes on the marker's first byte, which begins no marker.
    fn pass_first(&mut self, controlling: bool, actions: &mut Vec<FilterAction>) -> bool {
        let first = self.marker.remove(0);
        if self.stale == 0 {
            return self.pass(first, controlling, actions);
        }
        self.stale -= 1;
        let detaches = self.pass(first, false, actions);
        self.prefix = self.prefix.dropped();
        detaches
    }

    fn clear_marker(&mut self) {
        self.marker.clear();
        self.stale = 0;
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
            self.clear_marker();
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
        match std::mem::take(&mut self.prefix) {
            Prefix::Pending | Prefix::Dropped if byte == b'd' => {
                actions.push(FilterAction::Detach);
            }
            Prefix::Pending => self.prefixed(byte, controlling, actions),
            Prefix::Absent | Prefix::Dropped => self.unprefixed(byte, controlling, actions),
        }
    }

    /// After the escape prefix, where `d` detached: the prefix again is
    /// itself, and anything else is the prefix followed by that byte as a
    /// plain key.
    fn prefixed(&self, byte: u8, controlling: bool, actions: &mut Vec<FilterAction>) {
        push_input(actions, self.escape.as_slice(), controlling);
        if Some(byte) != self.escape {
            self.plain(byte, controlling, actions);
        }
    }

    fn unprefixed(&mut self, byte: u8, controlling: bool, actions: &mut Vec<FilterAction>) {
        if Some(byte) == self.escape {
            self.prefix = Prefix::Pending;
        } else {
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
    use climon2_core::keys::{ClientSettings, ControlKey};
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
        filter.role_changed(false);
        assert!(filter.feed(b"\x14\x1dd", true).is_empty());
        assert!(filter.feed(b"b\x1b[201", true).is_empty());
        assert_eq!(actions(filter.feed(b"~c", true)), ["input:[99]"]);

        assert!(filter.feed(b"\x1b[200~x", false).is_empty());
        filter.role_changed(false);
        filter.role_changed(false);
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
        filter.role_changed(false);
        assert_eq!(actions(filter.feed(b"d", true)), ["input:[100]"]);
    }

    /// #2213: a prefix typed before or during a restoration completes a
    /// detach once it is over too, however many roles later; any other key
    /// after it is that key alone, and a second prefix waits for its own.
    #[test]
    fn a_prefix_kept_through_a_restoration_completes_only_a_detach() {
        let kept = |keys: &[u8]| {
            let mut filter = InputFilter::new(ClientSettings::default());
            assert!(filter.feed(b"\x1d", false).is_empty());
            filter.role_changed(true);
            filter.role_changed(true);
            actions(filter.feed(keys, true))
        };
        assert_eq!(kept(b"d"), ["detach"]);
        assert_eq!(kept(b"xd"), ["input:[120, 100]"]);
        assert_eq!(kept(b"\x1dd"), ["detach"]);
        assert_eq!(kept(b"\x1d\x1d"), ["input:[29]"]);
        let mut none = InputFilter::new(ClientSettings::default());
        none.role_changed(true);
        assert_eq!(actions(none.feed(b"d", true)), ["input:[100]"]);
    }

    /// #2213: bytes held as the possible start of a paste marker belong to
    /// the role they were typed in: a restoration's lone Escape is not its
    /// controller's key. The marker they start is still one.
    #[test]
    fn a_held_escape_is_no_key_of_the_next_role() {
        let held = |bytes: &[u8]| {
            let mut filter =
                InputFilter::new(ClientSettings::default()).releasing_after(Some(AFTER));
            assert!(filter.feed(bytes, false).is_empty());
            filter.role_changed(true);
            filter
        };
        assert_eq!(actions(held(b"\x1b").feed(b"x", true)), ["input:[120]"]);
        assert_eq!(
            actions(held(b"\x1b[").feed(b"\x1b[A", true)),
            ["input:[27, 91, 65]"]
        );
        let mut released = held(b"\x1b");
        let later = released.held_since.expect("the Escape is held") + AFTER;
        assert!(released.release_due(later, true).is_empty());
        assert_eq!(actions(released.feed(b"\x1bx", true)), ["input:[27, 120]"]);
        let mut prefix =
            InputFilter::new(ClientSettings::new(ControlKey::from_byte(0x1b), None).unwrap());
        assert!(prefix.feed(b"\x1b", false).is_empty());
        prefix.role_changed(true);
        assert_eq!(actions(prefix.feed(b"xd", true)), ["input:[120, 100]"]);
        let mut marker = held(b"\x1b[20");
        assert_eq!(
            actions(marker.feed(b"0~\x1dd\x1b[201~\x1bx", true)),
            ["input:[27, 91, 50, 48, 48, 126, 29, 100, 27, 91, 50, 48, 49, 126, 27, 120]"]
        );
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
