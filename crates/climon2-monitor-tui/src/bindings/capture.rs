//! Capturing a key on the key bindings screen (keys.md, "Capturing a key"),
//! and the confirmations over it: while either has the keys, neither the
//! search nor a button of the screen takes one.
use super::*;

/// What a confirmation asks to do.
pub(super) enum Asked {
    /// Give the command a key another one has.
    Replace(Command, Capture),
    ResetAll,
}

/// The key `input` is, as the host sent it, and the key it names: decoded
/// by the router for a captured key, which on a kitty host tells apart
/// keys legacy bytes cannot (#854).
fn named(input: &Routed) -> Option<(&HostKey, Option<Key>)> {
    match input {
        Routed::Key(key) => Some((key, keys::decode(key))),
        Routed::Captured(key, named) => Some((key, *named)),
        _ => None,
    }
}

/// The confirmation that asks `asked`, Cancel focused.
pub(super) fn asking(asked: Asked) -> State {
    State::Asking(asked, Foot::new(0, 2))
}

impl KeyBindings {
    /// Input while a key is captured for `command`: Escape cancels, a
    /// refused key says why and capture goes on, a key another command has
    /// asks first. A paste is never captured, and that and the mouse change
    /// nothing.
    pub(super) fn capture(
        &mut self,
        input: &Routed,
        command: Command,
        refusal: Option<String>,
    ) -> bool {
        let Some((key, named)) = named(input) else {
            self.state = State::Capturing(command, refusal);
            return false;
        };
        if *key == HostKey::Escape {
            return false;
        }
        match self.bindings.check(command, named, self.enhanced) {
            Err(refusal) => self.state = State::Capturing(command, Some(refusal.to_string())),
            Ok(capture) if capture.taken.is_some() => {
                self.state = asking(Asked::Replace(command, capture));
            }
            Ok(capture) => return self.bind(command, capture),
        }
        false
    }

    /// Binds the captured key, saying its notes.
    fn bind(&mut self, command: Command, capture: Capture) -> bool {
        let notes = capture.notes.join("; ");
        let changed = self.saved(|bindings| bindings.bind(command, capture.key));
        if self.message.is_none() && !notes.is_empty() {
            self.message = Some(notes);
        }
        changed
    }

    /// Input for the confirmation: Escape and Cancel change nothing, and its
    /// other button does what it asks.
    pub(super) fn answer(&mut self, input: &Routed, asked: Asked, mut foot: Foot) -> bool {
        if press(input) == Some(Press::Cancel) {
            return false;
        }
        match foot.input(input) {
            Some(button) => foot.confirms(button) && self.confirmed(asked),
            None => {
                self.state = State::Asking(asked, foot);
                false
            }
        }
    }

