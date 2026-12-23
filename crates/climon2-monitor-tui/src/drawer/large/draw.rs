//! How the large sessions drawer is drawn (sessions-drawer.md, "Large
//! layout"): a [dialog](crate::dialog), the search on the first line
//! inside, a rule under it, one line per matching row with the status column, the machine
//! column while a relay is remembered and `name • title`, the name in the
//! session's colour; the highlighted row [highlighted](crate::highlight), a `▌` marking the selected session;
//! the highlighted row's annotations in the right half, split off by a
//! `│` in the dialog's line while there are 60 cells inside; and a hub monitor's
//! status strip, or why the search refused an edit, on the last line.
//! Pure.
use super::{Large, Parts};
use crate::{
    drawer::{Edge, Look, Place, coloured, frame},
    highlight::{Highlight, lit},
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
        separator(look, place, parts, buffer);
        self.list(look, parts.list, place, buffer);
        if let Some(pane) = parts.pane {
            divider(look, place, pane, buffer);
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
    /// column as wide as the widest status label, each padded with a space
    /// each side, then a space, a machine column as wide as the widest
    /// machine chip and a space while any row is remote, blank for a local
    /// session, then `name • title`, or an unnamed session's title alone.
    fn list(&self, look: &Look<'_>, list: Rect, place: Place, buffer: &mut Buffer) {
        let rows = look.rows;
        let labels: Vec<String> = rows.iter().map(label).collect();
        let status = widest(labels.iter().map(String::as_str));
        let chips: Vec<Option<String>> = rows.iter().map(chip).collect();
        let machine = widest(chips.iter().flatten().map(String::as_str));
        let matching = self.matching(rows);
        let first = self.first(matching.len(), place);
        for (line, row) in list.rows().zip(matching.into_iter().skip(first)) {
            let label = label(row);
            let chip = chip(row).unwrap_or_default();
            let column = Some(padded(&chip, machine)).filter(|_| machine != 0);
            let before = padded(&label, status);
            let columns = Columns {
                status: label.width(),
                chip: (before.width(), chip.width()),
                text: before + &column.unwrap_or_default(),
            };
            self.row(look, row, (line, &columns), buffer);
        }
    }

    /// One row on `line`, its status and machine `columns` before its
    /// label, the whole cut at its end: highlighted across `line`; its
    /// status label in its state's style alone; its machine's chip, which
    /// stands apart from the row whether that is brightened or reversed;
    /// any name in the session's colour; marked and its title bold while
    /// selected.
    fn row(
        &self,
        look: &Look<'_>,
        row: &View,
        (line, columns): (Rect, &Columns),
        buffer: &mut Buffer,
    ) {
        let Columns { status, chip, .. } = *columns;
        let columns = columns.text.as_str();
        let highlighted = self.highlight.as_ref() == Some(&row.id);
        let selected = look.selected == Some(&row.id);
        let highlight = highlighted.then(|| look.theme.drawer_highlight());
        let bold = [Modifier::empty(), Modifier::BOLD][usize::from(selected)];
        let after = Rect {
            x: line.x + 1,
            width: line.width.saturating_sub(1),
            ..line
        };
        let text = format!("{columns}{}", screen::named(&row.annotations, &row.label));
        let name = row.annotations.name.as_ref();
        let name = name.map_or(0, |name| name.as_str().width());
        let name = cells(after, columns.width(), name);
        let title = row.label.width();
        let title = cells(after, text.width().saturating_sub(title), title);
        let status = cells(after, 0, status);
        let chip = cells(after, chip.0, chip.1);
        let reversed = highlight.is_some_and(Highlight::reverses);
        lit(highlight, line, buffer, |buffer| {
            text_at(buffer, after, &text, Style::new());
            buffer.set_style(name, coloured(look.theme, &row.annotations));
            buffer.set_style(title, Style::new().add_modifier(bold));
            theme::restyle(buffer, status, look.theme.status(row.state));
            theme::restyle(buffer, chip, look.theme.machine(reversed));
            if selected {
                marker(look, line, buffer);
            }
        });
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

/// The selected session's `▌` in the drawer's first inner column, never
/// reversed, in the line of its frame.
fn marker(look: &Look<'_>, line: Rect, buffer: &mut Buffer) {
    let style = look.frame();
    theme::restyle(buffer, Rect { width: 1, ..line }, style);
    buffer.set_string(line.x, line.y, "▌", style);
}

/// The rule under the search, joined to the dialog's line while it has one
/// and to the divider with `┬`.
fn separator(look: &Look<'_>, place: Place, parts: Parts, buffer: &mut Buffer) {
    let area = parts.separator;
    if area.is_empty() {
        return;
    }
    let dialog = look.dialog(lined(place));
    dialog.rule(place.area, area.y, buffer);
    if let Some(pane) = parts.pane {
        buffer.set_string(pane.x - 1, area.y, "┬", dialog.line());
    }
}

/// The `│` left of `pane`, down the list, joined to the dialog's bottom
/// line with `┴` where it meets it.
fn divider(look: &Look<'_>, place: Place, pane: Rect, buffer: &mut Buffer) {
    let line = look.dialog(lined(place)).line();
    for y in pane.y..pane.bottom() {
        buffer.set_string(pane.x - 1, y, "│", line);
    }
    if lined(place) && pane.bottom() + 1 == place.area.bottom() {
        buffer.set_string(pane.x - 1, pane.bottom(), "┴", line);
    }
}

fn lined(place: Place) -> bool {
    matches!(place.edge, Edge::Dialog { lined: true })
}

/// What a row shows before its label: the `text` of its status and machine
/// columns, how many cells its status label takes from the start, and
/// where its machine's chip is, the cell it starts at and its cells.
struct Columns {
    text: String,
    status: usize,
    chip: (usize, usize),
}

/// A remote `row`'s machine as a chip; none for a local session, or while
/// no relay is remembered.
fn chip(row: &View) -> Option<String> {
    let machine = row.machine.as_deref()?;
    Some(machine)
        .filter(|machine| *machine != climon2_monitor::LOCAL)
        .and_then(|machine| theme::chip(machine, theme::CHIP_CELLS))
}

/// `row`'s status label as the list shows it: with a space each side.
fn label(row: &View) -> String {
    theme::padded(&row.status)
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
        let cells = unicode_width::UnicodeWidthChar::width(character).unwrap_or(0);
        if current.width() + cells > width.max(1) {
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
            edge: crate::drawer::Edge::Dialog { lined: true },
        };
        let look = Look {
            rows,
            theme: Theme::new(no_color.map(OsStr::new)),
            tint: None,
            line: ratatui::style::Color::DarkGray,
            selected: Some(&selected),
            keys: true,
            strip: None,
        };
        let mut buffer = Buffer::empty(place.area);
        large.render(&look, place, &mut buffer);
        buffer
    }

    /// What the list shows of each of `count` rows, after its machine
    /// column: the status label's 6 cells, the chip's 8 and a space after
    /// each, from the marker's column.
    fn labels(buffer: &Buffer, count: usize) -> Vec<String> {
        let shown = lines(buffer);
        let labels = shown[3..3 + count].iter().map(|line| {
            let line = line.split('│').nth(1).unwrap();
            line.chars().skip(17).collect::<String>().trim_end().into()
        });
        labels.collect()
    }

    /// The text of the list's row `row`, after its marker and status
    /// label, in the cells `kept` keeps.
    fn kept(buffer: &Buffer, row: u16, kept: impl Fn(&Cell) -> bool) -> String {
        let cells = (8..buffer.area.width - 1).map(|x| &buffer[(x, row + 3)]);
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
                "api • vim n…",
                "make test",
                "web • npm r…",
                "a title too…",
                "a-very-long…",
                "日本語 • 東…",
                "日本語日本…",
            ]
        );
        assert_eq!(
            shown(NARROW),
            [
                "api • vim notes.txt",
                "make test",
                "web • npm run dev",
                "a title too long for…",
                "a-very-long-session-…",
                "日本語 • 東京タワー",
                "日本語日本語日本語 •…",
            ]
        );
        let whole = lines(&drawn(&rows, 0, NARROW, None));
        assert_eq!(
            whole[5],
            format!("│  Idle   laptop  web • npm run dev{:4}│", "")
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
            (5, Color::Green, "a-very-long-session-…"),
        ];
        let buffer = drawn(&rows, 1, NARROW, None);
        for (row, colour, name) in names {
            let coloured = |cell: &Cell| cell.fg == colour;
            assert_eq!(kept(&buffer, row, coloured), name);
        }
        let label = |cell: &Cell| cell.fg == Color::Reset;
        assert_eq!(kept(&buffer, 0, label).trim(), "• vim notes.txt …");
        assert!(kept(&buffer, 2, label).contains("make test"));
        assert_eq!(buffer[(NARROW - 1, 8)].fg, Color::DarkGray, "the line");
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
            assert_eq!(bold(0), "vim notes.txt …");
            assert_eq!(bold(1), "");
            let reversed = |row| kept(&buffer, row, has(Modifier::REVERSED));
            assert_eq!(reversed(0), "");
            // The highlighted row is reversed but for its machine's chip.
            assert_eq!(reversed(1), format!("  web • top{:12}", ""));
            let chip = &buffer[(10, 4)];
            assert_eq!(chip.symbol(), "l");
            assert!(!has(Modifier::REVERSED)(chip), "its chip");
            let status = &buffer[(2, 4)];
            assert!(!has(Modifier::REVERSED)(status), "its status label");
        }
    }

    /// DRW-02 (pure supplement, large layout, #1477): where the host allows,
    /// the highlighted row is brightened across the list, the selected
    /// row's mark and its status label's fill with it, every character
    /// keeping its colour; no other row changes.
    #[test]
    fn the_highlighted_row_brightens_across_the_list() {
        use crate::theme::tests::{BRIGHT, BRIGHT_RUNNING, bright};
        let mut rows = annotated(&[
            ("local", "api", Some(Colour::Cyan), "vim"),
            ("local", "web", None, "top"),
        ]);
        rows[0].state = climon2_monitor::SessionState::Running;
        let large = Large::new((4096, false), &rows, Some(&id(0)));
        let place = Place {
            area: Rect::new(0, 0, 40, 6),
            edge: crate::drawer::Edge::Dialog { lined: true },
        };
        let look = Look {
            rows: &rows,
            theme: bright(),
            tint: Some(Color::Rgb(16, 16, 16)),
            line: Color::DarkGray,
            selected: Some(&id(0)),
            keys: false,
            strip: None,
        };
        let mut buffer = Buffer::empty(place.area);
        large.render(&look, place, &mut buffer);
        // The label's text is `Idle`, a space each side.
        for x in 1..39 {
            let wanted = [BRIGHT, BRIGHT_RUNNING][usize::from((2..8).contains(&x))];
            assert_eq!(buffer[(x, 3)].bg, wanted, "{x}");
            assert_eq!(buffer[(x, 4)].bg, Color::Rgb(16, 16, 16), "{x}");
        }
        assert_eq!(buffer[(0, 3)].bg, Color::Rgb(16, 16, 16), "the line");
        assert!(kept(&buffer, 0, |cell| cell.fg == Color::Cyan).contains("api"));
        assert!(!buffer[(30, 3)].modifier.contains(Modifier::REVERSED));
    }

    /// STA-10 and SEL-04 (pure supplement, large layout, #1474): a remote
    /// row's machine is a chip, reversed and padded, a local row's cell is
    /// blank, and no name or title is reversed, whatever it holds: a
    /// machine's name and `: `, padding, wide and combining characters. On
    /// the highlighted row the chip alone is not reversed. So with colour
    /// and in monochrome the chip is the one run drawn the other way about
    /// from its row. A chip is at most 16 cells.
    #[test]
    fn sta_10_only_a_remote_rows_machine_is_a_chip() {
        let rows = annotated(&[
            ("laptop", "web", Some(Colour::Green), "top"),
            ("local", "laptop: db", None, " laptop  psql"),
            ("local", " 東京 ", None, "laptop: e\u{301}a\u{300}"),
            (
                "a-machine-with-a-long-name",
                " laptop ",
                None,
                "laptop: vim",
            ),
        ]);
        let has = |modifier| move |cell: &Cell| cell.modifier.contains(modifier);
        for no_color in [None, Some("1")] {
            // The second row is highlighted, a local one.
            let plain = drawn(&rows, 1, 58, no_color);
            let reversed = |row| kept(&plain, row, has(Modifier::REVERSED));
            assert_eq!(reversed(0), " laptop ");
            assert_eq!(reversed(1).trim(), "laptop: db •  laptop  psql");
            assert_eq!(reversed(2), "");
            assert_eq!(reversed(3), " a-machine-wit… ");
            let shown = lines(&plain);
            assert!(
                shown[3].starts_with("│▌ Idle   laptop          web • top"),
                "{}",
                shown[3]
            );
            assert!(
                shown[4].starts_with("│  Idle                   laptop: db •  laptop  psql"),
                "{}",
                shown[4]
            );
            for highlight in 0..4 {
                let buffer = drawn(&rows, highlight, 58, no_color);
                let across = |row| kept(&buffer, row, |cell: &Cell| !has(Modifier::REVERSED)(cell));
                let chips = ["laptop", "", "", "a-machine-wit…"];
                let chip = chips[highlight];
                let apart = across(u16::try_from(highlight).unwrap());
                assert_eq!(apart.trim(), chip, "the highlighted row {highlight}");
            }
        }
    }

    /// LIM-13 and SEL-04 (pure supplement, #1214, #1474): on a host of 80
    /// columns, whose list has 30 cells, the widest status leaves a title of
    /// four cells whole beside a chip that names a machine in one, as the
    /// measurement harness names its relay to find its sessions here.
    #[test]
    fn lim_13_a_one_letter_machine_leaves_a_short_title_whole_at_80_columns() {
        let mut rows = annotated(&[("r", "", None, "r010"), ("r", "", None, "r006")]);
        rows[0].status = "Awaiting resources".to_owned();
        rows[1].status = "Running".to_owned();
        let shown = lines(&drawn(&rows, 0, 64, None));
        let list = |row: &str| row.split('│').nth(1).unwrap().to_owned();
        let listed = [&shown[3], &shown[4]].map(|row| list(row));
        let wanted = [
            "▌ Awaiting resources   r  r010",
            "  Running              r  r006",
        ];
        assert_eq!(listed, wanted);
    }

    /// STA-10 and DRW-02 (pure supplement, large layout, #1474, #1477): on a
    /// brightened row, which is not reversed, a remote row's chip stays
    /// reversed and is the one run that is; the name and title beside it lie
    /// on the row's brightened background, whatever they hold.
    #[test]
    fn sta_10_the_chip_stays_reversed_on_a_brightened_row() {
        use crate::theme::tests::{BRIGHT, bright};
        let rows = annotated(&[
            ("laptop", " laptop ", Some(Colour::Green), "laptop: top"),
            ("local", " laptop ", None, " laptop  psql"),
        ]);
        let area = Rect::new(0, 0, 58, 6);
        let place = Place {
            area,
            edge: crate::drawer::Edge::Dialog { lined: true },
        };
        for (highlighted, chip) in [(0, " laptop "), (1, "")] {
            let large = Large::new((4096, false), &rows, Some(&id(highlighted)));
            let look = Look {
                rows: &rows,
                theme: bright(),
                tint: None,
                line: Color::DarkGray,
                selected: Some(&id(highlighted)),
                keys: false,
                strip: None,
            };
            let mut buffer = Buffer::empty(area);
            large.render(&look, place, &mut buffer);
            let row = u16::try_from(highlighted).unwrap();
            let reversed = |cell: &Cell| cell.modifier.contains(Modifier::REVERSED);
            assert_eq!(kept(&buffer, row, reversed), chip);
            let beside = kept(&buffer, row, |cell| !reversed(cell) && cell.bg == BRIGHT);
            assert!(beside.contains(" laptop  • "), "{beside}");
        }
    }

    /// What `large` draws in `place` over `rows`, none selected, and the
    /// search's cursor.
    fn shown(large: &Large, rows: &[View], place: Place) -> (Vec<String>, Option<HostCursor>) {
        let look = Look {
            rows,
            theme: Theme::new(None),
            tint: None,
            line: ratatui::style::Color::DarkGray,
            selected: None,
            keys: true,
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
            area: Rect::new(0, 0, 61, 6),
            edge: crate::drawer::Edge::Dialog { lined: false },
        };
        let note_rows = |note: String| {
            let mut rows = rows(&[("Running", None, "Alpha")]);
            rows[0].annotations.note = Note::new(note);
            let large = Large::new((4096, false), &rows, None);
            let (shown, _) = shown(&large, &rows, place);
            [4, 5].map(|row| shown[row].split('│').nth(1).unwrap().to_owned())
        };
        let full = format!(" {}", "x".repeat(29));
        assert_eq!(note_rows("x".repeat(58)), [full.clone(), full.clone()]);
        let cut = format!(" {}…", "x".repeat(28));
        assert_eq!(note_rows("x".repeat(59)), [full, cut]);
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
            edge: crate::drawer::Edge::Dialog { lined: true },
        };
        let (shown, cursor) = shown(&large, &rows, place);
        assert_eq!(shown[1], "│ klmnopqrstuvwxyz │");
        let cursor = cursor.map(|cursor| (cursor.column, cursor.row));
        assert_eq!(cursor, Some((18, 2)));
    }
}
