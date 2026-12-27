//! The terminal interface's loop: it starts, steps the monitor, hands its
//! output to the host and draws its frames.
use super::*;

mod annotations;
mod commands;
mod drawer;
mod dropped;
mod focus;
mod input;
mod modals;
mod notices;
mod relays;
mod reports;
mod selecting;
mod snapshot;

use crate::snapshot::Snapshot;
pub(crate) use annotations::EDITOR_HOST_ROWS;
use modals::asking;

/// The terminal interface: the monitor it steps, what it shows, and the
/// keys and mouse reports that act on them.
pub(super) struct Interface {
    monitor: Monitor,
    device: Device,
    router: Router,
    /// Each command's keys (#851).
    keymap: Keymap,
    /// The escape prefix's byte.
    prefix: u8,
    /// The key mode keys are resolved in.
    mode: KeyMode,
    /// The character being typed into an open element (#2068).
    characters: characters::Characters,
    /// The mouse gesture under way and its owner.
    gestures: Gestures<Target>,
    /// The text selection, and the press that may drag one out (#1505).
    selecting: selection::Selecting<library::SessionAt>,
    /// What received application input after the last read; a change
    /// before the next read is a target change.
    context: InputContext,
    /// When the next frame may be painted: at most `ui.fps` a second.
    frames: Frames,
    /// What the host has been handed and not yet taken (#285).
    output: Output,
    /// The attention state and title the host has yet to be handed (#1905).
    reports: attention::Reports,
    /// What the answers to the monitor's own host queries turned on (#854).
    queries: queries::Queries,
    /// The clock the wait for those answers runs on, and when they were
    /// sent.
    query_clock: std::sync::Arc<dyn library::Clock + Send + Sync>,
    asked: Instant,
    /// The clock the interface paints, animates and acts by: the
    /// system's, which a test replaces with one it moves.
    clock: std::sync::Arc<dyn library::Clock + Send + Sync>,
    /// The clock the shutdown's deadline runs on, as the library has it.
    leaves: std::sync::Arc<dyn library::Clock + Send + Sync>,
    /// When the host read being routed arrived, on that clock: the time of
    /// every mouse press in it, so the count of a double click that arrives
    /// whole never depends on how long the monitor took over it (#1506).
    read: Instant,
    /// The error slot's notice last raised as a toast while the drawers
    /// are hidden (CHR-05).
    said: Option<String>,
    /// The flash of a key that goes nowhere (#1503).
    flash: dropped::Flash,
    /// The relays and the store notice as the link toasts last heard them
    /// (LNK-08).
    watch: links::Watch,
    /// Whether a command in this read changed the session's area (the
    /// small sessions drawer opened, closed or rewidened, drawers hidden
    /// or restored, chrome toggled): the session is resized once the
    /// read's keys and pastes are submitted, so a key after the command
    /// reaches the session before the restoration the resize brings
    /// (#929).
    resize: bool,
    /// The Toggle snapshot mode command asked for the next frame to be
    /// frozen (#1508).
    freezing: bool,
    /// The start's hint, first-run or tip, until its text has been written.
    hint: Option<notices::Hint>,
    /// The bells rung for toasts Snapshot mode held (#1508).
    bells: crate::bells::Bells,
}

/// The selected session, its presence, and the generation and number of
/// the control period held, if any: any change is a target change (spec
/// #73, "Target changes"). A new restoration in the same period is none:
/// only a resize brings one, and the user still types at the same session
/// (#1919).
type InputContext = (Option<library::SessionAt>, Presence, Option<(u64, u64)>);

impl Device {
    /// The device a terminal `size` with the escape `prefix` and the key
    /// bindings screen over `bindings` starts with, the saved `preferences`,
    /// key hints on or off and a search of at most `search` bytes.
    fn new(
        (size, prefix, bindings): (TerminalSize, climon2_core::keys::ControlKey, KeyBindings),
        preferences: preferences::Preferences,
        (hints, search): (bool, usize),
        (background, widths, colours): (
            climon2_core::config::tui::Background,
            climon2_core::config::tui::DrawerWidths,
            theme::Settings,
        ),
    ) -> Self {
        let keymap = &bindings.keymap().clone();
        let mut screen = Screen::new(size, keymap, hints);
        screen.chrome(chrome(&preferences));
        let drawer = sessions_drawer(&preferences, widths).with_large(widths.large, search);
        screen.sessions(drawer.committed());
        let offered = Command::all().filter(|command| keys::offered(*command));
        Self {
            bindings,
            screen,
            palette: command_palette::CommandPalette::new(offered.collect(), search),
            preferences,
            links: links::LinksDialog::new(prefix, keymap, hints),
            drawer,
            deleting: None,
            host_focused: true,
            colours: theme::Colours::with(colours),
            background,
            machines: Vec::new(),
            editor: None,
            snapshot: None,
        }
    }
}

impl Device {
    /// The chrome as the preferences now hold it.
    fn chrome(&self) -> screen::Chrome {
        chrome(&self.preferences)
    }
}

/// The small sessions drawer as `preferences` saved it, hidden unless they
/// say small, collapsed if they say so, at the width they saved, otherwise
/// the small one `widths` sets.
fn sessions_drawer(
    preferences: &preferences::Preferences,
    widths: climon2_core::config::tui::DrawerWidths,
) -> crate::drawer::SessionsDrawer {
    let choices = preferences.choices();
    let open = choices.sessions_drawer == preferences::SessionsDrawer::Small;
    let width = choices
        .small_width
        .map_or(widths.small, climon2_core::config::tui::Width::Cells);
    crate::drawer::SessionsDrawer::new(open, width)
        .at_least(widths.small_min)
        .folded(choices.sessions_drawer_collapsed)
}

/// The chrome `preferences` saved: on, and the drawers shown, unless they
/// say otherwise.
fn chrome(preferences: &preferences::Preferences) -> screen::Chrome {
    let choices = preferences.choices();
    screen::Chrome {
        on: choices.chrome,
        hidden: choices.drawers_hidden,
    }
}

