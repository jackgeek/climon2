//! The sessions drawer as it is drawn while it opens, closes or moves
//! (#860, #911; sessions-drawer.md and docs/tui/drawers.md, "Animation").
//! The small drawer slides in and out beside the session ([`super::slide`]).
//! The large drawer covers the session: from hidden it slides in from the
//! left, the cells it will cover fading as its edge reaches them, and
//! closing reverses it. Between small and large the drawer's text fades
//! out, the drawer moves, and the new text fades in once it stops; without
//! the colour replies the old text is clipped as it moves and the new text
//! appears when it stops. None of these resizes the session.
//!
//! The change is seen at the frame: input has already acted on its end
//! state, so a frame compares the drawer with the last one it drew. Each
//! frame keeps the drawer as it drew it whole, which a change away from it
//! draws as the old drawer.
use super::fade::{self, Axis, Phase, Timeline, Times};
use super::*;
use crate::drawer::{Place, SessionsDrawer};

/// Which drawer is drawn.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Form {
    Closed,
    Small,
    Large,
}

/// The drawer as a frame drew it whole, where it was.
pub(super) struct Drawn {
    place: Place,
    buffer: Buffer,
}

/// A change to or from the large drawer under way.
struct Change {
    timeline: Timeline,
    /// It slides in or out from the host's edge, rather than moving
    /// between small and large.
    slides: bool,
    /// The drawer it changes from, as it was drawn.
    old: Option<Drawn>,
}

/// The sessions drawer's changes as the frames see them.
#[derive(Default)]
pub(super) struct Covering {
    /// The form and width the last frame drew.
    seen: Option<(Form, u16)>,
    /// The drawer as the last frame drew it whole.
    drawn: Option<Drawn>,
    change: Option<Change>,
}

impl Covering {
    /// Learns that the drawer is now `form`, `width` cells wide, at `now`:
    /// a change to or from large starts, with `times` and its text fades
    /// only while `fading`; any other change, and a change during a move
    /// between small and large, is immediate.
    fn observe(
        &mut self,
        (form, width): (Form, u16),
        now: Instant,
        (times, fading): (Times, bool),
    ) {
        let Some(was) = self.seen.replace((form, width)) else {
            return;
        };
        if was.0 != form {
            self.change = self.start(was, (form, width), now, (times, fading));
        }
    }

    /// The change from the drawer `was` to `form`, `width` wide, from
    /// `now`, if it is one that animates: to or from large, with times, and
    /// not during a move between small and large. A slide turned back
    /// starts from where it shows.
    fn start(
        &mut self,
        was: (Form, u16),
        (form, width): (Form, u16),
        now: Instant,
        (times, fading): (Times, bool),
    ) -> Option<Change> {
        let running = self.change.take();
        let slides = was.0 == Form::Closed || form == Form::Closed;
        let moving = running.as_ref().is_some_and(|change| !change.slides);
        if !large(was.0, form) || moving || times.is_zero() {
            return None;
        }
        let from = running.map_or(was.1, |change| change.timeline.shown(now));
        Some(Change {
            timeline: Timeline::new((from, width), now, steps(times, slides, fading)),
            slides,
            old: self.drawn.take(),
        })
    }

    /// Where the change is at `now`, ending it once it is over.
    fn phase(&mut self, now: Instant) -> Phase {
        let phase = self
            .change
            .as_ref()
            .map_or(Phase::Done, |change| change.timeline.at(now));
        if phase == Phase::Done {
            self.change = None;
        }
        phase
    }

    /// Whether a change is under way.
    pub(super) fn changing(&self) -> bool {
        self.change.is_some()
    }

    /// Ends any change at once, as a host resize does.
    pub(super) fn rest(&mut self) {
        self.change = None;
    }
}

/// What a sessions drawer frame draws with.
struct Drawing<'a, 'b> {
    look: &'a crate::drawer::Look<'b>,
    drawer: &'a SessionsDrawer,
    colours: &'a crate::theme::Colours,
    fading: bool,
    /// The host row its top is at.
    top: u16,
}

