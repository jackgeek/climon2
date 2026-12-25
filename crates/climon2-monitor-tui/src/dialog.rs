//! How every dialog looks and where it sits (#1484; chrome.md, "Dialogs"):
//! the command palette, the sessions list, the key bindings screen, the
//! links dialog and confirmations share one gray rounded line round a box
//! on the drawer tint, the title in its top edge and the rules inside
//! joined to it; with chrome off there is no line, only a bold heading on
//! the tint. Each is centred on the host and never over the band, at most
//! as wide as its cap, otherwise as the host less a cell on each side, and
//! on a host too small even for that it fills the area under the band.
//! Each darkens what lies behind it first ([`crate::backdrop`]). Pure.
use crate::{
    backdrop::Backdrop,
    buttons::{self, Button, Foot},
    scroll_bar::{self, Scrolled},
    theme::Theme,
};
use climon2_monitor::truncate;
use ratatui::{
    buffer::Buffer,
    layout::{Margin, Rect},
    style::{Color, Modifier, Style},
    symbols::border::ROUNDED,
    text::Line,
    widgets::{Block, Clear, Paragraph, Widget},
};
use unicode_width::UnicodeWidthStr;

/// The least host columns and rows that keep a cell free on each side of a
/// dialog: smaller, the dialog fills the area under the band.
const ROOMY_COLS: u16 = 42;
const ROOMY_ROWS: u16 = 10;

/// How a dialog's title is drawn unless a setting styles it: bold, in the
/// default foreground.
pub(crate) const TITLE: Style = Style::new().fg(Color::Reset).add_modifier(Modifier::BOLD);

/// How wide a dialog capped at `cap` cells is on a host `cols` wide.
pub(crate) fn across(cols: u16, cap: u16) -> u16 {
    if cols < ROOMY_COLS {
        return cols;
    }
    cap.min(cols - 2)
}

/// The most rows a dialog capped at `cap` takes in `under`, the host's
/// rows below the band.
pub(crate) fn tallest(under: Rect, cap: u16) -> u16 {
    let rows = under.bottom();
    if rows < ROOMY_ROWS {
        return under.height;
    }
    cap.min(rows - 2).min(under.height)
}

/// A box of `width` by `height` centred on the host, whose rows below the
/// band are `under`, and kept inside them.
pub(crate) fn centred(under: Rect, (width, height): (u16, u16)) -> Rect {
    let (width, height) = (width.min(under.width), height.min(under.height));
    Rect {
        x: under.x + (under.width - width) / 2,
        y: under.y.max((under.bottom() - height) / 2),
        width,
        height,
    }
}

/// The rows a dialog's line, or its heading with none, takes from its box.
pub(crate) fn frame_rows(titled: bool, lined: bool) -> u16 {
    [u16::from(titled), 2][usize::from(lined)]
}

/// Where a dialog's content goes: `across` the box inside any line, which
/// a highlight or a list spans, and its `text`, a cell in on each side.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Inside {
    pub(crate) across: Rect,
    pub(crate) text: Rect,
}

/// The inside of the dialog drawn in `area`.
pub(crate) fn inside(area: Rect, titled: bool, lined: bool) -> Inside {
    let across = if lined {
        area.inner(Margin::new(1, 1))
    } else {
        let heading = u16::from(titled).min(area.height);
        Rect {
            y: area.y + heading,
            height: area.height - heading,
            ..area
        }
    };
    let text = across.inner(Margin::new(1, 0));
    Inside { across, text }
}

/// What every dialog is drawn with.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Look {
    /// Chrome on draws the line.
    pub(crate) lined: bool,
    /// The line's gray ([`crate::theme::Colours::dialog_line`]).
    pub(crate) line: Color,
    /// Its title: [`TITLE`], but for the sessions list's, which is a
    /// drawer's ([`Theme::drawer_title`]).
    pub(crate) title: Style,
    /// The drawers' background, if it can be made.
    pub(crate) tint: Option<Color>,
    /// What darkens the cells behind it.
    pub(crate) backdrop: Backdrop,
    /// The track of a scroll bar in it
    /// ([`crate::theme::Colours::track`]).
    pub(crate) track: Color,
}

impl Look {
    pub(crate) fn line(self) -> Style {
        Style::new().fg(self.line)
    }

