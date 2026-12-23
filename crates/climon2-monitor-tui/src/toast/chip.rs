//! The machine chip in a toast (#1474; chrome.md, "The machine chip"): a
//! toast that names a machine draws it as a chip before its text, from the
//! machine it was given and never from that text. Pure.

use super::{Lines, Text};
use crate::theme::{self, Theme};
use ratatui::style::{Color, Style};
use unicode_width::UnicodeWidthStr;

impl Lines {
    /// The chip that names the machine in `room` cells, and the cells it
    /// takes with the space after it: none for a toast that names none.
    pub(super) fn chip(&self, room: usize) -> (Option<String>, usize) {
        let chip = self
            .machine
            .as_deref()
            .and_then(|name| theme::chip(name, room));
        let cells = chip.as_ref().map_or(0, |chip| chip.width() + 1);
        (chip, cells)
    }
}

/// The chip's style in a toast whose text shows as `text` in the colour
/// `colour`: `tui.theme.machine`, fading with the text.
pub(super) fn chip_style(text: Text, colour: Color, theme: Theme) -> Style {
    let style = theme.machine(false);
    match text {
        Text::Faded => style.fg(colour),
        _ => style,
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{showing, toast};
    use super::super::{WIDTH_PERCENT, render, size};
    use super::*;
    use crate::theme::Colours;
    use climon2_monitor::toast::{Kind, Timings};
    use ratatui::{buffer::Buffer, layout::Rect};

    /// The toast saying `lines` as it holds, `width` cells wide where it
    /// has that much to say, on a host of `colours`: its text row's cells.
    fn held(lines: &Lines, width: u16, colours: &Colours) -> Vec<ratatui::buffer::Cell> {
        row(lines, width, colours, 1)
    }

    /// [`held`], for the toast's row `y`.
    fn row(lines: &Lines, width: u16, colours: &Colours, y: u16) -> Vec<ratatui::buffer::Cell> {
        let shown = toast(Kind::Notice, "x");
        let showing = showing(&shown, 400, None, Timings::default());
        let viewport = Rect::new(0, 0, width * 100 / WIDTH_PERCENT, 6);
        let (width, height) = size(lines, viewport);
        let mut buffer = Buffer::empty(viewport);
        let rect = Rect::new(0, 0, width, height);
        render(
            (&showing, lines),
            rect,
            (Color::DarkGray, colours),
            &mut buffer,
        );
        (1..width - 1).map(|x| buffer[(x, y)].clone()).collect()
    }

    /// The text of `cells`, and of those drawn reversed.
    fn reversed(cells: &[ratatui::buffer::Cell]) -> (String, String) {
        let reversed = |cell: &&ratatui::buffer::Cell| {
            cell.modifier.contains(ratatui::style::Modifier::REVERSED)
        };
        let text = |cells: Vec<&ratatui::buffer::Cell>| {
            cells.iter().map(|cell| cell.symbol()).collect::<String>()
        };
        (
            text(cells.iter().collect()),
            text(cells.iter().filter(reversed).collect()),
        )
    }

    /// STA-10 and TST-05 (pure supplement, #1474): a toast draws its
    /// machine as a chip, reversed and padded, then a space, then its text
    /// plain, with colour and in monochrome; text that holds a machine's
    /// name, `: ` or padding, wide and combining characters included, is
    /// never reversed, and a toast that names no machine has no reversed
    /// cell. The toast is as wide as the chip, the space and the text.
    #[test]
    fn sta_10_a_toast_draws_only_its_machine_as_a_chip() {
        let said = |machine: Option<&str>, first: &str| Lines {
            machine: machine.map(str::to_owned),
            first: first.to_owned(),
            ..Lines::default()
        };
        for no_color in [None, Some(std::ffi::OsStr::new("1"))] {
            let colours = Colours::new(no_color);
            let remote = held(&said(Some("laptop"), "web • npm run dev"), 60, &colours);
            assert_eq!(
                reversed(&remote),
                (
                    "  laptop  web • npm run dev ".to_owned(),
                    " laptop ".to_owned()
                )
            );
            for hostile in [
                "laptop: web",
                " laptop  web",
                " 東京タワー  web",
                " e\u{301}a\u{300}  web",
                "\u{1b}[7m laptop \u{1b}[0m web",
            ] {
                let local = held(&said(None, hostile), 60, &colours);
                assert_eq!(reversed(&local).1, "", "{hostile:?}");
                let beside = held(&said(Some("yak"), hostile), 60, &colours);
                assert_eq!(reversed(&beside).1, " yak ", "{hostile:?}");
            }
        }
        let colours = Colours::new(None);
        let wide = held(&said(Some("東京"), "é"), 60, &colours);
        assert_eq!(reversed(&wide).1, " 東京 ");
        assert_eq!(wide.len(), 2 + 6 + 1 + 1);
        // Cut to its room: the chip first whole, then the text; a toast too
        // narrow for the chip cuts the machine's name.
        let cut = held(&said(Some("laptop"), "web • npm run dev"), 20, &colours);
        assert_eq!(
            reversed(&cut),
            ("  laptop  web • … ".to_owned(), " laptop ".to_owned())
        );
        let narrow = held(&said(Some("a-long-machine-name"), "web"), 12, &colours);
        assert_eq!(
            reversed(&narrow),
            ("  a-lon…  ".to_owned(), " a-lon… ".to_owned())
        );
    }

    /// TST-05 and CLP-01 (pure supplement, #1474): a copy too large keeps
    /// its information line under the first, from the toast's own left
    /// edge and not after the chip, plain, and cut to the toast's room.
    #[test]
    fn tst_05_the_line_under_a_chip_starts_at_the_toasts_edge() {
        let colours = Colours::new(None);
        let lines = Lines {
            machine: Some("yak".to_owned()),
            first: "a: copy too large".to_owned(),
            second: Some("the previous copy is still available".to_owned()),
            ..Lines::default()
        };
        assert_eq!(
            reversed(&row(&lines, 60, &colours, 1)),
            (
                format!("  yak  a: copy too large{:14}", ""),
                " yak ".to_owned()
            )
        );
        assert_eq!(
            reversed(&row(&lines, 60, &colours, 2)),
            (
                " the previous copy is still available ".to_owned(),
                String::new()
            )
        );
        let cut = reversed(&row(&lines, 20, &colours, 2));
        assert_eq!(cut, (" the previous co… ".to_owned(), String::new()));
    }

    /// STA-10 (pure supplement, #1474): the chip in a toast takes
    /// `tui.theme.machine`, and fades with the toast's text.
    #[test]
    fn sta_10_a_toasts_chip_is_styled_by_the_setting_and_fades_with_its_text() {
        let theme = Theme::new(None);
        let shown = theme.machine(false);
        assert_eq!(chip_style(Text::Shown, Color::Red, theme), shown);
        assert_eq!(chip_style(Text::Hidden, Color::Red, theme), shown);
        assert_eq!(
            chip_style(Text::Faded, Color::Red, theme),
            shown.fg(Color::Red)
        );
    }
}
