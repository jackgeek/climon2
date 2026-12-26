//! The monitor's terminal interface (spec #73; ADR 0011): one terminal that
//! shows every live session the monitor library tracks. It validates its
//! start before touching the host terminal, then owns the host with one
//! permanent top row, steps one [`Monitor`] on its one thread, and lists
//! the sessions in the sessions drawer, small on `Ctrl+S` and large with a
//! search on `Ctrl+G`, with a first-run toast naming the command palette's
//! key when it is due, until prefix+x or a catchable termination signal. It
//! decodes the host's input into the library's actions, paints what the
//! library offers, and delivers the library's events to the host.

mod annotations;
mod attention;
mod backdrop;
mod bells;
mod bindings;
mod buttons;
mod characters;
mod click_paste;
mod clipboard;
mod command_palette;
mod commands;
mod delete;
mod dialog;
mod drawer;
mod failstop;
mod field;
mod frames;
#[cfg(test)]
#[path = "../tests/support/give_up.rs"]
mod give_up;
mod highlight;
mod host;
mod interface;
mod keys;
mod links;
mod logging;
mod mix;
mod mouse;
mod paint;
mod pair;
mod palette;
mod preferences;
mod press;
mod queries;
mod query;
mod router;
mod screen;
mod scroll_bar;
mod selection;
mod snapshot;
mod theme;
mod tips;
mod title;
mod toast;

use bindings::KeyBindings;
use climon2_core::{
    cli::Usage,
    exit::CLIMON2_ERROR,
    monitor::{Link, MonitorArgs, Verb},
    protocol::TerminalSize,
};
use climon2_monitor::command::{
    Bindings, Command, ConsumerCommand, Context, KeyMode, Keymap, LibraryCommand, Modal, Scope,
};
use climon2_monitor::{
    self as library, Choice, Consumer, Drive, Inputs, Look, Monitor, Presence, Startup, System,
    TICK, Target, Verdict, View, saved,
    toast::Toast,
    view::{self as vt, Modes, MouseReporting},
};
use climon2_platform::{descriptor_limit, patience::Patience, terminal};
use delete::{Asking, Confirmation, Decision};
use frames::Frames;
use host::{Ending, Event, Host, Output};
use interface::{EDITOR_HOST_ROWS, Interface};
use mouse::{Area, Gestures, Mouse, Wheel};
use preferences::Preferences;
use router::{Begin, Key, Pasted, Routed, Router};
use screen::{Scene, Screen};
use std::{
    ffi::OsString,
    io, mem,
    path::Path,
    time::{Duration, Instant},
};

/// A one-line diagnostic that the thin main prints, after the host is
/// restored, with the climon2 error code.
pub use climon2_monitor::Error;

/// The CLI execs the monitor with the arguments `c2 monitor` was given,
/// argv[0] excluded: none starts the monitor, and each verb runs its link
/// command (CM6): `pair`, `list`, `edit`, `disconnect`, `reconnect` and
/// `forget`. Any other arguments are a usage error.
pub fn run(arguments: impl IntoIterator<Item = OsString>) -> Result<u32, Error> {
    let arguments =
        MonitorArgs::parse(arguments).map_err(|_| Error::from(Usage::wrong("monitor")))?;
    match arguments {
        MonitorArgs::Start => start(),
        MonitorArgs::Link(link) => linked(link),
    }
}

/// Runs the link command `link`.
fn linked(link: Link) -> Result<u32, Error> {
    match link {
        Link::Pair { relay, name } => pair::run(&relay, name.as_deref()),
        Link::List { json } => commands::list(json),
        Link::Edit { relay, edit } => commands::edit(&relay, &edit),
        Link::Named { relay, verb } => named(&relay, verb),
    }
}

/// Runs `verb` on the remembered relay `relay` names.
fn named(relay: &str, verb: Verb) -> Result<u32, Error> {
    match verb {
        Verb::Disconnect => commands::disconnect(relay),
        Verb::Reconnect => commands::reconnect(relay),
        Verb::Forget => pair::forget(relay),
    }
}

