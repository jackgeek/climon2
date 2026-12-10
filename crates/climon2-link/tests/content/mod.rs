//! Content fixtures (#518): recordings of scripted real sessions, each
//! holding the client interface events a relay's client instance delivered
//! and the link records they became, taken before framing and encryption.
//! Encryption does not depend on content, so they need no keys. The Link
//! layer, the relay and the hub monitor each replay every one of them.
//!
//! A fixture is the file `<platform>/<script>.txt` in this folder, one for
//! each script on each operating system it was recorded on. Lines that
//! start with `#` and blank lines are notes. Every other line is one entry,
//! in the order the capture saw it:
//!
//! - `hub <stream> <hex>`: a record the capture sent the relay as a hub
//!   monitor, as [`climon2_link::HubRecord::plaintext`] gives it;
//! - `event <stream> <json>`: one `cm1_record` the stream's client instance
//!   delivered, its fields named as `client-v1.h` names them, reserved
//!   fields left out, byte buffers in hex and texts as strings;
//! - `relay <stream> <hex>`: a record the relay sent, as
//!   [`climon2_link::RelayRecord::plaintext`] gives it. Each `event` is
//!   followed at once by the Event record it became; stream 0 carries the
//!   session's advertisement.
//!
//! Every value in these files is platform-neutral: a recording from one
//! operating system replays on every other. A fixture is written only by a
//! capture command, which adds the files that are missing and never rewrites
//! one: `cargo run -p climon2-e2e --example capture_content` on macOS and
//! Linux, and `CLIMON2_CAPTURE_CONTENT=1 cargo test -p climon2-cli --test
//! capture_content_windows` on Windows (#552).

// Each test binary compiles this module for itself and uses its own part.
#![allow(dead_code)]

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

/// The scripts every platform records, by file name.
pub const SCRIPTS: [&str; 5] = [
    "paths-and-titles",
    "full-screen",
    "reports",
    "clipboard",
    "ending",
];

/// The folder of content fixtures, from any crate of the workspace.
pub fn folder() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../climon2-link/tests/content")
}

/// One line of a content fixture.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Entry {
    /// A record the capture sent as the hub monitor, on its stream.
    Hub(u32, Vec<u8>),
    /// A client interface event, as JSON, delivered on its stream.
    Event(u32, String),
    /// A record the relay sent, on its stream.
    Relay(u32, Vec<u8>),
}

/// One recording of one script on one platform.
#[derive(Clone, Debug)]
pub struct Fixture {
    pub platform: String,
    pub script: String,
    pub entries: Vec<Entry>,
}

impl Fixture {
    /// `platform/script`, to name it in a failure.
    pub fn name(&self) -> String {
        format!("{}/{}", self.platform, self.script)
    }
}

/// The platforms recorded so far: the folders here.
pub fn platforms() -> Vec<String> {
    let mut platforms: Vec<String> = std::fs::read_dir(folder())
        .expect("the content fixture folder")
        .map(|entry| entry.expect("a folder entry"))
        .filter(|entry| entry.path().is_dir())
        .map(|entry| entry.file_name().into_string().expect("a UTF-8 name"))
        .collect();
    platforms.sort();
    platforms
}

/// The scripts recorded on `platform`, by file name without `.txt`.
pub fn scripts(platform: &str) -> Vec<String> {
    let mut scripts: Vec<String> = std::fs::read_dir(folder().join(platform))
        .expect("a platform folder")
        .map(|entry| entry.expect("a folder entry").file_name())
        .map(|name| name.into_string().expect("a UTF-8 name"))
        .map(|name| name.strip_suffix(".txt").expect("a .txt file").to_owned())
        .collect();
    scripts.sort();
    scripts
}

/// Every recording of every script on every platform.
pub fn recorded() -> Vec<Fixture> {
    platforms()
        .into_iter()
        .flat_map(|platform| {
            SCRIPTS
                .iter()
                .filter(|script| {
                    folder()
                        .join(&platform)
                        .join(format!("{script}.txt"))
                        .exists()
                })
                .map(|script| load(&platform, script))
                .collect::<Vec<_>>()
        })
        .collect()
}

/// The recording of `script` on `platform`.
pub fn load(platform: &str, script: &str) -> Fixture {
    let path = folder().join(platform).join(format!("{script}.txt"));
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    Fixture {
        platform: platform.to_owned(),
        script: script.to_owned(),
        entries: parse(&text),
    }
}

/// Reads the entries of a fixture file.
pub fn parse(text: &str) -> Vec<Entry> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(|line| {
            let mut words = line.splitn(3, ' ');
            let (kind, stream, rest) = (words.next(), words.next(), words.next());
            let stream: u32 = stream
                .and_then(|stream| stream.parse().ok())
                .unwrap_or_else(|| panic!("no stream in {line:?}"));
            match (kind, rest) {
                (Some("hub"), Some(bytes)) => Entry::Hub(stream, unhex(bytes)),
                (Some("relay"), Some(bytes)) => Entry::Relay(stream, unhex(bytes)),
                (Some("event"), Some(json)) => Entry::Event(stream, json.to_owned()),
                _ => panic!("not an entry: {line:?}"),
            }
        })
        .collect()
}

/// Writes `entries` as a fixture file, after `notes`, each a line of its
/// own.
pub fn write(notes: &[String], entries: &[Entry]) -> String {
    let mut text = String::new();
    for note in notes {
        writeln!(text, "# {note}").unwrap();
    }
    for entry in entries {
        match entry {
            Entry::Hub(stream, bytes) => writeln!(text, "hub {stream} {}", hex(bytes)),
            Entry::Event(stream, json) => writeln!(text, "event {stream} {json}"),
            Entry::Relay(stream, bytes) => writeln!(text, "relay {stream} {}", hex(bytes)),
        }
        .unwrap();
    }
    text
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

pub fn unhex(text: &str) -> Vec<u8> {
    assert!(text.len().is_multiple_of(2), "odd hex {text:?}");
    (0..text.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&text[at..at + 2], 16).expect("hex"))
        .collect()
}
