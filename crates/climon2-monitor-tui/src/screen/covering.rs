//! The sessions drawer as it is drawn while it opens, closes or moves
//! (#860, #911; sessions-drawer.md and docs/tui/drawers.md, "Animation").
//! The small drawer slides in and out beside the session ([`super::slide`]).
//! The large drawer, a dialog over the session and any small drawer, covers
//! them: from hidden it slides in from the left to its place, the cells it
//! will cover fading as its edge reaches them, and closing reverses it.
//! Between small and large the drawer's text fades out, the drawer moves,
//! and the new text fades in once it stops, with the small drawer's under
//! the large one's; without the colour replies the old text is clipped as
//! it moves and the new text appears when it stops. None of these resizes
//! the session.
//!
//! The change is seen at the frame: input has already acted on its end
//! state, so a frame compares the drawer with the last one it drew. Each
//! frame keeps the drawer as it drew it whole, which a change away from it
//! draws as the old drawer.
use super::fade::{self, Phase, Timeline, Times};
use super::*;
use crate::backdrop::Backdrop;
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
    /// The form and right edge the last frame drew.
    seen: Option<(Form, u16)>,
    /// The drawer as the last frame drew it whole.
    drawn: Option<Drawn>,
    change: Option<Change>,
}

impl Covering {
    /// Learns that the drawer is now `form`, its right edge at column
    /// `edge`, at `now`:
    /// a change to or from large starts, with `times` and its text fades
    /// only while `fading`; any other change, and a change during a move
    /// between small and large, is immediate.
    fn observe(&mut self, (form, edge): (Form, u16), now: Instant, (times, fading): (Times, bool)) {
        let Some(was) = self.seen.replace((form, edge)) else {
            return;
        };
        if was.0 != form {
            self.change = self.start(was, (form, edge), now, (times, fading));
        }
    }

