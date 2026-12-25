//! Clipboard copies (`clipboard-v1`, #476, ADR 0023): pure. A session's
//! daemon holds its last copy and tells the monitor only its number and
//! size. The monitor keeps that much for each session, local or remote,
//! and nothing of the copy itself: a toast names the session and the size
//! when it learns of a newer copy, and only the copy command pulls the
//! bytes ([`pull`]), which go to its consumer for the user's clipboard and
//! are then gone. The copied text is never drawn, logged or kept in
//! history; how it reaches the user's clipboard is the consumer's (ADR
//! 0011): the terminal interface writes one OSC 52 sequence.

mod pull;

use crate::machine::SessionAt;
use climon2_core::native;
use std::collections::{BTreeMap, BTreeSet};

pub(crate) use pull::{Ended, FETCHING, Reach};
pub use pull::Uncopied;

const PREVIOUS: &str = "the previous copy is still available";

/// A copy as a notice or a pull's answer names it: never zero.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Named {
    pub(crate) number: u64,
    pub(crate) size: u64,
}

impl Named {
    fn new(number: u64, size: u64) -> Option<Self> {
        (number != 0 && size != 0).then_some(Self { number, size })
    }
}

/// One thing a session's client said about its copy.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Heard {
    /// News of the copy the session holds, which comes at any time.
    Notice(Notice),
    /// Part of a pull: its answer, its bytes or their end.
    Pull(Pulled),
}

/// News of the copy a session holds. None carries a copy's bytes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Notice {
    /// The command made this copy.
    Made(Named),
    /// The session already held this copy when the connection opened.
    Held(Named),
    /// A write larger than the session's limit, in bytes, replaced nothing.
    TooLarge(u64),
}

/// One part of a pull.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Pulled {
    /// Its answer: the copy whose bytes follow, or none held.
    Answer(Option<Named>),
    /// The next bytes of the pulled copy, exactly: possibly not UTF-8.
    Chunk(Box<[u8]>),
    /// The pulled copy's bytes are all sent.
    End,
}

impl From<Notice> for Heard {
    fn from(notice: Notice) -> Self {
        Self::Notice(notice)
    }
}

impl From<Pulled> for Heard {
    fn from(pulled: Pulled) -> Self {
        Self::Pull(pulled)
    }
}

impl Heard {
    /// What a `CM1_CLIPBOARD` record says, if its kind is known and it
    /// says something: a notice with a zero and an empty chunk are
    /// ignored, whoever sent them.
    pub(crate) fn of(record: &native::Clipboard) -> Option<Self> {
        match record.kind {
            native::COPY_CHUNK => {
                let bytes = bytes(record.bytes);
                (!bytes.is_empty()).then(|| Pulled::Chunk(bytes.into()).into())
            }
            native::COPY_END => Some(Pulled::End.into()),
            _ => Notice::of(record).map(Self::Notice),
        }
    }

    /// The bytes it owns: a chunk's.
    pub(crate) fn bytes(&self) -> usize {
        match self {
            Self::Pull(Pulled::Chunk(bytes)) => bytes.len(),
            _ => 0,
        }
    }
}

impl Notice {
    /// The notice a `CM1_CLIPBOARD` record gives, if its kind is a
    /// notice's and nothing it names is zero.
    fn of(record: &native::Clipboard) -> Option<Self> {
        let named = || Named::new(record.number, record.size);
        match record.kind {
            native::COPIED => named().map(Self::Made),
            native::COPY_HELD => named().map(Self::Held),
            native::COPY_TOO_LARGE => (record.size != 0).then_some(Self::TooLarge(record.size)),
            _ => None,
        }
    }
}

impl Pulled {
    /// What a pull's result (`CM1_CLIPBOARD_RESULT`) says: a result that
    /// names no real copy says none is held.
    pub(crate) fn answer(result: &native::CopyResult) -> Self {
        let named = Named::new(result.number, result.size);
        Self::Answer(named.filter(|_| result.held != 0))
    }
}

/// A delivered record's bytes, valid until its delivery is released.
fn bytes(bytes: native::Bytes) -> Vec<u8> {
    if bytes.data.is_null() {
        return Vec::new();
    }
    // SAFETY: a nonnull buffer covers its length until the delivery's release.
    unsafe { std::slice::from_raw_parts(bytes.data, bytes.length as usize) }.to_vec()
}

