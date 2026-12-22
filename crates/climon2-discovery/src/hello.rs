//! The frozen hello probe (ADR 0001): nonblocking I/O under one absolute deadline.
use crate::Clock;
use climon2_core::{
    hello::HelloExtensions,
    metadata::SessionMetadata,
    protocol::{HelloReply, HelloRequest, PROTOCOL_VERSION, read_frame, write_frame},
};
use climon2_platform::{connection, runtime::SocketStream};
use std::{
    io::{self, Read, Write},
    time::Duration,
};

/// When a probe's hello must be over, on the clock it is read on.
#[derive(Clone, Copy)]
pub(crate) struct Deadline<'a> {
    pub(crate) at: Duration,
    pub(crate) clock: &'a dyn Clock,
}

impl Deadline<'_> {
    /// The time left, or the probe's timeout once none is.
    fn remaining(&self) -> io::Result<Duration> {
        let now = self.clock.now();
        let left = self.at.saturating_sub(now);
        if left.is_zero() {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "session probe timed out",
            ));
        }
        self.clock.kept(now);
        Ok(left)
    }
}

struct DeadlineStream<'a> {
    stream: SocketStream,
    deadline: Deadline<'a>,
}

impl DeadlineStream<'_> {
    fn remaining(&self) -> io::Result<Duration> {
        self.deadline.remaining()
    }

    /// Waits until the stream is ready for `interest`, or for as long as the
    /// clock allows a look. A look that found nothing ready is no failure:
    /// whether the deadline has passed is the clock's to say, when the
    /// caller reads it again.
    fn wait_for(&self, interest: connection::Interest) -> io::Result<()> {
        let look = self.deadline.clock.look(self.remaining()?);
        match connection::wait(&self.stream, interest, look) {
            Err(error) if error.kind() == io::ErrorKind::TimedOut => Ok(()),
            waited => waited,
        }
    }

    fn transfer(
        &mut self,
        interest: connection::Interest,
        mut operation: impl FnMut(&mut SocketStream) -> io::Result<usize>,
    ) -> io::Result<usize> {
        loop {
            self.remaining()?;
            let result = operation(&mut self.stream);
            if !would_block(&result) {
                return result;
            }
            self.wait_for(interest)?;
        }
    }
}

fn would_block(result: &io::Result<usize>) -> bool {
    result
        .as_ref()
        .is_err_and(|error| error.kind() == io::ErrorKind::WouldBlock)
}

impl Read for DeadlineStream<'_> {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        self.transfer(connection::Interest::Read, |stream| stream.read(bytes))
    }
}

impl Write for DeadlineStream<'_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.transfer(connection::Interest::Write, |stream| stream.write(bytes))
    }
    fn flush(&mut self) -> io::Result<()> {
        self.stream.flush()
    }
}

/// `Ok(None)` when something answered, but not as this session.
pub(crate) fn hello(
    stream: SocketStream,
    deadline: Deadline<'_>,
    metadata: &SessionMetadata,
) -> io::Result<Option<HelloExtensions>> {
    let (reply, extensions) = exchange_hello(stream, deadline)?;
    Ok(reply
        .is_live_session(&metadata.session_id)
        .then_some(extensions))
}

/// Nonblocking I/O under one absolute deadline; never socket timeouts (Darwin EINVAL after FIN).
fn exchange_hello(
    stream: SocketStream,
    deadline: Deadline<'_>,
) -> io::Result<(HelloReply, HelloExtensions)> {
    stream.set_nonblocking(true)?;
    let mut stream = DeadlineStream { stream, deadline };
    send_hello(&mut stream)?;
    receive_hello(&mut stream)
}

fn send_hello(stream: &mut DeadlineStream) -> io::Result<()> {
    let hello = HelloRequest {
        protocol: PROTOCOL_VERSION,
    };
    write_frame(stream, &hello.to_frame()?)
}

fn receive_hello(stream: &mut DeadlineStream) -> io::Result<(HelloReply, HelloExtensions)> {
    let frame = read_frame(stream)?;
    let extensions = HelloExtensions::from_body(frame.body());
    Ok((HelloReply::from_frame(&frame)?, extensions))
}