impl Screen {
    /// The sessions drawer, while it is open, slides or changes: small
    /// beside the session, or large over it, below the status drawer or
    /// bar and any editor as they show now, `(top, left)`. A sliding small
    /// drawer is drawn whole, and only its right part that shows is put on
    /// the host's left edge (#860). Returns the large drawer's search
    /// cursor once it is at rest.
    pub(super) fn sessions_drawer(
        &mut self,
        scene: &Scene<'_>,
        buffer: &mut Buffer,
        (top, left): (u16, u16),
    ) -> Option<HostCursor> {
        let sliding = self.drawer_slide.sliding(scene.now) && !scene.drawer.is_large();
        let place = self.drawer_place(scene.drawer, sliding, top);
        let fading = scene.colours.fades() && !self.overran;
        let times = self.times();
        let form = self.form_of(scene.drawer, place);
        self.covering.observe(form, scene.now, (times, fading));
        let look = crate::drawer::Look {
            rows: scene.rows,
            theme: scene.theme,
            tint: scene.tint,
            selected: scene.selected,
            strip: scene.strip.as_deref(),
        };
        let drawing = Drawing {
            look: &look,
            drawer: scene.drawer,
            colours: scene.colours,
            fading,
            top,
        };
        let phase = self.covering.phase(scene.now);
        let sliding = sliding.then_some(left);
        self.phased(&drawing, (place, phase), sliding, buffer)
    }

    /// Which drawer `place` shows, and how wide: none while the session
    /// keeps every column and the large drawer is shut.
    fn form_of(&self, drawer: &SessionsDrawer, place: Option<Place>) -> (Form, u16) {
        let width = place.map(|place| place.area.width).unwrap_or_default();
        if drawer.is_large() {
            (Form::Large, width)
        } else if self.left() != 0 {
            (Form::Small, width)
        } else {
            (Form::Closed, 0)
        }
    }

    /// The drawer at rest, or the small drawer `sliding` with `Some` of the
    /// columns that show: its right part on the host's left edge.
    fn at_rest(
        &mut self,
        drawing: &Drawing<'_, '_>,
        place: Option<Place>,
        sliding: Option<u16>,
        buffer: &mut Buffer,
    ) -> Option<HostCursor> {
        let place = place?;
        let mut drawn = Buffer::empty(place.area);
        let cursor = if sliding.is_some() {
            drawing.drawer.drawn(drawing.look, place, &mut drawn);
            None
        } else {
            drawing.drawer.render(drawing.look, place, &mut drawn)
        };
        let width = sliding.map_or(place.area.width, |left| left.min(place.area.width));
        let shows = Rect {
            x: place.area.right() - width,
            width,
            ..place.area
        };
        shifted(&drawn, shows, buffer, (0, place.area.y));
        self.covering.drawn = Some(Drawn {
            place,
            buffer: drawn,
        });
        cursor
    }

    /// The drawer at `phase` of a change to or from large, or at rest once
    /// it is done; returns the large drawer's search cursor at rest.
    fn phased(
        &mut self,
        drawing: &Drawing<'_, '_>,
        (place, phase): (Option<Place>, Phase),
        sliding: Option<u16>,
        buffer: &mut Buffer,
    ) -> Option<HostCursor> {
        match phase {
            Phase::Out(share) => self.fading_out(drawing, share, buffer),
            Phase::Moving(edge) => self.moving(drawing, (place, edge), buffer),
            Phase::In(share) => self.fading_in(drawing, place, share, buffer),
            Phase::Done => return self.at_rest(drawing, place, sliding, buffer),
        }
        None
    }

    /// The old drawer where it was, its text faded `share` of the way out.
    fn fading_out(&self, drawing: &Drawing<'_, '_>, share: f64, buffer: &mut Buffer) {
        let Some(old) = self.old() else {
            return;
        };
        let area = old.buffer.area;
        shifted(&old.buffer, area, buffer, (0, drawing.top));
        if drawing.fading {
            let list = moved(old.place.list(), area.y, drawing.top);
            fade::all(buffer, list, share, drawing.colours);
        }
    }

