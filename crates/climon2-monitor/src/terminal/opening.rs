//! Whether the terminal interface takes control as a session's client opens
//! (#1963). It takes control of every session it comes to show, and one it
//! selected while no client was connected comes to be shown once its client
//! opens. Two things withhold that until the user asks for the session: the
//! last word on its control was that another client took it from this
//! monitor, or that the monitor dropped its client for an update over the
//! model's limit (#119). Both outlast the connection, however often it is
//! lost and opened again meanwhile. Pure.
use super::{Request, Terminal};

/// Where taking control as the client opens stands.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) enum Opening {
    /// Nothing is owed, and nothing keeps the next client that opens from
    /// being taken.
    #[default]
    Free,
    /// The client opened: control is asked for once there is room to show
    /// the session.
    Due,
    /// Nothing is taken until the user asks.
    Withheld,
}

impl Opening {
    /// Control ended, `taken` by another client or not, on a connection
    /// still `open` or not: a takeover withholds, and of the rest only what
    /// withholds outlasts the connection.
    pub(super) fn ended(self, taken: bool, open: bool) -> Self {
        match self {
            _ if taken => Self::Withheld,
            Self::Due if !open => Self::Free,
            other => other,
        }
    }
}

impl Terminal {
    /// The session's client opened, while a view that takes control of
    /// what it shows has it selected: whether control is owed.
    pub(crate) fn opened(&mut self) -> bool {
        let owed = self.opening == Opening::Free && self.finished.is_none();
        if owed {
            self.opening = Opening::Due;
        }
        owed
    }

    /// There is room to show the session: the request for the control owed
    /// since its client opened, once.
    pub(crate) fn due(&mut self) -> Option<Request> {
        let due = self.opening == Opening::Due && self.finished.is_none();
        due.then(|| self.acquire()).flatten()
    }

    /// The session comes to be shown, or its user chose it again: whatever
    /// happened before withholds nothing.
    pub(crate) fn afresh(&mut self) {
        self.opening = Opening::Free;
    }
}
