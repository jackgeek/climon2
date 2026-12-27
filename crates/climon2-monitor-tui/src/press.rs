//! What a key means in a dialog that ends in buttons (#863, #1486): the
//! links dialog, its forms and the confirmations. The keys with a meaning
//! of their own, the cursor keys, and typed or pasted text; nothing else
//! reaches one.
use crate::{
    buttons::Foot,
    mouse::{Gesture, Mouse},
    router::{Key, Routed},
};
pub(crate) use climon2_tui_look::press::Press;

/// The keys with a meaning of their own, as the host sends them: a bare
/// Escape, or with Escape as the prefix the prefix twice, cancels.
const KEYS: [(&[u8], Press<'static>); 9] = [
    (b"\x1b", Press::Cancel),
    (b"\r", Press::Enter),
    (b"\t", Press::Tab),
    (b"\x1b[Z", Press::BackTab),
    (b"\x7f", Press::Back),
    (b"\x08", Press::Back),
    (b" ", Press::Space),
    (b"\x1b[5~", Press::PageUp),
    (b"\x1b[6~", Press::PageDown),
];

/// The cursor keys, by their final byte.
const CURSOR_KEYS: [(u8, Press<'static>); 6] = [
    (b'A', Press::Up),
    (b'B', Press::Down),
    (b'C', Press::Right),
    (b'D', Press::Left),
    (b'H', Press::Home),
    (b'F', Press::End),
];

/// What `input` means in a dialog: keys and pasted text, nothing else.
pub(crate) fn press(input: &Routed) -> Option<Press<'_>> {
    match input {
        Routed::Key(key) => pressed(key),
        Routed::Paste(pasted) => Some(Press::Text(&pasted.bytes)),
        _ => None,
    }
}

/// What `key` means in a dialog: any other key is text, but a keypad
/// key or an escape sequence.
fn pressed(key: &Key) -> Option<Press<'_>> {
    match key {
        Key::Escape => Some(Press::Cancel),
        Key::Cursor(last) => found(&CURSOR_KEYS, last),
        Key::Bytes(bytes) => found(&KEYS, &bytes.as_slice()).or_else(|| text(bytes)),
        Key::Keypad(_) => None,
    }
}

/// Typed text: anything but an escape sequence.
fn text(bytes: &[u8]) -> Option<Press<'_>> {
    (bytes.first() != Some(&0x1b)).then_some(Press::Text(bytes))
}

fn found<T: PartialEq>(keys: &[(T, Press<'static>)], key: &T) -> Option<Press<'static>> {
    keys.iter()
        .find(|(each, _)| each == key)
        .map(|(_, press)| *press)
}

/// What presses a button of a dialog's [`Foot`]: the host's input, as the
/// router decodes it.
pub(crate) trait Pressing {
    /// Takes a key or a mouse report: the button it presses, if any.
    fn input(&mut self, input: &Routed) -> Option<usize>;

    /// The button `mouse` presses, if it is a click on one the last frame
    /// showed.
    fn click(&self, mouse: Mouse) -> Option<usize>;
}

impl Pressing for Foot {
    fn input(&mut self, input: &Routed) -> Option<usize> {
        match input {
            Routed::Mouse(mouse) => self.click(*mouse),
            input => self.press(press(input)?),
        }
    }

    fn click(&self, mouse: Mouse) -> Option<usize> {
        let clicked = self.under(mouse.host_cell().into());
        clicked.filter(|_| mouse.gesture() == Gesture::Click)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        buttons::Button,
        router::{Begin, Pasted},
        theme::tests::bright,
    };
    use ratatui::{buffer::Buffer, layout::Rect};

    /// LNK-05 and DRW-08 (pure supplement, #1486): the space bar is a press
    /// of its own, but a pasted space or Enter is text, so that no paste
    /// presses a button; focus reports, keypad keys and escape sequences
    /// without a meaning are nothing.
    #[test]
    fn lnk_05_a_paste_is_text_and_never_a_press() {
        let key = |bytes: &[u8]| Routed::Key(Key::Bytes(bytes.to_vec()));
        for (bytes, wanted) in [
            (&b" "[..], Press::Space),
            (b"\r", Press::Enter),
            (b"\x1b[Z", Press::BackTab),
            (b"p", Press::Text(b"p")),
        ] {
            assert_eq!(press(&key(bytes)), Some(wanted));
        }
        for bytes in [&b" "[..], b"\r"] {
            let pasted = Routed::Paste(Pasted {
                begin: Begin::Started,
                bytes: bytes.to_vec(),
                ends: true,
            });
            assert_eq!(press(&pasted), Some(Press::Text(bytes)));
        }
        assert_eq!(press(&Routed::Key(Key::Escape)), Some(Press::Cancel));
        assert_eq!(press(&Routed::Key(Key::Cursor(b'D'))), Some(Press::Left));
        let nothing = [
            Routed::Focus(true),
            Routed::Key(Key::Keypad(b'p')),
            key(b"\x1b[3~"),
        ];
        assert_eq!(nothing.each_ref().map(press), [None; 3]);
    }

    /// LNK-06 (pure supplement, #1486): a click presses the button drawn
    /// under it, as Enter presses the focused one; a release there presses
    /// nothing, nor does a click beside the buttons, or any input that is
    /// neither a key nor a mouse report.
    #[test]
    fn lnk_06_a_click_presses_the_button_under_it() {
        let mut foot = Foot::new(0, 2);
        let mut buffer = Buffer::empty(Rect::new(0, 0, 24, 3));
        let row = Rect::new(2, 1, 22, 1);
        let buttons = [Button::new("Pair"), Button::new("Close")];
        foot.draw(&buttons, bright(), row, &mut buffer);
        let mouse = |column: u16, row: u16| Mouse {
            code: 0,
            column: column + 1,
            row: row + 1,
            released: false,
        };
        // `[ Pair ] [ Close ]`, two cells in.
        let clicked: Vec<_> = (0..22).map(|x| foot.click(mouse(x, 1))).collect();
        let mut wanted = vec![None; 22];
        wanted[2..10].fill(Some(0));
        wanted[11..20].fill(Some(1));
        assert_eq!(clicked, wanted);
        assert_eq!(foot.click(mouse(2, 0)), None);
        let released = Mouse {
            released: true,
            ..mouse(2, 1)
        };
        assert_eq!(foot.click(released), None);
        assert_eq!(foot.input(&Routed::Mouse(mouse(11, 1))), Some(1));
        assert_eq!(foot.input(&Routed::Mouse(released)), None);
        let enter = Routed::Key(Key::Bytes(b"\r".to_vec()));
        assert_eq!(foot.input(&enter), Some(0), "a click moves no focus");
        assert_eq!(foot.input(&Routed::Focus(true)), None);
    }
}
