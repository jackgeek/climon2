//! The buttons a dialog ends in (#1486; chrome.md, "Buttons"): one row of
//! `[ Name ]`, a space apart. Tab and Shift+Tab walk the dialog's fields,
//! or its list, then the buttons, and round again; Left and Right move
//! between buttons, stopping at the ends; Space or Enter presses the
//! focused one, and a click presses the one under it. The focused button is
//! bold on the highlight's fill. A row too wide for its dialog drops its key
//! letters, then whole buttons from its end, but never the focused one: a
//! button nobody can see is never the one a key presses.
use crate::{
    dialog::cells,
    highlight::lit,
    mouse::{Gesture, Mouse},
    press::{Press, press},
    router::Routed,
    theme::Theme,
};
use climon2_monitor::truncate;
use ratatui::{
    buffer::Buffer,
    layout::{Position, Rect},
    style::{Color, Style},
};
use std::cell::RefCell;
use unicode_width::UnicodeWidthStr;

/// The cells between two buttons.
const GAP: usize = 1;

/// One button.
#[derive(Clone, Debug)]
pub(crate) struct Button {
    /// The key that presses it wherever the focus is, shown before its
    /// name, if it has one.
    key: Option<String>,
    name: &'static str,
    /// What it does cannot be undone: it is red.
    danger: bool,
}

impl Button {
    pub(crate) const fn new(name: &'static str) -> Self {
        Self {
            key: None,
            name,
            danger: false,
        }
    }

    /// A button that does what cannot be undone.
    pub(crate) const fn danger(name: &'static str) -> Self {
        Self {
            key: None,
            name,
            danger: true,
        }
    }

    /// The button, pressed by `key` too wherever the focus is, if any.
    pub(crate) fn keyed(self, key: Option<String>) -> Self {
        Self { key, ..self }
    }

    /// `[ Name ]`, or while it is `keyed` `[ Key Name ]`.
    fn text(&self, keyed: bool) -> String {
        let key = self.key.as_ref().filter(|_| keyed);
        let key = key.map(|key| format!("{key} ")).unwrap_or_default();
        format!("[ {key}{} ]", self.name)
    }

    fn style(&self, theme: Theme, focused: bool) -> Style {
        let style = [Style::new(), theme.text(Color::Red)][usize::from(self.danger)];
        [style, style.bold()][usize::from(focused)]
    }
}

/// The buttons a row shows: each by its place among all of them, and its
/// text.
type Shown = Vec<(usize, String)>;

fn texts(buttons: &[Button], keyed: bool) -> Shown {
    let texts = buttons.iter().map(|button| button.text(keyed));
    texts.enumerate().collect()
}

/// The cells `shown` takes in a row.
fn across(shown: &Shown) -> usize {
    let texts: usize = shown.iter().map(|(_, text)| text.width()).sum();
    texts + GAP * shown.len().saturating_sub(1)
}

/// The cells a row of `buttons` takes with nothing dropped.
pub(crate) fn width(buttons: &[Button]) -> usize {
    across(&texts(buttons, true))
}

/// What a row `room` cells wide shows of `buttons`, the one at `focused`
/// always among them.
fn fitted(buttons: &[Button], focused: Option<usize>, room: usize) -> Shown {
    let mut shown = texts(buttons, width(buttons) <= room);
    while let Some(last) = surplus(&shown, focused).filter(|_| across(&shown) > room) {
        shown.remove(last);
    }
    shown
}

/// The next button of `shown` to drop: the last, but for the focused one.
fn surplus(shown: &Shown, focused: Option<usize>) -> Option<usize> {
    shown.iter().rposition(|(at, _)| Some(*at) != focused)
}

/// The button `press` moves the focus to from `button`: the one before for
/// Left, and for Right the one after, if there were always one.
fn beside(press: Press<'_>, button: usize) -> usize {
    match press {
        Press::Left => button.saturating_sub(1),
        Press::Right => button + 1,
        _ => button,
    }
}

