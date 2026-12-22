//! The output side of the session's terminal on Windows. One thread reads the
//! pseudoconsole's output pipe, drops the pseudoconsole's own start-up
//! negotiation (#325) and queues what the command wrote on a bounded channel,
//! which the daemon's loop reads without blocking.
//!
//! No Windows wait covers a pipe and sockets, so the thread raises a
//! [`Waker`], a socket, after each chunk it queued, the output's end among
//! them, and the loop's wait watches that beside its own sockets (#1926).
//! What waits for the command's end raises the same one.
use super::{CHUNK, QUEUED};
use crate::{
    notifier::Waker,
    waiting::{Watch, wait},
    windows::check,
};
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
    /// Raised after each chunk is queued.
    waker: Arc<Waker>,
}

impl Output {
    /// Reads `source`, the pseudoconsole's output pipe, on a thread of its
    /// own from now on, which raises `waker` after each chunk.
    pub(super) fn pumped(source: PipeReader, waker: Arc<Waker>) -> Self {
        let (sender, chunks) = mpsc::sync_channel(QUEUED);
        let discarding = Arc::new(AtomicBool::new(false));
        let queue = Queue {
            chunks: sender,
            discarding: Arc::clone(&discarding),
            waker: Arc::clone(&waker),
        };
        std::thread::spawn(move || pump_output(&source, &queue));
        Self {
            chunks,
            pending: RefCell::default(),
            discarding,
            waker,
        }
    }

    pub(super) fn read(&self, bytes: &mut [u8]) -> io::Result<usize> {
        let mut pending = self.pending.borrow_mut();
        if pending.bytes.is_empty() {
            pending.receive(self.chunks.try_recv().ok());
        }
        pending.read(bytes)
    }

    /// Waits at most `timeout` for output, or its end, that no read has given
    /// yet, for any of `others`, or for a raise of the waker. A failed wait
    /// only ends early.
    pub(super) fn wait<'a>(&'a self, others: Vec<Watch<'a>>, timeout: Duration) {
        if !self.waiting() {
            self.wait_on(others, timeout);
        }
    }

    /// Whether there is output, or its end, that no read has given yet. Once
    /// the end was given there is none for ever, though each read repeats
    /// it, so the output of a command that left its console and goes on ends
    /// no wait (#1921). Nor is there any once discarding.
    fn waiting(&self) -> bool {
        if self.discarding.load(Ordering::Relaxed) {
            return false;
        }
        let mut pending = self.pending.borrow_mut();
        !pending.bytes.is_empty() || pending.receive(self.chunks.try_recv().ok())
    }

    /// The wait itself. A raise since the last one, even one before this
    /// began, ends it. The raises are cleared only here, before the caller
    /// looks again at what they announce, so none is missed.
    fn wait_on<'a>(&'a self, mut watches: Vec<Watch<'a>>, timeout: Duration) {
        watches.push(self.waker.watch());
        let _ = wait(&mut watches, timeout);
        self.waker.clear();
    }

    /// Makes the output thread drop what it reads, and empties the queue so
    /// an output thread waiting for room goes on.
    pub(super) fn discard(&self) {
        self.discarding.store(true, Ordering::Relaxed);
        while self.chunks.try_recv().is_ok() {}
    }
}

#[derive(Default)]
struct Pending {
    bytes: Vec<u8>,
    ended: Option<i32>,
}

