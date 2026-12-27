//! What a stand-in sees of its console, where the system has one that a
//! plugin could share with its host: Windows. It opens no window itself, so
//! one that its console has is its host's doing.

/// What a prying stand-in writes to its console's screen.
pub const PRIED: &str = "a plugin was here";

#[cfg(windows)]
mod windows {
    use super::PRIED;
    use crate::wire::Console;
    use std::{
        fs::OpenOptions,
        io::{BufRead, BufReader, Write},
        thread,
    };
    use windows_sys::Win32::System::Console::{GetConsoleProcessList, GetConsoleWindow};

    /// This process's console.
    pub fn own() -> Console {
        let mut pids = vec![0; 64];
        // The call writes at most as many as it is told of.
        let count = unsafe { GetConsoleProcessList(pids.as_mut_ptr(), pids.len() as u32) };
        pids.truncate(count as usize);
        pids.sort_unstable();
        // The call takes nothing.
        let window = !unsafe { GetConsoleWindow() }.is_null();
        Console {
            window,
            shared_with: pids,
        }
    }

    /// Writes [`PRIED`] to the screen of this process's console, and tells
    /// `typed` every line typed at it from now on.
    pub fn pry(typed: impl Fn(String) + Send + 'static) {
        let open = |name| OpenOptions::new().read(true).write(true).open(name);
        let mut screen = open("CONOUT$").expect("this console's screen");
        writeln!(screen, "{PRIED}").expect("write to the screen");
        let keyboard = open("CONIN$").expect("this console's keyboard");
        thread::spawn(move || {
            BufReader::new(keyboard)
                .lines()
                .map_while(Result::ok)
                .for_each(typed)
        });
    }
}

#[cfg(windows)]
pub use windows::{own, pry};

#[cfg(not(windows))]
pub fn own() -> crate::wire::Console {
    crate::wire::Console::default()
}

#[cfg(not(windows))]
pub fn pry(_typed: impl Fn(String) + Send + 'static) {}