/// The toast a notice raises: its first line, and the line under it, if
/// any.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Offered {
    pub(crate) label: String,
    pub(crate) hint: Option<String>,
}

/// What the monitor knows of one session's copy.
#[derive(Default)]
struct Seen {
    /// The newest copy a notice named.
    known: Option<Named>,
    /// A connection to the session opened before the one open now.
    again: bool,
}

/// The monitor's clipboard: what each session's notices said, and the one
/// pull the copy command has in flight. It holds no copy between pulls.
pub(crate) struct Clipboard {
    /// The largest copy this monitor pulls, in bytes
    /// (`monitor.limits.payload.clipboard_kib`).
    limit: u64,
    seen: BTreeMap<SessionAt, Seen>,
    /// The copy command's unfinished run.
    pull: Option<pull::Pull>,
    /// The sessions whose connection has a pull unanswered or arriving:
    /// a daemon serves one for each connection.
    flights: BTreeSet<SessionAt>,
    /// How a run ended, until the monitor says so.
    ended: Option<Ended>,
    /// Why the last run that handed no copy over did not, with its notice,
    /// until a consumer asks.
    uncopied: Option<(Uncopied, String)>,
}

impl Clipboard {
    pub(crate) fn new(limit: u64) -> Self {
        Self {
            limit,
            seen: BTreeMap::new(),
            pull: None,
            flights: BTreeSet::new(),
            ended: None,
            uncopied: None,
        }
    }

    /// A connection to `id` opened: it has no pull in flight, and a copy
    /// it says it already holds is news only if an earlier connection did
    /// not name it.
    pub(crate) fn opened(&mut self, id: &SessionAt) {
        self.flights.remove(id);
        match self.seen.get_mut(id) {
            Some(seen) => seen.again = true,
            None => drop(self.seen.insert(id.clone(), Seen::default())),
        }
    }

    /// `id`, labelled `label`, gave notice of the copy it holds or of a
    /// write too large to hold: the toast that says so, if it is news. A
    /// copy is news when its number is newer than the one known, except
    /// the copy already there on the first connection to its session.
    pub(crate) fn noticed(
        &mut self,
        id: &SessionAt,
        notice: &Notice,
        label: &str,
    ) -> Option<Offered> {
        let seen = self.seen.entry(id.clone()).or_default();
        let (named, fresh) = match *notice {
            Notice::Made(named) => (named, true),
            Notice::Held(named) => (named, seen.again),
            Notice::TooLarge(limit) => return Some(refused(id, seen, limit, label)),
        };
        if seen.known.is_some_and(|known| known.number >= named.number) {
            return None;
        }
        seen.known = Some(named);
        tracing::info!(session = %id, copy = named.number, bytes = named.size, "copy announced");
        let said = announced(named.size, self.limit);
        fresh.then(|| Offered {
            label: format!("{label}: {said}"),
            hint: None,
        })
    }

    /// `id` was removed: what the monitor knew of its copy goes, and a run
    /// for it ends unsaid.
    pub(crate) fn forget(&mut self, id: &SessionAt) {
        self.seen.remove(id);
        self.flights.remove(id);
        self.pull.take_if(|pull| pull.id == *id);
    }

    /// How the copy command's run ended, once. Why a run handed no copy
    /// over is kept for [`Clipboard::uncopied`] too.
    pub(crate) fn ended(&mut self) -> Option<Ended> {
        let ended = self.ended.take();
        if let Some(Ended::Said(why, said)) = &ended {
            self.uncopied = Some((*why, said.to_string()));
        }
        ended
    }

    /// Why the last run that handed no copy over did not, and its notice,
    /// once.
    pub(crate) fn uncopied(&mut self) -> Option<(Uncopied, String)> {
        self.uncopied.take()
    }

    /// The number and the size of the newest copy `id` gave notice of.
    pub(crate) fn known(&self, id: &SessionAt) -> Option<(u64, u64)> {
        let known = self.seen.get(id)?.known?;
        Some((known.number, known.size))
    }
}

