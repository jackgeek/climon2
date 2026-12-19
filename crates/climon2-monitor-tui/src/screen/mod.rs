//! What the monitor draws on its own alternate screen: Ratatui renders each
//! frame into a buffer, and [`crate::paint`] writes it to the host.
use crate::{
    paint::{ANSI, Frame, HostCursor, Underlines, paint},
    theme::{self, Colours, Theme},
    toast::{self, Room},
};
use climon2_core::config::tui::{ToastColors, ToastSettings};
use climon2_core::protocol::TerminalSize;
use climon2_monitor::SessionAt;
use climon2_monitor::command::{Command, ConsumerCommand, KeyMode, Keymap, LibraryCommand};
use climon2_monitor::view::{self as vt, Content, CursorShape, Modes, MouseReporting, Underline};
pub(crate) use climon2_monitor::{Canvas, Session, TakeControlScreen};
use climon2_monitor::{GONE, Recovery, View, toast::Toasts, truncate};
use ratatui::{
    buffer::{Buffer, CellDiffOption},
    layout::{Constraint, Rect},
    style::{Color, Modifier, Style},
    text::Line,
    widgets::{Paragraph, Widget},
};
use std::{io, num::NonZeroU16, time::Instant};
use unicode_width::UnicodeWidthStr;

mod band;
mod canvas;
mod covering;
mod editing;
mod fade;
mod frame;
mod growing;
mod slide;
mod status;
mod top;

use canvas::*;
pub(crate) use editing::Editing;
use frame::*;
use slide::shifted;
pub(crate) use status::Spot;
use status::Status;
use top::*;
pub(crate) use top::{error, labelled, named};

/// The status drawer's height, which the annotations editor still grows
/// from with chrome on: a top border, one inside row and a bottom border.
const DRAWER_ROWS: u16 = 3;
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
const EMPTY: &str = "No sessions to show.";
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
/// Over a lost session's retained history while a passive retry is
/// scheduled or running (spec #73, "Placeholders and states").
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

/// The overlay over a lost session's retained history or its no-content
/// state: exactly `Reconnecting...` while a retry is scheduled or running,
/// otherwise why recovery stopped.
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
    /// The open Delete confirmation, over the sessions drawer (#117).
    pub(crate) asking: Option<crate::delete::Asking<'a>>,
    /// Why the latest discovery pass was incomplete, if it was.
    pub(crate) incomplete: Option<&'a str>,
    /// The startup progress while the initial collection lasts (#266).
    pub(crate) progress: Option<String>,
    /// Whether the initial collection ended with sessions still starting.
    pub(crate) late: bool,
    /// Prefix+j's notice that no session needs attention, while it shows.
    pub(crate) notice: Option<&'a str>,
    /// The toasts, over everything else, as they look at `now`.
    pub(crate) toasts: &'a Toasts,
    /// The host's colours, which a toast's text fades toward (#859).
    pub(crate) colours: &'a Colours,
    pub(crate) now: Instant,
    pub(crate) session: Option<Session<'a>>,
    /// How the monitor colours its own cells (#848).
    pub(crate) theme: Theme,
    /// The key mode, which the status drawer shows (#851).
    pub(crate) mode: KeyMode,
    /// Whether the store notice holds, which the links slot says.
    pub(crate) store_notice: bool,
    /// The drawers' background with chrome off, if it can be made.
    pub(crate) tint: Option<Color>,
    /// The annotations editor, while it is open (#861).
    pub(crate) editing: Option<Editing<'a>>,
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
        self.palette.is_open() || self.editing.is_some() || covered(covering)
    }
}

