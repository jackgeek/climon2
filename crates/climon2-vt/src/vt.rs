use crate::{
    classify::{Clear, Policy, classify},
    derive::{Cache, derive},
    engine::Engine,
    geometry::{Geometry, STEP},
    history::Ledger,
    modes::{DIRECT, SHARED, cursor_style, transitions},
    presentation::{Mode, Presentation},
    render::{characters, cursor, cursors, screen},
    restore::{Chunk, PROLOGUE, Restoration, Snapshot, canonical_lead, lead},
    sync::Latch,
    title,
    token::{Kind, Token, Tokenizer},
};
use alacritty_terminal::{grid::Dimensions, term::TermMode};
use std::time::Instant;

/// Session settings fixed at startup.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VtConfig {
    /// Retained normal-screen history rows (`scrollback.max_rows`).
    pub max_history_rows: u32,
    /// Shown when the application has not set a title.
    pub default_title: String,
    /// What live output does with OSC 52 clipboard writes
    /// (`client.clipboard`, #476).
    pub clipboard: ClipboardWrites,
}

/// What the live output policy does with an OSC 52 clipboard write. Reads
/// (`52;<selection>;?`) are stripped either way.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ClipboardWrites {
    /// Stripped, like every other OSC: the session offers its copies instead.
    #[default]
    Stripped,
    /// Forwarded exactly as the command wrote them, while they are held
    /// whole: a write too long to hold is still dropped.
    Passed,
}

/// A sequence the session daemon interprets before filtering, as the engine
/// received it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Signal<'a> {
    /// An OSC string: its body, between `ESC ]` and its terminator, and the
    /// length of the whole sequence.
    Osc { body: &'a [u8], length: usize },
    /// `ESC c`, a full reset.
    FullReset,
    /// An OSC 52 write too long to hold whose data was valid base64, by its
    /// selection (#476): the engine and the host never receive it.
    ClipboardOverflow { selection: &'a [u8] },
}

impl<'a> Signal<'a> {
    fn of(token: &'a Token, clear: Clear) -> Option<Self> {
        match (token.kind, clear) {
            (Kind::Osc, _) => Some(Self::Osc {
                body: osc_body(&token.bytes),
                length: token.bytes.len(),
            }),
            (Kind::ClipboardOverflow, _) => Some(Self::ClipboardOverflow {
                selection: &token.bytes,
            }),
            (_, Clear::Reset) => Some(Self::FullReset),
            _ => None,
        }
    }
}

/// An OSC token's body: after its introducer, which only C0 controls can
/// precede, and before its BEL or ST terminator.
fn osc_body(bytes: &[u8]) -> &[u8] {
    let start = bytes
        .iter()
        .position(|&byte| byte == b']')
        .expect("an OSC token holds its introducer")
        + 1;
    let terminator = if bytes.ends_with(b"\x07") { 1 } else { 2 };
    &bytes[start..bytes.len() - terminator]
}

/// Whether `token` is an OSC 52 clipboard write, `52;<selection>;<data>`,
/// and not a read, whose data is `?`.
fn clipboard_write(token: &Token) -> bool {
    let body = (token.kind == Kind::Osc).then(|| osc_body(&token.bytes));
    body.and_then(|body| body.strip_prefix(b"52;"))
        .and_then(|rest| rest.splitn(2, |&byte| byte == b';').nth(1))
        .is_some_and(|data| data != b"?")
}

/// Whether a token of `kind` was dropped whole: oversized, or a clipboard
/// overflow, which carries only its selection.
fn dropped(kind: Kind) -> bool {
    matches!(kind, Kind::Oversized | Kind::ClipboardOverflow)
}

/// What the engine executes of `token`: none of a clipboard overflow's
/// selection.
fn engine_input(token: &Token) -> &[u8] {
    if token.kind == Kind::ClipboardOverflow {
        return &[];
    }
    &token.bytes
}

/// The result of feeding PTY output.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Fed {
    /// Filtered output for a Direct controller, in order.
    pub live: Vec<u8>,
    /// The engine's answers to terminal queries, for the PTY.
    pub replies: Vec<u8>,
    /// Oversized tokens dropped from both engine and output; log their count
    /// without content.
    pub dropped: u32,
    /// Each change of the application's title, in order; `None` is unset.
    pub titles: Vec<Option<String>>,
    /// A token turned focus reporting (mode 1004) on, and it is still on.
    pub focus_enabled: bool,
}

