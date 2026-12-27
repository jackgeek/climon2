//! What the monitor draws on its own alternate screen: Ratatui renders each
//! frame into a buffer, and [`crate::paint`] writes it to the host.
use crate::{
    paint::{ANSI, Frame, HostCursor, Underlines, paint},
    theme::{self, Colours, Theme},
    toast::{self, Room, Wraps},
};
use climon2_core::config::tui::{ToastColors, ToastSettings};
use climon2_core::protocol::TerminalSize;
use climon2_monitor::SessionAt;
use climon2_monitor::command::{Command, ConsumerCommand, KeyMode, Keymap};
use climon2_monitor::view::{self as vt, Content, CursorShape, Modes, MouseReporting, Underline};
pub(crate) use climon2_monitor::{Canvas, Session, TakeControlScreen};
use climon2_monitor::{
    GONE, Recovery, View,
    toast::{Kind, Toast, Toasts},
    truncate,
};
use ratatui::{
    buffer::{Buffer, CellDiffOption},
    layout::{Constraint, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Paragraph, Widget},
};
use std::{io, num::NonZeroU16, time::Instant};
use unicode_width::UnicodeWidthStr;

mod band;
mod canvas;
mod covering;
mod cue;
mod editing;
mod fade;
mod frame;
mod frozen;
mod history;
mod layout;
mod over;
mod selected;
mod slide;
mod status;
mod top;

use canvas::*;
pub(crate) use editing::Editing;
use frame::*;
pub(crate) use frozen::{Freeze, Frozen, Stretch, Subject};
use layout::inset;
use slide::shifted;
pub(crate) use status::Spot;
use status::Status;
use top::*;
pub(crate) use top::{error, named};

/// The band's height, and the status bar's (chrome.md, "The band").
const BAND_ROWS: u16 = 1;
/// The session frame and its padding, on each side of the session
/// (chrome.md, "The session frame").
const FRAME: u16 = 2;
/// The least host height that shows the session frame with chrome on;
/// below it the status bar shows, with no frame.
const FRAME_HOST_ROWS: u16 = 8;
/// The monitor's own host mouse tracking: button events (DEC 1002), as it
/// entered the host.
const OWN_TRACKING: u16 = 1002;
const NO_SELECTION: &str = "No session selected";
pub(crate) const EMPTY: &str = "No sessions to show.";
/// The body once rows exist, while nothing is selected (#107).
const UNSELECTED: &str = "No session selected.";
/// The list is incomplete: initial collection ended with sessions still
/// starting (#266).
const LATE_INCOMPLETE: &str = "Discovery incomplete: some sessions are still starting";
const TOO_SMALL: &str = "Terminal too small";
/// The take control screen once another client took control, as
/// the client executable words it.
const VIEWED_ELSEWHERE: &str = "This session is being viewed elsewhere.";
/// The take control screen while no other client is known to have
/// taken control: a session selected without acquiring it (#400).
const NOT_CONTROLLED: &str = "This session is not controlled here.";
/// A selected session with no terminal content to show (spec #73,
/// "Placeholders and states").
const NO_CONTENT: &str = "No terminal content is available.";
/// Of a lost session while a passive retry is scheduled or running (spec
/// #73, "Placeholders and states").
const RECONNECTING: &str = "Reconnecting...";
/// The smallest host that shows a session (owner decision, 2026-11-14):
/// any host under four rows or five columns is too small.
const MIN_HOST_ROWS: u16 = 4;
const MIN_HOST_COLS: u16 = 5;
/// The status slot's least width: the longest status a row shows but a
/// Windows NTSTATUS, "Awaiting resources" (an NTSTATUS widens it, #658).
const STATUS_SLOT: u16 = 18;
/// The control slot's width: the longest control, "Not controlling".
const CONTROL_SLOT: u16 = 15;
/// The control slot while the canvas is scrolled back into the session's
/// history (owner decision on #112, 2026-11-16).
const HISTORY: &str = "History";
/// The control slot over a session's retained history (chrome.md, "The
/// band"), scrolled back or not.
const READ_ONLY: &str = "Read-only";
/// The glossary's truncation notice, above the oldest history row kept
/// once older rows were discarded (owner decision on #112, 2026-11-16).
const NOTICE: &str = "[climon2: older session scrollback was discarded]";
/// SGR 4's subparameter for each underline style but single, which is
/// plain SGR 4.
const UNDERLINES: [(Underline, u8); 4] = [
    (Underline::Double, 2),
    (Underline::Curly, 3),
    (Underline::Dotted, 4),
    (Underline::Dashed, 5),
];

/// What the take control screen says of who controls the session.
fn says(screen: TakeControlScreen) -> &'static str {
    match screen {
        TakeControlScreen::TakenOver => VIEWED_ELSEWHERE,
        TakeControlScreen::NotControlled => NOT_CONTROLLED,
    }
}

/// What a lost session's read-only history tab or its no-content state says
/// of its recovery: exactly `Reconnecting...` while a retry is scheduled or
/// running, otherwise why recovery stopped.
fn overlay(recovery: &Recovery) -> String {
    match recovery {
        Recovery::Retrying(_) => RECONNECTING.to_owned(),
        Recovery::Rejected(why) => format!("Not reconnecting: {why}"),
        Recovery::Gone => GONE.to_owned(),
    }
}

