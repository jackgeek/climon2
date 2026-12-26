//! One row of the band's header or the status bar (chrome.md, "Too narrow"
//! and "Widths"): its items, where each goes, which a narrow row drops,
//! shortens or cuts, and drawing them in their own styles. Pure.
use super::*;

/// How an item takes its row's cells.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Width {
    /// Exactly this many, padded or cut with `…`.
    Cells(u16),
    /// As many as its content needs.
    Natural,
    /// What the items around it leave, clipped; it never makes a row too
    /// narrow.
    Rest,
}

/// One item of a row, against the left edge or, after a `Rest` item, the
/// right.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Item {
    pub(super) text: String,
    pub(super) style: Style,
    pub(super) width: Width,
    /// The styles of the marks it starts with, one cell each, over its
    /// own: the links slot's.
    pub(super) marks: Vec<Style>,
    /// What a click on it does, if anything.
    pub(super) spot: Option<Spot>,
    /// What it shows once it has to give way, before it goes: the links
    /// slot's marks, and the pending-prefix cue's `prefix…`.
    pub(super) short: Option<String>,
    /// Whether it never goes: the pending-prefix cue.
    pub(super) stays: bool,
    /// Whether it is the control slot, of which [`whole`] is asked.
    pub(super) control: bool,
}

impl Item {
    pub(super) fn new(text: impl Into<String>, width: Width) -> Self {
        Self {
            text: text.into(),
            style: Style::new(),
            width,
            marks: Vec::new(),
            spot: None,
            short: None,
            stays: false,
            control: false,
        }
    }

    pub(super) fn spot(self, spot: Spot) -> Self {
        Self {
            spot: Some(spot),
            ..self
        }
    }

    /// The cells it needs to fit, unless it takes the rest.
    pub(super) fn needs(&self) -> Option<u16> {
        match self.width {
            Width::Cells(cells) => Some(cells),
            Width::Natural => Some(cells(&self.text)),
            Width::Rest => None,
        }
    }

    /// Shows its short text, if it has one, in place of the whole.
    fn shorten(&mut self) {
        if let Some(short) = self.short.take() {
            self.text = short;
        }
    }

    /// Whether it goes from a row that has no room for it.
    fn goes(&self) -> bool {
        !self.stays && self.width != Width::Rest
    }
}

pub(super) fn cells(text: &str) -> u16 {
    u16::try_from(text.width()).unwrap_or(u16::MAX)
}

/// Where each item goes on a row `width` cells wide: its first column and
/// its width, three spaces apart. Items before a `Rest` item go from the
/// left edge, items after it against the right edge, and the `Rest` item
/// takes what lies between, if anything.
fn fit(items: &[Item], width: u16) -> Vec<(usize, u16, u16)> {
    let rest = items.iter().position(|item| item.width == Width::Rest);
    let (left, right) = items.split_at(rest.unwrap_or(items.len()));
    let mut placed = Vec::new();
    let mut x = 0;
    for (index, needs) in left.iter().filter_map(Item::needs).enumerate() {
        let cells = needs.min(width.saturating_sub(x));
        placed.push((index, x, cells));
        x = (x + cells + GAP).min(width);
    }
    let mut end = width;
    let mut after = Vec::new();
    for (offset, item) in right.iter().enumerate().rev() {
        // The `Rest` item itself, the first, needs none.
        let Some(cells) = item.needs() else { continue };
        end -= cells;
        after.push((left.len() + offset, end, cells));
        end = end.saturating_sub(GAP);
    }
    placed.extend(rest.map(|rest| (rest, x, end.saturating_sub(x))));
    placed.extend(after.into_iter().rev());
    placed
}

/// The cells `items` need, three spaces apart: a `Rest` item needs none,
/// nor a gap of its own.
fn needs(items: &[Item]) -> u16 {
    let sized: Vec<u16> = items.iter().filter_map(Item::needs).collect();
    let gaps = u16::try_from(sized.len().saturating_sub(1)).unwrap_or(u16::MAX);
    sized.iter().fold(gaps.saturating_mul(GAP), |sum, cells| {
        sum.saturating_add(*cells)
    })
}

