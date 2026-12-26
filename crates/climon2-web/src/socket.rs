//! The WebSocket a web view keeps (web view protocol, Framing). Whether a
//! request is an upgrade, and every frame after it, is `tungstenite`'s
//! work (ADR 0024): nothing here reads a header's grammar or a frame.
//!
//! A socket never waits: it reads what has arrived and writes what the
//! browser takes, and keeps the rest for the next turn. No message in
//! either direction is larger than [`MESSAGE_MOST`] bytes. A larger one
//! from the browser is known at its start and is never held: the socket
//! says that it is [`Heard::TooLong`], and from then on takes what the
//! browser sends without keeping or reading any of it. A larger one for
//! the browser is not written. The WebSocket's own compression is never
//! agreed.
//!
//! A read takes more from the connection than the one message it gives,
//! up to [`BUFFER_BYTES`], and the rest is held here. The connection then
//! has nothing to read though a message waits, so whoever waits for the
//! connection asks [`Socket::may_hold_more`] first.
use std::{
    io::{self, Read},
    net::{Shutdown, TcpStream},
};
use tungstenite::{
    Error, Message,
    handshake::server::create_response,
    http::{Request, Version},
    protocol::{CloseFrame, Role, WebSocketConfig, WebSocketContext, frame::coding::CloseCode},
};

/// The most bytes of one message (resolution #1143, item 4).
pub(crate) const MESSAGE_MOST: usize = 65_536;

/// The bytes read from a browser at once. One message and this much more
/// are the most kept for a browser that does not take what is written to
/// it.
pub(crate) const BUFFER_BYTES: usize = 4096;

/// The headers that make a request a WebSocket upgrade. A request has
/// each exactly once.
pub(crate) const UPGRADE_HEADERS: [&str; 4] = [
    "Connection",
    "Upgrade",
    "Sec-WebSocket-Version",
    "Sec-WebSocket-Key",
];

/// Close codes of the web view protocol.
pub(crate) mod close {
    /// The page is of another build: it reloads itself.
    pub(crate) const RELOAD: u16 = 4000;
    /// The web monitor restarts in place for an upgrade, and is there
    /// again at once.
    pub(crate) const RESTARTING: u16 = 4001;
    /// The web monitor stopped.
    pub(crate) const STOPPED: u16 = 4002;
    /// The browser is not paired, or did not prove that it is.
    pub(crate) const NOT_PAIRED: u16 = 4003;
    /// The public address the web view came by is not served any more.
    pub(crate) const WITHDRAWN: u16 = 4004;
    /// There are too many web views: this one gave way to one that its user
    /// opened, or its page connected by itself and found no place.
    pub(crate) const DISPLACED: u16 = 4005;
    /// The monitor's memory has no room for this web view.
    pub(crate) const NO_ROOM: u16 = 4006;
    /// The web view sent what the protocol does not allow, or not then.
    pub(crate) const VIOLATION: u16 = 4007;
}

/// The `Sec-WebSocket-Accept` that answers a `GET` of HTTP/1.`minor` whose
/// [`UPGRADE_HEADERS`] have the values `values`, in that order. None when
/// it is no WebSocket upgrade.
pub(crate) fn accept(minor: u8, values: [&[u8]; 4]) -> Option<String> {
    let response = create_response(&upgrade(minor, values)?).ok()?;
    let accept = response.headers().get("Sec-WebSocket-Accept")?;
    Some(accept.to_str().ok()?.to_owned())
}

/// The request [`accept`] describes, as `tungstenite` judges one. None
/// when a value cannot be a header's.
fn upgrade(minor: u8, values: [&[u8]; 4]) -> Option<Request<()>> {
    let version = if minor == 0 {
        Version::HTTP_10
    } else {
        Version::HTTP_11
    };
    let mut request = Request::builder().method("GET").version(version);
    for (name, value) in UPGRADE_HEADERS.into_iter().zip(values) {
        request = request.header(name, value);
    }
    request.body(()).ok()
}

