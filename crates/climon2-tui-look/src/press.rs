//! What a key means in a dialog that ends in buttons (#863, #1486). Each
//! terminal interface decodes its own keys into these.

/// What a key means in a dialog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press<'a> {
    Cancel,
    Enter,
    Tab,
    BackTab,
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    PageUp,
    PageDown,
    Back,
    /// The space bar: a space in a field, and a press of a focused button.
    /// A pasted space is text, which presses nothing.
    Space,
    /// Typed or pasted text.
    Text(&'a [u8]),
}
