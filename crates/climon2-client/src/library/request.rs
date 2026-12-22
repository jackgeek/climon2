//! `cm1_request`, validated and copied once, at `submit`: what the instance
//! queues is its own copy, never a caller buffer. Only the active argument
//! member is read; inactive storage is ignored. Authority and geometry are
//! parsed into core's wire types here, once (#94), as are Set viewing and
//! Acknowledge (#95), Break (#326), Set annotations (#607), and Yield and
//! Retake (ADR 0019).

mod annotations;
mod yielding;

use super::{
    failure::{
        FULL, Failure, INVALID_ARGUMENT, INVALID_REQUEST_ID, UNSUPPORTED_CAPABILITY, require,
    },
    families,
    startup::buffer,
};
use climon2_core::{
    native::{self, Bytes, Tokens},
    wire::{AuthorityIds, Change, Counter, Families, Geometry, Mode, Requested},
};
use std::{mem, num::NonZeroU32, slice};

/// What an accepted request costs the request queue: the request and every
/// buffer it names, as submitted.
const REQUEST: u64 = native::REQUEST_COST;
const TOKEN: u64 = mem::size_of::<Bytes>() as u64;

/// One validated request.
#[derive(Debug, Eq, PartialEq)]
pub(super) struct Submitted {
    pub(super) id: u64,
    pub(super) operation: Operation,
    /// What it charges the request queue's bytes.
    pub(super) bytes: u64,
}

impl Submitted {
    /// The bytes of its Input, which `snapshot` counts as accepted (#99);
    /// none for any other request.
    pub(super) fn input(&self) -> u64 {
        match &self.operation {
            Operation::Command(Command {
                act: Act::Held(_, Held::Input(bytes)),
                ..
            }) => bytes.len() as u64,
            _ => 0,
        }
    }
}

#[derive(Debug, Eq, PartialEq)]
pub(super) enum Operation {
    Open(Open),
    /// Leave, naming the connection generation it leaves.
    Leave(u64),
    /// A request on the opened role (#94).
    Command(Command),
    /// Kill, with the families its auxiliary connection requires (#96):
    /// unique, each relayed.
    Kill(Families),
}

/// An Open's mode and families, parsed once: unique, required and optional
/// disjoint, every required one relayed, and only those optional ones this
/// release relays (it never selects others).
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Open {
    pub(super) mode: Mode,
    pub(super) requested: Requested,
}

/// A request on the opened role: the generation it names, none for Set
/// annotations, which goes to the open role whatever its generation or
/// control (#607), and what it asks.
#[derive(Debug, Eq, PartialEq)]
pub(super) struct Command {
    pub(super) generation: Option<u64>,
    pub(super) act: Act,
}

/// What a command asks of the daemon: to take or give up control, or an
/// act under the period and restoration it names.
#[derive(Debug, Eq, PartialEq)]
pub(super) enum Act {
    Switch(Switch),
    Held(AuthorityIds, Held),
    /// Set annotations, which names no authority (#607).
    Annotate(Change),
    /// Pull clipboard, which names no authority either (ADR 0023).
    Pull,
}

/// An act that takes or gives up control, under no authority of its own.
#[derive(Debug, Eq, PartialEq)]
pub(super) enum Switch {
    Acquire,
    /// The connection gives up control and its attachment, and stays a
    /// passive monitor connection (ADR 0019).
    Yield,
    /// Control back, unless a control period started after the one it
    /// names (ADR 0019).
    Retake(Counter),
}

/// An act under a named authority. Input owns its exact bytes.
#[derive(Debug, Eq, PartialEq)]
pub(super) enum Held {
    Input(Box<[u8]>),
    Resize(Geometry),
    /// A state the request sets to 0 or 1.
    Toggle(Toggle, bool),
    /// A confirmation with no argument of its own.
    Confirm(Confirm),
}

/// The requests that set a 0/1 state: application focus (`focus-v1`) and
/// viewing (`status-v1`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Toggle {
    Focus,
    Viewing,
}

