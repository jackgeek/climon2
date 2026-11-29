//! The capture command for content fixtures (#518; spec #488, Fixtures).
//!
//! ```sh
//! cargo build --workspace
//! cargo run -p climon2-e2e --example capture_content
//! ```
//!
//! For each script of `crates/climon2-link/tests/content/mod.rs` that this
//! operating system has no recording of yet, it starts a packaged relay in
//! a home of its own, runs the script's session there with a real session
//! daemon, pairs a link peer stand-in hub monitor with the relay, drives the
//! session through a session stream as a hub monitor does, and writes down
//! what the stream carried. Recording is additive: an existing file is
//! never rewritten, so a changed byte in one is a failure to explain, not a
//! reason to record again. Nothing else ever writes these files.

#[path = "../../../climon2-link/tests/content/mod.rs"]
mod content;
mod event;
mod hub;
#[allow(dead_code, unused_imports)]
#[path = "../../tests/support/mod.rs"]
mod support;

use climon2_core::native;
use climon2_embed::owner::{OPTIONAL, REQUIRED};
use climon2_link::{
    HubRecord, HubStream, OpenStream, RelayRecord, RelayStream,
    client::{self, Arguments, Authority, Data, Request},
};
use climon2_test_term::process_command;
use content::Entry;
use hub::Hub;
use std::{
    ffi::{OsStr, OsString},
    fs,
    os::unix::ffi::OsStringExt,
    path::PathBuf,
    process::Stdio,
    time::Duration,
};
use support::{Package, pair::RelayHome};

/// The status clock every recorded session's daemon reads: nothing
/// advances it, so every status time is the same.
const T0: u64 = 1_800_000_000_000;
/// The stream and generation of every recorded session stream.
const STREAM: u32 = 1;
const GENERATION: u64 = 1;

fn main() {
    let platform = platform();
    let folder = content::folder().join(platform);
    fs::create_dir_all(&folder).unwrap();
    for script in content::SCRIPTS {
        let path = folder.join(format!("{script}.txt"));
        if path.exists() {
            println!("kept {}", path.display());
            continue;
        }
        let (mut notes, entries) = record(script);
        notes.insert(
            0,
            format!("Content fixture: {script}, recorded on {platform}."),
        );
        notes.push(format!(
            "Recorded by `cargo run -p climon2-e2e --example capture_content` from release {}.",
            env!("CARGO_PKG_VERSION")
        ));
        fs::write(&path, content::write(&notes, &entries)).unwrap();
        println!("recorded {}", path.display());
    }
}

fn platform() -> &'static str {
    if cfg!(target_os = "linux") {
        "linux"
    } else if cfg!(target_os = "macos") {
        "macos"
    } else {
        panic!("this capture command records on macOS and Linux")
    }
}

/// What one script is: its notes, its session's arguments to the generic
/// terminal fixture or the TUI fixture, where it starts, and what the hub
/// monitor does once it controls the session.
struct Script {
    notes: &'static [&'static str],
    command: &'static str,
    arguments: Vec<OsString>,
    directory: Option<OsString>,
    drive: fn(&mut Recording),
}