    /// The new drawer at rest, its text `share` faded.
    fn fading_in(
        &mut self,
        drawing: &Drawing<'_, '_>,
        place: Option<Place>,
        share: f64,
        buffer: &mut Buffer,
    ) {
        let Some(place) = place else {
            return;
        };
        self.at_rest(drawing, Some(place), None, buffer);
        if drawing.fading {
            fade::all(buffer, place.list(), share, drawing.colours);
        }
    }

    /// The drawer with its edge at `edge` columns: the cells it will cover
    /// fading as it reaches them, and either the large drawer sliding in or
    /// out, its right part showing, or the drawer's frame between small and
    /// large, the old text clipped in it without fades.
    fn moving(
        &mut self,
        drawing: &Drawing<'_, '_>,
        (place, edge): (Option<Place>, u16),
        buffer: &mut Buffer,
    ) {
        let Some(change) = &self.covering.change else {
            return;
        };
        let ((base, full), slides) = (change.timeline.span(), change.slides);
        if drawing.fading {
            let rows = self.size.rows.saturating_sub(drawing.top);
            let ahead = Rect::new(edge, drawing.top, full.saturating_sub(edge), rows);
            fade::ahead(buffer, ahead, (Axis::Columns, edge, base), drawing.colours);
        }
        if slides {
            self.sliding_large(drawing, (place, edge), buffer);
        } else if let Some(place) = place {
            self.resized_frame(drawing, (place, edge), buffer);
        }
    }

    /// The large drawer sliding in from the left or out to it: drawn whole,
    /// as it is now while it opens and as it was while it closes, its right
    /// `edge` columns on the host's left edge.
    fn sliding_large(
        &mut self,
        drawing: &Drawing<'_, '_>,
        (place, edge): (Option<Place>, u16),
        buffer: &mut Buffer,
    ) {
        if let Some(place) = place {
            let mut drawn = Buffer::empty(place.area);
            drawing.drawer.render(drawing.look, place, &mut drawn);
            self.covering.drawn = Some(Drawn {
                place,
                buffer: drawn,
            });
        }
        let Some(whole) = [self.covering.drawn.as_ref(), self.old()][usize::from(place.is_none())]
        else {
            return;
        };
        let area = whole.buffer.area;
        let width = edge.min(area.width);
        let shows = Rect {
            x: area.right() - width,
            width,
            ..area
        };
        shifted(&whole.buffer, shows, buffer, (0, drawing.top));
    }

    /// The drawer's frame `edge` columns wide in `place`'s rows, between
    /// small and large; without fades the old drawer's text shows in it,
    /// clipped.
    fn resized_frame(
        &self,
        drawing: &Drawing<'_, '_>,
        (place, edge): (Place, u16),
        buffer: &mut Buffer,
    ) {
        let place = Place {
            area: Rect {
                width: edge,
                ..place.area
            },
            ..place
        };
        crate::drawer::empty(drawing.look, place, buffer);
        let Some(old) = self.old().filter(|_| !drawing.fading) else {
            return;
        };
        let area = old.buffer.area;
        let shown = moved(old.place.list(), area.y, drawing.top).intersection(place.list());
        let source = moved(shown, drawing.top, area.y);
        shifted(&old.buffer, source, buffer, (shown.x, shown.y));
    }

    /// The drawer the change under way started from, as it was drawn.
    fn old(&self) -> Option<&Drawn> {
        self.covering.change.as_ref()?.old.as_ref()
    }
}

/// Whether a change from `was` to `form` is to or from the large drawer.
fn large(was: Form, form: Form) -> bool {
    was == Form::Large || form == Form::Large
}

/// The steps a change takes: a slide alone when the drawer appears or
/// leaves, or when nothing fades; otherwise its text fades out, it moves,
/// and its new text fades in.
fn steps(times: Times, slides: bool, fading: bool) -> Times {
    [times, times.slide()][usize::from(slides || !fading)]
}

