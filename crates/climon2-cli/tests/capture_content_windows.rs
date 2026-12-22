//! The capture command for content fixtures on Windows (#552; spec #488,
//! Fixtures), as `climon2-e2e`'s `capture_content` example is on macOS and
//! Linux:
//!
//! ```sh
//! cargo build -p climon2-launcher -p climon2-cli -p climon2-daemon -p climon2-client \
//!   -p climon2-monitor-tui -p climon2-relay
//! CLIMON2_CAPTURE_CONTENT=1 cargo test -p climon2-cli --test capture_content_windows
//! ```
//!
//! For each script of `crates/climon2-link/tests/content/mod.rs` that
//! Windows has no recording of yet, it starts a packaged relay in a home of
//! its own, runs the script's session there with a real session daemon in
//! the bundled ConPTY, pairs the capture's hub monitor (`climon2-link-peers`'
//! `capture`) with the relay, drives the session through a session stream
//! as a hub monitor does, and writes down what the stream carried. The
//! sessions are `pwsh` scripts, and Microsoft Edit for the full-screen one:
//! the Unix fixtures' programs do not build on Windows. Recording is
//! additive: an existing file is never rewritten.
#![cfg(windows)]
// Each test binary uses part of it.
#[allow(dead_code)]
mod support;

use climon2_core::native;
use climon2_link_peers::{
    HubRecord, HubStream, OPTIONAL, OpenStream, REQUIRED, RelayRecord, RelayStream,
    capture::hub::Hub,
    client::{self, Arguments, Authority, Data, Request},
    content::{self, Entry},
};
use climon2_test_term::{App, controlled_pwsh};
use std::{
    ffi::OsString,
    fs,
    os::windows::ffi::OsStringExt,
    path::PathBuf,
    process::{Command, Stdio},
};
use support::pair::{RelayHome, outside};

climon2_test_term::outside_relay!();

/// The stream and generation of every recorded session stream.
const STREAM: u32 = 1;
const GENERATION: u64 = 1;

/// Set to record: the capture writes fixtures, which only a person adds to
/// the repository, so an ordinary test run does nothing here.
const ASKED: &str = "CLIMON2_CAPTURE_CONTENT";

/// Records every script Windows has no recording of yet, when [`ASKED`].
#[test]
fn capture() {
    if std::env::var_os(ASKED).is_none() {
        return;
    }
    outside(|| {
        let folder = content::folder().join("windows");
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
                format!("Content fixture: {script}, recorded on windows."),
            );
            notes.push(format!(
                "Recorded by `CLIMON2_CAPTURE_CONTENT=1 cargo test -p climon2-cli --test capture_content_windows` from release {}.",
                env!("CARGO_PKG_VERSION")
            ));
            fs::write(&path, content::write(&notes, &entries)).unwrap();
            println!("recorded {}", path.display());
        }
    });
}

/// UTF-16 units as an `OsString`, unpaired surrogates and all.
fn wide(units: &[u16]) -> OsString {
    OsString::from_wide(units)
}

/// `text`'s UTF-16 units with an unpaired high surrogate, U+D800, after it.
fn with_lone_surrogate(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0xD800]).collect()
}

/// What one script is: its notes, the `pwsh` script it runs (or none for
/// Microsoft Edit), its arguments, the directory it starts in, and what the
/// hub monitor does once it controls the session.
struct Script {
    notes: &'static [&'static str],
    program: Program,
    arguments: Vec<OsString>,
    directory: Option<OsString>,
    drive: fn(&mut Recording),
}

