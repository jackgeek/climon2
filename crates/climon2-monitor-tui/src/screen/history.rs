//! The read-only history tab (chrome.md, "Read-only history"): over a
//! final, disconnected or link-lost session's retained history, what the
//! history is and what happens next, set into the session frame's top
//! edge, or on the history's top row without one. Pure.
use super::*;
use crate::scroll_bar::{self, Scrolled};
use climon2_monitor::{Control, SessionState};

/// What every tab ends with, but a gone session's.
const HISTORY: &str = "read-only history";

/// Whether `session` shows its retained history: a session not connected,
/// or a final one, whose view froze at its end.
pub(super) fn read_only(session: &Session<'_>) -> bool {
    match session.canvas {
        Canvas::Retained(..) => true,
        Canvas::View(_) => session.control == Control::Ended.label(),
        _ => false,
    }
}

/// What the tab over `session` says, while it shows its retained history.
pub(super) fn tab(session: &Session<'_>) -> Option<String> {
    let recovery = match session.canvas {
        Canvas::Retained(_, recovery) => recovery,
        _ => None,
    };
    read_only(session).then(|| says(label(session, recovery), recovery))
}

/// The status label the tab names: the status slot's, but `Disconnected`
/// throughout a lost connection's retry, whose client is `Starting` while
/// the attempt runs.
fn label<'a>(session: &Session<'a>, recovery: Option<&Recovery>) -> &'a str {
    match (session.state, recovery) {
        (SessionState::Starting, Some(Recovery::Retrying(_))) => "Disconnected",
        _ => session.status,
    }
}

/// `label`, what `recovery` does next and that this is read-only history;
/// of a session proven gone, only that.
fn says(label: &str, recovery: Option<&Recovery>) -> String {
    match recovery {
        Some(Recovery::Gone) => GONE.to_owned(),
        Some(recovery) => format!("{label} · {} · {HISTORY}", overlay(recovery)),
        None => format!("{label} · {HISTORY}"),
    }
}

/// Draws the `tab`, if there is one, a space either side and cut with `…`,
/// from the left of the row `area`, bold and reversed in the frame's `line`,
/// or plain in it during a dropped key's `flash` (#1503).
pub(super) fn draw(
    tab: Option<String>,
    buffer: &mut Buffer,
    area: Rect,
    (line, flash): (Style, bool),
) {
    let Some(text) = tab else {
        return;
    };
    let text = format!(" {text} ");
    let cells = usize::from(area.width);
    let style = [line.bold().reversed(), line][usize::from(flash)];
    buffer.set_stringn(area.x, area.y, truncate(&text, cells), cells, style);
}

/// What the scroll bar of `view` shows (chrome.md, "Scroll bars"): its
/// rows over those of its history and screen, while it is scrolled into
/// its history; the truncation notice above the oldest row kept is a row
/// of it. None on the live screen, or the alternate one.
fn scrolled(view: &vt::View<'_>) -> Option<Scrolled> {
    let back = Some(view.scrolled()).filter(|back| *back > 0)?;
    let vt::Screen::Normal { rows, history } = view.screen() else {
        return None;
    };
    let kept = history.rows.len().max(back);
    Some(Scrolled {
        total: kept + rows.len(),
        shown: rows.len(),
        above: kept - back,
    })
}

impl Screen {
    /// Draws the scroll bar of the session of `scene` while its canvas at
    /// `below` is scrolled into its history: down the padding inside the
    /// session frame's right side, or with no frame over the canvas's last
    /// column, where nothing of the session shows through it.
    pub(super) fn history_bar(&self, scene: &Scene<'_>, buffer: &mut Buffer, below: Rect) {
        let session = scene.session.as_ref();
        let view = session.and_then(|session| session.canvas.painted());
        let Some(scrolled) = view.and_then(scrolled) else {
            return;
        };
        let width = below.width.min(1);
        let column = Rect {
            x: below.right() - width * u16::from(self.inset() == 0),
            width,
            ..below
        };
        scroll_bar::draw(column, scrolled, scene.colours.track(), buffer);
    }

