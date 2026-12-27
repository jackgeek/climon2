//! Drawer slides (#860; chrome.md and sessions-drawer.md, "Animation"): how
//! far each drawer shows at a moment, and the size the session is given
//! meanwhile. Pure: every moment is an [`Instant`] the caller passes, so
//! tests inject their own and the monitor needs no test clock.
//!
//! A drawer that shrinks the session slides along one axis: the status
//! drawer down from the top, the small sessions drawer in from the left.
//! The session is resized once per change, never per frame: opening keeps
//! its old size until the drawer stops, and closing gives it the new size
//! at once, before the drawer leaves. Input acts on the end state at once,
//! so only drawing asks where a drawer is now.
use climon2_core::protocol::TerminalSize;
use ratatui::{buffer::Buffer, layout::Rect};
use std::time::{Duration, Instant};

/// One drawer's extent along its axis, in host cells, and where it is
/// heading.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Extent {
    /// Where it is heading, which input already acts on.
    to: u16,
    /// The extent the session's size leaves room for.
    sized: u16,
    /// Its slide, while one may be under way.
    motion: Option<Motion>,
}

/// A slide: where it started, when, and for how long.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Motion {
    from: u16,
    started: Instant,
    duration: Duration,
    /// Whether it changes width in its place, its left edge still, rather
    /// than moving in or out whole.
    folds: bool,
}

impl Extent {
    /// At rest at `cells`.
    pub(crate) fn rest(cells: u16) -> Self {
        Self {
            to: cells,
            sized: cells,
            motion: None,
        }
    }

    /// The extent the session's size leaves room for.
    pub(crate) fn sized(&self) -> u16 {
        self.sized
    }

    /// How wide it is drawn at `now`, before being clipped to
    /// [`Extent::shown`]: its widest while it moves in or out, and as wide
    /// as it shows while it collapses or is restored.
    pub(crate) fn full(&self, now: Instant) -> u16 {
        match self.motion {
            Some(motion) if !motion.folds => motion.from.max(self.to),
            _ => self.shown(now),
        }
    }

    /// How far it shows at `now`: in proportion to the time elapsed, and
    /// where it is heading once the slide's time is up.
    pub(crate) fn shown(&self, now: Instant) -> u16 {
        let Some(motion) = self.motion.filter(|_| self.sliding(now)) else {
            return self.to;
        };
        let elapsed = now.saturating_duration_since(motion.started).as_nanos() as i128;
        let (from, to) = (i128::from(motion.from), i128::from(self.to));
        (from + (to - from) * elapsed / motion.duration.as_nanos() as i128) as u16
    }

    /// Whether it is still sliding at `now`.
    pub(crate) fn sliding(&self, now: Instant) -> bool {
        self.motion
            .is_some_and(|motion| now.saturating_duration_since(motion.started) < motion.duration)
    }

    /// Heads for `to` from where it shows at `now`, over `duration`. The
    /// session keeps the room it has while the drawer grows, and is given
    /// the new room at once while it shrinks. A slide of no time is a
    /// jump: the session is given the new room at once.
    pub(crate) fn slide(&mut self, to: u16, now: Instant, duration: Duration) {
        if duration.is_zero() {
            *self = Self::rest(to);
            return;
        }
        let from = self.shown(now);
        *self = Self {
            to,
            sized: self.sized.min(to),
            motion: Some(Motion {
                from,
                started: now,
                duration,
                folds: false,
            }),
        };
    }

    /// [`Extent::slide`], for a drawer that collapses or is restored, which
    /// never makes it appear or leave. Already heading there, as on a host
    /// that shows it collapsed either way, it goes on as it was.
    fn fold(&mut self, to: u16, now: Instant, duration: Duration) {
        if self.to != to {
            self.slide(to, now, duration);
            self.motion = self.motion.map(|motion| Motion {
                folds: true,
                ..motion
            });
        }
    }