/// The focus in a dialog that ends in buttons, and where the last frame
/// drew them.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Foot {
    /// The places the focus has before the buttons: a form's fields.
    fields: usize,
    buttons: usize,
    /// Where the focus is: a field, or from `fields` on a button.
    at: usize,
    /// Where each button is, by its place in the row; a dropped one is
    /// nowhere.
    drawn: RefCell<Vec<Rect>>,
}

impl Foot {
    /// `buttons` buttons after `fields` fields, the first of all focused:
    /// with no field that is the first button, a confirmation's Cancel.
    pub(crate) fn new(fields: usize, buttons: usize) -> Self {
        Self {
            fields,
            buttons,
            at: 0,
            drawn: RefCell::default(),
        }
    }

    /// The focused field, unless a button has the focus.
    pub(crate) fn field(&self) -> Option<usize> {
        (self.at < self.fields).then_some(self.at)
    }

    /// The focused button, unless a field has the focus.
    pub(crate) fn button(&self) -> Option<usize> {
        self.at.checked_sub(self.fields)
    }

    /// Whether `button` is the last, which in a form or a confirmation does
    /// what the dialog is for; any before it cancels.
    pub(crate) fn confirms(&self, button: usize) -> bool {
        button + 1 == self.buttons
    }

    /// There are now `buttons` buttons, and a focus on a button is on the
    /// one at `focused`. None is drawn yet.
    pub(crate) fn change(&mut self, buttons: usize, focused: Option<usize>) {
        self.buttons = buttons;
        self.at = focused.map_or(self.at, |button| self.fields + button);
        self.hide();
    }

    /// Takes a key: it moves the focus, or presses the focused button,
    /// which is returned. A field's own keys are left to it.
    pub(crate) fn press(&mut self, press: Press<'_>) -> Option<usize> {
        let stops = self.fields + self.buttons;
        match press {
            Press::Tab => self.at = (self.at + 1) % stops,
            Press::BackTab => self.at = (self.at + stops - 1) % stops,
            press => return self.on_button(press),
        }
        None
    }

    /// A key that means something on a button alone.
    fn on_button(&mut self, press: Press<'_>) -> Option<usize> {
        let button = self.button()?;
        self.at = self.fields + beside(press, button).min(self.buttons - 1);
        matches!(press, Press::Enter | Press::Space).then_some(button)
    }

    /// Takes a key or a mouse report: the button it presses, if any.
    pub(crate) fn input(&mut self, input: &Routed) -> Option<usize> {
        match input {
            Routed::Mouse(mouse) => self.click(*mouse),
            input => self.press(press(input)?),
        }
    }

    /// The button `mouse` presses, if it is a click on one the last frame
    /// showed.
    pub(crate) fn click(&self, mouse: Mouse) -> Option<usize> {
        let at = Position::from(mouse.host_cell());
        let drawn = self.drawn.borrow();
        let clicked = drawn.iter().position(|area| area.contains(at));
        clicked.filter(|_| mouse.gesture() == Gesture::Click)
    }

    /// This frame has not drawn the buttons, or not yet.
    pub(crate) fn hide(&self) {
        self.drawn.borrow_mut().clear();
    }