/// What one read of a socket came to.
#[derive(Debug, Eq, PartialEq)]
pub(crate) enum Heard {
    /// A text message.
    Said(String),
    /// A binary message.
    Bytes(Vec<u8>),
    /// A frame that is no message: there may be more to read at once.
    Quiet,
    /// Nothing more for now.
    Nothing,
    /// A message of more than [`MESSAGE_MOST`] bytes began. None of it
    /// is kept, and nothing the browser sends from now on is read as a
    /// message.
    TooLong,
    /// The connection is over: the browser closed it or left, it failed,
    /// or what it sent is no WebSocket.
    Over,
}

/// One WebSocket, after its upgrade was answered.
pub(crate) struct Socket {
    context: WebSocketContext,
    /// Whether something waits to be written that the browser has not
    /// taken yet.
    unsent: bool,
    /// Whether the last read gave something, so that more may be held
    /// that was read from the connection with it.
    more: bool,
    /// Whether a message that was too long began, after which nothing
    /// the browser sends is read as a message.
    deaf: bool,
}

/// A socket holds nothing that is worth showing.
impl std::fmt::Debug for Socket {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "Socket(unsent: {})", self.unsent)
    }
}

impl Socket {
    /// The socket of a connection whose upgrade was answered, when
    /// `early` came from the browser after its request.
    pub(crate) fn after(early: Vec<u8>) -> Self {
        let config = WebSocketConfig::default()
            .max_message_size(Some(MESSAGE_MOST))
            .max_frame_size(Some(MESSAGE_MOST))
            .read_buffer_size(BUFFER_BYTES)
            // Each message is written as soon as the browser takes it.
            .write_buffer_size(usize::MIN)
            .max_write_buffer_size(MESSAGE_MOST + BUFFER_BYTES);
        let context = WebSocketContext::from_partially_read(early, Role::Server, Some(config));
        Self {
            context,
            unsent: false,
            more: false,
            deaf: false,
        }
    }

    /// Whether something waits to be written.
    pub(crate) fn unsent(&self) -> bool {
        self.unsent
    }

    /// Whether a message may be held that was read from the connection
    /// already: the last [`Self::hear`] gave something. Only another
    /// `hear` finds out, and the connection itself may stay silent.
    pub(crate) fn may_hold_more(&self) -> bool {
        self.more
    }

    /// What a write came to: false when the connection is over. A write
    /// that the browser does not take yet is kept.
    fn wrote(&mut self, written: Result<(), Error>) -> bool {
        match written {
            Ok(()) => self.unsent = false,
            Err(Error::Io(error)) if error.kind() == io::ErrorKind::WouldBlock => {
                self.unsent = true;
            }
            Err(_) => return false,
        }
        true
    }

    /// Writes what waits to be written, as far as the browser takes it.
    /// False when the connection is over.
    ///
    /// A socket that reads no message any more cannot read the browser's
    /// answer to its close either. Once all is written it ends its side
    /// of the connection, so that the browser has the close and ends its
    /// own.
    pub(crate) fn flush(&mut self, mut stream: &TcpStream) -> bool {
        let flushed = self.context.flush(&mut stream);
        let there = self.wrote(flushed);
        if self.deaf && !self.unsent {
            // A side that is ended already stays so.
            let _ = stream.shutdown(Shutdown::Write);
        }
        there
    }

    /// Sends the text message `text`. False when the connection is over,
    /// and for a text of more than [`MESSAGE_MOST`] bytes, of which
    /// nothing is written.
    pub(crate) fn say(&mut self, mut stream: &TcpStream, text: String) -> bool {
        if text.len() > MESSAGE_MOST {
            return false;
        }
        let written = self.context.write(&mut stream, Message::text(text));
        self.wrote(written) && self.flush(stream)
    }

    /// Sends the binary message `bytes`. False when the connection is
    /// over, and for more than [`MESSAGE_MOST`] bytes, of which nothing is
    /// written.
    pub(crate) fn send(&mut self, mut stream: &TcpStream, bytes: Vec<u8>) -> bool {
        if bytes.len() > MESSAGE_MOST {
            return false;
        }
        // A write is flushed as far as the browser takes it (see `after`).
        let written = self.context.write(&mut stream, Message::binary(bytes));
        self.wrote(written)
    }

