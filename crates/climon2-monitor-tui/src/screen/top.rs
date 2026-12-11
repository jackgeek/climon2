//! The permanent top row: a selected session's label, status, control, key
//! mode and hint, or why nothing is shown.
use super::*;

/// The top row's error slot: prefix+j's `notice` while it shows (owner
/// decision on #114), otherwise the session's own error, otherwise, while
/// the initial collection's late sessions still start, that discovery is
/// incomplete (owner decision, 2026-11-16).
pub(super) fn error<'a>(
    notice: Option<&'a str>,
    own: Option<&'a str>,
    late: bool,
) -> Option<&'a str> {
    notice.or(own).or(late.then_some(LATE_INCOMPLETE))
}

/// The reversed top row: `text` from the left, clipped by display cell.
pub(super) fn top_row(buffer: &mut Buffer, top: Rect, text: &str) {
    let style = Style::new().reversed();
    buffer.set_string(top.x, top.y, " ".repeat(top.width.into()), style);
    buffer.set_stringn(top.x, top.y, text, top.width.into(), style);
}

/// What the top row of a selected session shows beside it.
pub(super) struct Slots<'a> {
    pub(super) error: Option<&'a str>,
    /// The key mode's name.
    pub(super) mode: &'a str,
    pub(super) hint: Option<&'a str>,
}

/// The key mode's name in the top row (KEY-06).
pub(super) fn mode_name(mode: KeyMode) -> &'static str {
    match mode {
        KeyMode::Direct => "Direct",
        KeyMode::Prefixed => "Prefixed",
    }
}

