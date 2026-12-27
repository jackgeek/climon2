//! Host input a real terminal sends its application, encoded as xterm
//! documents it: focus reports (`CSI I`, `CSI O`), SGR mouse reports
//! (`CSI < Cb ; Cx ; Cy M` or `m`) and bracketed paste (`CSI 200 ~`, `CSI 201 ~`).
//! A real terminal sends each only in the modes the application enabled.

use alacritty_terminal::term::TermMode;

/// A mouse button that presses, drags and releases.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseButton {
    Left,
    Middle,
    Right,
}

impl MouseButton {
    /// The SGR button code `Cb`.
    fn code(self) -> u8 {
        match self {
            Self::Left => 0,
            Self::Middle => 1,
            Self::Right => 2,
        }
    }
}

/// A host mouse action, reported in SGR encoding (`CSI ? 1006 h`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mouse {
    /// The button goes down: `Cb` is the button, ending in `M`.
    Press(MouseButton),
    /// The pointer moves with the button held: `Cb` is the button plus 32.
    /// Only button-event or any-event tracking reports it.
    Drag(MouseButton),
    /// The button goes up: `Cb` is the button, ending in `m`.
    Release(MouseButton),
    /// One wheel notch up: `Cb` 64.
    WheelUp,
    /// One wheel notch down: `Cb` 65.
    WheelDown,
}

impl Mouse {
    /// The tracking modes that report this action, named for a refusal.
    fn tracking(self) -> (TermMode, &'static str) {
        match self {
            Self::Drag(_) => (
                TermMode::MOUSE_DRAG | TermMode::MOUSE_MOTION,
                "button-event or any-event mouse tracking (CSI ? 1002 h or CSI ? 1003 h)",
            ),
            _ => (
                TermMode::MOUSE_MODE,
                "mouse tracking (CSI ? 1000 h, CSI ? 1002 h or CSI ? 1003 h)",
            ),
        }
    }

    /// The SGR button code `Cb`, without modifiers, and final byte.
    fn code(self) -> (u8, char) {
        match self {
            Self::Press(button) => (button.code(), 'M'),
            Self::Drag(button) => (button.code() + 32, 'M'),
            Self::Release(button) => (button.code(), 'm'),
            Self::WheelUp => (64, 'M'),
            Self::WheelDown => (65, 'M'),
        }
    }
}

/// Keys held during a mouse action, which add to its SGR button code `Cb`:
/// Shift 4, Alt (Meta) 8.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MouseModifiers {
    pub alt: bool,
    pub shift: bool,
}

impl MouseModifiers {
    /// No key held.
    pub const NONE: Self = Self {
        alt: false,
        shift: false,
    };
    /// Alt held.
    pub const ALT: Self = Self {
        alt: true,
        shift: false,
    };
    /// Shift held.
    pub const SHIFT: Self = Self {
        alt: false,
        shift: true,
    };

    /// What the held keys add to `Cb`.
    fn code(self) -> u8 {
        4 * u8::from(self.shift) + 8 * u8::from(self.alt)
    }
}

/// How many times a click presses and releases its button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Click {
    Single,
    Double,
    Triple,
}

impl Click {
    fn presses(self) -> usize {
        match self {
            Self::Single => 1,
            Self::Double => 2,
            Self::Triple => 3,
        }
    }
}

/// The emulated host's state that decides whether and how it reports input.
pub(crate) struct Host {
    pub(crate) mode: TermMode,
    pub(crate) rows: usize,
    pub(crate) columns: usize,
}

impl Host {
    pub(crate) fn focus(&self, focused: bool) -> Result<Vec<u8>, String> {
        self.require(TermMode::FOCUS_IN_OUT, "focus reporting (CSI ? 1004 h)")?;
        Ok(if focused { b"\x1b[I" } else { b"\x1b[O" }.to_vec())
    }

    pub(crate) fn paste(&self, text: &[u8]) -> Result<Vec<u8>, String> {
        self.require(TermMode::BRACKETED_PASTE, "bracketed paste (CSI ? 2004 h)")?;
        Ok([b"\x1b[200~", text, b"\x1b[201~"].concat())
    }

    /// `row` and `column` are 0-based; SGR reports them 1-based, column first.
    pub(crate) fn mouse(
        &self,
        action: Mouse,
        modifiers: MouseModifiers,
        row: usize,
        column: usize,
    ) -> Result<Vec<u8>, String> {
        self.require(TermMode::SGR_MOUSE, "SGR mouse encoding (CSI ? 1006 h)")?;
        let (tracking, name) = action.tracking();
        self.require(tracking, name)?;
        if row >= self.rows || column >= self.columns {
            return Err(format!(
                "cell ({row}, {column}) is outside the {}x{} screen",
                self.rows, self.columns
            ));
        }
        let (code, end) = action.code();
        let code = code + modifiers.code();
        Ok(format!("\x1b[<{code};{};{}{end}", column + 1, row + 1).into_bytes())
    }

