//! What an installed stand-in and its test say to each other: one JSON
//! message a line, over a loopback connection.

use crate::{Script, Signal};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    collections::BTreeMap,
    io::{BufRead, Write},
    net::TcpStream,
    path::{Path, PathBuf},
};

/// From the installed program to its test.
#[derive(Deserialize, Serialize)]
pub enum FromProgram {
    Called(Called),
    /// The run reached the wait of this name; all before it is written.
    AtWait(String),
    /// A signal came, sent before the program does anything about it.
    Signal(Signal),
    /// The program is about to end, and waits for [`ToProgram::Noted`].
    Ending(End),
}

/// How the program was called.
#[derive(Clone, Deserialize, Serialize)]
pub struct Called {
    pub pid: u32,
    pub arguments: Vec<String>,
    pub environment: BTreeMap<String, String>,
}

/// From the test to the installed program.
#[derive(Deserialize, Serialize)]
pub enum ToProgram {
    Play(Script),
    /// No script answers this call.
    Refuse(String),
    Release(String),
    /// The end is in the record.
    Noted,
}

/// How a call of the stand-in ended.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum End {
    /// The script made it exit with this code.
    Exited(u8),
    /// This signal ended it.
    Signalled(Signal),
    /// It wrote to a pipe the plugin had closed.
    OutputClosed,
    /// It was ended with no chance to act: SIGKILL, or a terminated process
    /// or job on Windows.
    Killed,
    /// No script answered the call, for this reason.
    Refused(String),
}

/// The file beside an installed stand-in that holds its test's address.
pub fn address_file(program: &Path) -> PathBuf {
    let mut path = program.as_os_str().to_owned();
    path.push(".stand-in");
    path.into()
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