/// `items` as a row `width` cells wide has room for them (chrome.md, "Too
/// narrow"). Those after a `Rest` item give way to its text first: the
/// hint goes, then that text. The others then have their turn from the end
/// of the list, one at a time, until the rest fit: each gives up all but
/// its short text, if it has one, and then goes, but for the first item
/// and the pending-prefix cue, which stay. Last, the first item is cut to
/// what the cue leaves of the row.
fn narrowed(mut items: Vec<Item>, width: u16) -> Vec<Item> {
    yield_to_rest(&mut items, width);
    for index in (0..items.len()).rev() {
        give_way(&mut items, index, width);
    }
    cut_first(&mut items, width);
    items.retain(|item| item.width != Width::Cells(0));
    items
}

/// Drops the hint from `items` unless a `Rest` item's text fits whole on a
/// row `width` cells wide, and then that text unless the others fit.
fn yield_to_rest(items: &mut Vec<Item>, width: u16) {
    let rest = |item: &Item| item.width == Width::Rest;
    if wanted(items) > width && items.iter().any(rest) {
        items.retain(|item| item.spot != Some(Spot::Hint));
    }
    if needs(items) > width {
        let resting = items.iter_mut().filter(|item| rest(item));
        resting.for_each(|item| item.text.clear());
    }
}

/// The turn of the item at `index` to give way on a row `width` cells
/// wide, while the items do not fit.
fn give_way(items: &mut Vec<Item>, index: usize, width: u16) {
    if needs(items) > width {
        items[index].shorten();
    }
    if needs(items) > width && index > 0 && items[index].goes() {
        items.remove(index);
    }
}

/// Cuts the first of `items` to what those that stayed beside it leave of
/// a row `width` cells wide.
fn cut_first(items: &mut [Item], width: u16) {
    let [first, others @ ..] = items else {
        return;
    };
    let beside = needs(others);
    if let Some(cells) = first.needs().filter(|_| beside > 0) {
        first.width = Width::Cells(cells.min(width.saturating_sub(beside + GAP)));
    }
}

/// The cells `items` need for all their text, a `Rest` item's too.
fn wanted(items: &[Item]) -> u16 {
    let rest = items.iter().filter(|item| item.width == Width::Rest);
    let text = rest.map(|item| cells(&item.text)).sum();
    let gap = [0, GAP][usize::from(text > 0)];
    needs(items).saturating_add(text).saturating_add(gap)
}

/// Draws `items` on the row `area`, as [`narrowed`] and [`fit`] place them,
/// each in its own style. Returns where each item a click acts on was
/// drawn.
pub(super) fn draw(buffer: &mut Buffer, area: Rect, items: Vec<Item>) -> Vec<(Spot, Rect)> {
    let items = narrowed(items, area.width);
    let mut spots = Vec::new();
    for (index, x, cells) in fit(&items, area.width) {
        let item = &items[index];
        // The error is clipped; any other item is cut with `…`.
        let text = match item.width {
            Width::Rest => std::borrow::Cow::Borrowed(item.text.as_str()),
            _ => truncate(&item.text, cells.into()),
        };
        let x = area.x + x;
        let (end, _) = buffer.set_stringn(x, area.y, &text, cells.into(), Style::new());
        let area = Rect::new(x, area.y, end - x, 1);
        styled(buffer, area, item.style);
        marked(buffer, area, (&text, &item.marks));
        spots.extend(item.spot.map(|spot| (spot, area)));
    }
    spots
}

/// Whether [`draw`] shows the control slot's text whole on a row `width`
/// cells wide: the slot is among `items`, the row has not dropped it, and
/// its cells hold all of its text.
pub(super) fn whole(items: Vec<Item>, width: u16) -> bool {
    let items = narrowed(items, width);
    let shown = |(index, _, held): (usize, u16, u16)| {
        let item: &Item = &items[index];
        item.control && held >= cells(&item.text)
    };
    fit(&items, width).into_iter().any(shown)
}

