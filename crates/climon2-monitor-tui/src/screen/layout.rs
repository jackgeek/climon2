//! Where each part of the screen lies (chrome.md, "The session's area"):
//! the band, the session frame and its padding, the small sessions
//! drawer and the session, as chrome, the drawers and the host's size
//! decide. Pure.
use super::*;
use crate::{
    dialog,
    drawer::{Place, SessionsDrawer, Shape},
};

impl Screen {
    /// The host columns the small sessions drawer takes from the session:
    /// none while it or every drawer is hidden.
    pub(crate) fn left(&self) -> u16 {
        let beside = self.sessions.filter(|_| !self.chrome.hidden);
        beside.map_or(0, |beside| beside.cells(self.size.cols))
    }

    /// Where the sessions `drawer` is drawn: the small or collapsed one from
    /// below the band to the bottom of the host, or to an annotations editor
    /// under it, nowhere while it takes no columns; the large one, which
    /// covers the session without taking any (#858), centred as every
    /// dialog is.
    pub(crate) fn drawer(&self, drawer: &SessionsDrawer) -> Option<Place> {
        self.desire()?;
        let under = self.dialogs().0;
        let shown = drawer.shown(self.size.cols);
        if drawer.is_large() {
            return Some(self.listed(under, shown));
        }
        (self.left() != 0).then(|| self.small_in(under, (shown, drawer.shape(self.size))))
    }

    /// The sessions list `shown` columns wide in `under`, the host below
    /// the band.
    fn listed(&self, under: Rect, shown: u16) -> crate::drawer::Place {
        let height = dialog::tallest(under, u16::MAX);
        crate::drawer::Place {
            area: dialog::centred(under, (shown, height)),
            edge: crate::drawer::Edge::Dialog {
                lined: self.chrome.on,
            },
        }
    }

    /// The drawer beside the session, `shown` columns wide and of `shape`,
    /// in `area`, which reaches the bottom of the host, less the rows of an
    /// annotations editor under it: ruled along its top, beside the session
    /// frame while it shows.
    pub(super) fn small_in(&self, area: Rect, (shown, shape): (u16, Shape)) -> Place {
        crate::drawer::Place {
            area: Rect {
                width: shown.min(area.width),
                height: area.height.saturating_sub(self.under_drawer()),
                ..area
            },
            edge: crate::drawer::Edge::Ruled {
                framed: self.framed(),
                shape,
            },
        }
    }

    /// Where dialogs may be drawn, and whether chrome draws their line: the
    /// host below the band, or nowhere while it is too small to show
    /// anything (chrome.md, "Dialogs").
    pub(crate) fn dialogs(&self) -> crate::command_palette::Under {
        let band = self.band().min(self.size.rows);
        let under = Rect::new(0, band, self.size.cols, self.size.rows - band);
        let under = self.desire().map_or(Rect::ZERO, |_| under);
        (under, self.chrome.on)
    }

    /// The session's area: the overlay less the small sessions drawer's
    /// columns and the annotations editor's rows, and less the session
    /// frame and its padding while they show.
    pub(crate) fn session_area(&self) -> Rect {
        let viewport = self.viewport();
        inset(
            Rect {
                height: viewport.height.saturating_sub(self.editor_rows()),
                ..viewport
            },
            self.inset(),
        )
    }

    /// What shows round the session: nothing while the drawers are hidden,
    /// the band and the session frame with chrome on and room for them,
    /// otherwise the status bar (chrome.md, "Chrome on and off").
    pub(crate) fn top(&self) -> Top {
        if self.chrome.hidden {
            Top::Hidden
        } else if self.framed() {
            Top::Band
        } else {
            Top::Bar
        }
    }

    /// Whether chrome draws the band with the session frame, rather than
    /// the status bar, when the band shows: chrome on, on a host of at
    /// least 8 rows that leaves the session one above any annotations
    /// editor.
    pub(super) fn framed(&self) -> bool {
        let TerminalSize { cols, rows } = self.size;
        let beside = cols.saturating_sub(self.left());
        let above = |editor| rows > BAND_ROWS + 2 * FRAME + editor;
        let fits = self
            .editing
            .is_none_or(|shown| above(shown.rows((beside, rows))));
        self.chrome.on && rows >= FRAME_HOST_ROWS && fits
    }

    /// The band's rows: none while every drawer is hidden.
    pub(crate) fn band(&self) -> u16 {
        BAND_ROWS * u16::from(self.top() != Top::Hidden)
    }

