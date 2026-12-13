//! The monitor's own host queries and what their answers turn on (#854;
//! docs/tui/terminal-queries.md). Pure: the interface writes the queries
//! in the write that enters the alternate screen, hands over each answer
//! the input router recognises, whenever it arrives, and says how long it
//! has waited. Nothing waits for the answers. The primary device
//! attributes answer, which comes last, ends the wait; without it the wait
//! ends after [`WAIT`]. An answer after the wait turns nothing on.
use climon2_core::config::tui::{Background, TuiSettings};
use climon2_monitor::{self as library, Clock};
use std::{
    ffi::OsStr,
    sync::Arc,
    time::{Duration, Instant},
};

/// How long the monitor waits for the answers without the primary device
/// attributes answer: not configurable.
pub(crate) const WAIT: Duration = Duration::from_secs(1);

/// The kitty keyboard protocol query, the Alt-sends-Escape mode report
/// request and, last, primary device attributes.
const ASKED: &[u8] = b"\x1b[?u\x1b[?1036$p\x1b[c";
/// Pushes the kitty keyboard protocol's disambiguate flag alone.
const PUSH: &[u8] = b"\x1b[>1u";
/// Pops the flag pushed.
const POP: &[u8] = b"\x1b[<u";
/// Sets and resets xterm's Alt-sends-Escape mode.
const ALT_SET: &[u8] = b"\x1b[?1036h";
const ALT_RESET: &[u8] = b"\x1b[?1036l";

/// An answer to one of the monitor's own queries.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Answer {
    /// `CSI ? <flags> u`: the host speaks the kitty keyboard protocol.
    Keyboard,
    /// `CSI ? 1036 ; <state> $ y`: true when the state is 2, reset.
    AltSendsEscape(bool),
    /// `CSI ? … c`: primary device attributes, the last answer.
    Attributes,
}

/// The queries the monitor sends once a run, colour queries first when
/// `colours` says something needs RGB values.
pub(crate) fn queries(colours: bool) -> Vec<u8> {
    let mut asked = Vec::new();
    if colours {
        for index in 0..16 {
            asked.extend_from_slice(format!("\x1b]4;{index};?\x1b\\").as_bytes());
        }
        asked.extend_from_slice(b"\x1b]10;?\x1b\\\x1b]11;?\x1b\\");
    }
    asked.extend_from_slice(ASKED);
    asked
}

/// Whether anything needs the host's RGB values, so the colour queries go:
/// not in monochrome (`tui.color` `"never"` or `no_color`, `NO_COLOR`, set
/// and not empty), and not with animations off and the drawer tint set to
/// a colour rather than `"auto"`.
pub(crate) fn colours_wanted(tui: &TuiSettings, no_color: Option<&OsStr>) -> bool {
    let tinted = tui.theme.drawer.background == Background::Auto;
    tui.color.colours(no_color) && (tui.animations || tinted)
}

/// What the answers so far turned on, and whether they may still arrive.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Queries {
    waiting: bool,
    /// The kitty disambiguate flag was pushed.
    kitty: bool,
    /// Alt-sends-Escape was set.
    alt: bool,
}

impl Default for Queries {
    fn default() -> Self {
        Self {
            waiting: true,
            kitty: false,
            alt: false,
        }
    }
}

impl Queries {
    /// Takes `answer`, and gives what to write to the host now: the kitty
    /// push or the mode set the first time either is due during the wait,
    /// otherwise nothing.
    pub(crate) fn heard(&mut self, answer: Answer) -> &'static [u8] {
        if !self.waiting {
            return &[];
        }
        self.waiting = answer != Answer::Attributes;
        let (flag, on) = match answer {
            Answer::Keyboard => (&mut self.kitty, PUSH),
            Answer::AltSendsEscape(true) => (&mut self.alt, ALT_SET),
            Answer::AltSendsEscape(false) | Answer::Attributes => return &[],
        };
        [on, &[]][usize::from(std::mem::replace(flag, true))]
    }

    /// Ends the wait once it has lasted `waited` of [`WAIT`]; true when
    /// this ended it.
    pub(crate) fn expire(&mut self, waited: Duration) -> bool {
        let ends = self.waiting && waited >= WAIT;
        self.waiting &= !ends;
        ends
    }

    /// Whether answers still turn things on: a colour answer counts only
    /// then.
    pub(crate) fn waiting(self) -> bool {
        self.waiting
    }

    /// Whether the kitty flag is pushed: Escape and Alt keys arrive told
    /// apart.
    pub(crate) fn enhanced(self) -> bool {
        self.kitty
    }

    /// Whether Alt-sends-Escape was set.
    pub(crate) fn alt_sends_escape(self) -> bool {
        self.alt
    }

    /// What undoes everything turned on, for every path that releases the
    /// host: the pop, then the mode reset.
    pub(crate) fn restore(self) -> Vec<u8> {
        let pop: &[u8] = [&[], POP][usize::from(self.kitty)];
        let reset: &[u8] = [&[], ALT_RESET][usize::from(self.alt)];
        [pop, reset].concat()
    }
}