/// The monitor itself. Returns the exit status of an
/// orderly exit: 0 for prefix+x, 128 + signal for a termination signal,
/// never a session's own status. An exit whose cleanup cannot be confirmed
/// never returns: it fail-stops the process with the climon2 error code
/// (#118). Everything that can refuse it is checked before the host
/// terminal changes: terminals first, then what the monitor library
/// checks. The saved files are read last, and never refuse the monitor:
/// together they wait up to a second for a program that holds them (#1259),
/// before the host terminal changes too.
fn start() -> Result<u32, Error> {
    terminal::require_ttys()
        .map_err(|_| Error::new(CLIMON2_ERROR, "c2 monitor needs a terminal"))?;
    let startup = Startup::read()?;
    let mut patience = Patience::default();
    let preferences = Preferences::read(&startup.home, &mut patience);
    let bindings = saved::open(startup.home.keybindings(), &mut patience);
    let log = startup.log.path().to_owned();
    let filter = std::env::var("CLIMON2_LOG").ok();
    let dispatch = startup
        .log
        .dispatch(filter.as_deref())
        .map_err(|error| Error::from(error).logged(&log))?;
    let filter = filter.unwrap_or_else(|| DEFAULT_FILTER.to_owned());
    let vscode = tips::in_vscode(
        |name| std::env::var_os(name),
        library::own_session().is_some(),
    );
    let tips = tips::Start::drawn(startup.config.tui().show_tips, vscode);
    let started = Started {
        startup,
        preferences,
        bindings,
        dispatch,
        filter,
        tips,
        leaves: std::sync::Arc::new(library::Shutdown),
    };
    let dispatch = started.dispatch.clone();
    logging::everywhere(&dispatch, || monitor(started))
        .map_err(|error| Error::from(error).logged(&log))
}

/// The host bell a toast rings once the frame first showing its full title
/// has been written (docs/for-humans/protocol/monitor-host/bell.md).
const BEL: &[u8] = b"\x07";
/// The library log filter when `CLIMON2_LOG` sets none.
const DEFAULT_FILTER: &str = "info";

/// A validated start, the saved preferences and key bindings file, where the monitor's threads
/// log, the log filter every client library is given, what its tip
/// depends on, unless tips are off, and the clock its shutdown's deadline
/// runs on.
struct Started {
    startup: Startup,
    preferences: Preferences,
    bindings: saved::Opened,
    dispatch: tracing::Dispatch,
    filter: String,
    tips: Option<tips::Start>,
    leaves: std::sync::Arc<dyn library::Clock + Send + Sync>,
}

/// Records how the monitor ended: the host terminal may be gone, so a failure
/// is logged as well as returned for main to print.
fn monitor(started: Started) -> io::Result<u32> {
    tracing::info!(version = %started.startup.version, "monitor started");
    tracing::info!(effective = %started.startup.config, "monitor configuration");
    let limits = &started.startup.config.settings().limits;
    descriptor_limit::raise(library::descriptors_needed(limits));
    if let Some(problem) = started.preferences.problem() {
        tracing::warn!(%problem, "monitor preferences unusable");
    }
    let status = owned(started).inspect_err(|error| tracing::error!(%error, "monitor failed"))?;
    tracing::info!(status, "monitor stopped");
    Ok(status)
}