/// `rect`, from a drawer whose top was at row `from`, for one at `to`.
fn moved(rect: Rect, from: u16, to: u16) -> Rect {
    Rect {
        y: (rect.y + to).saturating_sub(from),
        ..rect
    }
}

#[cfg(test)]
mod tests {
    use super::super::{
        Chrome,
        fade::tests::TIMES,
        frame::tests::{framed_in, instant, text},
        tests::{keymap, model},
    };
    use super::*;
    use crate::{
        drawer::SessionsDrawer,
        palette::{Reply, Slot},
        theme::Colours,
    };
    use climon2_core::config::tui::Width;
    use std::time::Duration;

    const ON: Chrome = Chrome {
        on: true,
        hidden: false,
    };

    /// A host that reported a grey `[200; 3]` foreground on black.
    fn replied() -> Colours {
        let mut colours = Colours::new(None);
        for (slot, rgb) in [(Slot::Foreground, [200; 3]), (Slot::Background, [0; 3])] {
            colours.reply(Reply { slot, rgb });
        }
        colours
    }

    /// A 60x10 host whose drawers slide over 150 ms, their text fading
    /// over 100 ms each way.
    fn screen() -> Screen {
        let mut screen = Screen::new(TerminalSize { cols: 60, rows: 10 }, &keymap("t"), true);
        screen.chrome(ON);
        screen.slide_time(TIMES.slide);
        screen.text_fades((TIMES.out, TIMES.into));
        screen
    }

    /// A drawer 12 cells small and 40 large, `open` small or hidden.
    fn drawer(open: bool) -> SessionsDrawer {
        SessionsDrawer::new(open, Width::Cells(12)).with_large(Width::Cells(40), 64)
    }

    /// One session titled `a`, shown in the drawer.
    fn rows() -> Vec<View> {
        crate::drawer::tests::letters(1)
    }

    /// What a frame at `at` ms after `start` shows: the session's columns,
    /// whether the session must be resized, and the frame.
    struct Shot {
        cols: u16,
        resized: bool,
        frame: Frame,
    }

    fn shot(
        screen: &mut Screen,
        drawer: &SessionsDrawer,
        (start, at): (Instant, u64),
        colours: &Colours,
    ) -> Shot {
        let now = start + Duration::from_millis(at);
        let session = model(60, 7, b"top                           far\r\nnext");
        let frame = framed_in(screen, (&session, drawer, &rows()), now, (colours, None));
        let resized = screen.settle(now);
        let cols = screen.desire().unwrap().cols;
        Shot {
            cols,
            resized,
            frame,
        }
    }

    impl Shot {
        fn row(&self, row: u16) -> String {
            text(&self.frame.buffer, row).trim_end().to_owned()
        }

        fn fg(&self, cell: (u16, u16)) -> Color {
            self.frame.buffer[cell].fg
        }

        /// Where `row` has its `╮`, the drawer's right edge.
        fn edge(&self, row: u16) -> Option<usize> {
            self.row(row).chars().position(|cell| cell == '╮')
        }
    }