/// Draws frames for the monitor-owned host output, and hands each on once
/// the host has taken the one before (#285). It never asks the host
/// anything.
pub(crate) struct Screen {
    /// Whether key hints are on.
    hints: bool,
    /// The empty state's key hint, unless key hints are off.
    hint: Option<String>,
    /// The command palette's hint, in Direct and in Prefixed mode, unless
    /// key hints are off.
    palette_hint: Option<[String; 2]>,
    /// The take control screen's takeover hint, while a take-control key is bound
    /// and key hints are on.
    takeover: Option<String>,
    size: TerminalSize,
    chrome: Chrome,
    /// The small sessions drawer's width while it is open (#857): the
    /// session gives it its columns.
    sessions: Option<climon2_core::config::tui::Width>,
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
    /// What the last frame drawn kept toasts clear of: a confirmation, the
    /// palette's query line and the capture prompt (toasts.md, "Keeping
    /// clear").
    clear: Vec<Rect>,
    /// Where the last frame drawn showed the shown toast, if it did.
    toasted: Option<Rect>,
    /// The last frame drawn had a toast to show and no room or clear spot
    /// for it.
    unplaced: bool,
    /// How far the status drawer or bar, and the small sessions drawer,
    /// show as they slide, and the room the session is sized for (#860).
    status_slide: slide::Extent,
    drawer_slide: slide::Extent,
    /// How long a drawer takes to slide: none with animations off.
    slide_time: std::time::Duration,
    /// Where the last frame drew the annotations editor, while it is open.
    edited: Option<crate::annotations::Layout>,
    /// How long the drawer's text takes to fade out and in between small
    /// and large: none with animations off (#911).
    text_fades: (std::time::Duration, std::time::Duration),
    /// The sessions drawer's changes to and from large (#911).
    covering: covering::Covering,
    /// The annotations editor's opening and closing slides (#911).
    growing: growing::Growing,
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
    /// The empty state names the exit command's key in its key hint, the
    /// status drawer the command palette's, spelled for the key mode, and
    /// the take control screen the take-control key, as `keymap` gives them, unless
    /// `hints` is off or the command has no key.
    pub(crate) fn new(size: TerminalSize, keymap: &Keymap, hints: bool) -> Self {
        let mut screen = Self {
            hints,
            hint: None,
            palette_hint: None,
            takeover: None,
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
            clear: Vec::new(),
            toasted: None,
            // No toast left out yet. Spelled without a literal, as `true` is
            // equivalent: every frame resets it before it is read, and with
            // no frame yet no toast shows for a requeue to move.
            unplaced: bool::default(),
            // `retarget` sets where each rests.
            status_slide: slide::Extent::rest(u16::default()),
            drawer_slide: slide::Extent::rest(u16::default()),
            slide_time: std::time::Duration::ZERO,
            edited: None,
            text_fades: (std::time::Duration::ZERO, std::time::Duration::ZERO),
            covering: covering::Covering::default(),
            growing: growing::Growing::default(),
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

    /// Where a toast saying `lines` would sit now: in the session's area,
    /// clear of what the last frame kept clear; nowhere while the host is
    /// too small.
    pub(crate) fn place(&self, lines: &toast::Lines) -> Option<Rect> {
        self.desire()?;
        let room = Room {
            viewport: self.overlay(),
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

    /// The hints name the keys `keymap` gives, from now on (#853).
    pub(crate) fn rehint(&mut self, keymap: &Keymap) {
        let hints = self.hints;
        let first = |command, mode| keymap.spelled(command, mode).into_iter().next();
        let exit = Command::Consumer(ConsumerCommand::Exit);
        let palette = Command::Consumer(ConsumerCommand::Palette);
        let take = Command::Library(LibraryCommand::TakeControl);
        let top = [KeyMode::Direct, KeyMode::Prefixed]
            .map(|mode| first(palette, mode).map(|key| format!("{key}: Commands")));
        self.palette_hint = match top {
            [Some(direct), Some(prefixed)] if hints => Some([direct, prefixed]),
            _ => None,
        };
        self.hint = first(exit, KeyMode::Direct)
            .filter(|_| hints)
            .map(|key| format!("Press {key} to exit."));
        self.takeover = first(take, KeyMode::Direct)
            .filter(|_| hints)
            .map(|key| format!("Press {key} to take control"));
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
        self.growing.rest();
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

    /// The next frame gives the small sessions drawer the columns `width`
    /// takes while it is open, and none while it is hidden; a change is
    /// painted whole, and a canvas held for other columns is dropped.
    pub(crate) fn sessions(&mut self, width: Option<climon2_core::config::tui::Width>) {
        self.resessioned(width, None);
    }

    /// [`Screen::sessions`], the drawer sliding from `now`, if given, as it
    /// opens or closes (#860).
    fn resessioned(
        &mut self,
        width: Option<climon2_core::config::tui::Width>,
        now: Option<Instant>,
    ) {
        if width != self.sessions {
            self.sessions = width;
            self.retarget(now);
            self.repaint();
            self.coherent = None;
        }
    }

    /// The host columns the small sessions drawer takes from the session:
    /// none while it or every drawer is hidden.
    pub(crate) fn left(&self) -> u16 {
        let width = self.sessions.filter(|_| self.top() != Top::Hidden);
        width.map_or(0, |width| crate::drawer::clamped(width, self.size.cols))
    }

    /// Where the sessions drawer is drawn `shown` columns wide: from
    /// below the band to the bottom of the host; nowhere while it takes no
    /// columns and is not `large`, which covers the session without taking
    /// any (#858).
    pub(crate) fn drawer(&self, (shown, large): (u16, bool)) -> Option<crate::drawer::Place> {
        let placed = large || self.left() != 0;
        let band = self.band();
        let area = Rect::new(0, band, self.size.cols, self.size.rows.saturating_sub(band));
        (placed && self.desire().is_some()).then(|| self.drawer_in(area, shown, large))
    }

    /// The sessions drawer `shown` columns wide in `area`: a large one
    /// bordered with chrome on, the small one ruled, beside the session
    /// frame while it shows.
    pub(super) fn drawer_in(&self, area: Rect, shown: u16, large: bool) -> crate::drawer::Place {
        use crate::drawer::Edge;
        let edge = match large {
            true if self.chrome.on => Edge::Border,
            true => Edge::Plain,
            false => Edge::Ruled {
                framed: self.framed(),
            },
        };
        crate::drawer::Place {
            area: Rect {
                width: shown.min(area.width),
                ..area
            },
            edge,
        }
    }

    /// The session's area: the overlay less the small sessions drawer's
    /// columns, and less the session frame and its padding while they
    /// show.
    pub(crate) fn session_area(&self) -> Rect {
        let overlay = self.overlay();
        let left = self.left().min(overlay.width);
        inset(
            Rect {
                x: left,
                width: overlay.width - left,
                ..overlay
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
    /// least 8 rows.
    pub(super) fn framed(&self) -> bool {
        self.chrome.on && self.size.rows >= FRAME_HOST_ROWS
    }

    /// The band's rows: none while every drawer is hidden.
    pub(crate) fn band(&self) -> u16 {
        BAND_ROWS * u16::from(self.top() != Top::Hidden)
    }

    /// The cells the session frame and its padding take on each side while
    /// they show.
    fn inset(&self) -> u16 {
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
            rows.saturating_sub(band),
        );
        let chrome = framed.contains(at) && !self.session_area().contains(at);
        (self.inset() > 0 && chrome).then_some(None)
    }

    /// The application area a selected controller should have: the host
    /// less the small sessions drawer's columns, the band's row and, while
    /// it shows, the session frame and its padding, or none when the host
    /// is too small to show a session. While a drawer slides in, the
    /// session keeps the room it had until it stops (#860): the frame
    /// comes and goes with the band.
    pub(crate) fn desire(&self) -> Option<TerminalSize> {
        let TerminalSize { cols, rows } = self.size;
        let top = self.status_slide.sized();
        let frame = FRAME * u16::from(top > BAND_ROWS);
        (cols >= MIN_HOST_COLS && rows >= MIN_HOST_ROWS).then(|| TerminalSize {
            cols: cols.saturating_sub(self.drawer_slide.sized() + 2 * frame),
            rows: rows.saturating_sub(top + frame),
        })
    }

    /// Where overlays are drawn: every row below the band and any session
    /// frame's top.
    pub(crate) fn overlay(&self) -> Rect {
        let top = self.origin().min(self.size.rows);
        Rect::new(0, top, self.size.cols, self.size.rows - top)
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
        centred(&[&exiting(waiting)], &mut buffer, area);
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

/// `area` less `cells` on its left, right and bottom: the session frame and
/// its padding, whose top lies above `area`.
fn inset(area: Rect, cells: u16) -> Rect {
    let x = (area.x + cells).min(area.right());
    Rect {
        x,
        width: area.width.saturating_sub(2 * cells),
        height: area.height.saturating_sub(cells),
        ..area
    }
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
        screen.sessions(Some(climon2_core::config::tui::Width::Cells(12)));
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

    /// DRW-01, CHR-03 and TRM-03 (pure supplement, #857): the open small
    /// sessions drawer lies left of the session frame, from under the band
    /// to the bottom, and the session's area inside the frame and its
    /// padding; shut, hidden or with no room for it on a narrow host, it
    /// lies nowhere and the frame has every column. With chrome off there
    /// is no frame. On a host too small for a session even the large
    /// drawer lies nowhere.
    #[test]
    fn drw_01_the_small_drawer_and_the_session_share_the_hosts_columns() {
        let small = Some(climon2_core::config::tui::Width::Cells(12));
        let placed = |(cols, rows), chrome, width, shown| {
            let mut screen = Screen::new(TerminalSize { cols, rows }, &keymap("t"), true);
            screen.chrome(chrome);
            screen.sessions(width);
            let drawer = screen.drawer(shown).map(|place| place.area);
            (drawer, screen.session_area())
        };
        let host = (60, 12);
        let beside = (Some(Rect::new(0, 1, 12, 11)), Rect::new(14, 3, 44, 7));
        assert_eq!(placed(host, ON, small, (12, false)), beside);
        let unframed = (Some(Rect::new(0, 1, 12, 11)), Rect::new(12, 1, 48, 11));
        assert_eq!(placed(host, OFF, small, (12, false)), unframed);
        let alone = (None, Rect::new(2, 3, 56, 7));
        assert_eq!(placed(host, ON, None, (12, false)), alone);
        let whole = (None, Rect::new(0, 0, 60, 12));
        assert_eq!(placed(host, HIDDEN, small, (12, false)), whole);
        let narrow = (None, Rect::new(2, 3, 13, 7));
        assert_eq!(placed((17, 12), ON, small, (12, false)), narrow);
        let large = (Some(Rect::new(0, 1, 60, 11)), Rect::new(2, 3, 56, 7));
        assert_eq!(placed(host, ON, None, (60, true)), large);
        for size in [(60, 3), (4, 12)] {
            assert_eq!(placed(size, ON, None, (60, true)).0, None, "{size:?}");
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
        let toast = Instant::now();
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