/// How the monitor draws its chrome (chrome.md): `on` draws the band and
/// the session frame, off the status bar, and `hidden` hides every drawer,
/// giving the session the whole host.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct Chrome {
    pub(crate) on: bool,
    pub(crate) hidden: bool,
}

/// What shows round the session: the band with the session frame, the
/// status bar alone, or nothing.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Top {
    Band,
    Bar,
    Hidden,
}

/// Everything one frame shows.
pub(crate) struct Scene<'a> {
    /// The command palette, and how it draws its entries (#852).
    pub(crate) palette: &'a crate::command_palette::CommandPalette,
    pub(crate) palette_look: crate::command_palette::Look<'a>,
    /// The key bindings screen (#853).
    pub(crate) bindings: &'a crate::bindings::KeyBindings,
    /// The links dialog, and the relays it lists (#512).
    pub(crate) links: &'a crate::links::LinksDialog,
    pub(crate) relays: &'a [climon2_monitor::RelayView],
    pub(crate) rows: &'a [View],
    /// The sessions drawer, small (#857) or large (#858), and the selected
    /// session it marks.
    pub(crate) drawer: &'a crate::drawer::SessionsDrawer,
    pub(crate) selected: Option<&'a SessionAt>,
    /// A hub monitor's status strip for the large sessions drawer's
    /// highlight (#511).
    pub(crate) strip: Option<String>,
    /// Whether that highlight's daemon lacks `annotations-v1` (#1491).
    pub(crate) unsupported: bool,
    /// The open Delete confirmation, over the sessions drawer (#117).
    pub(crate) asking: Option<crate::delete::Asking<'a>>,
    /// Why the latest discovery pass was incomplete, if it was.
    pub(crate) incomplete: Option<&'a str>,
    /// The startup progress while the initial collection lasts (#266).
    pub(crate) progress: Option<String>,
    /// Whether the initial collection ended with sessions still starting.
    pub(crate) late: bool,
    /// The attention jump's notice that no session needs attention, while it shows.
    pub(crate) notice: Option<&'a str>,
    /// The toasts, over everything else, as they look at `now`.
    pub(crate) toasts: &'a Toasts,
    /// The host's colours, which a toast's text fades toward (#859).
    pub(crate) colours: &'a Colours,
    pub(crate) now: Instant,
    /// Whether a dropped key is flashing the reason on screen (#1503).
    pub(crate) flash: bool,
    pub(crate) session: Option<Session<'a>>,
    /// The text selection on that session, if there is one (#1505).
    pub(crate) selection: Option<&'a crate::selection::TextSelection>,
    /// How the monitor colours its own cells (#848).
    pub(crate) theme: Theme,
    /// The key mode, which the status drawer shows (#851).
    pub(crate) mode: KeyMode,
    /// Whether the prefix was pressed and the next key is awaited, which
    /// the key mode's slot says (KEY-15).
    pub(crate) waiting: bool,
    /// Whether the store notice holds, which the links slot says.
    pub(crate) store_notice: bool,
    /// The drawers' background with chrome off, if it can be made.
    pub(crate) tint: Option<Color>,
    /// The annotations editor, while it is open (#861).
    pub(crate) editing: Option<Editing<'a>>,
    /// Snapshot mode, while it is on (#1508): the frame shows its frozen
    /// one in place of everything above but the palette.
    pub(crate) freeze: Option<Freeze<'a>>,
}

/// Whether modal or overlaid UI covers the canvas: the large sessions
/// drawer, the links dialog or the key bindings screen.
pub(crate) fn covered(
    (large, links, bindings): (
        bool,
        &crate::links::LinksDialog,
        &crate::bindings::KeyBindings,
    ),
) -> bool {
    large || links.is_open() || bindings.is_open()
}

impl Scene<'_> {
    fn covered(&self) -> bool {
        let covering = (self.drawer.is_large(), self.links, self.bindings);
        self.palette.is_open() || self.edits() || covered(covering)
    }
}

