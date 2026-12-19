//! Capability families: the tokens a peer requires, permits or advertises.
use super::FrameLimit;
use crate::{
    ContractError,
    names::{name, named},
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// A revision-1 capability family. Support is advertised, never inferred
/// from a release.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum Family {
    /// Core: control, readiness, viewing, leave, final results and kill.
    DaemonWireV1,
    /// Passive monitor entry, successor registration and promotion.
    MonitorV1,
    TitleV1,
    StatusV1,
    /// Requires `status-v1`.
    NotificationV1,
    ProgressV1,
    /// Optional non-user application focus.
    FocusV1,
    /// Ctrl+Break for the command's console, which only Windows sessions
    /// advertise (#326).
    BreakV1,
    /// Clipboard copies reported by value (#476).
    ClipboardV1,
    /// A session's name, colour and note (#607).
    AnnotationsV1,
    /// Yield and Retake: a monitor gives up a session it stops showing and
    /// takes it back only if nobody controlled it since (ADR 0019).
    YieldV1,
}

const FAMILIES: [(Family, &str); 11] = [
    (Family::DaemonWireV1, "daemon-wire-v1"),
    (Family::MonitorV1, "monitor-v1"),
    (Family::TitleV1, "title-v1"),
    (Family::StatusV1, "status-v1"),
    (Family::NotificationV1, "notification-v1"),
    (Family::ProgressV1, "progress-v1"),
    (Family::FocusV1, "focus-v1"),
    (Family::BreakV1, "break-v1"),
    (Family::ClipboardV1, "clipboard-v1"),
    (Family::AnnotationsV1, "annotations-v1"),
    (Family::YieldV1, "yield-v1"),
];

impl Family {
    pub fn token(self) -> &'static str {
        name(&FAMILIES, self)
    }

    /// Tokens are case-sensitive; an unknown token is not a family.
    pub fn from_token(text: &str) -> Option<Self> {
        named(&FAMILIES, text)
    }
}

/// The daemon's maximum request and server frame lengths, each counting the
/// type byte and body.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
pub struct FrameLimits {
    pub max_request_frame_bytes: FrameLimit,
    pub max_server_frame_bytes: FrameLimit,
}

/// Revision-1 support advertised in hello: `daemon-wire-v1`, the other
/// families and the `daemon_wire_v1` frame limits.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct Advertisement {
    families: BTreeSet<Family>,
    limits: FrameLimits,
}

impl Advertisement {
    /// `daemon-wire-v1` is always part of the advertisement.
    pub fn new(families: impl IntoIterator<Item = Family>, limits: FrameLimits) -> Self {
        let mut families: BTreeSet<_> = families.into_iter().collect();
        families.insert(Family::DaemonWireV1);
        Self { families, limits }
    }

    pub fn supports(&self, family: Family) -> bool {
        self.families.contains(&family)
    }

    pub fn families(&self) -> impl Iterator<Item = Family> + '_ {
        self.families.iter().copied()
    }

    pub fn limits(&self) -> FrameLimits {
        self.limits
    }

    pub(crate) fn tokens(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.families().map(Family::token)
    }
}

/// A capability array: unique, case-sensitive tokens in the order sent.
/// Unknown tokens are kept for the receiver to judge.
#[derive(Clone, Debug, Default, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "Vec<String>", into = "Vec<String>")]
pub struct Families(Vec<String>);

impl Families {
    pub fn new(tokens: Vec<String>) -> Option<Self> {
        let unique: BTreeSet<&String> = tokens.iter().collect();
        (unique.len() == tokens.len()).then_some(Self(tokens))
    }

    pub fn tokens(&self) -> &[String] {
        &self.0
    }

    fn overlaps(&self, other: &Self) -> bool {
        self.0.iter().any(|token| other.0.contains(token))
    }
}

impl TryFrom<Vec<String>> for Families {
    type Error = ContractError;

    fn try_from(tokens: Vec<String>) -> Result<Self, Self::Error> {
        Self::new(tokens).ok_or_else(|| ContractError("repeated capability".into()))
    }
}

impl From<Families> for Vec<String> {
    fn from(families: Families) -> Self {
        families.0
    }
}

/// Open's required and optional capability arrays, which never overlap.
#[derive(Clone, Debug, Default, Eq, Hash, PartialEq)]
pub struct Requested {
    required: Families,
    optional: Families,
}

impl Requested {
    pub fn new(required: Families, optional: Families) -> Option<Self> {
        (!required.overlaps(&optional)).then_some(Self { required, optional })
    }

    pub fn required(&self) -> &Families {
        &self.required
    }

    pub fn optional(&self) -> &Families {
        &self.optional
    }

    /// The same request with only the optional families `keep` accepts, in
    /// their order: a subset of a valid request is valid.
    pub fn retain_optional(&self, mut keep: impl FnMut(&str) -> bool) -> Self {
        let mut optional = self.optional.clone();
        optional.0.retain(|token| keep(token));
        Self {
            required: self.required.clone(),
            optional,
        }
    }
}
