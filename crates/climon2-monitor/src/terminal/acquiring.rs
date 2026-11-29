//! Where a session terminal's Acquire stands on its connection (#511).

/// Whether an Acquire is awaited, or was given up by the end of the
/// connection.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) enum Acquiring {
    /// None is awaited.
    #[default]
    No,
    /// Submitted and not yet answered. It counts only while no control is
    /// held: a grant shows as held control instead, and every end of held
    /// control ends it.
    Awaited,
    /// The end of the connection gave up the one awaited: its answer is
    /// the loss's symptom.
    Abandoned,
}

impl Acquiring {
    /// After held control ends: an Acquire awaited is no longer, and the
    /// end of the connection, when the connection is not `open`, gives it
    /// up.
    pub(super) fn ended(self, open: bool) -> Self {
        match self {
            Self::Awaited if open => Self::No,
            Self::Awaited => Self::Abandoned,
            other => other,
        }
    }
}