/// Draws frames for the monitor-owned host output, and hands each on once
/// the host has taken the one before (#285). It never asks the host
/// anything.
pub(crate) struct Screen {
    /// Whether key hints are on.
    hints: bool,
    /// The command palette's hint, in Direct and in Prefixed mode, unless
    /// key hints are off.
    palette_hint: Option<[String; 2]>,
    /// The annotations editor's Revert cue: the command's name, after its
    /// key unless key hints are off or it has none.
    revert_cue: String,
    size: TerminalSize,
    chrome: Chrome,
    /// The drawer beside the session while it is open (#857): the session
    /// gives it its columns.
    sessions: Option<crate::drawer::Beside>,
    /// `tui.status_bar.items`, or `None` for the default layout.
    items: Option<Vec<climon2_core::config::tui::StatusItem>>,
    /// Where the last frame drew the parts of the status drawer or bar
    /// that a click acts on.
    spots: Vec<(Spot, Rect)>,
    /// The frame last handed to the host.
    painted: Frame,
    /// The toast, by when it began, whose full title the frame last handed
    /// to the host shows, until the host has taken it ([`Screen::written`]).
    titled: Option<Instant>,
    /// The newest frame drawn since, waiting for the host to take the one
    /// before, and the toast whose full title it shows: a newer one replaces
    /// it, so the host never receives an obsolete frame (#285).
    next: Option<(Frame, Option<Instant>)>,
    /// A frame came due while the host was backed up and was not drawn: it
    /// is drawn once the host has taken what it was handed, unless another
    /// frame is drawn first (#419).
    undrawn: bool,
    /// The selected session's canvas as last painted from a view with no
    /// synchronized update open: it stays while one is.
    coherent: Option<Coherent>,
    /// Where toasts sit and their border colours (`tui.toast` and
    /// `tui.theme.toast`, #859).
    toast_settings: ToastSettings,
    toast_colours: ToastColors,
    /// What the start's tip says, if it shares one: the toast that says it
    /// may take more than one line (#2082).
    tip: Option<String>,
    /// What the last frame drawn kept toasts clear of: a confirmation, the
    /// palette's query line and the capture prompt (toasts.md, "Keeping
    /// clear").
    clear: Vec<Rect>,
    /// Where the last frame drawn showed the shown toast, if it did.
    toasted: Option<Rect>,
    /// Where the last frame drew the topmost dialog, if one was open.
    topmost: Option<Rect>,
    /// The last frame drawn had a toast to show and no room or clear spot
    /// for it.
    unplaced: bool,
    /// How far the status drawer or bar, and the small sessions drawer,
    /// show as they slide, and the room the session is sized for (#860).
    status_slide: slide::Extent,
    drawer_slide: slide::Extent,
    /// How long a drawer takes to slide: none with animations off.
    slide_time: std::time::Duration,
    /// What the open annotations editor shows, which decides the rows it
    /// takes from the session (#1493).
    editing: Option<crate::annotations::Shown>,
    /// Where the last frame drew the annotations editor, while it is open.
    edited: Option<crate::annotations::Layout>,
    /// How long the large drawer's text takes to fade out and in: none with
    /// animations off (#911).
    text_fades: (std::time::Duration, std::time::Duration),
    /// The sessions drawer's changes to and from large (#911).
    covering: covering::Covering,
    /// A frame took longer than the frame interval during a fade: fades are
    /// skipped until every change is over (#911).
    overran: bool,
}

/// A session's canvas as painted from a coherent view, at one host size.
struct Coherent {
    id: SessionAt,
    /// The host cell its top-left was painted at.
    origin: (u16, u16),
    /// The whole frame's buffer; only the rows below the top row are the
    /// canvas.
    buffer: Buffer,
    underlines: Underlines,
    cursor: Option<HostCursor>,
}

impl Screen {
    /// The status drawer names the command palette's key in its hint,
    /// spelled for the key mode as `keymap` gives it, unless `hints` is off
    /// or the command has no key.
    pub(crate) fn new(size: TerminalSize, keymap: &Keymap, hints: bool) -> Self {
        let mut screen = Self {
            hints,
            palette_hint: None,
            revert_cue: String::new(),
            size,
            // The saved preferences give it at once ([`Screen::chrome`]).
            chrome: Chrome::default(),
            sessions: None,
            items: None,
            spots: Vec::new(),
            painted: Frame::default(),
            titled: None,
            next: None,
            // Nothing waits yet. Spelled `bool::default()`, false: a line
            // holding only a literal has no coverage region of its own.
            undrawn: bool::default(),
            coherent: None,
            toast_settings: ToastSettings::default(),
            toast_colours: ToastColors::default(),
            tip: None,
            clear: Vec::new(),
            toasted: None,
            topmost: None,
            // No toast left out yet. Spelled without a literal, as `true` is
            // equivalent: every frame resets it before it is read, and with
            // no frame yet no toast shows for a requeue to move.
            unplaced: bool::default(),
            // `retarget` sets where each rests.
            status_slide: slide::Extent::rest(u16::default()),
            drawer_slide: slide::Extent::rest(u16::default()),
            slide_time: std::time::Duration::ZERO,
            editing: None,
            edited: None,
            text_fades: (std::time::Duration::ZERO, std::time::Duration::ZERO),
            covering: covering::Covering::default(),
            // No change can be under way yet.
            overran: bool::default(),
        };
        screen.retarget(None);
        screen.rehint(keymap);
        screen
    }

    /// Toasts sit as `settings` say, their borders in `colours` (#859).
    pub(crate) fn toasts(&mut self, settings: ToastSettings, colours: ToastColors) {
        self.toast_settings = settings;
        self.toast_colours = colours;
    }

    /// The hint toast that says `text` is a tip.
    pub(crate) fn tip(&mut self, text: String) {
        self.tip = Some(text);
    }

    /// What `toast` says, about a session on `machine` with `name`, if any.
    pub(crate) fn says(&self, toast: &Toast, about: (Option<&str>, Option<&str>)) -> toast::Lines {
        let lines = toast::lines(toast, about);
        let tip = toast.kind == Kind::Hint && self.tip.as_ref() == Some(&toast.label);
        toast::Lines {
            wraps: if tip { Wraps::Whole } else { lines.wraps },
            ..lines
        }
    }

