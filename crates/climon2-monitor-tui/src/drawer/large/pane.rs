//! The sessions list's annotations pane (#1491; sessions-drawer.md, "The
//! sessions list"): the highlighted session's name, colour and note,
//! read-only. The captions keep a column of their own, so no line of a name
//! or a note, which another program or machine may have written, starts
//! where a caption or a rule does. Pure.
use super::draw::text_at;
use crate::{
    annotations::{colour_name, wrap},
    dialog,
    drawer::{Look, coloured},
};
use climon2_monitor::{
    View,
    annotations::{Annotations, Color, ReadOnly},
};
use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Modifier, Style},
};
use unicode_width::UnicodeWidthStr;

/// The cells of a caption and the blanks after it.
const CAPTION: u16 = 8;
/// The cells between the name and the colour's caption.
const GAP: u16 = 2;
/// The fewest cells the name keeps beside the colour, which otherwise goes.
const NAME: u16 = 10;

const BOLD: Style = Style::new().add_modifier(Modifier::BOLD);
const ITALIC: Style = Style::new().add_modifier(Modifier::ITALIC);

/// Draws `row`'s annotations in `area`: its name and colour on the first
/// line and its note from the second, or, where its daemon cannot store
/// them, that alone.
pub(super) fn draw(look: &Look<'_>, row: &View, area: Rect, buffer: &mut Buffer) {
    if look.unsupported {
        let why = ReadOnly::Unsupported.to_string();
        return wrapped(&why, area, buffer);
    }
    let first = Rect {
        height: area.height.min(1),
        ..area
    };
    let rest = Rect {
        y: area.y + first.height,
        height: area.height - first.height,
        ..area
    };
    let annotations = &row.annotations;
    let line = captioned("Name", first, buffer);
    let line = colour(annotations.color, line, buffer);
    name(look, annotations, line, buffer);
    let lines = captioned("Note", rest, buffer);
    match &annotations.note {
        Some(note) => wrapped(note.as_str(), lines, buffer),
        None => text_at(buffer, lines, "No note", ITALIC),
    }
}

/// Draws `caption` at the start of `area`; returns what is right of its
/// column.
fn captioned(caption: &str, area: Rect, buffer: &mut Buffer) -> Rect {
    text_at(buffer, area, caption, BOLD);
    let cells = CAPTION.min(area.width);
    Rect {
        x: area.x + cells,
        width: area.width - cells,
        ..area
    }
}

/// The name in its colour, or `Unnamed`, on `line`.
fn name(look: &Look<'_>, annotations: &Annotations, line: Rect, buffer: &mut Buffer) {
    let named = annotations.name.as_ref();
    let style = coloured(look.theme, annotations).patch(BOLD);
    let (text, style) = named.map_or(("Unnamed", ITALIC), |name| (name.as_str(), style));
    text_at(buffer, line, text, style);
}

/// Draws the colour's caption and name at the right of `line`, unless they
/// would leave the session's name too few cells; returns the cells they
/// leave it.
fn colour(colour: Option<Color>, line: Rect, buffer: &mut Buffer) -> Rect {
    let called = colour_name(colour);
    let cells = CAPTION + dialog::cells(called.width());
    let left = line.width.saturating_sub(cells + GAP);
    if left < NAME {
        return line;
    }
    let right = Rect {
        x: line.right() - cells,
        width: cells,
        ..line
    };
    let value = captioned("Colour", right, buffer);
    text_at(buffer, value, &called, Style::new());
    Rect {
        width: left,
        ..line
    }
}

/// `text` wrapped to `area`, its last line there ending in `…` when more
/// follows.
fn wrapped(text: &str, area: Rect, buffer: &mut Buffer) {
    let rows = wrap::rows(text, usize::from(area.width));
    let more = rows.len() > usize::from(area.height);
    for (line, row) in area.rows().zip(rows) {
        // The blanks at a break hang past the line's end.
        let row = wrap::drawn(&text[row]);
        let cut = more && line.bottom() == area.bottom();
        let end = ["", "…"][usize::from(cut)];
        let shown = format!("{}{end}", row.trim_end());
        text_at(buffer, line, &shown, Style::new());
    }
}

#[cfg(test)]
mod tests {
    use super::super::{
        Large,
        tests::{click, cursor, id, lines, rows, typed},
    };
    use crate::{
        drawer::{Edge, Look, Place},
        theme::Theme,
    };
    use climon2_monitor::{
        View,
        annotations::{Color as Colour, Name, Note},
    };
    use ratatui::{
        buffer::Buffer,
        layout::Rect,
        style::{Color, Modifier},
    };

    /// The pane's first line, under the search, its rule, six rows, the
    /// pane's rule and the dialog's own line.
    const TOP: u16 = 10;
    /// The lines the pane has on a drawer this short.
    const LINES: u16 = 4;

    /// The shortest drawer with a pane, `width` cells of text across.
    fn place(width: u16, lined: bool) -> Place {
        let edge = u16::from(lined);
        Place {
            area: Rect::new(0, 0, width + 2 + 2 * edge, 14 + edge),
            edge: Edge::Dialog { lined },
        }
    }