/// The reversed top row of a selected session. Its status, control, key
/// mode and any key hint have fixed-width slots at the right edge,
/// separated by `|`, so none of them ever moves whatever the values. The
/// label fills the cells they leave from the left, truncated with `…` when
/// it overflows them (nothing marquees), and any error follows it in what
/// the label leaves: the error is clipped first, and never squeezes out the
/// label.
pub(super) fn session_row(
    buffer: &mut Buffer,
    top: Rect,
    (session, theme): (&Session<'_>, Theme),
    Slots { error, mode, hint }: Slots<'_>,
) {
    let style = Style::new().reversed();
    top_row(buffer, top, "");
    let separator = SEPARATOR.width() as u16;
    let slots = [
        (session.status, STATUS_SLOT),
        (control(session), CONTROL_SLOT),
        (mode, MODE_SLOT),
    ]
    .into_iter()
    .chain(hint.map(|hint| (hint, hint.width() as u16)));
    let slots: Vec<_> = slots.collect();
    let width: u16 = slots.iter().map(|(_, width)| separator + width).sum();
    let room = top.width.saturating_sub(width);
    let slots_start = top.x + room;
    let mut x = slots_start;
    for (text, slot) in slots {
        buffer.set_stringn(x, top.y, SEPARATOR, usize::from(separator), style);
        buffer.set_stringn(x + separator, top.y, text, usize::from(slot), style);
        x += separator + slot;
    }
    // Only the status label's own cells take its state's style (#848).
    let width = u16::try_from(session.status.width()).unwrap_or(u16::MAX);
    let cells = Rect::new(slots_start + separator, top.y, width.min(STATUS_SLOT), 1);
    theme::restyle(buffer, cells.intersection(top), theme.status(session.state));
    let label = truncate(session.label, room.into());
    let (end, _) = buffer.set_stringn(top.x, top.y, label, room.into(), style);
    let left = usize::from(slots_start - end);
    if let Some(error) = error.filter(|_| left > SEPARATOR.width()) {
        buffer.set_stringn(end, top.y, format!("{SEPARATOR}{error}"), left, style);
    }
}

/// The control slot: `History` while the canvas is scrolled back into the
/// session's history, otherwise the control held.
fn control<'a>(session: &Session<'a>) -> &'a str {
    let scrolled = session
        .canvas
        .painted()
        .is_some_and(|view| view.scrolled() > 0);
    if scrolled { HISTORY } else { session.control }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{id, model};
    use super::*;
    use climon2_monitor::{Control, SessionState};
    use climon2_vt::Model;

    const HINT: &str = "Ctrl+] then s: sessions";

    /// The top row of a selected session `width` cells wide, as text.
    /// The key-mode slot takes 11 more cells than the top row had before
    /// it (#851), which the row is given, so each label keeps its room.
    fn top(width: u16, label: &str, control: &str, error: Option<&str>, hint: bool) -> String {
        let area = Rect::new(0, 0, width + 11, 1);
        let mut buffer = Buffer::empty(area);
        let id = id();
        let session = Session {
            id: &id,
            label,
            status: "Unavailable",
            state: SessionState::Unavailable,
            control,
            error,
            canvas: Canvas::Nothing,
        };
        session_row(
            &mut buffer,
            area,
            (&session, Theme::new(None)),
            Slots {
                error: session.error,
                mode: "Direct",
                hint: hint.then_some(HINT),
            },
        );
        // The cell a wide character covers is never painted. Only the
        // status label's cells are red and not reversed (#848).
        let mut covered = false;
        let mut text = String::new();
        for cell in buffer.content() {
            if !covered {
                let label = (cell.fg, cell.modifier) == (Color::Red, Modifier::empty());
                assert!(label || cell.modifier == Modifier::REVERSED, "{cell:?}");
                text.push_str(cell.symbol());
            }
            covered = cell.symbol().width() > 1;
        }
        text
    }

    /// STA-09 (pure supplement, #848): in the reversed top row only the
    /// status label's own cells take its state's colour and style; in
    /// monochrome they keep bold and inverted with no colour.
    #[test]
    fn sta_09_the_top_rows_status_label_takes_its_states_style() {
        let id = id();
        let session = Session {
            id: &id,
            label: "vim",
            status: "Needs attention",
            state: SessionState::NeedsAttention,
            control: "Controlling",
            error: None,
            canvas: Canvas::Nothing,
        };
        let styled = |theme: Theme| {
            let area = Rect::new(0, 0, 60, 1);
            let mut buffer = Buffer::empty(area);
            let slots = Slots {
                error: None,
                mode: "Prefixed",
                hint: None,
            };
            session_row(&mut buffer, area, (&session, theme), slots);
            let start = (0..60).find(|x| buffer[(*x, 0)].symbol() == "N").unwrap();
            let style = |x: u16| (buffer[(x, 0)].fg, buffer[(x, 0)].modifier);
            (
                style(start - 1),
                style(start),
                style(start + 14),
                style(start + 15),
            )
        };
        let label = Modifier::BOLD | Modifier::REVERSED;
        let row = (Color::Reset, Modifier::REVERSED);
        let yellow = (Color::Yellow, label);
        assert_eq!(styled(Theme::new(None)), (row, yellow, yellow, row));
        let mono = Theme::new(Some(std::ffi::OsStr::new("1")));
        let plain = (Color::Reset, label);
        assert_eq!(styled(mono), (row, plain, plain, row));
    }

    /// Top row (owner decision 2026-11-14): status, control and the key
    /// hint have fixed-width slots at the right edge, separated by `|`, so
    /// no control word moves them or the label.
    #[test]
    fn status_and_control_keep_their_slots_whatever_the_control() {
        let rows = [
            "Paint           | Unavailable        | Acquiring       | Direct   | Ctrl+] then s: sessions",
            "Paint           | Unavailable        | Restoring       | Direct   | Ctrl+] then s: sessions",
            "Paint           | Unavailable        | Controlling     | Direct   | Ctrl+] then s: sessions",
            "Paint           | Unavailable        | Not controlling | Direct   | Ctrl+] then s: sessions",
            "Paint           | Unavailable        | Ended           | Direct   | Ctrl+] then s: sessions",
        ];
        let controls = [
            Control::Acquiring,
            Control::Restoring,
            Control::Controlling,
            Control::NotControlling,
            Control::Ended,
        ];
        for (control, row) in controls.into_iter().zip(rows) {
            assert_eq!(top(80, "Paint", control.label(), None, true), row);
        }
        assert_eq!(
            top(60, "Paint", "Controlling", None, false),
            "Paint                 | Unavailable        | Controlling     | Direct  "
        );
    }

    /// Top row (owner decision 2026-11-14): an error follows the label in
    /// what the label leaves and is clipped first; a long label is never
    /// squeezed out by it, and an error with no room for more than its
    /// separator is not shown. TRM-06 (owner decision on #112): a label
    /// that fits its room exactly is whole, and one a cell longer is
    /// truncated statically with `…`, display-cell safe.
    #[test]
    fn an_error_is_clipped_first_and_never_squeezes_out_the_label() {
        let error = Some("connection refused by the daemon");
        assert_eq!(
            top(60, "Build", "Controlling", error, false),
            "Build | connection re | Unavailable        | Controlling     | Direct  "
        );
        assert_eq!(
            top(
                60,
                "A very long session title here",
                "Controlling",
                error,
                false
            ),
            "A very long session … | Unavailable        | Controlling     | Direct  "
        );
        assert_eq!(
            top(60, "A long title 日本語 here", "Controlling", error, false),
            "A long title 日本語 … | Unavailable        | Controlling     | Direct  "
        );
        assert_eq!(
            top(60, "Twenty-one columns!!!", "Controlling", error, false),
            "Twenty-one columns!!! | Unavailable        | Controlling     | Direct  "
        );
        assert_eq!(
            top(60, "Twenty-two columns!!!!", "Controlling", error, false),
            "Twenty-two columns!!… | Unavailable        | Controlling     | Direct  "
        );
        assert_eq!(
            top(60, "seventeen columns", "Controlling", error, false),
            "seventeen columns | c | Unavailable        | Controlling     | Direct  "
        );
        assert_eq!(
            top(60, "eighteen columns..", "Controlling", error, false),
            "eighteen columns..    | Unavailable        | Controlling     | Direct  "
        );
        assert_eq!(
            top(30, "Paint", "Controlling", error, true),
            " | Unavailable        | Controlling     |"
        );
    }

    /// The owner's decision of 2026-11-16 on #266 (pure supplement): while
    /// the initial collection's late sessions still start, the top row's
    /// error slot says discovery is incomplete with a row selected too,
    /// unless the session has its own error, which it never hides.
    /// Prefix+j's notice shows there first while it shows (NOT-03, owner
    /// decision on #114).
    #[test]
    fn a_late_collection_shows_in_the_error_slot_unless_the_session_has_its_own() {
        let late = "Discovery incomplete: some sessions are still starting";
        assert_eq!(error(None, None, false), None);
        assert_eq!(error(None, None, true), Some(late));
        assert_eq!(error(None, Some("timed out"), true), Some("timed out"));
        assert_eq!(error(None, Some("timed out"), false), Some("timed out"));
        let notice = "No sessions need attention";
        assert_eq!(error(Some(notice), Some("timed out"), true), Some(notice));
        assert_eq!(error(Some(notice), None, false), Some(notice));
    }

    /// TRM-05 (pure supplement; owner decision on #112): while the canvas is
    /// scrolled back into history the control slot says `History`; live, it
    /// says the control held.
    #[test]
    fn while_scrolled_back_the_control_slot_says_history() {
        let mut model = model(4, 1, b"a\r\nb");
        let id = id();
        let slot = |model: &Model| {
            let view = model.view();
            let session = Session {
                id: &id,
                label: "",
                status: "",
                state: SessionState::Idle,
                control: "Controlling",
                error: None,
                canvas: Canvas::View(view),
            };
            control(&session).to_owned()
        };
        assert_eq!(slot(&model), "Controlling");
        model.scroll(1);
        assert_eq!(slot(&model), "History");
    }
}