/// Owns the host until an ending, shuts every client down, waits out the
/// answers to its own queries, and releases the host before any diagnostic, all within `deadlines.final_host_ms` of the
/// shutdown's end (#118). A monitor that started told the host its
/// attention state, so the host hears the root clear once released (#114),
/// even after a failure, and every host gets its title back (#1504).
fn owned(started: Started) -> io::Result<u32> {
    let lanes = started.startup.config.settings().limits.lanes();
    let final_host = Duration::from_millis(lanes.final_host_ms.into());
    let log = started.startup.log.path().to_owned();
    let dispatch = started.dispatch.clone();
    let no_color = std::env::var_os("NO_COLOR");
    let colours = queries::colours_wanted(started.startup.config.tui(), no_color.as_deref());
    let (mut host, size) = Host::enter(&queries::queries(colours))?;
    let interface = Interface::start(size, started);
    let farewell = farewell(&interface);
    let (served, verdict, output) = match interface {
        Ok(interface) => interface.serve(&mut host),
        Err(error) => (Err(error), Verdict::Clean, Output::default()),
    };
    host.await_answers();
    // The allowance runs on the interface's clock, which a packaged
    // scenario moves in a test build (#1797).
    let clock = interface::interface_clock();
    let watchdog = failstop::Watchdog::arm(final_host, clock, dispatch);
    let released = host.release(output);
    let cleared = host::write_host(&farewell);
    let status = served.and_then(|ending| released.and(cleared).map(|()| ending.status()));
    let status = judged(status, verdict, &log);
    watchdog.disarm();
    status
}

/// What the released host hears last. An interface that `started` painted a
/// first frame, so it told the host the attention state and its count: the
/// root clear and the title without a count, which a host without a title
/// stack keeps. Then, either way, the host's own title back.
fn farewell<T, E>(started: &Result<T, E>) -> Vec<u8> {
    let own = match started {
        Ok(_) => [attention::CLEAR, &title::set(0)].concat(),
        Err(_) => Vec::new(),
    };
    [&own, title::POP].concat()
}

/// The exit a shutdown's `verdict` leaves: an unconfirmed departure fails
/// it, and unconfirmed cleanup fail-stops the whole process, either way
/// with any earlier failure's diagnostic first.
fn judged(status: io::Result<u32>, verdict: Verdict, log: &Path) -> io::Result<u32> {
    match verdict {
        Verdict::Clean => status,
        Verdict::Failed(why) => Err(also(status, &why)),
        Verdict::FailStop(why) => failstop::stop(&also(status, &why), log),
    }
}

/// `why`, after the failure `status` holds, if any.
fn also(status: io::Result<u32>, why: &str) -> io::Error {
    let earlier = status.err().map(|error| format!("{error}; "));
    io::Error::other(format!("{}{why}", earlier.unwrap_or_default()))
}

/// What the terminal interface shows on the host over the monitor, and
/// what it reports to the library: whether a modal covers the selected
/// session, whether the host has focus, the size it can show a session at,
/// and where a toast would sit.
struct Device {
    screen: Screen,
    /// The command palette (#852).
    palette: command_palette::CommandPalette,
    /// The saved preferences (#849).
    preferences: Preferences,
    /// The key bindings screen (#853).
    bindings: bindings::KeyBindings,
    /// The links dialog (#512).
    links: links::LinksDialog,
    /// The sessions drawer, small (#857) or large (#858).
    drawer: drawer::SessionsDrawer,
    /// The Delete confirmation, while it is open (#117).
    deleting: Option<Confirmation>,
    /// Whether the host has focus: assumed until it reports otherwise, since
    /// a host that never reports focus cannot be detected (owner decision on
    /// #111).
    host_focused: bool,
    /// The host's colours and the theme they make (#848).
    colours: theme::Colours,
    /// `tui.theme.drawer.background`, the drawers' tint with chrome off.
    background: climon2_core::config::tui::Background,
    /// Each session's machine, while it is remote, which its toasts name
    /// (#859), and its name, if it has one (#861).
    machines: Vec<(library::SessionAt, Option<String>, Option<String>)>,
    /// The annotations editor, while it is open (#861).
    editor: Option<annotations::Editor>,
    /// Snapshot mode, while it is on (#1508).
    snapshot: Option<snapshot::Snapshot>,
}

