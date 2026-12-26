//! The web views of a web monitor that stops (#1414; resolution #1015,
//! item 24): each is closed with 4002, and has a moment to take the close
//! and answer it. One that restarts in place for an upgrade (#1415) closes
//! them the same way with 4001, after which a page tries again at once. A web view that is closed already keeps the code it was
//! closed with. From then on nothing is told to a web view and nothing it
//! sends is acted on, so what is left of the loop
//! ([`crate::serve`]) needs nothing but the connections.
//!
//! What a browser sends is still read, and thrown away: a connection that
//! ends with something unread is reset, and a browser may then lose the
//! close that was on its way to it.
use super::{TURN_MESSAGES, View, Views};
use crate::{
    push::Subscribers,
    socket::{Heard, close},
};
use std::time::Duration;

impl View {
    /// Writes what waits to be written and, when its connection is
    /// `ready`, reads a turn's worth of what came. Whether the connection
    /// is still there: it is over once the browser answered the close.
    fn stays(&mut self, ready: bool) -> bool {
        let messages = if ready { TURN_MESSAGES } else { 0 };
        self.socket.flush(&self.stream)
            && (0..messages)
                .map(|_| self.socket.hear(&self.stream))
                .take_while(|heard| *heard != Heard::Nothing)
                .all(|heard| heard != Heard::Over)
    }
}

impl Views {
    /// Closes, at `now`, every web view with 4002 that is not closed yet.
    pub(crate) fn stop(&mut self, now: Duration) {
        self.end(close::STOPPED, now);
    }

    /// Closes, at `now`, every web view with 4001 that is not closed yet:
    /// the web monitor restarts in place.
    pub(crate) fn restart(&mut self, now: Duration) {
        self.end(close::RESTARTING, now);
    }

    /// Closes, at `now`, every web view with `code` that is not closed yet.
    fn end(&mut self, code: u16, now: Duration) {
        for view in &mut self.views {
            view.parts(code, now);
        }
    }

    /// Gives each web view that was closed at `now` its turn, one whose
    /// slot of `ready`, in the order of [`Self::watches`], says so to be
    /// read. Lets go of those whose connections are over, which ended
    /// (`ending`).
    pub(crate) fn stopped(&mut self, ready: &[bool], now: Duration, notifications: &Subscribers) {
        let mut ready = ready.iter().copied();
        let over = self
            .views
            .extract_if(.., |view| !view.stays(ready.next().unwrap_or_default()));
        for view in over.collect::<Vec<_>>() {
            self.ends(&view, now, notifications);
        }
    }
}

#[cfg(test)]
mod tests {
    // WLIFE-02 of the web monitor acceptance documents, at Contract: what
    // becomes of the web views of a web monitor that stops, against
    // browsers that the test plays. Each expectation is written from that
    // row, from resolution #1015 (items 24 and 28 to 30) and from the web
    // view protocol's close codes.
    use super::*;
    use crate::{
        board::tests::shown,
        socket::tests::{closing, framed, rest},
        views::tests::{AT, Frame, Hall, SECOND, quiet},
    };
    use climon2_test_term::give_up;
    use std::io::{Read, Write};

    /// Every web view, whose slots are all ready, has a turn.
    fn turn(hall: &mut Hall) {
        let ready = vec![true; hall.views.len()];
        hall.views.stopped(&ready, AT, &hall.notifications);
    }

    /// WLIFE-02 (L24): a web view that said `hello`, one that had not yet
    /// and one that answers nothing are each closed with 4002 and no
    /// reason, and told nothing after it. One that was closed before the
    /// stop keeps its code. Each is let go once its browser answers.
    #[test]
    fn wlife_02_every_web_view_is_closed_with_4002_and_let_go_once_it_answers() {
        let mut hall = Hall::new();
        let mut opened = hall.opened();
        let greeting = hall.signs_in();
        let mut wrong = hall.signs_in();
        wrong
            .write_all(&framed(vec![Frame::text("{\"type\":\"no_such\"}")]))
            .unwrap();
        give_up::wait_for("it to arrive", || hall.arrived(2).then_some(()));
        hall.turn(&[false, false, true], AT);

        hall.shown = shown(1, &[]);
        hall.views.stop(AT);
        hall.views.stop(AT);
        turn(&mut hall);
        assert_eq!(hall.views.len(), 3, "each may still answer");
        for (mut browser, code) in [(&greeting, 4002), (&wrong, 4007)] {
            let mut frame = closing(code);
            browser.read_exact(&mut frame).unwrap();
            assert_eq!(frame, closing(code));
            assert!(quiet(browser), "{code}: nothing after the close");
        }
        let Frame::Close(Some(frame)) = opened.read().unwrap() else {
            panic!("no close");
        };
        assert_eq!((u16::from(frame.code), frame.reason.as_str()), (4002, ""));
        let _ = opened.flush();
        give_up::wait_for("the answer to the close", || {
            turn(&mut hall);
            (hall.views.len() == 2).then_some(())
        });
        // The connection is let go: a browser that ends it is over too.
        drop(greeting);
        give_up::wait_for("the end of the connection", || {
            turn(&mut hall);
            (hall.views.len() == 1).then_some(())
        });
    }