    /// Heads for `to` from `now`: sliding in or out over `duration`, and to
    /// another width at once. Already heading there, it goes on as it was.
    fn head(&mut self, to: u16, now: Instant, duration: Duration) {
        if slides(self.to, to) {
            self.slide(to, now, duration);
        } else if self.to != to {
            *self = Self::rest(to);
        }
    }

    /// Slides in from nothing to where it is heading, the session already
    /// sized for it: start-up, which never resizes the session.
    pub(crate) fn arrive(&mut self, now: Instant, duration: Duration) {
        *self = Self::rest(self.to);
        self.slide(self.to, now, duration);
        self.motion = self.motion.map(|motion| Motion { from: 0, ..motion });
    }

    /// Ends a slide whose time is up at `now`: the session is then sized
    /// for where it stopped. Says whether that changed the session's size.
    pub(crate) fn settle(&mut self, now: Instant) -> bool {
        if self.motion.is_none() || self.sliding(now) {
            return false;
        }
        let resized = self.sized != self.to;
        *self = Self::rest(self.to);
        resized
    }
}

/// Copies the cells of `drawn` in `source` to `buffer`, with `source`'s
/// top-left at `(x, y)`; cells that would fall outside `buffer` are left
/// out.
pub(super) fn shifted(drawn: &Buffer, source: Rect, buffer: &mut Buffer, (x, y): (u16, u16)) {
    let area = buffer.area;
    for (row, to_y) in (source.top()..source.bottom()).zip(y..area.bottom()) {
        for (column, to_x) in (source.left()..source.right()).zip(x..area.right()) {
            buffer[(to_x, to_y)] = drawn[(column, row)].clone();
        }
    }
}

/// Whether moving from `from` to `to` cells slides in or out: only a drawer
/// that appears or leaves does. A drawer that changes size, as at the status
/// drawer's 8-row threshold or a width change, jumps, unless it collapses or
/// is restored ([`Extent::fold`]).
pub(crate) fn slides(from: u16, to: u16) -> bool {
    (from == 0) != (to == 0)
}

impl super::Screen {
    /// Drawers take `duration` to slide from now on: none with animations
    /// off, when every change is immediate.
    pub(crate) fn slide_time(&mut self, duration: Duration) {
        self.slide_time = duration;
    }

    /// The sessions list's text takes `fades`, out then in, to fade out as
    /// it closes and in as it opens from now on: none with animations off
    /// (#911). The pair passes whole, so no caller can swap its halves.
    pub(crate) fn text_fades(&mut self, fades: (Duration, Duration)) {
        self.text_fades = fades;
    }

    /// The last frame took `took`, longer than the frame interval: while a
    /// change is under way, fades are skipped until every change under way
    /// is over (#911). The monitor's log says so once per change, for
    /// #860's Measure case (#946).
    pub(crate) fn overran(&mut self, took: Duration) {
        let changing = self.covering.changing();
        if changing && !self.overran {
            let took_ms = u64::try_from(took.as_millis()).unwrap_or(u64::MAX);
            tracing::info!(
                took_ms,
                "frame overran; fades skipped until the change ends"
            );
        }
        self.overran |= changing;
    }

    /// Each drawer heads for where the layout now puts it: sliding from
    /// `now` when it appears or leaves, otherwise at once. Without a
    /// moment, as after a host resize, every slide ends at once.
    pub(super) fn retarget(&mut self, now: Option<Instant>) {
        let targets = [self.origin(), self.left()];
        let duration = self.slide_time;
        let extents = [&mut self.status_slide, &mut self.drawer_slide];
        for (extent, to) in extents.into_iter().zip(targets) {
            match now {
                Some(now) => extent.head(to, now, duration),
                None => *extent = Extent::rest(to),
            }
        }
    }

    /// The small sessions drawer, collapsed or restored, slides from `now`
    /// to the width the layout now gives it, which
    /// [`Screen::retarget`](super::Screen::retarget) then leaves it to do.
    pub(super) fn refold(&mut self, now: Instant) {
        let to = self.left();
        self.drawer_slide.fold(to, now, self.slide_time);
    }