/// The requests that name only the authority: Ready, Acknowledge
/// (`status-v1`) and Break (`break-v1`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Confirm {
    Ready,
    Acknowledge,
    Break,
}

fn invalid(message: &'static str) -> Failure {
    Failure::new(INVALID_ARGUMENT, message)
}

const TOO_LARGE: Failure = Failure::new(FULL, "the request does not fit request_bytes");

/// What a request may cost and carry: the request queue's byte limit, and
/// the most bytes one Input carries.
#[derive(Clone, Copy)]
pub(super) struct Capacity {
    pub(super) request_bytes: u64,
    pub(super) chunk_bytes: u64,
}

/// Validates and copies a request. No token or byte is read or copied for
/// a request that cannot fit `capacity`.
///
/// # Safety
///
/// Every nonnull buffer and list in the active member covers its length or
/// count (the caller's contract).
pub(super) unsafe fn parse(
    request: &native::Request,
    capacity: Capacity,
) -> Result<Submitted, Failure> {
    let (id, parser) = header(request)?;
    // SAFETY: the parser reads the member the tag names, whose buffers the
    // caller guarantees.
    let (operation, bytes) = unsafe { parser(request, capacity) }?;
    Ok(Submitted {
        id,
        operation,
        bytes,
    })
}

/// A known tag, reserved zero, then a positive ID: the ID and the tag's
/// parser. Every tag of revision 1 is performed, so the parsers name the
/// known tags.
fn header(request: &native::Request) -> Result<(u64, Parser), Failure> {
    let parser = PARSERS
        .iter()
        .find(|(tag, _)| *tag == request.tag)
        .map(|(_, parser)| *parser)
        .ok_or(invalid("unknown request tag"))?;
    require(request.reserved == 0, invalid("reserved must be zero"))?;
    (request.request_id != 0)
        .then_some((request.request_id, parser))
        .ok_or(Failure::new(
            INVALID_REQUEST_ID,
            "request_id must be positive",
        ))
}

/// One request tag's parser: its operation and what it charges.
///
/// # Safety
///
/// As for [`parse`], for the member the tag names.
type Parser = unsafe fn(&native::Request, Capacity) -> Result<(Operation, u64), Failure>;

/// Every request this release performs, by tag.
const PARSERS: [(u32, Parser); 15] = [
    (native::OPEN, open_request),
    (native::LEAVE, leave),
    (native::KILL, kill),
    (native::ACQUIRE, acquire),
    (native::INPUT, input),
    (native::RESIZE, resize),
    (native::READY, ready),
    (native::VIEWING, viewing),
    (native::ACKNOWLEDGE, acknowledge),
    (native::FOCUS, focus),
    (native::BREAK, break_request),
    (native::SET_ANNOTATIONS, annotations::set_annotations),
    (native::PULL_CLIPBOARD, pull_clipboard),
    (native::YIELD, yielding::yield_request),
    (native::RETAKE, yielding::retake),
];

fn nonzero(generation: u64) -> Result<u64, Failure> {
    (generation != 0)
        .then_some(generation)
        .ok_or(invalid("generation must be nonzero"))
}

/// A command on the role, charged `bytes`.
fn command(generation: u64, act: Act, bytes: u64) -> (Operation, u64) {
    let generation = Some(generation);
    (Operation::Command(Command { generation, act }), bytes)
}

/// # Safety
///
/// The tag names `generation`.
unsafe fn leave(request: &native::Request, _: Capacity) -> Result<(Operation, u64), Failure> {
    // SAFETY: guaranteed by the caller.
    let generation = nonzero(unsafe { request.args.generation })?;
    Ok((Operation::Leave(generation), REQUEST))
}

/// `CM1_PULL_CLIPBOARD` (ADR 0023) has no arguments. Like Set annotations
/// it goes to the open role, whatever its generation or control.
fn pull_clipboard(_: &native::Request, _: Capacity) -> Result<(Operation, u64), Failure> {
    let pull = Command {
        generation: None,
        act: Act::Pull,
    };
    Ok((Operation::Command(pull), REQUEST))
}

