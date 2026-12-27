//! The text selection the user holds, and the gesture that makes one
//! (#1505, #1506; text-selection.md, "Gestures", "Rows and history", "What
//! ends a text selection"). A press starts a gesture: a drag from it
//! selects, by cells, or by words or lines after a double or a triple
//! click, and held past the top or bottom edge it asks for history to
//! scroll, a row each [`PACE`]. Time is the caller's: nothing here reads a
//! clock. Pure.
use super::units::Unit;
use super::{Copy, Lines, Shape, TextSelection, tie::REACH};
use crate::mouse::{Cell, Edge, Mouse, Reach, Stroke};
use std::hash::RandomState;
use std::time::{Duration, Instant};

/// A press this long after the one before it, or sooner, on the same cell,
/// counts on from it: a double click, then a triple click.
pub(crate) const WINDOW: Duration = Duration::from_millis(500);
/// How long a drag held past an edge waits between one row of history and
/// the next.
pub(crate) const PACE: Duration = Duration::from_millis(50);

/// The left button's gesture, from its press until its release.
struct Gesture<T> {
    /// The session it is on.
    home: T,
    /// What a drag extends by.
    unit: Unit,
    /// What the press selected: a drag selects from it. None once that
    /// means nothing.
    origin: Option<TextSelection>,
    /// The canvas cell the drag has reached.
    cell: Cell,
    /// The edge the drag is held past, and when it next scrolls a row; at
    /// once where no time is set.
    edge: Option<(Edge, Option<Instant>)>,
    /// Whether the drag has been on a row that is no edge: only then has
    /// it reached a first or last row that is one, and not begun on it.
    roamed: bool,
}

impl<T> Gesture<T> {
    /// The text selection from the press to where the drag has reached, as
    /// `lines` show it: a rectangle between the two cells, or a run from
    /// the first cell of the two units to the last.
    fn reached(&self, lines: &Lines<'_>, hasher: &RandomState) -> Option<TextSelection> {
        let origin = self.origin.as_ref()?;
        let (first, last) = self.unit.ends(lines, lines.point(self.cell));
        let ends = match origin.shape {
            Shape::Rectangle => (origin.anchor, first),
            Shape::Run => (origin.anchor.min(first), origin.head.max(last)),
        };
        TextSelection::tied(origin.shape, ends, lines, hasher)
    }
}

/// The text selection and the gesture that may yet drag one out, each with
/// the session it is on, `T`.
pub(crate) struct Selecting<T> {
    gesture: Option<Gesture<T>>,
    selection: Option<(T, TextSelection)>,
    /// The last left press the text selection took: when, on which canvas
    /// cell, and its count.
    clicked: Option<(Instant, Cell, u8)>,
    /// What this run's prints are keyed by.
    hasher: RandomState,
}

impl<T> Default for Selecting<T> {
    fn default() -> Self {
        Self {
            gesture: None,
            selection: None,
            clicked: None,
            hasher: RandomState::new(),
        }
    }
}

impl<T: Clone + PartialEq> Selecting<T> {
    /// Whether `mouse`, a report in the session's area, is the text
    /// selection's and not the session's program's (text-selection.md, "Who
    /// owns a press"). A press is, only while the program takes no mouse
    /// reports, `off`, whatever is held with it and however many clicks it
    /// makes; any other report is while it is `within` a gesture whose
    /// press was.
    pub(crate) fn owns(&self, mouse: Mouse, within: bool, off: bool) -> bool {
        if mouse.pressed() {
            return off;
        }
        within && self.gesture.is_some()
    }

    /// Whether `mouse` carries on the gesture under way: its drag or its
    /// release.
    pub(crate) fn follows(&self, mouse: Mouse) -> bool {
        let follows = matches!(mouse.stroke(), Stroke::Drag | Stroke::Release);
        follows && self.gesture.is_some()
    }

    /// Learns of `mouse`, any report, before it goes anywhere: a button
    /// going down ends the gesture under way, and the left button going
    /// down, wherever it lands, ends the text selection too.
    pub(crate) fn pressing(&mut self, mouse: Mouse) {
        if matches!(mouse.stroke(), Stroke::Press { .. }) {
            self.selection = None;
        }
        if mouse.pressed() {
            self.gesture = None;
        }
    }

    /// Ends the text selection and the gesture that could make another.
    pub(crate) fn end(&mut self) {
        self.selection = None;
        self.gesture = None;
    }

