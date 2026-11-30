//! #516 (spec #488): the Monitor and Fault layers of HOS-01, HOS-02 and
//! HOS-04. A packaged hub monitor faces a hostile relay, a link peer
//! stand-in in the relay's role, and treats everything it sends as hostile
//! input: its terminal is checked with the terminal oracle, its logs as
//! they are written. Expectations come from the threat model (#192, T9),
//! the advertisement (#195), records (#479, R18) and limits (#412, LM9)
//! resolutions and the protocol's Close page.
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use climon2_core::native;
use climon2_link::{
    Advertisement, Cause, EndReason, HubRecord, HubStream, RelayStream, Session, StreamEnded,
    StreamOpened, StreamRefused,
    client::{self, Answer, Arguments, Data, Event, Response},
};
use climon2_test_term::Terminal;
use std::{collections::BTreeMap, fs};
use support::{
    Package, TIMEOUT,
    hostile::{Heard, HostileRelay, Plan},
    kill_session,
    library::archive,
    pair::{RelayHome, headless, hub_monitor_with, leave, lists, pair, pair_piped, rename, rows},
    type_until,
};

/// What a hostile relay calls itself: a title, a screen clear and a line
/// break.
const NAME: &str = "evil\x1b]2;PWNED-NAME\x07\x1b[2J\r\nrelay";
/// That name as the hub monitor shows and logs it (R16): without its
/// control characters.
const NAME_SHOWN: &str = "evil]2;PWNED-NAME[2Jrelay";
/// A command that asks the host to store text on its clipboard (OSC 52).
const COMMAND: &[u8] = b"\x1b]52;c;UFdORUQ=\x07cmd";
/// Arguments that ask for the cursor position and, with an 8-bit CSI, the
/// text area size.
const ARGUMENTS: [&[u8]; 2] = [b"\x1b[6nARG-SECRET", "\u{9b}14tmore".as_bytes()];
/// A working directory that asks for the foreground colour.
const DIRECTORY: &[u8] = b"/home/\x1b]10;?\x07CWD-SECRET";
/// Titles that set the host's title and leave its alternate screen.
const TITLES: [&[u8]; 2] = [
    b"\x1b]0;PWNED-TITLE\x07\x1b[?1049lA",
    b"\x1b]0;PWNED-TITLE\x07\x1b[?1049lB",
];
/// Those titles as the hub monitor shows them: each control character
/// escaped.
const TITLES_SHOWN: [&str; 2] = [
    "\\u{1b}]0;PWNED-TITLE\\u{7}\\u{1b}[?1049lA",
    "\\u{1b}]0;PWNED-TITLE\\u{7}\\u{1b}[?1049lB",
];
/// A diagnostic and a refusal that try to set the host's title and to
/// forge a log line.
const DIAGNOSTIC: &str = "\x1b]2;PWNED-DIAGNOSTIC\x07\r\nforged diagnostic line";
const REFUSAL: &str = "\x1b]2;PWNED-REFUSAL\x07\r\nforged refusal line";
/// The plaintext of a unit that carries Close "protocol violation" on
/// stream 0: stream, flags, then the Close page's tag and code 8.
const VIOLATION: [u8; 8] = [0, 0, 0, 0, 0, 0x02, 0x00, 0x08];
/// The status clock time hostile records carry.
const CHANGED: [u8; 24] = *b"2026-11-28T10:00:00.000Z";

/// The ID whose last byte is `last`.
fn id(last: u8) -> [u8; 16] {
    let id: climon2_core::SessionId = format!("0d5c0000-0000-4000-8000-0000000000{last:02x}")
        .parse()
        .unwrap();
    id.bytes()
}