/// # Safety
///
/// The tag names `generation`.
unsafe fn acquire(request: &native::Request, _: Capacity) -> Result<(Operation, u64), Failure> {
    // SAFETY: guaranteed by the caller.
    let generation = nonzero(unsafe { request.args.generation })?;
    Ok(command(generation, Act::Switch(Switch::Acquire), REQUEST))
}

/// A nonzero generation, period and restoration ID, never substituted for
/// one another.
fn authority(authority: native::Authority) -> Result<(u64, AuthorityIds), Failure> {
    let ids = Counter::new(authority.period)
        .zip(Counter::new(authority.restoration_id))
        .map(|(period, restoration_id)| AuthorityIds {
            period,
            restoration_id,
        });
    ids.filter(|_| authority.generation != 0)
        .map(|ids| (authority.generation, ids))
        .ok_or(invalid("authority must be nonzero"))
}

/// # Safety
///
/// The tag names `authority`.
unsafe fn ready(request: &native::Request, _: Capacity) -> Result<(Operation, u64), Failure> {
    // SAFETY: guaranteed by the caller.
    confirmed(unsafe { request.args.authority }, Confirm::Ready)
}

/// # Safety
///
/// The tag names `authority`.
unsafe fn acknowledge(request: &native::Request, _: Capacity) -> Result<(Operation, u64), Failure> {
    // SAFETY: guaranteed by the caller.
    confirmed(unsafe { request.args.authority }, Confirm::Acknowledge)
}

/// # Safety
///
/// The tag names `authority`.
unsafe fn break_request(
    request: &native::Request,
    _: Capacity,
) -> Result<(Operation, u64), Failure> {
    // SAFETY: guaranteed by the caller.
    confirmed(unsafe { request.args.authority }, Confirm::Break)
}

/// A confirmation under `authority`.
fn confirmed(named: native::Authority, confirm: Confirm) -> Result<(Operation, u64), Failure> {
    let (generation, ids) = authority(named)?;
    Ok(command(
        generation,
        Act::Held(ids, Held::Confirm(confirm)),
        REQUEST,
    ))
}

/// Positive columns and rows.
fn geometry(geometry: native::Geometry) -> Option<Geometry> {
    NonZeroU32::new(geometry.cols)
        .zip(NonZeroU32::new(geometry.rows))
        .map(|(cols, rows)| Geometry { cols, rows })
}

/// # Safety
///
/// The tag names `resize`.
unsafe fn resize(request: &native::Request, _: Capacity) -> Result<(Operation, u64), Failure> {
    // SAFETY: guaranteed by the caller.
    let resize = unsafe { request.args.resize };
    let (generation, ids) = authority(resize.authority)?;
    let geometry = geometry(resize.geometry).ok_or(invalid("geometry must be positive"))?;
    Ok(command(
        generation,
        Act::Held(ids, Held::Resize(geometry)),
        REQUEST,
    ))
}

/// # Safety
///
/// The tag names `flag`.
unsafe fn focus(request: &native::Request, _: Capacity) -> Result<(Operation, u64), Failure> {
    // SAFETY: guaranteed by the caller.
    toggled(unsafe { request.args.flag }, Toggle::Focus)
}

/// # Safety
///
/// The tag names `flag`.
unsafe fn viewing(request: &native::Request, _: Capacity) -> Result<(Operation, u64), Failure> {
    // SAFETY: guaranteed by the caller.
    toggled(unsafe { request.args.flag }, Toggle::Viewing)
}

/// A 0/1 state under `flag`'s authority: only 0 and 1, with every reserved
/// byte zero.
fn toggled(flag: native::Flag, toggle: Toggle) -> Result<(Operation, u64), Failure> {
    let (generation, ids) = authority(flag.authority)?;
    require(
        flag.value <= 1 && flag.reserved == [0; 7],
        invalid("a flag is 0 or 1, with reserved bytes zero"),
    )?;
    Ok(command(
        generation,
        Act::Held(ids, Held::Toggle(toggle, flag.value == 1)),
        REQUEST,
    ))
}

