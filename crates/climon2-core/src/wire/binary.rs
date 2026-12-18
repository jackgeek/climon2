//! Binary records: Input `0x31` and Display `0x49`, where a header of
//! nonzero big-endian u64 counters comes first, and Clipboard `0x4e`, where
//! a kind byte does. The payload after it is exact bytes, never text: a NUL
//! does not end it and its UTF-8 is never checked.
use super::{AuthorityIds, Counter, FatalCode, Frame, record::correlated};
use crate::json::Object;
use serde::{Deserialize, Serialize};
use std::{array, num::NonZeroU64};

/// Input `0x31`: user bytes for the application under the current control
/// period and restoration. An empty payload is still identifiable, so the
/// session daemon rejects it with an operational error instead of failing
/// the connection.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct Input {
    pub request_id: Counter,
    pub authority: AuthorityIds,
    pub payload: Vec<u8>,
}

impl Input {
    pub const CODE: u8 = 0x31;

    pub fn to_frame(&self) -> Frame {
        let AuthorityIds {
            period,
            restoration_id,
        } = self.authority;
        frame(
            Self::CODE,
            [self.request_id, period, restoration_id],
            &self.payload,
        )
    }

    pub(crate) fn decode(body: &[u8]) -> Result<Self, FatalCode> {
        let ([request_id, period, restoration_id], payload) = split(Self::CODE, body)?;
        Ok(Self {
            request_id,
            authority: AuthorityIds {
                period,
                restoration_id,
            },
            payload: payload.to_vec(),
        })
    }
}

/// Display `0x49`: terminal bytes for the controller under its control
/// period and restoration. An empty payload is an invalid operation for the
/// client to judge, not a malformed record.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct Display {
    pub authority: AuthorityIds,
    pub payload: Vec<u8>,
}

impl Display {
    pub const CODE: u8 = 0x49;

    pub fn to_frame(&self) -> Frame {
        let AuthorityIds {
            period,
            restoration_id,
        } = self.authority;
        frame(Self::CODE, [period, restoration_id], &self.payload)
    }

    pub(crate) fn decode(body: &[u8]) -> Result<Self, FatalCode> {
        let ([period, restoration_id], payload) = split(Self::CODE, body)?;
        Ok(Self {
            authority: AuthorityIds {
                period,
                restoration_id,
            },
            payload: payload.to_vec(),
        })
    }
}

/// A copy the session daemon holds (ADR 0023): its copy number, a counter
/// from 1 for each session, and its size in bytes, at least one. A notice
/// and a pull's answer name it; neither carries its bytes.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(from = "Object<HeldCopyFields>")]
pub struct HeldCopy {
    pub number: Counter,
    pub size: NonZeroU64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct HeldCopyFields {
    number: Counter,
    size: NonZeroU64,
}

impl From<Object<HeldCopyFields>> for HeldCopy {
    fn from(Object(fields): Object<HeldCopyFields>) -> Self {
        Self {
            number: fields.number,
            size: fields.size,
        }
    }
}

/// The bytes one chunk of a pulled copy carries: at least one, and at most
/// [`Clipboard::CHUNK_BYTES`].
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct CopyChunk(Vec<u8>);

impl CopyChunk {
    pub fn new(bytes: Vec<u8>) -> Option<Self> {
        (1..=Clipboard::CHUNK_BYTES)
            .contains(&bytes.len())
            .then_some(Self(bytes))
    }

    pub fn bytes(&self) -> &[u8] {
        &self.0
    }

    pub fn into_bytes(self) -> Vec<u8> {
        self.0
    }
}

/// Clipboard `0x4e` (`clipboard-v1`, ADR 0023): what the session daemon
/// says about the copy it holds, never by value except in the chunks that
/// answer a Pull clipboard.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub enum Clipboard {
    /// News of the copy the daemon holds, which comes at any time.
    Notice(CopyNotice),
    /// The next bytes of the copy a Pull clipboard is fetching.
    Chunk(CopyChunk),
    /// Every byte of the pulled copy was sent.
    End,
}

/// What a Clipboard record says of the copy the daemon holds. None carries
/// a copy's bytes.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum CopyNotice {
    /// The command made this copy, which the daemon now holds.
    Copied(HeldCopy),
    /// The daemon already held this copy when the connection opened: it
    /// follows the Initial metadata, and is news to nobody else.
    Held(HeldCopy),
    /// The command wrote a copy larger than the session's limit, which is
    /// this many bytes; the daemon keeps the copy it held.
    TooLarge(NonZeroU64),
}