impl Interface {
    pub(super) fn start(size: TerminalSize, started: Started) -> io::Result<Self> {
        // The queries went as the host was entered, just before.
        let query_clock = query_clock();
        let asked = query_clock.now();
        let Started {
            startup,
            preferences,
            bindings,
            dispatch,
            filter,
            tips,
            leaves,
        } = started;
        let config = &startup.config;
        let prefix = config.escape_prefix();
        let take = config.take_control_key();
        let (bindings, problem) = Bindings::load(bindings, prefix, take);
        if let Some(problem) = &problem {
            tracing::warn!(%problem, "saved key bindings unusable");
        }
        let keymap = bindings.keymap().clone();
        let mode = preferences
            .choices()
            .key_mode
            .unwrap_or(config.tui().keys.mode);
        let hints = config.tui().show_key_hints;
        let limits = &config.settings().limits;
        let search = usize::try_from(limits.search_bytes()).unwrap_or(usize::MAX);
        let bindings = KeyBindings::new(bindings, problem.clone(), search);
        let fps = limits.cadence().fps;
        let background = config.tui().theme.drawer.background;
        let environment = |name: &str| std::env::var_os(name);
        let (no_color, colorterm) = (environment("NO_COLOR"), theme::colorterm(environment));
        let colours =
            theme::Settings::of(config.tui(), (no_color.as_deref(), colorterm.as_deref()));
        let widths = config.tui().session_drawer;
        let (toast_settings, toast_colours) = (config.tui().toast, config.tui().theme.toast);
        let timings = timings(config.tui());
        let slide = slide_time(config.tui());
        let fades = text_fades(config.tui());
        let beat = Duration::from_millis(config.tui().animation_ms.key_dropped.into());
        let items = config.tui().status_bar.clone();
        let version_folder = startup.executable.path().join(startup.version.as_str());
        let monitor = Monitor::start(Inputs {
            transports: library::Transports::installed(&version_folder, &startup.home).prompting(),
            load: library::load::loader(startup.executable),
            config: startup.config,
            home: startup.home,
            own: library::own_session(),
            filter,
            dispatch,
            link_clock: link_clock(),
            look_clock: std::sync::Arc::new(System),
            schedule_clock: schedule_clock(),
            shutdown_clock: leaves.clone(),
            toasts: timings,
        })?;
        let clock = interface_clock();
        let mut interface = Self {
            monitor,
            device: Device::new(
                (size, prefix, bindings),
                preferences,
                (hints, search),
                (background, widths, colours),
            ),
            router: Router::new(prefix, keymap.clone(), mode),
            keymap,
            prefix: prefix.byte(),
            mode,
            characters: characters::Characters::default(),
            gestures: Gestures::default(),
            selecting: selection::Selecting::default(),
            context: (None, Presence::Viewed, None),
            frames: Frames::new(fps),
            output: Output::default(),
            reports: attention::Reports::default(),
            queries: queries::Queries::default(),
            query_clock,
            asked,
            read: clock.now(),
            clock,
            leaves,
            said: None,
            flash: dropped::Flash::new(beat),
            watch: links::Watch::default(),
            // Nothing to resize yet. Spelled without a literal, as `true`
            // is equivalent: the first read's extra Resize asks for the size
            // the session already has, which the library submits only once
            // per control period and size.
            resize: bool::default(),
            freezing: false,
            hint: None,
            bells: crate::bells::Bells::default(),
        };
        let screen = &mut interface.device.screen;
        screen.toasts(toast_settings, toast_colours);
        screen.items(items);
        screen.slide_time(slide);
        screen.text_fades(fades);
        screen.arrive(interface.clock.now());
        interface.started(hints, problem);
        interface.share(hints, tips);
        interface.show().map(|()| interface)
    }

    /// Acts on host events until an ending, or a failure of the host or
    /// rendering, then shuts down: why it ended, what the shutdown proved,
    /// and what the host has yet to take. Consuming the interface drops its
    /// screen before the host is released.
    pub(super) fn serve(mut self, host: &mut Host) -> (io::Result<Ending>, Verdict, Output) {
        let ending = self.events(host);
        let hosted = self.shut_down(host, ending.is_ok());
        let verdict = self.monitor.left();
        (
            ending.and_then(|ending| hosted.map(|()| ending)),
            verdict,
            self.owed(),
        )
    }

    /// The coordinated shutdown (#118): application input, acquisition,
    /// discovery and retries stop at once, and the library shuts every
    /// client down concurrently, until one deadline that nothing restarts.
    /// Meanwhile the exit screen counts the sessions it waits for, and host
    /// input is read and discarded: repeated exits and signals do nothing.
    /// A host that failed is left alone. Returns whether the host still
    /// worked.
    fn shut_down(&mut self, host: &mut Host, hosting: bool) -> io::Result<()> {
        self.monitor.shut_down();
        let mut hosted = Ok(());
        while let Some(waiting) = self.monitor.waiting(self.leaves.now()) {
            hosted = hosted.and_then(|()| self.exiting(host, hosting, waiting));
            self.monitor.waited();
        }
        hosted
    }

    /// One round of the exit screen: painted, then one wait for host
    /// input, whose resizes alone count; without a working host, one tick.
    fn exiting(&mut self, host: &mut Host, hosting: bool, waiting: usize) -> io::Result<()> {
        if !hosting {
            System.pause(TICK);
            return Ok(());
        }
        self.device.screen.exiting(waiting)?;
        self.pump(host)?;
        self.resized(host)
    }

    /// One wait for host input during exit: a resize resizes the exit
    /// screen, and anything else is ignored.
    fn resized(&mut self, host: &mut Host) -> io::Result<()> {
        if let Event::Resize(size) = host.next(&self.output)? {
            self.device.screen.resize(size);
        }
        Ok(())
    }

    fn events(&mut self, host: &mut Host) -> io::Result<Ending> {
        loop {
            if let Some(ending) = self.step(host)? {
                return Ok(ending);
            }
        }
    }

