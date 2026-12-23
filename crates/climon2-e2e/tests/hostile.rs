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

use climon2_link::HubStream;
use climon2_test_term::{Terminal, give_up, hook_clock::StillClock, release_timing};
use std::{
    collections::BTreeMap,
    fs,
    sync::{Arc, Mutex},
};
use support::{
    Package, UNTIMED,
    hostile::{Answer, Heard, HostileRelay, Plan},
    kill_session,
    library::archive,
    pair::{StillLinks, framed_monitor_in, kept, leave, lists, logged, pair, pair_piped, rename},
    played::*,
    type_until,
};

/// Pairs `hub` with `relay` through `c2 monitor pair`; its output.
fn paired(hub: &Package, relay: &HostileRelay) -> String {
    let pin = format!("{}\n", relay.pin());
    let output = pair_piped(hub, &relay.address().to_string(), &pin, &[]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    String::from_utf8(output.stdout).unwrap()
}

/// The packaged hub monitor, redialling a lost link soon, its links on
/// `still`'s clock. A hostile relay's link clock stands still in a test
/// build, so it sends no keepalive: the hub monitor's links stand still
/// too, or once 15 seconds have passed on it, as they do on a loaded
/// machine, it finds the relay's link silent and drops it.
fn framed_monitor(hub: &Package, still: &StillLinks) -> Terminal {
    let soon = serde_json::json!({"limits": {"retry": {"initial_ms": 200}}});
    framed_monitor_in(hub, soon, &still.monitor())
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

/// Waits until `hub`'s monitor log records a toast shown about one of
/// the hostile relay's two sessions that need attention, `first` or
/// `second`. Whichever session initial selection takes, the local one or
/// either of the two, one of the two is not viewed and is toasted (spec
/// #73, "Initial selection"; #1090). A toast is on screen for under three
/// seconds, which a slow runner can miss; the log's record of it lasts
/// (#1173).
fn toasted(hub: &Package, sessions: [[u8; 16]; 2]) {
    let lines = sessions.map(|id| {
        let id = climon2_core::SessionId::from_bytes(id);
        format!("toast shown kind=Attention session={id} on ")
    });
    give_up::wait_for("a toast about a relay's session logged", || {
        let logged = logging(hub);
        lines.iter().any(|line| logged.contains(line)).then_some(())
    });
}

/// What `package`'s logs hold so far, each file on lines of its own. Read
/// as the monitor writes, a record may be cut mid-character.
fn logging(package: &Package) -> String {
    let read = package.logs().into_iter().flat_map(fs::read);
    let logged: Vec<_> = read
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
        .collect();
    logged.join("\n")
}

/// The monitor's own title with both titled sessions needing attention
/// (#1504): nothing the relay sent is in it.
const OWN_TITLE: &str = "\u{1f517} climon2 (2)";

/// Waits until the open large drawer lists one row for each of `wanted`,
/// holding its texts, in any order; rows cut alike can look the same.
fn listed_alike(monitor: &mut Terminal, wanted: &[&[&str]]) {
    let holds = |row: &str, texts: &[&str]| texts.iter().all(|text| row.contains(text));
    let listed = |screen: &str| {
        let rows = support::drawer::large(screen).map(|large| large.texts());
        rows.is_some_and(|rows| {
            let alike = |texts: &[&str]| rows.iter().filter(|row| holds(row, texts)).count();
            let twins = |texts: &[&str]| wanted.iter().filter(|each| **each == texts).count();
            rows.len() == wanted.len() && wanted.iter().all(|texts| alike(texts) == twins(texts))
        })
    };
    if monitor.wait_for_screen(listed).is_err() {
        panic!("wanted {wanted:?}:\n{}", monitor.screen());
    }
}

/// HOS-01 (T9, R18): a hostile relay puts escape sequences and control
/// characters in its name, its sessions' titles, commands, arguments and
/// working directories, the release its Hello states, a refusal and a
/// diagnostic. `c2 monitor pair`
/// reports its name without them. The sessions drawer lists its sessions with
/// each control character shown as text, and a toast announces one, as
/// the monitor's log records. The host terminal acts on none of them: its title is never
/// set, it stays on its alternate screen, and it is asked for no reply,
/// clipboard, colour or size. The hub monitor's log holds the refusal and
/// the diagnostic as text, no control character but its line breaks, no
/// forged line, and no argument or working directory.
#[test]
fn hos_01_a_hostile_relays_text_reaches_the_hub_monitor_as_inert_text() {
    let hub = Package::new();
    let local = kept(&hub, &UNTIMED[0].argv);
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

    let still = StillLinks::new(&hub);
    let mut monitor = framed_monitor(&hub, &still);
    toasted(&hub, [first, second]);
    // The list cuts a long title, so the two that need attention are alike
    // in it, and each is named whole in the band once it is selected.
    // The machine's chip is at most 16 cells, so it cuts the long name.
    let chip = "evil]2;PWNED-…";
    let attention = ["Needs attention", chip, "\\u{1b}]"];
    let refused = ["Unavailable", chip, "refused"];
    monitor.send("\x1dg").unwrap();
    support::drawer::wait_open(&mut monitor);
    listed_alike(
        &mut monitor,
        &[&attention, &attention, &refused, &["/usr/bi"]],
    );
    for (search, row, whole) in [
        ("1049lA", attention, TITLES_SHOWN[0]),
        ("1049lB", attention, TITLES_SHOWN[1]),
        (
            "refused",
            refused,
            "refused-cmd \\u{1b}[6nARG-SECRET \\u{9b}14tmore",
        ),
    ] {
        monitor.send(search).unwrap();
        lists(&mut monitor, &[&row]);
        monitor.send("\r").unwrap();
        support::drawer::wait_closed(&mut monitor);
        let named = |screen: &str| screen.lines().next().is_some_and(|top| top.contains(whole));
        if monitor.wait_for_screen(named).is_err() {
            panic!("{whole:?} not in the band:\n{}", monitor.screen());
        }
        monitor.send("\x1dg").unwrap();
        support::drawer::wait_open(&mut monitor);
    }
    assert_eq!(monitor.title().as_deref(), Some(OWN_TITLE));
    assert_eq!(support::others_requests(&monitor), Vec::<String>::new());
    assert!(monitor.modes().alternate_screen);

    // The links dialog (#512) lists the relay by its name and the release
    // its Hello stated, each clipped to its column, as text; the forget
    // confirmation names it whole.
    monitor.send("\x1b\x1b[I\x1dl").unwrap();
    let listed = "evil]2;PWNED-NAME[2…  Linked          ]2;PWNED-RELE…";
    shows(&mut monitor, listed);
    monitor.send("\x1b[3~").unwrap();
    shows(&mut monitor, &format!("Forget {NAME_SHOWN}?"));
    // Each bare Escape is taken once a focus report follows it.
    monitor.send("\x1b\x1b[I\x1b\x1b[I").unwrap();
    let closed = |screen: &str| !screen.contains("╭─ links ");
    monitor.wait_for_screen(closed).unwrap();
    assert_eq!(monitor.title().as_deref(), Some(OWN_TITLE));
    assert_eq!(support::others_requests(&monitor), Vec::<String>::new());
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

/// The kept session every relay home starts with.
const RELAYED: &str = "/bin/bash -c until";
/// The hub monitor's local session: it shows [`LOCAL`], then writes back
/// what it is sent, without echo, so that only it shows what is typed.
const LOCAL: &str = "LOCAL-CONTENT";
/// What the local session runs after its status report.
const LOCAL_COMMAND: &str = "stty -echo; echo LOCAL-CONTENT; exec cat";
/// The start of the local session's command, which its row shows.
const LOCAL_ROW: &str = "/bin/sh -c printf";

/// A local session of `hub`'s that shows [`LOCAL`] and writes back input.
/// It first reports a root OSC 7501 `clear`, so that its status is Idle on
/// any clock. Without it, the daemon's heuristic would count the line as
/// agent work and ask for attention ten quiet seconds later, on the real
/// clock a release archive's daemon reads. After `clear`, the line falls
/// in the fallback grace, which counts no output as work, and the
/// heuristic that resumes after it takes the line as its baseline.
fn local_session(hub: &Package) -> String {
    let script = format!("printf '\\033]7501;state=clear\\033\\\\'; {LOCAL_COMMAND}");
    kept(hub, &["/bin/sh", "-c", &script])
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
    if terminal.wait_for_text(text).is_err() {
        panic!("{text:?} never shown:\n{}", terminal.screen());
    }
}

/// Views the local session and controls it: it shows [`LOCAL`], nothing
/// a hostile relay restored, and takes what is typed after `mark`.
fn drives_local(monitor: &mut Terminal, mark: &str) {
    monitor.send("\x1dg").unwrap();
    support::drawer::wait_open(monitor);
    monitor.send("LOCAL-CONTENT").unwrap();
    lists(monitor, &[&["Idle", LOCAL_ROW]]);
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
    let still = StillLinks::new(&hub);
    let mut yak = still.relay();
    pair(&hub, &mut yak);
    let relay = HostileRelay::start("evil", vec![Plan::Broken(vec![(0, vec![0x7f])])]);
    paired(&hub, &relay);
    rename(&hub, &["yak", "evil"]);

    let mut monitor = framed_monitor(&hub, &still);
    let units = broken(&relay);
    assert_eq!(units.last(), Some(&VIOLATION.to_vec()), "{units:?}");
    lists(&mut monitor, &[&[LOCAL_ROW], &["Idle", "yak", RELAYED]]);
    let later = kept(&yak.package, &UNTIMED[1].argv);
    lists(
        &mut monitor,
        &[
            &[LOCAL_ROW],
            &["yak", RELAYED],
            &["yak", UNTIMED[1].command],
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
    let still = StillLinks::new(&hub);
    let mut yak = still.relay();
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

    let mut monitor = framed_monitor(&hub, &still);
    let all: [&[&str]; 4] = [
        &["Idle", LOCAL_ROW],
        &["Idle", "yak", RELAYED],
        &["Needs attention", "evil", "HIJACKED-LOCAL"],
        &["Needs attention", "evil", "HIJACKED-YAK"],
    ];
    lists(&mut monitor, &all);
    drives_local(&mut monitor, "typed-before-the-break");

    relay.move_on();
    assert!(matches!(relay.heard(), Heard::Held(_)));
    still.redial(&hub);
    let units = broken(&relay);
    assert_eq!(units.last(), Some(&VIOLATION.to_vec()), "{units:?}");
    monitor.send("\x1dg").unwrap();
    let listed = lists(
        &mut monitor,
        &[
            &[LOCAL_ROW],
            &["Idle", "yak", RELAYED],
            &["evil", "HIJACKED-LOCAL"],
            &["evil", "HIJACKED-YAK"],
        ],
    );
    let local_row = listed
        .into_iter()
        .find(|row| row.contains(LOCAL_ROW))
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
///
/// In a test build the shutdown deadline runs on a clock standing still:
/// a millisecond short of it the monitor still waits, and a millisecond
/// past it, with the clock moved no further, it gives the stream up. A
/// release archive has no hook, and there the exit is only waited for: the
/// release-timing suite holds it to 2 to 5 seconds in real time
/// (`xtask/src/release_timing/bounds.rs`), between the marks this sets.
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
    let file = hub.isolation.home().join("shutdown-clock");
    let clock = (!archive()).then(|| StillClock::stopped(file.clone()));
    let still = StillLinks::new(&hub);
    let mut hook = still.monitor();
    hook.extend(
        clock
            .iter()
            .map(|_| ("CLIMON2_MONITOR_SHUTDOWN_CLOCK", file.to_str().unwrap())),
    );
    let mut monitor = framed_monitor_in(&hub, limits, &hook);
    lists(&mut monitor, &[&["Needs attention", "evil", "withheld"]]);

    monitor.send("\x1dx").unwrap();
    release_timing::mark("hos-04 exit asked");
    if let Some(clock) = &clock {
        // The deadline is set once the exit begins, which the screen shows.
        monitor
            .wait_for_text("Exiting: waiting for 1 session")
            .unwrap();
        clock.set(1999);
        let kept = "test hook: shutdown kept at 1999 ms on a clock standing still";
        give_up::wait_for("the deadline checked before it", || {
            let shown: String = monitor.screen().lines().collect();
            assert!(
                !shown.contains("monitor shutdown unconfirmed"),
                "the monitor gave up before its deadline: {shown}"
            );
            logged(&hub, "monitor").contains(kept).then_some(())
        });
        clock.set(2001);
    }
    let status = monitor.wait_exit().unwrap();
    release_timing::mark("hos-04 exited");
    assert_eq!(status, 125);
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

/// Waits until `terminal`'s host has been asked for exactly `expected`
/// stores, and fails at the first store that is not the next of them.
fn stores_are(terminal: &Terminal, expected: &[&str]) {
    give_up::wait_for(&format!("{} clipboard stores", expected.len()), || {
        let stored = stores(terminal);
        let wanted = expected.get(..stored.len());
        assert!(wanted.is_some_and(|wanted| stored == wanted), "{stored:?}");
        (stored.len() == expected.len()).then_some(())
    });
}

/// Waits until `hub`'s monitor log records `toasts` copy toasts shown
/// about `session`, each once a frame with its full title was written to
/// the host. A toast is on screen for under three seconds, which a slow
/// runner can miss; the log's record of it lasts (#1173).
fn shown(hub: &Package, session: [u8; 16], toasts: usize) {
    let id = climon2_core::SessionId::from_bytes(session);
    let line = format!("toast shown kind=Copy session={id} on ");
    give_up::wait_for(&format!("{toasts} copy toasts logged"), || {
        (logging(hub).matches(&line).count() >= toasts).then_some(())
    });
}

/// Waits until `hub`'s monitor has read every record its copying
/// session's client sent before its `marks`th mark of `size` bytes
/// (`played::mark`): the monitor reads a stream's records in order, and its
/// log then holds that many notices of a write of over `size` bytes.
fn read_to(hub: &Package, size: u64, marks: usize) {
    let notice = format!(" limit={size}");
    give_up::wait_for(&format!("mark {marks} of {size} bytes logged"), || {
        let logged = logging(hub);
        let read = logged.lines().filter(|line| {
            line.contains("copy too large for its session") && line.ends_with(&notice)
        });
        (read.count() >= marks).then_some(())
    });
}

/// The toasts of the first two notices a copying client sends: a copy
/// made, and a write too large for its session to hold. Each names the
/// session and a size, after its machine's chip (#1474), which holds no
/// text of the session's.
const COPY_TOASTS: [&str; 2] = [
    "copier: copied 5 B",
    "copier: copy too large to offer (over 2048 KiB)",
];

/// Everything `terminal` was sent, as text: every frame the monitor drew,
/// each row whole.
fn frames(terminal: &Terminal) -> String {
    String::from_utf8_lossy(&terminal.received()).into_owned()
}

/// Fails if `terminal` shows text of a hostile copy, or was ever sent a
/// frame that draws some.
fn undrawn(terminal: &Terminal) {
    let (screen, frames) = (terminal.screen(), frames(terminal));
    for text in ["COPY-SECRET", "xxxxxxxxxxxxxxxx"] {
        assert!(!screen.contains(text), "{screen}");
        assert!(!frames.contains(text), "{text} was drawn:\n{screen}");
    }
}

/// HOS-03 (T9, C11, ADR 0023): a hostile relay sends copy records nobody
/// asked for: notices that smuggle text or name nothing, an unknown kind,
/// a too-large notice carrying text, bytes at every size from one to
/// 200,000 and ends that answer no pull, and the notice of a copy far
/// larger than the hub monitor's limit. The hub monitor toasts the notices
/// naming the session, its machine and sizes only, draws none of the text,
/// asks for nothing and writes nothing to the host clipboard until the
/// user presses the consent key, which then pulls the copy the last notice
/// named and sends exactly the bytes its pull answered with, each time.
///
/// Each step waits until the monitor has read all the relay has sent so
/// far (#1573): bytes that answer nothing end the run of a copy command
/// they arrive in, so a key pressed while some are on their way stores
/// nothing, as it should.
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
    let still = StillLinks::new(&hub);
    let mut monitor = framed_monitor(&hub, &still);
    lists(&mut monitor, &[&["evil", "copier"]]);
    monitor.send("\x1b").unwrap();
    shown(&hub, copier, COPY_TOASTS.len());
    read_to(&hub, OPENED, 1);
    undrawn(&monitor);
    assert_eq!(stores(&monitor), Vec::<String>::new(), "nothing unasked");

    let last = "ClipboardStore(Clipboard, COPY-SECRET-last)";
    monitor.send("\x19").unwrap();
    stores_are(&monitor, &[last]);
    read_to(&hub, PULLED, 1);
    monitor.send("\x19").unwrap();
    stores_are(&monitor, &[last, last]);
    read_to(&hub, PULLED, 2);
    assert_eq!(stores(&monitor), [last, last], "nothing unasked");
    // The stores came after the toasts' frames, so those frames are read.
    let frames = frames(&monitor);
    for toast in COPY_TOASTS {
        assert!(frames.contains(toast), "{toast:?} never drawn");
    }
    assert!(frames.contains(" evil "), "the machine's chip never drawn");
    undrawn(&monitor);
    leave(monitor);
    relay.finish();
    hub.assert_clean();
}

/// The titles of the sessions of HOS-06, one for each case of
/// [`annotated`], in its order.
const ANNOTATED_TITLES: [&[u8]; 10] = [
    b"at-limits",
    b"long-name",
    b"long-note",
    b"escaped-name",
    b"escaped-note",
    b"colour-17",
    b"empty-name",
    b"not-utf8",
    b"early",
    b"unselected",
];

/// `answer`, with the session of every stream the hub monitor closes
/// added to `closed` as the relay hears its Close.
fn noting_closes(mut answer: Answer, closed: Arc<Mutex<Vec<[u8; 16]>>>) -> Answer {
    let mut sessions = BTreeMap::new();
    Box::new(move |record| {
        match &record.record {
            HubStream::Open(open) => {
                sessions.insert(record.stream, open.session);
            }
            HubStream::Close => closed.lock().unwrap().push(sessions[&record.stream]),
            _ => {}
        }
        answer(record)
    })
}

/// HOS-06 (Link, Monitor, Fault; AN5, T9): a hostile relay sends
/// Annotations records that break the annotations limits one way each, one
/// before Initial metadata and one on a stream whose Open did not select
/// the family, beside one at the limits. The hub monitor closes each bad
/// record's stream as a stream violation, logged as one, and reads nothing
/// of it: no bad name reaches the screen and no escape the log. The link
/// carries on, and the record at the limits is read: its name reaches the
/// drawer as text.
#[test]
fn hos_06_bad_annotations_end_only_their_own_stream() {
    let hub = Package::new();
    let cases = annotated().len();
    assert_eq!(cases, ANNOTATED_TITLES.len());
    let ids: Vec<[u8; 16]> = (1..=cases as u8).map(id).collect();
    let played = ids
        .iter()
        .zip(ANNOTATED_TITLES)
        .enumerate()
        .map(|(case, (id, title))| (*id, Played::Annotated(title, case)))
        .collect();
    let advertised = ids
        .iter()
        .zip(ANNOTATED_TITLES)
        .map(|(id, title)| advertised(*id, title, &[], b"/"))
        .collect();
    let closed = Arc::new(Mutex::new(Vec::new()));
    let relay = HostileRelay::start(
        "evil",
        vec![Plan::Held {
            advertised,
            answer: noting_closes(answering(played), Arc::clone(&closed)),
        }],
    );
    paired(&hub, &relay);
    let still = StillLinks::new(&hub);
    let mut monitor = framed_monitor(&hub, &still);
    let named = |screen: &str| screen.contains(ANNOTATED_NAME);
    if monitor.wait_for_screen(named).is_err() {
        panic!(
            "the valid name never shown:\n{}\nthe hub monitor's logs:\n{}",
            monitor.screen(),
            logging(&hub)
        );
    }
    // The hub monitor logs a stream violation before its Close stream is
    // written, so the wait is for what the relay heard, not for the log
    // (#1026).
    let (good, bad) = ids.split_first().unwrap();
    climon2_test_term::give_up::wait_for("a Close for every bad stream", || {
        let closed = closed.lock().unwrap();
        bad.iter().all(|id| closed.contains(id)).then_some(())
    });
    assert!(!closed.lock().unwrap().contains(good), "the valid stream");
    climon2_test_term::give_up::wait_for("every bad stream logged", || {
        let violation = "relay broke the rules of a session stream";
        (logs(&hub).matches(violation).count() >= bad.len()).then_some(())
    });
    let screen = monitor.screen();
    assert!(!screen.contains("PWNED-NAME"), "{screen}");
    assert!(!screen.contains("unselected •"), "{screen}");

    let logs = logs(&hub);
    assert!(!logs.contains("protocol violation"), "{logs}");
    assert!(!logs.contains("PWNED-NAME"), "{logs}");
    assert!(!logs.contains('\x1b'), "{logs}");
    leave(monitor);
    relay.finish();
    hub.assert_clean();
}