    /// Draws an empty dialog in `area` over whatever `buffer` holds, which
    /// it darkens, titled `title` unless that is empty; returns where its
    /// content goes.
    pub(crate) fn draw(self, area: Rect, title: &str, buffer: &mut Buffer) -> Inside {
        // On a host too small for a dialog there is nothing to be behind.
        if !area.is_empty() {
            self.backdrop.behind_dialog(buffer);
        }
        self.panel(area, title, buffer)
    }

    /// [`Look::draw`] for a confirmation, which darkens less.
    pub(crate) fn ask(self, area: Rect, title: &str, buffer: &mut Buffer) -> Inside {
        if !area.is_empty() {
            self.backdrop.behind_confirmation(buffer);
        }
        self.panel(area, title, buffer)
    }

    /// Draws the [scroll bar](crate::scroll_bar) of a list whose rows in
    /// view are `list`, in the dialog's text: down the padding after them,
    /// which no text reaches.
    pub(crate) fn scroll_bar(self, list: Rect, scrolled: Scrolled, buffer: &mut Buffer) {
        let column = Rect {
            x: list.right(),
            width: u16::from(!list.is_empty()),
            ..list
        };
        scroll_bar::draw(column, scrolled, self.track, buffer);
    }

    /// The empty dialog alone.
    fn panel(self, area: Rect, title: &str, buffer: &mut Buffer) -> Inside {
        Clear.render(area, buffer);
        if let Some(tint) = self.tint {
            buffer.set_style(area, Style::new().bg(tint));
        }
        if self.lined {
            Block::bordered()
                .border_set(ROUNDED)
                .border_style(self.line())
                .render(area, buffer);
        }
        self.title(area, title, buffer);
        inside(area, !title.is_empty(), self.lined)
    }

    /// The `title`: in the top edge after `╭─`, a space each side, or
    /// on the first row a cell in without a line.
    fn title(self, area: Rect, title: &str, buffer: &mut Buffer) {
        let (lead, pad) = [(1, ""), (2, " ")][usize::from(self.lined)];
        let room = usize::from(area.width.saturating_sub(2 * lead));
        if title.is_empty() || area.height == 0 || room == 0 {
            return;
        }
        let title = format!("{pad}{title}{pad}");
        let title = truncate(&title, room);
        buffer.set_string(area.x + lead, area.y, title, self.title);
    }

    /// A rule across the dialog in `area` on host row `y`, joined to its
    /// line, or a cell in on each side without one.
    pub(crate) fn rule(self, area: Rect, y: u16, buffer: &mut Buffer) {
        let [left, right] = [[" ", " "], ["├", "┤"]][usize::from(self.lined)];
        let cells = usize::from(area.width.saturating_sub(2));
        let rule = format!("{left}{}{right}", "─".repeat(cells));
        buffer.set_stringn(area.x, y, rule, area.width.into(), self.line());
    }