    /// DRW-11 (pure supplement, #911): from small to large with the colour
    /// replies, the small drawer's text fades out over 100 ms, the empty
    /// drawer then grows from 12 to 40 columns over 150 ms, the session's
    /// cells fading as its edge reaches them, and the large drawer's text
    /// fades in over 100 ms; the session keeps its 48 columns throughout.
    #[test]
    fn small_to_large_fades_out_moves_and_fades_in_without_a_resize() {
        let start = instant();
        let colours = replied();
        let (mut screen, mut drawer) = (screen(), drawer(true));
        screen.sessions(drawer.committed());
        let rest = shot(&mut screen, &drawer, (start, 0), &colours);
        assert_eq!((rest.cols, rest.fg((2, 5))), (48, Color::Reset));
        assert_eq!(rest.row(5).chars().nth(2), Some('a'));
        drawer.enlarge(&rows(), None);
        shot(&mut screen, &drawer, (start, 0), &colours);
        let out = shot(&mut screen, &drawer, (start, 50), &colours);
        assert_eq!(out.row(5).chars().nth(2), Some('a'));
        assert_eq!(out.fg((2, 5)), Color::Rgb(100, 100, 100));
        assert_eq!(out.edge(3), Some(11));
        let moving = shot(&mut screen, &drawer, (start, 100 + 50), &colours);
        assert_eq!(moving.edge(3), Some(20), "{}", moving.row(3));
        assert_eq!(moving.row(5), "│                   │", "text faded out");
        // `far` is at column 37: the edge has come 9 of its 25 columns.
        assert_eq!(moving.fg((37, 3)), Color::Rgb(128, 128, 128));
        let fading_in = shot(&mut screen, &drawer, (start, 300), &colours);
        assert_eq!(fading_in.edge(3), Some(39));
        let done = shot(&mut screen, &drawer, (start, 350), &colours);
        assert_eq!(done.edge(3), Some(39));
        for frame in [&out, &moving, &fading_in, &done] {
            assert_eq!((frame.cols, frame.resized), (48, false));
        }
        let faded_in = |shot: &Shot| {
            let row = |y| (0..40).map(move |x| (x, y));
            (4..9)
                .flat_map(row)
                .find(|cell| shot.frame.buffer[*cell].symbol() == "a")
        };
        let a = faded_in(&done).expect("the large drawer lists `a`");
        assert_eq!(done.fg(a), Color::Reset);
        assert_eq!(fading_in.fg(a), Color::Rgb(100, 100, 100));
    }

    /// DRW-11 (pure supplement, #911): from large back to small without the
    /// colour replies nothing fades: the large drawer's text is clipped as
    /// the drawer shrinks over 150 ms, and the small drawer's text appears
    /// when it stops.
    #[test]
    fn large_to_small_without_colour_replies_clips_the_old_text() {
        let start = instant();
        let colours = Colours::new(None);
        let (mut screen, mut drawer) = (screen(), drawer(true));
        screen.sessions(drawer.committed());
        drawer.enlarge(&rows(), None);
        let large = shot(&mut screen, &drawer, (start, 0), &colours);
        assert_eq!(large.edge(3), Some(39));
        drawer.close_large();
        shot(&mut screen, &drawer, (start, 0), &colours);
        let moving = shot(&mut screen, &drawer, (start, 75), &colours);
        assert_eq!(moving.edge(3), Some(25));
        let inside = |shot: &Shot, y| shot.row(y).chars().skip(1).take(24).collect::<String>();
        assert_eq!(inside(&moving, 4), inside(&large, 4), "clipped, not faded");
        let done = shot(&mut screen, &drawer, (start, 150), &colours);
        assert_eq!(done.edge(3), Some(11));
        assert_eq!(done.row(5).chars().nth(2), Some('a'));
        assert!(
            [&moving, &done]
                .iter()
                .all(|shot| shot.cols == 48 && !shot.resized)
        );
    }