/// The clock the wait for the host's answers runs on: the system's, or in
/// a test build the one a packaged scenario moves on (#854).
pub(crate) fn clock() -> Arc<dyn Clock + Send + Sync> {
    #[cfg(feature = "test-hooks")]
    return library::hooks::query_clock();
    #[cfg(not(feature = "test-hooks"))]
    Arc::new(library::System)
}

/// When the monitor's own queries went, on the clock the wait for their
/// answers runs on.
#[derive(Clone)]
pub(crate) struct Asked {
    clock: Arc<dyn Clock + Send + Sync>,
    at: Instant,
}

impl Asked {
    /// The queries went just now on `clock`.
    pub(crate) fn now(clock: Arc<dyn Clock + Send + Sync>) -> Self {
        let at = clock.now();
        Self { clock, at }
    }

    #[cfg(test)]
    pub(crate) fn at(&self) -> Instant {
        self.at
    }

    /// How long the answers have been waited for.
    pub(crate) fn waited(&self) -> Duration {
        self.clock.now().saturating_duration_since(self.at)
    }
}

/// How many of the latest host input bytes are kept to find a primary
/// device attributes answer split across reads: more than any answer holds.
const KEPT: usize = 64;

/// Whether the host has answered primary device attributes, the last of
/// the monitor's queries, in the input read so far: once it has, every
/// other answer has arrived too (#1044).
#[derive(Debug, Default)]
pub(crate) struct Attributes {
    answered: bool,
    /// The latest bytes read, for an answer split across reads.
    kept: Vec<u8>,
}

impl Attributes {
    /// Takes host input `bytes`, as read after everything read before.
    pub(crate) fn read(&mut self, bytes: &[u8]) {
        if self.answered {
            return;
        }
        self.kept.extend_from_slice(bytes);
        self.answered = attributes(&self.kept);
        self.kept.drain(..self.kept.len().saturating_sub(KEPT));
    }

    pub(crate) fn answered(&self) -> bool {
        self.answered
    }
}

