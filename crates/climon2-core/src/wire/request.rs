//! Requests: client to session daemon, types `0x30` through `0x3e`.
use super::{
    AuthorityIds, Counter, Families, FatalCode, Frame, Geometry, Input, Requested, SetAnnotations,
    record::{self, ControlRecord, Decoder, by_name, flat_authority, nullable},
};
use crate::ContractError;
use serde::{Deserialize, Serialize, Serializer};

/// The first role request after hello. It selects the revision and
/// capability families before any effect.
#[derive(Clone, Debug, Eq, PartialEq, Deserialize)]
#[serde(try_from = "OpenFields")]
pub struct Open {
    pub request_id: Counter,
    pub revision: u32,
    pub capabilities: Requested,
    pub mode: Mode,
}

/// Monitor mode registers a passive monitor connection without geometry;
/// interactive mode attaches at the requested geometry.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Mode {
    Monitor,
    Interactive(Geometry),
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum ModeName {
    Monitor,
    Interactive,
}

impl Mode {
    fn new(name: ModeName, geometry: Option<Geometry>) -> Option<Self> {
        match (name, geometry) {
            (ModeName::Monitor, None) => Some(Self::Monitor),
            (ModeName::Interactive, Some(geometry)) => Some(Self::Interactive(geometry)),
            _ => None,
        }
    }

    fn members(&self) -> (ModeName, Option<&Geometry>) {
        match self {
            Self::Monitor => (ModeName::Monitor, None),
            Self::Interactive(geometry) => (ModeName::Interactive, Some(geometry)),
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OpenFields {
    request_id: Counter,
    revision: u32,
    required_capabilities: Families,
    optional_capabilities: Families,
    #[serde(deserialize_with = "by_name")]
    mode: ModeName,
    #[serde(deserialize_with = "nullable")]
    geometry: Option<Geometry>,
}

impl TryFrom<OpenFields> for Open {
    type Error = ContractError;

    fn try_from(fields: OpenFields) -> Result<Self, Self::Error> {
        let capabilities =
            Requested::new(fields.required_capabilities, fields.optional_capabilities);
        match (capabilities, Mode::new(fields.mode, fields.geometry)) {
            (Some(capabilities), Some(mode)) => Ok(Self {
                request_id: fields.request_id,
                revision: fields.revision,
                capabilities,
                mode,
            }),
            _ => Err(ContractError("invalid Open".into())),
        }
    }
}

#[derive(Serialize)]
struct OpenMembers<'a> {
    request_id: Counter,
    revision: u32,
    required_capabilities: &'a Families,
    optional_capabilities: &'a Families,
    mode: ModeName,
    geometry: Option<&'a Geometry>,
}

impl Serialize for Open {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let (mode, geometry) = self.mode.members();
        OpenMembers {
            request_id: self.request_id,
            revision: self.revision,
            required_capabilities: self.capabilities.required(),
            optional_capabilities: self.capabilities.optional(),
            mode,
            geometry,
        }
        .serialize(serializer)
    }
}

/// Resize `0x32`: requested geometry under the current control period and
/// restoration, even before readiness. Acceptance is not the actual geometry,
/// which the Geometry event reports.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(from = "ResizeFields", into = "ResizeFields")]
pub struct Resize {
    pub request_id: Counter,
    pub authority: AuthorityIds,
    pub geometry: Geometry,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ResizeFields {
    request_id: Counter,
    period: Counter,
    restoration_id: Counter,
    geometry: Geometry,
}

flat_authority!(
    Resize,
    ResizeFields {
        request_id,
        geometry
    }
);

/// Acquire `0x33`: an explicit request for control. While already
/// controlling it is a no-op that keeps the period and restoration.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Acquire {
    pub request_id: Counter,
}

/// Ready `0x34`: the complete current restoration is applied, not merely
/// received.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(from = "ReadyFields", into = "ReadyFields")]
pub struct Ready {
    pub request_id: Counter,
    pub authority: AuthorityIds,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ReadyFields {
    request_id: Counter,
    period: Counter,
    restoration_id: Counter,
}

flat_authority!(Ready, ReadyFields { request_id });

/// Set viewing `0x35`: whether this attachment is viewing; true requires
/// readiness. It is a fact report, never an acknowledgement.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(from = "SetViewingFields", into = "SetViewingFields")]
pub struct SetViewing {
    pub request_id: Counter,
    pub authority: AuthorityIds,
    pub viewing: bool,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SetViewingFields {
    request_id: Counter,
    period: Counter,
    restoration_id: Counter,
    viewing: bool,
}

flat_authority!(
    SetViewing,
    SetViewingFields {
        request_id,
        viewing
    }
);

/// Acknowledge attention `0x36`: acknowledges whatever attention is pending.
/// It names no episode.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(from = "AcknowledgeFields", into = "AcknowledgeFields")]
pub struct Acknowledge {
    pub request_id: Counter,
    pub authority: AuthorityIds,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct AcknowledgeFields {
    request_id: Counter,
    period: Counter,
    restoration_id: Counter,
}

flat_authority!(Acknowledge, AcknowledgeFields { request_id });

/// Accepted departure: removes a passive registration and any attachment.
#[derive(Clone, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Leave {
    pub request_id: Counter,
}

/// Standalone kill: a first role request that is never an attachment.
#[derive(Clone, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Kill {
    pub request_id: Counter,
    pub revision: u32,
    pub required_capabilities: Families,
}

/// Focus `0x39`: the desired application focus, which needs `focus-v1`. It
/// is non-user traffic: never Input, never an acknowledgement.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(from = "FocusFields", into = "FocusFields")]
pub struct Focus {
    pub request_id: Counter,
    pub authority: AuthorityIds,
    pub focused: bool,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct FocusFields {
    request_id: Counter,
    period: Counter,
    restoration_id: Counter,
    focused: bool,
}

flat_authority!(
    Focus,
    FocusFields {
        request_id,
        focused
    }
);

/// Break `0x3a`: Ctrl+Break for the command's console, which needs
/// `break-v1` (#326). It names the authority alone and is never Input.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(from = "BreakFields", into = "BreakFields")]
pub struct Break {
    pub request_id: Counter,
    pub authority: AuthorityIds,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct BreakFields {
    request_id: Counter,
    period: Counter,
    restoration_id: Counter,
}

flat_authority!(Break, BreakFields { request_id });

/// Yield `0x3c`: a monitor gives up a session it stops showing, which needs
/// `yield-v1` (ADR 0019). Its connection stays open, as a passive monitor
/// connection.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Yield {
    pub request_id: Counter,
}

/// Retake `0x3d`: a monitor takes back control it yielded, which needs
/// `yield-v1` (ADR 0019). `period` is the control period it last held;
/// the session daemon grants the request only if none has started since.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Retake {
    pub request_id: Counter,
    pub period: Counter,
}

/// Pull clipboard `0x3e`: fetch the copy the session daemon holds, which
/// needs `clipboard-v1` (ADR 0023). It names no authority: any connection
/// that selected the family may pull, whatever its control.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PullClipboard {
    pub request_id: Counter,
}

impl ControlRecord for Open {
    const CODE: u8 = 0x30;
}

impl ControlRecord for Resize {
    const CODE: u8 = 0x32;
}

impl ControlRecord for Acquire {
    const CODE: u8 = 0x33;
}

impl ControlRecord for Ready {
    const CODE: u8 = 0x34;
}

impl ControlRecord for SetViewing {
    const CODE: u8 = 0x35;
}

impl ControlRecord for Acknowledge {
    const CODE: u8 = 0x36;
}

impl ControlRecord for Leave {
    const CODE: u8 = 0x37;
}

impl ControlRecord for Kill {
    const CODE: u8 = 0x38;
}

impl ControlRecord for Focus {
    const CODE: u8 = 0x39;
}

impl ControlRecord for Break {
    const CODE: u8 = 0x3a;
}

impl ControlRecord for Yield {
    const CODE: u8 = 0x3c;
}

impl ControlRecord for Retake {
    const CODE: u8 = 0x3d;
}

impl ControlRecord for PullClipboard {
    const CODE: u8 = 0x3e;
}

/// Every request the session daemon decodes.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Request {
    Open(Open),
    Input(Input),
    Resize(Resize),
    Acquire(Acquire),
    Ready(Ready),
    SetViewing(SetViewing),
    Acknowledge(Acknowledge),
    Leave(Leave),
    Kill(Kill),
    Focus(Focus),
    Break(Break),
    SetAnnotations(SetAnnotations),
    Yield(Yield),
    Retake(Retake),
    PullClipboard(PullClipboard),
}

