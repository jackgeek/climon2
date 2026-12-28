//! The sessions drawer as it is drawn (#860, #911; sessions-drawer.md and
//! docs/tui/drawers.md, "Animation"). The small drawer slides in and out
//! beside the session ([`super::slide`]). The large drawer, a dialog over
//! the session and any small drawer, never moves: it opens in its place, its
//! text fading in where the settings say so (by default it is there at once),
//! and closing fades its text out before it goes. Without
//! the colour replies nothing fades, and it is simply there or gone. Neither
//! resizes the session.
//!
//! The change is seen at the frame: input has already acted on its end
//! state, so a frame compares the drawer with the last one it drew, and
//! keeps the large drawer as it drew it, which closing fades out.
use super::fade::{self, Fade};
use super::*;
use crate::drawer::{Place, SessionsDrawer};
use std::time::Duration;

/// The large drawer as a frame drew it, where it was.
struct Drawn {
    place: Place,
    buffer: Buffer,
}

/// The large drawer's changes as the frames see them.
#[derive(Default)]
pub(super) struct Covering {
    /// Whether the last frame had it open.
    seen: Option<bool>,
    drawn: Option<Drawn>,
    fade: Option<Fade>,
}

impl Covering {
    /// Learns whether the large drawer is `open` at `now`: once that
    /// changes, its text fades for the `(out, into)` it takes to go or
    /// come, unless it was fading still, when the change is immediate.
    fn observe(&mut self, open: bool, now: Instant, (out, into): (Duration, Duration)) {
        if self.seen.replace(open).is_none_or(|was| was == open) {
            return;
        }
        let lasts = [out, into][usize::from(open)];
        self.fade = match self.fade.take() {
            Some(_) => None,
            None => Fade::new(open, now, lasts),
        };
    }

    /// How far its text has faded at `now`, ending a fade that is over.
    fn faded(&mut self, now: Instant) -> Option<f64> {
        let share = self.fade.as_ref().and_then(|fade| fade.at(now));
        if share.is_none() {
            self.fade = None;
        }
        share
    }

    /// Whether a change is under way.
    pub(super) fn changing(&self) -> bool {
        self.fade.is_some()
    }

    /// Ends any change at once, as a host resize does.
    pub(super) fn rest(&mut self) {
        self.fade = None;
    }
}

/// What a sessions drawer frame draws with.
struct Drawing<'a, 'b> {
    look: &'a crate::drawer::Look<'b>,
    drawer: &'a SessionsDrawer,
    colours: &'a crate::theme::Colours,
    /// The small drawer under the large one, and how many of its columns
    /// show.
    under: Option<(Place, u16)>,
}

impl Screen {
    /// The sessions drawer, while it is open, slides or fades: small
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
        let moving = Some(scene.now).filter(|now| self.drawer_slide.sliding(*now));
        let sliding = moving.filter(|_| !scene.drawer.is_large());
        let under = moving.map_or(self.left(), |now| self.drawer_slide.full(now));
        let place = self.drawer_place(scene.drawer, sliding, top);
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
            under: self
                .small_place((under, scene.drawer.drawn_shape(self.size, under)), top)
                .map(|place| (place, left)),
        };
        let faded = self.list_faded(scene);
        if scene.drawer.is_large() {
            return self.large_drawer(&drawing, (place, faded), buffer);
        }
        if let Some(place) = place {
            small_drawer(&drawing, (place, sliding.map(|_| left)), buffer);
        }
        if let Some(share) = faded {
            self.leaving(&drawing, share, buffer);
        }
        None
    }

    /// How far the large drawer's text has faded in this frame of `scene`,
    /// while it opens or closes: it fades only with the colour replies, and
    /// not once a frame overran.
    fn list_faded(&mut self, scene: &Scene<'_>) -> Option<f64> {
        let fading = scene.colours.fades() && !self.overran;
        let times = [(Duration::ZERO, Duration::ZERO), self.text_fades][usize::from(fading)];
        self.covering
            .observe(scene.drawer.is_large(), scene.now, times);
        self.covering.faded(scene.now).filter(|_| fading)
    }

    /// The large drawer in its `place`, over what it darkens, its text
    /// `faded` while it opens; kept as the last one drawn. Returns its
    /// search cursor at rest.
    fn large_drawer(
        &mut self,
        drawing: &Drawing<'_, '_>,
        (place, faded): (Option<Place>, Option<f64>),
        buffer: &mut Buffer,
    ) -> Option<HostCursor> {
        let place = place?;
        if let Some((small, left)) = drawing.under {
            small_drawer(drawing, (small, Some(left)), buffer);
        }
        drawing.colours.backdrop().behind_dialog(buffer);
        let mut drawn = Buffer::empty(place.area);
        let cursor = drawing.drawer.render(drawing.look, place, &mut drawn);
        edged(&drawn, place.area.right(), buffer);
        self.covering.drawn = Some(Drawn {
            place,
            buffer: drawn,
        });
        if let Some(share) = faded {
            fade::all(buffer, place.list(), share, drawing.colours);
        }
        cursor.filter(|_| faded.is_none())
    }

    /// The closed large drawer where it was, its text `share` faded.
    fn leaving(&self, drawing: &Drawing<'_, '_>, share: f64, buffer: &mut Buffer) {
        if let Some(Drawn { place, buffer: old }) = &self.covering.drawn {
            edged(old, place.area.right(), buffer);
            fade::all(buffer, place.list(), share, drawing.colours);
        }
    }
}