impl Pending {
    /// Takes `chunk`, if there is one, and says whether there was.
    fn receive(&mut self, chunk: Option<io::Result<Vec<u8>>>) -> bool {
        match chunk {
            Some(Ok(bytes)) => self.bytes = bytes,
            Some(Err(error)) => self.ended = error.raw_os_error(),
            None => return false,
        }
        true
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

/// The output thread's end of the queue.
struct Queue {
    chunks: SyncSender<io::Result<Vec<u8>>>,
    /// As [`Output`]'s.
    discarding: Arc<AtomicBool>,
    waker: Arc<Waker>,
}

impl Queue {
    /// Queues `chunk`, then raises the waker, or drops it once discarding;
    /// `None` once nothing receives or the chunk was the error that ended
    /// the output.
    fn forward(&self, chunk: io::Result<Vec<u8>>) -> Option<()> {
        if self.discarding.load(Ordering::Relaxed) {
            return chunk.ok().map(drop);
        }
        let more = chunk.is_ok();
        let queued = self.chunks.send(chunk).ok();
        self.waker.raise();
        queued.filter(|()| more)
    }
}

/// The output thread: forwards each read, the last being the error that
/// ended the output, until that or until nothing receives; once
/// discarding, it drops each read until the output ends.
fn pump_output(source: &PipeReader, queue: &Queue) {
    let mut buffer = vec![u8::default(); CHUNK];
    let mut start_up = StartUp::default();
    while queue
        .forward(read(source, &mut buffer).map(|count| start_up.filter(&buffer[..count])))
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
    use crate::notifier::Notifier;
    use windows_sys::Win32::Foundation::ERROR_BROKEN_PIPE;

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

    /// An output side with nothing read yet, and the queue its thread would
    /// hold. The waits below have no timeout: one that missed what should
    /// end it would never end.
    fn output() -> (Queue, Output) {
        let (sender, chunks) = mpsc::sync_channel(QUEUED);
        let discarding = Arc::new(AtomicBool::new(false));
        let waker = Arc::new(Notifier::waker().unwrap());
        let queue = Queue {
            chunks: sender,
            discarding: Arc::clone(&discarding),
            waker: Arc::clone(&waker),
        };
        let output = Output {
            chunks,
            pending: RefCell::default(),
            discarding,
            waker,
        };
        (queue, output)
    }

    /// Whether the output's waker is raised, looked at without waiting.
    fn raised(output: &Output) -> bool {
        wait(&mut [output.waker.watch()], Duration::ZERO).unwrap() == 1
    }

    fn ended() -> io::Error {
        io::Error::from_raw_os_error(ERROR_BROKEN_PIPE as i32)
    }

    /// What is queued after the wait looked and before it sleeps, the one
    /// moment at which it interrupts nothing, still ends it, and the wait
    /// leaves nothing raised for the next.
    #[test]
    fn output_queued_just_before_the_wait_sleeps_ends_it() {
        let (queue, output) = output();
        assert!(!output.waiting());
        assert_eq!(queue.forward(Ok(b"ab".to_vec())), Some(()));
        output.wait_on(Vec::new(), Duration::MAX);
        assert_eq!(output.read(&mut [0u8; 4]).unwrap(), 2);
        assert!(!raised(&output));
    }

    /// A turn may read less than there is: the rest of a chunk, and the
    /// chunks after it, end each wait until they are read.
    #[test]
    fn a_wait_ends_at_once_until_everything_queued_was_read() {
        let (queue, output) = output();
        queue.forward(Ok(b"abc".to_vec()));
        queue.forward(Ok(b"d".to_vec()));
        for left in [2, 1, 1] {
            output.wait(Vec::new(), Duration::MAX);
            output.waker.clear();
            assert_eq!(output.read(&mut [0u8; 2]).unwrap(), left);
        }
        assert!(!output.waiting());
    }

    /// #1921: the output's end ends one wait, before any read gave it, and
    /// no later one, though every read repeats it.
    #[test]
    fn the_outputs_end_ends_one_wait() {
        let (queue, output) = output();
        assert_eq!(queue.forward(Err(ended())), None);
        drop(queue);
        output.wait(Vec::new(), Duration::MAX);
        for _ in 0..2 {
            let error = output.read(&mut [0u8; 4]).unwrap_err();
            assert_eq!(error.raw_os_error(), ended().raw_os_error());
            assert!(!output.waiting());
        }
    }

    /// After a hang-up nothing reads the output, so what is still there ends
    /// no wait, and the thread drops what it reads without a raise.
    #[test]
    fn once_the_output_is_dropped_nothing_of_it_ends_a_wait() {
        let (queue, output) = output();
        queue.forward(Ok(b"abc".to_vec()));
        assert_eq!(output.read(&mut [0u8; 1]).unwrap(), 1);
        queue.forward(Ok(b"d".to_vec()));
        output.waker.clear();
        output.discard();
        assert!(output.chunks.try_recv().is_err());
        assert_eq!(queue.forward(Ok(b"e".to_vec())), Some(()));
        assert!(!output.waiting());
        assert!(!raised(&output));
        assert_eq!(queue.forward(Err(ended())), None);
        assert!(!raised(&output));
    }
}