    /// Where a toast saying `lines` would sit now: in its viewport, clear of
    /// what the last frame kept clear; nowhere while the host is too small.
    pub(crate) fn place(&self, lines: &toast::Lines) -> Option<Rect> {
        self.desire()?;
        let room = Room {
            viewport: self.viewport(),
            settings: self.toast_settings,
            clear: &self.clear,
        };
        toast::place(lines, room)
    }

    /// Where the last frame drawn showed the toast, if it did.
    pub(crate) fn toasted(&self) -> Option<Rect> {
        self.toasted
    }

    /// Whether the last frame drawn had no room or clear spot for the
    /// shown toast, once: its consumer hands it back to the queue (TST-04).
    pub(crate) fn unplaced(&mut self) -> bool {
        std::mem::take(&mut self.unplaced)
    }

    /// The palette's hint and the Revert cue name the keys `keymap` gives,
    /// from now on (#853, #1496).
    pub(crate) fn rehint(&mut self, keymap: &Keymap) {
        let hints = self.hints;
        let first = |command, mode| keymap.spelled(command, mode).into_iter().next();
        let palette = Command::Consumer(ConsumerCommand::Palette);
        let top = [KeyMode::Direct, KeyMode::Prefixed]
            .map(|mode| first(palette, mode).map(|key| format!("{key}: Commands")));
        self.palette_hint = match top {
            [Some(direct), Some(prefixed)] if hints => Some([direct, prefixed]),
            _ => None,
        };
        let revert = Command::Consumer(ConsumerCommand::RevertField);
        // Its key acts only in the editor, so it is the same in both modes.
        let key = first(revert, KeyMode::Direct).filter(|_| hints);
        let key = key.map_or_else(String::new, |key| format!("{key}: "));
        self.revert_cue = format!("{key}{}", revert.name());
    }

    /// The next frame is painted whole, as if the host showed nothing: its
    /// keypad and mouse tracking modes are kept, as the host still has
    /// them, so a change of either is still written.
    fn repaint(&mut self) {
        let (keypad, tracking) = (self.painted.keypad, self.painted.tracking);
        self.painted = Frame {
            keypad,
            tracking,
            ..Frame::default()
        };
    }

    /// The status drawer and bar show `items`, as `tui.status_bar.items`
    /// sets them, or the default layout for `None` (#856).
    pub(crate) fn items(&mut self, items: Option<Vec<climon2_core::config::tui::StatusItem>>) {
        self.items = items;
    }

    /// The next frame is drawn at `size`, and painted whole: after a resize
    /// the host's screen may no longer hold the frame last painted.
    pub(crate) fn resize(&mut self, size: TerminalSize) {
        self.size = size;
        self.retarget(None);
        self.covering.rest();
        self.repaint();
    }

    /// The next frame draws its chrome as `chrome` says, and is painted
    /// whole, as after a resize; a canvas held for the old chrome starts at
    /// another row, so it is dropped.
    pub(crate) fn chrome(&mut self, chrome: Chrome) {
        self.rechrome(chrome, None);
    }

    /// [`Screen::chrome`], a drawer that appears or leaves sliding from
    /// `now`, if given (#860).
    fn rechrome(&mut self, chrome: Chrome, now: Option<Instant>) {
        self.chrome = chrome;
        self.retarget(now);
        self.repaint();
        self.coherent = None;
    }

    /// The next frame gives the drawer `beside` the session the columns it
    /// takes while it is open, and none while it is hidden; a change is
    /// painted whole, and a canvas held for other columns is dropped.
    pub(crate) fn sessions(&mut self, beside: Option<crate::drawer::Beside>) {
        self.resessioned(beside, None);
    }

    /// [`Screen::sessions`], the drawer sliding from `now`, if given, as it
    /// opens, closes, collapses or is restored (#860).
    fn resessioned(&mut self, beside: Option<crate::drawer::Beside>, now: Option<Instant>) {
        if beside != self.sessions {
            let before = std::mem::replace(&mut self.sessions, beside);
            let folds = beside
                .zip(before)
                .is_some_and(|(beside, before)| beside.folds(before));
            if let Some(now) = now.filter(|_| folds) {
                self.refold(now);
            }
            self.retarget(now);
            self.repaint();
            self.coherent = None;
        }
    }

    /// Whether a frame shows the selected session's canvas: nothing
    /// `covered` it and the host has room for a session.
    pub(crate) fn shows_canvas(&self, covered: bool) -> bool {
        !covered && self.desire().is_some()
    }

    /// Draws `scene`'s frame to go to the host next, showing the full title
    /// of the toast that began at `titling`, if any.
    pub(crate) fn show(&mut self, scene: &Scene<'_>, titling: Option<Instant>) -> io::Result<()> {
        let frame = self.frame(scene);
        let titling = titling.filter(|_| self.toasted.is_some());
        self.present(frame, titling)
    }