    /// Closes the socket with `code` and no reason text. False when the
    /// connection is over before the close could be written.
    pub(crate) fn close(&mut self, mut stream: &TcpStream, code: u16) -> bool {
        let frame = CloseFrame {
            code: CloseCode::from(code),
            reason: "".into(),
        };
        let closed = self.context.close(&mut stream, Some(frame));
        self.wrote(closed)
    }

    /// Reads once, without waiting.
    pub(crate) fn hear(&mut self, mut stream: &TcpStream) -> Heard {
        if self.deaf {
            return dropped(stream);
        }
        let heard = Heard::read(self.context.read(&mut stream));
        self.deaf = heard == Heard::TooLong;
        self.more = heard.may_be_followed();
        heard
    }
}

/// Takes what has arrived on `stream`, [`BUFFER_BYTES`] at most, and
/// keeps none of it: the browser sent it after a message that was too
/// long, or as the rest of that message.
fn dropped(mut stream: &TcpStream) -> Heard {
    let mut taken = [u8::default(); BUFFER_BYTES];
    match stream.read(&mut taken) {
        Ok(read) if read > 0 => Heard::Quiet,
        Err(error) if error.kind() == io::ErrorKind::WouldBlock => Heard::Nothing,
        _ => Heard::Over,
    }
}

impl Heard {
    /// Whether the read that gave this may have left more behind it,
    /// held by the socket.
    fn may_be_followed(&self) -> bool {
        matches!(self, Self::Said(_) | Self::Bytes(_) | Self::Quiet)
    }

    /// What one read of a socket that still reads messages came to.
    fn read(read: Result<Message, Error>) -> Self {
        match read {
            Ok(message) => Self::of(message),
            Err(Error::Io(error)) if error.kind() == io::ErrorKind::WouldBlock => Self::Nothing,
            Err(Error::Capacity(_)) => Self::TooLong,
            Err(_) => Self::Over,
        }
    }

    /// What the frame or message `message` is to a socket's reader.
    fn of(message: Message) -> Self {
        match message {
            Message::Text(text) => Self::Said(text.as_str().to_owned()),
            Message::Binary(bytes) => Self::Bytes(bytes.to_vec()),
            Message::Ping(_) | Message::Pong(_) | Message::Frame(_) => Self::Quiet,
            Message::Close(_) => Self::Over,
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use climon2_test_term::give_up;
    use socket2::SockRef;
    use std::{
        io::{Read, Write},
        mem,
        net::TcpListener,
    };
    use tungstenite::{
        WebSocket,
        protocol::frame::{
            Frame,
            coding::{Data, OpCode},
        },
    };

    /// The key of RFC 6455's own example of an upgrade, and what the RFC
    /// says answers it.
    pub(crate) const KEY: &str = "dGhlIHNhbXBsZSBub25jZQ==";
    pub(crate) const ACCEPT: &str = "s3pPLMBiTxaQ9kYGzzhZRbK+xOo=";

    /// The upgrade request of the page at `host` that states `build`.
    pub(crate) fn upgrade(host: &str, build: &str) -> String {
        format!(
            "GET /socket?build={build} HTTP/1.1\r\nHost: {host}\r\nOrigin: http://{host}\r\n\
             Upgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {KEY}\r\n\
             Sec-WebSocket-Version: 13\r\n\r\n"
        )
    }

    /// A browser's end of a connection and the web monitor's, which never
    /// waits. Both have small buffers, so that a test can fill them.
    pub(crate) fn connected() -> (TcpStream, TcpStream) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let browser = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        give_up::limit_tcp_reads(&browser);
        SockRef::from(&browser)
            .set_recv_buffer_size(BUFFER_BYTES)
            .unwrap();
        let (monitor, _) = listener.accept().unwrap();
        SockRef::from(&monitor)
            .set_send_buffer_size(BUFFER_BYTES)
            .unwrap();
        monitor.set_nonblocking(true).unwrap();
        (browser, monitor)
    }

    /// Gives `browser`, one end of [`connected`], room for whole messages. A
    /// test that reads large ones and fills nothing uses it: through the
    /// small buffer the system passes a few kilobytes on, five times a
    /// second.
    pub(crate) fn roomy(browser: &TcpStream) {
        SockRef::from(browser)
            .set_recv_buffer_size(1 << 20)
            .unwrap();
    }

    /// The browser's side of the socket on `stream`, as `tungstenite`
    /// speaks it.
    pub(crate) fn browser(stream: TcpStream) -> WebSocket<TcpStream> {
        WebSocket::from_raw_socket(stream, Role::Client, None)
    }

    /// Something to write frames into.
    struct Written(Vec<u8>);

    impl Read for Written {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            Err(io::ErrorKind::WouldBlock.into())
        }
    }

