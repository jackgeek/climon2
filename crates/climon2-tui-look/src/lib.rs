//! The TUI look (#2333): how climon2's terminal interfaces draw what is
//! their own. The colours the settings and the host allow, and none under
//! `tui.color = "never"` or `NO_COLOR` ([`theme`]); a dialog's box and title
//! ([`dialog`]) over a darkened page ([`backdrop`]); its buttons
//! ([`buttons`]), its scroll bar ([`scroll_bar`]) and the highlighted row
//! ([`highlight`]). It draws into a Ratatui buffer and does no more: it
//! reads no environment, writes to no terminal and decodes no key. Its
//! callers hand it the settings, the host's reported colours ([`palette`])
//! and what a key means in a dialog ([`press`]).

pub mod backdrop;
pub mod buttons;
pub mod dialog;
pub mod highlight;
mod mix;
pub mod palette;
pub mod press;
pub mod scroll_bar;
pub mod theme;
