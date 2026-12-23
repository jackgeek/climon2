//! How the large sessions drawer is drawn (sessions-drawer.md, "Large
//! layout"): the search on the first line inside, a bright black line
//! under it, one line per matching row with the status column, the machine
//! column while a relay is remembered and `name • title`, the name in the
//! session's colour; the highlighted row reversed but for its status
//! label, a `▌` marking the selected session;
//! the highlighted row's annotations in the right half, split off by a
//! bright black `│` while there are 60 cells inside; and a hub monitor's
//! status strip, or why the search refused an edit, on the last line.
//! Pure.
use super::{Large, Parts};
use crate::{
    drawer::{BRIGHT_BLACK, Look, Place, coloured, frame, marker},
    paint::HostCursor,
    screen, theme,
};
use climon2_monitor::{View, annotations::Annotations, truncate};
use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Modifier, Style},
    widgets::{Clear, Widget},
};
use unicode_width::UnicodeWidthStr;

impl Large {
    /// Draws the drawer in `place`; returns the search's cursor, unless
    /// there is no room for it.
    pub(crate) fn render(
        &self,
        look: &Look<'_>,
        place: Place,
        buffer: &mut Buffer,
    ) -> Option<HostCursor> {
        if place.area.is_empty() {
            return None;
        }
        Clear.render(place.area, buffer);
        frame(look, place, buffer);
        let parts = self.parts(place);
        let line = Style::new().fg(look.theme.colour(BRIGHT_BLACK));
        let edged = place.bordered || look.tint.is_none();
        separator((place, edged), parts, line, buffer);
        self.list(look, parts.list, place, buffer);
        if let Some(pane) = parts.pane {
            divider(pane, line, buffer);
            self.pane(look, pane, buffer);
        }
        let bottom = self.bottom(look.strip);
        text_at(buffer, parts.bottom, &bottom, Style::new());
        self.search_line(parts.search, buffer)
    }

    /// What the last line says: why the latest search edit was refused,
    /// otherwise the strip.
    fn bottom(&self, strip: Option<&str>) -> String {
        if self.refused {
            return format!("Search is limited to {} bytes", self.search.limit());
        }
        strip.unwrap_or_default().to_owned()
    }

    /// The matching rows in view, each after the marker's column: a status
    /// column as wide as the widest status label, an inverted one padded
    /// with a space each side, then a space, a machine column as wide as
    /// the widest machine and a space while there is one, then
    /// `name • title`, or an unnamed session's title alone.
    fn list(&self, look: &Look<'_>, list: Rect, place: Place, buffer: &mut Buffer) {
        let rows = look.rows;
        let labels: Vec<String> = rows.iter().map(|row| label(look, row)).collect();
        let status = widest(labels.iter().map(String::as_str));
        let machine = widest(rows.iter().filter_map(|row| row.machine.as_deref()));
        let matching = self.matching(rows);
        let first = self.first(matching.len(), place);
        for (line, row) in list.rows().zip(matching.into_iter().skip(first)) {
            let label = label(look, row);
            let machine = row.machine.as_deref().map(|name| padded(name, machine));
            let columns = padded(&label, status) + &machine.unwrap_or_default();
            self.row(look, row, (line, &columns, label.width()), buffer);
        }
    }

    /// One row on `line`, its status and machine `columns` before its
    /// label, the whole cut at its end: reversed while highlighted but for
    /// its status label, its first `status` cells, which take its state's
    /// style alone; any name in the session's colour; marked and its title
    /// bold while selected.
    fn row(
        &self,
        look: &Look<'_>,
        row: &View,
        (line, columns, status): (Rect, &str, usize),
        buffer: &mut Buffer,
    ) {
        let highlighted = self.highlight.as_ref() == Some(&row.id);
        let selected = look.selected == Some(&row.id);
        let style = [Style::new(), Style::new().reversed()][usize::from(highlighted)];
        let bold = [Modifier::empty(), Modifier::BOLD][usize::from(selected)];
        buffer.set_style(line, style);
        let after = Rect {
            x: line.x + 1,
            width: line.width.saturating_sub(1),
            ..line
        };
        let text = format!("{columns}{}", screen::named(&row.annotations, &row.label));
        text_at(buffer, after, &text, style);
        let name = row.annotations.name.as_ref();
        let name = name.map_or(0, |name| name.as_str().width());
        let name = cells(after, columns.width(), name);
        buffer.set_style(name, coloured(look.theme, &row.annotations));
        let title = row.label.width();
        let title = cells(after, text.width().saturating_sub(title), title);
        buffer.set_style(title, Style::new().add_modifier(bold));
        let status = cells(after, 0, status);
        theme::restyle(buffer, status, look.theme.status(row.state));
        if selected {
            marker(look, line, buffer);
        }
    }