impl Device {
    /// Where `toast` would sit now, saying what it says (#859).
    fn place(&self, toast: &Toast) -> Option<ratatui::layout::Rect> {
        let session = toast.session.as_ref();
        let found = self.machines.iter().find(|(id, ..)| Some(id) == session);
        let (machine, name) = found.map_or((None, None), |(_, machine, name)| {
            (machine.as_deref(), name.as_deref())
        });
        let lines = self.screen.says(toast, (machine, name));
        self.screen.place(&lines)
    }

    /// What the library is told of this interface when it asks about a
    /// command (#851): the modal element open, uppermost first. While the
    /// sessions drawer has the focus, small or large, session commands act
    /// on its highlighted row (KEY-05). The links dialog's relay is added
    /// where the relays are known, and whether there is a text selection
    /// where it is held ([`Interface::now`]). In Snapshot mode it says so.
    fn context(&self) -> Context {
        let modal = if self.deleting.is_some() {
            Some(Modal::Confirmation)
        } else if self.palette.is_open() {
            Some(Modal::Palette)
        } else {
            self.dialog()
        };
        let drawer_focused = self.drawer.is_focused() || self.drawer.is_large();
        Context {
            modal,
            drawer_focused,
            highlighted: self.drawer.highlight().filter(|_| drawer_focused).cloned(),
            too_small: self.screen.rows() < EDITOR_HOST_ROWS,
            snapshot: self.snapshot.is_some(),
            ..Context::default()
        }
    }

    /// The dialog open under any palette or Delete confirmation, if any; the
    /// key bindings screen's own confirmation is one like any other.
    fn dialog(&self) -> Option<Modal> {
        if self.editing() {
            Some(Modal::AnnotationsEditor)
        } else if self.bindings.is_open() {
            Some([Modal::KeyBindings, Modal::Confirmation][usize::from(self.bindings.asking())])
        } else if self.links.is_open() {
            Some([Modal::LinksDialog, Modal::Pairing][usize::from(self.links.pairing())])
        } else {
            self.drawer.is_large().then_some(Modal::SessionsList)
        }
    }

    /// Whether the annotations editor holds the keys: only then is it modal
    /// (annotations.md, "Focus").
    fn editing(&self) -> bool {
        let editor = self.editor.as_ref();
        editor.is_some_and(|editor| editor.focused().is_some())
    }

    /// Whether a click on the backdrop closes the topmost dialog, or
    /// cancels it if it is a confirmation (#1485): it does not close a
    /// links form or a key being captured, and the annotations editor is
    /// no dialog.
    fn dismissible(&self) -> bool {
        match self.context().modal {
            Some(Modal::KeyBindings) => !self.bindings.capturing(),
            Some(Modal::LinksDialog) => !self.links.typing(),
            Some(Modal::Palette | Modal::SessionsList | Modal::Confirmation) => true,
            Some(Modal::AnnotationsEditor | Modal::Pairing) | None => false,
        }
    }

    /// The screen gives the small sessions drawer the columns it takes at
    /// `now`.
    fn resessioned(&mut self, now: Instant) {
        self.screen.sessions_at(self.drawer.committed(), now);
    }

    /// The attention jump closes every modal element first (KEY-04),
    /// cancelling an open confirmation, closes the large sessions drawer
    /// back to the state it came from and moves the focus from the small
    /// one to the session (DRW-10).
    fn close_modals(&mut self) {
        self.drawer.close_large();
        self.drawer.unfocus();
        self.deleting = None;
        self.palette.close();
        self.bindings.close();
        self.links.close();
    }

    /// Whether the palette, the large sessions drawer, the Delete
    /// confirmation, the links dialog, the key bindings screen or the
    /// annotations editor holding the keys covers the canvas.
    fn covered(&self) -> bool {
        let covering = (self.drawer.is_large(), &self.links, &self.bindings);
        let open = self.palette.is_open() || self.deleting.is_some() || self.editing();
        open || screen::covered(covering)
    }

