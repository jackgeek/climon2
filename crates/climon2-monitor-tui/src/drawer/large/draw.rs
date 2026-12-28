//! How the large sessions drawer is drawn (sessions-drawer.md, "The
//! sessions list"): a [dialog](crate::dialog), the search on the first line
//! inside, a rule under it, one line per matching row in the
//! [columns](super::columns) name, title, machine and status, the name bold
//! in the session's colour; the highlighted row [highlighted](crate::highlight)
//! across the list, a `▶` marking the selected session; after another rule
//! the highlighted row's annotations ([`super::pane`]); and after one more a hub monitor's status strip, or why the search refused an edit, on
//! the last line. Pure.
use super::{
    Large,
    columns::{Columns, chip, inside, label, named},
    pane,
};
use crate::{
    dialog,
    drawer::{Edge, Look, Place, coloured, frame},
    field,
    highlight::{Highlight, lit},
    paint::HostCursor,
    query, screen,
    scroll_bar::Scrolled,
    theme::{self, Theme},
};
use climon2_monitor::{View, truncate};
use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Modifier, Style},
    widgets::{Clear, Widget},
};
use unicode_width::UnicodeWidthStr;

/// What the empty search shows after its cursor.
const PLACEHOLDER: &str = "Search sessions";
/// What the list says when the search matches no session.
const NO_SESSION: &str = "No session matches";

impl Large {
    /// Draws the drawer in `place`; returns the search's cursor, unless
    /// there is no room for it.
    pub(crate) fn render(
        &self,
        look: &Look<'_>,
        place: Place,
        buffer: &mut Buffer,
    ) -> Option<HostCursor> {
        Clear.render(place.area, buffer);
        frame(look, place, buffer);
        let parts = self.parts(place);
        let dialog = look.dialog(matches!(place.edge, Edge::Dialog { lined: true }));
        for rule in [parts.separator, parts.divider, parts.rule] {
            for line in rule.rows() {
                dialog.rule(place.area, line.y, buffer);
            }
        }
        self.list(look, parts.list, (place, dialog), buffer);
        let highlighted = self.highlighted(look.rows);
        let mut rows = look.rows.iter();
        if let Some(row) = rows.find(|row| Some(&row.id) == highlighted.as_ref()) {
            pane::draw(look, row, inside(parts.pane), buffer);
        }
        let bottom = self.bottom(look.strip);
        text_at(buffer, inside(parts.bottom), &bottom, Style::new());
        query::draw(&self.search, PLACEHOLDER, inside(parts.search), buffer)
    }

    /// What the last line says: why the latest search edit was refused,
    /// otherwise the strip.
    fn bottom(&self, strip: Option<&str>) -> String {
        if self.refused {
            return format!("Search is limited to {} bytes", self.search.limit());
        }
        strip.unwrap_or_default().to_owned()
    }

    /// The matching rows in view, in columns as wide as every row needs,
    /// whether the search matches it or not, so that they stay put while the
    /// search is typed; with none, why. The list's scroll bar is down the
    /// padding at its right.
    fn list(
        &self,
        look: &Look<'_>,
        list: Rect,
        (place, dialog): (Place, dialog::Look),
        buffer: &mut Buffer,
    ) {
        let columns = Columns::of(look.rows, list);
        let matching = self.matching(look.rows);
        if matching.is_empty() {
            none(look.rows, inside(list), buffer);
        }
        let scrolled = Scrolled {
            total: matching.len(),
            shown: list.height.into(),
            above: self.first(matching.len(), place),
        };
        for (line, row) in list.rows().zip(matching.into_iter().skip(scrolled.above)) {
            self.row(look, row, (line, columns), buffer);
        }
        dialog.scroll_bar(inside(list), scrolled, buffer);
    }