    /// The highlighted row's annotations, read-only, one cell in from the
    /// divider (#861): its name in its colour and bold, or `Unnamed`, then
    /// its note wrapped to the pane and cut with `…` at its last row, or
    /// `No note`.
    fn pane(&self, look: &Look<'_>, pane: Rect, buffer: &mut Buffer) {
        let Some(id) = self.highlighted(look.rows) else {
            return;
        };
        let Some(row) = look.rows.iter().find(|row| row.id == id) else {
            return;
        };
        let inside = Rect {
            x: pane.x + 1,
            width: pane.width.saturating_sub(1),
            ..pane
        };
        let mut lines = inside.rows();
        if let Some(line) = lines.next() {
            let (text, style) = name(look.theme, &row.annotations);
            text_at(buffer, line, text, style);
        }
        let lines: Vec<Rect> = lines.collect();
        let note = row.annotations.note.as_ref().map(|note| note.as_str());
        let width = usize::from(inside.width);
        for (line, (text, style)) in lines.iter().zip(noted(note, width, lines.len())) {
            text_at(buffer, *line, &text, style);
        }
    }

    /// The search text after the marker's column, scrolled to keep its
    /// cursor in view; returns the cursor, unless the line has no room.
    fn search_line(&self, area: Rect, buffer: &mut Buffer) -> Option<HostCursor> {
        let area = Rect {
            x: area.x + 1,
            width: area.width.saturating_sub(1),
            ..area
        };
        if area.is_empty() {
            return None;
        }
        let (shown, cursor) = self.search.shown(usize::from(area.width));
        buffer.set_stringn(area.x, area.y, shown, usize::from(area.width), Style::new());
        Some(HostCursor {
            column: area.x + cursor as u16,
            row: area.y,
            style: 0,
        })
    }
}

/// The bright black line under the search, joined to the drawer's edge
/// with `┤` while it has one (a border, or with chrome off the edge
/// against the session), to a border with `├`, and to the divider with
/// `┬`.
fn separator((place, edged): (Place, bool), parts: Parts, line: Style, buffer: &mut Buffer) {
    let area = parts.separator;
    if area.is_empty() {
        return;
    }
    let cells = usize::from(area.width);
    buffer.set_stringn(area.x, area.y, "─".repeat(cells), cells, line);
    if place.bordered {
        buffer.set_string(place.area.x, area.y, "├", line);
    }
    if edged {
        buffer.set_string(place.area.right() - 1, area.y, "┤", line);
    }
    if let Some(pane) = parts.pane {
        buffer.set_string(pane.x - 1, area.y, "┬", line);
    }
}

/// The bright black `│` left of `pane`, down the list.
fn divider(pane: Rect, line: Style, buffer: &mut Buffer) {
    for y in pane.y..pane.bottom() {
        buffer.set_string(pane.x - 1, y, "│", line);
    }
}

/// `row`'s status label as the list shows it: an inverted one with a space
/// each side.
fn label(look: &Look<'_>, row: &View) -> String {
    let style = look.theme.status(row.state);
    if style.add_modifier.contains(Modifier::REVERSED) {
        format!(" {} ", row.status)
    } else {
        row.status.clone()
    }
}

/// The `count` cells of the one-row `line` from its cell `from`, as far as
/// it goes.
fn cells(line: Rect, from: usize, count: usize) -> Rect {
    let at = |cell: usize| u16::try_from(cell).map_or(line.width, |cell| cell.min(line.width));
    Rect {
        x: line.x + at(from),
        width: at(from + count) - at(from),
        ..line
    }
}