/// # Safety
///
/// The tag names `input`, whose buffer covers its length.
unsafe fn input(
    request: &native::Request,
    capacity: Capacity,
) -> Result<(Operation, u64), Failure> {
    // SAFETY: guaranteed by the caller.
    let input = unsafe { request.args.input };
    let (generation, ids) = authority(input.authority)?;
    // SAFETY: as above.
    let (payload, bytes) = unsafe { payload(input.bytes, capacity) }?;
    Ok(command(
        generation,
        Act::Held(ids, Held::Input(payload)),
        bytes,
    ))
}

/// Nonempty exact bytes of at most `chunk_bytes`, which with the request
/// must fit `request_bytes`: sized before any byte is copied.
///
/// # Safety
///
/// A nonnull buffer covers its length.
unsafe fn payload(bytes: Bytes, capacity: Capacity) -> Result<(Box<[u8]>, u64), Failure> {
    require(
        bytes.length <= capacity.chunk_bytes,
        invalid("input exceeds chunk_bytes"),
    )?;
    let charge = REQUEST + bytes.length;
    require(charge <= capacity.request_bytes, TOO_LARGE)?;
    // SAFETY: guaranteed by the caller.
    unsafe { buffer(bytes) }
        .map(|payload| (Box::from(payload), charge))
        .ok_or(invalid("input must be nonempty"))
}

/// # Safety
///
/// The tag names `open`, whose lists cover their counts.
unsafe fn open_request(
    request: &native::Request,
    capacity: Capacity,
) -> Result<(Operation, u64), Failure> {
    // SAFETY: guaranteed by the caller.
    unsafe { open(&request.args.open, capacity.request_bytes) }
}

/// # Safety
///
/// As for [`parse`].
unsafe fn open(open: &native::Open, capacity: u64) -> Result<(Operation, u64), Failure> {
    let mode = mode(open)?;
    // SAFETY: guaranteed by the caller.
    let lists = unsafe { Lists::read(open.required, open.optional, capacity) }?;
    // SAFETY: as above; `read` bounded the lists.
    let requested = unsafe { lists.tokens() }?;
    Ok((Operation::Open(relayed(mode, &requested)?), lists.bytes))
}

/// A Kill's required families, checked as an Open's are (#96).
///
/// # Safety
///
/// The tag names `required`, whose list covers its count.
unsafe fn kill(request: &native::Request, capacity: Capacity) -> Result<(Operation, u64), Failure> {
    let none = Tokens {
        data: std::ptr::null(),
        count: 0,
    };
    // SAFETY: guaranteed by the caller.
    let lists = unsafe { Lists::read(request.args.required, none, capacity.request_bytes) }?;
    // SAFETY: as above; `read` bounded the lists.
    let requested = unsafe { lists.tokens() }?;
    every_relayed(requested.required())?;
    Ok((Operation::Kill(requested.required().clone()), lists.bytes))
}

/// Monitor mode at zero geometry, or interactive at a positive one;
/// reserved zero either way.
fn mode(open: &native::Open) -> Result<Mode, Failure> {
    require(open.reserved == 0, invalid("reserved must be zero"))?;
    match open.mode {
        native::MONITOR => monitor(open.geometry),
        native::INTERACTIVE => geometry(open.geometry)
            .map(Mode::Interactive)
            .ok_or(invalid("interactive Open needs a positive geometry")),
        _ => Err(invalid("mode must be monitor or interactive")),
    }
}

fn monitor(geometry: native::Geometry) -> Result<Mode, Failure> {
    let zero = [geometry.cols, geometry.rows] == [0; 2];
    zero.then_some(Mode::Monitor)
        .ok_or(invalid("monitor Open needs zero geometry"))
}

