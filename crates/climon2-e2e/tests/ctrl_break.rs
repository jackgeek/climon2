//! Ctrl+Break in the packaged monitor (#2295; acceptance, INP-07;
//! docs/for-humans/behaviour/monitor/keys.md). No console here has
//! Ctrl+Break, so the monitor faces a relay stand-in, which records what
//! reaches its one session; `crates/climon2-cli/tests/monitor_windows.rs`
//! shows what a Windows session's console gets. Nothing here needs a test
//! hook, so it also runs against a release archive.
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use climon2_link::{
    HubRecord, HubStream, RelayStream,
    client::{self, Answer, Arguments, Data},
};
use climon2_test_term::{MouseModifiers, Options, Terminal, give_up};
use std::sync::{Arc, Mutex};
use support::{
    Package,
    hostile::{HostileRelay, Plan},
    pair::{StillLinks, logged, pair_piped},
    played::{HIJACKED, accepted, advertised, answered, hijack, id, left},
    selecting::{configure_with, drag, shows, until},
};

/// Ctrl+Break as a kitty host sends it.
const BREAK: &str = "\x1b[3;5u";
const PREFIX: &str = "\x1d";

/// What a session under control answers to `request`: control restores
/// [`HIJACKED`].
fn controlled(request: &client::Request) -> Vec<Data> {
    let authority = || client::AuthorityResult {
        changed: 1,
        period: 1,
        restoration_id: 1,
    };
    match &request.arguments {
        Arguments::TakeControl(_) => {
            let taken = accepted(request, Answer::Acquired(authority()));
            std::iter::once(taken).chain(hijack()).collect()
        }
        Arguments::Ready(_) => vec![accepted(request, Answer::Ready(authority()))],
        Arguments::Resize(_) => vec![accepted(request, Answer::ResizeAccepted)],
        Arguments::Input(input) => {
            let length = u32::try_from(input.bytes.len()).unwrap();
            vec![accepted(request, Answer::InputAccepted(length))]
        }
        _ => answered(b"Played", request),
    }
}

/// What the relay's session heard of keys: `Break`, or what was typed.
type Heard = Arc<Mutex<Vec<String>>>;

/// The relay's session, which notes each key it hears in `heard`.
fn session(heard: Heard) -> impl FnMut(&HubRecord) -> Vec<RelayStream> {
    let mut generation = 0;
    move |record| match &record.record {
        HubStream::Open(open) => {
            generation = open.generation;
            vec![RelayStream::Opened(climon2_link::StreamOpened {
                capabilities: vec!["status-v1".into()],
                controlled: false,
                largest_input: std::num::NonZeroU32::MAX,
            })]
        }
        HubStream::Request(request) => {
            let key = match &request.arguments {
                Arguments::Break(_) => Some("Break".to_owned()),
                Arguments::Input(input) => Some(input.bytes.escape_ascii().to_string()),
                _ => None,
            };
            heard.lock().unwrap().extend(key);
            let event = |data| RelayStream::Event(client::Event { generation, data });
            controlled(request).into_iter().map(event).collect()
        }
        HubStream::Close => vec![RelayStream::Ended(left(generation))],
        _ => Vec::new(),
    }
}

/// Waits until the session has heard exactly `expected`.
fn hears(heard: &Heard, expected: &[&str]) {
    let mut last = Vec::new();
    give_up::wait_for("the session to hear the keys", || {
        let now = heard.lock().unwrap().clone();
        if now != last {
            eprintln!("heard: {now:?}");
            last = now;
        }
        (last == expected).then_some(())
    });
}

/// Whether text is selected in the session's first row, the host's second:
/// a host that does not answer its colours shows it reversed.
fn selected(terminal: &Terminal) -> bool {
    let cells = terminal.cells(1);
    cells.iter().any(|cell| cell.rendition.inverse)
}

/// INP-07 (Monitor, #2295), on a kitty host: Ctrl+Break reaches the session
/// taking input once, after what was typed before it and before what was
/// typed after, and ends a text selection as a key does. With the command
/// palette open it reaches nothing and the palette stays open. After the
/// prefix it goes to the session, and the prefix still waits: the next key
/// runs its command.
#[test]
fn inp_07_ctrl_break_reaches_the_session_taking_input_and_nothing_else() {
    let hub = Package::new();
    configure_with(&hub, "chrome = false\n", "");
    let heard = Heard::default();
    let relay = HostileRelay::start(
        "played",
        vec![Plan::Held {
            advertised: vec![advertised(id(1), b"played", &[], b"/")],
            answer: Box::new(session(Arc::clone(&heard))),
        }],
    );
    let pin = format!("{}\n", relay.pin());
    let paired = pair_piped(&hub, &relay.address().to_string(), &pin, &[]);
    assert_eq!(paired.status.code(), Some(0), "{paired:?}");

    let still = StillLinks::new(&hub);
    let mut command = hub.command("c2");
    command.arg("monitor");
    for (name, value) in still.monitor() {
        command.env(name, value);
    }
    let kitty = Options {
        kitty: true,
        ..Options::default()
    };
    let mut terminal = Terminal::spawn_with(command, 30, 120, kitty).unwrap();
    let shown = std::str::from_utf8(HIJACKED).unwrap();
    shows(&mut terminal, shown);
    shows(&mut terminal, "Controlling");
    give_up::wait_for("the host's kitty answer", || {
        let log = logged(&hub, "monitor");
        log.contains("host queries answered kitty=true")
            .then_some(())
    });
    terminal.send("a").unwrap();
    hears(&heard, &["a"]);

    drag(&mut terminal, MouseModifiers::default(), ((1, 0), (1, 7)));
    until(&terminal, "the text selection", |_| selected(&terminal));
    terminal.send(BREAK).unwrap();
    hears(&heard, &["a", "Break"]);
    until(&terminal, "no text selection", |_| !selected(&terminal));
    terminal.send(format!("b{BREAK}c")).unwrap();
    hears(&heard, &["a", "Break", "b", "Break", "c"]);

    terminal.send("\x10").unwrap();
    shows(&mut terminal, "Type a command");
    terminal.send(format!("{BREAK}copy sel")).unwrap();
    shows(&mut terminal, "copy sel");
    terminal.send("\x1b[27u").unwrap();
    until(&terminal, "the palette closed", |screen| {
        !screen.contains("copy sel")
    });
    terminal.send("d").unwrap();
    hears(&heard, &["a", "Break", "b", "Break", "c", "d"]);

    terminal.send(format!("{PREFIX}{BREAK}")).unwrap();
    let all = ["a", "Break", "b", "Break", "c", "d", "Break"];
    hears(&heard, &all);
    terminal.send("x").unwrap();
    assert_eq!(terminal.wait_exit().unwrap(), 0, "{}", terminal.screen());
    hears(&heard, &all);
    relay.finish();
    hub.assert_clean();
}