/// The display cells of the widest of `texts`.
fn widest<'a>(texts: impl Iterator<Item = &'a str>) -> usize {
    texts.map(UnicodeWidthStr::width).max().unwrap_or_default()
}

/// `text` padded with spaces to `cells` display cells, then a space.
fn padded(text: &str, cells: usize) -> String {
    let pad = cells.saturating_sub(text.width());
    format!("{text}{} ", " ".repeat(pad))
}

/// `text` on the one-row `area`, ending in `…` when it does not fit, never
/// splitting a wide character.
/// `note`'s lines wrapped at `width` cells, at most `rows` of them, the
/// last cut with `…` when more would follow.
fn wrapped(note: &str, width: usize, rows: usize) -> Vec<String> {
    let mut lines: Vec<String> = note
        .split('\n')
        .flat_map(|line| wrap(line, width))
        .collect();
    if lines.len() > rows {
        lines.truncate(rows);
        // With no row, the last is nothing and the truncate below drops it.
        let last = lines.pop().unwrap_or_default();
        lines.push(truncate(&format!("{last}…"), width).into_owned());
    }
    lines.truncate(rows);
    lines
}

/// `line` wrapped at `width` cells, never splitting a wide character.
fn wrap(line: &str, width: usize) -> Vec<String> {
    let mut lines = Vec::new();
    let mut current = String::new();
    for character in line.chars() {
        // A tab has no width of its own; the line's width counts it as one.
        let cells = unicode_width::UnicodeWidthChar::width(character).unwrap_or(1);
        if current.width() + cells > width {
            lines.push(std::mem::take(&mut current));
        }
        current.push(character);
    }
    lines.push(current);
    lines
}

/// A pane's name line: the name in its colour and bold, or `Unnamed` in
/// italic.
fn name(theme: theme::Theme, annotations: &Annotations) -> (&str, Style) {
    let named = annotations.name.as_ref().map(|name| {
        let style = coloured(theme, annotations);
        (name.as_str(), style.add_modifier(Modifier::BOLD))
    });
    named.unwrap_or(("Unnamed", Style::new().add_modifier(Modifier::ITALIC)))
}

/// A pane's note lines: the note wrapped into `rows` lines of `width`
/// cells, or `No note` in italic.
fn noted(note: Option<&str>, width: usize, rows: usize) -> Vec<(String, Style)> {
    match note {
        Some(note) => wrapped(note, width, rows)
            .into_iter()
            .map(|line| (line, Style::new()))
            .collect(),
        None => vec![(
            "No note".to_owned(),
            Style::new().add_modifier(Modifier::ITALIC),
        )],
    }
}

