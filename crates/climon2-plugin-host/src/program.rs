//! The adapter that runs a plugin program (spec #2370, Modules; #2396):
//! [`Programs`] starts a checked plugin's file as a process of its host's,
//! through the platform seam's plugin process start, and [`Program`] is
//! that process as the host's plugin code reaches it. What the program is
//! given, and what ends it, is the seam's to say
//! ([`climon2_platform::plugin_process`]).
//!
//! No call here waits for the plugin. A line the plugin does not take at
//! once is kept and handed over as it reads, up to [`MOST_UNSENT`] bytes:
//! a plugin further behind than that no longer takes input.
use crate::{Files, Launch, Pipes, Read};
use climon2_core::layout::HomeLayout;
use climon2_platform::plugin_process::{self, Output, Process};
use std::{io, path::PathBuf};

/// The most bytes of the host's lines kept for a plugin that has not read
/// them yet. A write that leaves more than these unread fails.
pub const MOST_UNSENT: usize = 1 << 20;

/// Starts plugins as processes, each with the climon2 home as its working
/// directory.
#[derive(Clone, Debug)]
pub struct Programs {
    home: PathBuf,
}

impl Programs {
    pub fn new(home: &HomeLayout) -> Self {
        Self {
            home: home.root().to_owned(),
        }
    }
}

impl Launch for Programs {
    type Pipes = Program;

    fn launch(&mut self, files: &Files) -> io::Result<Program> {
        let process = plugin_process::start(&files.executable, &self.home)?;
        Ok(Program {
            process,
            unsent: Vec::new(),
        })
    }
}

/// One started plugin program. Dropping it kills it and everything it
/// started.
pub struct Program {
    process: Process,
    /// What the host wrote and the plugin has not taken yet.
    unsent: Vec<u8>,
}

impl Program {
    /// Hands the plugin as much of what is unsent as it takes now.
    fn hand_over(&mut self) -> io::Result<()> {
        let taken = self.process.send(&self.unsent)?;
        self.unsent.drain(..taken);
        Ok(())
    }
}

impl Pipes for Program {
    fn write(&mut self, line: &[u8]) -> io::Result<()> {
        self.unsent.extend_from_slice(line);
        self.hand_over()?;
        if self.unsent.len() > MOST_UNSENT {
            return Err(io::ErrorKind::WouldBlock.into());
        }
        Ok(())
    }

    fn read(&mut self) -> Read {
        // A plugin that takes no more input shows it by its output too.
        let _ = self.hand_over();
        self.process.output().into()
    }

    fn kill(&mut self) {
        self.process.kill();
    }

    fn close(&mut self) {
        let _ = self.hand_over();
        self.process.close();
    }

    fn diagnostics(&mut self) -> Read {
        self.process.diagnostics().into()
    }
}

impl From<Output> for Read {
    fn from(output: Output) -> Self {
        match output {
            Output::Bytes(bytes) => Self::Bytes(bytes),
            Output::Nothing => Self::Nothing,
            Output::Closed => Self::Closed,
        }
    }
}
