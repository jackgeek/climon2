//! How many web views there are, for `c2 web status` (resolution #1134,
//! item 40): those that count against [`super::MOST`]. A web view counts
//! from its `hello` until its socket is closed or its connection is over,
//! which is for as long as it has a seat ([`super::seats`]).
use super::{Stage, View, Views};

impl Views {
    /// How many web views have a seat now.
    pub(crate) fn seated(&self) -> usize {
        let open = |view: &View| match &view.stage {
            Stage::Open(open) => open.seat.is_some(),
            _ => false,
        };
        self.views.iter().filter(|view| open(view)).count()
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{AT, Frame, Hall};
    use crate::{hello::tests::HELLO, socket::tests::framed};
    use climon2_test_term::give_up;
    use std::{io::Write, net::TcpStream};

    /// `browser`, the only one that sends, sends `message`, and turns read
    /// it until `count` web views are counted.
    fn counts(hall: &mut Hall, mut browser: &TcpStream, message: &'static str, count: usize) {
        browser
            .write_all(&framed(vec![Frame::text(message)]))
            .unwrap();
        give_up::wait_for("the message to be read", || {
            hall.turn(&vec![true; hall.views.len()], AT);
            (hall.views.seated() == count).then_some(())
        });
    }

    /// M40: a web view counts from its `hello`, and one that only signed in
    /// does not. It counts no more once it is closed, though its connection
    /// is still there, nor once its connection is over.
    #[test]
    fn a_web_view_counts_from_its_hello_until_it_is_closed() {
        let mut hall = Hall::new();
        let first = hall.signs_in();
        let second = hall.signs_in();
        let _silent = hall.signs_in();
        assert_eq!((hall.views.seated(), hall.views.len()), (0, 3));
        counts(&mut hall, &first, HELLO, 1);
        counts(&mut hall, &second, HELLO, 2);
        counts(&mut hall, &first, "{\"type\":\"no_such\"}", 1);
        assert_eq!(hall.views.len(), 3, "it waits for the browser's answer");
        drop(second);
        give_up::wait_for("the web view to be let go", || {
            hall.turn(&vec![true; hall.views.len()], AT);
            (hall.views.seated() == 0).then_some(())
        });
    }
}