/// The toast for a write by `id`, labelled `label`, that was larger than
/// its session's `limit`: the copy `seen` knows of is still there.
fn refused(id: &SessionAt, seen: &Seen, limit: u64, label: &str) -> Offered {
    tracing::info!(session = %id, limit, "copy too large for its session");
    Offered {
        label: format!("{label}: copy too large to offer (over {})", size(limit)),
        hint: seen.known.is_some().then(|| PREVIOUS.to_owned()),
    }
}

/// What a toast says of a new copy of `bytes`: its size, or that it is
/// larger than this monitor's `limit`.
fn announced(bytes: u64, limit: u64) -> String {
    if bytes > limit {
        too_large_here("copy", bytes, limit)
    } else {
        format!("copied {}", size(bytes))
    }
}

/// That a copy of `bytes` is larger than this monitor's `limit`. Its size
/// is rounded up, so it never shows as the limit it is over.
fn too_large_here(subject: &str, bytes: u64, limit: u64) -> String {
    let (bytes, limit) = (shown(bytes, 1023), size(limit));
    format!("{subject} too large for this monitor ({bytes}, limit {limit})")
}

/// `label` as a toast names a session on `machine`: a remote session's
/// is followed by the name of its machine (#476 item 5).
pub(crate) fn named(label: &str, machine: Option<&str>) -> String {
    match machine {
        Some(machine) => format!("{label} on {machine}"),
        None => label.to_owned(),
    }
}

/// A size as a toast or a notice shows it: bytes below 1 KiB, then KiB at
/// every size, to the nearest tenth and without it for a whole number.
fn size(bytes: u64) -> String {
    shown(bytes, 512)
}