/// The session's virtual terminal: the front filter, the engine and the
/// adapter state around it. Every operation is infallible.
pub struct Vt {
    engine: Engine,
    tokenizer: Tokenizer,
    latch: Latch,
    ledger: Ledger,
    geometry: Geometry,
    default_title: String,
    clipboard: ClipboardWrites,
}

impl Vt {
    pub fn new(geometry: Geometry, config: VtConfig) -> Self {
        let ledger = Ledger::new(config.max_history_rows as usize, geometry.push_bound());
        Self {
            engine: Engine::new(geometry, ledger.capacity()),
            tokenizer: Tokenizer::clipboard(),
            latch: Latch::default(),
            ledger,
            geometry,
            default_title: config.default_title,
            clipboard: config.clipboard,
        }
    }

    pub fn geometry(&self) -> Geometry {
        self.geometry
    }

    /// Apply a new session geometry; an equal geometry changes nothing.
    /// Any restoration in progress is retired by the grant or repaint that
    /// must follow.
    pub fn resize(&mut self, geometry: Geometry) {
        if geometry == self.geometry {
            return;
        }
        let shrinks =
            geometry.cols() < self.geometry.cols() || geometry.rows() < self.geometry.rows();
        let normal = self.engine.normal_history().is_some();
        if normal {
            self.engine.set_history(self.ledger.max_rows);
        }
        self.engine.resize(geometry);
        let dropped = self
            .engine
            .normal_history()
            .map_or(shrinks, |held| held >= self.ledger.max_rows);
        self.ledger.resized(geometry.push_bound(), dropped);
        self.geometry = geometry;
    }

    /// Take the snapshot point S for a newly granted controller whose host
    /// is described by `presentation`. Returns phase A, to be committed
    /// now, and the restoration producing phases B and C. Never call while
    /// [`Vt::sync_pending`].
    pub fn grant(&mut self, presentation: &mut Presentation) -> (Vec<u8>, Restoration) {
        presentation.mode = Mode::of(presentation.cols, presentation.rows, self.geometry);
        let direct = presentation.mode == Mode::Direct;
        let (rows, notice) = self.retained();
        let suffix = self.suffix(direct);
        let restoration = Restoration::new(&self.ledger, rows, notice, presentation, suffix);
        presentation.cache = Cache::current(&self.engine, &self.ledger, &self.title_text());
        (lead(presentation, notice), restoration)
    }

    /// Take the snapshot point S for a canonical restoration: the session
    /// serialized at its own geometry for a fresh terminal of exactly that
    /// size, as a monitor-mode connection parses it into a new model. It
    /// never preserves host content and never depends on a host's size:
    /// `presentation` becomes a fresh record of a host of the session
    /// geometry, so live output stays Direct. Returns phase A and the
    /// restoration producing phases B and C, as [`Vt::grant`] does. Never
    /// call while [`Vt::sync_pending`].
    pub fn canonical(&mut self, presentation: &mut Presentation) -> (Vec<u8>, Restoration) {
        *presentation = Presentation::new(self.geometry.cols(), self.geometry.rows());
        let (rows, notice) = self.retained();
        let suffix = self.suffix(true);
        let restoration = Restoration::canonical(&self.ledger, rows, notice, presentation, suffix);
        (canonical_lead(notice), restoration)
    }

    /// The retained history rows at the snapshot point, and whether the
    /// truncation notice precedes them.
    fn retained(&mut self) -> (usize, bool) {
        let rows = self
            .engine
            .normal(Dimensions::history_size)
            .min(self.ledger.max_rows);
        (rows, self.ledger.evicted && rows > 0)
    }

    /// The live update for a Derived controller whose restoration has
    /// ended: rows pushed into history, changed rows, cursor, modes, title
    /// and bell. Empty when nothing changed; never call while
    /// [`Vt::sync_pending`].
    pub fn derive(&mut self, presentation: &mut Presentation) -> Vec<u8> {
        let title = self.title_text();
        derive(&mut self.engine, &self.ledger, &title, presentation)
    }