/// Validated tokens, copied from the caller.
type Texts = Vec<String>;

/// A request's two token lists, sized before any token is read: an Open's,
/// or a Kill's required list with an empty optional one.
struct Lists<'a> {
    required: &'a [Bytes],
    optional: &'a [Bytes],
    bytes: u64,
}

impl<'a> Lists<'a> {
    /// # Safety
    ///
    /// As for [`parse`].
    unsafe fn read(required: Tokens, optional: Tokens, capacity: u64) -> Result<Self, Failure> {
        // SAFETY (both): guaranteed by the caller.
        let required = unsafe { entries(required) }?;
        let optional = unsafe { entries(optional) }?;
        let bytes = [required, optional]
            .into_iter()
            .flatten()
            .fold(REQUEST, |total, token| {
                total.saturating_add(TOKEN).saturating_add(token.length)
            });
        (bytes <= capacity)
            .then_some(Self {
                required,
                optional,
                bytes,
            })
            .ok_or(TOO_LARGE)
    }

    /// Every token nonempty UTF-8, each one once across both lists.
    ///
    /// # Safety
    ///
    /// As for [`parse`].
    unsafe fn tokens(&self) -> Result<Requested, Failure> {
        // SAFETY (both): guaranteed by the caller.
        let required = unsafe { texts(self.required) }?;
        let optional = unsafe { texts(self.optional) }?;
        Families::new(required)
            .zip(Families::new(optional))
            .and_then(|(required, optional)| Requested::new(required, optional))
            .ok_or(invalid(
                "tokens must be unique, and required and optional disjoint",
            ))
    }
}

/// A list's entries: null and zero, or a nonnull pointer and a count.
/// Nothing but the entries' lengths is read before the request's size is
/// known to fit.
///
/// # Safety
///
/// As for [`parse`].
unsafe fn entries<'a>(list: Tokens) -> Result<&'a [Bytes], Failure> {
    match (list.data.is_null(), list.count) {
        (true, 0) => Ok(&[]),
        // SAFETY: guaranteed by the caller.
        (false, 1..) => unsafe { listed(list) },
        _ => Err(invalid(
            "a token list is null and zero, or a pointer and a count",
        )),
    }
}

/// # Safety
///
/// As for [`parse`].
unsafe fn listed<'a>(list: Tokens) -> Result<&'a [Bytes], Failure> {
    let size = list
        .count
        .checked_mul(TOKEN)
        .and_then(|bytes| isize::try_from(bytes).ok());
    // SAFETY: a nonnull list covers its count (the caller's contract), and
    // the entries' size fits `isize`.
    size.map(|_| unsafe { slice::from_raw_parts(list.data, list.count as usize) })
        .ok_or(invalid("a token list's count overflows"))
}

/// # Safety
///
/// As for [`parse`].
unsafe fn texts(list: &[Bytes]) -> Result<Texts, Failure> {
    list.iter()
        // SAFETY: guaranteed by the caller.
        .map(|token| unsafe { buffer(*token) })
        .map(|token| token.and_then(|token| std::str::from_utf8(token).ok()))
        .map(|token| token.map(str::to_owned))
        .collect::<Option<_>>()
        .ok_or(invalid("tokens must be nonempty UTF-8"))
}

/// The relayed families: a required family this release does not relay is
/// unsupported; an optional one is never requested.
fn relayed(mode: Mode, requested: &Requested) -> Result<Open, Failure> {
    every_relayed(requested.required())?;
    Ok(Open {
        mode,
        requested: requested.retain_optional(|token| families::relayed(token).is_some()),
    })
}

/// Every required family is one this release relays.
fn every_relayed(required: &Families) -> Result<(), Failure> {
    require(
        required
            .tokens()
            .iter()
            .all(|token| families::relayed(token).is_some()),
        Failure::new(
            UNSUPPORTED_CAPABILITY,
            "this client library does not relay a required family",
        ),
    )
}
