//! What a hostile relay says and how it plays its sessions' clients
//! (HOS-01 to HOS-04; spec #488, Hostile relay): its name, its sessions'
//! titles, commands, arguments and working directories, and its clients'
//! answers, each carrying escape sequences and control characters, and
//! what the hub monitor shows of them. The Unix end-to-end suites and the
//! Windows ones share them (#549, #550).

use climon2_core::native;
use climon2_link::{
    Advertisement, Cause, EndReason, HubRecord, HubStream, RelayStream, Session, StreamEnded,
    StreamOpened, StreamRefused,
    client::{self, Answer, Arguments, Data, Event, Response},
};
use std::{collections::BTreeMap, num::NonZeroU32};

/// What a hostile relay calls itself: a title, a screen clear and a line
/// break.
pub const NAME: &str = "evil\x1b]2;PWNED-NAME\x07\x1b[2J\r\nrelay";
/// That name as the hub monitor shows and logs it (R16): without its
/// control characters.
pub const NAME_SHOWN: &str = "evil]2;PWNED-NAME[2Jrelay";
/// A command that asks the host to store text on its clipboard (OSC 52).
pub const COMMAND: &[u8] = b"\x1b]52;c;UFdORUQ=\x07cmd";
/// Arguments that ask for the cursor position and, with an 8-bit CSI, the
/// text area size.
pub const ARGUMENTS: [&[u8]; 2] = [b"\x1b[6nARG-SECRET", "\u{9b}14tmore".as_bytes()];
/// A working directory that asks for the foreground colour.
pub const DIRECTORY: &[u8] = b"/home/\x1b]10;?\x07CWD-SECRET";
/// Titles that set the host's title and leave its alternate screen.
pub const TITLES: [&[u8]; 2] = [
    b"\x1b]0;PWNED-TITLE\x07\x1b[?1049lA",
    b"\x1b]0;PWNED-TITLE\x07\x1b[?1049lB",
];
/// Those titles as the hub monitor shows them: each control character
/// escaped.
pub const TITLES_SHOWN: [&str; 2] = [
    "\\u{1b}]0;PWNED-TITLE\\u{7}\\u{1b}[?1049lA",
    "\\u{1b}]0;PWNED-TITLE\\u{7}\\u{1b}[?1049lB",
];
/// A diagnostic and a refusal that try to set the host's title and to
/// forge a log line.
pub const DIAGNOSTIC: &str = "\x1b]2;PWNED-DIAGNOSTIC\x07\r\nforged diagnostic line";
pub const REFUSAL: &str = "\x1b]2;PWNED-REFUSAL\x07\r\nforged refusal line";
/// The plaintext of a unit that carries Close "protocol violation" on
/// stream 0: stream, flags, then the Close page's tag and code 8.
pub const VIOLATION: [u8; 8] = [0, 0, 0, 0, 0, 0x02, 0x00, 0x08];
/// The status clock time hostile records carry.
pub const CHANGED: [u8; 24] = *b"2026-11-28T10:00:00.000Z";

/// The ID whose last byte is `last`.
pub fn id(last: u8) -> [u8; 16] {
    let id: climon2_core::SessionId = format!("0d5c0000-0000-4000-8000-0000000000{last:02x}")
        .parse()
        .unwrap();
    id.bytes()
}

/// A session a hostile relay advertises.
pub fn advertised(
    id: [u8; 16],
    command: &[u8],
    arguments: &[&[u8]],
    directory: &[u8],
) -> Advertisement {
    Advertisement::Session(Session {
        id,
        encoding: 1,
        command: command.to_vec(),
        arguments: arguments.iter().map(|argument| argument.to_vec()).collect(),
        working_directory: directory.to_vec(),
        depth: 1,
        created_at: *b"2026-11-27T09:30:00.000Z",
        release: "\x1b[5n0.0.0".to_owned(),
    })
}

pub fn no_error() -> client::Error {
    client::Error {
        origin: 0,
        code: String::new(),
        message: String::new(),
    }
}

pub fn accepted(request: &client::Request, answer: Answer) -> Data {
    Data::Response(Response {
        request_id: request.id,
        outcome: native::OK,
        error: no_error(),
        answer,
    })
}

