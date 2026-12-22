//! The output side of the session's terminal on Windows. One thread reads the
//! pseudoconsole's output pipe, drops the pseudoconsole's own start-up
//! negotiation (#325) and queues what the command wrote on a bounded channel,
//! which the daemon's loop reads without blocking.
use super::{CHUNK, QUEUED};
use crate::windows::check;
use std::{
    cell::RefCell,
    io::{self, PipeReader},
    os::windows::io::AsRawHandle,
    ptr,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, SyncSender},
    },
    time::Duration,
};
use windows_sys::Win32::Storage::FileSystem::ReadFile;

/// The output side, used by one thread: the chunk being read from, and the
/// raw error that ended the output.
pub(super) struct Output {
    chunks: Receiver<io::Result<Vec<u8>>>,
    pending: RefCell<Pending>,
    /// Set once nothing reads the output any more.
    discarding: Arc<AtomicBool>,
}

impl Output {
    /// Reads `source`, the pseudoconsole's output pipe, on a thread of its
    /// own from now on.
    pub(super) fn pumped(source: PipeReader) -> Self {
        let (sender, chunks) = mpsc::sync_channel(QUEUED);
        let discarding = Arc::new(AtomicBool::new(false));
        let dropping = Arc::clone(&discarding);
        std::thread::spawn(move || pump_output(&source, &sender, &dropping));
        Self {
            chunks,
            pending: RefCell::default(),
            discarding,
        }
    }

    pub(super) fn read(&self, bytes: &mut [u8]) -> io::Result<usize> {
        let mut pending = self.pending.borrow_mut();
        if pending.bytes.is_empty() {
            pending.receive(self.chunks.try_recv().ok());
        }
        pending.read(bytes)
    }

    pub(super) fn wait(&self, timeout: Duration) {
        self.wait_on(timeout, &System);
    }

    /// Once discarding, only passes `timeout` on `clock`: no output will come.
    fn wait_on(&self, timeout: Duration, clock: &impl Pause) {
        if self.discarding.load(Ordering::Relaxed) {
            return clock.pause(timeout);
        }
        let mut pending = self.pending.borrow_mut();
        if pending.bytes.is_empty() {
            pending.receive(self.chunks.recv_timeout(timeout).ok());
        }
    }

    /// Makes the output thread drop what it reads, and empties the queue so
    /// an output thread waiting for room goes on.
    pub(super) fn discard(&self) {
        self.discarding.store(true, Ordering::Relaxed);
        while self.chunks.try_recv().is_ok() {}
    }
}

/// What a wait for output passes its time on once no output will come:
/// [`System`], or a test's own.
trait Pause {
    fn pause(&self, timeout: Duration);
}

/// The system's clock.
struct System;

impl Pause for System {
    fn pause(&self, timeout: Duration) {
        std::thread::sleep(timeout);
    }
}

#[derive(Default)]
struct Pending {
    bytes: Vec<u8>,
    ended: Option<i32>,
}

impl Pending {
    fn receive(&mut self, chunk: Option<io::Result<Vec<u8>>>) {
        match chunk {
            Some(Ok(bytes)) => self.bytes = bytes,
            Some(Err(error)) => self.ended = error.raw_os_error(),
            None => {}
        }
    }

    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        if self.bytes.is_empty() {
            return Err(self.ended.map_or_else(
                || io::ErrorKind::WouldBlock.into(),
                io::Error::from_raw_os_error,
            ));
        }
        let count = bytes.len().min(self.bytes.len());
        bytes[..count].copy_from_slice(&self.bytes[..count]);
        self.bytes.drain(..count);
        Ok(count)
    }
}

/// The output thread: forwards each read, the last being the error that
/// ended the output, until that or until nothing receives; once
/// `discarding`, it drops each read until the output ends.
fn pump_output(
    source: &PipeReader,
    chunks: &SyncSender<io::Result<Vec<u8>>>,
    discarding: &AtomicBool,
) {
    let mut buffer = vec![u8::default(); CHUNK];
    let mut start_up = StartUp::default();
    while forward(
        read(source, &mut buffer).map(|count| start_up.filter(&buffer[..count])),
        chunks,
        discarding,
    )
    .is_some()
    {}
}

/// The sequences a pseudoconsole starts its output with: it asks its host
/// for the window position report and the device attributes, and turns on
/// focus reporting and win32-input-mode.
const NEGOTIATION: [&[u8]; 4] = [b"\x1b[1t", b"\x1b[c", b"\x1b[?1004h", b"\x1b[?9001h"];

/// Drops the negotiation from the start of the output. Output that may
/// still be the start of a negotiation sequence is held for the next read;
/// from the first other byte on, everything passes unchanged.
#[derive(Default)]
struct StartUp {
    /// Output held while it may still be the start of a sequence.
    held: Vec<u8>,
    /// Whether the command's own output began.
    began: bool,
}