    fn drawn_by(large: &Large, rows: &[View], place: Place, unsupported: bool) -> Buffer {
        let look = Look {
            rows,
            theme: Theme::new(None),
            tint: None,
            track: Color::DarkGray,
            line: Color::DarkGray,
            selected: None,
            keys: true,
            strip: None,
            unsupported,
        };
        let mut buffer = Buffer::empty(place.area);
        large.render(&look, place, &mut buffer);
        buffer
    }

    /// A list of one session with this name, colour and note.
    fn session(name: &str, colour: Option<Colour>, note: &str) -> Vec<View> {
        let mut rows = rows(&[("Idle", None, "vim")]);
        let annotations = &mut rows[0].annotations;
        annotations.name = Name::new(name.to_owned());
        annotations.color = colour;
        annotations.note = Note::new(note.to_owned());
        rows
    }

    fn drawn(rows: &[View], width: u16) -> Buffer {
        drawn_by(
            &Large::new((4096, false), rows, None),
            rows,
            place(width, true),
            false,
        )
    }

    /// The pane's lines, without the dialog's line and the blanks beside
    /// them, each checked to be as wide as the pane.
    fn pane(buffer: &Buffer) -> Vec<String> {
        let shown = lines(buffer);
        let pane = &shown[usize::from(TOP)..usize::from(TOP + LINES)];
        let inside = |line: &String| {
            let line = line.strip_prefix("│ ").unwrap().strip_suffix(" │").unwrap();
            line.trim_end().to_owned()
        };
        pane.iter().map(inside).collect()
    }

    /// The modifiers and colour of the pane's cell `x` cells in on `line`.
    fn style(buffer: &Buffer, x: u16, line: u16) -> (Color, Modifier) {
        let cell = &buffer[(x + 2, TOP + line)];
        (cell.fg, cell.modifier)
    }

    /// DRW-02 (pure supplement, the annotations pane, #1491): under a rule
    /// joined to the dialog's line, the name in the session's colour and the
    /// colour's name at the right of one line, then the note; `Unnamed`,
    /// `none` and `No note` where there is none, the first and last in
    /// italic. With chrome off it stands the same, a cell in.
    #[test]
    fn drw_02_the_pane_shows_the_name_the_colour_and_the_note() {
        let (plain, bold) = (Modifier::empty(), Modifier::BOLD);
        let given = session("api", Some(Colour::BrightCyan), "Deploys from main.");
        let buffer = drawn(&given, 40);
        let named = "Name    api          Colour  bright cyan";
        assert_eq!(pane(&buffer), [named, "Note    Deploys from main.", "", ""]);
        assert_eq!(lines(&buffer)[9], format!("├{}┤", "─".repeat(42)));
        assert_eq!(buffer[(0, 9)].fg, Color::DarkGray);
        for (x, line) in [(0, 0), (21, 0), (0, 1)] {
            assert_eq!(style(&buffer, x, line), (Color::Reset, bold), "a caption");
        }
        assert_eq!(style(&buffer, 8, 0), (Color::LightCyan, bold));
        assert_eq!(style(&buffer, 29, 0), (Color::Reset, plain));
        assert_eq!(style(&buffer, 8, 1), (Color::Reset, plain));

        let bare = drawn(&session("", None, ""), 40);
        let unnamed = "Name    Unnamed             Colour  none";
        assert_eq!(pane(&bare), [unnamed, "Note    No note", "", ""]);
        for line in [0, 1] {
            assert_eq!(style(&bare, 8, line), (Color::Reset, Modifier::ITALIC));
        }

        let large = Large::new((4096, false), &given, None);
        let open = lines(&drawn_by(&large, &given, place(40, false), false));
        assert_eq!(open[9], format!(" {} ", "─".repeat(40)));
        assert_eq!(open[10], format!(" {named} "));
    }

    /// DRW-02 (pure supplement, the annotations pane, #1491): the note wraps
    /// by display cells at spaces, inside a word too long, never through a
    /// wide character or a combining mark; a note that fits ends as it is,
    /// and a longer one ends in `…` inside the pane's last line.
    #[test]
    fn drw_02_the_note_wraps_to_the_pane_and_is_cut_with_an_ellipsis() {
        // Eight cells beside the captions.
        let note = |text: &str| {
            let shown = pane(&drawn(&session("api", None, text), 16));
            assert_eq!(shown[0], "Name    api", "no room for the colour");
            let beside = |line: &String| line.get(8..).unwrap_or_default().to_owned();
            shown[1..].iter().map(beside).collect::<Vec<_>>()
        };
        assert_eq!(note("one two three four"), ["one two", "three", "four"]);
        assert_eq!(note("a\tb\n\nc"), ["a b", "", "c"]);
        assert_eq!(
            note("abcdefgh\ti"),
            ["abcdefgh", "i", ""],
            "a tab after a full row"
        );
        assert_eq!(
            note("abcdefghijklmnopqrstuvwx"),
            ["abcdefgh", "ijklmnop", "qrstuvwx"]
        );
        assert_eq!(note("abcdefghijklmnopqrstuvwxy")[2], "qrstuvw…");
        assert_eq!(note("1\n2\n3 \n4"), ["1", "2", "3…"]);
        assert_eq!(
            note("x日本語日本語日本語日本語"),
            ["x日本語", "日本語日", "本語日…"]
        );
        let marked = "e\u{301}".repeat(9);
        assert_eq!(
            note(&marked),
            ["e\u{301}".repeat(8).as_str(), "e\u{301}", ""]
        );
        let hearts = "❤\u{fe0f}".repeat(5);
        assert_eq!(
            note(&hearts)[..2],
            ["❤\u{fe0f}".repeat(4), "❤\u{fe0f}".to_owned()]
        );
    }