    /// The exit screen while shutdown waits for `waiting` sessions (owner
    /// decision on #118), alone in the middle of the host: nothing else is
    /// shown or takes input any more.
    pub(crate) fn exiting(&mut self, waiting: usize) -> io::Result<()> {
        let frame = self.exit_frame(waiting);
        self.present(frame, None)
    }

    /// The exit screen's frame: the count alone, centred on the host.
    fn exit_frame(&self, waiting: usize) -> Frame {
        let area = Rect::new(0, 0, self.size.cols, self.size.rows);
        let mut buffer = Buffer::empty(area);
        centred(vec![exiting(waiting).into()], &mut buffer, area);
        Frame {
            buffer,
            ..Frame::default()
        }
    }

    /// `frame`, showing the full title of the toast that began at
    /// `titling`, if any, goes to the host next, in place of any frame
    /// still waiting, unless it is the one handed to the host last.
    fn present(&mut self, frame: Frame, titling: Option<Instant>) -> io::Result<()> {
        #[cfg(feature = "test-hooks")]
        climon2_monitor::hooks::fail("draw")?;
        self.undrawn = false;
        if frame == self.painted {
            self.next = None;
            self.titled = self.titled.or(titling);
        } else {
            self.next = Some((frame, titling));
        }
        Ok(())
    }

    /// A frame came due while the host was backed up: it is drawn once the
    /// host has room (#419).
    pub(crate) fn defer(&mut self) {
        self.undrawn = true;
    }

    /// Whether a frame waits to be drawn once the host has room.
    pub(crate) fn undrawn(&self) -> bool {
        self.undrawn
    }

    /// The host has taken the frame last handed to it: the toast whose full
    /// title it shows, once.
    pub(crate) fn written(&mut self) -> Option<Instant> {
        self.titled.take()
    }

    /// The bytes that paint the waiting frame, if any, which the host is
    /// now handed: every cell, so whatever the host showed is overwritten
    /// in place, with nothing erased first and no blank screen between two
    /// frames.
    pub(crate) fn commit(&mut self) -> Option<Vec<u8>> {
        let (frame, titling) = self.next.take()?;
        let mut bytes = keypad_mode(self.painted.keypad, frame.keypad).to_vec();
        bytes.extend(tracking_mode(self.painted.tracking, frame.tracking));
        bytes.extend(paint(&frame));
        self.painted = frame;
        self.titled = titling;
        Some(bytes)
    }
}

/// What the exit screen says while shutdown waits for `waiting` sessions
/// (owner decision on #118), one session in the singular.
fn exiting(waiting: usize) -> String {
    let sessions = ["sessions", "session"][usize::from(waiting == 1)];
    format!("Exiting: waiting for {waiting} {sessions}")
}

/// The host mouse tracking an application with `reporting` asks for: none
/// while it reports nothing, when the monitor's own tracking applies.
fn tracking(reporting: MouseReporting) -> Option<u16> {
    match reporting {
        MouseReporting::Off => None,
        MouseReporting::Clicks => Some(1000),
        MouseReporting::Drag => Some(1002),
        MouseReporting::Motion => Some(1003),
    }
}

/// When the host's mouse tracking changes, the old mode reset, then the new
/// one set, so a terminal that keeps one tracking mode and one that keeps
/// each separately both end in the new one; otherwise nothing.
fn tracking_mode(painted: Option<u16>, next: Option<u16>) -> Vec<u8> {
    let from = painted.unwrap_or(OWN_TRACKING);
    let to = next.unwrap_or(OWN_TRACKING);
    if from == to {
        return Vec::new();
    }
    format!("\x1b[?{from}l\x1b[?{to}h").into_bytes()
}