    /// Apply a ready controller's new host size (after [`Vt::resize`]).
    /// Returns what the host needs before further live output: nothing
    /// between Direct sizes, otherwise a full derived repaint, preceded by
    /// the prologue's baseline when entering Derived presentation and
    /// followed by the Direct-only modes when leaving it. Never call while
    /// [`Vt::sync_pending`].
    pub fn present(&mut self, presentation: &mut Presentation, cols: u16, rows: u16) -> Vec<u8> {
        let from = presentation.mode;
        presentation.cols = cols;
        presentation.rows = rows;
        presentation.mode = Mode::of(cols, rows, self.geometry);
        match (from, presentation.mode) {
            (Mode::Direct, Mode::Direct) => {
                self.commit_live(presentation, b"");
                Vec::new()
            }
            (Mode::Direct, Mode::Derived) => self.enter_derived(presentation),
            (Mode::Derived, Mode::Derived) => self.repaint(presentation),
            (Mode::Derived, Mode::Direct) => self.leave_derived(presentation),
        }
    }

    fn enter_derived(&mut self, presentation: &mut Presentation) -> Vec<u8> {
        presentation.sync_open = false;
        presentation.cache = Cache::current(&self.engine, &self.ledger, &self.title_text());
        [PROLOGUE.to_vec(), self.repaint(presentation)].concat()
    }

    fn repaint(&mut self, presentation: &mut Presentation) -> Vec<u8> {
        presentation.cache.repaint();
        self.derive(presentation)
    }

    fn leave_derived(&mut self, presentation: &mut Presentation) -> Vec<u8> {
        let mut out = self.repaint(presentation);
        self.direct_modes(&mut out);
        out
    }

    /// The next restoration bytes: whole history rows up to about `budget`
    /// bytes, then the screen suffix. Commit every chunk in order.
    pub fn produce(
        &mut self,
        restoration: &mut Restoration,
        presentation: &mut Presentation,
        budget: usize,
    ) -> Chunk {
        let ledger = self.ledger;
        let mut bytes = Vec::new();
        let ended = self
            .engine
            .normal(|grid| restoration.history(grid, &ledger, budget, &mut bytes));
        let done = restoration.finish(ended, presentation, &mut bytes);
        Chunk { bytes, done }
    }

    /// Feed PTY output through the live output policy. Every completed
    /// token updates the engine; a partial token waits for a later read.
    pub fn feed(&mut self, bytes: &[u8], now: Instant) -> Fed {
        self.feed_observed(bytes, now, |_, _, _| {})
    }

