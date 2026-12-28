//! What each key a user presses does, one key after another
//! (docs/for-humans/behaviour/monitor/keys.md, "Routing a key"): the key
//! mode, a pending prefix and Send next key to session, as plain decisions
//! with no device and no timer. The terminal interface's router and the
//! web view's page both route by these rules, and the generated file of key
//! and search cases tests both against them (#1321).
use super::{Key, KeyMode, Keymap, Resolved};

/// Where routing stands between two keys.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Routing {
    keymap: Keymap,
    mode: KeyMode,
    /// A lone prefix waits for the key after it, with no timer.
    pending: bool,
    /// The next key goes to the session unchanged: Send next key to
    /// session ran (#852).
    sending: bool,
}

impl Routing {
    pub fn new(keymap: Keymap, mode: KeyMode) -> Self {
        Self {
            keymap,
            mode,
            pending: false,
            sending: false,
        }
    }

    /// What the key `key` does, or a key the registry cannot name when
    /// none: no command's, so it goes to the session, after a pending
    /// prefix with that prefix. A key Send next key awaits goes to the
    /// session alone, whatever it is bound to, and leaves a pending prefix
    /// as it was.
    pub fn press(&mut self, key: Option<Key>) -> Resolved {
        if std::mem::take(&mut self.sending) {
            return Resolved::Send;
        }
        let pending = std::mem::take(&mut self.pending);
        let resolved = key.map_or(
            [Resolved::Send, Resolved::SendPrefixed][usize::from(pending)],
            |key| self.keymap.resolve(self.mode, pending, key),
        );
        self.pending = resolved == Resolved::Await;
        resolved
    }

    /// Whether `key` is also a command's inside some element
    /// ([`Keymap::is_local`]).
    pub fn is_local(&self, key: Key) -> bool {
        self.keymap.is_local(key)
    }

    /// Whether a prefix waits for the key after it.
    pub fn pending(&self) -> bool {
        self.pending
    }

    /// Whether the next key goes to the session unchanged: Send next key to
    /// session ran.
    pub fn sending(&self) -> bool {
        self.sending
    }

    /// The selected session, what covers it, or control changed: a pending
    /// prefix and a key Send next key awaits are dropped.
    pub fn retarget(&mut self) {
        self.pending = false;
        self.sending = false;
    }

    /// A paste arrives: it drops a key Send next key awaits, and a pending
    /// prefix, which it says it dropped so that a session receives that
    /// prefix once before the paste. A paste never runs or completes a
    /// command.
    pub fn paste(&mut self) -> bool {
        self.sending = false;
        std::mem::take(&mut self.pending)
    }

    /// Send next key to session ran: the next key goes to the session
    /// unchanged.
    pub fn send_next(&mut self) {
        self.sending = true;
    }

    /// Keys go elsewhere for now, as to the key bindings screen's capture:
    /// a pending prefix is dropped.
    pub fn drop_prefix(&mut self) {
        self.pending = false;
    }

    /// The keys after this one are resolved in `mode`.
    pub fn switch(&mut self, mode: KeyMode) {
        self.mode = mode;
    }