/// Files the script waits for are named relative to the directory it
/// starts in, so no path of the recording machine is recorded.
fn script(name: &str) -> Script {
    let file = |name: &str| OsString::from(name);
    let go = file("go");
    let finish = file("finish");
    let text = |text: &str| OsString::from(text);
    match name {
        "paths-and-titles" => Script {
            notes: &[
                "The generic terminal fixture started in a directory named with",
                "non-ASCII and non-UTF-8 bytes, with such arguments. It sets a",
                "non-ASCII title before the stream opens and a title that is not",
                "UTF-8 once the hub monitor controls it.",
            ],
            command: "climon2-fixture",
            arguments: vec![
                text("print-hex"),
                text(&content::hex(
                    "\x1b]2;t\u{ef}tle-one \u{2713}\x07".as_bytes(),
                )),
                text("print"),
                text("na\u{ef}ve \u{2713} "),
                text("print"),
                OsString::from_vec(b"caf\xe9".to_vec()),
                text("await-file"),
                go,
                text("print-hex"),
                text(&content::hex(b"\x1b]2;t\xc3\xaftle-\xfe-two\x07\r\nsecond")),
                text("await-file"),
                finish,
            ],
            directory: Some(OsString::from_vec(b"d\xc3\xadr-\xff".to_vec())),
            drive: |recording| {
                recording.go();
                recording.shows(b"second");
                recording.close();
            },
        },
        "full-screen" => Script {
            notes: &[
                "The TUI fixture: alternate screen, mouse and bracketed paste on,",
                "a cursor report (the daemon answers it), a mouse click, a paste,",
                "then a redraw after the hub monitor resizes the session to 100 by 30.",
            ],
            command: "climon2-tui-fixture",
            arguments: vec![file("tui.json")],
            directory: None,
            drive: |recording| {
                recording.shows(b"cursor-ok");
                // A click and a paste as a hub monitor forwards them.
                recording.input(b"\x1b[<0;10;4M\x1b[<0;10;4m");
                recording.shows(b"mouse-ok");
                recording.input(b"\x1b[200~");
                recording.input(b"pasted");
                recording.input(b"\x1b[201~");
                recording.shows(b"paste-ok");
                recording.resize(100, 30);
                recording.restored(3);
                recording.ready();
                recording.shows(b"size=30x100");
                recording.close();
            },
        },
        "reports" => Script {
            notes: &[
                "The generic terminal fixture reports, once the hub monitor controls",
                "it, a blocked status, progress at 42% and a notification.",
            ],
            command: "climon2-fixture",
            arguments: vec![
                text("print"),
                text("reporting"),
                text("await-file"),
                go,
                text("print"),
                text("\u{1b}]7501;state=blocked\u{1b}\\"),
                text("print"),
                text("\u{1b}]9;4;1;42\u{1b}\\"),
                text("print"),
                text("\u{1b}]777;notify;Build;Tests passed\u{1b}\\"),
                text("print"),
                text("\r\nreported"),
                text("await-file"),
                finish,
            ],
            directory: None,
            drive: |recording| {
                recording.go();
                recording.until("a notification", |data| {
                    matches!(data, Data::Notification(_))
                });
                recording.until("progress", |data| matches!(data, Data::Progress(_)));
                recording.until("a status", |data| matches!(data, Data::Status(_)));
                recording.shows(b"reported");
                recording.close();
            },
        },
        "clipboard" => Script {
            notes: &[
                "The generic terminal fixture copies `hello` to the clipboard (OSC 52)",
                "once the hub monitor controls it.",
            ],
            command: "climon2-fixture",
            arguments: vec![
                text("print"),
                text("copying"),
                text("await-file"),
                go,
                text("print"),
                text("\u{1b}]52;c;aGVsbG8=\u{7}\r\ncopied"),
                text("await-file"),
                finish,
            ],
            directory: None,
            drive: |recording| {
                recording.go();
                recording.shows(b"copied");
                recording.close();
            },
        },
        "ending" => Script {
            notes: &[
                "The generic terminal fixture ends with status 3 while the hub monitor",
                "controls it: its final record, then its run report.",
            ],
            command: "climon2-fixture",
            arguments: vec![
                text("print"),
                text("ending"),
                text("await-file"),
                go,
                text("print"),
                text("\r\nbye"),
                text("exit"),
                text("3"),
            ],
            directory: None,
            drive: |recording| {
                recording.go();
                recording.until("the final record", |data| matches!(data, Data::Final(_)));
                recording.ended();
            },
        },
        other => panic!("no script is called {other}"),
    }
}

/// One script being recorded: its relay's home, its session and the hub.
struct Recording {
    /// Where the session started.
    directory: PathBuf,
    hub: Hub,
    authority: Authority,
}