    /// Where the tab goes, with the band and frame showing `rows` rows and
    /// the drawer `left` columns as they slide: two cells into the session
    /// frame's top edge, clear of its last two, or, where no edge shows,
    /// the top row of the history's area `below`.
    pub(super) fn tab_area(&self, (rows, left): (u16, u16), below: Rect) -> Rect {
        match rows.checked_sub(FRAME).filter(|_| self.framed()) {
            Some(y) => Rect {
                x: left + FRAME,
                y,
                width: self.size.cols.saturating_sub(left + 2 * FRAME),
                height: 1,
            },
            None => Rect { height: 1, ..below },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{id, keymap, model};
    use super::*;

    /// TRM-05 (pure supplement, #1497; chrome.md, "Scroll bars"): a view
    /// scrolled into its history shows its screen's rows of all its rows,
    /// history first; the truncation notice above the oldest row kept is
    /// one more. The live screen and the alternate one have no bar.
    #[test]
    fn trm_05_a_scrolled_views_bar_counts_its_history_and_its_screen() {
        use climon2_vt::{Geometry, Limits, Model, Parser};
        let bar = |total, above| {
            Some(Scrolled {
                total,
                shown: 3,
                above,
            })
        };
        let mut model = model(6, 3, b"h0\r\nh1\r\nh2\r\ns0\r\ns1\r\ns2");
        assert_eq!(scrolled(&model.view()), None, "live");
        model.scroll(1);
        assert_eq!(scrolled(&model.view()), bar(6, 2));
        model.scroll(2);
        assert_eq!(scrolled(&model.view()), bar(6, 0));
        model.feed(&mut Parser::new(), b"\x1b[?1049h").unwrap();
        assert_eq!(scrolled(&model.view()), None, "the alternate screen");
        let limits = Limits {
            bytes: 64 << 20,
            history_rows: 2,
            history_bytes: usize::MAX,
        };
        let mut evicted = Model::new(Geometry::for_host(6, 3).unwrap(), limits).unwrap();
        let mut parser = Parser::new();
        evicted
            .feed(&mut parser, b"h0\r\nh1\r\ns0\r\ns1\r\ns2")
            .unwrap();
        evicted.scroll(2);
        evicted.feed(&mut parser, b"\r\ns3").unwrap();
        assert_eq!(scrolled(&evicted.view()), bar(6, 0), "under the notice");
    }

    /// Thirty lines as wide as a session `cols` wide, each ending in `z`,
    /// but the one that ends in a wide character.
    fn lines(cols: usize, wide: usize) -> Vec<u8> {
        let line = |line: usize| {
            let end = ["xz", "界"][usize::from(line == wide)];
            format!("{line:02}{}{end}", "x".repeat(cols - 4))
        };
        let lines: Vec<String> = (0..30).map(line).collect();
        lines.join("\r\n").into_bytes()
    }

    /// TRM-05 (pure supplement, #1497; chrome.md, "Scroll bars"): a session
    /// scrolled into its history has its scroll bar in the padding inside
    /// the session frame's right side, on the session's rows alone, on its
    /// track, and covering none of the session; the live session has none.
    #[test]
    fn trm_05_the_history_bar_is_in_the_session_frames_padding() {
        use super::super::frame::tests::{chromed, text};
        let chrome = Chrome {
            on: true,
            hidden: false,
        };
        let mut model = model(56, 7, &lines(56, 99));
        let live = chromed(12, chrome, &model).1.buffer;
        model.scroll(5);
        let back = chromed(12, chrome, &model).1.buffer;
        assert!(text(&back, 0).contains(" History "), "{}", text(&back, 0));
        assert_eq!(scroll_bar::drawn(&live, 58, 2..11), " ".repeat(9));
        // Rows 18 to 24 of 30: 13 eighths of the 56, 34 down.
        assert_eq!(scroll_bar::drawn(&back, 58, 2..11), "     ▆▁~  ");
        for y in 2..11 {
            let on_track = back[(58, y)].bg == Color::DarkGray;
            assert_eq!(on_track, (3..10).contains(&y), "{y}");
            assert_eq!(live[(58, y)].bg, Color::Reset, "{y}");
            assert_eq!(back[(59, y)].symbol(), "█", "the frame's side");
        }
        let last: String = (3..10).map(|y| back[(57, y)].symbol()).collect();
        assert_eq!(last, "zzzzzzz", "the session's last column");
    }

    /// TRM-05 (pure supplement, #1497; chrome.md, "Scroll bars"): with no
    /// session frame the bar is over the last column of the session's
    /// area, whatever the session shows there: a wide character that ends
    /// in that column is not drawn at all. Read-only history scrolled back
    /// has its bar too.
    #[test]
    fn trm_05_with_no_session_frame_the_history_bar_covers_the_last_column() {
        use super::super::frame::tests::{chromed, framed_session, instant};
        use ratatui::buffer::CellWidth;
        let chrome = Chrome {
            on: false,
            hidden: false,
        };
        let mut model = model(60, 11, &lines(60, 20));
        let live = chromed(12, chrome, &model).1.buffer;
        assert_eq!(scroll_bar::drawn(&live, 59, 1..12), " ".repeat(11));
        assert_eq!(
            (live[(58, 2)].symbol(), live[(58, 2)].cell_width()),
            ("界", 2)
        );
        model.scroll(5);
        let back = chromed(12, chrome, &model).1.buffer;
        // Rows 14 to 24 of 30: 32 eighths of the 88, 41 down.
        assert_eq!(scroll_bar::drawn(&back, 59, 1..12), "     ▇███▇~ ");
        let before: String = (1..12).map(|y| back[(58, y)].symbol()).collect();
        assert_eq!(before, "xxxxxx xxxx", "line 20's wide character is gone");
        assert!((1..12).all(|y| back[(58, y)].cell_width() == 1));

        let mut kept = super::super::tests::model(20, 4, &lines(20, 99));
        kept.scroll(13);
        let mut screen = Screen::new(TerminalSize { cols: 20, rows: 5 }, &keymap("t"), true);
        let drawer = crate::drawer::SessionsDrawer::new(
            false,
            climon2_core::config::tui::Width::Percent(20),
        );
        let (at, lost) = (id(), ("Link lost", SessionState::LinkLost));
        let canvas = Canvas::Retained(kept.view(), None);
        let session = session(&at, lost, Control::NotControlling, canvas);
        let frame = framed_session(
            &mut screen,
            (session, &drawer, &[]),
            (instant(), false),
            (&Colours::new(None), None),
            (&Toasts::default(), None),
        );
        // Rows 13 to 16 of 30, halfway: 8 eighths of the 32, 12 down. The
        // tab, on the history's top row, stops at the bar.
        assert_eq!(scroll_bar::drawn(&frame.buffer, 19, 1..5), " ▄▄~ ");
        let reversed = |x: u16| frame.buffer[(x, 1)].modifier.contains(Modifier::REVERSED);
        assert!(reversed(18) && !reversed(19));
    }

    fn session<'a>(
        id: &'a SessionAt,
        (status, state): (&'a str, SessionState),
        control: Control,
        canvas: Canvas<'a>,
    ) -> Session<'a> {
        const UNSET: &climon2_monitor::annotations::Annotations =
            &climon2_monitor::annotations::Annotations {
                name: None,
                color: None,
                note: None,
            };
        Session {
            id,
            label: "vim",
            annotations: UNSET,
            status,
            state,
            control: control.label(),
            error: None,
            canvas,
        }
    }

    /// REC-02, CHR-01, LOSS-05 and SEL-07 (pure supplement; chrome.md,
    /// "Read-only history"): the tab's exact words in each state, and none
    /// over a live session, the take control screen or a session with no
    /// history.
    #[test]
    fn rec_02_the_tab_names_the_status_and_what_happens_next() {
        fn said(
            status: (&str, SessionState),
            control: Control,
            canvas: Canvas<'_>,
        ) -> Option<String> {
            tab(&session(&id(), status, control, canvas))
        }
        let model = model(4, 1, b"a");
        let ended = |status| said(status, Control::Ended, Canvas::View(model.view()));
        let lost = |status, recovery: Option<&Recovery>| {
            let canvas = Canvas::Retained(model.view(), recovery);
            said(status, Control::NotControlling, canvas).unwrap()
        };
        let finals = [
            ("Succeeded", SessionState::Succeeded),
            ("Failed (exit 2)", SessionState::FailedExit),
            ("Failed (signal 9)", SessionState::FailedSignal),
            ("Failed (0xC000013A)", SessionState::FailedExit),
        ];
        for status in finals {
            let expected = format!("{} · read-only history", status.0);
            assert_eq!(ended(status), Some(expected));
        }
        let retrying = Recovery::Retrying("link lost".into());
        let down = [
            ("Disconnected", SessionState::Disconnected),
            ("Link lost", SessionState::LinkLost),
            ("Dialling", SessionState::Dialling),
            ("Unavailable", SessionState::Unavailable),
        ];
        for status in down {
            let expected = format!("{} · Reconnecting... · read-only history", status.0);
            assert_eq!(lost(status, Some(&retrying)), expected);
        }
        let starting = ("Starting", SessionState::Starting);
        assert_eq!(
            lost(starting, Some(&retrying)),
            "Disconnected · Reconnecting... · read-only history"
        );
        let rejected = Recovery::Rejected("gone: disconnected".into());
        assert_eq!(
            lost(
                ("Disconnected", SessionState::LinkDisconnected),
                Some(&rejected)
            ),
            "Disconnected · Not reconnecting: gone: disconnected · read-only history"
        );
        assert_eq!(
            lost(starting, Some(&rejected)),
            "Starting · Not reconnecting: gone: disconnected · read-only history"
        );
        assert_eq!(lost(down[0], None), "Disconnected · read-only history");
        assert_eq!(
            lost(down[0], Some(&Recovery::Gone)),
            "Session no longer exists"
        );
        let running = ("Running", SessionState::Running);
        let live = Canvas::View(model.view());
        assert_eq!(said(running, Control::Controlling, live), None);
        let screen = Canvas::TakeControlScreen(TakeControlScreen::NotControlled);
        assert_eq!(said(running, Control::NotControlling, screen), None);
        let none = Canvas::NoContent("Disconnected", Some(&retrying));
        assert_eq!(said(down[0], Control::NotControlling, none), None);
    }

    /// CHR-01 (pure supplement; chrome.md, "Read-only history"): the tab is
    /// bold and reversed in the frame's colour with a space either side,
    /// over nothing but its own cells, and is cut with `…`.
    #[test]
    fn chr_01_the_tab_is_bold_and_reversed_in_the_frames_colour() {
        let line = Style::new().fg(Color::Green);
        let row = Rect::new(0, 0, 14, 1);
        let mut buffer = Buffer::empty(row);
        draw(
            Some("ab".into()),
            &mut buffer,
            Rect::new(2, 0, 9, 1),
            (line, false),
        );
        let mut expected = Buffer::empty(row);
        let style = line.add_modifier(Modifier::BOLD | Modifier::REVERSED);
        expected.set_string(2, 0, " ab ", style);
        assert_eq!(buffer, expected);
        draw(
            Some("abcdefghij".into()),
            &mut buffer,
            Rect::new(2, 0, 9, 1),
            (line, false),
        );
        expected.set_string(2, 0, " abcdefg…", style);
        assert_eq!(buffer, expected);
        let mut narrow = Buffer::empty(row);
        draw(
            Some("ab".into()),
            &mut narrow,
            Rect::new(2, 0, 0, 1),
            (line, false),
        );
        assert_eq!(narrow, Buffer::empty(row));
        draw(None, &mut narrow, row, (line, false));
        assert_eq!(narrow, Buffer::empty(row));
    }

    /// CHR-01, CHR-03 and CHR-07 (pure supplement; chrome.md, "Read-only
    /// history"): the tab sits two cells into the session frame's top
    /// edge, right of the drawer, as it slides; with no edge on the host
    /// (slid out, chrome off or under 8 rows) it takes the history's top row at the left.
    #[test]
    fn chr_01_the_tab_sits_in_the_frames_top_edge_or_on_the_historys_top_row() {
        let below = Rect::new(12, 3, 40, 6);
        let area = |(cols, rows), on, slid| {
            let mut screen = Screen::new(TerminalSize { cols, rows }, &keymap("t"), true);
            screen.chrome(Chrome { on, hidden: false });
            screen.tab_area(slid, below)
        };
        let host = (60, 12);
        let top = Rect { height: 1, ..below };
        assert_eq!(area(host, true, (3, 0)), Rect::new(2, 1, 56, 1));
        assert_eq!(area(host, true, (3, 10)), Rect::new(12, 1, 46, 1));
        assert_eq!(area(host, true, (2, 0)), Rect::new(2, 0, 56, 1));
        assert_eq!(area(host, true, (1, 0)), top);
        assert_eq!(area(host, false, (3, 0)), top);
        assert_eq!(area((60, 7), true, (3, 0)), top);
        assert_eq!(area((13, 12), true, (3, 10)).width, 0);
    }
}
