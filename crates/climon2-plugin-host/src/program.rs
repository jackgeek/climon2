//! The adapter that runs a plugin program (spec #2370, Modules; #2396):
//! [`Programs`] starts a checked plugin's file as a process of its host's,
//! through the platform seam's plugin process start, and [`Program`] is
//! that process as the host's plugin code reaches it. What the program is
//! given, and what ends it, is the seam's to say
//! ([`climon2_platform::plugin_process`]).
//!
//! No call here waits for the plugin. A line the plugin does not take at
//! once is kept and handed over as it reads, up to [`MOST_UNWRITTEN`]
//! bytes: a plugin further behind than that no longer takes input.
use crate::{Files, Launch, MOST_UNWRITTEN, Pipes, Read};
use climon2_core::layout::HomeLayout;
use climon2_platform::plugin_process::{self, Output, Process};
use std::{io, path::PathBuf};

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

impl Programs {
    /// Runs the plugin whose checked files are `files` as someone who runs
    /// it by hand would: with no argument, so not as a plugin. Only
    /// `c2 plugin check` does this (#2435); `cargo test -p xtask --test
    /// architecture` keeps the hosts from it.
    pub fn by_hand(&self, files: &Files) -> io::Result<Program> {
        plugin_process::start_by_hand(&files.executable, &self.home).map(Program::of)
    }
}

impl Launch for Programs {
    type Pipes = Program;

    /// Runs the file the check before this start examined, as it is named
    /// in `files`: nothing is resolved again here.
    fn launch(&mut self, files: &Files) -> io::Result<Program> {
        plugin_process::start(&files.executable, &self.home).map(Program::of)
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
    fn of(process: Process) -> Self {
        Self {
            process,
            unsent: Vec::new(),
        }
    }

    /// How many processes the plugin started still run, beside the plugin
    /// itself (#2435). One it moved out of its process group is not seen.
    pub fn left_running(&self) -> io::Result<usize> {
        self.process.left_running()
    }

    /// Hands the plugin as much of what is unsent as it takes now.
    fn hand_over(&mut self) -> io::Result<()> {
        let taken = self.process.send(&self.unsent)?;
        self.unsent.drain(..taken);
        Ok(())
    }
}

impl Pipes for Program {
    fn write(&mut self, line: &[u8]) -> io::Result<()> {
        self.hand_over()?;
        if self.unsent.len() + line.len() > MOST_UNWRITTEN {
            // None of the line is kept.
            return Err(io::ErrorKind::WouldBlock.into());
        }
        self.unsent.extend_from_slice(line);
        self.hand_over()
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
