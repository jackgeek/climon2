//! One row of the status drawer or bar (chrome.md, "Too narrow" and
//! "Widths"): its items, where each goes, which a narrow row drops or
//! cuts, and drawing them in their own styles. Pure.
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
}

impl Item {
    pub(super) fn new(text: impl Into<String>, width: Width) -> Self {
        Self {
            text: text.into(),
            style: Style::new(),
            width,
            marks: Vec::new(),
            spot: None,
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
}

pub(super) fn cells(text: &str) -> u16 {
    u16::try_from(text.width()).unwrap_or(u16::MAX)
}

/// Where each item kept goes on a row `width` cells wide: its first
/// column and its width. Items are dropped from the end of the list, one
/// at a time, until the rest fit, three spaces apart; when the first alone
/// does not fit it is cut to the row (chrome.md, "Too narrow"). Items
/// before a `Rest` item go from the left edge, items after it against the
/// right edge, and the `Rest` item takes what lies between, if anything.
pub(super) fn fit(items: &[Item], width: u16) -> Vec<(usize, u16, u16)> {
    let items = &items[..kept(items, width)];
    let rest = items.iter().position(|item| item.width == Width::Rest);
    let (left, right) = items.split_at(rest.unwrap_or(items.len()));
    let mut placed = Vec::new();
    let mut x = 0;
    for (index, needs) in left.iter().filter_map(Item::needs).enumerate() {
        let cells = needs.min(width.saturating_sub(x));
        placed.push((index, x, cells));
        x += cells + GAP;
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

/// How many of `items`, from the first, a row `width` cells wide keeps:
/// items go from the end, one at a time, until the rest fit, and the
/// first stays even alone.
pub(super) fn kept(items: &[Item], width: u16) -> usize {
    (1..=items.len())
        .rev()
        .find(|kept| needs(&items[..*kept]) <= width)
        .unwrap_or(items.len().min(1))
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

/// `items` for a row `width` cells wide: where the links slot does not fit
/// whole, the items after it go, and then it gives up what follows its
/// marks, unless the setting gives its width (chrome.md, "Too narrow").
fn narrowed(mut items: Vec<Item>, width: u16) -> Vec<Item> {
    let slot = |item: &Item| !item.marks.is_empty() && item.width == Width::Natural;
    if let Some(at) = items.iter().position(slot)
        && needs(&items[..=at]) > width
    {
        items.truncate(at + 1);
        let item = &mut items[at];
        item.text = item.text.chars().take(item.marks.len()).collect();
    }
    items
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

/// Gives the cells `area` of an item `style` over the row's. On a reversed
/// row a style of its own, such as a status label's, replaces the row's.
fn styled(buffer: &mut Buffer, area: Rect, style: Style) {
    let row = buffer.cell(area.as_position());
    let reversed = row.is_some_and(|cell| cell.modifier.contains(Modifier::REVERSED));
    if reversed && style != Style::new() {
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
    /// narrow a border loses the hint first, then cuts the label from its
    /// end with `…`; too narrow an inside row loses its items from the end,
    /// the error taking only what is left, and the first alone is cut.
    #[test]
    fn too_narrow_a_drawer_drops_the_hint_then_cuts_the_label() {
        let status = Status {
            error: Some("connection refused"),
            links: links(),
            ..running()
        };
        let top = |width| drawer(&status, width).remove(0);
        assert_eq!(top(46), "╭─ api • vim notes.txt ─── Ctrl+P: commands ─╮");
        assert_eq!(top(45), "╭─ api • vim notes.txt ─────────────────────╮");
        assert_eq!(top(25), "╭─ api • vim notes.txt ─╮");
        assert_eq!(top(24), "╭─ api • vim notes.t… ─╮");
        assert_eq!(top(9), "╭─ ap… ─╮");
        let inside = |width| drawer(&status, width).remove(1);
        assert_eq!(
            inside(81),
            "│  Running             Controlling       Direct     connection refused   ○● yak │"
        );
        assert_eq!(
            inside(60),
            "│  Running             Controlling       Direct     ○● yak │"
        );
        assert_eq!(
            inside(56),
            "│  Running             Controlling       Direct     ○● │"
        );
        assert_eq!(
            inside(55),
            "│  Running             Controlling       Direct     c │"
        );
        assert_eq!(
            inside(51),
            "│  Running             Controlling       Direct   │"
        );
        assert_eq!(
            inside(50),
            "│  Running             Controlling               │"
        );
        assert_eq!(inside(15), "│  Running    │");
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
                "vim      Cont…   connection refused    …   Ctrl+P: commands{}",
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
        assert_eq!(bar(&status, 39), "api • vim   Direct     Ctrl+P: commands");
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

    /// CHR-15 (pure supplement): the top border loses its items from the
    /// end of the list first, the hint keeping its place on the right.
    #[test]
    fn too_narrow_a_set_border_drops_the_items_listed_last() {
        let items = [
            entry(StatusItemKind::PaletteHint, None),
            entry(StatusItemKind::Label, None),
        ];
        let status = Status {
            label: "vim".to_owned(),
            items: Some(&items),
            ..running()
        };
        assert_eq!(drawer(&status, 30)[0], "╭─ vim ─── Ctrl+P: commands ─╮");
        assert_eq!(drawer(&status, 29)[0], "╭──────── Ctrl+P: commands ─╮");
    }
}
