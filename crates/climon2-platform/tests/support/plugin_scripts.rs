//! Plugins for the tests of the plugin process start: shell scripts in a
//! folder of the test's own, and ways to wait for what one does. A script
//! here keeps none of the plugin contract; it only shows what the start
//! gave it.
// Each test file that includes this module uses only part of it.
#![allow(dead_code)]

use climon2_platform::plugin_process::{self, Output, Process};
use std::{
    ffi::CString,
    fs,
    io::Read,
    os::unix::{ffi::OsStrExt, fs::OpenOptionsExt, fs::PermissionsExt},
    path::{Path, PathBuf},
    process::Command,
};

/// A script that never reads its input, with a child that does not
/// either. Both hold [`Folder::alive`] open.
pub const DEAF: &str = "exec 3>\"$0.alive\"; sleep 100000 & echo ready; exec sleep 100000";

pub struct Folder(tempfile::TempDir);

impl Folder {
    pub fn new() -> Self {
        Self(tempfile::tempdir().unwrap())
    }

    pub fn path(&self) -> PathBuf {
        self.0.path().canonicalize().unwrap()
    }

    /// The program `name`, which runs `body` with `/bin/sh`. Only `cp`
    /// opens it for writing: Linux refuses to run a file that any process
    /// holds open so, and a child another test thread forks holds this
    /// process's descriptors until it execs.
    pub fn program(&self, name: &str, body: &str) -> PathBuf {
        let (source, program) = (self.path().join("source"), self.path().join(name));
        fs::write(&source, format!("#!/bin/sh\n{body}\n")).unwrap();
        let copied = Command::new("cp").arg(&source).arg(&program).status();
        assert!(copied.unwrap().success(), "copy the script");
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
        program
    }

    /// The program every test here starts as its plugin.
    pub fn plugin(&self, body: &str) -> PathBuf {
        self.program("plugin", body)
    }

    pub fn start(&self, body: &str) -> Process {
        plugin_process::start(&self.plugin(body), &self.path()).unwrap()
    }

    /// A named pipe that a plugin running [`DEAF`] and its child hold
    /// open, made before the plugin starts: its reader sees the end when
    /// the last of them is gone.
    pub fn alive(&self) -> Alive {
        let path = self.path().join("plugin.alive");
        let name = CString::new(path.as_os_str().as_bytes()).unwrap();
        // mkfifo reads the one NUL-terminated string.
        assert_eq!(unsafe { libc::mkfifo(name.as_ptr(), 0o600) }, 0);
        let mut options = fs::OpenOptions::new();
        options.read(true).custom_flags(libc::O_NONBLOCK);
        Alive(options.open(path).unwrap())
    }
}

/// The reading end of [`Folder::alive`], which never waits.
pub struct Alive(fs::File);

impl Alive {
    /// Waits until every process that held the pipe open is gone. Call it
    /// only once one has opened it.
    pub fn gone(&mut self) {
        let ended = climon2_fixtures::poll_for(|| self.is_gone().then_some(()));
        ended.expect("a process of the plugin's is still running");
    }

    /// Whether they are gone now.
    pub fn is_gone(&mut self) -> bool {
        ended(&mut self.0)
    }
}

/// Whether `pipe`, which never waits, has no writer left.
pub fn ended(pipe: &mut impl Read) -> bool {
    matches!(pipe.read(&mut [0]), Ok(0))
}

/// What the plugin writes to its standard output, read until `done` says
/// it is all there.
pub fn said(process: &mut Process, done: impl Fn(&str) -> bool) -> String {
    heard(|| process.output(), done)
}

/// The same of its standard error.
pub fn complained(process: &mut Process, done: impl Fn(&str) -> bool) -> String {
    heard(|| process.diagnostics(), done)
}

fn heard(mut look: impl FnMut() -> Output, done: impl Fn(&str) -> bool) -> String {
    let mut text = String::new();
    let whole = climon2_fixtures::poll_for(|| {
        if let Output::Bytes(bytes) = look() {
            text.push_str(std::str::from_utf8(&bytes).unwrap());
        }
        done(&text).then_some(())
    });
    assert!(whole.is_some(), "the plugin said only {text:?}");
    text
}

/// Everything the plugin writes to its standard output until that is
/// closed: the plugin has exited, or nothing holds it open.
pub fn said_to_the_end(process: &mut Process) -> Vec<u8> {
    let mut all = Vec::new();
    let closed = climon2_fixtures::poll_for(|| match process.output() {
        Output::Bytes(bytes) => {
            all.extend(bytes);
            None
        }
        Output::Nothing => None,
        Output::Closed => Some(()),
    });
    assert!(closed.is_some(), "the plugin's output stayed open");
    all
}

pub fn ready(process: &mut Process) {
    said(process, |text| text.ends_with("ready\n"));
}

/// Makes `path` hold `mode` exactly.
pub fn mode(path: &Path, mode: u32) {
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}