/// What a script's session runs.
enum Program {
    /// `pwsh` with this script, which writes UTF-8 to its console, as a
    /// program made for today's Windows does, and waits for files named
    /// relative to the directory it starts in, so no path of the recording
    /// machine is recorded but the directory's own name.
    Pwsh(&'static str),
    /// Microsoft Edit, the pinned full-screen app, on a new file.
    Edit,
}

fn script(name: &str) -> Script {
    let text = |text: &str| OsString::from(text);
    match name {
        "paths-and-titles" => Script {
            notes: &[
                "A pwsh script started in a directory named with non-ASCII text and",
                "an unpaired UTF-16 surrogate, with such arguments, the second of",
                "which it prints. It sets a non-ASCII title before the stream opens",
                "and a title holding an unpaired surrogate once the hub monitor",
                "controls it.",
            ],
            program: Program::Pwsh(
                r#"param($First, $Second)
[Console]::OutputEncoding = [Text.Encoding]::UTF8
$e = [char]27; $b = [char]7
[Console]::Write("$e]2;t$([char]0xef)tle-one $([char]0x2713)$b")
[Console]::Write("na$([char]0xef)ve $([char]0x2713) ")
[Console]::Write($Second)
while (-not (Test-Path 'go')) { Start-Sleep -Milliseconds 20 }
[Console]::Write("$e]2;t$([char]0xef)tle-$([char]0xD800)-two$b`r`nsecond")
while (-not (Test-Path 'finish')) { Start-Sleep -Milliseconds 20 }
"#,
            ),
            arguments: vec![
                text("na\u{ef}ve \u{2713}"),
                wide(&with_lone_surrogate("caf\u{e9}-")),
            ],
            directory: Some(wide(&with_lone_surrogate("d\u{ed}r-"))),
            drive: |recording| {
                recording.go();
                recording.shows(b"second");
                recording.until(
                    "the second title",
                    |data| matches!(data, Data::Title(title) if title.value.ends_with(b"-two")),
                );
                recording.close();
            },
        },
        "full-screen" => Script {
            notes: &[
                "Microsoft Edit, the pinned full-screen app, in the bundled ConPTY:",
                "alternate screen and its own mouse and paste modes. The hub",
                "monitor clicks, pastes `pasted`, then resizes the session to 100",
                "by 30 and sees it redraw.",
            ],
            program: Program::Edit,
            arguments: vec![text("tui.txt")],
            directory: None,
            drive: |recording| {
                recording.shows(b"tui.txt");
                // A click and a paste as a hub monitor forwards them.
                recording.input(b"\x1b[<0;10;4M\x1b[<0;10;4m");
                recording.input(b"\x1b[200~");
                recording.input(b"pasted");
                recording.input(b"\x1b[201~");
                recording.shows(b"pasted");
                recording.resize(100, 30);
                recording.restored(3);
                recording.ready();
                recording.shows(b"pasted");
                recording.close();
            },
        },
        "reports" => Script {
            notes: &[
                "A pwsh script reports, once the hub monitor controls it, a blocked",
                "status, progress at 42% and a notification.",
            ],
            program: Program::Pwsh(
                r#"[Console]::OutputEncoding = [Text.Encoding]::UTF8
$e = [char]27
[Console]::Write("reporting")
while (-not (Test-Path 'go')) { Start-Sleep -Milliseconds 20 }
[Console]::Write("$e]7501;state=blocked$e\")
[Console]::Write("$e]9;4;1;42$e\")
[Console]::Write("$e]777;notify;Build;Tests passed$e\")
[Console]::Write("`r`nreported")
while (-not (Test-Path 'finish')) { Start-Sleep -Milliseconds 20 }
"#,
            ),
            arguments: Vec::new(),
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
                "A pwsh script copies `hello` to the clipboard (OSC 52) once the hub",
                "monitor controls it.",
            ],
            program: Program::Pwsh(
                r#"[Console]::OutputEncoding = [Text.Encoding]::UTF8
$e = [char]27; $b = [char]7
[Console]::Write("copying")
while (-not (Test-Path 'go')) { Start-Sleep -Milliseconds 20 }
[Console]::Write("$e]52;c;aGVsbG8=$b`r`ncopied")
while (-not (Test-Path 'finish')) { Start-Sleep -Milliseconds 20 }
"#,
            ),
            arguments: Vec::new(),
            directory: None,
            drive: |recording| {
                recording.go();
                recording.shows(b"copied");
                recording.until("the copy", |data| matches!(data, Data::Clipboard(_)));
                recording.close();
            },
        },
        "ending" => Script {
            notes: &[
                "A pwsh script ends with the Windows status 0xC000013A while the",
                "hub monitor controls it: its final record, then its run report.",
            ],
            program: Program::Pwsh(
                r#"[Console]::OutputEncoding = [Text.Encoding]::UTF8
[Console]::Write("ending")
while (-not (Test-Path 'go')) { Start-Sleep -Milliseconds 20 }
[Console]::Write("`r`nbye")
Start-Sleep -Milliseconds 200
[Environment]::Exit(-1073741510)
"#,
            ),
            arguments: Vec::new(),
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

/// One script being recorded: where its session started, and the hub.
struct Recording {
    directory: PathBuf,
    hub: Hub,
    authority: Authority,
}

fn record(name: &str) -> (Vec<String>, Vec<Entry>) {
    let mut relay = RelayHome::start(climon2_test_term::HostModel::WindowsTerminal)
        .expect("pwsh, which the capture needs");
    let script = script(name);
    let (session, directory) = start(&relay, &script);
    let notes: Vec<String> = script.notes.iter().map(|note| (*note).to_owned()).collect();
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
    let id = climon2_core::SessionId::from_bytes(session).to_string();
    // A session still running, Microsoft Edit's, ends here; one that ended
    // by itself meanwhile is no longer there to kill.
    let _ = support::remote::c2(&relay, &["kill", &id]);
    relay.stop();
    (notes, entries)
}

/// Starts the script's session detached in its directory, and gives its id
/// and that directory.
fn start(relay: &RelayHome, script: &Script) -> ([u8; 16], PathBuf) {
    let base = relay.home.0.path().join("sessions-here");
    fs::create_dir_all(&base).unwrap();
    let directory = match &script.directory {
        Some(name) => base.join(name),
        None => base.clone(),
    };
    fs::create_dir_all(&directory).unwrap();
    let mut command = Command::new(relay.package.launcher());
    climon2_test_term::process_outside_any_session(&mut command).args(["exec", "--detached"]);
    match script.program {
        Program::Pwsh(text) => {
            let file = relay.home.0.path().join("script.ps1");
            fs::write(&file, text).unwrap();
            command
                .arg(controlled_pwsh().expect("pwsh"))
                .args([
                    "-NoLogo",
                    "-NoProfile",
                    "-ExecutionPolicy",
                    "Bypass",
                    "-File",
                ])
                .arg(file);
        }
        Program::Edit => {
            command.arg(App::Edit.program().expect("Microsoft Edit"));
        }
    }
    let output = command
        .args(&script.arguments)
        .env("CLIMON2_HOME", relay.home.home())
        .env("LOCALAPPDATA", relay.home.local())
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
    (id.bytes(), directory)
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

    /// Waits until the restoration with `id` is complete and acts under it
    /// from then on.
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

    /// Lets the session's script go on past its wait for `go`.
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

    /// Closes the stream and waits for its end. Each script's drive first
    /// waits for the last thing its session says, so nothing it says is
    /// left out of the recording.
    fn close(&self) {
        self.send(HubStream::Close);
        self.ended();
        fs::write(self.directory.join("finish"), "").unwrap();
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