    /// CHR-12 and DRW-11 (pure supplement, #911; owner decision Q13 on
    /// #858): the large drawer opened from hidden slides in from the left
    /// over the full-width session, its right part first, the cells it
    /// will cover fading as its edge reaches them; closing slides it out
    /// the same way, the cells it uncovers fading back. Neither resizes
    /// the session, and a close during the slide turns back from where the
    /// drawer shows.
    #[test]
    fn the_large_drawer_slides_over_the_hidden_drawers_session_fading_it() {
        let start = instant();
        let colours = replied();
        let (mut screen, mut drawer) = (screen(), drawer(false));
        let rest = shot(&mut screen, &drawer, (start, 0), &colours);
        assert_eq!(rest.row(3), "top                           far");
        drawer.enlarge(&rows(), None);
        shot(&mut screen, &drawer, (start, 0), &colours);
        let opening = shot(&mut screen, &drawer, (start, 75), &colours);
        assert_eq!(opening.edge(3), Some(19));
        // `far` is at column 30: the edge has come 20 of its 30 columns.
        assert_eq!(opening.fg((30, 3)), Color::Rgb(67, 67, 67));
        let open = shot(&mut screen, &drawer, (start, 150), &colours);
        assert_eq!(open.edge(3), Some(39));
        drawer.close_large();
        shot(&mut screen, &drawer, (start, 150), &colours);
        let closing = shot(&mut screen, &drawer, (start, 225), &colours);
        assert_eq!(closing.edge(3), Some(19));
        assert_eq!(closing.fg((30, 3)), Color::Rgb(67, 67, 67));
        let closed = shot(&mut screen, &drawer, (start, 300), &colours);
        assert_eq!(closed.row(3), "top                           far");
        assert_eq!(closed.fg((30, 3)), Color::Reset);
        for shot in [&opening, &open, &closing, &closed] {
            assert_eq!((shot.cols, shot.resized), (60, false));
        }
        drawer.enlarge(&rows(), None);
        shot(&mut screen, &drawer, (start, 400), &colours);
        drawer.close_large();
        shot(&mut screen, &drawer, (start, 475), &colours);
        let turned = shot(&mut screen, &drawer, (start, 475), &colours);
        assert_eq!(turned.edge(3), Some(19), "closing from 20 columns");
        let back = shot(&mut screen, &drawer, (start, 550), &colours);
        assert_eq!(back.edge(3), Some(9));
    }

    /// DRW-11 (pure supplement, #860, #911): the small drawer sliding out
    /// is no change of the covering drawer: nothing of the session fades
    /// as it goes.
    #[test]
    fn the_small_drawers_own_slide_fades_nothing() {
        let start = instant();
        let colours = replied();
        let (mut screen, open) = (screen(), drawer(true));
        screen.sessions(open.committed());
        shot(&mut screen, &open, (start, 0), &colours);
        let closed = drawer(false);
        screen.sessions_at(closed.committed(), start);
        let closing = shot(&mut screen, &closed, (start, 75), &colours);
        assert!(
            closing.row(3).starts_with("sions╮top"),
            "{}",
            closing.row(3)
        );
        for cell in (6..12).flat_map(|x| (3..10).map(move |y| (x, y))) {
            assert_eq!(closing.fg(cell), Color::Reset, "{cell:?}");
        }
    }

    /// DRW-11 (pure supplement, #911): a change between small and large
    /// made while the drawer moves is immediate: closing the large drawer
    /// mid-move shows the small one at once.
    #[test]
    fn a_change_during_a_move_is_immediate() {
        let start = instant();
        let colours = replied();
        let (mut screen, mut drawer) = (screen(), drawer(true));
        screen.sessions(drawer.committed());
        shot(&mut screen, &drawer, (start, 0), &colours);
        drawer.enlarge(&rows(), None);
        shot(&mut screen, &drawer, (start, 0), &colours);
        let moving = shot(&mut screen, &drawer, (start, 150), &colours);
        assert_eq!(moving.edge(3), Some(20));
        drawer.close_large();
        let back = shot(&mut screen, &drawer, (start, 150), &colours);
        assert_eq!(back.edge(3), Some(11));
        assert_eq!(back.row(5).chars().nth(2), Some('a'));
        assert_eq!(back.fg((2, 5)), Color::Reset);
    }

    /// CHR-12 (pure supplement, #911): a host resize ends a change at
    /// once, as it ends every slide, and so does the editor's.
    #[test]
    fn a_host_resize_ends_a_change_at_once() {
        let start = instant();
        let colours = replied();
        let (mut screen, mut drawer) = (screen(), drawer(false));
        shot(&mut screen, &drawer, (start, 0), &colours);
        drawer.enlarge(&rows(), None);
        shot(&mut screen, &drawer, (start, 0), &colours);
        screen.resize(TerminalSize { cols: 60, rows: 10 });
        let resized = shot(&mut screen, &drawer, (start, 75), &colours);
        assert_eq!(resized.edge(3), Some(39));
        assert_eq!(resized.fg((50, 3)), Color::Reset);
        assert!(!screen.growing.changing());
    }