/// Gives each mark that `text`, drawn in `area`, starts with its own style
/// of `marks`; the `…` of a cut is no mark.
fn marked(buffer: &mut Buffer, area: Rect, (text, marks): (&str, &[Style])) {
    let drawn = text.chars().take_while(|mark| *mark != '…');
    for ((_, style), x) in drawn.zip(marks).zip(area.x..) {
        let mark = Rect {
            x,
            width: 1,
            ..area
        };
        styled(buffer, mark, *style);
    }
}

/// How the pending-prefix cue is drawn, over its row's own style.
pub(super) const CUE: Style = Style::new().add_modifier(Modifier::BOLD);

/// Gives the cells `area` of an item `style` over the row's. On a reversed
/// row a style of its own, such as a status label's, replaces the row's.
fn styled(buffer: &mut Buffer, area: Rect, style: Style) {
    let row = buffer.cell(area.as_position());
    let reversed = row.is_some_and(|cell| cell.modifier.contains(Modifier::REVERSED));
    if reversed && ![Style::new(), CUE].contains(&style) {
        theme::restyle(buffer, area, style);
    } else {
        buffer.set_style(area, style);
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::*;
    use super::*;

    /// CHR-02 and CHR-13 (pure supplement; chrome.md, "Too narrow"): too
    /// narrow a row loses its items from the end, the error taking only
    /// what is left, and the first alone is cut.
    #[test]
    fn too_narrow_a_row_drops_its_last_items_then_cuts_the_first() {
        let status = Status {
            label: "vim".to_owned(),
            error: Some("refused"),
            links: links(),
            hint: None,
            ..running()
        };
        for (width, shown) in [
            (
                72,
                "vim    Running             Controlling       Direct     refused   ○● yak",
            ),
            (
                62,
                "vim    Running             Controlling       Direct     ○● yak",
            ),
            (53, "vim    Running             Controlling       Direct"),
            (52, "vim    Running             Controlling"),
            (10, "vim"),
            (2, "v…"),
        ] {
            assert_eq!(bar(&status, width).trim_end(), shown, "{width}");
        }
    }

    /// CHR-02 (pure supplement; chrome.md, "Too narrow"): items that fit
    /// exactly keep everything: the hint beside a `Rest` item with no text,
    /// and that item's text once the hint is gone.
    #[test]
    fn chr_02_items_that_fit_exactly_give_up_nothing() {
        let label = Item::new("vim", Width::Natural);
        let hint = Item::new("Ctrl+P", Width::Natural).spot(Spot::Hint);
        let mut items = vec![label.clone(), Item::new("", Width::Rest), hint];
        let whole = items.clone();
        yield_to_rest(&mut items, 3 + GAP + 6);
        assert_eq!(items, whole);
        let mut items = vec![label, Item::new("refused", Width::Rest)];
        let whole = items.clone();
        yield_to_rest(&mut items, 3);
        assert_eq!(items, whole);
        yield_to_rest(&mut items, 2);
        assert_eq!(items[1].text, "", "they do not fit");
    }

    /// #658: a status label wider than the slot's 18 cells with its
    /// padding, a Windows NTSTATUS or an 18-cell label (#1473), widens the
    /// slot to show it whole, the error giving up the cells it takes.
    #[test]
    fn a_status_wider_than_its_slot_shows_whole() {
        let status = |label| Status {
            label: "vim".to_owned(),
            status: Some((label, SessionState::FailedExit)),
            error: Some("connection refused"),
            hint: None,
            ..running()
        };
        assert_eq!(
            bar(&status("Failed (0xC000013A)"), 75),
            "vim    Failed (0xC000013A)    Controlling       Direct     connection refus"
        );
        assert_eq!(
            bar(&status("Failed (signal 15)"), 75),
            "vim    Failed (signal 15)    Controlling       Direct     connection refuse"
        );
    }

    /// CHR-14 (pure supplement; chrome.md, "Widths"): a set width is
    /// exactly its cells, shorter content padded and longer cut with `…`;
    /// a percentage is of the whole bar, rounded down and at least 1 cell.
    #[test]
    fn a_set_width_pads_or_cuts_its_item_to_exactly_its_cells() {
        let items = [
            entry(StatusItemKind::Label, Some(SetWidth::Cells(6))),
            entry(StatusItemKind::Control, Some(SetWidth::Cells(5))),
            entry(StatusItemKind::Error, Some(SetWidth::Percent(25))),
            entry(StatusItemKind::KeyMode, Some(SetWidth::Percent(1))),
            entry(StatusItemKind::PaletteHint, None),
        ];
        let status = Status {
            label: "vim".to_owned(),
            error: Some("connection refused"),
            items: Some(&items),
            ..running()
        };
        assert_eq!(
            bar(&status, 50),
            "vim      Cont…   connection …   …                 "
        );
        assert_eq!(
            bar(&status, 79),
            format!(
                "vim      Cont…   connection refused    …   Ctrl+P: Commands{}",
                " ".repeat(20)
            )
        );
    }

    /// CHR-15 (pure supplement; chrome.md, "Too narrow"): with the setting,
    /// items go from the end of the list first, one at a time, until the
    /// rest fit; the first alone is cut with `…`.
    #[test]
    fn too_narrow_a_set_bar_drops_items_from_the_end() {
        let items = [
            entry(StatusItemKind::Label, None),
            entry(StatusItemKind::KeyMode, Some(SetWidth::Cells(8))),
            entry(StatusItemKind::PaletteHint, None),
        ];
        let status = Status {
            label: "api • vim".to_owned(),
            items: Some(&items),
            ..running()
        };
        assert_eq!(bar(&status, 39), "api • vim   Direct     Ctrl+P: Commands");
        assert_eq!(bar(&status, 38), "api • vim   Direct                    ");
        assert_eq!(bar(&status, 20), "api • vim   Direct  ");
        assert_eq!(bar(&status, 19), "api • vim          ");
        assert_eq!(bar(&status, 5), "api …");
        assert_eq!(
            bar(
                &Status {
                    items: Some(&[]),
                    ..status
                },
                5
            ),
            "     "
        );
    }

    /// CHR-15 (pure supplement): a bar listed with its hint first keeps the
    /// hint and loses the label, listed last.
    #[test]
    fn too_narrow_a_set_bar_keeps_the_hint_listed_first() {
        let items = [
            entry(StatusItemKind::PaletteHint, None),
            entry(StatusItemKind::Label, None),
        ];
        let status = Status {
            label: "vim".to_owned(),
            items: Some(&items),
            ..running()
        };
        assert_eq!(bar(&status, 22), "Ctrl+P: Commands   vim");
        assert_eq!(bar(&status, 21).trim_end(), "Ctrl+P: Commands");
    }

    /// Each different row that `status`'s bar shows as it narrows from
    /// `from` cells to 1, with the width it first shows at, its ends
    /// trimmed.
    fn narrowing(status: &Status<'_>, from: u16) -> Vec<(u16, String)> {
        let mut rows: Vec<(u16, String)> = Vec::new();
        for width in (1..=from).rev() {
            let row = bar(status, width).trim_end().to_owned();
            assert!(row.width() <= usize::from(width), "{row:?} in {width}");
            let squeezed = row.split_whitespace().collect::<Vec<_>>().join(" ");
            if rows.last().is_none_or(|(_, last)| *last != squeezed) {
                rows.push((width, squeezed));
            }
        }
        rows
    }

    fn listed(rows: &[(u16, &str)]) -> Vec<(u16, String)> {
        let owned = |(width, row): &(u16, &str)| (*width, (*row).to_owned());
        rows.iter().map(owned).collect()
    }

    /// CHR-02 and CHR-13 (pure supplement; chrome.md, "Too narrow"): too
    /// narrow a header loses the hint first, as soon as the error does not
    /// fit whole; then the error, clipped; then what follows the links
    /// slot's marks, and the marks; then the key mode, the control and the
    /// status; and last the label is cut, its title before its name.
    #[test]
    fn chr_02_too_narrow_a_header_drops_the_hint_the_error_then_the_links() {
        let status = Status {
            label: "api • vim".to_owned(),
            error: Some("no"),
            links: links(),
            ..running()
        };
        let rows = narrowing(&status, 100);
        let expected = [
            (
                100,
                "api • vim Running Controlling Direct no ○● yak Ctrl+P: Commands",
            ),
            (91, "api • vim Running Controlling Direct no ○● yak"),
            (72, "api • vim Running Controlling Direct n ○● yak"),
            (71, "api • vim Running Controlling Direct ○● yak"),
            (67, "api • vim Running Controlling Direct ○●"),
            (63, "api • vim Running Controlling Direct"),
            (58, "api • vim Running Controlling"),
            (47, "api • vim Running"),
            (29, "api • vim"),
            (8, "api • v…"),
            (7, "api • …"),
            (6, "api •…"),
            (5, "api …"),
            (4, "api…"),
            (3, "ap…"),
            (2, "a…"),
            (1, "…"),
        ];
        assert_eq!(rows, listed(&expected));
    }

    /// KEY-15 and CHR-02 (pure supplement; chrome.md, "The pending-prefix
    /// cue"): while the prefix waits the key mode's slot is the cue's
    /// width; a narrow header drops its other items as ever, the cue
    /// giving up the mode's name in the key mode's turn, and then never
    /// goes: the label is cut beside it, and gone it stays alone.
    #[test]
    fn key_15_the_cue_never_goes_from_a_narrow_header() {
        let status = Status {
            label: "api • vim".to_owned(),
            links: links(),
            waiting: true,
            ..running()
        };
        let rows = narrowing(&status, 100);
        let expected = [
            (
                100,
                "api • vim Running Controlling Direct · prefix… ○● yak Ctrl+P: Commands",
            ),
            (94, "api • vim Running Controlling Direct · prefix… ○● yak"),
            (75, "api • vim Running Controlling Direct · prefix… ○●"),
            (71, "api • vim Running Controlling Direct · prefix…"),
            (66, "api • vim Running Controlling prefix…"),
            (57, "api • vim Running prefix…"),
            (39, "api • vim prefix…"),
            (18, "api • v… prefix…"),
            (17, "api • … prefix…"),
            (16, "api •… prefix…"),
            (15, "api … prefix…"),
            (14, "api… prefix…"),
            (13, "ap… prefix…"),
            (12, "a… prefix…"),
            (11, "… prefix…"),
            (10, "prefix…"),
            (6, "prefi…"),
            (5, "pref…"),
            (4, "pre…"),
            (3, "pr…"),
            (2, "p…"),
            (1, "…"),
        ];
        assert_eq!(rows, listed(&expected));
        let prefixed = Status {
            mode: "Prefixed",
            ..status
        };
        assert!(bar(&prefixed, 100).contains("   Prefixed · prefix…   "));
    }

    /// KEY-15 and CHR-15 (pure supplement): with the setting the others go
    /// from the end of the list, the cue staying where it is listed; a key
    /// mode of a set width shows the cue in exactly its cells, `prefix…`
    /// where the whole does not fit; left out, there is no cue.
    #[test]
    fn key_15_a_listed_key_mode_shows_the_cue_and_stays() {
        let cue = |width| {
            [
                entry(StatusItemKind::Label, None),
                entry(StatusItemKind::KeyMode, width),
                entry(StatusItemKind::PaletteHint, None),
            ]
        };
        fn status(items: &[StatusItem]) -> Status<'_> {
            Status {
                label: "vim".to_owned(),
                waiting: true,
                items: Some(items),
                ..running()
            }
        }
        let natural = cue(None);
        let status_of = |width: u16| bar(&status(&natural), width).trim_end().to_owned();
        assert_eq!(status_of(41), "vim   Direct · prefix…   Ctrl+P: Commands");
        assert_eq!(status_of(40), "vim   Direct · prefix…");
        assert_eq!(status_of(22), "vim   Direct · prefix…");
        assert_eq!(status_of(21), "vim   prefix…");
        assert_eq!(status_of(12), "v…   prefix…");
        for (cells, row) in [
            (18, "vim   Direct · prefix…     Ctrl+P: Commands"),
            (16, "vim   Direct · prefix…   Ctrl+P: Commands"),
            (15, "vim   prefix…           Ctrl+P: Commands"),
            (8, "vim   prefix…    Ctrl+P: Commands"),
            (5, "vim   pref…   Ctrl+P: Commands"),
        ] {
            let set = cue(Some(SetWidth::Cells(cells)));
            assert_eq!(bar(&status(&set), 60).trim_end(), row, "{cells}");
        }
        let first = [
            entry(StatusItemKind::KeyMode, None),
            entry(StatusItemKind::Label, None),
        ];
        assert_eq!(bar(&status(&first), 22), "Direct · prefix…   vim");
        assert_eq!(bar(&status(&first), 21).trim_end(), "Direct · prefix…");
        assert_eq!(bar(&status(&first), 15).trim_end(), "prefix…");
        let without = [entry(StatusItemKind::Label, None)];
        assert_eq!(bar(&status(&without), 40).trim_end(), "vim");
    }

    /// CHR-02 and KEY-15 (pure supplement; chrome.md, "Too narrow"): one
    /// cell counts as any other: the hint goes for an error of one cell
    /// that has no room beside it, and a cue set to one cell stays, the
    /// label cut beside it.
    #[test]
    fn chr_02_an_item_of_one_cell_keeps_its_place() {
        let status = Status {
            label: "v".to_owned(),
            error: Some("!"),
            ..running()
        };
        assert!(bar(&status, 74).ends_with("Direct     !   Ctrl+P: Commands"));
        assert!(bar(&status, 73).trim_end().ends_with("Direct     !"));
        let items = [
            entry(StatusItemKind::Label, None),
            entry(StatusItemKind::KeyMode, Some(SetWidth::Cells(1))),
        ];
        let waiting = Status {
            label: "notes".to_owned(),
            waiting: true,
            items: Some(&items),
            ..running()
        };
        assert_eq!(bar(&waiting, 7), "no…   …");
    }

    /// KEY-15 (pure supplement): the cue is bold in the key mode's colour,
    /// over the status bar's tint, or on a reversed bar in that style alone
    /// (#2054), and nothing else is.
    #[test]
    fn key_15_the_cue_is_bold_in_the_bars_own_look() {
        let status = Status {
            label: "vim".to_owned(),
            status: None,
            waiting: true,
            ..running()
        };
        let area = Rect::new(0, 0, 70, 1);
        for (tint, plain) in [
            (Some(Color::Blue), Modifier::empty()),
            (None, Modifier::REVERSED),
        ] {
            let mut buffer = Buffer::empty(area);
            status.bar(&mut buffer, area, (Theme::new(None), tint));
            let looks = |bold: bool| -> String {
                let cue = [plain, Modifier::BOLD][usize::from(bold)];
                let cells = (0..70).map(|x| &buffer[(x, 0)]);
                cells
                    .filter(|cell| cell.modifier == cue)
                    .map(|cell| cell.symbol())
                    .collect()
            };
            assert_eq!(looks(true), "Direct · prefix…", "{tint:?}");
            assert_eq!(looks(false).chars().count(), 54);
            assert_eq!(buffer[(50, 0)].bg, tint.unwrap_or(Color::Reset));
        }
    }
}
