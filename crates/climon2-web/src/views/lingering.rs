//! The grace of a web view whose connection was lost (#1369; ADR 0019;
//! resolution #238, item 11): for 15 seconds on the web monitor's clock
//! its line to the library's thread is kept, so that the web monitor
//! keeps control of the session it holds, and a tunnel that drops for a
//! moment or a page that reloads does not pass control around. The line
//! says that the web view is away, so the session is sent nothing
//! meanwhile (`showing::away`, `library::grace`). When the time is up
//! the line goes, and the web view is gone for the library's thread.
//!
//! The grace is for a connection that was lost: one that ended, gave
//! nothing for too long, or could not be written to. A web view that the
//! web monitor closed itself has none, because its line goes when its
//! socket is closed: one whose pairing was revoked or is gone from the
//! file, and one that sent what the protocol does not allow. A pairing
//! that is revoked during a grace ends that grace at once.
//!
//! Only as many lines are kept as a web monitor serves web views, beside
//! those of the web views that are connected (`super::seats`). A line
//! that the library's thread keeps nothing for is let go of at the next
//! turn. Past the bound the oldest grace ends early: the session is
//! yielded, or goes to another web view, sooner than it would.
use super::{MOST, Member, Stage, View};
use crate::{
    browsers::Paired,
    showing::{Line, Room},
};
use std::{collections::VecDeque, time::Duration};

/// How long the line of a web view is kept after its connection was lost.
/// It is no setting.
pub(crate) const GRACE: Duration = Duration::from_secs(15);

/// The line of a web view whose connection was lost.
#[derive(Debug)]
struct Kept {
    line: Line,
    browser: Paired,
    /// When its grace is over.
    until: Duration,
}

/// The lines kept, the oldest first.
#[derive(Debug, Default)]
pub(super) struct Lingering {
    kept: VecDeque<Kept>,
}

impl Lingering {
    /// The connection of `view` is over at `now`. One that said `hello`
    /// and was not closed by the web monitor has its line kept from now
    /// on, and is away. Any other has none: its line went when its socket
    /// was closed, or its page is back on another connection. One that had
    /// no room in the monitor's memory yet has none either: nothing was
    /// done for it.
    pub(super) fn lost(&mut self, view: View, now: Duration) {
        let View { stage, browser, .. } = view;
        let Stage::Open(open) = stage else {
            return;
        };
        let Member { paired, .. } = browser;
        let line = open.shows.into_line();
        if !line.kept() || line.room() != Room::Held {
            return;
        }
        line.lingers();
        self.kept.push_back(Kept {
            line,
            browser: paired,
            until: now + GRACE,
        });
        if self.kept.len() > MOST {
            self.kept.pop_front();
        }
    }

    /// Lets go of every line whose grace is over at `now`, and of every
    /// one that the library's thread keeps nothing for.
    pub(super) fn turn(&mut self, now: Duration) {
        self.kept
            .retain(|kept| now < kept.until && kept.line.kept());
    }

    /// Lets go of the lines of every browser of which `goes` says that
    /// its pairing is gone.
    pub(super) fn part(&mut self, goes: impl Fn(&Paired) -> bool) {
        self.kept.retain(|kept| !goes(&kept.browser));
    }
}

#[cfg(test)]
mod tests {
    // WSEL-04 of the web monitor acceptance documents, at Contract: how
    // long the line of a web view is kept, against browsers that the test
    // plays, on a clock that the test moves. Each expectation is written
    // from that row, from ADR 0019, resolution #238 (item 11) and the web
    // view protocol's close codes.
    use super::*;
    use crate::{
        heartbeat::SILENCE,
        showing::{Asked, Viewing},
        signin::tests::{HERE, paired_at},
        views::tests::{AT, Frame, Hall, MILLI},
    };
    use climon2_test_term::give_up;
    use std::net::TcpStream;
    use tungstenite::WebSocket;

    /// What the web views asked since this was last read, by web view.
    fn asked(hall: &Hall) -> Vec<(Viewing, bool, bool)> {
        let asked = hall.lines.asked().into_iter();
        asked
            .map(
                |Asked {
                     view, gone, away, ..
                 }| (view, away, gone),
            )
            .collect()
    }

    /// A web view that said `hello`, and its number.
    fn opened(hall: &mut Hall) -> (WebSocket<TcpStream>, Viewing) {
        let browser = hall.opened();
        let (view, away, gone) = asked(hall).pop().unwrap();
        assert!(!away && !gone);
        (browser, view)
    }

    /// The connection of the one web view ends, and turns at `now` find
    /// that out.
    fn loses(hall: &mut Hall, browser: WebSocket<TcpStream>, now: Duration) {
        drop(browser);
        give_up::wait_for("the web view to be let go", || {
            hall.turn(&[true], now);
            (hall.views.len() == 0).then_some(())
        });
    }

    /// WSEL-04 (PS11): the line of a web view whose connection ended is
    /// kept for 15 seconds, and not a millisecond less: until then the web
    /// view is away for the library's thread, and then it is gone. The 15
    /// seconds count from the turn that found the connection over.
    #[test]
    fn wsel_04_a_lost_connection_keeps_its_line_for_15_seconds_and_no_longer() {
        let mut hall = Hall::new();
        let (browser, view) = opened(&mut hall);
        let lost = AT + 7 * MILLI;
        loses(&mut hall, browser, lost);
        assert_eq!(asked(&hall), [(view, true, false)]);
        for at in [lost + MILLI, lost + GRACE - MILLI] {
            hall.turn(&[], at);
            assert_eq!(asked(&hall), [(view, true, false)], "{at:?}");
        }
        hall.turn(&[], lost + GRACE);
        assert_eq!(asked(&hall), [(view, true, true)]);
        assert_eq!(asked(&hall), []);
        assert_eq!(GRACE, Duration::from_secs(15));
    }