    /// Handles the next host event, then, unless it ends the monitor, what
    /// the library collected meanwhile, and writes what the host takes of
    /// the frame. Every release undoes what the answers turned on so far,
    /// even after a failure (#854).
    fn step(&mut self, host: &mut Host) -> io::Result<Option<Ending>> {
        let event = host.next(&self.output)?;
        let read = matches!(event, Event::Input(_));
        let ending = self.handle(event);
        host.restores(self.queries.restore());
        let ending = ending?;
        if ending.is_none() {
            self.turn(host, read)?;
        }
        Ok(ending)
    }

    /// The rest of a step that did not end the monitor: one step of the
    /// library, the frame, if one is due or `read` asks for it at once, and
    /// what the host takes of it.
    fn turn(&mut self, host: &mut Host, read: bool) -> io::Result<()> {
        self.expire();
        let events = self.monitor.step(&System, &self.device);
        self.deliver(events);
        self.collected();
        self.follow_prompt();
        self.outlive();
        self.link_toasts();
        self.retarget();
        self.settle(self.clock.now());
        self.creep();
        self.frame(read)?;
        self.pump(host)
    }

    /// What follows the rows the library collected: a Delete confirmation
    /// whose row went closes, and the sessions drawer keeps its highlight
    /// on the rows as they are now.
    fn collected(&mut self) {
        let monitor = &self.monitor;
        self.device.deleting = self
            .device
            .deleting
            .take()
            .filter(|confirmation| monitor.listed(confirmation.target()));
        let rows = self.monitor.rows();
        self.device.machines = rows
            .iter()
            .map(|row| {
                let machine = remote(row).map(str::to_owned);
                let name = row
                    .annotations
                    .name
                    .as_ref()
                    .map(|name| name.as_str().to_owned());
                (row.id.clone(), machine, name)
            })
            .collect();
        self.device.drawer.update(&rows);
        let hub = self.monitor.strip(None).is_some();
        self.device.drawer.keep_strip(hub);
    }

    /// Delivers the library's `events` to the host and to what the
    /// interface shows: attention reports, the title and the bell go to the host, a
    /// selection closes every modal over it, and a removed row moves the
    /// sessions drawer's highlight. An annotations editor without the keys
    /// follows whatever that selected.
    fn deliver(&mut self, events: Vec<library::Event>) {
        let taken = self.output.idle();
        for event in events {
            self.delivered(event);
        }
        if taken {
            self.report();
        }
        self.follow_selected();
        self.unlisted();
    }

    fn delivered(&mut self, event: library::Event) {
        if self.reports.note(&event) {
            return;
        }
        match event {
            library::Event::Bell => self.ring(),
            library::Event::Clipboard(text) => self.copied(&text),
            event => self.shown_event(event),
        }
    }

    /// An event that changes what the interface shows: a save's answer or
    /// another monitor's change goes to the annotations editor, typed keys
    /// that may not have arrived are said by a toast, anything else goes to
    /// the device.
    fn shown_event(&mut self, event: library::Event) {
        match event {
            library::Event::Annotations(id, annotated) => self.annotated(&id, annotated),
            library::Event::Unconfirmed(id) => self.unconfirmed(id),
            event => self.device.delivered(event),
        }
    }

    /// The library's bell for the toast whose title the host has taken
    /// ([`Interface::hand_on`]), so at most one waits for each frame
    /// handed on (#1905). It rings unless it already rang while Snapshot
    /// mode held the toast (#1508).
    fn ring(&mut self) {
        let shown = self.monitor.toasts().shown();
        if self.bells.rings(shown) {
            self.sound();
        }
    }

    /// Rings the host's bell, unless the saved `bell` choice is off
    /// (#849).
    fn sound(&mut self) {
        if self.device.preferences.choices().bell {
            self.output.queue(BEL);
        }
    }

    /// Asks the library for `action` and delivers what that brought.
    fn ask(&mut self, action: library::Action) {
        let events = self.monitor.act(action, self.clock.now(), &self.device);
        self.deliver(events);
    }

    /// A target change since the last read discards a pending prefix (spec
    /// #73, "Target changes"); one the read itself made came before any
    /// prefix it left pending. An open paste or gesture learns of a change
    /// when its next part arrives.
    fn retarget(&mut self) {
        let context = self.context();
        if context != self.context {
            self.router.retarget();
        }
        self.context = context;
    }

    /// Whether the prefix waits for its key, which the band says (KEY-15):
    /// not once a target change has it discarded at the next read.
    fn waiting(&self) -> bool {
        self.router.waiting() && self.context() == self.context
    }

    /// A drawer that stopped sliding by `now`, or the annotations editor
    /// opening, closing or showing or clearing its message, resizes the
    /// session, once, to the room it leaves (#860, #1493).
    fn settle(&mut self, now: Instant) {
        if self.settled(now) {
            self.ask(library::Action::Drive(Drive::Resize));
        }
    }

    /// Whether what settles by `now` changes the session's size.
    fn settled(&mut self, now: Instant) -> bool {
        let stopped = self.device.screen.settle(now);
        self.placed() || stopped
    }

    fn context(&self) -> InputContext {
        let id = self.monitor.selected().cloned();
        let held = self.monitor.authority();
        let period = held.map(|held| (held.generation, held.period));
        (id, self.device.presence(), period)
    }

    fn handle(&mut self, event: Event<'_>) -> io::Result<Option<Ending>> {
        match event {
            Event::End(ending) => Ok(Some(ending)),
            Event::Input(bytes) => self.input(bytes),
            beside => self.signalled(beside),
        }
    }

    /// What the host says beside its input: its new size, Ctrl+Break, from
    /// a console that reports the key as an event, or that no input waits.
    fn signalled(&mut self, event: Event<'_>) -> io::Result<Option<Ending>> {
        match event {
            Event::Resize(size) => self.sized(size).map(|()| None),
            Event::Break => self.routed(Routed::Break, &mut Default::default()),
            _ => self.lone_escape(),
        }
    }