    /// DRW-02 (pure supplement, the annotations pane, #1491): a name too
    /// long is cut before the colour, by display cells; the colour goes once
    /// it would leave the name under 10 cells; a pane with no cells beside
    /// the captions shows them alone.
    #[test]
    fn drw_02_a_long_name_is_cut_and_the_colour_goes_on_a_narrow_pane() {
        let long = "日本語日本語日本語日本語";
        let named = |width| {
            let rows = session(long, Some(Colour::Red), "note");
            pane(&drawn(&rows, width)).swap_remove(0)
        };
        assert_eq!(named(33), "Name    日本語日本…   Colour  red");
        assert_eq!(named(31), "Name    日本語日…   Colour  red");
        assert_eq!(named(30), "Name    日本語日本語日本語日…");
        assert_eq!(named(8), "Name");
        assert_eq!(named(3), "Na…");
    }

    /// DRW-02 (pure supplement, the annotations pane, #1491): for a daemon
    /// without `annotations-v1` the pane says so and nothing else, wrapped
    /// to its whole width.
    #[test]
    fn drw_02_the_pane_says_when_the_daemon_cannot_store_annotations() {
        let rows = session("api", Some(Colour::Red), "note");
        let large = Large::new((4096, false), &rows, None);
        let buffer = drawn_by(&large, &rows, place(40, true), true);
        let said = [
            "This session's daemon cannot store a",
            "name, colour or note.",
            "",
            "",
        ];
        assert_eq!(pane(&buffer), said);
    }

    /// DRW-02 and STA-10 (pure supplement, the annotations pane, #1491):
    /// whatever a name and a note hold, they change no cell outside the
    /// pane, no line of them starts where a rule or a caption does, and none
    /// is reversed as a chip is.
    #[test]
    fn drw_02_a_name_and_a_note_stay_in_their_place_in_the_pane() {
        let rule = "─".repeat(60);
        let texts = [
            rule.clone(),
            format!("├{rule}┤\n├{rule}┤\n├{rule}┤"),
            "Name    web\nNote    fake\nColour  red".to_owned(),
            " laptop  Needs attention \n│ │\n╰──╯".to_owned(),
            "語".repeat(200),
            format!("\u{301}\u{202e}{}", "e\u{301}\u{200d}".repeat(200)),
        ];
        let empty = drawn(&session("a", None, ""), 40);
        for text in texts {
            let name: String = text.replace('\n', " ").chars().take(64).collect();
            let buffer = drawn(&session(&name, None, &text), 40);
            for at in empty.area.positions() {
                let listed = at.y == 3;
                let beside = (TOP..TOP + LINES).contains(&at.y) && (10..42).contains(&at.x);
                if !beside && !listed {
                    assert_eq!(buffer[at], empty[at], "{at} for {text:?}");
                }
                if beside {
                    assert!(!buffer[at].modifier.contains(Modifier::REVERSED));
                }
            }
        }
    }

    /// DRW-02, DRW-03 and DRW-04 (pure supplement, the annotations pane,
    /// #1491): the pane follows the highlight as Down and a wheel notch over
    /// it move it, and is blank under its rule while nothing matches; a
    /// click on it switches to nothing.
    #[test]
    fn drw_04_the_pane_follows_the_highlight() {
        let mut rows = rows(&[
            ("Idle", None, "a"),
            ("Idle", None, "b"),
            ("Idle", None, "c"),
        ]);
        for (row, name) in rows.iter_mut().zip(["one", "two", "three"]) {
            row.annotations.name = Name::new(name.to_owned());
        }
        let place = place(40, true);
        let mut large = Large::new((4096, false), &rows, Some(&id(0)));
        let named = |large: &Large| pane(&drawn_by(large, &rows, place, false)).swap_remove(0);
        assert!(named(&large).starts_with("Name    one "));
        large.input(&cursor(b'B'), &rows, place);
        assert!(named(&large).starts_with("Name    two "));
        large.input(&click(12, TOP, 65), &rows, place);
        assert!(named(&large).starts_with("Name    three "));
        let said = large.input(&click(12, TOP, 0), &rows, place);
        assert_eq!(said, super::super::Said::Nothing);
        typed(&mut large, "zz", &rows);
        let buffer = drawn_by(&large, &rows, place, false);
        assert_eq!(pane(&buffer), [""; 4]);
        assert_eq!(lines(&buffer)[9], format!("├{}┤", "─".repeat(42)));
    }
}