/// `bytes` in bytes below 1 KiB, then in tenths of a KiB: `bias` of 512
/// rounds to the nearest tenth, and 1023 rounds up.
fn shown(bytes: u64, bias: u128) -> String {
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let tenths = (u128::from(bytes) * 10 + bias) / 1024;
    match tenths % 10 {
        0 => format!("{} KiB", tenths / 10),
        tenth => format!("{}.{tenth} KiB", tenths / 10),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::time::Instant;

    pub(crate) const LIMIT: u64 = 2048;

    /// An arbitrary instant the tests' clock starts from, read once from
    /// the monitor's own clock: they move it on with durations and never
    /// wait for real time to pass.
    pub(crate) fn epoch() -> Instant {
        crate::Clock::now(&crate::System)
    }

    pub(crate) fn id(suffix: u8) -> SessionAt {
        let id = format!("00000000-0000-4000-8000-0000000000{suffix:02x}");
        SessionAt::local(id.parse().unwrap())
    }

    pub(crate) fn copy(number: u64, size: u64) -> Named {
        Named { number, size }
    }

    pub(crate) fn made(number: u64, size: u64) -> Notice {
        Notice::Made(copy(number, size))
    }

    pub(crate) fn chunk(bytes: &[u8]) -> Pulled {
        Pulled::Chunk(bytes.into())
    }

    pub(crate) fn toast(label: &str, hint: Option<&str>) -> Option<Offered> {
        Some(Offered {
            label: label.into(),
            hint: hint.map(str::to_owned),
        })
    }

    /// A run that handed no copy over and says `text`: why is what
    /// `text` alone says, and anything else is of a copy too large.
    pub(crate) fn said(text: &'static str) -> Option<Ended> {
        let all = [
            Uncopied::NoCopy,
            Uncopied::Went,
            Uncopied::Unreachable,
            Uncopied::Lost,
        ];
        let why = all.into_iter().find(|why| why.text() == text);
        Some(Ended::Said(why.unwrap_or(Uncopied::TooLarge), text.into()))
    }

    /// A clipboard that knows `id(1)` holds copy 1 of five bytes, and
    /// `id(2)` copy 1 of three, both connected.
    pub(crate) fn knowing() -> Clipboard {
        let mut clipboard = Clipboard::new(LIMIT);
        for (session, size) in [(1, 5), (2, 3)] {
            clipboard.opened(&id(session));
            clipboard.noticed(&id(session), &made(1, size), "a");
        }
        clipboard
    }

    /// Runs the copy command for `session`, connected, and says which
    /// session is then asked.
    pub(crate) fn run(clipboard: &mut Clipboard, session: u8, now: Instant) -> Option<SessionAt> {
        clipboard.run(&id(session), Reach::Connected, now);
        clipboard.due()
    }

    /// A pull of `id(1)`'s copy, asked and answered as five bytes to come.
    pub(crate) fn arriving() -> Clipboard {
        let mut clipboard = knowing();
        assert_eq!(run(&mut clipboard, 1, epoch()), Some(id(1)));
        clipboard.pulling(&id(1), Pulled::Answer(Some(copy(1, 5))));
        assert_eq!(clipboard.ended(), None);
        clipboard
    }

    pub(crate) fn record(kind: u32, number: u64, size: u64, bytes: &[u8]) -> native::Clipboard {
        native::Clipboard {
            kind,
            reserved: 0,
            number,
            size,
            bytes: native::Bytes {
                data: bytes.as_ptr(),
                length: bytes.len() as u64,
            },
        }
    }

    /// ADR 0023 (pure): each kind of `CM1_CLIPBOARD` record is read as what
    /// it says, a chunk with its exact bytes, non-UTF-8 ones included. A
    /// notice never yields the bytes it carries. A notice that names no copy
    /// or no limit, an empty chunk and an unknown kind are ignored.
    #[test]
    fn a_record_is_read_as_what_it_says_or_ignored() {
        let read = |kind, number, size, bytes: &[u8]| Heard::of(&record(kind, number, size, bytes));
        assert_eq!(
            read(native::COPIED, 3, 9, b"smuggled"),
            Some(made(3, 9).into())
        );
        let held = Notice::Held(copy(3, 9)).into();
        assert_eq!(read(native::COPY_HELD, 3, 9, b"smuggled"), Some(held));
        let too_large = Notice::TooLarge(1024).into();
        assert_eq!(read(native::COPY_TOO_LARGE, 7, 1024, b"x"), Some(too_large));
        let bytes = read(native::COPY_CHUNK, 0, 0, b"\x00\xff");
        assert_eq!(bytes, Some(chunk(b"\x00\xff").into()));
        assert_eq!(bytes.unwrap().bytes(), 2);
        let end = Heard::from(Pulled::End);
        assert_eq!(end.bytes(), 0);
        assert_eq!(read(native::COPY_END, 5, 5, b"x"), Some(end));
        for (kind, number, size) in [
            (native::COPIED, 0, 9),
            (native::COPIED, 3, 0),
            (native::COPY_HELD, 0, 9),
            (native::COPY_HELD, 3, 0),
            (native::COPY_TOO_LARGE, 3, 0),
            (native::COPY_CHUNK, 3, 9),
            (0, 3, 9),
            (6, 3, 9),
        ] {
            assert_eq!(read(kind, number, size, b""), None, "{kind}");
        }
        let null = native::Clipboard {
            bytes: native::Bytes {
                data: std::ptr::null(),
                length: 0,
            },
            ..record(native::COPY_CHUNK, 0, 0, b"")
        };
        assert_eq!(Heard::of(&null), None);
    }

    /// ADR 0023 (pure): a pull's result names the copy held; one that says
    /// none is held, or names no real copy, says none.
    #[test]
    fn a_pull_result_names_the_copy_or_none() {
        let result = |held, number, size| native::CopyResult {
            held,
            reserved: [0; 7],
            number,
            size,
        };
        let pulled = |held, number, size| Pulled::answer(&result(held, number, size));
        assert_eq!(pulled(1, 4, 9), Pulled::Answer(Some(copy(4, 9))));
        for (held, number, size) in [(0, 0, 0), (0, 4, 9), (1, 0, 9), (1, 4, 0)] {
            assert_eq!(pulled(held, number, size), Pulled::Answer(None));
        }
    }

    /// ADR 0023 (pure): a toast for each copy newer than the one known,
    /// naming the session and the size and never the text; none for a number
    /// already known or older, and none for anything a pull says.
    #[test]
    fn a_newer_copy_toasts_and_a_known_one_does_not() {
        let mut clipboard = Clipboard::new(LIMIT);
        let a = id(1);
        clipboard.opened(&a);
        let first = clipboard.noticed(&a, &made(1, 6), "Copilot");
        assert_eq!(first, toast("Copilot: copied 6 B", None));
        assert_eq!(clipboard.noticed(&a, &made(1, 6), "Copilot"), None);
        let second = clipboard.noticed(&a, &made(3, 1_229), "Copilot");
        assert_eq!(second, toast("Copilot: copied 1.2 KiB", None));
        assert_eq!(clipboard.noticed(&a, &made(2, 9), "Copilot"), None);
        let other = clipboard.noticed(&id(2), &made(1, 1024), "Claude");
        assert_eq!(other, toast("Claude: copied 1 KiB", None));
    }

    /// ADR 0023 (pure): the copy already there on the first connection to a
    /// session raises no toast, yet is known. On a later connection a copy
    /// already held toasts only if its number is newer than the one known: a
    /// copy made while the connection was down.
    #[test]
    fn a_copy_already_there_toasts_only_when_made_while_disconnected() {
        let held = |number, size| Notice::Held(copy(number, size));
        let mut clipboard = Clipboard::new(LIMIT);
        let a = id(1);
        clipboard.opened(&a);
        assert_eq!(clipboard.noticed(&a, &held(4, 6), "a"), None);
        assert_eq!(clipboard.noticed(&a, &made(4, 6), "a"), None, "known");
        clipboard.opened(&a);
        assert_eq!(clipboard.noticed(&a, &held(4, 6), "a"), None);
        clipboard.opened(&a);
        let newer = clipboard.noticed(&a, &held(5, 7), "a");
        assert_eq!(newer, toast("a: copied 7 B", None));

        let b = id(2);
        clipboard.opened(&b);
        clipboard.opened(&b);
        let first = clipboard.noticed(&b, &held(1, 2), "b");
        assert_eq!(first, toast("b: copied 2 B", None), "none was known");
    }

    /// ADR 0023 (pure): a write too large for its session toasts with the
    /// session's limit, and says the previous copy is still available only
    /// when one is known. A copy larger than this monitor's limit toasts as
    /// too large for this monitor, with its size, rounded up, and the limit.
    #[test]
    fn too_large_toasts_name_the_limit_that_refused() {
        let mut clipboard = Clipboard::new(LIMIT);
        let a = id(1);
        let over = "a: copy too large to offer (over 1024 KiB)";
        let too_large = Notice::TooLarge(1_048_576);
        assert_eq!(clipboard.noticed(&a, &too_large, "a"), toast(over, None));
        clipboard.noticed(&a, &made(1, 2048), "a");
        let previous = "the previous copy is still available";
        let again = clipboard.noticed(&a, &too_large, "a");
        assert_eq!(again, toast(over, Some(previous)));
        let small = clipboard.noticed(&a, &Notice::TooLarge(1000), "a");
        let over_small = "a: copy too large to offer (over 1000 B)";
        assert_eq!(small, toast(over_small, Some(previous)));

        let here = clipboard.noticed(&a, &made(2, 2049), "a");
        let label = "a: copy too large for this monitor (2.1 KiB, limit 2 KiB)";
        assert_eq!(here, toast(label, None));
    }

    /// #476 and ADR 0023 sizes: bytes below 1 KiB, then KiB at every size,
    /// never MiB, to the nearest tenth and without it for a whole number.
    #[test]
    fn sizes_are_bytes_then_kib() {
        let sizes = [
            (1, "1 B"),
            (1_023, "1023 B"),
            (1_024, "1 KiB"),
            (1_075, "1 KiB"),
            (1_076, "1.1 KiB"),
            (1_536, "1.5 KiB"),
            (65_536, "64 KiB"),
            (1_048_576, "1024 KiB"),
            (68_719_476_736, "67108864 KiB"),
            (u64::MAX, "18014398509481984 KiB"),
        ];
        for (bytes, shown) in sizes {
            assert_eq!(size(bytes), shown);
        }
        assert_eq!(shown(1_025, 1023), "1.1 KiB");
        assert_eq!(shown(1_024, 1023), "1 KiB");
        assert_eq!(shown(1_023, 1023), "1023 B");
    }

    /// #476 item 5 (pure): a remote session's toast names its machine.
    #[test]
    fn a_remote_session_is_named_with_its_machine() {
        assert_eq!(named("vim", None), "vim");
        assert_eq!(named("vim", Some("buildbox")), "vim on buildbox");
    }
}