    /// The host has `size` now: everything is laid out for it, and the
    /// selected session resized.
    fn sized(&mut self, size: climon2_core::protocol::TerminalSize) -> io::Result<()> {
        self.thaw();
        self.selecting.end();
        self.device.screen.resize(size);
        self.shrunk();
        self.placed();
        // The drawer may show another form, with other room for rows.
        self.reveal(&self.monitor.rows());
        self.ask(library::Action::Drive(Drive::Resize));
        self.show()
    }

    /// Each step's frame: at once after a host read, so input, the large
    /// sessions drawer and exit respond without waiting, and otherwise once
    /// one is due (at most `ui.fps` a second, #119): one not due is
    /// skipped, and a later step's paints the scene as it is then. Frames an action needs
    /// at once (a revealed canvas that the rest of a read may type into, a
    /// resize) are painted when they happen: their state (readiness,
    /// routing, Viewing and Acknowledge) is in force at once, though on a
    /// backed-up host their draw waits until the host has room (owner
    /// decision on #420, option A). Every frame counts toward the cadence,
    /// so output alone never paints faster than it.
    fn frame(&mut self, read: bool) -> io::Result<()> {
        let now = self.clock.now();
        if read || self.frames.due(now) {
            return self.show();
        }
        self.clock.kept("frame", now);
        Ok(())
    }

    /// Paints the current scene when it differs from what the screen shows.
    /// The library first learns of the frame, so each terminal's control
    /// and input readiness are in force once this frame comes due, even
    /// when its draw waits (#419). While the host has yet to take what it
    /// was handed, the frame is drawn only once it has: one drawn meanwhile
    /// would only be replaced, and a host that takes little at a time, as a
    /// macOS terminal does, would wait for a whole frame to be drawn for
    /// each write (#419). Once it is painted, the library learns that too.
    fn show(&mut self) -> io::Result<()> {
        #[cfg(feature = "test-hooks")]
        self.enhanced_faults()?;
        let now = self.clock.now();
        self.upkeep();
        self.frames.painted(now);
        self.monitor.frame(now, &self.device);
        self.held_bells(now);
        let freezing = mem::take(&mut self.freezing);
        let titling = self.monitor.titling(now, &self.device);
        let rows = self.previewed();
        let relays = self.monitor.relays();
        let slot = self.slot(now, &rows);
        let edited = self.edited(&rows);
        let waiting = self.waiting();
        self.follow(&rows);
        let device = &mut self.device;
        device.links.notice(self.monitor.store_notice());
        let asked = self.monitor.pairing_prompt();
        device.links.pairing_asks(asked.as_ref());
        if device.links.finds() {
            self.monitor.find_plugins();
        }
        if let Some(installed) = self.monitor.installed() {
            device.links.installed(installed);
        }
        // A hub monitor, which remembers a relay, has a status strip
        // (#511).
        let highlighted = device.drawer.highlighted(&rows);
        let strip = self.monitor.strip(highlighted.as_ref());
        let annotatable = highlighted.map(|id| self.monitor.annotatable(&id));
        let unsupported = annotatable.is_some_and(annotations::unsupported);
        device.drawer.keep_strip(strip.is_some());
        let monitor = &self.monitor;
        let (keymap, mode) = (&self.keymap, self.mode);
        let available = |command, context: &Context| monitor.available(command, context);
        let keys = |command, over: &Context| keymap.spelled_over(command, mode, over.modal);
        let mut scene = Scene {
            palette: &device.palette,
            palette_look: command_palette::Look {
                theme: device.colours.theme(),
                available: &available,
                keys: &keys,
                bell: device.preferences.choices().bell,
            },
            bindings: &device.bindings,
            links: &device.links,
            relays: &relays,
            rows: &rows,
            drawer: &device.drawer,
            selected: self.monitor.selected(),
            strip,
            unsupported,
            asking: asking(device.deleting.as_ref(), &self.monitor, &rows),
            incomplete: self.monitor.incomplete(),
            progress: self.monitor.progress(),
            late: self.monitor.late(),
            notice: self.monitor.notice(now),
            toasts: self.monitor.toasts(),
            colours: &device.colours,
            now,
            flash: self.flash.shows(now),
            session: self.monitor.session(&rows),
            selection: self.selecting.shown(self.monitor.selected()),
            theme: device.colours.theme(),
            mode: self.mode,
            waiting,
            store_notice: self.monitor.store_notice().is_some(),
            tint: device.colours.tint(device.background),
            editing: device
                .editor
                .as_ref()
                .zip(edited.as_ref())
                .map(|(editor, edited)| screen::Editing {
                    editor,
                    values: &edited.0,
                    message: edited.1.as_deref(),
                    label: edited.2.clone(),
                    reverts: editor.reverts(&edited.0, monitor.annotatable(editor.id()).is_ok()),
                }),
            freeze: None,
        };
        let froze = Self::frozen_now(freezing, (&mut device.screen, &mut device.snapshot), &scene);
        scene.freeze = device.snapshot.as_ref().map(Snapshot::freeze);
        let drawing = self.clock.now();
        draw(&mut device.screen, &self.output, &scene, titling)?;
        let drawn = self.clock.now();
        if self.frames.overran(drawing, drawn) {
            self.device.screen.overran(drawn - drawing);
        }
        if self.device.screen.unplaced() {
            self.ask(library::Action::Look(library::Look::Toast(
                library::Toasting::Requeue,
            )));
        }
        self.slot_notice(slot);
        self.froze(froze);
        let events = self.monitor.painted(&self.device);
        self.deliver(events);
        Ok(())
    }

    /// Writes what the host takes now, never waiting for it (#285). Each
    /// time it has taken everything it was handed, a toast whose full title
    /// that showed begins its hold, and the newest frame is handed on, so
    /// frames never queue.
    fn pump(&mut self, host: &mut Host) -> io::Result<()> {
        host.write(&mut self.output)?;
        while self.hand_on()? {
            host.write(&mut self.output)?;
        }
        Ok(())
    }