    /// Whether no session frame shows round the session's area: with
    /// chrome off, on a host under 8 rows, and while the drawers are
    /// hidden. There a drag may find no row beyond the area to rest on, so
    /// its first and last rows are edges (#2029).
    pub(crate) fn bare(&self) -> bool {
        self.top() != Top::Band
    }

    /// The cells the session frame and its padding take on each side while
    /// they show.
    pub(super) fn inset(&self) -> u16 {
        FRAME * u16::from(self.top() == Top::Band)
    }

    /// The host row the session's area starts at: below the band, and the
    /// session frame's top edge and padding, while they show.
    pub(crate) fn origin(&self) -> u16 {
        self.band() + self.inset()
    }

    /// Whether host cell `(column, row)`, from 0, is chrome round the
    /// session, on the band or the session frame, and the part of the band
    /// a click there acts on, if any.
    pub(crate) fn on_status(&self, (column, row): (u16, u16)) -> Option<Option<Spot>> {
        let at = ratatui::layout::Position::new(column, row);
        if row < self.band() {
            let spot = self.spots.iter().find(|(_, area)| area.contains(at));
            return Some(spot.map(|(spot, _)| *spot));
        }
        let (left, band) = (self.left(), self.band());
        let (cols, rows) = (self.size.cols, self.size.rows);
        let framed = Rect::new(
            left,
            band,
            cols.saturating_sub(left),
            rows.saturating_sub(band + self.editor_rows()),
        );
        let chrome = framed.contains(at) && !self.session_area().contains(at);
        chrome.then_some(None)
    }

    /// The application area a selected controller should have: the host
    /// less the small sessions drawer's columns, the band's row, the
    /// annotations editor's rows and, while it shows, the session frame and
    /// its padding, or none when the host is too small to show a session.
    /// It has a row even where the editor leaves none to show it in. While a
    /// drawer slides in, the session keeps the room it had until it stops
    /// (#860): the frame comes and goes with the band.
    pub(crate) fn desire(&self) -> Option<TerminalSize> {
        let TerminalSize { cols, rows } = self.size;
        let top = self.status_slide.sized();
        let frame = FRAME * u16::from(top > BAND_ROWS);
        self.fits().then(|| TerminalSize {
            cols: cols.saturating_sub(self.drawer_slide.sized() + 2 * frame),
            rows: rows.saturating_sub(top + frame + self.editor_rows()).max(1),
        })
    }

    /// Whether the host is large enough to show a session.
    pub(super) fn fits(&self) -> bool {
        self.size.cols >= MIN_HOST_COLS && self.size.rows >= MIN_HOST_ROWS
    }

    /// Where toasts are placed (toasts.md, "Terms"): the overlay less the
    /// columns of the drawer beside the session. A drawer that covers the
    /// session and the annotations editor leave it as it is.
    pub(super) fn viewport(&self) -> Rect {
        let overlay = self.overlay();
        let left = self.left().min(overlay.width);
        Rect {
            x: left,
            width: overlay.width - left,
            ..overlay
        }
    }

    /// The host below the band and any session frame's top, which toasts
    /// and the session share with the drawer beside them.
    pub(crate) fn overlay(&self) -> Rect {
        let top = self.origin().min(self.size.rows);
        Rect::new(0, top, self.size.cols, self.size.rows - top)
    }
}

/// `area` less `cells` on its left, right and bottom: the session frame and
/// its padding, whose top lies above `area`.
pub(super) fn inset(area: Rect, cells: u16) -> Rect {
    let x = (area.x + cells).min(area.right());
    Rect {
        x,
        width: area.width.saturating_sub(2 * cells),
        height: area.height.saturating_sub(cells),
        ..area
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::keymap;
    use super::*;

    /// CLP-04 (pure supplement, #2029): the session's area is bare of the
    /// session frame with chrome off, on a host under 8 rows, and while
    /// the drawers are hidden, with chrome on or off; with chrome on and
    /// room for the frame it is not.
    #[test]
    fn clp_04_the_sessions_area_is_bare_wherever_no_session_frame_shows() {
        let bare = |rows: u16, on: bool, hidden: bool| {
            let mut screen = Screen::new(TerminalSize { cols: 80, rows }, &keymap("t"), true);
            screen.chrome(Chrome { on, hidden });
            screen.bare()
        };
        assert!(!bare(8, true, false));
        assert!(bare(7, true, false), "under 8 rows");
        assert!(bare(24, false, false), "chrome off");
        assert!(bare(24, true, true) && bare(24, false, true), "hidden");
    }
}