/// Clipboard's kind byte for a new copy, which its number and size follow.
const COPIED: u8 = 0x01;
/// Clipboard's kind byte for a write too large to hold, which the session's
/// limit follows.
const TOO_LARGE: u8 = 0x02;
/// Clipboard's kind byte for a chunk, which its bytes follow.
const CHUNK: u8 = 0x03;
/// Clipboard's kind byte for a pull's end, which nothing follows.
const END: u8 = 0x04;
/// Clipboard's kind byte for the copy held when the connection opened,
/// which its number and size follow.
const HELD: u8 = 0x05;

impl Clipboard {
    pub const CODE: u8 = 0x4e;
    /// The most bytes one chunk carries: as many as one Display.
    pub const CHUNK_BYTES: usize = 65_535;

    pub fn to_frame(&self) -> Frame {
        let body = match self {
            Self::Notice(notice) => notice.body(),
            Self::Chunk(chunk) => [&[CHUNK][..], chunk.bytes()].concat(),
            Self::End => vec![END],
        };
        Frame::new(Self::CODE, body)
    }

    pub(crate) fn decode(body: &[u8]) -> Result<Self, FatalCode> {
        let (kind, rest) = body.split_first().ok_or(FatalCode::InvalidRecord)?;
        match kind {
            &CHUNK => CopyChunk::new(rest.to_vec()).map(Self::Chunk),
            &END => rest.is_empty().then_some(Self::End),
            kind => CopyNotice::decode(*kind, rest).map(Self::Notice),
        }
        .ok_or(FatalCode::InvalidRecord)
    }
}

impl CopyNotice {
    /// Its body: its kind, then what it names.
    fn body(&self) -> Vec<u8> {
        match self {
            Self::Copied(copy) => words(COPIED, [copy.number.get(), copy.size.get()]),
            Self::Held(copy) => words(HELD, [copy.number.get(), copy.size.get()]),
            Self::TooLarge(limit) => words(TOO_LARGE, [limit.get()]),
        }
    }

    /// The notice of `kind` that `rest` names, if `kind` is a notice's and
    /// `rest` is exactly its nonzero values.
    fn decode(kind: u8, rest: &[u8]) -> Option<Self> {
        match kind {
            COPIED => nonzero(rest).map(|values| Self::Copied(named(values))),
            HELD => nonzero(rest).map(|values| Self::Held(named(values))),
            TOO_LARGE => nonzero(rest).map(|[limit]| Self::TooLarge(limit)),
            _ => None,
        }
    }
}

/// The copy a notice names by its number, then its size.
fn named([number, size]: [NonZeroU64; 2]) -> HeldCopy {
    HeldCopy {
        number: Counter::from(number),
        size,
    }
}

/// A Clipboard body: its kind, then each of `values` as a big-endian u64.
fn words<const N: usize>(kind: u8, values: [u64; N]) -> Vec<u8> {
    let values = values.into_iter().flat_map(u64::to_be_bytes);
    std::iter::once(kind).chain(values).collect()
}

/// Exactly `N` nonzero big-endian u64 values, or none.
fn nonzero<const N: usize>(bytes: &[u8]) -> Option<[NonZeroU64; N]> {
    let (values, rest) = bytes.as_chunks::<COUNTER_BYTES>();
    let values: [[u8; COUNTER_BYTES]; N] = values.try_into().ok()?;
    let values = values.map(|value| NonZeroU64::new(u64::from_be_bytes(value)));
    (rest.is_empty() && values.iter().all(Option::is_some)).then(|| values.map(Option::unwrap))
}

const COUNTER_BYTES: usize = 8;

fn frame<const N: usize>(code: u8, header: [Counter; N], payload: &[u8]) -> Frame {
    let mut body: Vec<u8> = header
        .into_iter()
        .flat_map(|counter| counter.get().to_be_bytes())
        .collect();
    body.extend_from_slice(payload);
    Frame::new(code, body)
}

/// A body shorter than its header is `invalid_record`. A request's header
/// starts with its request ID, so the message type decides which zero is
/// `invalid_request_id`, as it does for JSON records.
fn split<const N: usize>(code: u8, body: &[u8]) -> Result<([Counter; N], &[u8]), FatalCode> {
    let (header, payload) = body
        .split_at_checked(N * COUNTER_BYTES)
        .ok_or(FatalCode::InvalidRecord)?;
    let (words, _) = header.as_chunks::<COUNTER_BYTES>();
    let counters: [Option<Counter>; N] =
        array::from_fn(|index| Counter::new(u64::from_be_bytes(words[index])));
    match counters.iter().position(Option::is_none) {
        Some(index) => Err(zero(code, index)),
        None => Ok((counters.map(Option::unwrap), payload)),
    }
}

fn zero(code: u8, index: usize) -> FatalCode {
    if index == 0 && correlated(code) {
        FatalCode::InvalidRequestId
    } else {
        FatalCode::InvalidRecord
    }
}