/// Whether `bytes` hold a primary device attributes answer: `CSI ?`, digits
/// and semicolons, then `c`.
fn attributes(bytes: &[u8]) -> bool {
    bytes.windows(3).enumerate().any(|(start, window)| {
        window == b"\x1b[?"
            && bytes[start + 3..]
                .iter()
                .find(|byte| !byte.is_ascii_digit() && **byte != b';')
                == Some(&b'c')
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// TRM-02 (pure supplement): the colour queries for indexes 0 to 15,
    /// the foreground and the background, then `CSI ? u`, `CSI ? 1036 $ p`
    /// and primary device attributes last; without colours, only the last
    /// three.
    #[test]
    fn the_queries_end_with_primary_device_attributes() {
        let colours = String::from_utf8(queries(true)).unwrap();
        assert!(colours.starts_with("\x1b]4;0;?\x1b\\\x1b]4;1;?\x1b\\"));
        assert!(colours.contains("\x1b]4;15;?\x1b\\\x1b]10;?\x1b\\\x1b]11;?\x1b\\\x1b[?u"));
        assert_eq!(colours.matches("\x1b]4;").count(), 16);
        assert!(colours.ends_with("\x1b[?u\x1b[?1036$p\x1b[c"));
        assert_eq!(queries(false), b"\x1b[?u\x1b[?1036$p\x1b[c");
    }

    /// TRM-02 (pure supplement): the colour queries go unless the monitor
    /// draws no colour, or neither an animation nor the automatic drawer
    /// tint needs RGB values.
    #[test]
    fn colours_are_queried_only_when_something_needs_them() {
        use climon2_core::config::tui::{Color, ColorSetting};
        let tui = |color, animations, background| {
            let mut tui = TuiSettings {
                color,
                animations,
                ..TuiSettings::default()
            };
            tui.theme.drawer.background = background;
            tui
        };
        let auto = Background::Auto;
        let red = Background::Color(Color::Ansi(1));
        let set = Some(OsStr::new("1"));
        let empty = Some(OsStr::new(""));
        for (settings, no_color, wanted) in [
            (tui(ColorSetting::Auto, true, auto), None, true),
            (tui(ColorSetting::Auto, true, red), None, true),
            (tui(ColorSetting::Auto, false, auto), None, true),
            (tui(ColorSetting::Auto, false, red), None, false),
            (tui(ColorSetting::Never, true, auto), None, false),
            (tui(ColorSetting::Auto, true, auto), set, false),
            (tui(ColorSetting::Auto, true, auto), empty, true),
        ] {
            assert_eq!(
                colours_wanted(&settings, no_color),
                wanted,
                "{settings:?} {no_color:?}"
            );
        }
    }

    /// TRM-07 and TRM-08 (pure supplement): an answered `CSI ? u` pushes
    /// the disambiguate flag once, a reset mode 1036 sets it once, any
    /// other mode state sets nothing, and the restore pops and resets
    /// exactly what was turned on.
    #[test]
    fn answers_during_the_wait_turn_on_what_they_report() {
        let mut queries = Queries::default();
        assert_eq!(queries.restore(), b"");
        assert_eq!(queries.heard(Answer::AltSendsEscape(false)), b"");
        assert_eq!(queries.restore(), b"");
        assert_eq!(queries.heard(Answer::Keyboard), b"\x1b[>1u");
        assert_eq!(queries.heard(Answer::Keyboard), b"");
        assert!(queries.enhanced());
        assert!(!queries.alt_sends_escape());
        assert_eq!(queries.restore(), b"\x1b[<u");
        assert_eq!(queries.heard(Answer::AltSendsEscape(true)), b"\x1b[?1036h");
        assert_eq!(queries.heard(Answer::AltSendsEscape(true)), b"");
        assert!(queries.alt_sends_escape());
        assert_eq!(queries.restore(), b"\x1b[<u\x1b[?1036l");
        let mut alt = Queries::default();
        assert_eq!(alt.heard(Answer::AltSendsEscape(true)), b"\x1b[?1036h");
        assert_eq!(alt.restore(), b"\x1b[?1036l");
        assert!(!alt.enhanced());
    }

    /// TRM-07 (pure supplement): the primary device attributes answer ends
    /// the wait; without it the wait ends at 1 second, not before; an
    /// answer after the wait turns nothing on for the rest of the run.
    #[test]
    fn the_wait_ends_with_primary_device_attributes_or_after_one_second() {
        let mut answered = Queries::default();
        assert!(answered.waiting());
        assert_eq!(answered.heard(Answer::Attributes), b"");
        assert!(!answered.waiting());
        assert!(!answered.expire(WAIT));
        assert_eq!(answered.heard(Answer::Keyboard), b"");
        assert_eq!(answered.heard(Answer::AltSendsEscape(true)), b"");
        assert_eq!(answered.restore(), b"");

        let mut silent = Queries::default();
        assert!(!silent.expire(Duration::from_millis(999)));
        assert!(silent.waiting());
        assert!(silent.expire(Duration::from_millis(1000)));
        assert!(!silent.waiting());
        assert!(!silent.expire(Duration::from_secs(2)));
        assert_eq!(silent.heard(Answer::Keyboard), b"");
        assert!(!silent.enhanced());
    }

    /// #1044 (pure supplement): only a complete primary device attributes
    /// answer counts, whole in one read or split across reads, and it
    /// stays answered whatever is read after it.
    #[test]
    fn primary_device_attributes_are_heard_whole_or_split_across_reads() {
        let heard = |reads: &[&[u8]]| {
            let mut attributes = Attributes::default();
            reads.iter().for_each(|bytes| attributes.read(bytes));
            attributes.answered()
        };
        assert!(heard(&[b"\x1b[?1036;0$y\x1b[?6c"]));
        assert!(heard(&[b"\x1b[?65;1;9c"]));
        assert!(heard(&[b"\x1b[?c"]));
        assert!(heard(&[b"x\x1b[?6", b"2;", b"4c"]));
        assert!(heard(&[b"\x1b", b"[?", b"6c"]));
        assert!(heard(&[b"\x1b[?6c", b"\x1b[?u", &[b'x'; 100]]));
        assert!(heard(&[&[b'x'; 100], b"\x1b[?6", &[], b"c"]));
        assert!(!heard(&[]));
        assert!(!heard(&[b"\x1b[?1036;0$y\x1b[?0u"]));
        assert!(!heard(&[b"\x1b[?6", b"x", b"c"]));
        assert!(!heard(&[b"\x1b[6c", b"\x1b?6c", b"[?6c"]));
        assert!(!heard(&[b"\x1b[?6"]));
        assert!(!heard(&[b"\x1b[?6", &[b'7'; 80], b"c"]));
    }
}
