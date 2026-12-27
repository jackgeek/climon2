//! The command ID registry (#975): one ordered list of the ID of every
//! command the monitor has, and of every one it no longer has. An ID is
//! what the saved key bindings file, `<climon2 home>/keybindings.toml`,
//! names a command by.
//!
//! It is the config registry's shape ([`crate::config::registry`]) under
//! the same rules (ADR 0022): an ID is never dropped, never renamed and
//! never given to another command. A command climon2 no longer has moves
//! to [`retired`], and the file's reader ignores its entries like
//! those of a command it does not know. `tests/command_registry.rs` holds
//! this list to its own past.
//!
//! What a command is called, what it does and its default keys, which are
//! free to change, are in the monitor library's command table. Its tests
//! hold that table, and the one in docs/tui/keyboard.md, to this list.

/// A command climon2 no longer has.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Retired {
    pub id: &'static str,
    /// The first final release without it, such as `0.1.0`.
    pub retired_in: &'static str,
    /// The ID of the live command that replaced it, if one did.
    pub replaced_by: Option<&'static str>,
}

const IDS: [&str; 35] = [
    "palette",
    "mode.direct",
    "mode.prefixed",
    "sessions.focus",
    "sessions.large",
    "sessions.collapse",
    "sessions.next",
    "sessions.previous",
    "attention.jump",
    "clipboard.copy",
    "selection.copy",
    "session.snapshot",
    "session.take_control",
    "session.delete",
    "session.annotations",
    "session.rename",
    "session.colour",
    "session.note",
    "session.revert_field",
    "session.send_prefix",
    "session.send_key",
    "drawers.toggle",
    "focus.next",
    "focus.previous",
    "chrome.toggle",
    "bell.toggle",
    "keys.list",
    "links.open",
    "links.pair",
    "links.edit",
    "links.disconnect",
    "links.reconnect",
    "links.answer",
    "links.forget",
    "exit",
];

/// Every live command's ID, in the palette's order.
pub fn ids() -> &'static [&'static str] {
    &IDS
}

/// Every retired command. None has been yet.
pub fn retired() -> &'static [Retired] {
    &[]
}