    /// Learns what the host reports of itself, its focus or a colour, and
    /// gives back anything else. A changed theme repaints with the frame
    /// this read draws.
    fn reported(&mut self, routed: Routed) -> Option<Routed> {
        match routed {
            Routed::Focus(focused) => self.host_focused = focused,
            Routed::Colour(reply) => self.colours.reply(reply),
            other => return Some(other),
        }
        None
    }

    /// Delivers the library's events that change what the device shows: a
    /// selection closes every modal over it, a link action's outcome goes
    /// to the links dialog, and a removed row moves the sessions drawer's
    /// highlight.
    fn delivered(&mut self, event: library::Event) {
        match event {
            library::Event::Selected => {
                self.palette.close();
                self.bindings.close();
                self.links.close();
            }
            library::Event::Link(news) => self.links.heard(&news),
            library::Event::Removed { id, before, after } => {
                self.drawer.dismissed(&id, &before, &after);
            }
            library::Event::Attention(_)
            | library::Event::AttentionCount(_)
            | library::Event::Bell
            | library::Event::Clipboard(_)
            // Said by a toast (`interface/notices.rs`).
            | library::Event::Unconfirmed(_)
            | library::Event::Annotations(..)
            | library::Event::Presentation(..)
            | library::Event::Superseded(_)
            // The top row's error slot says it.
            | library::Event::Unsent(_)
            // Only a consumer with several holders hears this (#1314).
            | library::Event::Refused { .. } => {}
        }
    }
}

impl Consumer for Device {
    /// The selected session is covered while the palette, the large sessions
    /// drawer, the links dialog or the key bindings screen is open, while the
    /// annotations editor holds the keys, and in Snapshot mode, whose frozen
    /// frame is no view of it (#1508): it takes no input and is not viewed, so
    /// attention still arrives for it. It is glanced at while the small
    /// sessions drawer beside it has the focus (#857), and viewed otherwise.
    fn presence(&self) -> Presence {
        if self.covered() || self.snapshot.is_some() {
            Presence::Covered
        } else if self.drawer.is_focused() {
            Presence::Glanced
        } else {
            Presence::Viewed
        }
    }

    /// The sessions drawer's highlighted row while it is large or has the
    /// focus.
    fn highlighted(&self, rows: &[View]) -> Option<Option<library::SessionAt>> {
        let drawer = &self.drawer;
        let focused = drawer.is_large() || drawer.is_focused();
        focused.then(|| drawer.highlighted(rows))
    }

    fn focused(&self) -> bool {
        self.host_focused
    }

    fn size(&self) -> Option<TerminalSize> {
        self.screen.desire()
    }

    /// Whether `toast` has room now. In Snapshot mode none has: a new
    /// toast waits in the library's queue until the mode ends
    /// (toasts.md, "Behind dialogs and in Snapshot mode").
    fn fits(&self, toast: &Toast) -> bool {
        self.snapshot.is_none() && self.place(toast).is_some()
    }

    /// The canvas takes the host cells of its geometry in the session's
    /// area, below the status drawer or bar and right of the small sessions
    /// drawer.
    fn obscures(&self, toast: &Toast, geometry: Option<(u16, u16)>) -> bool {
        let canvas = toast::canvas(self.screen.session_area(), geometry);
        toast::covers(self.place(toast), canvas)
    }
}