fn record(name: &str) -> (Vec<String>, Vec<Entry>) {
    let mut relay = RelayHome::start();
    let script = script(name);
    let (session, directory, refused) = start(&relay.package, &script);
    let mut notes: Vec<String> = script.notes.iter().map(|note| (*note).to_owned()).collect();
    notes.extend(refused);
    let pin = relay.mint();
    let hub = Hub::link(relay.listen(), &pin, session);
    let mut recording = Recording {
        directory,
        hub,
        authority: Authority {
            generation: GENERATION,
            period: 0,
            restoration_id: 0,
        },
    };
    recording.open(session);
    (script.drive)(&mut recording);
    let entries = recording.hub.finish();
    let metadata = relay
        .package
        .isolation
        .climon2_home()
        .join("sessions")
        .join(format!("{}.pty", hex_id(session)));
    if metadata.exists() {
        support::kill_session(&relay.package, &hex_id(session));
    }
    relay.stop();
    (notes, entries)
}

/// Starts the script's session headless, its daemon on the fixed status
/// clock, and gives its ID, the directory it started in and a note when
/// the file system refused the script's directory name.
fn start(package: &Package, script: &Script) -> ([u8; 16], PathBuf, Option<String>) {
    let home = package.isolation.home();
    let clock = home.join("clock");
    fs::write(&clock, T0.to_string()).unwrap();
    let (directory, refused) = directory(home, script.directory.as_deref());
    let isolated = package.command("c2");
    let output = process_command(package.executable_home().join("c2"))
        .args([
            OsStr::new("exec"),
            OsStr::new("--headless"),
            OsStr::new(script.command),
        ])
        .args(&script.arguments)
        .env_clear()
        .envs(isolated.iter_full_env_as_str())
        .env("CLIMON2_DAEMON_CLOCK", &clock)
        .current_dir(&directory)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let id: climon2_core::SessionId = String::from_utf8(output.stdout)
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    (id.bytes(), directory, refused)
}

/// Makes the directory named `name` in `home`, or `home` itself without
/// one. A file system that holds only UTF-8 names (APFS refuses others
/// with EILSEQ) gets the name with each byte that is not UTF-8 replaced
/// by U+FFFD, and the recording says so.
fn directory(home: &std::path::Path, name: Option<&OsStr>) -> (PathBuf, Option<String>) {
    let Some(name) = name else {
        return (home.to_path_buf(), None);
    };
    let directory = home.join(name);
    match fs::create_dir(&directory) {
        Ok(()) => (directory, None),
        Err(error) if error.raw_os_error() == Some(libc::EILSEQ) => {
            let lossy = name.to_string_lossy().into_owned();
            fs::create_dir(home.join(&lossy)).unwrap();
            let note = format!(
                "This file system refused a directory name that is not UTF-8, so the session started in {lossy:?}."
            );
            (home.join(lossy), Some(note))
        }
        Err(error) => panic!("{}: {error}", directory.display()),
    }
}

fn hex_id(id: [u8; 16]) -> String {
    climon2_core::SessionId::from_bytes(id).to_string()
}

impl Recording {
    fn send(&self, record: HubStream) {
        self.hub.send(HubRecord {
            stream: STREAM,
            record,
        });
    }

    fn request(&self, id: u64, arguments: Arguments) {
        self.send(HubStream::Request(Request { id, arguments }));
        self.hub.until("the response", |entries| {
            entries.iter().any(|entry| answers(entry, id))
        });
    }

    /// Opens the session's stream and its client as a monitor, takes
    /// control, sizes it to its view and, once restored, declares itself
    /// ready, focused and viewing: what a packaged hub monitor of 120 by 30
    /// cells sends, in its order, for a session it shows.
    fn open(&mut self, session: [u8; 16]) {
        self.hub.until("the advertisement", |entries| {
            entries
                .iter()
                .any(|entry| matches!(entry, Entry::Relay(0, _)))
        });
        self.send(HubStream::Open(OpenStream {
            session,
            generation: GENERATION,
            credit: 1_048_576,
        }));
        self.hub.until("Stream opened", |entries| {
            entries
                .iter()
                .any(|entry| matches!(relay(entry), Some(RelayStream::Opened(_))))
        });
        let tokens = |names: &[&str]| names.iter().map(|name| (*name).to_owned()).collect();
        self.request(
            1,
            Arguments::Open(client::Open {
                mode: native::MONITOR,
                geometry: client::Geometry {
                    columns: 0,
                    rows: 0,
                },
                required: tokens(&REQUIRED),
                optional: tokens(&OPTIONAL),
            }),
        );
        self.request(2, Arguments::TakeControl(GENERATION));
        self.restored(1);
        // Resizing restores the view again, in a restoration of its own.
        self.resize(120, 29);
        // A hub monitor declares the first restoration ready too, though
        // the resize has begun the next.
        self.request(4, Arguments::Ready(self.authority.clone()));
        self.restored(2);
        self.request(5, Arguments::Ready(self.authority.clone()));
        let flag = client::Flag {
            authority: self.authority.clone(),
            value: 1,
        };
        self.request(6, Arguments::Focus(flag.clone()));
        self.request(7, Arguments::Viewing(flag));
    }