    /// [`Screen::chrome`](super::Screen::chrome), a drawer that appears or
    /// leaves sliding from `now`.
    pub(crate) fn chrome_at(&mut self, chrome: super::Chrome, now: Instant) {
        self.rechrome(chrome, Some(now));
    }

    /// [`Screen::sessions`](super::Screen::sessions), the drawer sliding
    /// from `now` as it opens, closes, collapses or is restored.
    pub(crate) fn sessions_at(&mut self, beside: Option<crate::drawer::Beside>, now: Instant) {
        self.resessioned(beside, Some(now));
    }

    /// At start-up every drawer slides in from `now`, the session already
    /// sized for it (CHR-07).
    pub(crate) fn arrive(&mut self, now: Instant) {
        let duration = self.slide_time;
        self.status_slide.arrive(now, duration);
        self.drawer_slide.arrive(now, duration);
    }

    /// Ends the slides whose time is up at `now`; says whether the session
    /// must now be resized, once, for a drawer that stopped.
    pub(crate) fn settle(&mut self, now: Instant) -> bool {
        let status = self.status_slide.settle(now);
        self.drawer_slide.settle(now) | status
    }

    /// The area round the session as the drawers show, `slid`: right of
    /// the small sessions drawer's shown columns and below the band's and
    /// any frame top's shown rows.
    pub(super) fn slid_area(&self, (top, left): (u16, u16)) -> Rect {
        let TerminalSize { cols, rows } = self.size;
        let (x, y) = (left.min(cols), top.min(rows));
        Rect::new(x, y, cols - x, rows - y)
    }

    /// Where the session's canvas is drawn as the drawers show, `slid`:
    /// [`Screen::slid_area`] less the annotations editor's rows, and the
    /// session frame and its padding while they show.
    pub(super) fn canvas_area(&self, slid: (u16, u16)) -> Rect {
        let mut area = self.slid_area(slid);
        area.height = area.height.saturating_sub(self.editor_rows());
        super::inset(area, self.inset())
    }

    /// Where the sessions drawer is drawn whole: the large one centred, and
    /// the small one below `top`, as [`Extent::full`] says while it is
    /// `sliding` at a moment, otherwise as wide as `drawer` shows while the layout gives it
    /// columns; nowhere while it takes none or the host is too small.
    pub(super) fn drawer_place(
        &self,
        drawer: &crate::drawer::SessionsDrawer,
        sliding: Option<Instant>,
        top: u16,
    ) -> Option<crate::drawer::Place> {
        if drawer.is_large() {
            return self.drawer(drawer);
        }
        let open = (self.left() != 0).then(|| drawer.shown(self.size.cols));
        let width = sliding.map_or(open.unwrap_or(0), |now| self.drawer_slide.full(now));
        self.small_place((width, drawer.drawn_shape(self.size, width)), top)
    }

    /// Where the drawer beside the session is drawn `width` columns wide
    /// and of `shape`, below `top`; nowhere with no width or on a host too
    /// small.
    pub(super) fn small_place(
        &self,
        (width, shape): (u16, crate::drawer::Shape),
        top: u16,
    ) -> Option<crate::drawer::Place> {
        let width = std::num::NonZeroU16::new(width)?;
        self.desire()?;
        let area = self.slid_area((top, 0));
        Some(self.small_in(area, (width.get(), shape)))
    }