/// How the user of this interface reaches each action of the monitor
/// library (ADR 0011). The match is exhaustive and only compiled, never
/// run, so an action the library adds fails this build until the
/// interface says how its user takes it.
const _: fn(&library::Action) = |action| match action {
    // Enter on a sessions drawer row, and the next and previous session
    // commands.
    library::Action::Choose(Choice::Select(_))
    // The attention jump command.
    | library::Action::Choose(Choice::Jump)
    // Remove in the Delete confirmation.
    | library::Action::Choose(Choice::Delete(_))
    // The copy command (#476).
    | library::Action::Choose(Choice::Copy)
    // The take-control key on the take control screen.
    | library::Action::Drive(Drive::TakeControl)
    // Keys typed while the selected session takes input.
    | library::Action::Drive(Drive::Input(_))
    // A mouse report over the selected session's application.
    | library::Action::Drive(Drive::Pointer(_))
    // Ctrl+Break while the selected session takes input (#2295).
    | library::Action::Drive(Drive::Break)
    // A bracketed paste from the host.
    | library::Action::Drive(Drive::Paste(_))
    // Never asked for: the host's terminal brings a paste in parts of its
    // own.
    | library::Action::Drive(Drive::PasteWhole(_))
    // A host resize.
    | library::Action::Drive(Drive::Resize)
    // A wheel notch over the selected session or its read-only history.
    | library::Action::Look(Look::Scroll(_))
    // A click on the toast.
    | library::Action::Look(Look::Toast(library::Toasting::Dismiss))
    // Bell on and off, the first-run toast and the notices shown while the
    // drawers are hidden (#859).
    | library::Action::Look(Look::Toast(library::Toasting::Notice(..)))
    // A link toast (#1474).
    | library::Action::Look(Look::Toast(library::Toasting::Link(..)))
    // Input that may not have arrived (#2114).
    | library::Action::Look(Look::Toast(library::Toasting::Unconfirmed(_)))
    // A frame with no room or clear spot for the shown toast.
    | library::Action::Look(Look::Toast(library::Toasting::Requeue))
    // Never asked for: this interface pairs and revokes nobody, so it has
    // nothing to announce (#1319).
    | library::Action::Look(Look::Toast(library::Toasting::Announce(..)))
    // Leaving the sessions drawer back to the selected session.
    | library::Action::Look(Look::Acknowledge)
    // Pair, then Enter in its form, in the links dialog.
    | library::Action::Link(library::Linking::Pair { .. })
    // Enter in the links dialog's naming or edit form.
    | library::Action::Link(library::Linking::Relay(_, library::Change::Edit { .. }))
    // d and r in the links dialog.
    | library::Action::Link(library::Linking::Relay(_, library::Change::Disconnect))
    | library::Action::Link(library::Linking::Relay(_, library::Change::Reconnect))
    // Forget in the links dialog's confirmation.
    | library::Action::Link(library::Linking::Relay(_, library::Change::Forget))
    // Never asked for: this interface takes control of every session it
    // comes to show (ADR 0019).
    | library::Action::Choose(Choice::Return(_) | Choice::Reopen(_))
    // A field the annotations editor saves (#861).
    | library::Action::Annotate(..) => {}
};

#[cfg(test)]
mod tests {
    use super::{also, farewell};

    /// EXT-03 (pure supplement, #118): a shutdown's failure is said after
    /// any earlier failure, such as a render failure, in one diagnostic.
    #[test]
    fn a_shutdown_failure_follows_any_earlier_failure() {
        let earlier = Err(std::io::Error::other("injected draw failure"));
        assert_eq!(
            also(earlier, "monitor shutdown unconfirmed: x").to_string(),
            "injected draw failure; monitor shutdown unconfirmed: x"
        );
        assert_eq!(also(Ok(0), "why").to_string(), "why");
    }

    /// NOT-04 (pure supplement, #1504): the released host hears the root
    /// clear, then the title without a count, then its own title back; one
    /// whose interface never started, so that heard no report, only gets its
    /// title back.
    #[test]
    fn not_04_the_released_host_hears_the_clear_and_gets_its_title_back() {
        assert_eq!(
            farewell(&Ok::<_, ()>(())),
            b"\x1b]7501;state=clear\x1b\\\x1b]2;\xf0\x9f\x94\x97 climon2\x07\x1b[23;0t"
        );
        assert_eq!(farewell(&Err::<(), _>(())), b"\x1b[23;0t");
    }
}