    fn confirmed(&mut self, asked: Asked) -> bool {
        match asked {
            Asked::Replace(command, capture) => self.bind(command, capture),
            Asked::ResetAll => self.saved(Bindings::reset_all),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::*;
    use super::*;
    use climon2_core::layout::HomeLayout;

    /// KEY-09 (pure supplement, #854): on a kitty host the screen binds the
    /// key the router decoded, not what its legacy bytes would name.
    #[test]
    fn key_09_a_kitty_host_captures_the_key_it_names() {
        let home = home();
        let mut screen = closed(&home.layout);
        screen.enhance(true);
        screen.open();
        highlight(&mut screen, "attention.jump");
        screen.input(&bytes(ENTER));
        let named = Key::parse("Ctrl+Shift+S").unwrap();
        assert!(screen.input(&Routed::Captured(
            HostKey::Bytes(b"\x13".to_vec()),
            Some(named)
        )));
        let jump = Command::by_id("attention.jump").unwrap();
        let shown: Vec<String> = screen
            .keymap()
            .keys(jump)
            .iter()
            .map(|(key, _)| key.to_string())
            .collect();
        assert_eq!(shown, ["Ctrl+F", "Ctrl+Shift+S"]);
    }

    /// KEY-09: Enter captures a key: refused keys say why and capture
    /// goes on; a paste is ignored; Escape cancels; an Alt key is captured
    /// with its note; Shift and a letter becomes a prefix command; a key
    /// another command has asks first, Cancel focused.
    #[test]
    fn key_09_capture_refuses_with_reasons_and_asks_before_replacing() {
        let home = home();
        let mut screen = closed(&home.layout);
        screen.open();
        highlight(&mut screen, "attention.jump");
        screen.input(&bytes(ENTER));
        assert!(screen.capturing());
        assert_eq!(
            reason(&screen, 100, 40),
            "Press a key for Jump to session needing attention; Escape cancels"
        );
        for (key, why) in [
            (&b"\x1d"[..], "This is the prefix"),
            (b"\t", "Tab moves between areas"),
            (b"\x1b[Z", "Shift+Tab moves between areas"),
            (b"\x1b[15~", "The monitor cannot bind this key"),
        ] {
            assert!(!screen.input(&bytes(key)));
            assert_eq!(
                reason(&screen, 100, 40),
                format!("{why}; press another key")
            );
            assert!(screen.capturing());
        }
        let paste = Routed::Paste(crate::router::Pasted {
            begin: crate::router::Begin::Started,
            bytes: b"q".to_vec(),
            ends: true,
        });
        assert!(!screen.input(&paste));
        assert!(screen.capturing());
        assert!(!screen.input(&ESCAPE), "cancelling changes no key");
        assert!(!screen.capturing() && screen.is_open());
        screen.input(&bytes(ENTER));
        assert!(screen.input(&bytes(b"\x1b[1;3C")));
        let jump = Command::by_id("attention.jump").unwrap();
        let shown: Vec<String> = screen
            .keymap()
            .keys(jump)
            .iter()
            .map(|(key, _)| key.to_string())
            .collect();
        assert_eq!(shown, ["Ctrl+F", "Alt+Right"]);
        screen.input(&bytes(ENTER));
        assert!(screen.input(&bytes(b"U")));
        let shown: Vec<String> = screen
            .keymap()
            .keys(jump)
            .iter()
            .map(|(key, _)| key.to_string())
            .collect();
        assert_eq!(shown, ["Ctrl+F", "Shift+U"]);
        assert_eq!(
            screen.keymap().spelled(jump, KeyMode::Direct),
            ["Ctrl+F", "Ctrl+5 then Shift+U"]
        );
        screen.input(&bytes(ENTER));
        assert!(!screen.input(&bytes(b"\x19")));
        let lines = drawn(&screen, 100, 40).join("\n");
        assert!(
            lines.contains("Ctrl+Y is bound to Copy session clipboard. Replace it?"),
            "{lines}"
        );
        assert!(lines.contains("[ Cancel ] [ Replace ]"), "{lines}");
        assert!(!screen.input(&bytes(ENTER)));
        assert!(!screen.capturing());
        screen.input(&bytes(ENTER));
        screen.input(&bytes(b"\x19"));
        assert!(!screen.input(&ESCAPE), "nor does Escape");
        assert!(!screen.capturing() && screen.is_open());
        screen.input(&bytes(ENTER));
        screen.input(&bytes(b"\x19"));
        let right = Routed::Key(HostKey::Cursor(b'C'));
        assert!(!screen.input(&right), "moving the focus changes no key");
        assert!(screen.input(&bytes(ENTER)));
        assert_eq!(
            reason(&screen, 100, 40),
            "Your terminal sends this as Ctrl+Y"
        );
        let copy = Command::by_id("clipboard.copy").unwrap();
        assert!(screen.keymap().keys(copy).is_empty());
        screen.highlight = 0;
        highlight(&mut screen, "session.take_control");
        screen.input(&bytes(ENTER));
        screen.input(&bytes(b"u"));
        assert_eq!(
            reason(&screen, 100, 40),
            "Set client.take_control_key instead; press another key"
        );
    }

    /// KEY-09 (#1501): while a key is captured, Tab, Space, Enter,
    /// Backspace, Delete, Left and typed characters are the capture's, from
    /// the list and from a button alike: neither the search nor a button
    /// takes one, nor a click.
    #[test]
    fn key_09_the_search_and_the_buttons_take_no_key_of_a_capture() {
        for from_a_button in [false, true] {
            let home = home();
            let mut screen = closed(&home.layout);
            screen.open();
            let shown = drawn(&screen, 100, 40);
            let row = shown.iter().position(|line| line.contains("[ Close ]"));
            let captures = |screen: &mut KeyBindings| {
                if from_a_button {
                    button(screen, "Change");
                } else {
                    screen.input(&bytes(ENTER));
                }
                assert!(screen.capturing());
            };
            captures(&mut screen);
            let focus = (screen.foot.field(), screen.foot.button());
            // Each is refused, so that capture goes on.
            for (key, why) in [
                (&b"\t"[..], "Tab moves between areas"),
                (ENTER, "Ctrl+M is Enter"),
                (b" ", "The monitor cannot bind this key"),
                (b"\x7f", "The monitor cannot bind this key"),
                (b"\x1b[Z", "Shift+Tab moves between areas"),
            ] {
                assert!(!screen.input(&bytes(key)));
                let said = format!("{why}; press another key");
                assert_eq!(reason(&screen, 100, 40), said);
            }
            let click = Routed::Mouse(Mouse {
                code: 0,
                column: 50,
                row: u16::try_from(row.unwrap() + 2).unwrap(),
                released: false,
            });
            assert!(!screen.input(&click));
            assert!(screen.capturing() && screen.is_open());
            assert_eq!((screen.foot.field(), screen.foot.button()), focus);
            // And these are captured.
            let palette = Command::by_id("palette").unwrap();
            for (key, name) in [(&b"q"[..], "Q"), (DELETE, "Delete")] {
                if !screen.capturing() {
                    captures(&mut screen);
                }
                let changed = screen.input(&bytes(key));
                let bound = screen.keymap().keys(palette);
                let bound = bound.iter().any(|(each, _)| each.to_string() == name);
                assert_eq!((changed, bound), (true, true), "{name}");
            }
            assert_eq!(screen.query.text(), "");
        }
    }

    /// SET-08: a failed save's message is not replaced by the captured
    /// key's notes.
    #[test]
    fn set08_a_failed_save_outranks_a_captured_keys_notes() {
        let home = home();
        let gone = HomeLayout::at(&home.layout.root().join("gone")).unwrap();
        let mut screen = closed(&gone);
        screen.open();
        highlight(&mut screen, "attention.jump");
        screen.input(&bytes(ENTER));
        // Ctrl+A, which a legacy host sends as it sends Ctrl+Shift+A.
        assert!(screen.input(&bytes(b"\x01")));
        assert!(reason(&screen, 200, 40).starts_with("Could not save key bindings: "));
    }

    /// KEY-08: in a confirmation Shift+Tab moves the focus from Cancel to
    /// the confirming button; the question sits a cell in from the border.
    #[test]
    fn key_08_shift_tab_moves_the_focus_to_confirm() {
        let home = home();
        let mut screen = closed(&home.layout);
        screen.open();
        screen.input(&bytes(DELETE));
        button(&mut screen, "Reset all");
        let lines = drawn(&screen, 100, 40);
        assert!(
            lines
                .iter()
                .any(|line| line.contains("│ Reset every command")),
            "{lines:#?}"
        );
        screen.input(&bytes(b"\x1b[Z"));
        assert!(screen.input(&bytes(ENTER)), "Reset all had the focus");
        let palette = Command::by_id("palette").unwrap();
        assert_eq!(screen.keymap().keys(palette).len(), 1);
    }
}