/// The small drawer in `place`, only its right part on the host's left edge
/// while `showing` says how many of its columns show.
fn small_drawer(
    drawing: &Drawing<'_, '_>,
    (place, showing): (Place, Option<u16>),
    buffer: &mut Buffer,
) {
    let mut drawn = Buffer::empty(place.area);
    drawing.drawer.drawn(drawing.look, place, &mut drawn);
    let whole = place.area.right();
    edged(
        &drawn,
        showing.map_or(whole, |left| left.min(whole)),
        buffer,
    );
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

#[cfg(test)]
pub(super) mod tests {
    use super::super::{
        Chrome,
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

    const ON: Chrome = Chrome {
        on: true,
        hidden: false,
    };

    /// A host that reported a grey `[200; 3]` foreground on black.
    pub(in crate::screen) fn replied() -> Colours {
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
        screen.slide_time(Duration::from_millis(150));
        screen.text_fades((Duration::from_millis(100), Duration::from_millis(100)));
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

    /// The cell of the large drawer's list that holds the title `a`.
    fn listed(shot: &Shot) -> Option<(u16, u16)> {
        let row = |y| (17..55).map(move |x| (x, y));
        (4..9)
            .flat_map(row)
            .find(|cell| shot.frame.buffer[*cell].symbol() == "a")
    }

    const HALF: Color = Color::Rgb(100, 100, 100);

    /// DRW-11 and CHR-12 (pure supplement, #911): with the colour replies
    /// the large drawer opens in its place at once, over the small drawer or
    /// with none, its text fading in over 100 ms, and its search has the
    /// cursor once it has. Closing fades its text out over 100 ms where it
    /// was, and then it is gone. It never moves, nothing beside or under it
    /// fades, and the session keeps its columns throughout.
    #[test]
    fn drw_11_the_large_drawer_fades_in_and_out_in_its_place() {
        for (open, cols) in [(true, 56), (false, 68)] {
            let start = instant();
            let colours = replied();
            let (mut screen, mut drawer) = (screen(), drawer(open));
            screen.sessions(drawer.committed());
            let rest = shot(&mut screen, &drawer, (start, 0), &colours);
            assert_eq!(listed(&rest), None);
            drawer.enlarge(&rows(), None);
            let [came, half, done] =
                [0, 50, 100].map(|at| shot(&mut screen, &drawer, (start, at), &colours));
            let a = listed(&done).expect("the large drawer lists `a`");
            assert_eq!(came.fg(a), Color::Rgb(0, 0, 0));
            assert_eq!(half.fg(a), HALF);
            assert_eq!(done.fg(a), Color::Reset);
            let cursor = [&came, &half, &done].map(|shot| shot.frame.cursor.is_some());
            assert_eq!(cursor, [false, false, true]);
            drawer.close_large();
            let [left, going, gone] =
                [200, 250, 300].map(|at| shot(&mut screen, &drawer, (start, at), &colours));
            assert_eq!(
                (listed(&left), left.fg(a)),
                (Some(a), Color::Rgb(200, 200, 200))
            );
            assert_eq!((listed(&going), going.fg(a)), (Some(a), HALF));
            assert_eq!(listed(&gone), None);
            for (shot, edge) in [
                (&came, Some(55)),
                (&half, Some(55)),
                (&done, Some(55)),
                (&left, Some(55)),
                (&going, Some(55)),
                (&gone, rest.edge()),
            ] {
                assert_eq!(shot.edge(), edge, "{open}");
                assert_eq!((shot.cols, shot.resized), (cols, false));
                // Beside the list, and the small drawer's or the session's
                // text left of it.
                for cell in [(58, 3), (1, 4), (3, 3)] {
                    assert_eq!(shot.fg(cell), rest.fg(cell), "{open} {cell:?}");
                }
                assert_eq!(shot.row(4).chars().nth(1), rest.row(4).chars().nth(1));
            }
        }
    }

    /// DRW-11 (pure supplement, #911): without the colour replies nothing
    /// fades: the large drawer is there at once, and gone at once.
    #[test]
    fn drw_11_without_colour_replies_the_large_drawer_comes_and_goes_at_once() {
        let start = instant();
        let colours = Colours::new(None);
        let (mut screen, mut drawer) = (screen(), drawer(true));
        screen.sessions(drawer.committed());
        shot(&mut screen, &drawer, (start, 0), &colours);
        drawer.enlarge(&rows(), None);
        let large = shot(&mut screen, &drawer, (start, 0), &colours);
        assert_eq!(large.edge(), Some(55));
        assert_eq!(large.fg(listed(&large).unwrap()), Color::Reset);
        assert!(large.frame.cursor.is_some());
        drawer.close_large();
        let small = shot(&mut screen, &drawer, (start, 0), &colours);
        assert_eq!((small.edge(), listed(&small)), (Some(11), None));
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

    /// DRW-11 (pure supplement, #860, #911): the large drawer opened while
    /// the small one slides in leaves it its slide.
    #[test]
    fn drw_11_the_small_drawer_slides_on_under_the_large_one() {
        let start = instant();
        let colours = replied();
        let (mut screen, mut drawer) = (screen(), drawer(false));
        shot(&mut screen, &drawer, (start, 0), &colours);
        drawer.arrive(&rows(), None);
        screen.sessions_at(drawer.committed(), start);
        drawer.enlarge(&rows(), None);
        for (at, small) in [(75, "──────▄"), (150, "────────────▄")]
        {
            let row = shot(&mut screen, &drawer, (start, at), &colours).row(1);
            assert!(row.starts_with(small), "{at}: {row}");
        }
    }

    /// DRW-11 (pure supplement, #1455): while the small drawer collapses,
    /// its rows keep their three lines, cut to the width it shows, until
    /// the blocks replace them, with chrome on and off; the
    /// large drawer opened meanwhile leaves it narrowing under it.
    #[test]
    fn drw_11_the_rows_show_as_the_drawer_collapses_also_under_the_large_one() {
        for on in [true, false] {
            let start = instant();
            let colours = replied();
            let (mut screen, mut drawer) = (screen(), drawer(true));
            screen.chrome(Chrome { on, hidden: false });
            screen.sessions(drawer.committed());
            let titled = |shot: &Shot| shot.frame.buffer[(1, 4)].symbol() == "a";
            let rest = shot(&mut screen, &drawer, (start, 0), &colours);
            assert!(titled(&rest), "{on}");
            drawer.fold();
            screen.sessions_at(drawer.committed(), start);
            for at in (0..150).step_by(5) {
                let narrowing = shot(&mut screen, &drawer, (start, at), &colours);
                assert!(titled(&narrowing), "{on} {at}");
            }
            let blocks = shot(&mut screen, &drawer, (start, 150), &colours);
            assert!(!titled(&blocks), "{on}");
        }
        let start = instant();
        let (mut screen, mut drawer) = (screen(), drawer(true));
        screen.sessions(drawer.committed());
        drawer.fold();
        screen.sessions_at(drawer.committed(), start);
        drawer.enlarge(&rows(), None);
        for (at, small) in [(0, "────────────▄"), (75, "─────────▄"), (150, "─────▄")]
        {
            let row = shot(&mut screen, &drawer, (start, at), &replied()).row(1);
            assert!(row.starts_with(small), "{at}: {row}");
        }
    }

    /// DRW-11 (pure supplement, #911): closing the large drawer while it
    /// fades in is immediate, and so is opening it while it fades out.
    #[test]
    fn drw_11_a_change_during_a_fade_is_immediate() {
        let start = instant();
        let colours = replied();
        let (mut screen, mut drawer) = (screen(), drawer(true));
        screen.sessions(drawer.committed());
        shot(&mut screen, &drawer, (start, 0), &colours);
        drawer.enlarge(&rows(), None);
        let fading = shot(&mut screen, &drawer, (start, 0), &colours);
        let a = listed(&fading).unwrap();
        drawer.close_large();
        let back = shot(&mut screen, &drawer, (start, 50), &colours);
        assert_eq!((back.edge(), listed(&back)), (Some(11), None));
        drawer.enlarge(&rows(), None);
        shot(&mut screen, &drawer, (start, 100), &colours);
        shot(&mut screen, &drawer, (start, 200), &colours);
        drawer.close_large();
        shot(&mut screen, &drawer, (start, 200), &colours);
        drawer.enlarge(&rows(), None);
        let again = shot(&mut screen, &drawer, (start, 250), &colours);
        assert_eq!((again.edge(), again.fg(a)), (Some(55), Color::Reset));
    }

    /// CHR-12 (pure supplement, #911): a host resize ends a fade at once,
    /// as it ends every slide.
    #[test]
    fn a_host_resize_ends_a_change_at_once() {
        let start = instant();
        let colours = replied();
        let (mut screen, mut drawer) = (screen(), drawer(false));
        shot(&mut screen, &drawer, (start, 0), &colours);
        drawer.enlarge(&rows(), None);
        shot(&mut screen, &drawer, (start, 0), &colours);
        screen.resize(TerminalSize { cols: 72, rows: 14 });
        let resized = shot(&mut screen, &drawer, (start, 50), &colours);
        assert_eq!(resized.edge(), Some(55));
        assert_eq!(resized.fg(listed(&resized).unwrap()), Color::Reset);
    }

    /// CHR-12 and #860's Measure case (pure supplement, #911): once a frame
    /// overran the frame interval, the fade under way is skipped, the
    /// drawer simply there or gone; the next change fades again. A frame
    /// that overran with no change under way skips nothing (#946). With
    /// animations off every change is immediate.
    #[test]
    fn an_overrun_skips_the_fades_and_animations_off_are_immediate() {
        let start = instant();
        let colours = replied();
        let (mut screen, mut drawer) = (screen(), drawer(false));
        shot(&mut screen, &drawer, (start, 0), &colours);
        screen.overran(Duration::from_millis(40));
        drawer.enlarge(&rows(), None);
        shot(&mut screen, &drawer, (start, 0), &colours);
        let opening = shot(&mut screen, &drawer, (start, 50), &colours);
        let a = listed(&opening).unwrap();
        assert_eq!(opening.fg(a), HALF, "no change was under way");
        screen.overran(Duration::from_millis(40));
        let opening = shot(&mut screen, &drawer, (start, 60), &colours);
        assert_eq!(opening.fg(a), Color::Reset);
        shot(&mut screen, &drawer, (start, 150), &colours);
        drawer.close_large();
        shot(&mut screen, &drawer, (start, 150), &colours);
        let closing = shot(&mut screen, &drawer, (start, 200), &colours);
        assert_eq!(closing.fg(a), HALF, "fades again");
        screen.overran(Duration::from_millis(40));
        let closed = shot(&mut screen, &drawer, (start, 210), &colours);
        assert_eq!(listed(&closed), None);
        shot(&mut screen, &drawer, (start, 300), &colours);
        screen.text_fades((Duration::ZERO, Duration::ZERO));
        drawer.enlarge(&rows(), None);
        let at_once = shot(&mut screen, &drawer, (start, 300), &colours);
        assert_eq!(at_once.fg(a), Color::Reset);
        drawer.close_large();
        let gone = shot(&mut screen, &drawer, (start, 300), &colours);
        assert_eq!(listed(&gone), None);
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
    /// however its text fades, and the drawer itself never is.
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
            for at in [0, 50, 100] {
                let open = shot(&mut screen, &drawer, (start, at), &colours);
                assert_eq!(behind(&open), [dark; 3], "{small} at {at}");
            }
            let open = shot(&mut screen, &drawer, (start, 400), &colours);
            assert_eq!(open.frame.buffer[(30, 5)].bg, Color::Reset, "the list");
            drawer.close_large();
            for at in [400, 450, 500] {
                let closed = shot(&mut screen, &drawer, (start, at), &colours);
                assert_eq!(closed.frame.buffer[(59, 5)].bg, Color::Reset, "{at}");
            }
        }
    }
}
