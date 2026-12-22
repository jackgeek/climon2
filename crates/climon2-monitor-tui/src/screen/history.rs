//! The read-only history tab (chrome.md, "Read-only history"): over a
//! final, disconnected or link-lost session's retained history, what the
//! history is and what happens next, set into the session frame's top
//! edge, or on the history's top row without one. Pure.
use super::*;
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

impl Screen {
    /// Where the tab goes, with the band and frame showing `rows` rows and
    /// the drawer `left` columns as they slide: two cells into the session
    /// frame's top edge, clear of its last two, or, where no edge shows,
    /// the top row of the history's area `below`.
    pub(super) fn tab_area(&self, (rows, left): (u16, u16), below: Rect, edge: bool) -> Rect {
        match rows.checked_sub(FRAME).filter(|_| edge && self.framed()) {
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
    /// (slid out, chrome off, under 8 rows, or the annotations editor in
    /// its place) it takes the history's top row at the left.
    #[test]
    fn chr_01_the_tab_sits_in_the_frames_top_edge_or_on_the_historys_top_row() {
        let below = Rect::new(12, 3, 40, 6);
        let area = |(cols, rows), on, slid, edge| {
            let mut screen = Screen::new(TerminalSize { cols, rows }, &keymap("t"), true);
            screen.chrome(Chrome { on, hidden: false });
            screen.tab_area(slid, below, edge)
        };
        let host = (60, 12);
        let top = Rect { height: 1, ..below };
        assert_eq!(area(host, true, (3, 0), true), Rect::new(2, 1, 56, 1));
        assert_eq!(area(host, true, (3, 10), true), Rect::new(12, 1, 46, 1));
        assert_eq!(area(host, true, (2, 0), true), Rect::new(2, 0, 56, 1));
        assert_eq!(area(host, true, (1, 0), true), top);
        assert_eq!(area(host, true, (3, 0), false), top);
        assert_eq!(area(host, false, (3, 0), true), top);
        assert_eq!(area((60, 7), true, (3, 0), true), top);
        assert_eq!(area((13, 12), true, (3, 10), true).width, 0);
    }
}
