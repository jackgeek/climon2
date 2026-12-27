//! What an installed stand-in and its test say to each other: one JSON
//! message a line, over a loopback connection. The plugin contract itself
//! goes over the stand-in's standard streams, as any plugin's does.

use crate::{Behaviour, ByHand};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;
use std::{
    collections::BTreeMap,
    hash::{DefaultHasher, Hash, Hasher},
    io::{BufRead, Write},
    net::TcpStream,
    path::{Path, PathBuf},
};

/// From an installed program to its test.
#[derive(Deserialize, Serialize)]
pub enum FromProgram {
    /// The program was run, however it was run.
    Run(Started),
    /// A process that a stand-in started, with the stand-in's process ID.
    Child(ChildStarted),
    /// It asked to start a process outside whatever holds it, and this is
    /// the error it got.
    HeldIn(i32),
    /// A prying process read this line from its console, not from its
    /// standard input.
    Typed(String),
    /// The host wrote this line.
    Heard(String),
    /// The host closed the standard input.
    InputClosed,
    /// The command of this number is done.
    Did(u64),
    /// The answer to [`ToProgram::Ping`].
    Alive,
    /// From the test to itself: every process that connected before this
    /// is in the record.
    Recorded(u64),
}

/// How a stand-in was run, read before it opened anything of its own.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Started {
    pub pid: u32,
    /// The program's name as it was run.
    pub program: PathBuf,
    /// The arguments after the program's name. Bytes that are no Unicode
    /// are replaced with U+FFFD, here and in the environment.
    pub arguments: Vec<String>,
    pub environment: BTreeMap<String, String>,
    pub working_directory: PathBuf,
    /// The descriptors it was started with, where the system lists them:
    /// Linux and macOS.
    pub descriptors: Option<Vec<u32>>,
    pub console: Console,
}

/// A process that a stand-in started.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct ChildStarted {
    /// The stand-in's process ID.
    pub of: u32,
    pub pid: u32,
    pub console: Console,
}

/// What a process sees of its console: only on Windows, and nothing
/// elsewhere.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct Console {
    /// Whether it has a window. It never has when a host started the
    /// plugin.
    pub window: bool,
    /// The process IDs that share it, in order, this process's among them.
    pub shared_with: Vec<u32>,
}

/// From the test to an installed program.
#[derive(Deserialize, Serialize)]
pub enum ToProgram {
    Behave(Box<Behaviour>),
    /// Write these bytes to the standard output.
    Say {
        number: u64,
        bytes: Vec<u8>,
    },
    /// Write these bytes to the standard error, this many times over.
    Complain {
        number: u64,
        bytes: Vec<u8>,
        times: u32,
    },
    /// Acknowledge the `start` left unanswered.
    Acknowledge,
    /// Answer the oldest `resolve` left unanswered with these candidates.
    Offer(Value),
    /// Exit at once, as a plugin that crashes does.
    Crash,
    Ping,
    /// What to do, run with no `serve`.
    ByHand(ByHand),
}

/// The file that holds its test's address for the stand-in installed at
/// `program`, a path with every link resolved. It is in the system's
/// temporary folder, so nothing but the plugin's two files is where
/// climon2 looks for plugins.
pub fn address_file(program: &Path) -> PathBuf {
    let mut hasher = DefaultHasher::new();
    program.hash(&mut hasher);
    let name = format!("climon2-plugin-stand-in-{:016x}", hasher.finish());
    std::env::temp_dir().join(name)
}

/// A second handle to `test`. No process that this one starts inherits it:
/// Windows lets a copy of a socket be inherited unless it is told not to,
/// and a connection that a child holds outlives its owner.
pub fn second(test: &TcpStream) -> TcpStream {
    let second = test.try_clone().expect("a second handle");
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawSocket;
        use windows_sys::Win32::Foundation::{HANDLE, HANDLE_FLAG_INHERIT, SetHandleInformation};
        // The socket is open, and is a handle of the system's.
        let kept = unsafe {
            SetHandleInformation(second.as_raw_socket() as HANDLE, HANDLE_FLAG_INHERIT, 0)
        };
        assert_ne!(kept, 0, "{}", std::io::Error::last_os_error());
    }
    second
}

/// Sends `message`. One that cannot be sent has no reader left, which the
/// sender's own reading side notices.
pub fn send(mut to: &TcpStream, message: &impl Serialize) {
    let mut line = serde_json::to_vec(message).expect("a message is JSON");
    line.push(b'\n');
    let _ = to.write_all(&line);
}

/// The next message, or `None` once the other side is gone.
pub fn receive<M: DeserializeOwned>(from: &mut impl BufRead) -> Option<M> {
    let mut line = String::new();
    from.read_line(&mut line).ok()?;
    serde_json::from_str(&line).ok()
}