/// DECKPAM or DECKPNM when the host keypad's mode changes, otherwise nothing.
fn keypad_mode(painted: bool, next: bool) -> &'static [u8] {
    match (painted, next) {
        (false, true) => b"\x1b=",
        (true, false) => b"\x1b>",
        _ => b"",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use climon2_core::keys::{ControlKey, TakeControlKey};

    /// The default keys with `take` the take-control key.
    pub(super) fn keymap(take: &str) -> Keymap {
        let prefix = ControlKey::from_byte(0x1d).unwrap();
        let take = TakeControlKey::from_name(take).unwrap();
        Keymap::new(prefix, take)
    }
    use climon2_vt::{Geometry, Limits, Model, Parser};

    /// INP-05 (pure supplement; owner decision on #111): the host's mouse
    /// tracking is switched only when it changes, the old mode reset and
    /// the new one set; an application that reports nothing leaves the
    /// monitor's own button-event tracking.
    #[test]
    fn the_host_mouse_tracking_is_written_when_it_changes() {
        assert_eq!(tracking_mode(None, Some(1003)), b"\x1b[?1002l\x1b[?1003h");
        assert_eq!(tracking_mode(Some(1003), None), b"\x1b[?1003l\x1b[?1002h");
        assert_eq!(
            tracking_mode(Some(1000), Some(1003)),
            b"\x1b[?1000l\x1b[?1003h"
        );
        assert_eq!(tracking_mode(None, Some(1002)), b"");
        assert_eq!(tracking_mode(Some(1000), Some(1000)), b"");
        assert_eq!(tracking_mode(None, None), b"");
        let levels = [
            MouseReporting::Off,
            MouseReporting::Clicks,
            MouseReporting::Drag,
            MouseReporting::Motion,
        ];
        assert_eq!(
            levels.map(tracking),
            [None, Some(1000), Some(1002), Some(1003)]
        );
    }

    /// DRW-04 (pure supplement, #857): a frame painted whole after the
    /// small sessions drawer opens, a resize or a chrome change still
    /// writes a change of the host's mouse tracking and keypad modes, which
    /// the host kept.
    #[test]
    fn a_frame_painted_whole_still_writes_a_changed_mode() {
        let mut screen = Screen::new(TerminalSize { cols: 40, rows: 9 }, &keymap("t"), true);
        let mirrored = Frame {
            tracking: Some(1000),
            keypad: true,
            ..Frame::default()
        };
        screen.present(mirrored, None).unwrap();
        screen.commit().unwrap();
        let width = climon2_core::config::tui::Width::Cells(12);
        screen.sessions(crate::drawer::SessionsDrawer::new(true, width).committed());
        screen.resize(TerminalSize { cols: 40, rows: 9 });
        screen.present(screen.exit_frame(1), None).unwrap();
        let painted = painted_text(&screen.commit().unwrap());
        assert!(
            painted.starts_with("\x1b>\x1b[?1000l\x1b[?1002h"),
            "{painted:?}"
        );
    }

    /// INP-02 (pure supplement): the host keypad's mode is written only when
    /// it changes.
    #[test]
    fn the_host_keypad_mode_is_written_when_it_changes() {
        assert_eq!(keypad_mode(false, true), b"\x1b=");
        assert_eq!(keypad_mode(true, false), b"\x1b>");
        assert_eq!(keypad_mode(true, true), b"");
        assert_eq!(keypad_mode(false, false), b"");
    }

    fn desire(cols: u16, rows: u16, chrome: Chrome) -> Option<(u16, u16)> {
        let mut screen = Screen::new(TerminalSize { cols, rows }, &keymap("t"), true);
        screen.chrome(chrome);
        screen.desire().map(|size| (size.cols, size.rows))
    }

    const ON: Chrome = Chrome {
        on: true,
        hidden: false,
    };
    const OFF: Chrome = Chrome {
        on: false,
        hidden: false,
    };
    const HIDDEN: Chrome = Chrome {
        on: true,
        hidden: true,
    };

    /// TRM-03, TRM-04 and CHR-03 (pure supplement; chrome.md, "The
    /// session's area"): the session's area is the host less the band's
    /// row and the session frame's and padding's four rows and four
    /// columns with chrome on, the status bar's 1 row with chrome off or
    /// on a host under 8 rows, and nothing while the drawers are hidden; a
    /// host under four rows or five columns is too small, at each limit
    /// and one below it.
    #[test]
    fn the_sessions_area_is_the_host_less_the_band_and_frame_or_bar_unless_too_small() {
        assert_eq!(desire(120, 30, ON), Some((116, 25)));
        assert_eq!(desire(120, 8, ON), Some((116, 3)));
        assert_eq!(desire(120, 7, ON), Some((120, 6)));
        assert_eq!(desire(120, 30, OFF), Some((120, 29)));
        assert_eq!(desire(120, 30, HIDDEN), Some((120, 30)));
        assert_eq!(desire(5, 4, ON), Some((5, 3)));
        assert_eq!(desire(5, 4, HIDDEN), Some((5, 4)));
        for chrome in [ON, OFF, HIDDEN] {
            assert_eq!(desire(4, 30, chrome), None);
            assert_eq!(desire(120, 3, chrome), None);
            assert_eq!(desire(0, 0, chrome), None);
        }
    }

    /// TST-01 and TST-04 (pure supplement, #2070): a toast is placed in the
    /// host's columns right of the drawer beside the session, small or
    /// collapsed, and is at most 40% of them wide; closing the drawer or
    /// hiding them all gives it every column at once.
    #[test]
    fn tst_01_a_toast_is_placed_beside_the_small_drawer() {
        use climon2_core::config::tui::{Horizontal, ToastColors, ToastSettings, Vertical, Width};
        let settings = ToastSettings {
            position: (Vertical::Top, Horizontal::Left),
            ..ToastSettings::default()
        };
        let placed = |open, cols, chrome, text: &str| {
            let mut screen = Screen::new(TerminalSize { cols, rows: 12 }, &keymap("t"), true);
            screen.toasts(settings, ToastColors::default());
            screen.chrome(chrome);
            let drawer = crate::drawer::SessionsDrawer::new(open, Width::Cells(12));
            screen.sessions(drawer.committed());
            let lines = toast::Lines {
                first: text.to_owned(),
                ..toast::Lines::default()
            };
            screen.place(&lines).map(|rect| (rect.x, rect.width))
        };
        let long = "a toast that has more to say than it has room for";
        assert_eq!(placed(true, 72, ON, "Build"), Some((14, 9)));
        assert_eq!(placed(true, 72, ON, long), Some((14, 24)));
        assert_eq!(placed(false, 72, ON, long), Some((2, 28)));
        assert_eq!(placed(true, 72, HIDDEN, long), Some((2, 28)));
        assert_eq!(placed(true, 40, ON, long), Some((7, 14)), "collapsed");
    }

    /// TST-09 (pure supplement, #2082): only the start's tip wraps: not
    /// another hint, nor another kind of toast that says the same.
    #[test]
    fn tst_09_only_the_starts_tip_wraps() {
        let mut screen = Screen::new(TerminalSize { cols: 80, rows: 12 }, &keymap("t"), true);
        let wraps = |screen: &Screen, kind, label: &str| {
            let toast = toast::tests::toast(kind, label);
            screen.says(&toast, (None, None)).wraps == Wraps::Whole
        };
        assert!(!wraps(&screen, Kind::Hint, "a tip"), "before one is shared");
        screen.tip("a tip".to_owned());
        assert!(wraps(&screen, Kind::Hint, "a tip"));
        assert!(!wraps(&screen, Kind::Hint, "the first-run toast"));
        assert!(!wraps(&screen, Kind::Notice, "a tip"));
    }

    /// DRW-01, CHR-03 and TRM-03 (pure supplement, #857): the open small
    /// sessions drawer lies left of the session frame, from under the band
    /// to the bottom, and the session's area inside the frame and its
    /// padding; on a narrow host it is the collapsed one's width; shut,
    /// hidden or with no room for that either, it lies nowhere and the frame
    /// has every column. With chrome off there
    /// is no frame. On a host too small for a session even the large
    /// drawer lies nowhere.
    #[test]
    fn drw_01_the_small_drawer_and_the_session_share_the_hosts_columns() {
        use crate::drawer::SessionsDrawer;
        use climon2_core::config::tui::Width;
        let drawer = |open| SessionsDrawer::new(open, Width::Cells(12));
        let (small, shut) = (drawer(true), drawer(false));
        let mut list = drawer(false).with_large(Width::Cells(50), 64);
        list.enlarge(&[], None);
        let placed = |(cols, rows), chrome, drawer: &SessionsDrawer| {
            let mut screen = Screen::new(TerminalSize { cols, rows }, &keymap("t"), true);
            screen.chrome(chrome);
            screen.sessions(drawer.committed());
            let drawer = screen.drawer(drawer).map(|place| place.area);
            (drawer, screen.session_area())
        };
        let host = (72, 12);
        let beside = (Some(Rect::new(0, 1, 12, 11)), Rect::new(14, 3, 56, 7));
        assert_eq!(placed(host, ON, &small), beside);
        let unframed = (Some(Rect::new(0, 1, 12, 11)), Rect::new(12, 1, 60, 11));
        assert_eq!(placed(host, OFF, &small), unframed);
        let alone = (None, Rect::new(2, 3, 68, 7));
        assert_eq!(placed(host, ON, &shut), alone);
        let whole = (None, Rect::new(0, 0, 72, 12));
        assert_eq!(placed(host, HIDDEN, &small), whole);
        let narrow = (Some(Rect::new(0, 1, 5, 11)), Rect::new(7, 3, 62, 7));
        assert_eq!(placed((71, 12), ON, &small), narrow, "collapsed");
        let least = (None, Rect::new(2, 3, 10, 7));
        assert_eq!(placed((14, 12), ON, &small), least);
        let large = (Some(Rect::new(11, 1, 50, 10)), Rect::new(2, 3, 68, 7));
        assert_eq!(placed(host, ON, &list), large);
        let bare = (Some(Rect::new(11, 1, 50, 10)), Rect::new(0, 0, 72, 12));
        assert_eq!(placed(host, HIDDEN, &list), bare, "no band");
        for size in [(60, 3), (4, 12)] {
            assert_eq!(placed(size, ON, &list).0, None, "{size:?}");
        }
    }

    pub(super) fn id() -> SessionAt {
        SessionAt::local("00000000-0000-4000-8000-000000000001".parse().unwrap())
    }

    /// Owner decision on #118 (pure supplement): the exit screen counts the
    /// sessions shutdown still waits for, one in the singular.
    #[test]
    fn the_exit_screen_counts_the_sessions_it_waits_for() {
        assert_eq!(exiting(0), "Exiting: waiting for 0 sessions");
        assert_eq!(exiting(1), "Exiting: waiting for 1 session");
        assert_eq!(exiting(2), "Exiting: waiting for 2 sessions");
    }

    /// What `bytes`, a painted frame, say.
    fn painted_text(bytes: &[u8]) -> String {
        String::from_utf8_lossy(bytes).into_owned()
    }

    /// #285 (pure supplement): frames drawn before the host takes the one
    /// before are not queued: the newest replaces any waiting, one the host
    /// was handed last replaces nothing and cancels a waiting one, and
    /// each frame is handed over once.
    #[test]
    fn only_the_newest_frame_waits_for_the_host() {
        let mut screen = Screen::new(TerminalSize { cols: 40, rows: 9 }, &keymap("t"), true);
        screen.exiting(3).unwrap();
        let first = painted_text(&screen.commit().unwrap());
        assert!(first.contains("for 3 sessions"), "{first}");
        assert_eq!(screen.commit(), None);
        screen.exiting(2).unwrap();
        screen.exiting(1).unwrap();
        let newest = painted_text(&screen.commit().unwrap());
        assert!(newest.contains("for 1 session"), "{newest}");
        assert!(!newest.contains("for 2"), "{newest}");
        screen.exiting(0).unwrap();
        screen.exiting(1).unwrap();
        assert_eq!(screen.commit(), None);
        // After a resize the host may no longer show what it was handed.
        screen.resize(TerminalSize { cols: 40, rows: 9 });
        screen.exiting(1).unwrap();
        assert!(screen.commit().is_some());
    }

    /// #419 (pure supplement): a frame deferred while the host is backed
    /// up waits to be drawn until any frame is drawn, the exit screen
    /// included, which then goes to the host instead.
    #[test]
    fn a_deferred_frame_waits_until_another_is_drawn() {
        let mut screen = Screen::new(TerminalSize { cols: 40, rows: 9 }, &keymap("t"), true);
        assert!(!screen.undrawn());
        screen.defer();
        assert!(screen.undrawn());
        assert_eq!(screen.commit(), None);
        screen.exiting(2).unwrap();
        assert!(!screen.undrawn());
        let painted = painted_text(&screen.commit().unwrap());
        assert!(painted.contains("for 2 sessions"), "{painted}");
    }

    /// #285 and the owner decision on #115 (pure supplement): the toast
    /// whose full title a frame shows is told once the host has taken that
    /// frame: once that frame is handed over, never for a frame that was
    /// replaced first, and for the frame handed over last when a newer one
    /// is the same.
    #[test]
    fn a_frame_showing_a_title_is_told_once_it_is_written() {
        let mut screen = Screen::new(TerminalSize { cols: 40, rows: 9 }, &keymap("t"), true);
        let toast = climon2_platform::clock::epoch();
        let later = toast + std::time::Duration::from_secs(1);
        screen.present(screen.exit_frame(1), Some(toast)).unwrap();
        assert_eq!(screen.written(), None);
        screen.present(screen.exit_frame(2), None).unwrap();
        screen.commit().unwrap();
        assert_eq!(screen.written(), None);
        screen.present(screen.exit_frame(3), Some(toast)).unwrap();
        screen.commit().unwrap();
        assert_eq!(screen.written(), Some(toast));
        assert_eq!(screen.written(), None);
        screen.present(screen.exit_frame(3), Some(later)).unwrap();
        assert_eq!(screen.commit(), None);
        assert_eq!(screen.written(), Some(later));
    }

    /// Owner decision on #118 (pure supplement): the exit screen covers the
    /// whole host with its count alone, centred across and down it.
    #[test]
    fn the_exit_screen_is_its_count_alone_in_the_middle_of_the_host() {
        let screen = Screen::new(TerminalSize { cols: 40, rows: 9 }, &keymap("t"), true);
        let buffer = screen.exit_frame(1).buffer;
        assert_eq!(buffer.area, Rect::new(0, 0, 40, 9));
        let rows: Vec<String> = (0..9)
            .map(|y| (0..40).map(|x| buffer[(x, y)].symbol()).collect())
            .collect();
        let middle = format!("{:5}{:<35}", "", "Exiting: waiting for 1 session");
        for (y, row) in rows.iter().enumerate() {
            let expected = if y == 4 { middle.as_str() } else { "" };
            assert_eq!(row.trim_end(), expected.trim_end(), "row {y}");
        }
    }

    /// A model `cols` by `rows` that took `bytes`.
    pub(super) fn model(cols: u16, rows: u16, bytes: &[u8]) -> Model {
        let limits = Limits {
            bytes: 64 << 20,
            history_rows: 100,
            history_bytes: usize::MAX,
        };
        let mut model = Model::new(Geometry::for_host(cols, rows).unwrap(), limits).unwrap();
        model.feed(&mut Parser::new(), bytes).unwrap();
        model
    }

    /// `model`'s canvas on a host `cols` by `rows`: each row's symbols and
    /// the host cursor.
    pub(super) fn painted(model: &Model, cols: u16, rows: u16) -> (Buffer, Option<HostCursor>) {
        let (buffer, _, cursor) = drawn(model, cols, rows);
        (buffer, cursor)
    }

    /// [`painted`], with the frame's underline styles.
    pub(super) fn drawn(
        model: &Model,
        cols: u16,
        rows: u16,
    ) -> (Buffer, Underlines, Option<HostCursor>) {
        let mut buffer = Buffer::empty(Rect::new(0, 0, cols, rows));
        let mut underlines = Underlines::new();
        let cursor = super::painted(&model.view(), (&mut buffer, (0, 1)), &mut underlines);
        (buffer, underlines, cursor)
    }

    /// The text of each host row below the top row, trailing blanks
    /// trimmed.
    pub(super) fn below(buffer: &Buffer) -> Vec<String> {
        (1..buffer.area.height)
            .map(|y| {
                let row: String = (0..buffer.area.width)
                    .map(|x| buffer[(x, y)].symbol())
                    .collect();
                row.trim_end().to_owned()
            })
            .collect()
    }
}