fn text_at(buffer: &mut Buffer, area: Rect, text: &str, style: Style) {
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

    /// A drawer with 60 cells inside, its list in the left 29.
    const WIDE: u16 = 62;
    /// A drawer on a host narrower than 60 cells: its list has 38.
    const NARROW: u16 = 40;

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

    /// The drawer `width` wide with a border, the first row selected and
    /// `highlight` highlighted.
    fn drawn(rows: &[View], highlight: usize, width: u16, no_color: Option<&str>) -> Buffer {
        let selected: SessionAt = id(0);
        let large = Large::new((4096, false), rows, Some(&id(highlight)));
        let height = u16::try_from(rows.len()).unwrap() + 4;
        let place = Place {
            area: Rect::new(0, 0, width, height),
            bordered: true,
        };
        let look = Look {
            rows,
            theme: Theme::new(no_color.map(OsStr::new)),
            tint: None,
            selected: Some(&selected),
            strip: None,
        };
        let mut buffer = Buffer::empty(place.area);
        large.render(&look, place, &mut buffer);
        buffer
    }

    /// What the list shows of each of `count` rows, after its machine
    /// column.
    fn labels(buffer: &Buffer, count: usize) -> Vec<String> {
        let shown = lines(buffer);
        let labels = shown[3..3 + count].iter().map(|line| {
            let line = line.split('│').nth(1).unwrap();
            line.chars().skip(13).collect::<String>().trim_end().into()
        });
        labels.collect()
    }

    /// The text of the list's row `row`, after its marker and status
    /// label, in the cells `kept` keeps.
    fn kept(buffer: &Buffer, row: u16, kept: impl Fn(&Cell) -> bool) -> String {
        let cells = (6..buffer.area.width - 1).map(|x| &buffer[(x, row + 3)]);
        cells
            .filter(|cell| kept(cell))
            .map(|cell| cell.symbol())
            .collect()
    }

    /// DRW-02 and SEL-04 (pure supplement, large layout, #1270): a named
    /// row's label is `name • title`, an unnamed one's its title alone,
    /// after the machine column, beside the annotations and on a host too
    /// narrow for them. One too long for the list is cut at its end, so
    /// its title goes first, and never through a wide character.
    #[test]
    fn a_rows_label_is_its_name_and_title() {
        let rows = annotated(&[
            ("local", "api", None, "vim notes.txt"),
            ("local", "", None, "make test"),
            ("laptop", "web", None, "npm run dev"),
            ("laptop", "", None, "a title too long for the list"),
            ("local", "a-very-long-session-name-indeed", None, "vim"),
            ("local", "日本語", None, "東京タワー"),
            ("local", "日本語日本語日本語", None, "東京タワー"),
        ]);
        let shown = |width| labels(&drawn(&rows, 0, width, None), rows.len());
        assert_eq!(
            shown(WIDE),
            [
                "api • vim notes…",
                "make test",
                "web • npm run d…",
                "a title too lon…",
                "a-very-long-ses…",
                "日本語 • 東京タ…",
                "日本語日本語日…",
            ]
        );
        assert_eq!(
            shown(NARROW),
            [
                "api • vim notes.txt",
                "make test",
                "web • npm run dev",
                "a title too long for the…",
                "a-very-long-session-name…",
                "日本語 • 東京タワー",
                "日本語日本語日本語 • 東…",
            ]
        );
        let whole = lines(&drawn(&rows, 0, NARROW, None));
        assert_eq!(
            whole[5],
            format!("│ Idle laptop web • npm run dev{:8}│", "")
        );
    }

    /// DRW-02 (pure supplement, large layout, #1270): a row's name is in
    /// its session's colour, a black one's in bright black, and the rest
    /// of it in the default foreground, so an unnamed row's colour does
    /// not show; the selected row's title alone is bold; the highlighted
    /// row is reversed, its name too, but for its status label. In
    /// monochrome no text has a colour.
    #[test]
    fn a_rows_name_is_in_its_sessions_colour() {
        let long = "a-very-long-session-name-indeed";
        let rows = annotated(&[
            ("local", "api", Some(Colour::Cyan), "vim notes.txt and more"),
            ("laptop", "web", Some(Colour::Green), "top"),
            ("local", "", Some(Colour::Red), "make test"),
            ("local", "db", Some(Colour::Black), "psql"),
            ("local", "日本", Some(Colour::Green), "htop"),
            ("local", long, Some(Colour::Green), "vim"),
        ]);
        let names = [
            (0, Color::Cyan, "api"),
            (1, Color::Green, "web"),
            (3, Color::DarkGray, "db"),
            (4, Color::Green, "日 本 "),
            (5, Color::Green, "a-very-long-session-name…"),
        ];
        let buffer = drawn(&rows, 1, NARROW, None);
        for (row, colour, name) in names {
            let coloured = |cell: &Cell| cell.fg == colour;
            assert_eq!(kept(&buffer, row, coloured), name);
        }
        let label = |cell: &Cell| cell.fg == Color::Reset;
        assert!(kept(&buffer, 0, label).ends_with(" local   • vim notes.txt and …"));
        assert!(kept(&buffer, 2, label).contains("make test"));
        assert_eq!(buffer[(NARROW - 1, 8)].fg, Color::Cyan, "the border's own");
        let mono = drawn(&rows, 1, NARROW, Some("1"));
        for row in 0..6 {
            assert_eq!(
                kept(&mono, row, |cell| cell.fg != Color::Reset),
                "",
                "{row}"
            );
        }
        for buffer in [buffer, mono] {
            let has = |modifier| move |cell: &Cell| cell.modifier.contains(modifier);
            let bold = |row| kept(&buffer, row, has(Modifier::BOLD));
            assert_eq!(bold(0), "vim notes.txt and …");
            assert_eq!(bold(1), "");
            let reversed = |row| kept(&buffer, row, has(Modifier::REVERSED));
            assert_eq!(reversed(0), "");
            assert_eq!(reversed(1), format!(" laptop web • top{:16}", ""));
            let status = &buffer[(2, 4)];
            assert!(!has(Modifier::REVERSED)(status), "its status label");
        }
    }

    /// What `large` draws in `place` over `rows`, none selected, and the
    /// search's cursor.
    fn shown(large: &Large, rows: &[View], place: Place) -> (Vec<String>, Option<HostCursor>) {
        let look = Look {
            rows,
            theme: Theme::new(None),
            tint: None,
            selected: None,
            strip: None,
        };
        let mut buffer = Buffer::empty(place.area);
        let cursor = large.render(&look, place, &mut buffer);
        (lines(&buffer), cursor)
    }

    /// DRW-02 (pure supplement, #861): a note that fills the pane's rows
    /// exactly shows whole; one more cell cuts its last row with `…` in
    /// that row's last cell.
    #[test]
    fn a_note_cut_only_when_more_follows_its_last_row() {
        use climon2_monitor::annotations::Note;
        let place = Place {
            area: Rect::new(0, 0, 61, 5),
            bordered: false,
        };
        let note_rows = |note: String| {
            let mut rows = rows(&[("Running", None, "Alpha")]);
            rows[0].annotations.note = Note::new(note);
            let large = Large::new((4096, false), &rows, None);
            let (shown, _) = shown(&large, &rows, place);
            [3, 4].map(|row| shown[row].split('│').nth(1).unwrap().to_owned())
        };
        let full = format!(" {}", "x".repeat(29));
        assert_eq!(note_rows("x".repeat(58)), [full.clone(), full.clone()]);
        let cut = format!(" {}…", "x".repeat(28));
        assert_eq!(note_rows("x".repeat(59)), [full, cut]);
    }

    /// DRW-02 (pure supplement, #861): a tab after a full row of a note
    /// goes to the next row, and cuts nothing off the row it follows.
    #[test]
    fn a_tab_after_a_full_row_of_a_note_cuts_nothing() {
        assert_eq!(wrap("abc\td", 3), ["abc", "\td"]);
        assert_eq!(wrapped("abc\td", 3, 2), ["abc", "\td"]);
        let place = Place {
            area: Rect::new(0, 0, 61, 5),
            bordered: false,
        };
        let mut rows = rows(&[("Running", None, "Alpha")]);
        let note = format!("{}\ty", "x".repeat(29));
        rows[0].annotations.note = climon2_monitor::annotations::Note::new(note);
        let large = Large::new((4096, false), &rows, None);
        let (shown, _) = shown(&large, &rows, place);
        let row = shown[3].split('│').nth(1).unwrap();
        assert_eq!(row, format!(" {}", "x".repeat(29)));
    }

    /// DRW-03 (pure supplement, large layout): a search longer than its
    /// line scrolls to keep its cursor in the line's last cell inside the
    /// border, which it leaves whole.
    #[test]
    fn a_long_search_scrolls_inside_the_border() {
        let rows = rows(&[("Running", None, "Alpha")]);
        let mut large = Large::new((4096, false), &rows, None);
        typed(&mut large, "abcdefghijklmnopqrstuvwxyz", &rows);
        let place = Place {
            area: Rect::new(0, 1, 20, 7),
            bordered: true,
        };
        let (shown, cursor) = shown(&large, &rows, place);
        assert_eq!(shown[1], "│ klmnopqrstuvwxyz │");
        let cursor = cursor.map(|cursor| (cursor.column, cursor.row));
        assert_eq!(cursor, Some((18, 2)));
    }
}
