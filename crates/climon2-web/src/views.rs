//! The connections of web views: each a socket on which a paired browser
//! signed in ([`crate::visitors`]). They are no visitors' any more: they
//! do not count among the visitors, and no visitor takes one's place.
//!
//! So far a web view's connection is only kept. What it sends is read, so
//! that a browser that closes its socket or leaves is let go, and is not
//! acted on: `hello`, the state messages, the heartbeat and the time a web
//! view has to say `hello` come with
//! [#1337](https://github.com/jackgeek/climon2/issues/1337), which takes a
//! connection over from here with the paired browser it signed in as, the
//! address it signed in at and the time it was accepted.
use crate::{socket::Heard, visitors::Signed};
use climon2_platform::waiting::{Interest, Watch};

/// The most messages read from one web view before the others get their
/// turn.
const TURN_MESSAGES: usize = 16;

/// Every web view's connection, in the order they signed in.
#[derive(Debug, Default)]
pub(crate) struct Views {
    views: Vec<Signed>,
}

/// Reads what `view` sent, a turn's worth at most, and writes what waits
/// to be written to it. False when its connection is over.
fn attended(view: &mut Signed) -> bool {
    let Signed { stream, socket, .. } = view;
    let mut heard = (0..TURN_MESSAGES).map(|_| socket.hear(stream));
    let last = heard.find(|heard| matches!(heard, Heard::Nothing | Heard::Over));
    last != Some(Heard::Over) && socket.flush(stream)
}

/// What `view` is waited on for: what it sends, and room while something
/// waits to be written to it.
fn interest(view: &Signed) -> Interest {
    if view.socket.unsent() {
        Interest::ReadWrite
    } else {
        Interest::Read
    }
}

impl Views {
    /// Takes the connections that just signed in.
    pub(crate) fn admit(&mut self, signed: Vec<Signed>) {
        self.views.extend(signed);
    }

    /// A wait slot for each web view, in order: for what it sends, and
    /// for room to write what waits to be written to it.
    pub(crate) fn watches(&self) -> impl Iterator<Item = Watch<'_>> {
        self.views
            .iter()
            .map(|view| Watch::new(&view.stream, interest(view)))
    }

    /// For each web view, in the order of [`Self::watches`]: whether it
    /// is to be attended to without waiting for its connection, because
    /// its socket may hold a message that was read already.
    pub(crate) fn held(&self) -> impl Iterator<Item = bool> {
        self.views.iter().map(|view| view.socket.may_hold_more())
    }

    /// Attends to each web view whose slot of `ready`, in the order of
    /// [`Self::watches`], says so, and lets go of those whose connections
    /// are over.
    pub(crate) fn attend(&mut self, ready: &[bool]) {
        let mut ready = ready.iter().copied();
        self.views
            .retain_mut(|view| !ready.next().unwrap_or(false) || attended(view));
    }

    /// How many web views are connected.
    pub(crate) fn len(&self) -> usize {
        self.views.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        signin::tests::{HERE, paired_at},
        socket::{
            Socket,
            tests::{connected, framed, rest},
        },
    };
    use climon2_test_term::give_up;
    use std::{
        io::{Read, Write},
        net::TcpStream,
        time::Duration,
    };
    use tungstenite::Message;

    /// A web view's connection that just signed in, and its browser's end.
    fn signed() -> (TcpStream, Signed) {
        let (browser, stream) = connected();
        let signed = Signed {
            stream,
            socket: Socket::after(Vec::new()),
            browser: paired_at(HERE, "Phone"),
            since: Duration::from_secs(50),
        };
        (browser, signed)
    }

    /// Attends to every web view once what `sent` has arrived.
    fn attend(views: &mut Views) {
        let ready = vec![true; views.len()];
        views.attend(&ready);
    }

    /// Whether the web view at `index` has something to read.
    fn arrived(views: &Views, index: usize) -> bool {
        let mut watches: Vec<_> = views.watches().collect();
        let waited = climon2_platform::waiting::wait(&mut watches, Duration::ZERO);
        waited.is_ok() && watches[index].ready()
    }

    /// A web view's connection is kept: what it sends is read and nothing
    /// is said back, and a ping of the socket is answered. It is watched
    /// for what it sends, and for room only while something waits to be
    /// written.
    #[test]
    fn a_web_views_connection_is_kept_and_what_it_sends_is_read() {
        let (mut browser, view) = signed();
        let mut views = Views::default();
        assert_eq!(views.len(), 0);
        views.admit(vec![view]);
        assert_eq!(views.len(), 1);
        let sent = framed(vec![
            Message::text("{\"type\":\"hello\"}"),
            Message::Ping(b"there?".to_vec().into()),
        ]);
        browser.write_all(&sent).unwrap();
        give_up::wait_for("the messages to arrive", || {
            arrived(&views, 0).then_some(())
        });
        attend(&mut views);
        assert_eq!(views.len(), 1);
        assert!(matches!(interest(&views.views[0]), Interest::Read));
        // The pong, and nothing before it.
        let mut pong = [0; 8];
        browser.read_exact(&mut pong).unwrap();
        assert_eq!(pong, *b"\x8a\x06there?");
        // One that does not take what is written to it is watched for
        // room as well.
        let (_slow, mut slow_view) = signed();
        assert!(slow_view.socket.say(&slow_view.stream, "a".repeat(65_536)));
        assert!(matches!(interest(&slow_view), Interest::ReadWrite));
        // A web view that is not ready is not read.
        views.attend(&[false]);
        assert_eq!(views.len(), 1);
    }

    /// A web view that closes its socket, or whose connection ends, is
    /// let go, and the others stay in their order.
    #[test]
    fn a_web_view_that_leaves_is_let_go() {
        let (first, one) = signed();
        let (mut second, two) = signed();
        let (third, three) = signed();
        let mut views = Views::default();
        views.admit(vec![one, two]);
        views.admit(vec![three]);
        assert_eq!(views.len(), 3);
        second
            .write_all(&framed(vec![Message::Close(None)]))
            .unwrap();
        give_up::wait_for("the close to arrive", || arrived(&views, 1).then_some(()));
        views.attend(&[false, true, false]);
        assert_eq!(views.len(), 2);
        drop(first);
        give_up::wait_for("the end to arrive", || arrived(&views, 0).then_some(()));
        views.attend(&[true, false]);
        assert_eq!(views.len(), 1);
        // The one that stays is the third: its end still hears the web
        // monitor's close when the views go.
        drop(views);
        assert_eq!(rest(&third), Vec::<u8>::new());
    }
}