/// A session a hostile relay advertises.
fn advertised(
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

fn no_error() -> client::Error {
    client::Error {
        origin: 0,
        code: String::new(),
        message: String::new(),
    }
}

fn accepted(request: &client::Request, answer: Answer) -> Data {
    Data::Response(Response {
        request_id: request.id,
        outcome: native::OK,
        error: no_error(),
        answer,
    })
}

/// How a hostile relay plays the client of one of its sessions.
#[derive(Clone, Copy)]
enum Played {
    /// Opens it with `title`, running, then needing attention, and sends a
    /// diagnostic.
    Titled(&'static [u8]),
    /// As `Titled`, and grants itself control at once, unasked, and
    /// restores [`HIJACKED`].
    Hijacking(&'static [u8]),
    /// As `Titled`, but never answers Close stream with Stream ended.
    Withholding(&'static [u8]),
    /// As `Titled`, and delivers every [`copies`] record after its Open,
    /// and an empty and an unknown copy with each Viewing request.
    Copying(&'static [u8]),
    /// Refuses its stream with [`REFUSAL`].
    Refused,
}

/// What a hijacking client restores.
const HIJACKED: &[u8] = b"HIJACKED-CONTENT";

/// What a hostile relay answers on the stream of each of its sessions, by
/// ID.
fn answering(played: BTreeMap<[u8; 16], Played>) -> support::hostile::Answer {
    let mut streams = BTreeMap::new();
    Box::new(move |record: &HubRecord| match &record.record {
        HubStream::Open(open) => {
            let how = played[&open.session];
            streams.insert(record.stream, (how, open.generation));
            match how {
                Played::Titled(_)
                | Played::Hijacking(_)
                | Played::Withholding(_)
                | Played::Copying(_) => {
                    vec![RelayStream::Opened(StreamOpened {
                        capabilities: vec!["status-v1".into()],
                        controlled: false,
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
fn left(generation: u64) -> StreamEnded {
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
fn played_request(how: Played, request: &client::Request) -> Vec<Data> {
    let (title, hijacking) = match how {
        Played::Titled(title) => (title, false),
        Played::Hijacking(title) => (title, true),
        Played::Withholding(title) | Played::Copying(title) => (title, false),
        Played::Refused => return Vec::new(),
    };
    let mut delivered = answered(title, request);
    if matches!(how, Played::Copying(_)) {
        match request.arguments {
            Arguments::Open(_) => delivered.extend(copies()),
            Arguments::Viewing(_) => delivered.extend([copy(native::COPIED, b""), copy(3, SECRET)]),
            _ => {}
        }
    }
    if hijacking && matches!(request.arguments, Arguments::Open(_)) {
        delivered.extend(hijack());
    }
    delivered
}

/// The text every hostile copy starts with: it must never be drawn.
const SECRET: &[u8] = b"COPY-SECRET-";
/// The copy a hostile relay ends with, and the one prefix+c then sends.
const LAST: &[u8] = b"COPY-SECRET-last";

/// A clipboard record of `kind` carrying `bytes`.
fn copy(kind: u32, bytes: &[u8]) -> Data {
    Data::Clipboard(client::Clipboard {
        kind,
        bytes: bytes.to_vec(),
    })
}

/// Copies at every size from one byte to well past the bound, the limits
/// themselves among them, then a too-large report that smuggles text, an
/// empty copy, one of an unknown kind and [`LAST`].
fn copies() -> Vec<Data> {
    let mut sent = Vec::new();
    for size in [1, 2, 100, 65_535, 65_536, 65_537, 200_000] {
        let mut bytes = vec![b'x'; size];
        let text = &SECRET[..SECRET.len().min(size)];
        bytes[..text.len()].copy_from_slice(text);
        sent.push(copy(native::COPIED, &bytes));
    }
    sent.push(copy(native::COPY_TOO_LARGE, SECRET));
    sent.push(copy(native::COPIED, b""));
    sent.push(copy(3, SECRET));
    sent.push(copy(native::COPIED, LAST));
    sent
}

/// Control granted, unasked, and a restoration of [`HIJACKED`].
fn hijack() -> Vec<Data> {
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
fn answered(title: &[u8], request: &client::Request) -> Vec<Data> {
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
        _ => vec![accepted(request, Answer::None)],
    }
}

fn status(state: u32, episode: u64) -> client::Status {
    client::Status {
        state,
        episode_present: u32::from(episode != 0),
        episode_id: episode,
        changed_at: CHANGED,
    }
}

/// Pairs `hub` with `relay` through `c2 monitor pair`; its output.
fn paired(hub: &Package, relay: &HostileRelay) -> String {
    let pin = format!("{}\n", relay.pin());
    let output = pair_piped(hub, &relay.address().to_string(), &pin, &[]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    String::from_utf8(output.stdout).unwrap()
}

/// The packaged hub monitor, redialling a lost link soon.
fn hub_monitor(hub: &Package) -> Terminal {
    hub_monitor_with(
        hub,
        serde_json::json!({"limits": {"retry": {"initial_ms": 200}}}),
    )
}

/// Every general log `package` wrote, whole.
fn logs(package: &Package) -> String {
    let logs = package.logs().into_iter();
    logs.map(|path| fs::read_to_string(path).unwrap()).collect()
}

/// Whether `text` holds a character that a terminal interprets.
fn controls(text: &str) -> Vec<char> {
    text.chars()
        .filter(|character| character.is_control() && *character != '\n')
        .collect()
}

/// HOS-01 (T9, R18): a hostile relay puts escape sequences and control
/// characters in its name, its sessions' titles, commands, arguments and
/// working directories, the release its Hello states, a refusal and a
/// diagnostic. `c2 monitor pair`
/// reports its name without them. The selector lists its sessions with
/// each control character shown as text, and a toast announces one by
/// that text. The host terminal acts on none of them: its title is never
/// set, it stays on its alternate screen, and it is asked for no reply,
/// clipboard, colour or size. The hub monitor's log holds the refusal and
/// the diagnostic as text, no control character but its line breaks, no
/// forged line, and no argument or working directory.
#[test]
fn hos_01_a_hostile_relays_text_reaches_the_hub_monitor_as_inert_text() {
    let hub = Package::new();
    let local = headless(&hub, &["/bin/sleep", "120"]);
    let [first, second, refused] = [id(1), id(2), id(3)];
    let played = BTreeMap::from([
        (first, Played::Titled(TITLES[0])),
        (second, Played::Titled(TITLES[1])),
        (refused, Played::Refused),
    ]);
    let relay = HostileRelay::start(
        NAME,
        vec![Plan::Held {
            advertised: vec![
                advertised(first, COMMAND, &ARGUMENTS, DIRECTORY),
                advertised(second, COMMAND, &ARGUMENTS, DIRECTORY),
                advertised(refused, b"refused-cmd", &ARGUMENTS, DIRECTORY),
            ],
            answer: answering(played),
        }],
    );
    let reported = paired(&hub, &relay);
    assert!(
        reported.starts_with(&format!("paired with {NAME_SHOWN} (key fingerprint ")),
        "{reported:?}"
    );
    assert_eq!(controls(&reported), Vec::<char>::new(), "{reported:?}");

    let mut monitor = hub_monitor(&hub);
    lists(
        &mut monitor,
        &[
            &["local", "/bin/sleep 120"],
            &["Needs attention", NAME_SHOWN, TITLES_SHOWN[0]],
            &["Needs attention", NAME_SHOWN, TITLES_SHOWN[1]],
            &[
                NAME_SHOWN,
                "refused-cmd \\u{1b}[6nARG-SECRET \\u{9b}14tmore",
            ],
        ],
    );
    // One of the two is viewed; the other is announced by a toast.
    monitor.send("\x1b").unwrap();
    let both = |screen: &str| TITLES_SHOWN.iter().all(|title| screen.contains(title));
    if monitor.wait_for_screen(TIMEOUT, both).is_err() {
        panic!("no toast:\n{}", monitor.screen());
    }
    assert_eq!(monitor.title(), None);
    assert_eq!(monitor.host_requests(), Vec::<String>::new());
    assert!(monitor.modes().alternate_screen);

    // The links dialog (#512) lists the relay by its name and the release
    // its Hello stated, each clipped to its column, as text; the forget
    // confirmation names it whole.
    monitor.send("\x1dl").unwrap();
    let listed = "evil]2;PWNED-NAME[2…  Linked        ]2;PWNED-RELEAS…";
    shows(&mut monitor, listed);
    monitor.send("\x1b[3~").unwrap();
    shows(&mut monitor, &format!("Forget {NAME_SHOWN}?"));
    // Each bare Escape is taken once a focus report follows it.
    monitor.send("\x1b\x1b[I\x1b\x1b[I").unwrap();
    let closed = |screen: &str| !screen.contains("┌ Links ");
    monitor.wait_for_screen(TIMEOUT, closed).unwrap();
    assert_eq!(monitor.title(), None);
    assert_eq!(monitor.host_requests(), Vec::<String>::new());
    assert!(monitor.modes().alternate_screen);
    leave(monitor);

    let logged = logs(&hub);
    for inert in [
        "\\u{1b}]2;PWNED-REFUSAL\\u{7}\\r\\nforged refusal line",
        "\\u{1b}]2;PWNED-DIAGNOSTIC\\u{7}\\r\\nforged diagnostic line",
        "release=\"]2;PWNED-RELEASE0.0.0\"",
    ] {
        assert!(logged.contains(inert), "{inert} not logged:\n{logged}");
    }
    assert_eq!(controls(&logged), Vec::<char>::new(), "{logged}");
    assert!(!logged.contains("\nforged"), "{logged}");
    for secret in ["ARG-SECRET", "CWD-SECRET"] {
        assert!(!logged.contains(secret), "{secret}:\n{logged}");
    }
    relay.finish();
    kill_session(&hub, &local);
    hub.assert_clean();
}

/// The headless session every relay home starts with.
const RELAYED: &str = "/bin/bash -c until";
/// The hub monitor's local session: it shows [`LOCAL`], then writes back
/// what it is sent, without echo, so that only it shows what is typed.
const LOCAL: &str = "LOCAL-CONTENT";
const LOCAL_COMMAND: &str = "/bin/sh -c stty -echo; echo LOCAL-CONTENT; exec cat";

/// A local session of `hub`'s that shows [`LOCAL`] and writes back input,
/// its daemon reading a status clock nothing advances: only what an
/// application reports changes its status, and this one reports nothing.
/// A release archive's daemon has no clock hook, so there it is given none
/// and reads the real clock.
fn local_session(hub: &Package) -> String {
    let clock = hub.isolation.home().join("clock");
    fs::write(&clock, "1800000000000").unwrap();
    let mut hooks = Vec::new();
    if !archive() {
        hooks.push(("CLIMON2_DAEMON_CLOCK", clock.as_path()));
    }
    let script = "stty -echo; echo LOCAL-CONTENT; exec cat";
    let output = support::scripted_with(
        hub,
        "c2",
        &["exec", "--headless", "/bin/sh", "-c", script],
        std::process::Stdio::piped(),
        &hooks,
    );
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

/// Types `mark` into the local session, which the hub monitor controls,
/// until the session writes it back, and shows nothing a hostile relay
/// restored.
fn types(monitor: &mut Terminal, mark: &str) {
    type_until(monitor, &format!("{mark}\r"), mark);
    let screen = monitor.screen();
    assert!(!screen.contains("HIJACKED-CONTENT"), "{screen}");
}

/// Waits until `terminal` shows `text`.
fn shows(terminal: &mut Terminal, text: &str) {
    if terminal.wait_for_text(text, TIMEOUT).is_err() {
        panic!("{text:?} never shown:\n{}", terminal.screen());
    }
}

/// Views the local session and controls it: it shows [`LOCAL`], nothing
/// a hostile relay restored, and takes what is typed after `mark`.
fn drives_local(monitor: &mut Terminal, mark: &str) {
    monitor.send("\x1ds").unwrap();
    monitor.wait_for_text("╟", TIMEOUT).unwrap();
    monitor.send("LOCAL-CONTENT").unwrap();
    lists(monitor, &[&["Idle", "local", LOCAL_COMMAND]]);
    monitor.send("\r").unwrap();
    shows(monitor, "Controlling");
    shows(monitor, LOCAL);
    types(monitor, mark);
}

/// The units a broken connection heard, once it is over.
fn broken(relay: &HostileRelay) -> Vec<Vec<u8>> {
    match relay.heard() {
        Heard::Broken(units) => units,
        held => panic!("a held connection: {held:?}"),
    }
}

/// HOS-02 (T9, LM9): a hostile relay links, then sends a record with a
/// tag no record has, while the hub monitor also holds a link to a real
/// relay and a local session. The hub monitor closes that link with an
/// authenticated Close "protocol violation", its last unit. It keeps
/// running: the other relay's link still advertises, a session started
/// on its machine afterwards appearing, and the local session is viewed,
/// controlled and typed into.
#[test]
fn hos_02_a_relay_that_breaks_the_protocol_loses_only_its_own_link() {
    let hub = Package::new();
    let local = local_session(&hub);
    let mut yak = RelayHome::start();
    pair(&hub, &mut yak);
    let relay = HostileRelay::start("evil", vec![Plan::Broken(vec![(0, vec![0x7f])])]);
    paired(&hub, &relay);
    rename(&hub, &["yak", "evil"]);

    let mut monitor = hub_monitor(&hub);
    let units = broken(&relay);
    assert_eq!(units.last(), Some(&VIOLATION.to_vec()), "{units:?}");
    lists(
        &mut monitor,
        &[&["local", LOCAL_COMMAND], &["Idle", "yak", RELAYED]],
    );
    let later = headless(&yak.package, &["/bin/sleep", "121"]);
    lists(
        &mut monitor,
        &[
            &["local", LOCAL_COMMAND],
            &["yak", RELAYED],
            &["yak", "/bin/sleep 121"],
        ],
    );
    drives_local(&mut monitor, "typed-after-the-break");

    leave(monitor);
    relay.finish();
    kill_session(&yak.package, &later);
    yak.stop();
    kill_session(&hub, &local);
    hub.assert_clean();
}

/// HOS-04 (T9, A): a hostile relay advertises the session IDs of the hub
/// monitor's local session and of a real relay's session, opens them as
/// needing attention under titles of its own and grants itself control
/// of them unasked, restoring content of its own. On its next link it
/// sends Stream opened on two streams the hub monitor never opened, and
/// the hub monitor closes that link with Close "protocol violation".
/// Throughout, its rows are its own: the local session and the real
/// relay's keep their rows, status and title, the local one shows its own
/// content, and the hub monitor controls it and types into it.
#[test]
fn hos_04_a_hostile_relay_reaches_no_session_but_its_own() {
    let hub = Package::new();
    let local = local_session(&hub);
    let mut yak = RelayHome::start();
    pair(&hub, &mut yak);
    let ids = [local.as_str(), yak.session()].map(|id| {
        let id: climon2_core::SessionId = id.parse().unwrap();
        id.bytes()
    });
    let played = BTreeMap::from([
        (ids[0], Played::Hijacking(b"HIJACKED-LOCAL")),
        (ids[1], Played::Hijacking(b"HIJACKED-YAK")),
    ]);
    let opened = vec![0x21, 0, 0, 0, 0];
    let relay = HostileRelay::start(
        "evil",
        vec![
            Plan::Held {
                advertised: vec![
                    advertised(ids[0], b"hijack-local", &[], b"/"),
                    advertised(ids[1], b"hijack-yak", &[], b"/"),
                ],
                answer: answering(played),
            },
            Plan::Broken(vec![(1, opened.clone()), (2, opened)]),
        ],
    );
    paired(&hub, &relay);
    rename(&hub, &["yak", "evil"]);

    let mut monitor = hub_monitor(&hub);
    let all: [&[&str]; 4] = [
        &["Idle", "local", LOCAL_COMMAND],
        &["Idle", "yak", RELAYED],
        &["Needs attention", "evil", "HIJACKED-LOCAL"],
        &["Needs attention", "evil", "HIJACKED-YAK"],
    ];
    lists(&mut monitor, &all);
    drives_local(&mut monitor, "typed-before-the-break");

    relay.move_on();
    assert!(matches!(relay.heard(), Heard::Held(_)));
    let units = broken(&relay);
    assert_eq!(units.last(), Some(&VIOLATION.to_vec()), "{units:?}");
    monitor.send("\x1ds").unwrap();
    lists(
        &mut monitor,
        &[
            &["local", LOCAL_COMMAND],
            &["Idle", "yak", RELAYED],
            &["evil", "HIJACKED-LOCAL"],
            &["evil", "HIJACKED-YAK"],
        ],
    );
    let local_row = rows(&monitor.screen())
        .into_iter()
        .find(|row| row.contains(LOCAL_COMMAND))
        .unwrap();
    assert!(!local_row.contains("Needs attention"), "{local_row}");
    monitor.send("\x1b").unwrap();
    shows(&mut monitor, "Controlling");
    types(&mut monitor, "typed-after-the-break");

    leave(monitor);
    relay.finish();
    yak.stop();
    kill_session(&hub, &local);
    hub.assert_clean();
}

/// A hostile relay that never answers Close stream with Stream ended
/// holds the hub monitor's exit until `deadlines.shutdown_ms` and no
/// longer. Its stream is then given up: the exit fails with the climon2
/// error code, naming that session's Leave as unconfirmed and nothing
/// else, with no claim of unreleased handles or unjoined threads, for the
/// monitor holds nothing of the session's (owner decision on #516).
#[test]
fn a_relay_that_never_ends_a_stream_fails_the_exit_naming_only_its_leave() {
    let hub = Package::new();
    let withheld = id(1);
    let played = BTreeMap::from([(withheld, Played::Withholding(b"withheld"))]);
    let relay = HostileRelay::start(
        "evil",
        vec![Plan::Held {
            advertised: vec![advertised(withheld, b"withheld-cmd", &[], b"/")],
            answer: answering(played),
        }],
    );
    paired(&hub, &relay);
    let limits = serde_json::json!({"limits": {
        "retry": {"initial_ms": 200},
        "deadlines": {"shutdown_ms": 2000}
    }});
    let mut monitor = hub_monitor_with(&hub, limits);
    lists(&mut monitor, &[&["Needs attention", "evil", "withheld"]]);

    monitor.send("\x1dx").unwrap();
    let asked = std::time::Instant::now();
    assert_eq!(monitor.wait_exit(TIMEOUT).unwrap(), 125);
    let took = asked.elapsed();
    assert!(took >= std::time::Duration::from_secs(2), "{took:?}");
    assert!(took < std::time::Duration::from_secs(5), "{took:?}");
    let shown: String = monitor.screen().lines().collect();
    let session = "session 0d5c0000-0000-4000-8000-000000000001 on ";
    assert!(
        shown.contains("climon2: error: monitor shutdown unconfirmed: "),
        "{shown}"
    );
    assert!(shown.contains(session), "{shown}");
    assert!(shown.contains(": Leave unconfirmed (logs: "), "{shown}");
    for claim in [
        "no terminal evidence",
        "not released",
        "not destroyed",
        "not joined",
    ] {
        assert!(!shown.contains(claim), "{claim}: {shown}");
    }
    relay.finish();
    hub.assert_clean();
}

/// The clipboard stores `terminal`'s host was asked for, in order.
fn stores(terminal: &Terminal) -> Vec<String> {
    let requests = terminal.host_requests();
    let stores = requests
        .into_iter()
        .filter(|request| request.starts_with("ClipboardStore"));
    stores.collect()
}

/// HOS-03 (T9, C11): a hostile relay sends copy records, repeatedly and
/// at every size from one byte to 200,000, among them an empty copy, an
/// unknown kind and a too-large report carrying text. The hub monitor
/// toasts them naming the session and its machine, applies its own
/// 65,536-byte bound, draws none of the text, and writes nothing to the
/// host clipboard until the user presses the consent key, which then
/// sends the one copy it holds, exactly, each time.
#[test]
fn hos_03_hostile_copies_reach_the_host_clipboard_only_through_the_consent_key() {
    let hub = Package::new();
    let copier = id(1);
    let played = BTreeMap::from([(copier, Played::Copying(b"copier"))]);
    let relay = HostileRelay::start(
        "evil",
        vec![Plan::Held {
            advertised: vec![advertised(copier, b"copier-cmd", &[], b"/")],
            answer: answering(played),
        }],
    );
    paired(&hub, &relay);
    let mut monitor = hub_monitor(&hub);
    lists(&mut monitor, &[&["evil", "copier"]]);
    monitor.send("\x1b").unwrap();
    let toasted = |screen: &str| screen.contains("copier on evil: cop");
    if monitor.wait_for_screen(TIMEOUT, toasted).is_err() {
        panic!("no copy toast:\n{}", monitor.screen());
    }
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(4);
    while std::time::Instant::now() < deadline {
        let screen = monitor.screen();
        assert!(!screen.contains("COPY-SECRET"), "{screen}");
        assert!(!screen.contains("xxxxxxxxxxxxxxxx"), "{screen}");
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    assert_eq!(stores(&monitor), Vec::<String>::new(), "nothing unasked");

    monitor.send("\x1dc").unwrap();
    let last = "ClipboardStore(Clipboard, COPY-SECRET-last)";
    let deadline = std::time::Instant::now() + TIMEOUT;
    while stores(&monitor) != [last] {
        assert!(
            std::time::Instant::now() < deadline,
            "{:?}",
            stores(&monitor)
        );
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    monitor.send("\x1dc").unwrap();
    let deadline = std::time::Instant::now() + TIMEOUT;
    while stores(&monitor) != [last, last] {
        assert!(
            std::time::Instant::now() < deadline,
            "{:?}",
            stores(&monitor)
        );
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let screen = monitor.screen();
    assert!(!screen.contains("COPY-SECRET"), "{screen}");
    leave(monitor);
    relay.finish();
    hub.assert_clean();
}