    /// WLIFE-03 (L24): a web monitor that restarts in place closes every
    /// web view with 4001 and no reason, and tells it nothing after that.
    /// One that was closed before keeps its code.
    #[test]
    fn wlife_03_every_web_view_is_closed_with_4001() {
        let mut hall = Hall::new();
        let greeting = hall.signs_in();
        let mut wrong = hall.signs_in();
        wrong
            .write_all(&framed(vec![Frame::text("{\"type\":\"no_such\"}")]))
            .unwrap();
        give_up::wait_for("it to arrive", || hall.arrived(1).then_some(()));
        hall.turn(&[false, true], AT);

        hall.shown = shown(1, &[]);
        hall.views.restart(AT);
        hall.views.restart(AT);
        turn(&mut hall);
        for (mut browser, code) in [(&greeting, 4001), (&wrong, 4007)] {
            let mut frame = closing(code);
            browser.read_exact(&mut frame).unwrap();
            assert_eq!(frame, closing(code));
            assert!(quiet(browser), "{code}: nothing after the close");
        }
        assert_eq!(closing(close::RESTARTING), closing(4001));
    }

    /// WLIFE-02 (L24): what a browser sends after the close is thrown away
    /// and holds nothing up: its answer behind it is found, in the same
    /// turn when it is within what a turn reads, and in a later one when it
    /// is not. Only a web view whose connection has something is read.
    #[test]
    fn wlife_02_what_a_browser_sends_after_the_close_is_read_and_not_done() {
        for (texts, left) in [(TURN_MESSAGES - 1, 0), (TURN_MESSAGES, 1)] {
            let mut hall = Hall::new();
            let mut browser = hall.signs_in();
            hall.views.stop(AT);
            let mut sent = vec![Frame::text(crate::hello::tests::HELLO); texts];
            sent.push(Frame::Close(None));
            browser.write_all(&framed(sent)).unwrap();
            give_up::wait_for("all of it to arrive", || hall.arrived(0).then_some(()));
            hall.views.stopped(&[false], AT, &hall.notifications);
            assert_eq!(hall.views.len(), 1, "it was not read");
            hall.views.stopped(&[true], AT, &hall.notifications);
            assert_eq!(hall.views.len(), left, "{texts}");
            give_up::wait_for("the answer to the close", || {
                turn(&mut hall);
                (hall.views.len() == 0).then_some(())
            });
            assert_eq!(rest(&browser), closing(4002));
            assert!(hall.lines.asked().is_empty(), "nothing was done");
        }
    }

    /// WLIFE-02 (L24): a browser that does not read has the close behind
    /// what it was sent before, whole and in order, as soon as it reads
    /// again.
    #[test]
    fn wlife_02_a_browser_that_reads_late_finds_the_close_behind_what_it_was_sent() {
        let mut hall = Hall::new();
        let browser = hall.opened();
        // One long message after another, until its connection takes no more.
        let full = (0..256).any(|number| {
            let text = format!("{number}{}", "n".repeat(60_000));
            hall.shown = shown(0, &[crate::board::tests::row("a", &text)]);
            hall.turn(&[false], AT);
            hall.views.views[0].socket.unsent()
        });
        assert!(full, "it takes no more");
        hall.views.stop(AT + SECOND);
        turn(&mut hall);
        let stream = browser.get_ref().try_clone().unwrap();
        let reading = std::thread::spawn(move || {
            let mut sent = Vec::new();
            let mut byte = [0];
            while !sent.ends_with(&closing(4002)) {
                (&stream).read_exact(&mut byte).unwrap();
                sent.push(byte[0]);
            }
            sent
        });
        give_up::wait_for("the close", || {
            turn(&mut hall);
            reading.is_finished().then_some(())
        });
        assert!(reading.join().unwrap().len() > 60_000);
    }
}