    /// CHR-12 and #860's Measure case (pure supplement, #911): once a frame
    /// overran the frame interval, a change under way and any started
    /// before it ends skip their fades, cells simply covered; once nothing
    /// changes, fades come back. A frame that overran with no change under
    /// way skips nothing (#946). With animations off every change is
    /// immediate.
    #[test]
    fn an_overrun_skips_the_fades_and_animations_off_are_immediate() {
        let start = instant();
        let colours = replied();
        let (mut screen, mut drawer) = (screen(), drawer(false));
        shot(&mut screen, &drawer, (start, 0), &colours);
        screen.overran(Duration::from_millis(40));
        drawer.enlarge(&rows(), None);
        shot(&mut screen, &drawer, (start, 0), &colours);
        let opening = shot(&mut screen, &drawer, (start, 25), &colours);
        assert_ne!(opening.fg((30, 3)), Color::Reset, "no change was under way");
        screen.overran(Duration::from_millis(40));
        let opening = shot(&mut screen, &drawer, (start, 75), &colours);
        assert_eq!(opening.edge(3), Some(19));
        assert_eq!(opening.fg((30, 3)), Color::Reset);
        shot(&mut screen, &drawer, (start, 150), &colours);
        drawer.close_large();
        shot(&mut screen, &drawer, (start, 150), &colours);
        let closing = shot(&mut screen, &drawer, (start, 225), &colours);
        assert_eq!(closing.fg((30, 3)), Color::Rgb(67, 67, 67), "fades again");
        shot(&mut screen, &drawer, (start, 300), &colours);
        screen.slide_time(Duration::ZERO);
        screen.text_fades((Duration::ZERO, Duration::ZERO));
        drawer.enlarge(&rows(), None);
        let at_once = shot(&mut screen, &drawer, (start, 300), &colours);
        assert_eq!(at_once.edge(3), Some(39));
        assert_eq!(at_once.fg((50, 3)), Color::Reset);
    }

    /// #860's Measure case (#946): the monitor's log says when an overrun
    /// starts skipping a change's fades, once per change, with how long
    /// the frame took; an overrun with no change under way, or one after
    /// the first, says nothing.
    #[test]
    fn the_first_overrun_of_a_change_is_logged() {
        let directory = tempfile::tempdir().unwrap();
        let log = climon2_platform::logging::LogFile::monitor(directory.path()).unwrap();
        let dispatch = log.dispatch(Some("info")).unwrap();
        apart();
        let start = instant();
        let colours = replied();
        let (mut screen, mut drawer) = (screen(), drawer(false));
        tracing::dispatcher::with_default(&dispatch, || {
            shot(&mut screen, &drawer, (start, 0), &colours);
            screen.overran(Duration::from_millis(40));
            drawer.enlarge(&rows(), None);
            shot(&mut screen, &drawer, (start, 0), &colours);
            screen.overran(Duration::from_millis(41));
            shot(&mut screen, &drawer, (start, 75), &colours);
            screen.overran(Duration::from_millis(42));
        });
        let logged = std::fs::read_to_string(log.path()).unwrap();
        let skipped: Vec<&str> = logged
            .lines()
            .filter(|line| line.contains("frame overran; fades skipped until the change ends"))
            .collect();
        assert_eq!(skipped.len(), 1, "{logged}");
        assert!(skipped[0].contains("took_ms=41"), "{logged}");
    }

    /// Keeps tracing from deciding a callsite's interest by one thread's
    /// dispatcher alone: while only one is registered, a callsite another
    /// test's thread meets first takes that thread's interest, none, and
    /// keeps it; with two registered, every one is asked.
    fn apart() {
        static SECOND: std::sync::OnceLock<tracing::Dispatch> = std::sync::OnceLock::new();
        SECOND.get_or_init(|| tracing::Dispatch::new(tracing::subscriber::NoSubscriber::default()));
        tracing::callsite::rebuild_interest_cache();
    }
}