    /// One row on `line`, highlighted across it: its name and title; its
    /// machine's chip, which stands apart from the row whether that is
    /// brightened or reversed; its status label in its state's style alone;
    /// and the mark of the selected session.
    fn row(
        &self,
        look: &Look<'_>,
        row: &View,
        (line, columns): (Rect, Columns),
        buffer: &mut Buffer,
    ) {
        let highlighted = self.highlight.as_ref() == Some(&row.id);
        let selected = look.selected == Some(&row.id);
        let highlight = highlighted.then(|| look.theme.drawer_highlight());
        let reversed = highlight.is_some_and(Highlight::reverses);
        let places = columns.on(line);
        lit(highlight, line, buffer, |buffer| {
            texts(
                look.theme,
                row,
                (places.name, places.title, selected),
                buffer,
            );
            let chip = chip(row).unwrap_or_default();
            pill(places.machine, &chip, look.theme.machine(reversed), buffer);
            let label = label(row, places.status.width);
            pill(places.status, &label, look.theme.status(row.state), buffer);
            if selected {
                marker(look, line, buffer);
            }
        });
    }
}

/// Says on the first line of `area` why the list shows none of `rows`:
/// there is no session, or the search matches none.
fn none(rows: &[View], area: Rect, buffer: &mut Buffer) {
    if rows.is_empty() {
        return text_at(buffer, area, screen::EMPTY, Style::new());
    }
    field::said(NO_SESSION, area, buffer);
}

/// The selected session's `▶` in the list's first column, never reversed,
/// in the line of its frame.
fn marker(look: &Look<'_>, line: Rect, buffer: &mut Buffer) {
    pill(Rect { width: 1, ..line }, "▶", look.frame(), buffer);
}

/// `row`'s name in its column `name`, bold in the session's colour, and its
/// title in `title`, styled while `selected` as in the small drawer. With no
/// name column a named session's title follows its name in one text, cut at
/// its end.
fn texts(
    theme: Theme,
    row: &View,
    (name, title, selected): (Rect, Rect, bool),
    buffer: &mut Buffer,
) {
    let named = named(row);
    let bold = coloured(theme, &row.annotations).add_modifier(Modifier::BOLD);
    let plain = [Style::new(), theme.selected_title()][usize::from(selected)];
    if name.is_empty() {
        let shared = screen::named(&row.annotations, &row.label);
        text_at(buffer, title, &shared, Style::new());
        let after = shared.width().saturating_sub(row.label.width());
        buffer.set_style(cells(title, 0, named.width()), bold);
        buffer.set_style(cells(title, after, row.label.width()), plain);
    } else {
        text_at(buffer, name, named, bold);
        text_at(buffer, title, &row.label, plain);
    }
}

/// `text`, no wider than its `column`, drawn in `style` alone.
fn pill(column: Rect, text: &str, style: Style, buffer: &mut Buffer) {
    text_at(buffer, column, text, Style::new());
    theme::restyle(buffer, cells(column, 0, text.width()), style);
}

/// The `count` cells of the one-row `line` from its cell `from`, as far as
/// it goes.
fn cells(line: Rect, from: usize, count: usize) -> Rect {
    let at = |cell: usize| dialog::cells(cell).min(line.width);
    Rect {
        x: line.x + at(from),
        width: at(from + count) - at(from),
        ..line
    }
}

/// `text` on the one-row `area`, ending in `…` when it does not fit, never
/// splitting a wide character.
pub(super) fn text_at(buffer: &mut Buffer, area: Rect, text: &str, style: Style) {
    if area.is_empty() {
        return;
    }
    let cells = usize::from(area.width);
    buffer.set_stringn(area.x, area.y, truncate(text, cells), cells, style);
}

#[cfg(test)]
mod tests {
    use super::super::tests::{id, lines, rows, typed};
    use super::*;
    use climon2_monitor::{
        SessionAt,
        annotations::{Color as Colour, Name},
    };
    use ratatui::{buffer::Cell, style::Color};
    use std::ffi::OsStr;
    use theme::Theme;