    /// [`Vt::feed`], calling `observe` with each [`Signal`] in stream order,
    /// once the engine executed it, so the terminal it is given shows the
    /// stream up to that point. What `observe` adds to the replies reaches
    /// the program in order with the engine's own.
    pub fn feed_observed(
        &mut self,
        bytes: &[u8],
        now: Instant,
        mut observe: impl FnMut(&Self, Signal<'_>, &mut Vec<u8>),
    ) -> Fed {
        let mut fed = Fed::default();
        for token in self.tokenizer.push(bytes) {
            let clear = self.token(&token, now, &mut fed);
            if let Some(signal) = Signal::of(&token, clear) {
                observe(self, signal, &mut fed.replies);
            }
        }
        fed.focus_enabled &= self.focus_reporting();
        fed
    }

    /// Record Direct live bytes committed through the latest [`Vt::feed`],
    /// including the normal-screen cursor to restore when presentation ends.
    pub fn commit_live(&self, presentation: &mut Presentation, bytes: &[u8]) {
        presentation.commit_live(bytes);
        presentation.release_cursor = Some(self.engine.normal_cursor());
    }

    /// True while a synchronized update is open and before its deadline;
    /// snapshots and derived updates wait for it.
    pub fn sync_pending(&self, now: Instant) -> bool {
        self.latch.pending(now)
    }

    /// Close a synchronized update whose deadline passed. True when this
    /// call closed it, so the daemon ends any update open on a host.
    pub fn tick(&mut self, now: Instant) -> bool {
        self.latch.tick(now)
    }

    /// Whether the application enabled bracketed paste (mode 2004).
    pub fn bracketed_paste(&self) -> bool {
        self.engine.mode().contains(TermMode::BRACKETED_PASTE)
    }

    /// Whether the application enabled focus reporting (mode 1004).
    pub fn focus_reporting(&self) -> bool {
        self.engine.mode().contains(TermMode::FOCUS_IN_OUT)
    }

    /// The application's own title: `None` while it has set none (or reset
    /// it) and the default title shows.
    pub fn application_title(&self) -> Option<&str> {
        self.engine.title()
    }

    /// The active screen's characters as the application shows them now,
    /// line by line and including blanks: what the session daemon samples
    /// to notice activity. Rendition, the cursor, history and which screen
    /// is active are not part of it.
    pub fn viewport_characters(&self) -> String {
        characters(self.engine.active())
    }

    /// Executes one token and applies its live output policy; returns the
    /// history it cleared.
    fn token(&mut self, token: &Token, now: Instant, fed: &mut Fed) -> Clear {
        fed.dropped += u32::from(dropped(token.kind));
        let policy = classify(token);
        let title = self.engine.title().map(str::to_owned);
        let reporting = self.focus_reporting();
        self.execute(engine_input(token), policy.clear, &mut fed.replies);
        fed.focus_enabled |= !reporting && self.focus_reporting();
        self.latch.observe(policy.sync, now);
        fed.live.extend_from_slice(self.live(token, &policy));
        if self.engine.title() != title.as_deref() {
            fed.live.extend(self.title());
            fed.titles.push(self.application_title().map(str::to_owned));
        }
        policy.clear
    }

    /// What `token` sends a Direct controller: nothing for a clipboard
    /// overflow, a clipboard write unchanged under passthrough (#476), and
    /// otherwise what the live output policy forwards.
    fn live<'a>(&self, token: &'a Token, policy: &'a Policy) -> &'a [u8] {
        match token.kind {
            Kind::ClipboardOverflow => &[],
            _ if self.clipboard == ClipboardWrites::Passed && clipboard_write(token) => {
                &token.bytes
            }
            _ => policy.forwarded(token),
        }
    }

    fn execute(&mut self, bytes: &[u8], clear: Clear, replies: &mut Vec<u8>) {
        for step in bytes.chunks(STEP) {
            self.step(step, clear, replies);
        }
        if clear == Clear::Reset {
            self.engine.reset();
        }
    }

    /// One engine step with history accounting. Before a step on the normal
    /// screen, history beyond retention is trimmed so the step's pushes fit
    /// in the headroom.
    fn step(&mut self, bytes: &[u8], clear: Clear, replies: &mut Vec<u8>) {
        let before = self.trim();
        self.engine.advance(bytes, replies);
        let cleared = clear == Clear::Reset || (clear == Clear::History && before.is_some());
        self.ledger
            .record(before, self.engine.normal_history(), cleared);
    }

    fn trim(&mut self) -> Option<usize> {
        if self.engine.normal_history().is_some() {
            self.engine.set_history(self.ledger.max_rows);
            self.engine.set_history(self.ledger.capacity());
        }
        self.engine.normal_history()
    }

    /// Phases C2 to C6, captured at the snapshot point.
    fn suffix(&mut self, direct: bool) -> Snapshot {
        let mut out = Vec::new();
        self.engine.normal(|grid| {
            screen(grid, &mut out);
            cursors(grid, direct, &mut out);
        });
        if self.engine.alternate() {
            out.extend_from_slice(b"\x1b[?1049h");
            screen(self.engine.active(), &mut out);
            cursors(self.engine.active(), direct, &mut out);
        }
        self.modes(direct, &mut out);
        out.extend(self.title());
        Snapshot {
            bytes: out,
            alternate: self.engine.alternate(),
            normal_cursor: self.engine.normal_cursor(),
        }
    }

    /// C5: every input and display mode, plus the Direct-only modes, which
    /// may move the cursor (origin), so it is re-established after them.
    fn modes(&self, direct: bool, out: &mut Vec<u8>) {
        let mode = self.engine.mode();
        transitions(None, mode, SHARED, out);
        out.extend(cursor_style(self.engine.cursor_style()));
        if direct {
            self.direct_modes(out);
        }
    }

    /// Origin, autowrap, insert and new-line modes; setting or resetting
    /// origin may move the cursor, so it is re-established after them.
    fn direct_modes(&self, out: &mut Vec<u8>) {
        let mode = self.engine.mode();
        transitions(None, mode, DIRECT, out);
        cursor(self.engine.active(), true, out);
    }

    fn title(&self) -> Vec<u8> {
        title::osc(&self.title_text())
    }

    fn title_text(&self) -> String {
        self.engine
            .title()
            .unwrap_or(&self.default_title)
            .to_owned()
    }
}
