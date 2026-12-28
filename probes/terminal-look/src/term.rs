//! The terminal the probe runs in: raw input, VT output, and reads that
//! give up after a time. Restored when dropped.

use std::io::Write;

pub struct Term {
    raw: Option<sys::Saved>,
}

impl Term {
    /// Raw mode when stdin is a terminal. When it is not (a dry run whose
    /// output is captured), writes still go to stdout and reads return
    /// nothing.
    pub fn open() -> Term {
        Term { raw: sys::raw() }
    }

    pub fn is_raw(&self) -> bool {
        self.raw.is_some()
    }

    pub fn write(&mut self, bytes: &[u8]) {
        let mut out = std::io::stdout().lock();
        out.write_all(bytes).unwrap();
        out.flush().unwrap();
    }

    /// Whatever arrives within `ms`, at least one byte unless it gives up.
    pub fn read(&mut self, ms: u64) -> Vec<u8> {
        if self.raw.is_none() {
            std::thread::sleep(std::time::Duration::from_millis(ms));
            return Vec::new();
        }
        sys::read(ms)
    }
}

impl Drop for Term {
    fn drop(&mut self) {
        if let Some(saved) = self.raw.take() {
            sys::restore(saved);
        }
    }
}

#[cfg(unix)]
mod sys {
    pub struct Saved(libc::termios);

    pub fn raw() -> Option<Saved> {
        unsafe {
            if libc::isatty(0) == 0 {
                return None;
            }
            let mut t: libc::termios = std::mem::zeroed();
            if libc::tcgetattr(0, &mut t) != 0 {
                return None;
            }
            let saved = Saved(t);
            libc::cfmakeraw(&mut t);
            libc::tcsetattr(0, libc::TCSANOW, &t);
            Some(saved)
        }
    }

    pub fn restore(saved: Saved) {
        unsafe {
            libc::tcsetattr(0, libc::TCSANOW, &saved.0);
        }
    }

    pub fn read(ms: u64) -> Vec<u8> {
        let mut fd = libc::pollfd {
            fd: 0,
            events: libc::POLLIN,
            revents: 0,
        };
        let ready = unsafe { libc::poll(&mut fd, 1, ms as libc::c_int) };
        if ready <= 0 {
            return Vec::new();
        }
        let mut buf = [0u8; 65536];
        let n = unsafe { libc::read(0, buf.as_mut_ptr().cast(), buf.len()) };
        if n <= 0 {
            return Vec::new();
        }
        buf[..n as usize].to_vec()
    }
}

#[cfg(windows)]
mod sys {
    use windows_sys::Win32::Foundation::{HANDLE, WAIT_OBJECT_0};
    use windows_sys::Win32::Globalization::CP_UTF8;
    use windows_sys::Win32::System::Console::{
        GetConsoleCP, GetConsoleMode, GetConsoleOutputCP, GetNumberOfConsoleInputEvents,
        GetStdHandle, ReadConsoleInputW, SetConsoleCP, SetConsoleMode, SetConsoleOutputCP,
        CONSOLE_MODE, DISABLE_NEWLINE_AUTO_RETURN, ENABLE_PROCESSED_OUTPUT,
        ENABLE_VIRTUAL_TERMINAL_INPUT, ENABLE_VIRTUAL_TERMINAL_PROCESSING, INPUT_RECORD, KEY_EVENT,
        STD_INPUT_HANDLE, STD_OUTPUT_HANDLE,
    };
    use windows_sys::Win32::System::Threading::WaitForSingleObject;

    pub struct Saved {
        input: CONSOLE_MODE,
        output: CONSOLE_MODE,
        input_cp: u32,
        output_cp: u32,
    }

    fn handles() -> (HANDLE, HANDLE) {
        unsafe {
            (
                GetStdHandle(STD_INPUT_HANDLE),
                GetStdHandle(STD_OUTPUT_HANDLE),
            )
        }
    }

    /// VT input with no line editing, echo or Ctrl+C handling, so every
    /// byte the host sends arrives as it was sent; VT output in UTF-8.
    pub fn raw() -> Option<Saved> {
        let (hin, hout) = handles();
        unsafe {
            let (mut input, mut output) = (0, 0);
            if GetConsoleMode(hin, &mut input) == 0 || GetConsoleMode(hout, &mut output) == 0 {
                return None;
            }
            let saved = Saved {
                input,
                output,
                input_cp: GetConsoleCP(),
                output_cp: GetConsoleOutputCP(),
            };
            SetConsoleMode(hin, ENABLE_VIRTUAL_TERMINAL_INPUT);
            SetConsoleMode(
                hout,
                ENABLE_PROCESSED_OUTPUT
                    | ENABLE_VIRTUAL_TERMINAL_PROCESSING
                    | DISABLE_NEWLINE_AUTO_RETURN,
            );
            SetConsoleCP(CP_UTF8);
            SetConsoleOutputCP(CP_UTF8);
            Some(saved)
        }
    }

    pub fn restore(saved: Saved) {
        let (hin, hout) = handles();
        unsafe {
            SetConsoleMode(hin, saved.input);
            SetConsoleMode(hout, saved.output);
            SetConsoleCP(saved.input_cp);
            SetConsoleOutputCP(saved.output_cp);
        }
    }

    /// Reads input records rather than bytes, so a focus or window record
    /// never blocks the read; with VT input every sequence arrives as the
    /// characters of key-down records.
    pub fn read(ms: u64) -> Vec<u8> {
        let (hin, _) = handles();
        let mut units: Vec<u16> = Vec::new();
        unsafe {
            if WaitForSingleObject(hin, ms as u32) != WAIT_OBJECT_0 {
                return Vec::new();
            }
            let mut count = 0;
            GetNumberOfConsoleInputEvents(hin, &mut count);
            while count > 0 {
                let mut records: Vec<INPUT_RECORD> = vec![std::mem::zeroed(); count as usize];
                let mut got = 0;
                ReadConsoleInputW(hin, records.as_mut_ptr(), count, &mut got);
                for r in &records[..got as usize] {
                    if u32::from(r.EventType) == u32::from(KEY_EVENT as u16) {
                        let k = r.Event.KeyEvent;
                        if k.bKeyDown != 0 && k.uChar.UnicodeChar != 0 {
                            for _ in 0..k.wRepeatCount.max(1) {
                                units.push(k.uChar.UnicodeChar);
                            }
                        }
                    }
                }
                count = 0;
                if WaitForSingleObject(hin, 20) == WAIT_OBJECT_0 {
                    GetNumberOfConsoleInputEvents(hin, &mut count);
                }
            }
        }
        String::from_utf16_lossy(&units).into_bytes()
    }
}
