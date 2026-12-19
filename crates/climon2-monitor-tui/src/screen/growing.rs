//! The annotations editor as it opens and closes (#911; annotations.md and
//! docs/tui/annotations.md): the status drawer, or the status bar, slides
//! down over the session to make room for the fields, the cells it will
//! cover fading as its edge reaches them, and closing slides it back up,
//! uncovering them. The session keeps its size. Without the colour replies
//! nothing fades.
//!
//! As with the covering drawer ([`super::covering`]), the change is seen at
//! the frame, and each frame keeps the editor as it drew it whole, which
//! the closing slide draws.
use super::fade::{self, Axis, Phase, Timeline, Times};
use super::*;
use crate::annotations::Layout;

/// The editor's rows as a frame drew them whole, from the host's top.
struct Grown {
    buffer: Buffer,
    /// Inside the status drawer's border: its last row is the border's
    /// bottom.
    bordered: bool,
}

impl Grown {
    /// The first row the editor draws itself: below the status drawer's or
    /// bar's own row.
    fn first(&self) -> u16 {
        [1, 2][usize::from(self.bordered)]
    }

    /// Copies the editor to `buffer` as it shows `rows` rows tall: its rows
    /// down to there and, inside the border, the border's bottom on the
    /// last of them.
    fn put(&self, rows: u16, buffer: &mut Buffer) {
        let area = self.buffer.area;
        let rows = rows.min(area.height);
        let bottom = rows - u16::from(self.bordered);
        let first = self.first().min(bottom);
        let above = Rect::new(0, first, area.width, bottom - first);
        shifted(&self.buffer, above, buffer, (0, first));
        if self.bordered && rows > 0 {
            let last = Rect::new(0, area.bottom() - 1, area.width, 1);
            shifted(&self.buffer, last, buffer, (0, rows - 1));
        }
    }
}

/// A slide of the editor under way, and the editor it closes, as drawn.
struct Change {
    timeline: Timeline,
    old: Option<Grown>,
}

/// The editor's opening and closing as the frames see them.
#[derive(Default)]
pub(super) struct Growing {
    /// The rows the editor took in the last frame: none while closed.
    seen: Option<u16>,
    /// The editor as the last frame drew it whole.
    drawn: Option<Grown>,
    change: Option<Change>,
}

impl Growing {
    /// Learns that the editor now takes `rows` rows, none while closed,
    /// at `now`: opening slides down from the status drawer's or bar's
    /// `base` rows and closing back up to them, over `times`' slide; a
    /// change of its rows while open is immediate.
    fn observe(&mut self, (rows, base): (u16, u16), now: Instant, times: Times) {
        let Some(was) = self.seen.replace(rows) else {
            return;
        };
        if (was == 0) == (rows == 0) {
            self.change = self.change.take().filter(|_| was == rows);
            return;
        }
        let running = self.change.take();
        let from = running.map_or(was.max(base), |change| change.timeline.shown(now));
        let to = rows.max(base);
        if times.slide.is_zero() || from == to {
            return;
        }
        let old = self.drawn.take().filter(|_| rows == 0);
        self.change = Some(Change {
            timeline: Timeline::new((from, to), now, times.slide()),
            old,
        });
    }

    /// The rows the editor shows at `now`.
    fn shown(&self, now: Instant) -> u16 {
        // `observe` has always seen the rows first; zero is spelled without a
        // literal, as any other default is equivalent.
        let open = self.seen.unwrap_or_default();
        self.change
            .as_ref()
            .map_or(open, |change| change.timeline.shown(now))
    }

    /// Where the slide is at `now`, ending it once it is over.
    fn phase(&mut self, now: Instant) -> Phase {
        let phase = (self.change.as_ref()).map_or(Phase::Done, |change| change.timeline.at(now));
        if phase == Phase::Done {
            self.change = None;
        }
        phase
    }

    /// Whether a slide is under way.
    pub(super) fn changing(&self) -> bool {
        self.change.is_some()
    }

    /// Ends any slide at once, as a host resize does.
    pub(super) fn rest(&mut self) {
        self.change = None;
    }
}

impl Screen {
    /// Learns where the open editor goes now, `layout`, and says how many
    /// rows from the top it shows at `now`: none while it is closed and
    /// still.
    pub(super) fn grow(&mut self, now: Instant, layout: Option<&Layout>) -> u16 {
        let rows = layout.map_or(0, |layout| layout.rows);
        let base = self.form().1;
        let times = self.times();
        self.growing.observe((rows, base), now, times);
        self.growing.shown(now)
    }

    /// The editor as it shows at `now`: at rest, its rows drawn whole;
    /// sliding, its rows down to its edge, the session's cells in `session`
    /// that it will cover fading as the edge reaches them. Keeps the
    /// editor drawn whole, `drawn`, for its closing slide.
    pub(super) fn grown(
        &mut self,
        scene: &Scene<'_>,
        drawn: Option<(Buffer, bool)>,
        (session, buffer): (Rect, &mut Buffer),
    ) {
        if let Some((buffer, bordered)) = drawn {
            self.growing.drawn = Some(Grown { buffer, bordered });
        }
        match self.growing.phase(scene.now) {
            Phase::Moving(edge) => self.sliding_editor(scene, edge, (session, buffer)),
            _ => {
                let open = self
                    .growing
                    .drawn
                    .as_ref()
                    .filter(|_| scene.editing.is_some());
                if let Some(grown) = open {
                    grown.put(grown.buffer.area.height, buffer);
                }
            }
        }
    }