    fn ready(&self) {
        self.request(self.next_id(), Arguments::Ready(self.authority.clone()));
    }

    /// Waits until the restoration with `id` is complete and acts under
    /// it from then on.
    fn restored(&mut self, id: u64) {
        self.until("a restoration", |data| {
            matches!(data, Data::RestorationComplete(barrier) if barrier.restoration_id == id)
        });
        let period = self
            .hub
            .journal()
            .iter()
            .find_map(|entry| match event(entry) {
                Some(Data::Granted(granted)) => Some(granted.period),
                _ => None,
            })
            .expect("control granted");
        self.authority.period = period;
        self.authority.restoration_id = id;
    }

    fn next_id(&self) -> u64 {
        self.hub
            .journal()
            .iter()
            .filter(|entry| matches!(hub(entry), Some(HubStream::Request(_))))
            .count() as u64
            + 1
    }

    fn input(&self, bytes: &[u8]) {
        let input = client::Input {
            authority: self.authority.clone(),
            bytes: bytes.to_vec(),
        };
        self.request(self.next_id(), Arguments::Input(input));
    }

    fn resize(&self, columns: u32, rows: u32) {
        let resize = client::Resize {
            authority: self.authority.clone(),
            geometry: client::Geometry { columns, rows },
        };
        self.request(self.next_id(), Arguments::Resize(resize));
    }

    /// Lets the session's script go on past `await-file go`.
    fn go(&self) {
        fs::write(self.directory.join("go"), "").unwrap();
    }

    /// Waits until the session has shown `text` in a Display event.
    fn shows(&self, text: &[u8]) {
        let what = format!("display of {:?}", String::from_utf8_lossy(text));
        self.until(&what, |data| {
            matches!(data, Data::Display(display)
                if display.bytes.windows(text.len()).any(|window| window == text))
        });
    }

    fn until(&self, what: &str, done: impl Fn(&Data) -> bool) {
        self.hub.until(what, |entries| {
            entries.iter().filter_map(event).any(|data| done(&data))
        });
    }

    /// Closes the stream and waits for its end.
    fn close(&self) {
        // Let the last output settle into the recording first.
        std::thread::sleep(Duration::from_millis(200));
        self.send(HubStream::Close);
        self.ended();
    }

    fn ended(&self) {
        self.hub.until("Stream ended", |entries| {
            entries
                .iter()
                .any(|entry| matches!(relay(entry), Some(RelayStream::Ended(_))))
        });
    }
}

fn relay(entry: &Entry) -> Option<RelayStream> {
    let Entry::Relay(stream, bytes) = entry else {
        return None;
    };
    match RelayRecord::from_plaintext(*stream, bytes)? {
        RelayRecord::Stream { record, .. } => Some(record),
        RelayRecord::Advertisement(_) => None,
    }
}

fn hub(entry: &Entry) -> Option<HubStream> {
    let Entry::Hub(stream, bytes) = entry else {
        return None;
    };
    Some(HubRecord::from_plaintext(*stream, bytes)?.record)
}

fn event(entry: &Entry) -> Option<Data> {
    match relay(entry)? {
        RelayStream::Event(event) => Some(event.data),
        _ => None,
    }
}

fn answers(entry: &Entry, id: u64) -> bool {
    match relay(entry) {
        Some(RelayStream::Event(client::Event {
            data: Data::Response(response),
            ..
        })) => response.request_id == id,
        Some(RelayStream::RequestRefused(refused)) => refused.request_id == id,
        _ => false,
    }
}