    /// The change from the drawer `was` to `form`, its right edge at
    /// column `edge`, from `now`, if it is one that animates: to or from large, with times, and
    /// not during a move between small and large. A slide turned back
    /// starts from where it shows.
    fn start(
        &mut self,
        was: (Form, u16),
        (form, edge): (Form, u16),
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
            timeline: Timeline::new((from, edge), now, steps(times, slides, fading)),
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
    /// The small drawer under the large one, and how many of its columns
    /// show.
    under: Option<(Place, u16)>,
    /// Darkens what lies behind the large drawer while it is open, from
    /// the first frame of its change; as it leaves nothing is dark.
    backdrop: Backdrop,
}

impl Screen {
    /// The sessions drawer, while it is open, slides or changes: small
    /// beside the session, below the band as they show now, `(top, left)`,
    /// or large over the session, the editor and the small one. A sliding
    /// small drawer is drawn whole, and only its right part that shows is
    /// put on the host's left edge (#860). Returns the large drawer's
    /// search cursor once it is at rest.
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
            line: scene.colours.dialog_line(),
            track: scene.colours.track(),
            selected: scene.selected,
            keys: scene.drawer_has_keys(),
            strip: scene.strip.as_deref(),
            unsupported: scene.unsupported,
        };
        let drawing = Drawing {
            look: &look,
            drawer: scene.drawer,
            colours: scene.colours,
            fading,
            under: self
                .small_place((self.left(), scene.drawer.shape(self.size)), top)
                .map(|place| (place, left)),
            backdrop: [Backdrop::NONE, scene.colours.backdrop()]
                [usize::from(scene.drawer.is_large())],
        };
        let phase = self.covering.phase(scene.now);
        let sliding = sliding.then_some(left);
        self.phased(&drawing, (place, phase), sliding, buffer)
    }

    /// Which drawer `place` shows, and the column of its right edge: none
    /// while the session keeps every column and the large drawer is shut.
    fn form_of(&self, drawer: &SessionsDrawer, place: Option<Place>) -> (Form, u16) {
        let edge = place.map(|place| place.area.right()).unwrap_or_default();
        if drawer.is_large() {
            (Form::Large, edge)
        } else if self.left() != 0 {
            (Form::Small, edge)
        } else {
            (Form::Closed, 0)
        }
    }

    /// The drawer at rest, the large one over any small one, or the small
    /// drawer `sliding` with `Some` of the columns that show: its right
    /// part on the host's left edge.
    fn at_rest(
        &mut self,
        drawing: &Drawing<'_, '_>,
        place: Option<Place>,
        sliding: Option<u16>,
        buffer: &mut Buffer,
    ) -> Option<HostCursor> {
        let place = place?;
        behind(drawing, place.is_large(), None, buffer);
        self.whole(drawing, place, sliding, buffer)
    }

    /// The drawer alone at rest in `place`, as [`Screen::at_rest`] draws
    /// it, kept as the last one drawn whole.
    fn whole(
        &mut self,
        drawing: &Drawing<'_, '_>,
        place: Place,
        sliding: Option<u16>,
        buffer: &mut Buffer,
    ) -> Option<HostCursor> {
        let mut drawn = Buffer::empty(place.area);
        let cursor = if sliding.is_some() {
            drawing.drawer.drawn(drawing.look, place, &mut drawn);
            None
        } else {
            drawing.drawer.render(drawing.look, place, &mut drawn)
        };
        let edge = sliding.map_or(place.area.right(), |left| left.min(place.area.right()));
        edged(&drawn, edge, buffer);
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

    /// The old drawer where it was, its text faded `share` of the way out,
    /// with that of a small one under it.
    fn fading_out(&self, drawing: &Drawing<'_, '_>, share: f64, buffer: &mut Buffer) {
        let Some(old) = self.old() else {
            return;
        };
        behind(drawing, old.place.is_large(), Some(share), buffer);
        edged(&old.buffer, old.place.area.right(), buffer);
        faded(drawing, old.place, share, buffer);
    }

    /// The new drawer at rest, its text `share` faded, with that of a
    /// small one under it.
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
        behind(drawing, place.is_large(), Some(share), buffer);
        self.whole(drawing, place, None, buffer);
        faded(drawing, place, share, buffer);
    }

    /// The drawer with its right edge at column `edge`: the cells the
    /// large drawer will cover fading as it reaches them, and either that
    /// drawer sliding in or out, its right part showing, or the drawer's
    /// frame between small and large, the old text clipped in it without
    /// fades.
    fn moving(
        &mut self,
        drawing: &Drawing<'_, '_>,
        (place, edge): (Option<Place>, u16),
        buffer: &mut Buffer,
    ) {
        let Some(change) = &self.covering.change else {
            return;
        };
        let (slides, base) = (change.slides, change.timeline.span().0);
        let was = change.old.as_ref().map(|old| old.place);
        let large = [place, was]
            .into_iter()
            .flatten()
            .find(|each| each.is_large());
        behind(drawing, slides, None, buffer);
        fade_ahead(drawing, large, (edge, base), buffer);
        if slides {
            self.sliding_large(drawing, (place, edge), buffer);
        } else if let Some(place) = place {
            let edge_of = large.unwrap_or(place).edge;
            let place = Place {
                edge: edge_of,
                ..place
            };
            self.resized_frame(drawing, (place, edge), buffer);
        }
    }

    /// The large drawer sliding in from the left to its place or out from
    /// it: drawn whole, as it is now while it opens and as it was while it
    /// closes, its right edge at column `edge`.
    fn sliding_large(
        &mut self,
        drawing: &Drawing<'_, '_>,
        (place, edge): (Option<Place>, u16),
        buffer: &mut Buffer,
    ) {
        let opening = place.filter(|place| place.is_large());
        if let Some(place) = opening {
            let mut drawn = Buffer::empty(place.area);
            drawing.drawer.render(drawing.look, place, &mut drawn);
            self.covering.drawn = Some(Drawn {
                place,
                buffer: drawn,
            });
        }
        let kept = [self.old(), self.covering.drawn.as_ref()][usize::from(opening.is_some())];
        if let Some(whole) = kept {
            edged(&whole.buffer, edge, buffer);
        }
    }

    /// The large drawer's frame on its way between small and large, its
    /// right edge at column `edge`; without fades the old drawer's text
    /// shows in it, clipped.
    fn resized_frame(
        &self,
        drawing: &Drawing<'_, '_>,
        (place, edge): (Place, u16),
        buffer: &mut Buffer,
    ) {
        let Some(old) = self.old() else {
            return;
        };
        let place = Place {
            area: between(old.place.area, place.area, edge),
            ..place
        };
        crate::drawer::empty(drawing.look, place, buffer);
        if drawing.fading {
            return;
        }
        let (text, room) = (old.place.list(), place.list());
        let source = Rect {
            width: text.width.min(room.width),
            height: text.height.min(room.height),
            ..text
        };
        shifted(&old.buffer, source, buffer, (room.x, room.y));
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

/// What lies behind the drawer: the small one while `covering`, and the
/// darkening of it all while the large one is open.
fn behind(drawing: &Drawing<'_, '_>, covering: bool, share: Option<f64>, buffer: &mut Buffer) {
    if covering {
        under(drawing, share, buffer);
    }
    drawing.backdrop.behind_dialog(buffer);
}

/// The small drawer under the large one, if there is one, its text
/// with any `share` of it faded.
fn under(drawing: &Drawing<'_, '_>, share: Option<f64>, buffer: &mut Buffer) {
    let Some((place, left)) = drawing.under else {
        return;
    };
    let mut drawn = Buffer::empty(place.area);
    drawing.drawer.drawn(drawing.look, place, &mut drawn);
    edged(&drawn, left.min(place.area.right()), buffer);
    if let Some(share) = share {
        faded(drawing, place, share, buffer);
    }
}

/// The text of the drawer in `place`, `share` faded, while anything fades.
fn faded(drawing: &Drawing<'_, '_>, place: Place, share: f64, buffer: &mut Buffer) {
    if drawing.fading {
        fade::all(buffer, place.list(), share, drawing.colours);
    }
}

/// The drawer `drawn` whole, moved so that its right edge is at column
/// `edge`: the part of it on the host.
fn edged(drawn: &Buffer, edge: u16, buffer: &mut Buffer) {
    let area = drawn.area;
    let width = edge.min(area.width);
    let shows = Rect {
        x: area.right() - width,
        width,
        ..area
    };
    shifted(drawn, shows, buffer, (edge - width, area.y));
}

/// The drawer on its way from `old` to `new` with its right edge at column
/// `edge`: every side has come as large a share of its way.
fn between(old: Rect, new: Rect, edge: u16) -> Rect {
    let way = |from: u16, to: u16| f64::from(to) - f64::from(from);
    let share = match way(old.right(), new.right()) {
        0.0 => 1.0,
        whole => way(old.right(), edge) / whole,
    };
    let at = |from: u16, to: u16| (f64::from(from) + way(from, to) * share).round() as u16;
    let (x, y) = (at(old.x, new.x), at(old.y, new.y));
    Rect {
        x,
        y,
        width: edge.saturating_sub(x),
        height: at(old.bottom(), new.bottom()).saturating_sub(y),
    }
}

/// Fades the cells the `large` drawer will cover as its moving `edge`,
/// which set out from column `base`, reaches them.
fn fade_ahead(
    drawing: &Drawing<'_, '_>,
    large: Option<Place>,
    (edge, base): (u16, u16),
    buffer: &mut Buffer,
) {
    if let Some(large) = large.filter(|_| drawing.fading) {
        let x = edge.max(large.area.x);
        let ahead = Rect {
            x,
            width: large.area.right().saturating_sub(x),
            ..large.area
        };
        fade::ahead(buffer, ahead, (edge, base), drawing.colours);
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

    /// A 72x14 host whose drawers slide over 150 ms, their text fading
    /// over 100 ms each way.
    fn screen() -> Screen {
        let mut screen = Screen::new(TerminalSize { cols: 72, rows: 14 }, &keymap("t"), true);
        screen.chrome(ON);
        screen.slide_time(TIMES.slide);
        screen.text_fades((TIMES.out, TIMES.into));
        screen
    }

    /// A drawer 12 cells small and 40 large, `open` small or hidden.
    fn drawer(open: bool) -> SessionsDrawer {
        SessionsDrawer::new(open, Width::Cells(12)).with_large(Width::Cells(40), 64)
    }

    /// One session named `web` and titled `a`, shown in the drawer: its
    /// title is on host row 4 of the small one.
    fn rows() -> Vec<View> {
        let mut rows = crate::drawer::tests::letters(1);
        rows[0].annotations.name = climon2_monitor::annotations::Name::new("web".to_owned());
        rows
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
        let session = model(72, 7, b"top                           far\r\nnext");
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

        /// The drawer's right edge on the band's rule row: a large
        /// drawer's `╮`, or the last cell of the small drawer's rule,
        /// before the session frame's top edge.
        fn edge(&self) -> Option<usize> {
            let row = self.row(1);
            let corner = row.chars().position(|cell| cell == '╮');
            let rule = || row.chars().position(|cell| cell == '▄')?.checked_sub(1);
            corner.or_else(rule)
        }
    }

    /// DRW-11 (pure supplement, #911): from small to large with the colour
    /// replies, the small drawer's text fades out over 100 ms, the empty
    /// drawer then moves from 12 columns at the left to 40 in the middle
    /// over 150 ms, the session's cells fading as its edge reaches them,
    /// and the large drawer's text fades in over 100 ms, the small one's
    /// under it too; the session keeps its columns throughout.
    #[test]
    fn small_to_large_fades_out_moves_and_fades_in_without_a_resize() {
        let start = instant();
        let colours = replied();
        let (mut screen, mut drawer) = (screen(), drawer(true));
        screen.sessions(drawer.committed());
        let rest = shot(&mut screen, &drawer, (start, 0), &colours);
        assert_eq!((rest.cols, rest.fg((1, 4))), (56, Color::Reset));
        assert_eq!(rest.row(4).chars().nth(1), Some('a'));
        drawer.enlarge(&rows(), None);
        shot(&mut screen, &drawer, (start, 0), &colours);
        let out = shot(&mut screen, &drawer, (start, 50), &colours);
        assert_eq!(out.row(4).chars().nth(1), Some('a'));
        assert_eq!(out.fg((1, 4)), Color::Rgb(100, 100, 100));
        assert_eq!(out.edge(), Some(11));
        let moving = shot(&mut screen, &drawer, (start, 100 + 50), &colours);
        assert_eq!(moving.edge(), Some(25), "{}", moving.row(3));
        let inside: String = moving.row(5).chars().take(26).collect();
        assert_eq!(inside, "     │                   │", "text faded out");
        // To column 37 the edge has come 14 of its 25 columns.
        assert_eq!(moving.fg((37, 3)), Color::Rgb(88, 88, 88));
        assert_eq!(moving.fg((58, 3)), Color::Reset, "beside the list");
        let fading_in = shot(&mut screen, &drawer, (start, 300), &colours);
        assert_eq!(fading_in.edge(), Some(55));
        let done = shot(&mut screen, &drawer, (start, 350), &colours);
        assert_eq!(done.edge(), Some(55));
        for frame in [&out, &moving, &fading_in, &done] {
            assert_eq!((frame.cols, frame.resized), (56, false));
        }
        let faded_in = |shot: &Shot| {
            let row = |y| (12..40).map(move |x| (x, y));
            (4..9)
                .flat_map(row)
                .find(|cell| shot.frame.buffer[*cell].symbol() == "a")
        };
        let a = faded_in(&done).expect("the large drawer lists `a`");
        assert_eq!(done.fg(a), Color::Reset);
        // The small drawer shows beside the large one, its text back too.
        let small = |shot: &Shot| (shot.row(4).chars().nth(1), shot.fg((1, 4)));
        assert_eq!(small(&done), (Some('a'), Color::Reset));
        let half = Color::Rgb(100, 100, 100);
        assert_eq!(small(&fading_in), (Some('a'), half));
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
        assert_eq!(large.edge(), Some(55));
        drawer.close_large();
        shot(&mut screen, &drawer, (start, 0), &colours);
        let moving = shot(&mut screen, &drawer, (start, 75), &colours);
        assert_eq!(moving.edge(), Some(33));
        let inside = |shot: &Shot, left| {
            let row = shot.row(4);
            row.chars().skip(left).take(24).collect::<String>()
        };
        assert_eq!(inside(&moving, 9), inside(&large, 17), "clipped, not faded");
        assert!(inside(&moving, 9).contains('a'), "{}", moving.row(4));
        let done = shot(&mut screen, &drawer, (start, 150), &colours);
        assert_eq!(done.edge(), Some(11));
        assert_eq!(done.row(4).chars().nth(1), Some('a'));
        assert!(
            [&moving, &done]
                .iter()
                .all(|shot| shot.cols == 56 && !shot.resized)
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
        assert!(
            rest.row(3)
                .starts_with("█ top                           far")
        );
        drawer.enlarge(&rows(), None);
        shot(&mut screen, &drawer, (start, 0), &colours);
        let opening = shot(&mut screen, &drawer, (start, 75), &colours);
        assert_eq!(opening.edge(), Some(27));
        // To column 30 the edge has come 28 of its 30 columns; the list
        // will not cover column 58.
        assert_eq!(opening.fg((30, 3)), Color::Rgb(13, 13, 13));
        assert_eq!(opening.fg((58, 3)), Color::Reset);
        let open = shot(&mut screen, &drawer, (start, 150), &colours);
        assert_eq!(open.edge(), Some(55));
        drawer.close_large();
        shot(&mut screen, &drawer, (start, 150), &colours);
        let closing = shot(&mut screen, &drawer, (start, 225), &colours);
        assert_eq!(closing.edge(), Some(27));
        assert_eq!(closing.fg((30, 3)), Color::Rgb(13, 13, 13));
        let closed = shot(&mut screen, &drawer, (start, 300), &colours);
        assert!(
            closed
                .row(3)
                .starts_with("█ top                           far")
        );
        assert_eq!(closed.fg((30, 3)), Color::Reset);
        for shot in [&opening, &open, &closing, &closed] {
            assert_eq!((shot.cols, shot.resized), (68, false));
        }
        drawer.enlarge(&rows(), None);
        shot(&mut screen, &drawer, (start, 400), &colours);
        drawer.close_large();
        shot(&mut screen, &drawer, (start, 475), &colours);
        let turned = shot(&mut screen, &drawer, (start, 475), &colours);
        assert_eq!(turned.edge(), Some(27), "closing from 28 columns");
        let back = shot(&mut screen, &drawer, (start, 550), &colours);
        assert_eq!(back.edge(), Some(13));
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
        assert!(closing.row(1).starts_with("──────▄"), "{}", closing.row(1));
        // Inside the session frame, which the drawer's edge has reached.
        for cell in (8..12).flat_map(|x| (3..9).map(move |y| (x, y))) {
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
        assert_eq!(moving.edge(), Some(25));
        drawer.close_large();
        let back = shot(&mut screen, &drawer, (start, 150), &colours);
        assert_eq!(back.edge(), Some(11));
        assert_eq!(back.row(4).chars().nth(1), Some('a'));
        assert_eq!(back.fg((1, 4)), Color::Reset);
    }

    /// CHR-12 (pure supplement, #911): a host resize ends a change at
    /// once, as it ends every slide.
    #[test]
    fn a_host_resize_ends_a_change_at_once() {
        let start = instant();
        let colours = replied();
        let (mut screen, mut drawer) = (screen(), drawer(false));
        shot(&mut screen, &drawer, (start, 0), &colours);
        drawer.enlarge(&rows(), None);
        shot(&mut screen, &drawer, (start, 0), &colours);
        screen.resize(TerminalSize { cols: 72, rows: 14 });
        let resized = shot(&mut screen, &drawer, (start, 75), &colours);
        assert_eq!(resized.edge(), Some(55));
        assert_eq!(resized.fg((58, 3)), Color::Reset);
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
        assert_eq!(opening.edge(), Some(27));
        assert_eq!(opening.fg((30, 3)), Color::Reset);
        shot(&mut screen, &drawer, (start, 150), &colours);
        drawer.close_large();
        shot(&mut screen, &drawer, (start, 150), &colours);
        let closing = shot(&mut screen, &drawer, (start, 225), &colours);
        assert_eq!(closing.fg((30, 3)), Color::Rgb(13, 13, 13), "fades again");
        shot(&mut screen, &drawer, (start, 300), &colours);
        screen.slide_time(Duration::ZERO);
        screen.text_fades((Duration::ZERO, Duration::ZERO));
        drawer.enlarge(&rows(), None);
        let at_once = shot(&mut screen, &drawer, (start, 300), &colours);
        assert_eq!(at_once.edge(), Some(55));
        assert_eq!(at_once.fg((58, 3)), Color::Reset);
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
        crate::logging::apart();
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

    /// CHR-11 and DRW-11 (pure supplement, #1485): what lies behind the
    /// large drawer, the band, the session and the small drawer, is dark
    /// from the first frame of its opening to the last before it closes,
    /// however the drawer moves, and the drawer itself never is.
    #[test]
    fn chr_11_the_backdrop_shows_as_long_as_the_large_drawer_is_open() {
        use crate::theme::Settings;
        use climon2_core::config::tui::TuiSettings;
        let direct = Some(std::ffi::OsStr::new("truecolor"));
        let settings = Settings::of(&TuiSettings::default(), (None, direct));
        let mut colours = Colours::with(settings);
        for (slot, rgb) in [(Slot::Foreground, [200; 3]), (Slot::Background, [80; 3])] {
            colours.reply(Reply { slot, rgb });
        }
        let dark = Color::Rgb(40, 40, 40);
        let behind = |shot: &Shot| {
            // The band, the small drawer or the session at the left, and
            // the session at the right.
            [(0, 0), (5, 8), (59, 5)].map(|cell| shot.frame.buffer[cell].bg)
        };
        for small in [true, false] {
            let start = instant();
            let (mut screen, mut drawer) = (screen(), drawer(small));
            screen.sessions(drawer.committed());
            let rest = shot(&mut screen, &drawer, (start, 0), &colours);
            assert_eq!(behind(&rest), [Color::Reset; 3]);
            drawer.enlarge(&rows(), None);
            // The old drawer's text fades, the drawer moves over the left
            // part of the host, its new text fades in, and it rests.
            for at in [0, 50, 200, 300, 400] {
                let open = shot(&mut screen, &drawer, (start, at), &colours);
                let [band, _, session] = behind(&open);
                assert_eq!([band, session], [dark; 2], "{small} at {at}");
            }
            let open = shot(&mut screen, &drawer, (start, 400), &colours);
            assert_eq!(behind(&open), [dark; 3]);
            assert_eq!(open.frame.buffer[(30, 5)].bg, Color::Reset, "the list");
            drawer.close_large();
            for at in [400, 450, 500, 600, 700, 800] {
                let closed = shot(&mut screen, &drawer, (start, at), &colours);
                assert_eq!(closed.frame.buffer[(59, 5)].bg, Color::Reset, "{at}");
            }
        }
    }
}