    /// Draws `buttons` from the left of `row`, one row of the dialog, or
    /// none on a host with no room for it.
    pub(crate) fn draw(&self, buttons: &[Button], theme: Theme, row: Rect, buffer: &mut Buffer) {
        self.hide();
        if row.is_empty() {
            return;
        }
        let mut drawn = vec![Rect::ZERO; buttons.len()];
        let room = row.width.into();
        let mut x = row.x;
        for (at, text) in fitted(buttons, self.button(), room) {
            // Only the focused button, alone in the row, can be too wide.
            let text = truncate(&text, room);
            let area = Rect::new(x, row.y, cells(text.width()), 1);
            let focused = self.button() == Some(at);
            let highlight = focused.then(|| theme.drawer_highlight());
            let style = buttons[at].style(theme, focused);
            lit(highlight, area, buffer, |buffer| {
                buffer.set_string(area.x, area.y, &text, style);
            });
            drawn[at] = area;
            x = area.right() + cells(GAP);
        }
        self.drawn.replace(drawn);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::tests::{BRIGHT, bright};
    use ratatui::style::Modifier;

    /// Three buttons, the last without a key.
    fn buttons() -> [Button; 3] {
        let keyed = |key: &str, button: Button| button.keyed(Some(key.to_owned()));
        [
            keyed("P", Button::new("Pair")),
            keyed("Del", Button::danger("Forget")),
            Button::new("Close"),
        ]
    }

    /// The row drawn `cols` wide on the second row of a host, two cells in.
    fn drawn(foot: &Foot, cols: u16) -> Buffer {
        let mut buffer = Buffer::empty(Rect::new(0, 0, cols + 4, 3));
        let row = Rect::new(2, 1, cols, 1);
        foot.draw(&buttons(), bright(), row, &mut buffer);
        buffer
    }

    fn line(buffer: &Buffer) -> String {
        let row = (0..buffer.area.width).map(|x| buffer[(x, 1)].symbol());
        row.collect::<String>().trim().to_owned()
    }

    /// A foot with no field and the focus on `button`.
    fn focused(button: usize) -> Foot {
        let mut foot = Foot::new(0, 3);
        for _ in 0..button {
            assert_eq!(foot.press(Press::Tab), None);
        }
        foot
    }

    fn click(column: u16, row: u16) -> Mouse {
        Mouse {
            code: 0,
            column: column + 1,
            row: row + 1,
            released: false,
        }
    }

    /// LNK-05 (pure supplement, #1486; chrome.md, "Buttons"): the focus
    /// starts on the first field, or without one on the first button; Tab
    /// and Shift+Tab walk every field, then every button, and round. Left
    /// and Right move between buttons alone, stopping at the ends; Enter
    /// and Space press the focused button, and in a field do nothing here.
    #[test]
    fn lnk_05_the_focus_walks_the_fields_then_the_buttons() {
        let places = |foot: &Foot| (foot.field(), foot.button());
        let mut foot = Foot::new(2, 3);
        let round = [
            (Some(0), None),
            (Some(1), None),
            (None, Some(0)),
            (None, Some(1)),
            (None, Some(2)),
        ];
        for place in round.iter().chain(&round[..1]) {
            assert_eq!(places(&foot), *place);
            assert_eq!(foot.press(Press::Tab), None);
        }
        assert_eq!(foot.press(Press::BackTab), None);
        for place in [round[0], round[4], round[3], round[2], round[1]] {
            assert_eq!(places(&foot), place);
            assert_eq!(foot.press(Press::BackTab), None);
        }
        assert_eq!(places(&foot), round[0]);
        for press in [Press::Right, Press::Left, Press::Enter, Press::Space] {
            assert_eq!(foot.press(press), None);
            assert_eq!(places(&foot), round[0], "{press:?} is the field's");
        }

        let mut foot = Foot::new(1, 3);
        foot.press(Press::Tab);
        for (press, button) in [
            (Press::Left, 0),
            (Press::Right, 1),
            (Press::Right, 2),
            (Press::Right, 2),
            (Press::Text(b" "), 2),
            (Press::Up, 2),
            (Press::Left, 1),
        ] {
            assert_eq!(foot.press(press), None);
            assert_eq!(places(&foot), (None, Some(button)));
        }
        for press in [Press::Enter, Press::Space] {
            assert_eq!(foot.press(press), Some(1));
        }
        assert_eq!([0, 1, 2].map(|at| foot.confirms(at)), [false, false, true]);
        assert_eq!(places(&Foot::new(0, 2)), (None, Some(0)));
    }

    /// LNK-05 (pure supplement, #1486; chrome.md, "Buttons"): a row too
    /// wide drops every key letter first, then whole buttons from its end;
    /// the focused one always shows, cut when it alone is too wide.
    #[test]
    fn lnk_05_a_row_too_wide_drops_its_key_letters_then_buttons() {
        let whole = "[ P Pair ] [ Del Forget ] [ Close ]";
        assert_eq!(width(&buttons()), whole.len());
        let shown = |button: usize, cols: u16| line(&drawn(&focused(button), cols));
        assert_eq!(shown(0, 35), whole);
        let plain = "[ Pair ] [ Forget ] [ Close ]";
        assert_eq!([shown(0, 34), shown(0, 29)], [plain; 2]);
        assert_eq!([shown(0, 28), shown(0, 19)], ["[ Pair ] [ Forget ]"; 2]);
        assert_eq!([shown(0, 18), shown(0, 8)], ["[ Pair ]"; 2]);
        assert_eq!(shown(0, 5), "[ Pa…");
        assert_eq!(shown(2, 28), "[ Pair ] [ Close ]");
        assert_eq!(shown(2, 17), "[ Close ]");
        assert_eq!(shown(1, 18), "[ Forget ]");
        let field = Foot::new(1, 3);
        assert_eq!(line(&drawn(&field, 18)), "[ Pair ]");
        assert_eq!(line(&drawn(&field, 7)), "", "none fits");
    }

    /// LNK-06 (pure supplement, #1486): a click presses the button drawn
    /// under it and no other: not one that was dropped, not the cells
    /// beside or between, and nothing once the row is hidden or has no
    /// room.
    #[test]
    fn lnk_06_a_click_presses_the_button_under_it() {
        let foot = focused(2);
        assert_eq!(foot.click(click(2, 1)), None, "nothing drawn yet");
        drawn(&foot, 28);
        let row: Vec<_> = (0..24).map(|column| foot.click(click(column, 1))).collect();
        let mut wanted = vec![None; 24];
        wanted[2..10].fill(Some(0));
        wanted[11..20].fill(Some(2));
        assert_eq!(row, wanted);
        assert_eq!(foot.click(click(2, 0)), None);
        assert_eq!(foot.click(click(0, 0)), None, "a dropped one is nowhere");
        let released = Mouse {
            released: true,
            ..click(2, 1)
        };
        assert_eq!(foot.click(released), None);
        let mut buffer = Buffer::empty(Rect::new(0, 0, 4, 1));
        foot.draw(&buttons(), bright(), Rect::new(0, 1, 4, 0), &mut buffer);
        assert_eq!(buffer, Buffer::empty(buffer.area));
        assert_eq!(foot.click(click(2, 1)), None, "no room");
        drawn(&foot, 28);
        foot.hide();
        assert_eq!(foot.click(click(2, 1)), None, "hidden");
    }

    /// LNK-05 and DRW-08 (pure supplement, #1486): only the focused button
    /// is bold on the highlight's fill, from bracket to bracket, or
    /// reversed where the host does not allow the fill; the button that
    /// cannot be undone is red, focused or not, and in monochrome is not.
    #[test]
    fn lnk_05_the_focused_button_is_bold_on_the_highlight() {
        let look = |theme: Theme, button: usize| {
            let mut buffer = Buffer::empty(Rect::new(0, 0, 40, 1));
            focused(button).draw(&buttons(), theme, buffer.area, &mut buffer);
            // Pair's ends, the gap, Forget's ends, the gap and Close's ends.
            [0, 9, 10, 11, 24, 25, 26, 34].map(|x: u16| {
                let cell = &buffer[(x, 0)];
                (cell.fg, cell.bg, cell.modifier)
            })
        };
        let cell = |fg, bg, modifier| (fg, bg, modifier);
        let (none, bold) = (Modifier::empty(), Modifier::BOLD);
        let plain = cell(Color::Reset, Color::Reset, none);
        let red = cell(Color::Red, Color::Reset, none);
        let lit = |fg| cell(fg, BRIGHT, bold);
        let on = lit(Color::Reset);
        assert_eq!(
            look(bright(), 0),
            [on, on, plain, red, red, plain, plain, plain]
        );
        let on = lit(Color::Red);
        assert_eq!(
            look(bright(), 1),
            [plain, plain, plain, on, on, plain, plain, plain]
        );
        let reversed = bold | Modifier::REVERSED;
        let on = cell(Color::Red, Color::Reset, reversed);
        assert_eq!(look(Theme::new(None), 1)[2..6], [plain, on, on, plain]);
        let on = cell(Color::Reset, Color::Reset, reversed);
        let monochrome = Theme::new(Some("1".as_ref()));
        assert_eq!(look(monochrome, 1)[2..6], [plain, on, on, plain]);
        assert_eq!(look(monochrome, 0)[3], plain);
    }
}