    /// Takes `mouse`, a report the text selection [owns](Self::owns), at
    /// `cell` of the canvas of session `home`, which shows `lines`, at
    /// `now`. The left button's press ends any text selection; a second
    /// within [`WINDOW`] on the same cell selects the word there and a
    /// third the logical line. Its drag selects from the press to `cell`: a
    /// run, extended by what the press selected, or with Alt held at a
    /// single press a rectangle. The right button's press ends the text
    /// selection, and returns its [copy](Self::copy).
    pub(crate) fn report(
        &mut self,
        mouse: Mouse,
        cell: Cell,
        (home, lines): (&T, &Lines<'_>),
        now: Instant,
    ) -> Option<Copy> {
        match mouse.stroke() {
            Stroke::Press { alt } => self.press(alt, (cell, now), (home, lines)),
            Stroke::Copy => return self.copy(home, lines),
            held => self.held(held, cell, (home, lines)),
        }
        None
    }

    /// What follows a press: its drag reaches `cell`, or its release ends
    /// the gesture.
    fn held(&mut self, stroke: Stroke, cell: Cell, (home, lines): (&T, &Lines<'_>)) {
        match stroke {
            Stroke::Drag => self.drag(cell, home, lines),
            Stroke::Release => self.gesture = None,
            _ => {}
        }
    }

    /// How many clicks a press at `now` on `cell` makes with those before
    /// it: after three, one again.
    fn clicks(&mut self, now: Instant, cell: Cell) -> u8 {
        let before = self
            .clicked
            .filter(|(at, on, _)| *on == cell && now.saturating_duration_since(*at) <= WINDOW);
        let clicks = before.map_or(1, |(_, _, clicks)| clicks % 3 + 1);
        self.clicked = Some((now, cell, clicks));
        clicks
    }

    /// The left button went down: the gesture begins, and a double or a
    /// triple click selects its word or its line at once.
    fn press(&mut self, alt: bool, (cell, now): (Cell, Instant), (home, lines): (&T, &Lines<'_>)) {
        let unit = Unit::of(self.clicks(now, cell));
        let shape = [Shape::Run, Shape::Rectangle][usize::from(alt && unit == Unit::Cell)];
        let ends = unit.ends(lines, lines.point(cell));
        let origin = TextSelection::tied(shape, ends, lines, &self.hasher);
        let selected = origin.clone().filter(|_| unit != Unit::Cell);
        self.selection = selected.map(|selection| (home.clone(), selection));
        self.gesture = Some(Gesture {
            home: home.clone(),
            unit,
            origin,
            cell,
            edge: None,
            roamed: false,
        });
    }

    /// The drag of the gesture reaches `cell` of session `home`.
    fn drag(&mut self, cell: Cell, home: &T, lines: &Lines<'_>) {
        if let Some(gesture) = &mut self.gesture {
            gesture.cell = cell;
        }
        self.reach(home, lines);
    }

    /// Selects from the press to where the drag has reached, as session
    /// `home` shows it in `lines` now: after a drag moved, or history
    /// scrolled under one held still.
    pub(crate) fn reach(&mut self, home: &T, lines: &Lines<'_>) {
        self.keep(Some((home, lines)));
        let gesture = self
            .gesture
            .as_ref()
            .filter(|gesture| gesture.home == *home);
        let reached = gesture.and_then(|gesture| gesture.reached(lines, &self.hasher));
        if let Some(selection) = reached {
            self.selection = Some((home.clone(), selection));
        }
    }

    /// Says where the drag is among the rows of the session's area: past an
    /// edge, on a row that is one, or inside. Coming to an edge scrolls at
    /// once; staying there keeps the pace. A first or last row that is an
    /// edge counts only once the drag has been on a row between them, so a
    /// press there, and a drag along that row, scroll nothing.
    pub(crate) fn strayed(&mut self, reach: Reach) {
        let Some(gesture) = &mut self.gesture else {
            return;
        };
        gesture.roamed |= reach == Reach::Inside;
        let edge = match reach {
            Reach::Inside => None,
            Reach::Past(edge) => Some(edge),
            Reach::Onto(edge) => Some(edge).filter(|_| gesture.roamed),
        };
        let held = gesture.edge.filter(|(past, _)| Some(*past) == edge);
        gesture.edge = held.or(edge.map(|edge| (edge, None)));
    }

    /// The rows of history to scroll at `now` for a drag held past an edge:
    /// one back past the top, one forward past the bottom, and none until
    /// [`PACE`] after the last. The caller scrolls, then has the drag
    /// [reach](Self::reach) again.
    pub(crate) fn creep(&mut self, now: Instant) -> Option<isize> {
        let gesture = self.gesture.as_mut()?;
        let (edge, due) = gesture.edge.filter(|_| gesture.origin.is_some())?;
        if due.is_some_and(|due| now < due) {
            return None;
        }
        gesture.edge = Some((edge, Some(now + PACE)));
        Some(edge.rows())
    }

    /// Keeps the text selection, and what the gesture's press selected,
    /// only while they still mean something (text-selection.md, "What ends
    /// a text selection"): `shown` is the session showing, with its lines.
    /// Another session showing, or none, ends them; so do a resize, a
    /// selected cell that shows something else and lines that left history.
    /// Lines that only scrolled keep them, moved with their lines.
    pub(crate) fn keep(&mut self, shown: Option<(&T, &Lines<'_>)>) {
        let hasher = &self.hasher;
        let kept = |on: &T, selection: TextSelection| {
            let (_, lines) = shown.filter(|(home, _)| *home == on)?;
            selection.kept(lines, hasher, REACH)
        };
        let selection = self.selection.take();
        self.selection =
            selection.and_then(|(on, selection)| kept(&on, selection).map(|kept| (on, kept)));
        if let Some(gesture) = &mut self.gesture {
            let origin = gesture.origin.take();
            gesture.origin = origin.and_then(|origin| kept(&gesture.home, origin));
        }
    }

    /// Ends the text selection, and returns its copy if it is on `home`,
    /// still shows in `lines` what was selected, and holds any text. The
    /// one way to a copy: a right-click and a command both ask here.
    pub(crate) fn copy(&mut self, home: &T, lines: &Lines<'_>) -> Option<Copy> {
        self.keep(Some((home, lines)));
        let (_, selection) = self.selection.take()?;
        selection.copy(lines)
    }

    /// The text selection to draw while session `home` shows.
    pub(crate) fn shown(&self, home: Option<&T>) -> Option<&TextSelection> {
        let selection = self.selection.as_ref();
        let shown = selection.filter(|(on, _)| Some(on) == home);
        shown.map(|(_, selection)| selection)
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{ALT, DRAG, PRESS, RIGHT, cell, model, mouse, text};
    use super::*;
    use climon2_vt::{Geometry, Limits, Model, Parser};

    const fn ms(ms: u64) -> Duration {
        Duration::from_millis(ms)
    }

    /// A clock the test moves, and a text selection of session 1 told its
    /// reports at that clock's time.
    struct Bench {
        selecting: Selecting<u8>,
        now: Instant,
    }

    impl Bench {
        fn new() -> Self {
            Self {
                selecting: Selecting::default(),
                now: climon2_platform::clock::epoch(),
            }
        }

        /// Reports a mouse report with button code `code` at canvas `cell`
        /// of `model`, as the interface does.
        fn report(&mut self, model: &Model, code: u16, at: Cell) -> Option<Copy> {
            let view = model.view();
            let mouse = mouse(code & !128, code & 128 != 0);
            self.selecting.pressing(mouse);
            self.selecting
                .report(mouse, at, (&1, &Lines::of(&view)), self.now)
        }

        /// A press at `at`, `after` the report before it.
        fn press(&mut self, model: &Model, after: Duration, at: Cell) {
            self.now += after;
            assert_eq!(self.report(model, PRESS, at), None);
        }

        /// `clicks` presses at `at`, each with its release, at one time.
        fn click(&mut self, model: &Model, clicks: usize, at: Cell) {
            for _ in 0..clicks {
                self.press(model, ms(0), at);
                self.report(model, RELEASE, at);
            }
        }

        fn keep(&mut self, model: &Model) {
            let view = model.view();
            self.selecting.keep(Some((&1, &Lines::of(&view))));
        }

        /// What a copy of the text selection would hold, leaving it be.
        fn selected(&self, model: &Model) -> Option<Copy> {
            let view = model.view();
            let selection = self.selecting.shown(Some(&1))?;
            selection.copy(&Lines::of(&view))
        }

        /// The marks of the text selection on `model`'s canvas.
        fn marks(&self, model: &Model) -> Option<Vec<(u16, u16, u16)>> {
            let view = model.view();
            let selection = self.selecting.shown(Some(&1))?;
            Some(selection.marks(&Lines::of(&view)))
        }

        fn copy(&mut self, model: &Model) -> Option<Copy> {
            let view = model.view();
            self.selecting.copy(&1, &Lines::of(&view))
        }
    }

    /// The left button's release: its code with the release's mark.
    const RELEASE: u16 = 128;

    /// A model that keeps `history` rows of history.
    fn keeping(cols: u16, rows: u16, history: usize, bytes: &[u8]) -> Model {
        let limits = Limits {
            bytes: 64 << 20,
            history_rows: history,
            history_bytes: usize::MAX,
        };
        let mut model = Model::new(Geometry::for_host(cols, rows).unwrap(), limits).unwrap();
        feed(&mut model, bytes);
        model
    }

    fn feed(model: &mut Model, bytes: &[u8]) {
        model.feed(&mut Parser::new(), bytes).unwrap();
    }

    /// CLP-04 (pure supplement, #1506): the click count runs on the clock
    /// its caller gives. A press 500 ms after the one before it, on the
    /// same cell, counts on from it, and one 501 ms after, or on another
    /// cell, starts again; after a triple click the count starts again.
    #[test]
    fn clp_04_the_click_count_runs_on_the_given_clock() {
        let model = model(12, 2, b"one two\r\nthree");
        let mut bench = Bench::new();
        let at = cell(5, 1);
        bench.press(&model, ms(0), at);
        assert_eq!(bench.selected(&model), None, "one click selects nothing");
        bench.press(&model, ms(500), at);
        assert_eq!(bench.selected(&model), text("two"), "at 500 ms: a double");
        bench.press(&model, ms(500), at);
        assert_eq!(bench.selected(&model), text("one two"), "a triple");
        bench.press(&model, ms(0), at);
        assert_eq!(bench.selected(&model), None, "a fourth is the first again");
        bench.press(&model, ms(0), at);
        assert_eq!(bench.selected(&model), text("two"));
        bench.press(&model, ms(501), at);
        assert_eq!(bench.selected(&model), None, "at 501 ms: a single click");
        bench.press(&model, ms(0), cell(6, 1));
        assert_eq!(bench.selected(&model), None, "another cell");
        bench.press(&model, ms(0), cell(6, 2));
        assert_eq!(bench.selected(&model), None, "another row");
        bench.press(&model, ms(0), cell(5, 2));
        assert_eq!(bench.selected(&model), None, "another column");
        bench.press(&model, ms(0), cell(5, 2));
        assert_eq!(bench.selected(&model), text("three"));
        // The clock gone back counts as no time passed.
        bench.now -= ms(10_000);
        bench.press(&model, ms(0), cell(5, 2));
        assert_eq!(bench.selected(&model), text("three"), "a triple");
    }

    /// CLP-04 (pure supplement, #1506): a double click selects the word and
    /// a triple click the logical line across its soft wraps, at the press,
    /// with no drag; the copy of a line ends where the line does. A drag
    /// after either extends by words or by lines, either way, and keeps
    /// what the press selected. Alt changes neither.
    #[test]
    fn clp_04_a_double_click_selects_a_word_and_a_triple_click_a_line() {
        // Rows of 10: `cat ~/a.rs` `:12 x  `, then `second`, then `third`.
        let model = model(10, 5, b"cat ~/a.rs:12 x  \r\nsecond one\r\nthird");
        let mut bench = Bench::new();
        bench.click(&model, 2, cell(7, 1));
        assert_eq!(bench.selected(&model), text("~/a.rs:12"));
        assert_eq!(bench.marks(&model).unwrap(), [(0, 4, 9), (1, 0, 2)]);
        bench.click(&model, 1, cell(1, 5));
        bench.click(&model, 2, cell(4, 1));
        assert_eq!(bench.selected(&model), text(" "), "a space is no word");
        bench.click(&model, 1, cell(1, 5));
        bench.click(&model, 3, cell(2, 2));
        assert_eq!(bench.selected(&model), text("cat ~/a.rs:12 x"));
        assert_eq!(bench.marks(&model).unwrap(), [(0, 0, 9), (1, 0, 9)]);
        // A drag after a double click extends by words.
        bench.click(&model, 1, cell(1, 5));
        bench.press(&model, ms(0), cell(2, 3));
        bench.press(&model, ms(0), cell(2, 3));
        assert_eq!(bench.selected(&model), text("second"));
        bench.report(&model, DRAG, cell(9, 3));
        assert_eq!(bench.selected(&model), text("second one"));
        bench.report(&model, DRAG, cell(7, 3));
        assert_eq!(bench.selected(&model), text("second "), "by a space");
        bench.report(&model, DRAG, cell(2, 1));
        assert_eq!(bench.selected(&model), text("cat ~/a.rs:12 x\nsecond"));
        bench.report(&model, DRAG, cell(3, 4));
        assert_eq!(bench.selected(&model), text("second one\nthird"));
        bench.report(&model, RELEASE, cell(3, 4));
        // And after a triple click by lines.
        bench.click(&model, 1, cell(1, 5));
        bench.click(&model, 2, cell(8, 3));
        bench.press(&model, ms(0), cell(8, 3));
        assert_eq!(bench.selected(&model), text("second one"));
        bench.report(&model, DRAG, cell(1, 4));
        assert_eq!(bench.selected(&model), text("second one\nthird"));
        bench.report(&model, DRAG, cell(9, 2));
        assert_eq!(bench.selected(&model), text("cat ~/a.rs:12 x\nsecond one"));
        // Alt makes a rectangle only of a single press's drag.
        bench.click(&model, 1, cell(1, 5));
        bench.report(&model, ALT, cell(1, 1));
        bench.report(&model, ALT, cell(1, 1));
        assert_eq!(bench.selected(&model), text("cat"));
        bench.report(&model, DRAG, cell(2, 3));
        assert_eq!(bench.selected(&model), text("cat ~/a.rs:12 x\nsecond"));
        bench.report(&model, ALT, cell(1, 1));
        assert_eq!(bench.selected(&model), text("cat ~/a.rs:12 x"));
        bench.click(&model, 1, cell(1, 5));
        bench.report(&model, ALT, cell(1, 3));
        bench.report(&model, DRAG, cell(2, 4));
        assert_eq!(bench.selected(&model), text("se\nth"), "a rectangle");
    }

    /// CLP-04 and TRM-05 (pure supplement, #1506): output that only
    /// scrolls keeps a text selection on its lines, into history and while
    /// a full history discards older rows; it ends once a line of it has
    /// left history.
    #[test]
    fn clp_04_output_that_only_scrolls_keeps_a_text_selection_on_its_lines() {
        let mut model = keeping(8, 3, 4, b"zero\r\none two\r\nthree");
        let mut bench = Bench::new();
        bench.press(&model, ms(0), cell(5, 2));
        bench.report(&model, DRAG, cell(3, 3));
        bench.report(&model, RELEASE, cell(3, 3));
        let selected = text("two\nthr");
        assert_eq!(bench.selected(&model), selected);
        assert_eq!(bench.marks(&model).unwrap(), [(1, 4, 7), (2, 0, 2)]);
        bench.keep(&model);
        assert_eq!(bench.marks(&model).unwrap(), [(1, 4, 7), (2, 0, 2)]);
        // One row scrolls: `zero` goes into history.
        feed(&mut model, b"\r\nfour");
        bench.keep(&model);
        assert_eq!(bench.selected(&model), selected);
        assert_eq!(bench.marks(&model).unwrap(), [(0, 4, 7), (1, 0, 2)]);
        // Three more: the selected lines are in history, off the canvas.
        feed(&mut model, b"\r\nfive\r\nsix\r\nseven");
        bench.keep(&model);
        assert_eq!(bench.selected(&model), selected);
        assert_eq!(bench.marks(&model).unwrap(), []);
        model.scroll(3);
        assert_eq!(bench.marks(&model).unwrap(), [(0, 4, 7), (1, 0, 2)]);
        model.scroll(-3);
        // The history holds four rows: `zero` has gone, and `one two` is
        // its oldest.
        feed(&mut model, b"\r\neight");
        bench.keep(&model);
        assert_eq!(model.history()[0], "one two");
        assert_eq!(bench.selected(&model), selected, "kept while it is whole");
        // One more discards `one two`, the text selection's first line.
        feed(&mut model, b"\r\nnine");
        bench.keep(&model);
        assert_eq!(model.history()[0], "three");
        assert_eq!(bench.selected(&model), None);
        assert_eq!(bench.selecting.shown(Some(&1)), None, "ended");
    }

    /// CLP-04 (pure supplement, #1506): a text selection ends when the
    /// program rewrites a selected cell, when the screen's size changes,
    /// when another session shows or none does, and when history is
    /// cleared from under it. A cell rewritten beside it, or below it,
    /// keeps it. On the other screen it waits, and is there on the way
    /// back.
    #[test]
    fn clp_04_a_rewritten_cell_a_resize_and_a_switch_end_a_text_selection() {
        let start = b"zero\r\none two\r\nthree";
        let selected = text("two");
        let select = |model: &Model| {
            let mut bench = Bench::new();
            bench.press(model, ms(0), cell(5, 2));
            bench.report(model, DRAG, cell(7, 2));
            bench.report(model, RELEASE, cell(7, 2));
            assert_eq!(bench.selected(model), text("two"));
            bench
        };
        // What the program writes, and whether the text selection is kept.
        let cases: [(&[u8], bool); 10] = [
            (b"\x1b[2;1HONE", true),
            (b"\x1b[3;1Hxxxxx", true),
            (b"\x1b[1;1H\x1b[K", true),
            (b"\x1b[2;5Htwo", true),
            (b"\x1b[2;7HO", false),
            (b"\x1b[2;5H\x1b[8mtwo\x1b[0m", false),
            (b"\x1b[2;8H!", true),
            (b"\x1b[2;1H\x1b[2K", false),
            // The screen cleared into history, and a line deleted above:
            // its line moved whole, as when output scrolls.
            (b"\x1b[2J", true),
            (b"\x1b[1;1H\x1b[M", true),
        ];
        for (written, kept) in cases {
            let mut model = model(8, 3, start);
            let mut bench = select(&model);
            feed(&mut model, written);
            bench.keep(&model);
            let wanted = selected.clone().filter(|_| kept);
            let written = String::from_utf8_lossy(written);
            assert_eq!(bench.selected(&model), wanted, "{written:?}");
        }
        let mut model = model(8, 3, start);
        // A resize: the same text on a wider, or a taller, screen.
        for (cols, rows) in [(9, 3), (8, 4)] {
            let mut bench = select(&model);
            bench.keep(&super::super::tests::model(cols, rows, start));
            assert_eq!(bench.selecting.shown(Some(&1)), None, "{cols}x{rows}");
        }
        // Another session, with the same lines, or none.
        let view = model.view();
        let mut bench = select(&model);
        bench.selecting.keep(Some((&2, &Lines::of(&view))));
        assert_eq!(bench.selecting.shown(Some(&1)), None);
        let mut bench = select(&model);
        bench.selecting.keep(None);
        assert_eq!(bench.selecting.shown(Some(&1)), None);
        // The alternate screen and back.
        let mut bench = select(&model);
        feed(&mut model, b"\x1b[?1049h\x1b[2;5Hxyz");
        bench.keep(&model);
        assert_eq!(bench.selected(&model), None, "nothing of it on this screen");
        assert_eq!(bench.marks(&model).unwrap(), []);
        feed(&mut model, b"\x1b[?1049l");
        bench.keep(&model);
        assert_eq!(bench.selected(&model), selected);
        // History cleared from under a text selection in it.
        let mut model = super::super::tests::model(8, 3, b"zero\r\none\r\ntwo\r\nthree");
        model.scroll(1);
        let mut bench = Bench::new();
        bench.press(&model, ms(0), cell(1, 1));
        bench.report(&model, DRAG, cell(4, 1));
        assert_eq!(bench.selected(&model), text("zero"));
        feed(&mut model, b"\x1b[3J");
        bench.keep(&model);
        assert_eq!(bench.selecting.shown(Some(&1)), None);
    }

    /// CLP-04 (pure supplement, #1506): a copy is only ever of text that
    /// was shown selected. Asked for after the program rewrote a selected
    /// cell, with no frame between, it gives nothing and the text selection
    /// has ended; after output that only scrolled it gives the text.
    #[test]
    fn clp_04_a_copy_never_holds_text_that_was_not_shown_selected() {
        let mut model = model(8, 3, b"zero\r\nls -l\r\nthree");
        let mut bench = Bench::new();
        bench.click(&model, 3, cell(1, 2));
        assert_eq!(bench.selected(&model), text("ls -l"));
        feed(&mut model, b"\x1b[2;1Hrm -r");
        assert_eq!(bench.copy(&model), None);
        assert_eq!(bench.selecting.shown(Some(&1)), None);
        feed(&mut model, b"\x1b[2;1Hls -l");
        bench.click(&model, 3, cell(1, 2));
        feed(&mut model, b"\x1b[3;6H\r\nfour\r\nfive");
        assert_eq!(bench.copy(&model), text("ls -l"));
        assert_eq!(bench.selecting.shown(Some(&1)), None, "a copy ends it");
        // A right-click asks the same way.
        let mut model = super::super::tests::model(8, 3, b"zero\r\nls -l\r\nthree");
        bench.click(&model, 3, cell(1, 2));
        feed(&mut model, b"\x1b[2;1Hrm -r");
        assert_eq!(bench.report(&model, RIGHT, cell(1, 1)), None);
        assert_eq!(bench.selecting.shown(Some(&1)), None);
        // The same text on a line further back is where the text selection
        // then is: its copy is still what was shown selected.
        let mut model = super::super::tests::model(8, 2, b"ls -l\r\nzero\r\nls -l");
        bench.click(&model, 3, cell(1, 2));
        feed(&mut model, b"\x1b[2;1Hrm -r");
        bench.keep(&model);
        assert_eq!(bench.marks(&model).unwrap(), [], "in history now");
        assert_eq!(bench.copy(&model), text("ls -l"));
    }

    /// CLP-04 (pure supplement, #1506): the left button going down ends a
    /// text selection wherever it lands, and the gesture under way; another
    /// button going down ends only the gesture; the wheel, a drag and a
    /// release end neither. Ending it by hand ends both.
    #[test]
    fn clp_04_any_left_press_ends_a_text_selection_and_the_wheel_keeps_it() {
        let model = model(12, 2, b"one two");
        let view = model.view();
        let lines = Lines::of(&view);
        let dragging = || {
            let mut bench = Bench::new();
            bench.press(&model, ms(0), cell(1, 1));
            bench.report(&model, DRAG, cell(3, 1));
            bench
        };
        let state = |bench: &Bench| {
            let held = bench.selecting.shown(Some(&1)).is_some();
            (held, bench.selecting.owns(mouse(DRAG, false), true, true))
        };
        assert_eq!(state(&dragging()), (true, true));
        for (code, released, left) in [
            (64, false, (true, true)),
            (65, false, (true, true)),
            (DRAG, false, (true, true)),
            (35, false, (true, true)),
            (PRESS, true, (true, true)),
            (RIGHT, true, (true, true)),
            (RIGHT, false, (true, false)),
            (1, false, (true, false)),
            (PRESS, false, (false, false)),
            (PRESS + ALT, false, (false, false)),
            (PRESS + 4 + 16, false, (false, false)),
        ] {
            let mut bench = dragging();
            bench.selecting.pressing(mouse(code, released));
            assert_eq!(state(&bench), left, "{code} {released}");
        }
        let mut bench = dragging();
        bench.selecting.end();
        assert_eq!(state(&bench), (false, false));
        // What carries a gesture on: its drag and its release, while one
        // is under way.
        let mut bench = dragging();
        let follows = |bench: &Bench| {
            [
                (DRAG, false),
                (PRESS, true),
                (PRESS, false),
                (RIGHT, false),
                (64, false),
                (35, false),
            ]
            .map(|(code, released)| bench.selecting.follows(mouse(code, released)))
        };
        assert_eq!(follows(&bench), [true, true, false, false, false, false]);
        bench
            .selecting
            .report(mouse(PRESS, true), cell(3, 1), (&1, &lines), bench.now);
        assert_eq!(follows(&bench), [false; 6]);
        assert_eq!(state(&bench), (true, false), "released: selected still");
    }

    /// CLP-04 and TRM-05 (pure supplement, #1506): a drag held past the top
    /// or bottom edge asks for one row of history at once and one more
    /// each 50 ms of the given clock, however many reports arrive between;
    /// back inside it asks for none, and coming to an edge again asks at
    /// once. After each row the drag reaches over what came into view, so
    /// one text selection spans more than a screen.
    #[test]
    fn clp_04_a_drag_held_past_an_edge_scrolls_a_row_each_50_ms() {
        let mut model = model(8, 2, b"a\r\nb\r\nc\r\nd\r\ne");
        let mut bench = Bench::new();
        assert_eq!(bench.selecting.creep(bench.now), None, "no gesture");
        bench.selecting.strayed(Reach::Past(Edge::Above));
        assert_eq!(bench.selecting.creep(bench.now), None, "no gesture");
        bench.press(&model, ms(0), cell(1, 2));
        assert_eq!(bench.selecting.creep(bench.now), None, "inside");
        bench.report(&model, DRAG, cell(1, 1));
        assert_eq!(bench.selected(&model), text("d\ne"));
        let mut rows = Vec::new();
        let mut step = |bench: &mut Bench, model: &mut Model, after: u64| {
            bench.now += ms(after);
            let crept = bench.selecting.creep(bench.now);
            if let Some(crept) = crept {
                model.scroll(crept);
                let view = model.view();
                bench.selecting.reach(&1, &Lines::of(&view));
            }
            rows.push(crept);
        };
        bench.selecting.strayed(Reach::Past(Edge::Above));
        for after in [0, 0, 49, 1, 49, 1, 50, 50, 500] {
            bench.selecting.strayed(Reach::Past(Edge::Above));
            step(&mut bench, &mut model, after);
        }
        let row = Some(1);
        let paced = [row, None, None, row, None, row, row, row, row];
        assert_eq!(rows, paced);
        assert_eq!(bench.selected(&model), text("a\nb\nc\nd\ne"));
        // Inside again, then past the bottom: at once, and forward.
        bench.selecting.strayed(Reach::Inside);
        assert_eq!(bench.selecting.creep(bench.now + ms(500)), None);
        bench.selecting.strayed(Reach::Past(Edge::Below));
        assert_eq!(bench.selecting.creep(bench.now), Some(-1));
        assert_eq!(bench.selecting.creep(bench.now + ms(49)), None);
        bench.selecting.strayed(Reach::Past(Edge::Above));
        assert_eq!(bench.selecting.creep(bench.now), Some(1), "the other edge");
        // Once what the press selected is gone, or the button is up, none.
        bench.selecting.strayed(Reach::Past(Edge::Below));
        bench.selecting.keep(None);
        assert_eq!(bench.selecting.creep(bench.now), None);
        bench.press(&model, ms(1_000), cell(1, 2));
        bench.selecting.strayed(Reach::Past(Edge::Above));
        bench.report(&model, RELEASE, cell(1, 1));
        assert_eq!(bench.selecting.creep(bench.now), None);
    }

    /// CLP-04 and TRM-05 (pure supplement, #2029): a first or last row
    /// that is an edge scrolls as a drag past it does, at once and then at
    /// the same pace, but only once the drag has been on a row between
    /// them: a press on such a row, a drag along it, and a drag that comes
    /// back to it from past the edge scroll nothing. Each press begins
    /// afresh.
    #[test]
    fn clp_04_a_row_that_is_an_edge_scrolls_once_the_drag_has_left_its_own() {
        let model = model(8, 3, b"a\r\nb\r\nc\r\nd\r\ne");
        let mut bench = Bench::new();
        let (above, below) = (Reach::Onto(Edge::Above), Reach::Onto(Edge::Below));
        bench.press(&model, ms(0), cell(1, 1));
        bench.selecting.strayed(above);
        assert_eq!(bench.selecting.creep(bench.now), None, "the press");
        bench.selecting.strayed(above);
        assert_eq!(bench.selecting.creep(bench.now), None, "along its row");
        bench.selecting.strayed(Reach::Past(Edge::Above));
        assert_eq!(bench.selecting.creep(bench.now), Some(1), "past it");
        bench.selecting.strayed(above);
        assert_eq!(bench.selecting.creep(bench.now + ms(500)), None, "back");
        bench.selecting.strayed(Reach::Inside);
        assert_eq!(bench.selecting.creep(bench.now + ms(500)), None);
        bench.selecting.strayed(above);
        assert_eq!(bench.selecting.creep(bench.now), Some(1), "reached");
        bench.selecting.strayed(above);
        assert_eq!(bench.selecting.creep(bench.now + ms(49)), None);
        assert_eq!(bench.selecting.creep(bench.now + ms(50)), Some(1));
        bench.selecting.strayed(below);
        assert_eq!(bench.selecting.creep(bench.now), Some(-1), "the other");
        bench.press(&model, ms(1_000), cell(1, 3));
        bench.selecting.strayed(below);
        assert_eq!(bench.selecting.creep(bench.now), None, "a new press");
    }

    /// CLP-04 (pure supplement, #1506): output that scrolls during a drag
    /// moves what the press selected with its line, and a drag reaches only
    /// on the session its press was on.
    #[test]
    fn clp_04_a_drag_follows_its_press_through_scrolling_output() {
        let mut model = model(8, 3, b"zero\r\none\r\ntwo");
        let mut bench = Bench::new();
        bench.press(&model, ms(0), cell(1, 2));
        feed(&mut model, b"\r\nthree");
        bench.report(&model, DRAG, cell(3, 2));
        assert_eq!(bench.selected(&model), text("one\ntwo"));
        // Its press's cell rewritten: the drag selects nothing more.
        feed(&mut model, b"\x1b[1;1HONE");
        bench.report(&model, DRAG, cell(3, 3));
        assert_eq!(bench.selected(&model), None);
        // Another session's lines: nothing is selected there.
        let mut bench = Bench::new();
        bench.press(&model, ms(0), cell(1, 2));
        let view = model.view();
        bench.selecting.reach(&2, &Lines::of(&view));
        assert_eq!(bench.selecting.shown(Some(&2)), None);
        assert_eq!(bench.selecting.shown(Some(&1)), None);
    }
}
