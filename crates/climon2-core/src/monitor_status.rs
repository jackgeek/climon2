//! A running hub monitor's status file (#792; spec #705 as amended on
//! 2026-12-08; resolutions #780 and #769): what each relay's link thread
//! last reported, for `c2 monitor list`. Each running monitor keeps one, in
//! its home's `links/status/` folder, named by its monitor instance ID.
//!
//! The file is one line of JSON. Its header, the process ID and the
//! instance ID, reads whatever the file's `version`; only the per-relay part
//! is version-specific. Each relay's entry is its link thread's last report,
//! typed: no label, no reason text, no store fact and no store health. A
//! relay with no report yet is absent. A cause this release does not know
//! reads as [`Cause::Unknown`], and fields it does not know are tolerated,
//! so a running monitor of another build is still read. This module parses
//! and performs no I/O.
use crate::pairing::PublicKey;
use serde::{Deserialize, Serialize};
use std::io;

/// The folder of the status files, in a home's `links/` folder.
pub const FOLDER: &str = "status";

const VERSION: u32 = 1;

/// What a status file says of the monitor that writes it, whatever its
/// version.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Header {
    /// The monitor's process ID.
    pub process: u32,
    /// Its monitor instance ID, 32 lowercase hexadecimal digits: also the
    /// file's name.
    pub instance: String,
}

/// A status file of this release's version.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Status {
    pub header: Header,
    /// Each relay whose link thread reported anything yet.
    pub relays: Vec<RelayReport>,
}

/// One relay's link thread's last report.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct RelayReport {
    /// The relay's pinned public key.
    pub relay_public_key: PublicKey,
    #[serde(flatten)]
    pub report: Report,
}

/// What a relay's link thread last reported, as the `link` field says.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "link", rename_all = "snake_case")]
pub enum Report {
    /// It does not dial: its record is disconnected or marked as forgotten
    /// by the relay.
    Idle,
    /// It dials.
    Dialling,
    /// A link connection is established, the relay naming `release` in its
    /// Hello.
    Linked { release: String },
    /// A dial or a link ended for `cause`, and is dialled again as `retry`
    /// says; `behind` names the machine to upgrade for an incompatible one.
    Down {
        cause: Cause,
        retry: Retry,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        behind: Option<Behind>,
    },
}

/// Why a link is down: the relay's Close, the monitor's own, or a loss.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Cause {
    LinkLost,
    RelayStopping,
    RelayRestarting,
    Cut,
    NotPaired,
    OnHold,
    Busy,
    Replaced,
    ProtocolViolation,
    RelayFull,
    Incompatible,
    Disconnected,
    Forgotten,
    Stopped,
    /// A cause another release wrote, which this one does not know.
    #[serde(other)]
    Unknown,
}

/// How a link that is down is dialled again.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Retry {
    /// After the ordinary backoff.
    Backoff,
    /// Every 60 seconds.
    Slow,
    /// Never.
    Never,
}

/// The machine that must upgrade when the two ends share no link revision.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Behind {
    Relay,
    Monitor,
}

/// A status file, as read.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Read {
    /// Of this release's version.
    Current(Status),
    /// Of another version: only its header is read.
    Other(Header),
}

/// The status file of the monitor whose instance ID is `name`.
pub fn status_file(name: &str) -> String {
    format!("{name}.json")
}

/// The lock beside the status file of the monitor whose instance ID is
/// `name`, held while it runs.
pub fn lock_file(name: &str) -> String {
    format!("{name}.lock")
}

/// The instance ID of the monitor whose file in the status folder is named
/// `file`: its status file, its lock, or a write cut short,
/// `.<name>.json.<random>.tmp`.
pub fn owner(file: &str) -> &str {
    let name = file.trim_start_matches('.');
    name.split_once('.').map_or(name, |(name, _)| name)
}

/// `status` as its file holds it: one line of JSON and a newline.
pub fn encode(status: &Status) -> Vec<u8> {
    let file = File {
        version: VERSION,
        header: status.header.clone(),
        relays: status.relays.clone(),
    };
    let mut line = serde_json::to_vec(&file).expect("a status file always encodes");
    line.push(b'\n');
    line
}

/// The status file `bytes` hold. Anything that is not a whole file is an
/// `InvalidData` error, `damaged status file: <reason>`.
pub fn decode(bytes: &[u8]) -> io::Result<Read> {
    let versioned: Versioned = crate::json::from_object(bytes).map_err(|error| damaged(&error))?;
    if versioned.version != VERSION {
        return Ok(Read::Other(versioned.header));
    }
    let file: File = crate::json::from_object(bytes).map_err(|error| damaged(&error))?;
    Ok(Read::Current(Status {
        header: file.header,
        relays: file.relays,
    }))
}

/// A parse failure, by position.
fn damaged(error: &serde_json::Error) -> io::Error {
    let (line, column) = (error.line(), error.column());
    io::Error::new(
        io::ErrorKind::InvalidData,
        format!("damaged status file: malformed at line {line} column {column}"),
    )
}

/// The parts of a file every version has.
#[derive(Deserialize)]
struct Versioned {
    version: u32,
    #[serde(flatten)]
    header: Header,
}

#[derive(Deserialize, Serialize)]
struct File {
    version: u32,
    #[serde(flatten)]
    header: Header,
    relays: Vec<RelayReport>,
}