    /// Once the host has written everything it was handed: hands it the
    /// newest frame, drawn now if one waited for the host, and any bell, and
    /// says whether it handed anything.
    fn hand_on(&mut self) -> io::Result<bool> {
        if !self.output.idle() {
            return Ok(false);
        }
        // The waiting frame is drawn before any bell is queued, which would
        // leave the host with something to take again, and before the toast
        // is taken, so a failed draw loses neither.
        self.redraw()?;
        self.report();
        if let Some(toast) = self.device.screen.written() {
            let events = self.monitor.titled(toast, self.clock.now());
            self.deliver(events);
            self.hinted();
        }
        if let Some(bytes) = self.device.screen.commit() {
            self.output.queue(&bytes);
        }
        Ok(!self.output.idle())
    }

    /// The frame that waited for the host to take what it was handed,
    /// drawn now that it has (#419).
    fn redraw(&mut self) -> io::Result<()> {
        if self.device.screen.undrawn() {
            return self.show();
        }
        Ok(())
    }
}

impl Interface {
    /// What the status drawer's error slot would show at `now` of the
    /// selected session among `rows` (chrome.md, "In each monitor state").
    fn slot(&self, now: Instant, rows: &[View]) -> Option<String> {
        let session = self.monitor.session(rows)?;
        let notice = self.monitor.notice(now);
        screen::error(notice, session.error, self.monitor.late()).map(str::to_owned)
    }
}

/// The toast timings `tui` sets (`tui.animation_ms`): with animations off
/// a toast's border and fade are immediate, and only its hold lasts.
fn timings(tui: &climon2_core::config::tui::TuiSettings) -> library::toast::Timings {
    let ms = |ms: u16| Duration::from_millis(u64::from(ms) * u64::from(tui.animations));
    let animation = &tui.animation_ms;
    library::toast::Timings {
        border: ms(animation.toast_border),
        hold: Duration::from_millis(animation.toast_hold.into()),
        fade: ms(animation.toast_fade),
    }
}

/// How long a drawer takes to slide (`tui.animation_ms.drawer_slide`):
/// no time with animations off, when every change is immediate (#860).
fn slide_time(tui: &climon2_core::config::tui::TuiSettings) -> Duration {
    let ms = u64::from(tui.animation_ms.drawer_slide) * u64::from(tui.animations);
    Duration::from_millis(ms)
}

/// How long the large drawer's text takes to fade out as it closes and in
/// as it opens (`tui.animation_ms.drawer_text_fade_out` and
/// `drawer_text_fade_in`): no time with animations off (#911).
fn text_fades(tui: &climon2_core::config::tui::TuiSettings) -> (Duration, Duration) {
    let animation = tui.animation_ms;
    let ms = |ms: u16| Duration::from_millis(u64::from(ms) * u64::from(tui.animations));
    (
        ms(animation.drawer_text_fade_out),
        ms(animation.drawer_text_fade_in),
    )
}

/// The machine of the session `row` shows, while it is remote.
fn remote(row: &View) -> Option<&str> {
    let machine = row.machine.as_deref();
    machine.filter(|machine| *machine != library::LOCAL)
}

impl Interface {
    /// Once the wait for the host's answers has ended with the kitty flag
    /// pushed, and the push has reached the host, the `kitty-panic` and
    /// `kitty-draw` faults panic or fail a draw, so the packaged monitor
    /// shows that both undo everything the answers turned on (TRM-08).
    /// The host answers each query on its own, so the push can reach it
    /// before the Alt-sends-Escape answer arrives: a fault then would
    /// leave nothing set to reset (#1097).
    #[cfg(feature = "test-hooks")]
    fn enhanced_faults(&self) -> io::Result<()> {
        if self.queries.enhanced() && !self.queries.waiting() && self.output.idle() {
            library::hooks::panic("kitty-panic");
            library::hooks::fail("kitty-draw")?;
        }
        Ok(())
    }
}

/// The clock the wait for the host's answers runs on: the system's, or in
/// a test build the one a packaged scenario moves on (#854).
fn query_clock() -> std::sync::Arc<dyn library::Clock + Send + Sync> {
    #[cfg(feature = "test-hooks")]
    return library::hooks::query_clock();
    #[cfg(not(feature = "test-hooks"))]
    std::sync::Arc::new(System)
}

/// The clock the interface paints, animates and acts by: the system's, or
/// in a test build the one a packaged scenario moves on (#1797).
pub(crate) fn interface_clock() -> std::sync::Arc<dyn library::Clock + Send + Sync> {
    #[cfg(feature = "test-hooks")]
    return library::hooks::interface_clock();
    #[cfg(not(feature = "test-hooks"))]
    std::sync::Arc::new(System)
}

/// The clock the client supervisor schedules by: the system's, or in a
/// test build the one `CLIMON2_MONITOR_SUPERVISOR_CLOCK` names (#1797).
fn schedule_clock() -> std::sync::Arc<dyn library::Clock + Send + Sync> {
    #[cfg(feature = "test-hooks")]
    return library::hooks::supervisor_clock();
    #[cfg(not(feature = "test-hooks"))]
    std::sync::Arc::new(System)
}

/// The clock the relays' links run on: the system's, or in a test build
/// the one a packaged scenario moves on (#504).
fn link_clock() -> std::sync::Arc<dyn library::Clock + Send + Sync> {
    #[cfg(feature = "test-hooks")]
    return library::hooks::link_clock();
    #[cfg(not(feature = "test-hooks"))]
    std::sync::Arc::new(System)
}

/// Draws `scene` for the host, unless the host has yet to take `output`:
/// then the frame waits until it has, since one drawn meanwhile would only
/// be replaced (#419).
fn draw(
    screen: &mut Screen,
    output: &Output,
    scene: &Scene<'_>,
    titling: Option<Instant>,
) -> io::Result<()> {
    if output.idle() {
        return screen.show(scene, titling);
    }
    screen.defer();
    Ok(())
}

#[cfg(test)]
mod tests {
    use climon2_monitor::NO_ATTENTION;

    /// A terminal interface on an empty home in `directory`, as `c2
    /// monitor` starts it at 60x12, without a host, with animations off so
    /// every change is in force at once.
    pub(super) fn started(directory: &std::path::Path) -> super::Interface {
        started_with(directory, STILL)
    }

