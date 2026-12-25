//! The dialogs over the panels (chrome.md, "What covers what"): the Delete
//! confirmation, the links dialog, the key bindings screen and the command
//! palette, each drawn over the backdrop it darkens (#1485), and where the
//! topmost dialog of all is, which a click outside closes.
use super::*;
use ratatui::layout::Position;

/// What drawing the dialogs leaves the frame to know.
pub(super) struct Over {
    /// The cursor of the topmost dialog drawn here that shows one.
    pub(super) cursor: Option<HostCursor>,
    /// Where the topmost dialog is.
    topmost: Option<Rect>,
    /// What a toast keeps clear of.
    clear: Vec<Rect>,
}

impl Screen {
    /// Draws the dialogs over the panels in `buffer`, and keeps for the
    /// clicks and the toasts where they are; returns the cursor of the one
    /// that shows one.
    pub(super) fn over(&mut self, scene: &Scene<'_>, buffer: &mut Buffer) -> Option<HostCursor> {
        let list = self.sessions_list(scene.drawer);
        let over = self.drawn_over(scene, buffer);
        // On a host too small nothing is drawn, whatever is open.
        let topmost = over.topmost.or(list);
        self.topmost = topmost.filter(|area| !area.is_empty());
        self.clear.extend(over.clear);
        over.cursor
    }

    fn drawn_over(&self, scene: &Scene<'_>, buffer: &mut Buffer) -> Over {
        let (under, lined) = self.dialogs();
        let dialog = crate::dialog::Look {
            lined,
            line: scene.colours.dialog_line(),
            title: crate::dialog::TITLE,
            tint: scene.tint,
            backdrop: scene.colours.backdrop(),
            track: scene.colours.track(),
        };
        let look = crate::links::Look {
            relays: scene.relays,
            theme: scene.theme,
            dialog,
        };
        let asking = scene.asking.as_ref();
        let asked = asking.map(|asking| asking.render(under, (scene.theme, dialog), buffer));
        let links = scene.links.render(look, under, buffer);
        let look = crate::bindings::Look {
            theme: scene.theme,
            heading: scene.colours.heading(scene.tint),
            dialog,
        };
        let bindings = scene.bindings.render(look, under, buffer);
        let palette = (under, dialog);
        let query = scene.palette.render(&scene.palette_look, palette, buffer);
        let palette = scene.palette.places((under, lined));
        let drawn = [
            asked,
            links.area,
            bindings.area,
            palette.map(|(area, _)| area),
        ];
        let clear = asked.into_iter().chain(links.confirmation);
        let clear = clear.chain(bindings.clear);
        Over {
            cursor: query.or(bindings.cursor).or(links.cursor),
            topmost: drawn.into_iter().flatten().next_back(),
            clear: clear.chain(palette.map(|(_, query)| query)).collect(),
        }
    }

    /// Where the large sessions drawer comes to rest, while it is open:
    /// input acts on that at once, wherever it slides.
    fn sessions_list(&self, drawer: &crate::drawer::SessionsDrawer) -> Option<Rect> {
        let place = self.drawer(drawer).filter(|_| drawer.is_large());
        place.map(|place| place.area)
    }

    /// Whether host cell `(column, row)`, from 0, is outside the topmost
    /// dialog the last frame drew: on its backdrop.
    pub(crate) fn on_backdrop(&self, (column, row): (u16, u16)) -> bool {
        let at = Position::new(column, row);
        self.topmost.is_some_and(|area| !area.contains(at))
    }
}