    /// Draws a confirmation titled `title` saying `lines`, then after an
    /// empty line its buttons, centred on the host over whatever `buffer`
    /// holds, as wide and tall as they need and `under`, the host below the
    /// band, allows; returns where. The buttons keep the last row on a host
    /// too short for it all.
    pub(crate) fn confirm(
        self,
        (title, lines): (&str, Vec<Line<'static>>),
        (foot, buttons, theme): (&Foot, &[Button], Theme),
        under: Rect,
        buffer: &mut Buffer,
    ) -> Rect {
        let widths = lines.iter().map(Line::width);
        let widest = widths.chain([buttons::width(buttons)]).max();
        let widest = widest.unwrap_or_default();
        // The title has a space, a cell of the edge and a corner each side.
        let width = cells(widest.max(title.width() + 2)).saturating_add(self.sides());
        let height = cells(lines.len() + 2).saturating_add(frame_rows(true, self.lined));
        let area = centred(under, (width.min(across(under.width, width)), height));
        let content = self.ask(area, title, buffer);
        let row = last_row(content.text);
        let above = Rect {
            height: content.text.height - row.height,
            ..content.text
        };
        Paragraph::new(lines).render(above, buffer);
        foot.draw(buttons, theme, row, buffer);
        area
    }

    /// The columns beside a dialog's text: its padding and any line.
    fn sides(self) -> u16 {
        2 + 2 * u16::from(self.lined)
    }

    /// The most cells a line of a confirmation has in `under`.
    pub(crate) fn room(self, under: Rect) -> usize {
        let width = across(under.width, u16::MAX);
        usize::from(width.saturating_sub(self.sides()))
    }
}

/// The last row of `area`, if it has one.
pub(crate) fn last_row(area: Rect) -> Rect {
    let height = area.height.min(1);
    Rect {
        y: area.bottom() - height,
        height,
        ..area
    }
}

pub(crate) fn cells(count: usize) -> u16 {
    u16::try_from(count).unwrap_or(u16::MAX)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// How a dialog is drawn with chrome on, and with it off, on a host
    /// that reported no colours.
    pub(crate) const LINED: Look = Look {
        lined: true,
        line: Color::DarkGray,
        title: TITLE,
        tint: None,
        backdrop: Backdrop::NONE,
        track: Color::DarkGray,
    };
    pub(crate) const BARE: Look = Look {
        lined: false,
        ..LINED
    };

    /// A host `cols` by `rows` below a one-row band.
    fn below(cols: u16, rows: u16) -> Rect {
        Rect::new(0, 1, cols, rows - 1)
    }

    fn lines(buffer: &Buffer) -> Vec<String> {
        lines_of(buffer, buffer.area)
    }

    /// CHR-11 (pure supplement; chrome.md, "Dialogs"): a dialog is as wide
    /// as its cap, below it the host less a cell on each side, and on a
    /// host too small for that the whole width; its height likewise, never
    /// over the band.
    #[test]
    fn chr_11_a_dialog_takes_its_cap_then_the_host_less_a_cell_each_side() {
        let widths = [200, 75, 74, 73, 42, 41, 5].map(|cols| across(cols, 72));
        assert_eq!(widths, [72, 72, 72, 71, 40, 41, 5]);
        let heights = [40, 19, 18, 17, 10, 9, 4].map(|rows| tallest(below(80, rows), 16));
        assert_eq!(heights, [16, 16, 16, 15, 8, 8, 3]);
        // With every drawer hidden there is no band.
        assert_eq!(tallest(Rect::new(0, 0, 80, 10), 16), 8);
        assert_eq!(tallest(Rect::new(0, 0, 80, 9), 16), 9);
        assert_eq!(tallest(Rect::new(0, 5, 80, 6), 16), 6, "a deep band");
    }

    /// CHR-11 (pure supplement): it is centred on the host, an odd cell
    /// going right and down, unless that would cover the band.
    #[test]
    fn chr_11_a_dialog_is_centred_on_the_host_and_never_over_the_band() {
        let at = |size| centred(below(100, 30), size);
        assert_eq!(at((72, 16)), Rect::new(14, 7, 72, 16));
        assert_eq!(at((71, 15)), Rect::new(14, 7, 71, 15));
        assert_eq!(at((98, 28)), Rect::new(1, 1, 98, 28));
        assert_eq!(at((100, 29)), Rect::new(0, 1, 100, 29), "under the band");
        assert_eq!(at((300, 300)), Rect::new(0, 1, 100, 29));
        assert_eq!(centred(Rect::ZERO, (72, 16)), Rect::ZERO);
    }

    /// CHR-08 and CHR-11 (pure supplement): with chrome on one rounded line
    /// in the dialog's gray runs round the box, the bold title in its top
    /// edge in the default foreground, and a rule joins it; everything it
    /// covers is gone, on the tint.
    #[test]
    fn chr_11_the_line_is_rounded_with_the_title_in_it_and_the_rules_joined() {
        let host = Rect::new(0, 0, 16, 7);
        let area = Rect::new(1, 1, 14, 5);
        let mut buffer = Buffer::empty(host);
        for y in 0..7 {
            buffer.set_string(0, y, "x".repeat(16), Style::new().reversed());
        }
        let (gray, tint) = (Color::Rgb(9, 9, 9), Color::Rgb(1, 2, 3));
        let look = Look {
            line: gray,
            tint: Some(tint),
            ..LINED
        };
        let content = look.draw(area, "links", &mut buffer);
        look.rule(area, 3, &mut buffer);
        assert_eq!(
            lines(&buffer),
            [
                "xxxxxxxxxxxxxxxx",
                "x╭─ links ────╮x",
                "x│            │x",
                "x├────────────┤x",
                "x│            │x",
                "x╰────────────╯x",
                "xxxxxxxxxxxxxxxx",
            ]
        );
        let inside = Inside {
            across: Rect::new(2, 2, 12, 3),
            text: Rect::new(3, 2, 10, 3),
        };
        assert_eq!(content, inside);
        for cell in [(1, 1), (14, 1), (1, 2), (1, 3), (7, 3), (14, 5)] {
            assert_eq!(buffer[cell].fg, gray, "{cell:?}");
        }
        let title = &buffer[(4, 1)];
        assert_eq!((title.fg, title.modifier), (Color::Reset, Modifier::BOLD));
        for cell in area.positions() {
            assert_eq!(buffer[cell].bg, tint, "{cell:?}");
            assert!(!buffer[cell].modifier.contains(Modifier::REVERSED));
        }
        assert_eq!(buffer[(0, 3)].bg, Color::Reset);
    }

    /// CHR-08 (pure supplement): with chrome off a dialog has no line, only
    /// its bold heading a cell in, and its rules stop a cell short of its
    /// sides; an untitled one has no heading row.
    #[test]
    fn chr_08_without_chrome_a_bold_heading_replaces_the_line() {
        let area = Rect::new(0, 0, 12, 4);
        let mut buffer = Buffer::empty(area);
        let content = BARE.draw(area, "links", &mut buffer);
        BARE.rule(area, 2, &mut buffer);
        assert_eq!(
            lines(&buffer),
            [
                " links      ",
                "            ",
                " ────────── ",
                "            "
            ]
        );
        assert_eq!(buffer[(1, 0)].modifier, Modifier::BOLD);
        assert_eq!(content.across, Rect::new(0, 1, 12, 3));
        assert_eq!(content.text, Rect::new(1, 1, 10, 3));
        let untitled = BARE.draw(area, "", &mut buffer);
        assert_eq!(untitled.across, area);
        let rows = [(true, true), (false, true), (true, false), (false, false)];
        let rows = rows.map(|(titled, lined)| frame_rows(titled, lined));
        assert_eq!(rows, [2, 2, 1, 0]);
    }

    /// CHR-11 (pure supplement): a title too long for its dialog is cut
    /// with `…` inside the corners, and a dialog with no room for one, or
    /// no room at all, still draws.
    #[test]
    fn chr_11_a_title_is_cut_to_its_dialog() {
        let drawn = |look: Look, width: u16, height: u16| {
            let area = Rect::new(0, 0, width, height);
            let mut buffer = Buffer::empty(Rect::new(0, 0, 10, 3));
            look.draw(area, "key bindings", &mut buffer);
            lines(&buffer)
        };
        assert_eq!(drawn(LINED, 10, 3)[0], "╭─ key …─╮");
        assert_eq!(drawn(LINED, 4, 3)[0].trim_end(), "╭──╮");
        assert_eq!(drawn(BARE, 10, 3)[0], " key bin… ");
        assert_eq!(drawn(BARE, 10, 1)[0], " key bin… ", "its only row");
        assert_eq!(drawn(BARE, 3, 3)[0].trim(), "…", "its only cell");
        assert_eq!(drawn(BARE, 10, 0).concat().trim(), "");
        assert_eq!(drawn(LINED, 0, 0).concat().trim(), "");
    }

    /// CHR-11 (pure supplement): a confirmation is as wide as its longest
    /// line, or its title, and centred; on a narrower host it keeps a cell
    /// free on each side.
    #[test]
    fn chr_11_a_confirmation_is_as_wide_as_it_needs() {
        let asked = |look: Look, text: &str, (cols, rows): (u16, u16)| {
            let mut buffer = Buffer::empty(Rect::new(0, 0, cols, rows));
            let lines = vec![Line::from(text.to_owned())];
            let asked = (&Foot::new(0, 1), &[Button::new("Cancel")][..], plain());
            let area = look.confirm(("Reset all", lines), asked, below(cols, rows), &mut buffer);
            (area, lines_of(&buffer, area))
        };
        let (area, shown) = asked(LINED, "Reset every key?", (80, 24));
        assert_eq!(area, Rect::new(30, 9, 20, 5));
        assert_eq!(
            shown,
            [
                "╭─ Reset all ──────╮",
                "│ Reset every key? │",
                "│                  │",
                "│ [ Cancel ]       │",
                "╰──────────────────╯",
            ]
        );
        let (area, shown) = asked(BARE, "Reset every key?", (80, 24));
        assert_eq!(area, Rect::new(31, 10, 18, 4));
        assert_eq!(
            shown,
            [
                " Reset all        ",
                " Reset every key? ",
                "                  ",
                " [ Cancel ]       "
            ]
        );
        let (_, shown) = asked(LINED, "Sure?", (80, 24));
        assert_eq!(shown[0], "╭─ Reset all ─╮");
        let (area, _) = asked(LINED, &"x".repeat(90), (60, 24));
        assert_eq!((area.x, area.width), (1, 58));
        let rooms = [LINED, BARE].map(|look| look.room(below(60, 24)));
        assert_eq!(rooms, [54, 56]);
        assert_eq!(LINED.room(Rect::ZERO), 0);
    }

    fn plain() -> Theme {
        Theme::new(None)
    }

    /// CHR-11, LNK-05 and DRW-08 (pure supplement, #1486): a confirmation
    /// is as wide as its buttons need, and on a host too short for it all
    /// they keep its last row, under the lines that fit, or show nothing.
    #[test]
    fn chr_11_a_short_confirmation_keeps_its_buttons() {
        let asked = |rows: u16| {
            let mut buffer = Buffer::empty(Rect::new(0, 0, 40, rows));
            let lines = vec![Line::from("one"), Line::from("two")];
            let buttons = [Button::new("Cancel"), Button::danger("Remove")];
            let asked = (&Foot::new(0, 2), &buttons[..], plain());
            let under = Rect::new(0, 0, 40, rows);
            let area = LINED.confirm(("", lines), asked, under, &mut buffer);
            let shown = lines_of(&buffer, area);
            let lines = shown.iter().map(|line| line.trim_matches(['│', ' ']));
            lines.map(str::to_owned).collect::<Vec<_>>()
        };
        let edge = "─".repeat(23);
        let (top, bottom) = (format!("╭{edge}╮"), format!("╰{edge}╯"));
        let (top, bottom) = (top.as_str(), bottom.as_str());
        let buttons = "[ Cancel ] [ Remove ]";
        assert_eq!(asked(9), [top, "one", "two", "", buttons, bottom]);
        assert_eq!(asked(5), [top, "one", "two", buttons, bottom]);
        assert_eq!(asked(4), [top, "one", buttons, bottom]);
        assert_eq!(asked(3), [top, buttons, bottom]);
        assert_eq!(asked(2), [top, bottom]);
    }

    fn lines_of(buffer: &Buffer, area: Rect) -> Vec<String> {
        let row = |y| (area.x..area.right()).map(move |x| (x, y));
        (area.y..area.bottom())
            .map(|y| row(y).map(|cell| buffer[cell].symbol()).collect())
            .collect()
    }

    /// CHR-11 (pure supplement; chrome.md, "The backdrop"): a dialog darkens
    /// all it lies over by half and a confirmation by 40%, never itself;
    /// one with no room to be drawn darkens nothing.
    #[test]
    fn chr_11_a_dialog_darkens_what_it_lies_over_but_not_itself() {
        let host = Rect::new(0, 0, 13, 7);
        let look = Look {
            backdrop: Backdrop::of(crate::backdrop::tests::host()),
            ..LINED
        };
        let shown = |draw: &dyn Fn(&mut Buffer)| {
            let mut buffer = Buffer::empty(host);
            draw(&mut buffer);
            [(0, 0), (12, 6), (0, 3), (4, 3)].map(|cell: (u16, u16)| buffer[cell].bg)
        };
        let area = Rect::new(2, 1, 5, 3);
        let gray = |level| Color::Rgb(level, level, level);
        let around = |dark| [dark, dark, dark, Color::Reset];
        let drawn = shown(&|buffer| {
            look.draw(area, "", buffer);
        });
        assert_eq!(drawn, around(gray(50)));
        let asked = shown(&|buffer| {
            let asked = (&Foot::new(0, 1), &[Button::new("")][..], plain());
            look.confirm(("", Vec::new()), asked, host, buffer);
        });
        assert_eq!(asked, around(gray(60)));
        let nowhere = shown(&|buffer| {
            look.draw(Rect::ZERO, "", buffer);
            look.ask(Rect::ZERO, "", buffer);
        });
        assert_eq!(nowhere, [Color::Reset; 4]);
    }
}