    /// Settings that turn animations off.
    pub(super) const STILL: &[u8] = b"[tui]\nanimations = false\n";

    /// An interface started on `directory` with the settings `config`.
    pub(super) fn started_with(directory: &std::path::Path, config: &[u8]) -> super::Interface {
        let size = climon2_core::protocol::TerminalSize { cols: 60, rows: 12 };
        started_on(directory, config, size)
    }

    /// [`started_with`], on a host of `size`.
    pub(super) fn started_on(
        directory: &std::path::Path,
        config: &[u8],
        size: climon2_core::protocol::TerminalSize,
    ) -> super::Interface {
        started_tipping(directory, config, size, None)
    }

    /// [`started_on`], sharing the tip that `tips` leads to: every other
    /// test's interface starts as with `tui.show_tips` off. Its shutdown's
    /// deadline is on a clock that stands still, so no time the machine
    /// takes over it makes it unconfirmed (#2240).
    pub(super) fn started_tipping(
        directory: &std::path::Path,
        config: &[u8],
        size: climon2_core::protocol::TerminalSize,
        tips: Option<super::tips::Start>,
    ) -> super::Interface {
        let layout = climon2_core::layout::HomeLayout::at(directory).unwrap();
        let log = climon2_platform::logging::LogFile::monitor(directory).unwrap();
        let dispatch = log.dispatch(Some("info")).unwrap();
        let startup = super::Startup {
            log,
            version: "0.1.0".parse().unwrap(),
            home: layout.clone(),
            executable: climon2_core::layout::ExecutableHome::new(directory).unwrap(),
            config: climon2_core::config::MonitorConfig::parse(config).unwrap(),
        };
        let patience = &mut climon2_platform::patience::Patience::default();
        let started = super::Started {
            startup,
            preferences: crate::preferences::Preferences::read(&layout, patience),
            bindings: climon2_monitor::saved::open(layout.keybindings(), patience),
            dispatch,
            filter: "info".to_owned(),
            tips,
            leaves: std::sync::Arc::new(Still::at(climon2_platform::clock::epoch())),
        };
        super::Interface::start(size, started).unwrap()
    }

    /// NOT-04 (pure supplement, #1504): an interface that started has
    /// already told the host the attention state and titled it, so exactly
    /// a host whose interface started has them to clear.
    #[test]
    fn not_04_a_started_interface_has_told_the_host_its_attention_and_title() {
        let directory = tempfile::tempdir().unwrap();
        let home = directory.path().canonicalize().unwrap();
        let runtime = Runtime::prepared(&home);
        let stopping = Stopping(started(&home), runtime);
        let told = [super::attention::WORKING, &super::title::set(0)].concat();
        assert_eq!(stopping.0.output.pending(), told);
    }

    /// The runtime directory prepared for a home, removed when dropped
    /// unless kept.
    pub(super) struct Runtime {
        path: std::path::PathBuf,
        kept: bool,
    }

    impl Runtime {
        /// Prepares the runtime directory for `home`, as a monitor does.
        pub(super) fn prepared(home: &std::path::Path) -> Self {
            let directory = climon2_platform::runtime::RuntimeDirectory::prepare(home).unwrap();
            let path = directory.path().to_owned();
            Self { path, kept: false }
        }
    }

    impl Drop for Runtime {
        /// Removes the directory unless it is kept; a failure to remove it
        /// names the path and the error, after no earlier failure.
        fn drop(&mut self) {
            if self.kept {
                return;
            }
            let removed = std::fs::remove_dir(&self.path);
            if let (Err(error), false) = (removed, std::thread::panicking()) {
                let left = left_in(&self.path);
                panic!(
                    "removing {}: {error}; it holds {left:?}",
                    self.path.display()
                );
            }
        }
    }

