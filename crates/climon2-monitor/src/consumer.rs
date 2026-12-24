//! What a consumer of the monitor library reports (ADR 0011): only what
//! the library cannot know. The library asks when it needs an answer, so
//! none is ever stale; a consumer answers from its own state and never
//! calls back into the library.
use crate::{HolderId, machine::SessionAt, registry::View, toast::Toast};
use climon2_core::protocol::TerminalSize;

/// The program that steps a [`Monitor`](crate::Monitor) and shows it on
/// its device: the terminal interface, the web monitor.
pub trait Consumer {
    /// The view `holder` shows its session in, which answers for that
    /// holder alone, for a consumer with several
    /// ([`Monitor::join`](crate::Monitor::join)); none while it answers
    /// for `holder` itself, as a consumer with one view does.
    fn view(&self, holder: HolderId) -> Option<&dyn Consumer> {
        let _ = holder;
        None
    }

    /// How it presents the selected session now.
    fn presence(&self) -> Presence;

    /// The row its session list highlights among `rows` (#476): none while
    /// the list is closed, `Some(None)` while it is open with no row
    /// highlighted.
    fn highlighted(&self, rows: &[View]) -> Option<Option<SessionAt>>;

    /// Whether the user's window has focus.
    fn focused(&self) -> bool;

    /// The size it can show a session at; none while it has no room for
    /// one.
    fn size(&self) -> Option<TerminalSize>;

    /// Whether it has room to show `toast`.
    fn fits(&self, toast: &Toast) -> bool;

    /// Whether `toast`, where it would place it, covers any cell of a
    /// session's canvas of `geometry` (columns, rows), or of all the room
    /// it has for a canvas before the session has a geometry.
    fn obscures(&self, toast: &Toast, geometry: Option<(u16, u16)>) -> bool;
}

/// Who answers for `holder`: its own view, or `consumer` itself.
pub(crate) fn view(consumer: &dyn Consumer, holder: HolderId) -> &dyn Consumer {
    consumer.view(holder).unwrap_or(consumer)
}

/// How a consumer presents the selected session (#618, #847): what it
/// paints, and where the user's focus is.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Presence {
    /// Something modal of the consumer's hides the canvas. The session
    /// takes no input and is not viewed, its application has focus-out,
    /// its toasts are eligible as under a menu, and its history is not
    /// offered.
    Covered,
    /// The consumer has not painted the canvas yet, and nothing of its own
    /// hides it: a browser still draws what it was sent (#1371). As
    /// [`Self::Covered`], but an acknowledgement that waits for the session
    /// to be viewed goes on waiting.
    Undrawn,
    /// The canvas is painted and takes input, but the user's focus is
    /// elsewhere in the consumer. The session is not viewed, its
    /// application has focus-out, its toasts are eligible as under a menu,
    /// and its history is offered.
    Glanced,
    /// The canvas has the user's focus. The session is viewed once
    /// painted, its application's focus follows the user's window, and
    /// its history is offered.
    Viewed,
}

impl Presence {
    /// Whether the canvas is painted: it may take input, and its history
    /// is offered.
    pub(crate) fn painted(self) -> bool {
        !matches!(self, Self::Covered | Self::Undrawn)
    }

    /// Whether something of the consumer's hides the canvas: that ends an
    /// acknowledgement which waits for the session to be viewed.
    pub(crate) fn hidden(self) -> bool {
        self == Self::Covered
    }

    /// Whether the user's focus is on the canvas: only then is the session
    /// viewed and its application focused, and only otherwise are its
    /// toasts eligible as under a menu.
    pub(crate) fn attended(self) -> bool {
        self == Self::Viewed
    }
}

#[cfg(test)]
mod tests {
    use super::Presence::{self, *};

    /// #847, #1371: a covered canvas and one not drawn yet are unpainted,
    /// and only the first is hidden; only a viewed one has the user's
    /// focus, and a glanced one is painted without it.
    #[test]
    fn a_glanced_canvas_is_painted_but_not_attended() {
        let rules =
            |presence: Presence| (presence.painted(), presence.attended(), presence.hidden());
        assert_eq!(rules(Covered), (false, false, true));
        assert_eq!(rules(Undrawn), (false, false, false));
        assert_eq!(rules(Glanced), (true, false, false));
        assert_eq!(rules(Viewed), (true, true, false));
    }
}