    /// Each press and release of `click`, in order, as one run of bytes.
    pub(crate) fn click(
        &self,
        button: MouseButton,
        click: Click,
        modifiers: MouseModifiers,
        row: usize,
        column: usize,
    ) -> Result<Vec<u8>, String> {
        let press = self.mouse(Mouse::Press(button), modifiers, row, column)?;
        let release = self.mouse(Mouse::Release(button), modifiers, row, column)?;
        Ok([press, release].concat().repeat(click.presses()))
    }

    fn require(&self, needed: TermMode, name: &str) -> Result<(), String> {
        if self.mode.intersects(needed) {
            Ok(())
        } else {
            Err(format!(
                "a real terminal would not send this: the application has not enabled {name}"
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Click, Host, Mouse, MouseButton, MouseModifiers};
    use alacritty_terminal::term::TermMode;

    fn host(mode: TermMode) -> Host {
        Host {
            mode,
            rows: 24,
            columns: 80,
        }
    }

    fn tracking() -> Host {
        host(TermMode::MOUSE_REPORT_CLICK | TermMode::MOUSE_DRAG | TermMode::SGR_MOUSE)
    }

    /// #1470: Shift adds 4 and Alt 8 to every action's `Cb`, press, drag,
    /// release and wheel alike.
    #[test]
    fn modifiers_add_to_the_button_code() {
        let both = MouseModifiers {
            alt: true,
            shift: true,
        };
        let cases: [(Mouse, MouseModifiers, &[u8]); 6] = [
            (
                Mouse::Press(MouseButton::Left),
                MouseModifiers::NONE,
                b"\x1b[<0;6;3M",
            ),
            (
                Mouse::Press(MouseButton::Left),
                MouseModifiers::SHIFT,
                b"\x1b[<4;6;3M",
            ),
            (
                Mouse::Press(MouseButton::Left),
                MouseModifiers::ALT,
                b"\x1b[<8;6;3M",
            ),
            (Mouse::Drag(MouseButton::Right), both, b"\x1b[<46;6;3M"),
            (
                Mouse::Release(MouseButton::Middle),
                MouseModifiers::ALT,
                b"\x1b[<9;6;3m",
            ),
            (Mouse::WheelDown, MouseModifiers::SHIFT, b"\x1b[<69;6;3M"),
        ];
        for (action, modifiers, expected) in cases {
            let sent = tracking().mouse(action, modifiers, 2, 5).unwrap();
            assert_eq!(sent, expected, "{action:?} {modifiers:?}");
        }
        assert_eq!(MouseModifiers::default(), MouseModifiers::NONE);
    }

    /// #1470: a click is its presses and releases in one run of bytes, so a
    /// program reads a double or triple click whole, whatever the time.
    #[test]
    fn a_click_is_every_press_and_release_at_once() {
        let left = |click, modifiers| {
            tracking()
                .click(MouseButton::Left, click, modifiers, 0, 0)
                .unwrap()
        };
        assert_eq!(
            left(Click::Single, MouseModifiers::NONE),
            b"\x1b[<0;1;1M\x1b[<0;1;1m"
        );
        assert_eq!(
            left(Click::Double, MouseModifiers::NONE),
            b"\x1b[<0;1;1M\x1b[<0;1;1m\x1b[<0;1;1M\x1b[<0;1;1m"
        );
        assert_eq!(
            left(Click::Triple, MouseModifiers::ALT),
            b"\x1b[<8;1;1M\x1b[<8;1;1m\x1b[<8;1;1M\x1b[<8;1;1m\x1b[<8;1;1M\x1b[<8;1;1m"
        );
        assert_eq!(
            tracking()
                .click(
                    MouseButton::Right,
                    Click::Single,
                    MouseModifiers::SHIFT,
                    23,
                    79
                )
                .unwrap(),
            b"\x1b[<6;80;24M\x1b[<6;80;24m"
        );
    }

    /// #1470: a click is refused whole, as its press would be: without SGR
    /// encoding or mouse tracking, or outside the screen.
    #[test]
    fn a_click_is_refused_as_its_press_is() {
        let click = |host: Host, row, column| {
            host.click(
                MouseButton::Left,
                Click::Double,
                MouseModifiers::NONE,
                row,
                column,
            )
        };
        assert!(click(host(TermMode::MOUSE_REPORT_CLICK), 0, 0).is_err());
        assert!(click(host(TermMode::SGR_MOUSE), 0, 0).is_err());
        assert!(click(tracking(), 24, 0).is_err());
        assert!(click(tracking(), 0, 80).is_err());
    }
}