const DECODERS: [(u8, Decoder<Request>); 15] = [
    (Open::CODE, |body| record::decode(body).map(Request::Open)),
    (Input::CODE, |body| Input::decode(body).map(Request::Input)),
    (Resize::CODE, |body| {
        record::decode(body).map(Request::Resize)
    }),
    (Acquire::CODE, |body| {
        record::decode(body).map(Request::Acquire)
    }),
    (Ready::CODE, |body| record::decode(body).map(Request::Ready)),
    (SetViewing::CODE, |body| {
        record::decode(body).map(Request::SetViewing)
    }),
    (Acknowledge::CODE, |body| {
        record::decode(body).map(Request::Acknowledge)
    }),
    (Leave::CODE, |body| record::decode(body).map(Request::Leave)),
    (Kill::CODE, |body| record::decode(body).map(Request::Kill)),
    (Focus::CODE, |body| record::decode(body).map(Request::Focus)),
    (Break::CODE, |body| record::decode(body).map(Request::Break)),
    (SetAnnotations::CODE, |body| {
        record::decode(body).map(Request::SetAnnotations)
    }),
    (Yield::CODE, |body| record::decode(body).map(Request::Yield)),
    (Retake::CODE, |body| {
        record::decode(body).map(Request::Retake)
    }),
    (PullClipboard::CODE, |body| {
        record::decode(body).map(Request::PullClipboard)
    }),
];

impl Request {
    /// Decode a frame the session daemon received.
    pub fn from_frame(frame: &Frame) -> Result<Self, FatalCode> {
        record::dispatch(frame, &DECODERS, record::SERVER_TYPES)
    }

    /// The ID every request carries: its Response echoes it, and a
    /// well-formed request consumes it even when it is then rejected.
    pub fn request_id(&self) -> Counter {
        let (Self::Open(Open { request_id, .. })
        | Self::Input(Input { request_id, .. })
        | Self::Resize(Resize { request_id, .. })
        | Self::Acquire(Acquire { request_id })
        | Self::Ready(Ready { request_id, .. })
        | Self::SetViewing(SetViewing { request_id, .. })
        | Self::Acknowledge(Acknowledge { request_id, .. })
        | Self::Leave(Leave { request_id })
        | Self::Kill(Kill { request_id, .. })
        | Self::Focus(Focus { request_id, .. })
        | Self::Break(Break { request_id, .. })
        | Self::SetAnnotations(SetAnnotations { request_id, .. })
        | Self::Yield(Yield { request_id })
        | Self::Retake(Retake { request_id, .. })
        | Self::PullClipboard(PullClipboard { request_id })) = self;
        *request_id
    }
}