    /// The names of what `directory` holds, in order: what a monitor left
    /// in a runtime directory that should be empty once it has stopped.
    fn left_in(directory: &std::path::Path) -> Vec<String> {
        let entries = std::fs::read_dir(directory).into_iter().flatten().flatten();
        let mut names: Vec<_> = entries
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    /// #439: a runtime directory that is not empty when its monitor has
    /// stopped fails its test with the names of what was left in it.
    #[test]
    fn a_runtime_directory_left_with_files_fails_naming_them() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("runtime");
        std::fs::create_dir(&path).unwrap();
        std::fs::write(path.join("b.sock"), b"").unwrap();
        std::fs::write(path.join("a.sock"), b"").unwrap();
        let runtime = Runtime {
            path: path.clone(),
            kept: false,
        };
        let failure = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| drop(runtime)));
        let failure = failure.expect_err("the directory is not empty");
        let message = failure.downcast_ref::<String>().unwrap();
        let start = format!("removing {}: ", path.display());
        assert!(message.starts_with(&start), "{message}");
        assert!(
            message.ends_with(r#"; it holds ["a.sock", "b.sock"]"#),
            "{message}"
        );
        assert!(path.exists());
    }

    /// A started interface whose monitor shuts down when it is dropped, a
    /// failed assertion included, and its home's runtime directory,
    /// removed once the shutdown proved everything stopped.
    pub(super) struct Stopping(pub(super) super::Interface, pub(super) Runtime);

    impl Drop for Stopping {
        /// Shuts the monitor down and waits for it; the runtime directory
        /// is kept when it did not stop cleanly. One that hangs is given up
        /// on, with what it waited for.
        fn drop(&mut self) {
            let monitor = &mut self.0.monitor;
            let used = monitor.runtime().to_owned();
            monitor.shut_down();
            let ended = crate::give_up::poll_for(|| {
                if monitor.waiting(self.0.leaves.now()).is_none() {
                    return Some(());
                }
                monitor.waited();
                None
            });
            let verdict = monitor.left();
            let stopped = verdict == super::Verdict::Clean;
            self.1.kept = !stopped;
            if !std::thread::panicking() {
                let runtime = self.1.path.display();
                assert!(ended.is_some(), "gave up on a shutdown: {verdict:?}");
                assert!(stopped, "{verdict:?}; {runtime} is left");
                // The directory removed is the one the monitor itself
                // used, so a monitor that moves its own cannot pass while
                // leaving it behind (#439).
                assert_eq!(used, self.1.path, "the monitor's runtime directory");
            }
        }
    }

    /// CHR-07 and DRW-11 (pure supplement, #860): drawers slide for
    /// `tui.animation_ms.drawer_slide`, 150 ms by default, and for no time
    /// with animations off or a slide of 0.
    #[test]
    fn drawers_slide_for_the_setting_unless_animations_are_off() {
        let slide = |config: &[u8]| {
            let config = climon2_core::config::MonitorConfig::parse(config).unwrap();
            super::slide_time(config.tui()).as_millis()
        };
        assert_eq!(slide(b""), 150);
        assert_eq!(slide(b"[tui.animation_ms]\ndrawer_slide = 40\n"), 40);
        assert_eq!(slide(STILL), 0);
        assert_eq!(slide(b"[tui.animation_ms]\ndrawer_slide = 0\n"), 0);
    }

    /// DRW-11 (pure supplement, #911): the drawer's text fades out and in
    /// for `drawer_text_fade_out` and `drawer_text_fade_in`, by default
    /// 100 ms out and none in, as every dialog opens, and for no time with animations off.
    #[test]
    fn the_drawers_text_fades_for_the_settings_unless_animations_are_off() {
        let fades = |config: &[u8]| {
            let config = climon2_core::config::MonitorConfig::parse(config).unwrap();
            let (out, into) = super::text_fades(config.tui());
            (out.as_millis(), into.as_millis())
        };
        assert_eq!(fades(b""), (100, 0));
        let set = b"[tui.animation_ms]\ndrawer_text_fade_out = 40\ndrawer_text_fade_in = 70\n";
        assert_eq!(fades(set), (40, 70));
        assert_eq!(fades(STILL), (0, 0));
    }

    /// TST-01 (pure supplement, #859): a toast names a session's machine
    /// only while it is remote, whose rows name it, never this machine.
    #[test]
    fn only_a_remote_rows_machine_is_named() {
        use climon2_monitor::{LOCAL, PublicKey, SessionAt, SessionState, View};
        let local = SessionAt::local("00000000-0000-4000-8000-000000000001".parse().unwrap());
        let laptop = SessionAt::remote(PublicKey::from_bytes([1; 32]), local.id.clone());
        let row = |id: &SessionAt, machine: Option<&str>| View {
            id: id.clone(),
            status: "Idle".to_owned(),
            state: SessionState::Idle,
            machine: machine.map(str::to_owned),
            label: "vim".to_owned(),
            since: std::time::SystemTime::UNIX_EPOCH,
            annotations: Default::default(),
        };
        assert_eq!(super::remote(&row(&local, Some(LOCAL))), None);
        assert_eq!(super::remote(&row(&local, None)), None);
        assert_eq!(super::remote(&row(&laptop, Some("laptop"))), Some("laptop"));
    }

    /// #1314: this interface is one holder, the one its monitor starts
    /// with, so no session it comes to show is ever refused it: only another
    /// holder's session is.
    #[test]
    fn the_interface_is_one_holder() {
        let directory = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(directory.path()).unwrap();
        let runtime = Runtime::prepared(&home);
        let stopping = Stopping(started(&home), runtime);
        let holders = stopping.0.monitor.holders();
        assert_eq!(holders, [climon2_monitor::HolderId::SOLE]);
    }

    /// #419 (Monitor supplement): while the host has yet to take what it
    /// was handed, a due frame is not drawn; once the host has taken it,
    /// handing on draws the scene as it is then and hands that frame to the
    /// host.
    #[test]
    fn a_frame_due_while_the_host_is_backed_up_is_drawn_once_it_has_room() {
        let directory = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(directory.path()).unwrap();
        let runtime = Runtime::prepared(&home);
        let path = runtime.path.clone();
        let mut stopping = Stopping(started(&home), runtime);
        let interface = &mut stopping.0;
        // The host takes the first attention report.
        interface.output = super::Output::default();
        interface.show().unwrap();
        assert!(interface.hand_on().unwrap(), "the first frame");
        let first = String::from_utf8_lossy(interface.output.pending()).into_owned();
        assert!(!first.contains(NO_ATTENTION), "{first}");
        // The host has not taken the first frame when Ctrl+F finds no
        // session needing attention.
        interface.input(b"\x06").unwrap();
        interface.show().unwrap();
        assert!(interface.device.screen.undrawn());
        assert_eq!(interface.device.screen.commit(), None);
        assert!(!interface.hand_on().unwrap());
        assert_eq!(interface.output.pending(), first.as_bytes());
        // The host takes everything.
        interface.output = super::Output::default();
        assert!(interface.hand_on().unwrap());
        assert!(!interface.device.screen.undrawn());
        let newest = String::from_utf8_lossy(interface.output.pending()).into_owned();
        assert!(newest.contains(NO_ATTENTION), "{newest}");
        drop(stopping);
        assert!(!path.exists(), "{}", path.display());
    }

    /// TST-01 (Monitor supplement, #859 and #861): a toast is placed for
    /// what it says, its own session's machine and name, not another
    /// session's.
    #[test]
    fn a_toast_is_placed_with_its_own_sessions_machine_and_name() {
        use climon2_monitor::{PublicKey, SessionAt, toast::Kind};
        let directory = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(directory.path()).unwrap();
        let runtime = Runtime::prepared(&home);
        let mut stopping = Stopping(started(&home), runtime);
        let device = &mut stopping.0.device;
        let local = SessionAt::local("00000000-0000-4000-8000-000000000001".parse().unwrap());
        let other = SessionAt::remote(PublicKey::from_bytes([1; 32]), local.id.clone());
        let named = |machine: &str, name: &str| (Some(machine.to_owned()), Some(name.to_owned()));
        let (far, near) = (named("a-faraway-machine", "long name"), named("pi", "x"));
        device.machines = vec![
            (other.clone(), far.0, far.1),
            (local.clone(), near.0, near.1),
        ];
        let toast = climon2_monitor::toast::Toast {
            kind: Kind::Attention,
            session: Some(local),
            machine: None,
            label: "vim".to_owned(),
            detail: None,
        };
        let own = crate::toast::lines(&toast, (Some("pi"), Some("x")));
        let placed = device.place(&toast);
        assert!(placed.is_some(), "the toast has room");
        assert_eq!(placed, device.screen.place(&own));
        let theirs = crate::toast::lines(&toast, (Some("a-faraway-machine"), Some("long name")));
        assert_ne!(
            placed,
            device.screen.place(&theirs),
            "placed for what it says"
        );
    }

    /// The interface's clock in a test: it stands still at what the test
    /// sets.
    pub(super) struct Still(std::sync::Mutex<std::time::Instant>);

    impl Still {
        pub(super) fn at(now: std::time::Instant) -> Self {
            Self(std::sync::Mutex::new(now))
        }

        /// The clock is `on` further on.
        pub(super) fn moved(&self, on: std::time::Duration) {
            *self.0.lock().unwrap() += on;
        }
    }

    impl climon2_monitor::Clock for Still {
        fn now(&self) -> std::time::Instant {
            *self.0.lock().unwrap()
        }

        fn wall(&self) -> std::time::SystemTime {
            std::time::UNIX_EPOCH
        }
    }

    /// LIM-06 (Monitor supplement, render cadence; #285): a read paints its
    /// frame at once, at the interface's clock, though the cadence has not
    /// made one due; with no read, a frame not yet due is not painted.
    #[test]
    fn a_read_paints_at_once_and_otherwise_a_frame_waits_until_due() {
        let directory = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(directory.path()).unwrap();
        let runtime = Runtime::prepared(&home);
        let mut stopping = Stopping(started(&home), runtime);
        let interface = &mut stopping.0;
        let start = climon2_platform::clock::epoch();
        let clock = std::sync::Arc::new(Still(std::sync::Mutex::new(start)));
        interface.clock = clock.clone();
        interface.show().unwrap();
        // At 30 frames a second, the next is due 33,333,333 ns on.
        let interval = std::time::Duration::from_nanos(33_333_333);
        let half = interval / 2;
        *clock.0.lock().unwrap() = start + half;
        interface.frame(false).unwrap();
        assert!(interface.frames.due(start + interval), "nothing painted");
        interface.frame(true).unwrap();
        assert!(!interface.frames.due(start + interval), "painted at once");
        assert!(interface.frames.due(start + half + interval));
    }

    /// FOC and CHR-09 (#848, Monitor supplement): the host's focus and
    /// colour reports change the device and go no further; anything else
    /// is given back.
    #[test]
    fn the_hosts_reports_change_the_device_and_nothing_else() {
        use crate::{router::Routed, theme::Theme};
        let directory = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(directory.path()).unwrap();
        let runtime = Runtime::prepared(&home);
        let mut stopping = Stopping(started(&home), runtime);
        let device = &mut stopping.0.device;
        assert!(device.host_focused, "focused until the host says not");
        assert_eq!(device.reported(Routed::Focus(false)), None);
        assert!(!device.host_focused);
        for body in [&b"4;8;rgb:30/30/30"[..], b"11;rgb:0/0/0"] {
            let reply = crate::palette::reply(body).unwrap();
            assert_eq!(device.reported(Routed::Colour(reply)), None);
        }
        assert_ne!(device.colours.theme(), Theme::new(None));
        assert_eq!(device.reported(Routed::Focus(true)), None);
        assert!(device.host_focused);
        let escape = Routed::Key(crate::router::Key::Escape);
        assert_eq!(device.reported(escape.clone()), Some(escape));
    }

    /// KEY-15 (Monitor supplement; keys.md, "The prefix"): the prefix waits
    /// from its press until the next key; a target change, here the links
    /// dialog covering the session, ends the wait at once, though the
    /// router learns of it at the next read.
    #[test]
    fn key_15_a_target_change_ends_the_wait_for_the_prefixs_key() {
        let directory = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(directory.path()).unwrap();
        let runtime = Runtime::prepared(&home);
        let mut stopping = Stopping(started(&home), runtime);
        let interface = &mut stopping.0;
        assert!(!interface.waiting());
        interface.input(b"\x1d").unwrap();
        assert!(interface.waiting());
        interface.device.links.open();
        assert!(!interface.waiting(), "what covers the session changed");
        interface.device.links.close();
        assert!(interface.waiting());
        interface.input(b"\x1d").unwrap();
        assert!(!interface.waiting(), "the prefix twice");
    }

    /// TRM-07 (Monitor supplement, #854): the monitor's log says the host
    /// answered its queries once, when the last answer ends the wait, with
    /// what the answers turned on; an answer before it, or after, says
    /// nothing.
    #[test]
    fn the_log_says_once_that_the_host_answered() {
        let directory = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(directory.path()).unwrap();
        let runtime = Runtime::prepared(&home);
        let mut stopping = Stopping(started(&home), runtime);
        let records = tempfile::tempdir().unwrap();
        let log = climon2_platform::logging::LogFile::monitor(records.path()).unwrap();
        let dispatch = log.dispatch(Some("info")).unwrap();
        crate::logging::apart();
        let mut answered = |answer: &[u8]| {
            tracing::dispatcher::with_default(&dispatch, || {
                stopping.0.input(answer).unwrap();
            });
            let logged = std::fs::read_to_string(log.path()).unwrap();
            let lines = logged
                .lines()
                .filter(|line| line.contains("host queries answered"));
            lines.map(str::to_owned).collect::<Vec<_>>()
        };
        assert_eq!(answered(b"\x1b[?1u"), Vec::<String>::new());
        let once = answered(b"\x1b[?62;22c");
        assert_eq!(once.len(), 1, "{once:?}");
        assert!(once[0].ends_with("host queries answered kitty=true alt_sends_escape=false"));
        assert_eq!(answered(b"\x1b[?62;22c"), once);
    }
}