impl StartUp {
    fn filter(&mut self, read: &[u8]) -> Vec<u8> {
        if self.began {
            return read.to_vec();
        }
        let output = [self.held.as_slice(), read].concat();
        let rest = after_negotiation(&output);
        if NEGOTIATION
            .iter()
            .any(|sequence| sequence.starts_with(rest))
        {
            self.held = rest.to_vec();
            return Vec::new();
        }
        self.began = true;
        rest.to_vec()
    }
}

/// `output` after the whole negotiation sequences it starts with.
fn after_negotiation(output: &[u8]) -> &[u8] {
    NEGOTIATION
        .iter()
        .find_map(|sequence| output.strip_prefix(*sequence))
        .map_or(output, after_negotiation)
}

/// Sends `chunk`, or drops it once `discarding`; `None` once nothing
/// receives or the chunk was the error that ended the output.
fn forward(
    chunk: io::Result<Vec<u8>>,
    chunks: &SyncSender<io::Result<Vec<u8>>>,
    discarding: &AtomicBool,
) -> Option<()> {
    if discarding.load(Ordering::Relaxed) {
        return chunk.ok().map(drop);
    }
    let more = chunk.is_ok();
    chunks.send(chunk).ok().filter(|()| more)
}

/// Reads with `ReadFile` itself: std reports a broken pipe as end of file.
fn read(source: &PipeReader, buffer: &mut [u8]) -> io::Result<usize> {
    let mut count = u32::default();
    // The buffer holds its length in bytes; the read is synchronous.
    check(unsafe {
        ReadFile(
            source.as_raw_handle(),
            buffer.as_mut_ptr(),
            buffer.len() as u32,
            &mut count,
            ptr::null_mut(),
        )
    })?;
    Ok(count as usize)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each read through one filter, and what it passed of each.
    fn filtered(reads: &[&[u8]]) -> Vec<Vec<u8>> {
        let mut start_up = StartUp::default();
        reads.iter().map(|read| start_up.filter(read)).collect()
    }

    #[test]
    fn the_start_up_negotiation_is_dropped_and_the_output_after_it_kept() {
        let negotiation = b"\x1b[1t\x1b[c\x1b[?1004h\x1b[?9001h";
        assert_eq!(
            filtered(&[&[negotiation.as_slice(), b"\x1b[?7lhi"].concat()]),
            [b"\x1b[?7lhi".to_vec()]
        );
        // A sequence split across reads is held until it is whole.
        let one_by_one: Vec<&[u8]> = negotiation.chunks(1).collect();
        let passed = filtered(&[one_by_one.as_slice(), &[b"x"]].concat());
        assert!(passed[..negotiation.len()].iter().all(Vec::is_empty));
        assert_eq!(passed[negotiation.len()], b"x");
        // The start of another sequence is held, then passed whole.
        assert_eq!(
            filtered(&[b"\x1b[c\x1b[", b"?25l", b"\x1b[c"]),
            [Vec::new(), b"\x1b[?25l".to_vec(), b"\x1b[c".to_vec()]
        );
        // Once the command's output began, a negotiation sequence is its own.
        assert_eq!(
            filtered(&[b"a", b"\x1b[?1004h"]),
            [b"a".to_vec(), b"\x1b[?1004h".to_vec()]
        );
    }

    /// A clock that only records each pause it is asked for.
    #[derive(Default)]
    struct Recorded(RefCell<Vec<Duration>>);

    impl Pause for Recorded {
        fn pause(&self, timeout: Duration) {
            self.0.borrow_mut().push(timeout);
        }
    }

    /// An output side with nothing read yet, and the sender its thread would
    /// hold.
    fn output(discarding: bool) -> (SyncSender<io::Result<Vec<u8>>>, Output) {
        let (sender, chunks) = mpsc::sync_channel(QUEUED);
        let output = Output {
            chunks,
            pending: RefCell::default(),
            discarding: Arc::new(AtomicBool::new(discarding)),
        };
        (sender, output)
    }

    /// After a hang-up no output will come, so a wait passes its whole timeout
    /// rather than return at once and let the daemon's loop spin.
    #[test]
    fn once_the_output_is_dropped_a_wait_passes_its_whole_timeout() {
        let (_sender, output) = output(true);
        let clock = Recorded::default();
        output.wait_on(Duration::from_secs(7), &clock);
        assert_eq!(*clock.0.borrow(), [Duration::from_secs(7)]);
    }

    #[test]
    fn a_wait_for_output_already_there_takes_it_without_pausing() {
        let (sender, output) = output(false);
        sender.send(Ok(b"ab".to_vec())).unwrap();
        let clock = Recorded::default();
        output.wait_on(Duration::from_secs(7), &clock);
        assert!(clock.0.borrow().is_empty());
        assert_eq!(output.read(&mut [0u8; 4]).unwrap(), 2);
    }
}
