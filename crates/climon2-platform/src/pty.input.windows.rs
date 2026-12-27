//! The input side of the session's terminal on Windows. The daemon's loop
//! queues what a client typed on a bounded channel without blocking, and one
//! thread writes it to the pseudoconsole's input pipe, which blocks for as
//! long as the pseudoconsole takes no more.
//!
//! No Windows wait tells that such a pipe has room, so after a write that
//! found the queue full the thread raises the output side's [`Waker`] once it
//! took a chunk, and the loop's wait ends (#2251).
use super::{CHUNK, QUEUED};
use crate::notifier::Waker;
use std::{
    io::{self, Write},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, SyncSender, TrySendError},
    },
};
use windows_sys::Win32::Foundation::ERROR_BROKEN_PIPE;

/// The answer to the negotiation's device attributes request, the first thing
/// the input thread writes. The pseudoconsole takes the first answer it reads
/// as its host's; without this one it would take the answer to the command's
/// own first request, which the command would then never get. It is the
/// answer the session's terminal model gives a command.
const DEVICE_ATTRIBUTES: &[u8] = b"\x1b[?6c";

/// The input side, used by one thread.
pub(super) struct Input {
    chunks: SyncSender<Vec<u8>>,
    room: Arc<Room>,
}

impl Input {
    /// Writes what is queued to `sink`, the pseudoconsole's input pipe, on a
    /// thread of its own from now on, which raises `waker` when a full queue
    /// has room again.
    pub(super) fn pumped(sink: impl Write + Send + 'static, waker: Arc<Waker>) -> Self {
        let (chunks, queued) = mpsc::sync_channel(QUEUED);
        let room = Arc::new(Room::unwanted(waker));
        let made = Arc::clone(&room);
        std::thread::spawn(move || pump(sink, queued, &made));
        Self { chunks, room }
    }

    /// Queues at most one chunk of `bytes`; a full queue is `WouldBlock`, and
    /// input after the pseudoconsole ended is a broken pipe.
    pub(super) fn write(&self, bytes: &[u8]) -> io::Result<usize> {
        let chunk = &bytes[..bytes.len().min(CHUNK)];
        self.queue(chunk).or_else(|full| {
            if full.kind() != io::ErrorKind::WouldBlock {
                return Err(full);
            }
            // The thread may have made room before it could know that it is
            // wanted: only a queue that is still full is sure of a raise.
            self.room.wanted.store(true, Ordering::SeqCst);
            self.queue(chunk)
        })
    }

    fn queue(&self, chunk: &[u8]) -> io::Result<usize> {
        match self.chunks.try_send(chunk.to_vec()) {
            Ok(()) => Ok(chunk.len()),
            Err(TrySendError::Full(_)) => Err(io::ErrorKind::WouldBlock.into()),
            Err(TrySendError::Disconnected(_)) => {
                Err(io::Error::from_raw_os_error(ERROR_BROKEN_PIPE as i32))
            }
        }
    }
}

/// How the input thread tells the loop of room in the queue.
struct Room {
    /// Set by a write that found the queue full, until it was told.
    wanted: AtomicBool,
    waker: Arc<Waker>,
}

impl Room {
    /// Nobody waits for room yet.
    fn unwanted(waker: Arc<Waker>) -> Self {
        let wanted = AtomicBool::new(false);
        Self { wanted, waker }
    }

    fn made(&self) {
        if self.wanted.swap(false, Ordering::SeqCst) {
            self.waker.raise();
        }
    }
}

/// The input thread. Its end is told too, once the queue is closed: the next
/// write then finds out.
fn pump(sink: impl Write, queued: Receiver<Vec<u8>>, room: &Room) {
    write_queued(sink, queued, room);
    room.made();
}

/// Writes each queued chunk until the queue closes or the pseudoconsole
/// stops reading.
fn write_queued(mut sink: impl Write, queued: Receiver<Vec<u8>>, room: &Room) {
    let taken = queued.into_iter().inspect(|_| room.made());
    for bytes in std::iter::once(DEVICE_ATTRIBUTES.to_vec()).chain(taken) {
        if sink.write_all(&bytes).is_err() {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{notifier::Notifier, waiting::wait};
    use std::{io::Read, time::Duration};

    /// More than the queue and the pipe hold.
    const LARGE: usize = 32 * CHUNK;

    /// The next answer to a write of `bytes` that is not `WouldBlock`. Each
    /// wait for room has no limit: one that missed it would never end.
    fn written(input: &Input, bytes: &[u8]) -> io::Result<usize> {
        loop {
            match input.write(bytes) {
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                    wait(&mut [input.room.waker.watch()], Duration::MAX).unwrap();
                    input.room.waker.clear();
                }
                answer => return answer,
            }
        }
    }

    /// An input side whose pipe nothing reads, its queue full, the pipe's
    /// other end, and how many bytes it took: the input thread holds one
    /// chunk in a write that blocks.
    fn full() -> (Input, io::PipeReader, usize) {
        let (reader, sink) = io::pipe().unwrap();
        let input = Input::pumped(sink, Arc::new(Notifier::waker().unwrap()));
        let bytes = vec![b'p'; CHUNK];
        let taken = (0..=QUEUED).map(|_| written(&input, &bytes).unwrap());
        let taken = taken.sum();
        let error = input.write(&bytes).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::WouldBlock);
        (input, reader, taken)
    }

    /// Room is told only to a loop that wants it, and once: a raise that
    /// nobody waits for would cost the session's daemon a turn.
    #[test]
    fn room_is_told_once_and_only_when_it_is_wanted() {
        let room = Room::unwanted(Arc::new(Notifier::waker().unwrap()));
        let raised = || wait(&mut [room.waker.watch()], Duration::ZERO).unwrap() > 0;
        room.made();
        assert!(!raised(), "nobody asked");
        room.wanted.store(true, Ordering::SeqCst);
        room.made();
        wait(&mut [room.waker.watch()], Duration::MAX).unwrap();
        assert!(raised());
        room.waker.clear();
        room.made();
        assert!(!raised(), "told already");
    }

    /// #2251: once a full queue's pipe is read, each wait for room ends, and
    /// everything arrives behind the device attributes.
    #[test]
    fn a_full_queue_tells_that_it_has_room_again() {
        let (input, mut reader, mut taken) = full();
        let reading = std::thread::spawn(move || {
            let mut read = vec![0; DEVICE_ATTRIBUTES.len() + LARGE];
            reader.read_exact(&mut read).unwrap();
            read
        });
        let bytes = vec![b'p'; LARGE];
        while taken < LARGE {
            taken += written(&input, &bytes[taken..]).unwrap();
        }
        let read = reading.join().unwrap();
        let input = read.strip_prefix(DEVICE_ATTRIBUTES);
        assert!(input == Some(bytes.as_slice()));
    }

    /// The pseudoconsole's end is told to one that waits for room, whose next
    /// write is refused.
    #[test]
    fn a_full_queue_tells_that_its_pipe_broke() {
        let (input, reader, _) = full();
        drop(reader);
        let error = written(&input, b"more").unwrap_err();
        assert_eq!(error.raw_os_error(), Some(ERROR_BROKEN_PIPE as i32));
    }
}
