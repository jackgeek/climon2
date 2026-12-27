//! The wait for one line typed on the console on Windows (#1435): a console
//! that is not raw gives a line only to a read that waits for it, so a
//! thread reads it and signals an event the caller's wait watches.
use crate::{notifier::Notifier, waiting::Watch};
use std::{
    fs::File,
    io::{self, Cursor, Read},
    sync::{
        Arc,
        mpsc::{self, Receiver, TryRecvError},
    },
    thread,
};

/// One line of the console, read by a thread that ends with it.
pub(in crate::terminal) struct LineInput {
    line: Receiver<Vec<u8>>,
    /// The line, once it came: empty when the console hung up.
    came: Option<Cursor<Vec<u8>>>,
    /// Signalled once the line came.
    typed: Arc<Notifier>,
}

impl LineInput {
    /// Starts the thread. It reads stdin, which gives a console's line as
    /// UTF-8, reads on after a Ctrl+C, and reads a Ctrl+Z as its end.
    pub(in crate::terminal) fn new(_input: File) -> io::Result<Self> {
        let typed = Arc::new(Notifier::new()?);
        let (send, line) = mpsc::channel();
        let signal = typed.clone();
        thread::spawn(move || {
            let mut text = String::new();
            // A console that fails has hung up: it gives an empty line.
            let _ = io::stdin().read_line(&mut text);
            // Nobody may wait for it any more.
            let _ = send.send(text.into_bytes());
            signal.set(true);
        });
        Ok(Self {
            line,
            came: None,
            typed,
        })
    }

    pub(in crate::terminal) fn watch_input(&self) -> Watch<'_> {
        self.typed.watch()
    }
}

impl Read for LineInput {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        if self.came.is_none() {
            let line = match self.line.try_recv() {
                Err(TryRecvError::Empty) => return Err(io::ErrorKind::WouldBlock.into()),
                came => came.unwrap_or_default(),
            };
            self.came = Some(Cursor::new(line));
        }
        self.came.as_mut().map_or(Ok(0), |line| line.read(bytes))
    }
}