    /// Where the drawers show at `now`: the status drawer's or bar's rows
    /// and the small sessions drawer's columns.
    pub(super) fn slid(&self, now: Instant) -> (u16, u16) {
        (self.status_slide.shown(now), self.drawer_slide.shown(now))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SLIDE: Duration = Duration::from_millis(150);

    /// An arbitrary instant the tests' clock starts from: they move it on
    /// with durations and never wait for real time to pass.
    fn epoch() -> Instant {
        super::super::frame::tests::instant()
    }

    fn ms(start: Instant, ms: u64) -> Instant {
        start + Duration::from_millis(ms)
    }

    /// DRW-11 (pure supplement, #860): opening slides from nothing to 12
    /// cells in proportion to the time elapsed, the session keeping its
    /// full size until the drawer stops; settling then resizes it once.
    #[test]
    fn opening_slides_in_and_resizes_once_when_it_stops() {
        let start = epoch();
        let mut extent = Extent::rest(0);
        extent.slide(12, start, SLIDE);
        let frames = [0, 50, 75, 149, 150, 400].map(|at| extent.shown(ms(start, at)));
        assert_eq!(frames, [0, 4, 6, 11, 12, 12]);
        assert_eq!((extent.to, extent.sized(), extent.full(start)), (12, 0, 12));
        assert!(extent.sliding(ms(start, 149)));
        assert!(!extent.settle(ms(start, 149)));
        assert_eq!(extent.sized(), 0);
        assert!(!extent.sliding(ms(start, 150)));
        assert!(extent.settle(ms(start, 150)));
        assert_eq!(extent.sized(), 12);
        assert!(!extent.settle(ms(start, 151)), "resized once");
        assert_eq!(extent.shown(ms(start, 151)), 12);
    }

    /// DRW-11 (pure supplement, #860): closing gives the session its full
    /// size at once, then slides the drawer out; it never resizes again.
    #[test]
    fn closing_resizes_first_then_slides_out() {
        let start = epoch();
        let mut extent = Extent::rest(12);
        extent.slide(0, start, SLIDE);
        assert_eq!((extent.sized(), extent.full(start)), (0, 12));
        let frames = [0, 75, 150].map(|at| extent.shown(ms(start, at)));
        assert_eq!(frames, [12, 6, 0]);
        assert!(!extent.settle(ms(start, 150)), "already resized");
        assert!(!extent.sliding(ms(start, 150)));
    }

    /// CHR-12 (pure supplement, #860): a change during a slide turns back
    /// from where the drawer shows, and the session, never resized for the
    /// open drawer, is not resized when it ends.
    #[test]
    fn a_slide_turned_back_starts_where_it_shows() {
        let start = epoch();
        let mut extent = Extent::rest(0);
        extent.slide(12, start, SLIDE);
        extent.slide(0, ms(start, 75), SLIDE);
        assert_eq!(extent.shown(ms(start, 75)), 6);
        assert_eq!(extent.shown(ms(start, 150)), 3);
        assert_eq!(extent.full(ms(start, 75)), 6);
        assert!(!extent.settle(ms(start, 225)));
        assert_eq!(extent.shown(ms(start, 225)), 0);
    }

    /// CHR-07 (pure supplement, #860): at start-up the drawer slides in
    /// with the session already sized for it, so stopping never resizes.
    #[test]
    fn arriving_slides_in_without_a_resize() {
        let start = epoch();
        let mut extent = Extent::rest(3);
        extent.arrive(start, SLIDE);
        assert_eq!(extent.sized(), 3);
        assert_eq!(extent.shown(ms(start, 50)), 1);
        assert_eq!(extent.shown(ms(start, 100)), 2);
        assert!(!extent.settle(ms(start, 150)));
        assert_eq!(extent.shown(ms(start, 150)), 3);
    }

    /// CHR-07 and DRW-11 (pure supplement, #860): with animations off, a
    /// slide of no time is immediate, the session sized for it at once;
    /// an extent at rest never resizes.
    #[test]
    fn a_slide_of_no_time_is_immediate() {
        let start = epoch();
        let mut extent = Extent::rest(0);
        extent.slide(12, start, Duration::ZERO);
        assert_eq!((extent.shown(start), extent.sized()), (12, 12));
        assert!(!extent.sliding(start));
        assert!(!extent.settle(start));
        let mut rest = Extent::rest(20);
        assert_eq!((rest.shown(start), rest.sized()), (20, 20));
        assert!(!rest.settle(start));
    }

    use super::super::{
        Chrome, Screen,
        frame::tests::{framed, text},
        tests::{keymap, model},
    };
    use climon2_core::config::tui::Width;
    use climon2_core::protocol::TerminalSize;

    const ON: Chrome = Chrome {
        on: true,
        hidden: false,
    };
    const HIDDEN: Chrome = Chrome {
        on: true,
        hidden: true,
    };

    /// A 72x10 host whose drawers slide over 150 ms, with `chrome`.
    fn screen(chrome: Chrome) -> Screen {
        let mut screen = Screen::new(TerminalSize { cols: 72, rows: 10 }, &keymap("t"), true);
        screen.chrome(chrome);
        screen.slide_time(SLIDE);
        screen
    }

    /// The session's size, the frame's `row` at `at` ms after `start`, and
    /// whether a stopped slide resized the session then.
    fn at(
        screen: &mut Screen,
        drawer: &crate::drawer::SessionsDrawer,
        (start, at): (Instant, u64),
        row: u16,
    ) -> ((u16, u16), String, bool) {
        let now = ms(start, at);
        let session = model(72, 7, b"top\r\nnext");
        let frame = framed(screen, &session, drawer, now);
        let resized = screen.settle(now);
        let desire = screen.desire().unwrap();
        let shown = text(&frame.buffer, row).trim_end().to_owned();
        ((desire.cols, desire.rows), shown, resized)
    }

    /// The first three characters of `row`.
    fn first(row: &str) -> String {
        row.chars().take(3).collect()
    }

    /// `row` with its blanks trimmed from both ends and its runs of the
    /// session frame's top edge cut to one.
    fn squeezed(row: &str) -> String {
        let mut squeezed = String::new();
        for cell in row.trim().chars() {
            if !(cell == '▄' && squeezed.ends_with('▄')) {
                squeezed.push(cell);
            }
        }
        squeezed
    }

    /// DRW-11 (pure supplement, #860): the small drawer slides in from the
    /// left, its right part first, its rule beside the session frame's
    /// top edge, while the framed session's text slides right with it,
    /// clipped at the host's edge; the session keeps its 68 columns until
    /// the drawer stops, and is then resized once, to 56.
    #[test]
    fn the_small_drawer_slides_in_and_the_session_is_resized_when_it_stops() {
        let start = epoch();
        let mut screen = screen(ON);
        let open = crate::drawer::SessionsDrawer::new(true, Width::Cells(12));
        screen.sessions_at(open.committed(), start);
        let frames = [0, 50, 75, 149].map(|ms| {
            let (desire, rule, _) = at(&mut screen, &open, (start, ms), 1);
            let (_, text, resized) = at(&mut screen, &open, (start, ms), 3);
            (desire, squeezed(&rule), text.find('█'), resized)
        });
        assert_eq!(
            frames,
            [
                ((68, 5), "▄".to_owned(), Some(0), false),
                ((68, 5), "────▄".to_owned(), Some(4), false),
                ((68, 5), "──────▄".to_owned(), Some(6), false),
                ((68, 5), "───────────▄".to_owned(), Some(11), false),
            ]
        );
        let stopped = at(&mut screen, &open, (start, 150), 3);
        let framed = format!("{:12}█ top", "");
        assert_eq!(stopped.0, (56, 5));
        assert!(stopped.1.starts_with(&framed), "{}", stopped.1);
        assert!(stopped.2);
        let after = at(&mut screen, &open, (start, 200), 3);
        assert_eq!((after.0, after.2), ((56, 5), false));
    }

    /// DRW-11 (pure supplement, #858, #911): the large drawer opened
    /// before any frame showed the small one is drawn whole at once, from
    /// the host's left edge across its own width: a change starts only
    /// from what a frame drew.
    #[test]
    fn the_large_drawer_opened_during_a_slide_is_drawn_whole() {
        let start = epoch();
        let mut screen = screen(ON);
        let mut open = crate::drawer::SessionsDrawer::new(true, Width::Cells(12))
            .with_large(Width::Cells(40), 64);
        screen.sessions_at(open.committed(), start);
        open.enlarge(&[], None);
        let (_, row, _) = at(&mut screen, &open, (start, 50), 1);
        let at = |corner| row.chars().position(|cell| cell == corner);
        assert_eq!((at('╭'), at('╮')), (Some(16), Some(55)), "{row}");
    }

    /// DRW-11 (pure supplement, #860): closing gives the session all 72
    /// columns at once, then slides the drawer out, its text clipped at
    /// the host's left edge, while the session's text slides left.
    #[test]
    fn closing_the_small_drawer_resizes_first_then_slides_it_out() {
        let start = epoch();
        let mut screen = screen(ON);
        let open = crate::drawer::SessionsDrawer::new(true, Width::Cells(12));
        screen.sessions(open.committed());
        assert_eq!(screen.desire().map(|size| size.cols), Some(56));
        let closed = crate::drawer::SessionsDrawer::new(false, Width::Cells(12));
        screen.sessions_at(closed.committed(), start);
        let frames = [0, 75, 150].map(|ms| {
            let (desire, rule, resized) = at(&mut screen, &closed, (start, ms), 1);
            (desire, squeezed(&rule), resized)
        });
        assert_eq!(
            frames,
            [
                ((68, 5), "────────────▄".to_owned(), false),
                ((68, 5), "──────▄".to_owned(), false),
                ((68, 5), "▄".to_owned(), false),
            ]
        );
    }

    /// The drawer's right edge at `at`: how many cells of rule lie before
    /// the session frame's top edge, and the columns the session is given.
    fn edge(
        screen: &mut Screen,
        drawer: &crate::drawer::SessionsDrawer,
        at: (Instant, u64),
    ) -> (usize, u16, bool) {
        let (desire, rule, resized) = self::at(screen, drawer, at, 1);
        let cells = rule.chars().take_while(|cell| *cell == '─').count();
        (cells, desire.0, resized)
    }

    /// DRW-01 and DRW-11 (pure supplement, #1455): collapsing gives the
    /// session its room at once, then the drawer narrows to its blocks, its
    /// left edge still; restoring widens it back, the session resized once,
    /// when it stops. Turned back, it goes on from where it shows.
    #[test]
    fn drw_11_the_drawer_narrows_to_its_blocks_and_widens_back() {
        let start = epoch();
        let mut screen = screen(ON);
        let mut drawer = crate::drawer::SessionsDrawer::new(true, Width::Cells(12));
        screen.sessions(drawer.committed());
        drawer.fold();
        screen.sessions_at(drawer.committed(), start);
        let frames = [0, 50, 100, 149, 150].map(|ms| edge(&mut screen, &drawer, (start, ms)));
        let wide = 63;
        assert_eq!(
            frames,
            [12, 10, 8, 6, 5].map(|cells| (cells, wide, false)),
            "narrows"
        );
        let (_, band, _) = at(&mut screen, &drawer, (start, 150), 0);
        assert!(band.starts_with("  ≫   Paint"), "{band}");
        drawer.fold();
        screen.sessions_at(drawer.committed(), ms(start, 200));
        let frames = [200, 250, 300, 350].map(|ms| edge(&mut screen, &drawer, (start, ms)));
        assert_eq!(
            frames,
            [
                (5, 63, false),
                (7, 63, false),
                (9, 63, false),
                (12, 56, true)
            ],
            "widens"
        );
        drawer.fold();
        screen.sessions_at(drawer.committed(), ms(start, 400));
        drawer.fold();
        screen.sessions_at(drawer.committed(), ms(start, 500));
        assert_eq!(edge(&mut screen, &drawer, (start, 500)).0, 8);
        assert_eq!(edge(&mut screen, &drawer, (start, 575)).0, 10);
    }

    /// DRW-11 (pure supplement, #1455): collapsed by the user while it
    /// slides in on a host too narrow for it, where it shows collapsed
    /// either way, the drawer goes on sliding in as it was.
    #[test]
    fn drw_11_collapsing_a_drawer_that_shows_collapsed_starts_no_slide() {
        let start = epoch();
        let mut screen = screen(ON);
        let mut drawer = crate::drawer::SessionsDrawer::new(true, Width::Cells(12));
        screen.resize(TerminalSize { cols: 40, rows: 24 });
        screen.sessions_at(drawer.committed(), start);
        let before = screen.drawer_slide;
        assert_eq!((before.to, before.shown(ms(start, 90))), (5, 3));
        drawer.fold();
        screen.sessions_at(drawer.committed(), ms(start, 60));
        assert_eq!(screen.drawer_slide, before);
    }

    /// DRW-11 (pure supplement, #1455): with animations off the drawer
    /// collapses and is restored at once, the session resized with it.
    #[test]
    fn drw_11_with_animations_off_collapsing_is_immediate() {
        let start = epoch();
        let mut screen = screen(ON);
        screen.slide_time(Duration::ZERO);
        let mut drawer = crate::drawer::SessionsDrawer::new(true, Width::Cells(12));
        screen.sessions(drawer.committed());
        for expected in [(5, 63, false), (12, 56, false)] {
            drawer.fold();
            screen.sessions_at(drawer.committed(), start);
            assert_eq!(edge(&mut screen, &drawer, (start, 0)), expected);
        }
    }

    /// DRW-01 (pure supplement, #1478): the collapsed drawer slides out as
    /// it is, its blocks clipped at the host's edge.
    #[test]
    fn drw_01_the_collapsed_drawer_slides_out_whole() {
        let start = epoch();
        let mut screen = screen(ON);
        let folded = |open| crate::drawer::SessionsDrawer::new(open, Width::Cells(12)).folded(true);
        screen.sessions(folded(true).committed());
        let drawer = folded(false);
        screen.sessions_at(drawer.committed(), start);
        assert_eq!(edge(&mut screen, &drawer, (start, 60)), (3, 68, false));
        let place = screen.drawer_place(&drawer, Some(ms(start, 60)), 1);
        let place = place.unwrap();
        assert_eq!(
            (place.area.width, place.shape()),
            (5, crate::drawer::Shape::Blocks)
        );
    }

    /// CHR-08 (pure supplement, #1478): with chrome off the status bar is
    /// reversed over the collapsed drawer too, one row deep.
    #[test]
    fn chr_08_the_status_bar_covers_the_collapsed_drawers_heading() {
        let mut screen = screen(Chrome { on: false, ..ON });
        let drawer = crate::drawer::SessionsDrawer::new(true, Width::Cells(12)).folded(true);
        screen.sessions(drawer.committed());
        let session = model(72, 9, b"top");
        let frame = framed(&mut screen, &session, &drawer, epoch());
        let reversed = |y| {
            let is = |x| {
                frame.buffer[(x, y)]
                    .modifier
                    .contains(ratatui::style::Modifier::REVERSED)
            };
            (0..5).filter(|&x| is(x)).count()
        };
        assert_eq!([0, 1].map(reversed), [5, 0]);
    }

    /// CHR-07 (pure supplement, #860): when the drawers come back from
    /// hidden the band slides down with the session frame's top, its
    /// padding row first, the session's text sliding down with it; the
    /// session keeps the whole host until the band stops, and is then
    /// resized once, to the frame's 68 by 5.
    #[test]
    fn the_band_slides_down_on_restore_and_resizes_when_it_stops() {
        let start = epoch();
        let mut screen = screen(HIDDEN);
        let closed = crate::drawer::SessionsDrawer::new(false, Width::Cells(12));
        screen.chrome_at(ON, start);
        let (desire, row, resized) = at(&mut screen, &closed, (start, 50), 0);
        assert_eq!(
            (desire, first(&row), resized),
            ((72, 10), "█  ".to_owned(), false)
        );
        let below = at(&mut screen, &closed, (start, 50), 1).1;
        assert!(below.starts_with("█ top"), "{below}");
        let (desire, row, resized) = at(&mut screen, &closed, (start, 150), 0);
        assert_eq!(
            (desire, first(&row), resized),
            ((68, 5), " Pa".to_owned(), true)
        );
        assert_eq!(at(&mut screen, &closed, (start, 150), 1).1, "▄".repeat(72));
        let below = at(&mut screen, &closed, (start, 150), 3).1;
        assert!(below.starts_with("█ top"), "{below}");
    }

    /// CHR-07 (pure supplement, #860): hiding the drawers gives the session
    /// the whole host at once, then the status drawer and the small
    /// drawer slide out, up and left, and nothing on them takes a click.
    #[test]
    fn hiding_resizes_first_then_both_drawers_slide_out() {
        let start = epoch();
        let mut screen = screen(ON);
        let open = crate::drawer::SessionsDrawer::new(true, Width::Cells(12));
        screen.sessions(open.committed());
        screen.chrome_at(HIDDEN, start);
        assert_eq!(
            screen.desire().map(|size| (size.cols, size.rows)),
            Some((72, 10))
        );
        let (_, row, _) = at(&mut screen, &open, (start, 50), 0);
        assert_eq!(squeezed(&row), "────────▄".to_owned());
        let (_, row, _) = at(&mut screen, &open, (start, 50), 1);
        assert!(row.starts_with("        █ "), "{row}");
        assert_eq!(screen.on_status((5, 0)), None);
        let (desire, row, resized) = at(&mut screen, &open, (start, 150), 0);
        assert_eq!((desire, row, resized), ((72, 10), "top".to_owned(), false));
    }

    /// CHR-07 (pure supplement, #860): at start-up the drawers slide in
    /// with the session already at its size, so stopping never resizes
    /// it; switching between drawer and bar, a host resize and a width
    /// change never slide; with animations off nothing does.
    #[test]
    fn start_up_slides_without_a_resize_and_other_changes_never_slide() {
        let start = epoch();
        let mut screen = screen(ON);
        let open = crate::drawer::SessionsDrawer::new(true, Width::Cells(12));
        screen.sessions(open.committed());
        screen.arrive(start);
        let (desire, row, resized) = at(&mut screen, &open, (start, 50), 0);
        assert_eq!((desire, resized), ((56, 5), false));
        assert!(row.starts_with("────█"), "{row}");
        assert!(!at(&mut screen, &open, (start, 150), 3).2);
        let off = Chrome { on: false, ..ON };
        screen.chrome_at(off, start);
        assert_eq!(screen.slid(start), (1, 12));
        let narrower = crate::drawer::SessionsDrawer::new(true, Width::Cells(8));
        screen.sessions_at(narrower.committed(), start);
        assert_eq!(screen.slid(start), (1, 8));
        screen.resize(TerminalSize { cols: 72, rows: 5 });
        screen.chrome_at(HIDDEN, start);
        screen.resize(TerminalSize { cols: 72, rows: 10 });
        assert_eq!(screen.slid(start), (0, 0));
        screen.slide_time(Duration::ZERO);
        screen.chrome_at(ON, start);
        assert_eq!(screen.slid(start), (3, 8));
        assert_eq!(screen.desire().map(|size| size.cols), Some(60));
    }

    /// CHR-07 (pure supplement, #860): only appearing and leaving slide;
    /// the 8-row switch and width changes do not.
    #[test]
    fn only_appearing_and_leaving_slide() {
        assert!(slides(0, 3));
        assert!(slides(12, 0));
        assert!(!slides(3, 1));
        assert!(!slides(12, 13));
        assert!(!slides(0, 0));
    }
}
