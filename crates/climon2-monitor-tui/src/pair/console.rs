//! The terminal of a `c2 monitor pair` that runs a transport plugin
//! (#2402), as the monitor library asks for it. The PIN was read before,
//! from the terminal as the shell left it, so neither takes what was typed
//! for the other.
use climon2_monitor::links::{Console, Look};
use climon2_platform::command_terminal::CommandTerminal;
use std::{io, time::Duration};

pub(super) struct Terminal(CommandTerminal);

impl Terminal {
    pub(super) fn open() -> io::Result<Self> {
        CommandTerminal::open().map(Self)
    }
}

impl Console for Terminal {
    fn prompts(&self) -> bool {
        self.0.held()
    }

    fn look(&mut self, wait: Duration) -> Look {
        self.0.look(wait)
    }

    fn draw(&mut self, text: &str) {
        self.0.draw(text);
    }

    fn warn(&mut self, warning: &str) {
        self.0.give_back();
        super::warn(warning);
    }
}