    /// WSEL-04: a web view that gave nothing for 15 seconds is lost then,
    /// and its grace begins then: its line is kept until 30 seconds after
    /// it last gave something.
    #[test]
    fn wsel_04_the_grace_of_a_silent_web_view_begins_when_it_is_given_up() {
        let mut hall = Hall::new();
        let (_browser, view) = opened(&mut hall);
        hall.turn(&[false], AT + SILENCE - MILLI);
        assert_eq!(asked(&hall), [(view, false, false)]);
        hall.turn(&[false], AT + SILENCE);
        assert_eq!(hall.views.len(), 0);
        assert_eq!(asked(&hall), [(view, true, false)]);
        hall.turn(&[], AT + SILENCE + GRACE - MILLI);
        assert_eq!(asked(&hall), [(view, true, false)]);
        hall.turn(&[], AT + SILENCE + GRACE);
        assert_eq!(asked(&hall), [(view, true, true)]);
    }

    /// A web view that the web monitor closed has no grace: one that sent
    /// what the protocol does not allow, and one whose pairing is gone,
    /// are gone for the library's thread in the turn that closes them, and
    /// were never away.
    #[test]
    fn wsel_04_a_web_view_that_was_closed_has_no_grace() {
        for violation in [true, false] {
            let mut hall = Hall::new();
            let (browser, view) = opened(&mut hall);
            if violation {
                hall.sent(browser.get_ref(), vec![Frame::text("no message")], AT);
            } else {
                hall.views.keep(&[], AT, &mut hall.site);
            }
            assert_eq!(asked(&hall), [(view, false, true)], "{violation}");
            // Its connection ends later: nothing is kept for it then.
            loses(&mut hall, browser, AT);
            assert_eq!(asked(&hall), [], "{violation}");
            assert!(hall.views.lingering.kept.is_empty());
        }
    }

    /// A pairing that is revoked while a web view of its browser is away
    /// ends that grace at once. The grace of another browser's web view
    /// goes on.
    #[test]
    fn wsel_04_a_revoked_pairing_ends_its_grace_at_once() {
        for revoked in [true, false] {
            let mut hall = Hall::new();
            let (browser, view) = opened(&mut hall);
            loses(&mut hall, browser, AT);
            assert_eq!(asked(&hall), [(view, true, false)]);
            let phone = paired_at(HERE, "Phone");
            let other = crate::signin::tests::paired_at("http://there", "Phone");
            let kept = if revoked { other } else { phone };
            hall.views.keep(&[kept], AT + MILLI, &mut hall.site);
            assert_eq!(asked(&hall), [(view, true, revoked)], "{revoked}");
        }
    }

    /// A line that the library's thread keeps nothing for is let go of at
    /// the next turn, whatever time is left of its grace.
    #[test]
    fn a_line_that_nothing_is_kept_for_is_let_go() {
        let mut hall = Hall::new();
        let (browser, view) = opened(&mut hall);
        loses(&mut hall, browser, AT);
        hall.turn(&[], AT);
        assert_eq!(hall.views.lingering.kept.len(), 1);
        hall.lines.forget(view);
        hall.turn(&[], AT);
        assert!(hall.views.lingering.kept.is_empty());
    }

    /// No more lines are kept than a web monitor serves web views: past
    /// 16 the oldest grace ends early, and the others go on.
    #[test]
    fn wsel_04_no_more_lines_are_kept_than_there_may_be_web_views() {
        let mut hall = Hall::new();
        let mut views = Vec::new();
        for _ in 0..17 {
            let (browser, view) = opened(&mut hall);
            loses(&mut hall, browser, AT);
            views.push(view);
            let gone = asked(&hall).into_iter().filter(|(.., gone)| *gone);
            let gone: Vec<_> = gone.map(|(view, ..)| view).collect();
            let expected = if views.len() == 17 { &views[..1] } else { &[] };
            assert_eq!(gone, expected);
        }
        assert_eq!(hall.views.lingering.kept.len(), 16);
        hall.turn(&[], AT + GRACE);
        assert_eq!(asked(&hall).len(), 16);
        assert!(hall.views.lingering.kept.is_empty());
    }

    /// WLOSS-10: a web view whose page is back on another connection is
    /// over in the next turn, though its own connection still stands: it is
    /// no web view any more, and no line is kept for it. That ends nobody's
    /// grace early.
    #[test]
    fn wloss_10_a_web_view_whose_page_is_back_elsewhere_is_over() {
        let mut hall = Hall::new();
        for _ in 0..16 {
            let (browser, _) = opened(&mut hall);
            loses(&mut hall, browser, AT);
        }
        let (_browser, view) = opened(&mut hall);
        hall.turn(&[false], AT);
        assert_eq!(hall.views.len(), 1);
        hall.lines.forget(view);
        hall.turn(&[false], AT);
        assert_eq!(hall.views.len(), 0);
        assert_eq!(hall.views.lingering.kept.len(), 16);
    }
}
