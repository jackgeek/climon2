//! `session_delete` (web view protocol): what a web view asks to have
//! deleted. It names the offer that its confirmation showed, so that what
//! is done is what the user confirmed. Whether that is still the offer is
//! decided where the Delete is begun ([`crate::library`]).
use serde::{Deserialize, Serialize};

/// What a Delete does: the protocol's word for each offer, in a row and in
/// a request.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Offered {
    /// Ends the session's program and removes the session.
    Terminate,
    /// Removes the session, which has ended.
    Remove,
}

/// The Delete that the user of a web view confirmed.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Delete {
    /// The session reference of the session.
    pub(crate) session: String,
    /// What the confirmation said would happen.
    pub(crate) offer: Offered,
}