    /// The keys after this one are resolved by `keymap`.
    pub fn rebind(&mut self, keymap: Keymap) {
        self.keymap = keymap;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::{Command, ConsumerCommand, LibraryCommand};
    use climon2_core::keys::{ControlKey, TakeControlKey};

    const EXIT: Resolved = Resolved::Run(Command::Consumer(ConsumerCommand::Exit));
    const PALETTE: Resolved = Resolved::Run(Command::Consumer(ConsumerCommand::Palette));
    const NEXT: Resolved = Resolved::Run(Command::Library(LibraryCommand::NextSession));

    fn key(text: &str) -> Option<Key> {
        Some(Key::parse(text).unwrap())
    }

    fn routing(mode: KeyMode) -> Routing {
        let prefix = ControlKey::from_name("Ctrl+]").unwrap();
        let take = TakeControlKey::from_name("t").unwrap();
        Routing::new(Keymap::new(prefix, take), mode)
    }

    fn pressed(routing: &mut Routing, keys: &[Option<Key>]) -> Vec<Resolved> {
        keys.iter().map(|key| routing.press(*key)).collect()
    }

    /// ANN-04 (pure supplement): Ctrl+R is also an element's own key, the
    /// editor's Revert field; Ctrl+E is no element's.
    #[test]
    fn a_key_may_also_be_an_elements_own() {
        let routing = routing(KeyMode::Direct);
        let local = |text| routing.is_local(Key::parse(text).unwrap());
        assert!(local("Ctrl+R"));
        assert!(local("T"));
        assert!(!local("Ctrl+E"));
    }

    /// KEY-08 (pure supplement): a key's holder is another command, never the
    /// one asked for.
    #[test]
    fn a_command_does_not_lose_a_key_to_itself() {
        let routing = routing(KeyMode::Direct);
        let palette = Command::Consumer(ConsumerCommand::Palette);
        let next = Command::Library(LibraryCommand::NextSession);
        let ctrl_p = Key::parse("Ctrl+P").unwrap();
        assert_eq!(routing.keymap.holder(palette, ctrl_p), None);
        assert_eq!(routing.keymap.holder(next, ctrl_p), Some(palette));
    }

    /// INP-01 (pure supplement): a lone prefix waits, with no timer, and
    /// the key after it decides: a command's key runs it, the prefix sends
    /// one prefix, and a key bound to nothing or none the registry names
    /// sends the prefix and itself; the key after that is ordinary again.
    #[test]
    fn a_prefix_waits_for_the_key_after_it() {
        let mut routing = routing(KeyMode::Direct);
        let prefix = key("Ctrl+5");
        assert_eq!(routing.press(prefix), Resolved::Await);
        assert!(routing.pending());
        assert_eq!(routing.press(key("X")), EXIT);
        assert!(!routing.pending());
        assert_eq!(
            pressed(&mut routing, &[prefix, prefix, key("X")]),
            [Resolved::Await, Resolved::Send, Resolved::Send]
        );
        assert_eq!(
            pressed(&mut routing, &[prefix, key("F"), prefix, None, None]),
            [
                Resolved::Await,
                Resolved::SendPrefixed,
                Resolved::Await,
                Resolved::SendPrefixed,
                Resolved::Send
            ]
        );
    }

    /// KEY-01 (pure supplement): a Ctrl key runs its command alone in
    /// Direct mode and after the prefix in Prefixed mode, and a switch
    /// applies to the next key.
    #[test]
    fn the_key_mode_decides_where_a_ctrl_key_runs() {
        let mut routing = routing(KeyMode::Direct);
        let prefix = key("Ctrl+5");
        assert_eq!(
            pressed(&mut routing, &[key("Ctrl+P"), prefix, key("Ctrl+P")]),
            [PALETTE, Resolved::Await, Resolved::Send]
        );
        routing.switch(KeyMode::Prefixed);
        assert_eq!(
            pressed(&mut routing, &[key("Ctrl+P"), prefix, key("Ctrl+P")]),
            [Resolved::Send, Resolved::Await, PALETTE]
        );
    }

    /// INP-04 (pure supplement): a change of target, cover or control
    /// drops a pending prefix and a key Send next key awaits.
    #[test]
    fn a_retarget_drops_a_pending_prefix_and_send_next() {
        let mut routing = routing(KeyMode::Direct);
        routing.press(key("Ctrl+5"));
        routing.retarget();
        assert!(!routing.pending());
        assert_eq!(routing.press(key("X")), Resolved::Send);
        routing.send_next();
        routing.retarget();
        assert_eq!(routing.press(key("Ctrl+P")), PALETTE);
    }

    /// KEY-07 (pure supplement, #852): after Send next key, one key goes to
    /// the session whatever it is bound to, the prefix included, and a
    /// pending prefix stays pending; a paste drops it.
    #[test]
    fn send_next_sends_one_key_unchanged() {
        let mut routing = routing(KeyMode::Direct);
        assert!(!routing.sending());
        routing.send_next();
        assert!(routing.sending());
        assert_eq!(
            pressed(&mut routing, &[key("Ctrl+P"), key("Ctrl+P")]),
            [Resolved::Send, PALETTE]
        );
        assert!(!routing.sending());
        routing.send_next();
        assert_eq!(routing.press(key("Ctrl+5")), Resolved::Send);
        assert!(!routing.pending());
        routing.press(key("Ctrl+5"));
        routing.send_next();
        assert_eq!(routing.press(key("X")), Resolved::Send);
        assert!(routing.pending());
        assert_eq!(routing.press(key("Down")), NEXT);
        routing.send_next();
        assert!(!routing.paste());
        assert_eq!(routing.press(key("Ctrl+P")), PALETTE);
    }

    /// A paste after a pending prefix says it dropped it, once; a capture
    /// drops it too; a new keymap resolves the keys after it.
    #[test]
    fn a_paste_or_a_capture_drops_a_pending_prefix() {
        let mut routing = routing(KeyMode::Direct);
        assert!(!routing.paste());
        routing.press(key("Ctrl+5"));
        assert!(routing.paste());
        assert!(!routing.paste());
        assert_eq!(routing.press(key("X")), Resolved::Send);
        routing.press(key("Ctrl+5"));
        routing.drop_prefix();
        assert_eq!(routing.press(key("X")), Resolved::Send);
        let prefix = ControlKey::from_name("Ctrl+B").unwrap();
        let take = TakeControlKey::from_name("t").unwrap();
        routing.rebind(Keymap::new(prefix, take));
        assert_eq!(
            pressed(&mut routing, &[key("Ctrl+B"), key("X")]),
            [Resolved::Await, EXIT]
        );
    }
}