    /// A drawer whose list has 80 cells, and its gaps two.
    const WIDE: u16 = 82;
    /// A drawer whose list has every column, its gaps one.
    const NARROW: u16 = 60;

    /// Idle rows of `(machine, name, colour, title)`.
    type Row<'a> = (&'a str, &'a str, Option<Colour>, &'a str);

    fn annotated(given: &[Row<'_>]) -> Vec<View> {
        let plain: Vec<_> = given
            .iter()
            .map(|(machine, _, _, title)| ("Idle", Some(*machine), *title))
            .collect();
        let mut rows = rows(&plain);
        for (row, (_, name, colour, _)) in rows.iter_mut().zip(given) {
            row.annotations.name = Name::new((*name).to_owned());
            row.annotations.color = *colour;
        }
        rows
    }

    /// The drawer `width` wide with a border, in `theme`, the first row
    /// selected and `highlight` highlighted.
    fn themed(rows: &[View], highlight: usize, width: u16, theme: Theme) -> Buffer {
        let selected: SessionAt = id(0);
        let large = Large::new((4096, false), rows, Some(&id(highlight)));
        let height = u16::try_from(rows.len()).unwrap() + 4;
        let place = Place {
            area: Rect::new(0, 0, width, height),
            edge: crate::drawer::Edge::Dialog { lined: true },
        };
        let look = Look {
            rows,
            theme,
            tint: None,
            line: Color::DarkGray,
            track: Color::DarkGray,
            selected: Some(&selected),
            keys: true,
            strip: None,
            unsupported: false,
        };
        let mut buffer = Buffer::empty(place.area);
        large.render(&look, place, &mut buffer);
        buffer
    }

    fn drawn(rows: &[View], highlight: usize, width: u16, no_color: Option<&str>) -> Buffer {
        themed(rows, highlight, width, Theme::new(no_color.map(OsStr::new)))
    }

    /// The list's lines, between the dialog's.
    fn listed(buffer: &Buffer, count: usize) -> Vec<String> {
        let shown = lines(buffer);
        let rows = shown[3..3 + count].iter();
        rows.map(|line| line.split('│').nth(1).unwrap().to_owned())
            .collect()
    }

    /// The text of the list's row `row` in the cells `kept` keeps, up to
    /// its scroll bar, a wide character's second cell, which no host is
    /// sent, left out.
    fn kept(buffer: &Buffer, row: u16, kept: impl Fn(&Cell) -> bool) -> String {
        let mut text = String::new();
        let mut x = 1;
        while x < buffer.area.width - 2 {
            let cell = &buffer[(x, row + 3)];
            if kept(cell) {
                text.push_str(cell.symbol());
            }
            x += u16::try_from(cell.symbol().width()).unwrap();
        }
        text
    }

    fn has(modifier: Modifier) -> impl Fn(&Cell) -> bool {
        move |cell| cell.modifier.contains(modifier)
    }

    /// A list's line: its mark, then each text padded to its cells, a gap
    /// after it included.
    fn line(mark: &str, columns: &[(&str, usize)]) -> String {
        let padded = columns
            .iter()
            .map(|(text, cells)| format!("{text}{}", " ".repeat(cells - text.width())));
        [mark.to_owned()].into_iter().chain(padded).collect()
    }

    /// DRW-02 and SEL-04 (pure supplement, the sessions list): each row's
    /// name, title, machine and status start in the same cells of every
    /// line, an unnamed session's name and a local one's machine blank; a
    /// text too long for its column ends in `…`, never through a wide
    /// character nor into the next column. `▶` marks the selected session.
    #[test]
    fn drw_02_the_list_has_four_columns() {
        let (long, wide) = ("x".repeat(60), "語".repeat(30));
        let name = "日本語日本語日本語日本語日";
        let mut rows = annotated(&[
            ("local", "api", None, "vim notes.txt"),
            ("laptop", "", None, &long),
            ("local", "a-very-long-session-name-indeed", None, &wide),
            ("a-long-machine-name", name, None, "日本"),
        ]);
        rows[3].status = "Needs attention".to_owned();
        let row = |mark: &str, [name, title, machine, status]: [&str; 4]| {
            let columns = [(name, 26), (title, 17), (machine, 18), (status, 18)];
            line(mark, &columns)
        };
        let long = format!("{}…", "x".repeat(14));
        let wide = format!("{}…", "語".repeat(7));
        let chip = " a-long-machin… ";
        assert_eq!(
            listed(&drawn(&rows, 0, WIDE, None), 4),
            [
                row("▶", ["api", "vim notes.txt", "", " Idle "]),
                row(" ", ["", &long, " laptop ", " Idle "]),
                row(" ", ["a-very-long-session-nam…", &wide, "", " Idle "]),
                row(
                    " ",
                    ["日本語日本語日本語日本…", "日本", chip, " Needs attention "]
                ),
            ]
        );
    }

    /// DRW-02 (pure supplement, the sessions list): where the title would
    /// get under 10 cells the machine goes, then the name shares the
    /// title's column as `name • title`, an unnamed row's title alone, the
    /// whole cut at its end, never through a wide character.
    #[test]
    fn drw_02_a_narrow_list_shows_name_and_title_in_one_column() {
        let rows = annotated(&[
            ("local", "api", None, "vim notes.txt and more"),
            ("laptop", "", None, "make test"),
            ("local", "日本語日本", None, "東京タワー"),
        ]);
        let shown = |width| listed(&drawn(&rows, 0, width, None), 3);
        let four = |mark: &str, [name, title, machine]: [&str; 3]| {
            line(
                mark,
                &[(name, 11), (title, 11), (machine, 9), (" Idle ", 7)],
            )
        };
        assert_eq!(
            shown(41),
            [
                four("▶", ["api", "vim notes…", ""]),
                four(" ", ["", "make test", " laptop "]),
                four(" ", ["日本語日本", "東京タワー", ""]),
            ]
        );
        let three = |mark: &str, name, title| line(mark, &[(name, 11), (title, 11), (" Idle ", 7)]);
        assert_eq!(
            shown(32),
            [
                three("▶", "api", "vim notes…"),
                three(" ", "", "make test"),
                three(" ", "日本語日本", "東京タワー"),
            ]
        );
        let two = |mark: &str, text| line(mark, &[(text, 21), (" Idle ", 7)]);
        assert_eq!(
            shown(31),
            [
                two("▶", "api • vim notes.txt…"),
                two(" ", "make test"),
                two(" ", "日本語日本 • 東京タ…"),
            ]
        );
    }

    /// DRW-02 (pure supplement, the sessions list): a name is bold and in
    /// its session's colour, a black one's in bright black, whether it has
    /// its own column or shares the title's; an unnamed row's colour does
    /// not show; the selected row's title alone is bold and `▶` before it is
    /// in its frame's colour; the highlighted row is reversed across the
    /// list, but for its status label. In monochrome no text has a colour.
    #[test]
    fn drw_02_a_name_is_bold_in_its_sessions_colour() {
        let rows = annotated(&[
            ("local", "api", Some(Colour::Cyan), "vim"),
            ("laptop", "web", Some(Colour::Green), "top"),
            ("local", "", Some(Colour::Red), "make test"),
            ("local", "db", Some(Colour::Black), "psql"),
            ("local", "日本", Some(Colour::Green), "htop"),
        ]);
        let names = [
            (0, Color::Cyan, "▶api"),
            (1, Color::Green, "web"),
            (2, Color::Red, ""),
            (3, Color::DarkGray, "db Idle"),
            (4, Color::Green, "日本"),
        ];
        // The first has every column, the second one for name and title.
        for width in [NARROW, 25] {
            let buffer = drawn(&rows, 1, width, None);
            for (row, colour, name) in names {
                let coloured = kept(&buffer, row, |cell| cell.fg == colour);
                assert_eq!(coloured.trim_end(), name.trim_end());
            }
            let mono = drawn(&rows, 1, width, Some("1"));
            for row in 0..5 {
                let coloured = kept(&mono, row, |cell| cell.fg != Color::Reset);
                assert_eq!(coloured, "", "{row}");
            }
            for buffer in [buffer, mono] {
                let bold = |row| kept(&buffer, row, has(Modifier::BOLD));
                assert_eq!(bold(0), "apivim");
                assert_eq!([bold(1), bold(2), bold(4)], ["web", "", "日本"]);
                let reversed = |row| kept(&buffer, row, has(Modifier::REVERSED));
                assert!(!reversed(0).contains("vim"));
                let row = reversed(1);
                assert!(row.starts_with(" web"), "{row}");
                assert!(!row.contains("Idle"), "{row}");
                // The scroll bar's cell, beside the label, and the
                // dialog's line.
                assert!(!has(Modifier::REVERSED)(&buffer[(width - 2, 4)]));
                assert!(!has(Modifier::REVERSED)(&buffer[(width - 1, 4)]));
            }
        }
    }

    /// DRW-02 (pure supplement, #1477): where the host allows, the
    /// highlighted row is brightened across the list, the selected row's
    /// mark and its status label's fill with it, every character keeping
    /// its colour; no other row changes.
    #[test]
    fn drw_02_the_highlighted_row_brightens_across_the_list() {
        use crate::theme::tests::{BRIGHT, BRIGHT_RUNNING, bright};
        let mut rows = annotated(&[
            ("local", "api", Some(Colour::Cyan), "vim"),
            ("local", "web", None, "top"),
        ]);
        rows[0].state = climon2_monitor::SessionState::Running;
        let buffer = themed(&rows, 0, 40, bright());
        // The label's text is `Idle`, a space each side, a cell from the end.
        for x in 1..38 {
            let wanted = [BRIGHT, BRIGHT_RUNNING][usize::from((32..38).contains(&x))];
            assert_eq!(buffer[(x, 3)].bg, wanted, "{x}");
            assert_eq!(buffer[(x, 4)].bg, Color::Reset, "{x}");
        }
        let bar = [3, 4].map(|y| buffer[(38, y)].bg);
        assert_eq!(bar, [Color::DarkGray; 2], "the scroll bar's track");
        assert_eq!(buffer[(0, 3)].bg, Color::Reset, "the dialog's line");
        assert_eq!(kept(&buffer, 0, |cell| cell.fg == Color::Cyan), "▶api");
        assert_eq!(kept(&buffer, 0, has(Modifier::REVERSED)), "");
    }

    /// STA-09 (pure supplement, the sessions list): a status label's cells
    /// take their state's colour and style alone, a space each side with
    /// them, and lie left-aligned in the column whatever their length; the
    /// session's colour does not change them, and by default only `Needs
    /// attention` is solid.
    #[test]
    fn sta_09_a_status_label_is_its_own_pill() {
        use climon2_monitor::SessionState;
        let states = [
            (
                SessionState::NeedsAttention,
                "Needs attention",
                Color::Yellow,
            ),
            (SessionState::Running, "Running", Color::Green),
            (SessionState::Idle, "Idle", Color::Gray),
        ];
        let mut rows = annotated(&[("local", "api", Some(Colour::Red), "vim"); 3]);
        for (row, (state, status, _)) in rows.iter_mut().zip(states) {
            (row.state, row.status) = (state, status.to_owned());
        }
        let buffer = drawn(&rows, 2, NARROW, None);
        for (row, (_, status, colour)) in (0..).zip(states) {
            let pill = kept(&buffer, row, |cell| cell.fg == colour);
            assert_eq!(pill, format!(" {status} "));
            assert_eq!(buffer[(41, row + 3)].fg, colour, "left-aligned");
        }
        let solid = |row| kept(&buffer, row, has(Modifier::REVERSED));
        assert_eq!([solid(0), solid(1)], [" Needs attention ", ""]);
        assert!(!solid(2).contains("Idle"), "on the highlighted row");
    }

    /// STA-10 and SEL-04 (pure supplement, the sessions list, #1474): a
    /// remote row's machine is a chip, reversed and padded, a local row's
    /// cell is blank, and no name or title is reversed, whatever it holds: a
    /// machine's name and `: `, a status, padding, wide and combining
    /// characters. On the highlighted row the chip alone is not reversed.
    /// So with colour and in monochrome the chip is the one run drawn the
    /// other way about from its row. A chip is at most 16 cells.
    #[test]
    fn sta_10_only_a_remote_rows_machine_is_a_chip() {
        let rows = annotated(&[
            ("laptop", "web", Some(Colour::Green), "top"),
            ("local", "laptop: db", None, " laptop   Idle "),
            ("local", " 東京 ", None, "laptop: e\u{301}a\u{300}"),
            (
                "a-machine-with-a-long-name",
                " laptop ",
                None,
                "laptop: vim",
            ),
        ]);
        let chips = [" laptop ", "", "", " a-machine-wit… "];
        for no_color in [None, Some("1")] {
            for highlight in 0..4 {
                let buffer = drawn(&rows, highlight, WIDE, no_color);
                for (row, chip) in (0..).zip(chips) {
                    let reversed = has(Modifier::REVERSED);
                    if usize::from(row) == highlight {
                        let apart = kept(&buffer, row, |cell| !reversed(cell));
                        let mark = ["", "▶"][usize::from(row == 0)];
                        assert_eq!(apart, format!("{mark}{chip} Idle "));
                    } else {
                        assert_eq!(kept(&buffer, row, reversed), chip);
                    }
                }
            }
        }
    }

    /// LIM-13 and SEL-04 (pure supplement, #1214, #1474): on a host of 80
    /// columns the widest status leaves a short title whole beside the
    /// widest chip, as the measurement harness finds its sessions by theirs.
    #[test]
    fn lim_13_the_widest_status_and_chip_leave_a_short_title_whole_at_80_columns() {
        let machine = "a-machine-with-a-long-name";
        let mut rows = annotated(&[(machine, "", None, "r010"), (machine, "", None, "r006")]);
        rows[0].status = "Awaiting resources".to_owned();
        let row = |mark: &str, title, status| {
            let chip = " a-machine-wit… ";
            line(mark, &[(title, 23), (chip, 17), (status, 21)])
        };
        assert_eq!(
            listed(&drawn(&rows, 0, 64, None), 2),
            [
                row("▶", "r010", " Awaiting resources "),
                row(" ", "r006", " Idle "),
            ]
        );
    }

    /// STA-10 and DRW-02 (pure supplement, the sessions list, #1474, #1477):
    /// on a brightened row, which is not reversed, a remote row's chip stays
    /// reversed and is the one run that is; the name and title beside it lie
    /// on the row's brightened background, whatever they hold.
    #[test]
    fn sta_10_the_chip_stays_reversed_on_a_brightened_row() {
        use crate::theme::tests::{BRIGHT, bright};
        let rows = annotated(&[
            ("laptop", " laptop ", Some(Colour::Green), "laptop: top"),
            ("local", " laptop ", None, " laptop  psql"),
        ]);
        for (highlighted, chip) in [(0, " laptop "), (1, "")] {
            let buffer = themed(&rows, highlighted, NARROW, bright());
            let row = u16::try_from(highlighted).unwrap();
            assert_eq!(kept(&buffer, row, has(Modifier::REVERSED)), chip);
            let beside = kept(&buffer, row, |cell| cell.bg == BRIGHT);
            let title = &rows[highlighted].label;
            assert!(beside.contains(" laptop  "), "{beside}");
            assert!(beside.contains(title), "{beside}");
        }
    }

    /// DRW-02 (pure supplement, #1497; chrome.md, "Scroll bars"): the
    /// list's scroll bar is down the padding inside the dialog's right
    /// side, beside the list's rows alone and on its track; its thumb shows
    /// which of the matching rows are in view, its ends at eighths of a
    /// cell, and with every one in view, or none matching, only the track
    /// shows.
    #[test]
    fn drw_02_the_lists_scroll_bar_shows_which_rows_are_in_view() {
        let rows = super::super::tests::letters(12);
        let place = Place {
            area: Rect::new(0, 0, 30, 8),
            edge: crate::drawer::Edge::Dialog { lined: true },
        };
        let bar = |large: &Large, rows: &[View]| {
            let look = Look {
                rows,
                theme: Theme::new(None),
                tint: None,
                line: Color::DarkGray,
                track: Color::Rgb(1, 2, 3),
                selected: None,
                keys: true,
                strip: None,
                unsupported: false,
            };
            let mut buffer = Buffer::empty(place.area);
            large.render(&look, place, &mut buffer);
            let track = |y: u16| buffer[(28, y)].bg == Color::Rgb(1, 2, 3);
            let on_track: Vec<u16> = (0..8).filter(|y| track(*y)).collect();
            assert_eq!(on_track, [3, 4, 5, 6], "the list's four rows");
            assert_eq!(buffer[(29, 4)].symbol(), "│", "the dialog's line");
            crate::scroll_bar::drawn(&buffer, 28, 3..7)
        };
        // Four of twelve: 11 eighths of the 32.
        for (highlight, thumb) in [(0, "█▅~  "), (5, "▃█  "), (11, "  ▃█")] {
            let mut large = Large::new((4096, false), &rows, Some(&id(highlight)));
            large.reveal(&rows, place);
            assert_eq!(bar(&large, &rows), thumb, "{highlight}");
        }
        let mut large = Large::new((4096, false), &rows, None);
        assert_eq!(bar(&large, &rows[..4]), "    ", "every row in view");
        assert_eq!(bar(&large, &[]), "    ", "no session");
        typed(&mut large, "zzz", &rows);
        assert_eq!(bar(&large, &rows), "    ", "none matches");
    }

    /// What `large` draws in `place` over `rows`, none selected, and the
    /// search's cursor.
    fn shown(large: &Large, rows: &[View], place: Place) -> (Vec<String>, Option<HostCursor>) {
        let look = Look {
            rows,
            theme: Theme::new(None),
            tint: None,
            line: ratatui::style::Color::DarkGray,
            track: ratatui::style::Color::DarkGray,
            selected: None,
            keys: true,
            strip: None,
            unsupported: false,
        };
        let mut buffer = Buffer::empty(place.area);
        let cursor = large.render(&look, place, &mut buffer);
        (lines(&buffer), cursor)
    }

    /// DRW-03 (pure supplement, large layout): a search longer than its
    /// field scrolls to keep its cursor in the field's last cell inside the
    /// brackets.
    #[test]
    fn a_long_search_scrolls_inside_the_border() {
        let rows = rows(&[("Running", None, "Alpha")]);
        let mut large = Large::new((4096, false), &rows, None);
        typed(&mut large, "abcdefghijklmnopqrstuvwxyz", &rows);
        let place = Place {
            area: Rect::new(0, 1, 20, 7),
            edge: crate::drawer::Edge::Dialog { lined: true },
        };
        let (shown, cursor) = shown(&large, &rows, place);
        assert_eq!(shown[1], "│ [ pqrstuvwxyz  ] │");
        let cursor = cursor.map(|cursor| (cursor.column, cursor.row));
        assert_eq!(cursor, Some((15, 2)));
    }
}