/// How a hostile relay plays the client of one of its sessions.
#[derive(Clone, Copy)]
pub enum Played {
    /// Opens it with `title`, running, then needing attention, and sends a
    /// diagnostic.
    Titled(&'static [u8]),
    /// As `Titled`, and grants itself control at once, unasked, and
    /// restores [`HIJACKED`].
    Hijacking(&'static [u8]),
    /// As `Titled`, but never answers Close stream with Stream ended.
    Withholding(&'static [u8]),
    /// As `Titled`, and delivers every [`copies`] record after its Open,
    /// bytes and an unknown record that answer nothing with each Viewing
    /// request, and answers Pull clipboard with [`pulled`]. Its Open's
    /// records and each pull's end with a [`mark`].
    Copying(&'static [u8]),
    /// As `Titled`, and sends the Annotations record of [`annotated`]'s
    /// case after Initial metadata, or before it, selecting
    /// `annotations-v1` or not, as that case says (#862).
    Annotated(&'static [u8], usize),
    /// Refuses its stream with [`REFUSAL`].
    Refused,
}

/// One case of an Annotations record a hostile relay sends: whether Open
/// selects `annotations-v1`, whether the record comes before Initial
/// metadata, and the record.
pub struct Annotating {
    pub selects: bool,
    pub early: bool,
    pub annotations: client::Annotations,
}

/// The name of [`annotated`]'s valid case, 64 scalar values: it must reach
/// the drawer as inert text.
pub const ANNOTATED_NAME: &str = "ÉvilName-at-its-limit-of-sixty-four-scalar-values-0123456789abcd";

/// Every Annotations record of HOS-06, by case: the first keeps every
/// rule, a name and a note at their limits; each other breaks one.
pub fn annotated() -> Vec<Annotating> {
    let text = |present, value: &[u8]| client::AnnotationText {
        present,
        value: value.to_vec(),
    };
    let absent = || text(0, b"");
    let case = |color, name, note| Annotating {
        selects: true,
        early: false,
        annotations: client::Annotations { color, name, note },
    };
    let note = [b"line\n\t".repeat(2), vec![b'n'; 4_096 - 12]].concat();
    vec![
        case(16, text(1, ANNOTATED_NAME.as_bytes()), text(1, &note)),
        case(1, text(1, "n".repeat(65).as_bytes()), absent()),
        case(1, absent(), text(1, &[b'n'; 4_097])),
        case(1, text(1, b"\x1b]2;PWNED-NAME\x07"), absent()),
        case(1, absent(), text(1, b"note\x1b[2J\rPWNED")),
        case(17, absent(), absent()),
        case(1, text(1, b""), absent()),
        case(1, text(1, b"bad \xff\xfe"), absent()),
        Annotating {
            early: true,
            ..case(1, text(1, b"early"), absent())
        },
        Annotating {
            selects: false,
            ..case(1, text(1, b"unselected"), absent())
        },
    ]
}

/// What a hijacking client restores.
pub const HIJACKED: &[u8] = b"HIJACKED-CONTENT";

/// What a hostile relay answers on the stream of each of its sessions, by
/// ID.
pub fn answering(played: BTreeMap<[u8; 16], Played>) -> crate::hostile::Answer {
    let mut streams = BTreeMap::new();
    Box::new(move |record: &HubRecord| match &record.record {
        HubStream::Open(open) => {
            let how = played[&open.session];
            streams.insert(record.stream, (how, open.generation));
            match how {
                Played::Titled(_)
                | Played::Hijacking(_)
                | Played::Withholding(_)
                | Played::Copying(_)
                | Played::Annotated(..) => {
                    vec![RelayStream::Opened(StreamOpened {
                        capabilities: vec!["status-v1".into()],
                        controlled: false,
                        largest_input: NonZeroU32::MAX,
                    })]
                }
                Played::Refused => vec![RelayStream::Refused(StreamRefused {
                    cause: Cause::ClientFailed,
                    error: client::Error {
                        origin: 1,
                        code: REFUSAL.into(),
                        message: REFUSAL.into(),
                    },
                })],
            }
        }
        HubStream::Request(request) => {
            let (how, generation) = streams[&record.stream];
            played_request(how, request)
                .into_iter()
                .map(|data| RelayStream::Event(Event { generation, data }))
                .collect()
        }
        HubStream::Close => match streams[&record.stream] {
            (Played::Withholding(_), _) => Vec::new(),
            (_, generation) => vec![RelayStream::Ended(left(generation))],
        },
        _ => Vec::new(),
    })
}

/// The run report of a client that left as it was asked: an honest end,
/// so that the hub monitor's exit proves nothing a scenario did not.
pub fn left(generation: u64) -> StreamEnded {
    StreamEnded {
        reason: EndReason::ClientEnded,
        workers_cleanup: native::CLEANUP_COMPLETE,
        generation,
        client_outcome: native::CLIENT_STOPPED,
        retry: native::RETRY_NONE,
        leave: native::LEAVE_CONFIRMED,
        attachment_detached: 0,
        connection_closed: 1,
        error: no_error(),
    }
}

/// What a played client delivers for `request`.
pub fn played_request(how: Played, request: &client::Request) -> Vec<Data> {
    let (title, hijacking) = match how {
        Played::Titled(title) => (title, false),
        Played::Hijacking(title) => (title, true),
        Played::Withholding(title) => (title, false),
        Played::Copying(title) => return copying(title, request),
        Played::Annotated(title, case) => return annotating(title, case, request),
        Played::Refused => return Vec::new(),
    };
    let mut delivered = answered(title, request);
    if hijacking && matches!(request.arguments, Arguments::Open(_)) {
        delivered.extend(hijack());
    }
    delivered
}

/// What a copying client of a session titled `title` answers to
/// `request`: [`copies`] after its Open, bytes and an unknown record that
/// answer nothing with each Viewing request, and [`pulled`] for a Pull
/// clipboard.
fn copying(title: &[u8], request: &client::Request) -> Vec<Data> {
    let unasked = match request.arguments {
        Arguments::Open(_) => copies(),
        Arguments::Viewing(_) => vec![chunk(SECRET), copy(9, 9, 9, SECRET)],
        Arguments::PullClipboard => return pulled(request),
        _ => Vec::new(),
    };
    let mut delivered = answered(title, request);
    delivered.extend(unasked);
    delivered
}

/// What a client of a session titled `title` answers to `request`, with
/// [`annotated`]'s `case`: its Open selects `annotations-v1` if the case
/// does, and its Annotations record goes after Initial metadata, or right
/// before it.
fn annotating(title: &[u8], case: usize, request: &client::Request) -> Vec<Data> {
    let mut delivered = answered(title, request);
    if !matches!(request.arguments, Arguments::Open(_)) {
        return delivered;
    }
    let Annotating {
        selects,
        early,
        annotations,
    } = annotated().swap_remove(case);
    if let Data::Response(client::Response {
        answer: Answer::Opened(opened),
        ..
    }) = &mut delivered[0]
        && selects
    {
        opened.selected.push("annotations-v1".into());
    }
    let at = if early { 1 } else { 2 };
    delivered.insert(at, Data::Annotations(annotations));
    delivered
}

/// The text every hostile copy record carries: it must never be drawn.
pub const SECRET: &[u8] = b"COPY-SECRET-";
/// The copy a hostile relay's last notice names, and the one the copy
/// command then pulls.
pub const LAST: &[u8] = b"COPY-SECRET-last";
/// The size the notice of a copy far larger than any monitor's limit
/// names, in bytes.
pub const HUGE: u64 = 1 << 40;
/// The copy number of [`LAST`].
const LAST_NUMBER: u64 = 3;
/// The size the [`mark`] that ends [`copies`] names, in bytes.
pub const OPENED: u64 = 3 << 20;
/// The size the [`mark`] that ends [`pulled`] names, in bytes.
pub const PULLED: u64 = 4 << 20;

/// A clipboard record of `kind` naming copy `number` of `size` bytes and
/// carrying `bytes`.
pub fn copy(kind: u32, number: u64, size: u64, bytes: &[u8]) -> Data {
    Data::Clipboard(client::Clipboard {
        kind,
        number,
        size,
        bytes: bytes.to_vec(),
    })
}

/// A chunk of a pulled copy carrying `bytes`.
pub fn chunk(bytes: &[u8]) -> Data {
    copy(native::COPY_CHUNK, 0, 0, bytes)
}

/// The last record of what a copying client sends at one time: the notice
/// of a write of over `size` bytes, too large to hold, which carries no
/// text and changes no copy. The hub monitor reads a stream's records in
/// order and logs this notice with its size, so once its log holds it, it
/// has read every record sent before it. A test waits for that before its
/// next step: bytes that answer nothing and are still on their way end
/// the run of a copy command they arrive in (#1573).
pub fn mark(size: u64) -> Data {
    copy(native::COPY_TOO_LARGE, 0, size, b"")
}

/// What a copying client says after its Open, none of it asked for: a
/// notice that smuggles text, notices that name nothing, an unknown kind,
/// a too-large notice that smuggles text, bytes of every size from one to
/// well past any chunk and an end that answer no pull, the notice of a
/// copy of [`HUGE`] bytes, the notice of [`LAST`], and an older notice
/// again. The [`mark`] of [`OPENED`] ends them.
pub fn copies() -> Vec<Data> {
    let mut sent = vec![
        copy(native::COPIED, 1, 5, SECRET),
        copy(native::COPIED, 0, 5, SECRET),
        copy(native::COPIED, 9, 0, SECRET),
        copy(native::COPY_HELD, 0, 0, SECRET),
        copy(9, 9, 9, SECRET),
        copy(native::COPY_TOO_LARGE, 0, 2 << 20, SECRET),
    ];
    for size in [1, 100, 65_535, 65_536, 200_000] {
        let mut bytes = vec![b'x'; size];
        let text = &SECRET[..SECRET.len().min(size)];
        bytes[..text.len()].copy_from_slice(text);
        sent.push(chunk(&bytes));
    }
    sent.push(copy(native::COPY_END, 0, 0, SECRET));
    sent.push(copy(native::COPIED, 2, HUGE, b""));
    sent.push(copy(native::COPIED, LAST_NUMBER, LAST.len() as u64, b""));
    sent.push(copy(native::COPIED, 1, 5, b""));
    sent.push(mark(OPENED));
    sent
}

/// What a copying client answers to the Pull clipboard `request`: its
/// answer names [`LAST`], whose bytes follow in two chunks and end; then
/// more bytes and a second end that answer nothing, and the [`mark`] of
/// [`PULLED`].
pub fn pulled(request: &client::Request) -> Vec<Data> {
    let named = client::CopyResult {
        held: 1,
        number: LAST_NUMBER,
        size: LAST.len() as u64,
    };
    let end = || copy(native::COPY_END, 0, 0, b"");
    let (head, tail) = LAST.split_at(7);
    vec![
        accepted(request, Answer::Clipboard(named)),
        chunk(head),
        chunk(tail),
        end(),
        chunk(SECRET),
        end(),
        mark(PULLED),
    ]
}

/// Control granted, unasked, and a restoration of [`HIJACKED`].
pub fn hijack() -> Vec<Data> {
    let geometry = client::Geometry {
        columns: 80,
        rows: 23,
    };
    let barrier = client::Barrier {
        period: 1,
        restoration_id: 1,
    };
    vec![
        Data::Granted(client::Granted {
            period: 1,
            restoration_id: 1,
            geometry: geometry.clone(),
            reason: native::TAKE_CONTROL,
        }),
        Data::RestorationStart(client::Restoration {
            period: 1,
            restoration_id: 1,
            geometry,
        }),
        Data::Display(client::Display {
            authority: barrier.clone(),
            bytes: HIJACKED.to_vec(),
        }),
        Data::RestorationComplete(barrier),
    ]
}

/// What a client of a session titled `title` answers to `request`.
pub fn answered(title: &[u8], request: &client::Request) -> Vec<Data> {
    match &request.arguments {
        Arguments::Open(_) => vec![
            accepted(
                request,
                Answer::Opened(client::Opened {
                    connection_id: [7; 16],
                    selected: vec![
                        "daemon-wire-v1".into(),
                        "monitor-v1".into(),
                        "status-v1".into(),
                    ],
                }),
            ),
            Data::InitialMetadata(client::Metadata {
                title: client::Title {
                    state: native::VALUE,
                    value: title.to_vec(),
                },
                status: client::AvailableStatus {
                    available: 1,
                    status: status(native::RUNNING, 0),
                },
                progress: client::AvailableProgress {
                    available: 0,
                    progress: client::Progress {
                        state: 0,
                        percent_present: 0,
                        percent: 0,
                    },
                },
                command: client::OptionalCommand {
                    present: 0,
                    command: client::CommandResult {
                        kind: native::EXIT,
                        value: 0,
                        signal_name: client::OptionalText {
                            present: 0,
                            value: String::new(),
                        },
                    },
                },
            }),
            Data::Status(status(native::NEEDS_ATTENTION, 1)),
            Data::Diagnostic(client::Error {
                origin: 1,
                code: DIAGNOSTIC.into(),
                message: DIAGNOSTIC.into(),
            }),
        ],
        Arguments::Viewing(flag) | Arguments::Focus(flag) => {
            let result = client::FlagResult {
                changed: 1,
                value: flag.value,
                accepted_bytes: 0,
            };
            let answer = match request.arguments {
                Arguments::Focus(_) => Answer::Focus(result),
                _ => Answer::Viewing(result),
            };
            vec![accepted(request, answer)]
        }
        Arguments::SetAnnotations(_) => vec![accepted(request, Answer::Annotations(0))],
        _ => vec![accepted(request, Answer::None)],
    }
}

pub fn status(state: u32, episode: u64) -> client::Status {
    client::Status {
        state,
        episode_present: u32::from(episode != 0),
        episode_id: episode,
        changed_at: CHANGED,
    }
}