    /// The editor sliding, its edge at row `edge`: the session's cells in
    /// `session` that it will cover fading as the edge reaches them, then
    /// the editor down to its edge, as it is drawn now while it opens and
    /// as it was while it closes.
    fn sliding_editor(&self, scene: &Scene<'_>, edge: u16, (session, buffer): (Rect, &mut Buffer)) {
        let Some(change) = &self.growing.change else {
            return;
        };
        if scene.colours.fades() && !self.overran {
            let (base, full) = change.timeline.span();
            let ahead = Rect::new(session.x, edge, session.width, full.saturating_sub(edge));
            fade::ahead(buffer, ahead, (Axis::Rows, edge, base), scene.colours);
        }
        let grown = [self.growing.drawn.as_ref(), change.old.as_ref()];
        if let Some(grown) = grown[usize::from(scene.editing.is_none())] {
            grown.put(edge, buffer);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{
        Chrome, Editing,
        fade::tests::TIMES,
        frame::tests::{framed_in, instant, text},
        tests::{id, keymap, model},
    };
    use super::*;
    use crate::{
        annotations::{Editor, Part},
        drawer::SessionsDrawer,
        palette::{Reply, Slot},
        theme::Colours,
    };
    use climon2_core::config::tui::Width;
    use climon2_monitor::annotations::Annotations;
    use std::time::Duration;

    /// What a frame at `at` ms after `start` shows, with the editor open
    /// or not: the session's rows, whether it must be resized, and the
    /// frame.
    fn shot(
        screen: &mut Screen,
        (start, at): (Instant, u64),
        (editor, colours): (Option<&Editor>, &Colours),
    ) -> (u16, bool, Frame) {
        let now = start + Duration::from_millis(at);
        let lines: Vec<u8> = (0..7)
            .flat_map(|row| format!("line{row}\r\n").into_bytes())
            .collect();
        let session = model(56, 7, &lines[..lines.len() - 2]);
        let values = Annotations::default();
        let editing = editor.map(|editor| Editing {
            editor,
            values: &values,
            message: None,
            label: "Paint".to_owned(),
        });
        let drawer = SessionsDrawer::new(false, Width::Cells(12));
        let frame = framed_in(screen, (&session, &drawer, &[]), now, (colours, editing));
        let resized = screen.settle(now);
        (screen.desire().unwrap().rows, resized, frame)
    }

    /// Each row's text, the session frame's sides and the blanks at
    /// either end trimmed.
    fn rows(frame: &Frame) -> Vec<String> {
        (0..10)
            .map(|y| {
                let row = text(&frame.buffer, y);
                let inside = row.trim_end().strip_suffix('█').unwrap_or(&row);
                let inside = inside.strip_prefix("█ ").unwrap_or(inside);
                inside.trim_end().to_owned()
            })
            .collect()
    }

    /// CHR-12 (pure supplement, #911): the annotations editor opens by
    /// sliding the status drawer down over the session, its bottom border
    /// first, the session's rows fading as its edge reaches them, and
    /// closes by sliding back up, uncovering them; the session keeps its
    /// seven rows throughout.
    #[test]
    fn the_editor_slides_down_over_the_session_and_back_up() {
        let start = instant();
        let mut colours = Colours::new(None);
        for (slot, rgb) in [(Slot::Foreground, [200; 3]), (Slot::Background, [0; 3])] {
            colours.reply(Reply { slot, rgb });
        }
        let mut screen = Screen::new(TerminalSize { cols: 60, rows: 10 }, &keymap("t"), true);
        screen.chrome(Chrome {
            on: true,
            hidden: false,
        });
        screen.slide_time(TIMES.slide);
        let editor = Editor::open(id(), Part::Name, &Annotations::default());
        let (_, _, closed) = shot(&mut screen, (start, 0), (None, &colours));
        assert_eq!(rows(&closed)[3], "line0");
        shot(&mut screen, (start, 0), (Some(&editor), &colours));
        let (half_rows, _, half) = shot(&mut screen, (start, 60), (Some(&editor), &colours));
        let (_, _, open) = shot(&mut screen, (start, 150), (Some(&editor), &colours));
        assert_eq!(half_rows, 5);
        assert_eq!(
            rows(&half)[3],
            "│ Colour [∅] ▌  ▌  ▌  ▌  ▌  ▌  ▌  ▌  none                  │"
        );
        assert!(rows(&half)[4].starts_with('╰'), "its bottom border first");
        assert_eq!(rows(&half)[5..7], ["line2", "line3"]);
        let fg = |frame: &Frame, row| frame.buffer[(2, row)].fg;
        // Rows 3 to 7 are covered: the edge, at row 5, has reached row 5
        // and come two thirds of the way to row 6 and half to row 7.
        assert_eq!(fg(&half, 5), Color::Rgb(0, 0, 0));
        assert_eq!(fg(&half, 6), Color::Rgb(67, 67, 67));
        assert_eq!(fg(&half, 7), Color::Rgb(100, 100, 100));
        assert_eq!(fg(&half, 8), Color::Reset);
        assert!(rows(&open)[7].starts_with('╰'));
        assert_eq!(rows(&open)[8], "", "the frame's padding");
        assert_eq!(fg(&open, 8), Color::Reset);
        shot(&mut screen, (start, 200), (None, &colours));
        let (_, _, closing) = shot(&mut screen, (start, 290), (None, &colours));
        assert!(rows(&closing)[0].starts_with(" Paint"));
        assert!(rows(&closing)[4].starts_with('╰'), "{:?}", rows(&closing));
        assert_eq!(fg(&closing, 6), Color::Rgb(67, 67, 67));
        let (sized, resized, shut) = shot(&mut screen, (start, 350), (None, &colours));
        assert_eq!(rows(&shut), rows(&closed));
        assert_eq!(fg(&shut, 6), Color::Reset);
        assert_eq!((sized, resized), (5, false), "never resized");
    }

    /// CHR-12 (pure supplement, #911): with chrome off the fields grow
    /// down below the status bar, which stays on the top row; without the
    /// colour replies the covered rows do not fade.
    #[test]
    fn with_chrome_off_the_fields_grow_below_the_bar() {
        let start = instant();
        let colours = Colours::new(None);
        let mut screen = Screen::new(TerminalSize { cols: 60, rows: 10 }, &keymap("t"), true);
        screen.chrome(Chrome {
            on: false,
            hidden: false,
        });
        screen.slide_time(TIMES.slide);
        let editor = Editor::open(id(), Part::Name, &Annotations::default());
        shot(&mut screen, (start, 0), (None, &colours));
        shot(&mut screen, (start, 0), (Some(&editor), &colours));
        let (_, _, half) = shot(&mut screen, (start, 60), (Some(&editor), &colours));
        let shown = rows(&half);
        assert!(shown[0].starts_with("Paint"), "{shown:?}");
        assert_eq!(shown[1], " Name");
        assert!(shown[2].starts_with(" Colour [∅]"));
        assert_eq!(shown[3..5], ["line2", "line3"]);
        assert_eq!(half.buffer[(0, 4)].fg, Color::Reset);
        let (_, _, open) = shot(&mut screen, (start, 150), (Some(&editor), &colours));
        assert!(rows(&open)[4].starts_with(" ───"));
        assert_eq!(rows(&open)[6], "line5");
    }

    /// #911 (pure supplement): after a frame that overran while the editor
    /// opens, its covered rows no longer fade, though the host's colours
    /// are known.
    #[test]
    fn an_overrun_frame_stops_the_editors_fade() {
        let start = instant();
        let colours = replied();
        let mut screen = chromed();
        let editor = Editor::open(id(), Part::Name, &Annotations::default());
        shot(&mut screen, (start, 0), (None, &colours));
        shot(&mut screen, (start, 0), (Some(&editor), &colours));
        screen.overran(Duration::from_secs(1));
        let (_, _, half) = shot(&mut screen, (start, 60), (Some(&editor), &colours));
        assert_eq!(half.buffer[(2, 6)].fg, Color::Reset);
    }

    /// #911 (pure supplement): an editor closed the instant it opened
    /// slides nothing, so a frame that overrans then does not stop the
    /// fade of its next opening.
    #[test]
    fn an_editor_closed_as_it_opens_leaves_no_slide() {
        let start = instant();
        let colours = replied();
        let mut screen = chromed();
        let editor = Editor::open(id(), Part::Name, &Annotations::default());
        shot(&mut screen, (start, 0), (None, &colours));
        shot(&mut screen, (start, 0), (Some(&editor), &colours));
        shot(&mut screen, (start, 0), (None, &colours));
        screen.overran(Duration::from_secs(1));
        shot(&mut screen, (start, 10), (Some(&editor), &colours));
        let (_, _, half) = shot(&mut screen, (start, 70), (Some(&editor), &colours));
        assert_eq!(half.buffer[(2, 6)].fg, Color::Rgb(67, 67, 67));
    }

    /// Colours with the host's replies, so covered rows fade.
    fn replied() -> Colours {
        let mut colours = Colours::new(None);
        for (slot, rgb) in [(Slot::Foreground, [200; 3]), (Slot::Background, [0; 3])] {
            colours.reply(Reply { slot, rgb });
        }
        colours
    }

    /// A 60x10 host with chrome on whose drawers slide over 150 ms.
    fn chromed() -> Screen {
        let mut screen = Screen::new(TerminalSize { cols: 60, rows: 10 }, &keymap("t"), true);
        screen.chrome(Chrome {
            on: true,
            hidden: false,
        });
        screen.slide_time(TIMES.slide);
        screen
    }
}