    impl Write for Written {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.0.extend_from_slice(bytes);
            Ok(bytes.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    /// The bytes of `messages` as a browser frames them.
    pub(crate) fn framed(messages: Vec<Message>) -> Vec<u8> {
        let mut browser = WebSocket::from_raw_socket(Written(Vec::new()), Role::Client, None);
        for message in messages {
            browser.send(message).unwrap();
        }
        mem::take(&mut browser.get_mut().0)
    }
    /// What the web monitor's side hears once something has arrived.
    pub(crate) fn heard(socket: &mut Socket, stream: &TcpStream) -> Heard {
        give_up::wait_for("something to hear", || {
            Some(socket.hear(stream)).filter(|heard| *heard != Heard::Nothing)
        })
    }

    /// Everything the web monitor's side wrote until it ended its side or
    /// the connection, as bytes.
    pub(crate) fn rest(mut browser: &TcpStream) -> Vec<u8> {
        let mut rest = Vec::new();
        match browser.read_to_end(&mut rest) {
            Err(error) if error.kind() != io::ErrorKind::ConnectionReset => panic!("{error}"),
            _ => rest,
        }
    }

    /// The frame that closes a socket with `code` and no reason, as a
    /// server writes it (RFC 6455, section 5.5.1).
    pub(crate) fn closing(code: u16) -> Vec<u8> {
        let code = code.to_be_bytes();
        vec![0x88, 2, code[0], code[1]]
    }

    fn values(key: &str) -> [&[u8]; 4] {
        [b"Upgrade", b"websocket", b"13", key.as_bytes()]
    }

    /// The answer to an upgrade is the one RFC 6455 works out for its
    /// example key, and what is no upgrade has none.
    #[test]
    fn an_upgrade_is_answered_as_the_rfc_works_it_out() {
        assert_eq!(accept(1, values(KEY)).as_deref(), Some(ACCEPT));
        assert_eq!(accept(0, values(KEY)), None, "HTTP/1.0");
        assert_eq!(accept(1, values("c2hvcnQ=")), None, "a short key");
        assert_eq!(accept(1, values("line\nbreak")), None, "no header value");
        let mut other = values(KEY);
        other[1] = b"h2c";
        assert_eq!(accept(1, other), None);
        assert_eq!(
            UPGRADE_HEADERS,
            [
                "Connection",
                "Upgrade",
                "Sec-WebSocket-Version",
                "Sec-WebSocket-Key"
            ]
        );
    }

    /// A text message is heard as its text, a binary one as its bytes, and
    /// a ping as nothing to act on, which is answered when the socket is
    /// next written. What came with the upgrade request is heard first.
    #[test]
    fn messages_are_heard_in_the_order_they_were_sent() {
        let (stream, monitor) = connected();
        let early = framed(vec![Message::text("early")]);
        let mut socket = Socket::after(early);
        assert_eq!(format!("{socket:?}"), "Socket(unsent: false)");
        let mut browser = browser(stream);
        browser
            .send(Message::text("{\"type\":\"sign_in\"}"))
            .unwrap();
        browser.send(Message::binary(vec![1, 2, 3])).unwrap();
        browser.send(Message::Ping(vec![7].into())).unwrap();
        browser.send(Message::Pong(vec![8].into())).unwrap();
        browser.send(Message::text("")).unwrap();
        let said = |text: &str| Heard::Said(text.to_owned());
        assert_eq!(socket.hear(&monitor), said("early"));
        assert_eq!(heard(&mut socket, &monitor), said("{\"type\":\"sign_in\"}"));
        assert_eq!(heard(&mut socket, &monitor), Heard::Bytes(vec![1, 2, 3]));
        assert!(socket.may_hold_more(), "after a binary message too");
        assert_eq!(heard(&mut socket, &monitor), Heard::Quiet);
        assert_eq!(heard(&mut socket, &monitor), Heard::Quiet);
        assert_eq!(heard(&mut socket, &monitor), said(""));
        assert_eq!(socket.hear(&monitor), Heard::Nothing);
        assert!(socket.flush(&monitor));
        assert_eq!(browser.read().unwrap(), Message::Pong(vec![7].into()));
    }

    /// What the web monitor says arrives as one text message, and its
    /// close as the code alone, with no reason text.
    #[test]
    fn what_is_said_arrives_and_a_close_carries_its_code_alone() {
        let (stream, monitor) = connected();
        let mut socket = Socket::after(Vec::new());
        assert!(socket.say(&monitor, "{\"type\":\"challenge\"}".to_owned()));
        assert!(!socket.unsent());
        assert!(socket.close(&monitor, close::NOT_PAIRED));
        assert!(!socket.unsent());
        monitor.shutdown(std::net::Shutdown::Write).unwrap();
        let text = b"{\"type\":\"challenge\"}";
        let expected = [&[0x81, text.len() as u8][..], text, &closing(4003)].concat();
        assert_eq!(rest(&stream), expected);
        assert_eq!((close::RELOAD, close::NOT_PAIRED), (4000, 4003));
        assert_eq!(close::VIOLATION, 4007);
    }

    /// A message of 65,536 bytes is heard. What is no frame of a
    /// browser's ends the connection, as does a browser that closes its
    /// socket or leaves.
    #[test]
    fn a_message_of_65_536_bytes_is_heard_and_no_websocket_ends_the_connection() {
        let most = "a".repeat(MESSAGE_MOST);
        let cases: [(Vec<u8>, bool); 4] = [
            (framed(vec![Message::text(most.clone())]), true),
            // A frame without the mask every browser's frame has.
            (vec![0x81, 2, b'h', b'i'], false),
            (framed(vec![Message::Close(None)]), false),
            (Vec::new(), false),
        ];
        for (sent, whole) in cases {
            let (mut stream, monitor) = connected();
            let mut socket = Socket::after(Vec::new());
            // The browser sends everything and leaves. A web monitor that
            // stops reading takes no more, which fails the write.
            let sending = std::thread::spawn(move || {
                let _ = stream.write_all(&sent);
            });
            let heard = heard(&mut socket, &monitor);
            assert_eq!(heard == Heard::Said(most.clone()), whole);
            assert_eq!(heard == Heard::Over, !whole);
            drop(monitor);
            sending.join().unwrap();
        }
    }

    /// The start of a browser's frame that says it holds `length` bytes,
    /// up to where those begin: `first` is its first byte.
    fn head(first: u8, length: u64) -> Vec<u8> {
        [&[first, 0xff][..], &length.to_be_bytes(), &[0; 4]].concat()
    }

    /// WMSG-02 (W4): a message of one byte more than 65,536 is too long,
    /// in one frame or in several, text or binary, and so is one that
    /// says it is as long as a length can say. It is known at the frame's
    /// start: nothing of the message is waited for. From then on nothing
    /// the browser sends is read as a message, the oversized message's
    /// own frames least of all, and what it sends is taken and dropped
    /// until it leaves. The close still reaches it, and after the close
    /// the web monitor's side of the connection ends.
    #[test]
    fn wmsg_02_a_message_over_65_536_bytes_is_too_long_and_nothing_after_it_is_read() {
        let over = MESSAGE_MOST as u64 + 1;
        let half = "a".repeat(MESSAGE_MOST / 2);
        let parts = [
            Message::Frame(Frame::message(
                half.clone(),
                OpCode::Data(Data::Text),
                false,
            )),
            Message::Frame(Frame::message(half, OpCode::Data(Data::Continue), false)),
            Message::Frame(Frame::message("a", OpCode::Data(Data::Continue), true)),
        ];
        let starts = [
            head(0x81, over),
            head(0x82, over),
            head(0x81, u64::MAX >> 1),
            framed(parts.to_vec()),
        ];
        for start in starts {
            let (mut stream, monitor) = connected();
            let mut socket = Socket::after(Vec::new());
            stream.write_all(&start).unwrap();
            assert_eq!(heard(&mut socket, &monitor), Heard::TooLong);
            assert!(!socket.may_hold_more());
            assert_eq!(socket.hear(&monitor), Heard::Nothing);
            // The rest of it, one byte first, and a whole message.
            stream.write_all(b"a").unwrap();
            assert_eq!(heard(&mut socket, &monitor), Heard::Quiet);
            assert_eq!(socket.hear(&monitor), Heard::Nothing);
            let more = [vec![b'a'; 100], framed(vec![Message::text("{}")])].concat();
            stream.write_all(&more).unwrap();
            assert_eq!(heard(&mut socket, &monitor), Heard::Quiet);
            assert!(!socket.may_hold_more());
            assert_eq!(socket.hear(&monitor), Heard::Nothing);
            assert!(socket.close(&monitor, close::VIOLATION));
            assert!(socket.flush(&monitor));
            // The close, and then the end of the web monitor's side.
            assert_eq!(rest(&stream), closing(4007));
            drop(stream);
            assert_eq!(heard(&mut socket, &monitor), Heard::Over);
        }
    }

    /// A socket that has read nothing yet says that it holds nothing more,
    /// and one that just gave a message says that it may.
    #[test]
    fn a_socket_that_has_read_nothing_holds_nothing_more() {
        let (_stream, monitor) = connected();
        let mut socket = Socket::after(framed(vec![Message::text("early")]));
        assert!(!socket.may_hold_more());
        assert_eq!(socket.hear(&monitor), Heard::Said("early".to_owned()));
        assert!(socket.may_hold_more());
        assert_eq!(socket.hear(&monitor), Heard::Nothing);
        assert!(!socket.may_hold_more());
    }

    /// One message and a read's worth more are the most kept for a browser
    /// that takes nothing: the message that would make it more is not
    /// kept, and the connection is over. How much the connection's own
    /// buffers take differs between systems, and is far less than the 16
    /// messages tried here.
    #[test]
    fn no_more_than_a_message_is_kept_for_a_browser_that_takes_nothing() {
        let (_stream, monitor) = connected();
        let mut socket = Socket::after(Vec::new());
        let mut said = (0..16).map(|_| socket.say(&monitor, "a".repeat(MESSAGE_MOST)));
        assert_eq!(said.next(), Some(true));
        assert!(said.any(|kept| !kept), "every message was kept");
        assert!(socket.unsent());
    }

    /// A socket that hears ends its side of no connection by being
    /// written to: only one that reads no message any more does.
    #[test]
    fn a_socket_that_still_hears_does_not_end_its_side() {
        let (stream, monitor) = connected();
        let mut socket = Socket::after(Vec::new());
        assert!(socket.say(&monitor, "one".to_owned()));
        assert!(socket.flush(&monitor));
        assert!(socket.say(&monitor, "two".to_owned()));
        let mut browser = browser(stream);
        assert_eq!(browser.read().unwrap(), Message::text("one"));
        assert_eq!(browser.read().unwrap(), Message::text("two"));
    }

    /// A binary message is written when it is sent, with nothing more
    /// asked of the socket: a browser has it though the web monitor says
    /// nothing after it.
    #[test]
    fn a_binary_message_is_written_when_it_is_sent() {
        let (stream, monitor) = connected();
        let mut socket = Socket::after(Vec::new());
        assert!(socket.send(&monitor, vec![1, 2, 3]));
        assert!(!socket.unsent());
        monitor.shutdown(Shutdown::Write).unwrap();
        // A binary frame of three bytes, whole and unmasked.
        assert_eq!(rest(&stream), [0x82, 3, 1, 2, 3]);
    }

    /// WMSG-02 (W4): the web monitor sends a binary message of 65,536
    /// bytes, as one binary message with exactly those bytes, and none of
    /// one byte more. Nothing of that one is written, and the connection
    /// is over. One that the browser does not take yet is kept.
    #[test]
    fn wmsg_02_bytes_are_sent_as_one_binary_message_of_65_536_bytes_at_most() {
        let (stream, monitor) = connected();
        let mut socket = Socket::after(Vec::new());
        let reading = std::thread::spawn(move || {
            let mut browser = browser(stream);
            let read = [browser.read().unwrap(), browser.read().unwrap()];
            (read, rest(browser.get_ref()))
        });
        assert!(socket.send(&monitor, vec![0x1b, b'[', b'm', 0xff]));
        assert!(!socket.unsent());
        let most: Vec<u8> = (0..MESSAGE_MOST).map(|byte| byte as u8).collect();
        assert!(socket.send(&monitor, most.clone()));
        give_up::wait_for("all of it to be written", || {
            assert!(socket.flush(&monitor));
            (!socket.unsent()).then_some(())
        });
        assert!(!socket.send(&monitor, [&most[..], &[0]].concat()));
        assert!(!socket.unsent());
        drop(monitor);
        let (read, rest) = reading.join().unwrap();
        let sent = [vec![0x1b, b'[', b'm', 0xff], most];
        assert_eq!(read, sent.map(Message::binary));
        assert_eq!(rest, b"");

        let (stream, monitor) = connected();
        let mut socket = Socket::after(Vec::new());
        drop(stream);
        give_up::wait_for("the write to fail", || {
            (!socket.send(&monitor, vec![7; MESSAGE_MOST])).then_some(())
        });
    }

    /// WMSG-02 (W4): the web monitor sends a message of 65,536 bytes and
    /// none of one byte more. Nothing of that one is written, and the
    /// connection is over.
    #[test]
    fn wmsg_02_no_message_over_65_536_bytes_is_sent() {
        let (stream, monitor) = connected();
        let mut socket = Socket::after(Vec::new());
        let reading = std::thread::spawn(move || {
            let mut browser = browser(stream);
            let first = browser.read().unwrap();
            (first, rest(browser.get_ref()))
        });
        let most = "é".repeat(MESSAGE_MOST / 2);
        assert_eq!(most.len(), MESSAGE_MOST);
        assert!(socket.say(&monitor, most.clone()));
        give_up::wait_for("all of it to be written", || {
            assert!(socket.flush(&monitor));
            (!socket.unsent()).then_some(())
        });
        assert!(!socket.say(&monitor, format!("{most}a")));
        assert!(!socket.unsent());
        drop(monitor);
        let (first, rest) = reading.join().unwrap();
        assert_eq!(first, Message::text(most));
        assert_eq!(rest, b"");
        assert_eq!(MESSAGE_MOST, 65_536);
    }

    /// What a browser does not take is kept and written when it takes
    /// more, in order. A socket whose browser is gone is over.
    #[test]
    fn what_a_browser_does_not_take_yet_is_kept() {
        let (stream, monitor) = connected();
        let mut socket = Socket::after(Vec::new());
        let large = "a".repeat(MESSAGE_MOST);
        assert!(socket.say(&monitor, large.clone()));
        assert!(socket.unsent(), "the buffers hold less than the message");
        assert!(socket.close(&monitor, close::NOT_PAIRED));
        assert!(socket.unsent());
        let reading = std::thread::spawn(move || {
            let mut browser = browser(stream);
            let message = browser.read().unwrap();
            let closed = browser.read().unwrap();
            (message, closed)
        });
        give_up::wait_for("all of it to be written", || {
            assert!(socket.flush(&monitor));
            (!socket.unsent()).then_some(())
        });
        let (message, closed) = reading.join().unwrap();
        assert_eq!(message, Message::text(large));
        let Message::Close(Some(frame)) = closed else {
            panic!("{closed:?}");
        };
        assert_eq!((u16::from(frame.code), frame.reason.as_str()), (4003, ""));

        let (stream, monitor) = connected();
        let mut socket = Socket::after(Vec::new());
        drop(stream);
        give_up::wait_for("the write to fail", || {
            (!socket.say(&monitor, "a".repeat(MESSAGE_MOST))).then_some(())
        });
        assert!(!socket.close(&monitor, close::RELOAD) || !socket.flush(&monitor));
    }
}
