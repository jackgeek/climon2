//! The preferences file, `<climon2 home>/monitor-preferences.toml`
//! (docs/for-humans/behaviour/monitor/saved-files.md, #849): the choices
//! the monitor remembers between runs. It is read once, at start-up; a
//! missing file means nothing is saved, and a broken file or field falls
//! back to its default with one problem to show. A choice is written only
//! when it changes: the file is read again, only that field changes, and
//! every other byte stays, so two monitors on one home keep each other's
//! other choices and no release damages what another wrote.
//!
//! The fields are the preferences registry's ([`climon2_core::preferences`],
//! #974); how a file is read and replaced, what is kept of one that cannot
//! be used and the rule for `version` are [`climon2_monitor::saved`]'s.
use crate::tips::{Showings, Tip};
use climon2_core::{
    config::{edit, tui::KeyMode},
    layout::HomeLayout,
    preferences::{self, Field, Kind},
};
use climon2_monitor::saved::{self, Saved, SavedFile};
use climon2_platform::patience::Patience;
use std::{io, ops::RangeInclusive};
use toml_edit::{DocumentMut, Value};

/// Whether the sessions drawer is open small.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) enum SessionsDrawer {
    #[default]
    Hidden,
    Small,
}

/// A choice that is on or off.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Switch {
    /// Whether the sessions drawer beside the session is collapsed, apart
    /// from whether it is open.
    DrawerCollapsed,
    Chrome,
    DrawersHidden,
    Bell,
    FirstRunHintShown,
}

const SWITCHES: [(&str, Switch); 5] = [
    ("sessions_drawer_collapsed", Switch::DrawerCollapsed),
    ("chrome", Switch::Chrome),
    ("drawers_hidden", Switch::DrawersHidden),
    ("bell", Switch::Bell),
    ("first_run_hint_shown", Switch::FirstRunHintShown),
];

/// One saved choice.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Choice {
    KeyMode(KeyMode),
    SessionsDrawer(SessionsDrawer),
    Switch(Switch, bool),
    Number(Number, u16),
}

/// What a choice that is a whole number is of.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Number {
    /// The small sessions drawer's width in cells, 8 to 65535.
    SmallWidth,
    /// How often this tip has shown (#2082).
    Tip(Tip),
}

impl Number {
    fn field(self) -> &'static str {
        match self {
            Self::SmallWidth => "small_width",
            Self::Tip(tip) => tip.field(),
        }
    }
}

/// Every choice as this monitor knows it; `None` where the file holds none
/// and a setting decides.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Choices {
    pub(crate) key_mode: Option<KeyMode>,
    pub(crate) sessions_drawer: SessionsDrawer,
    pub(crate) sessions_drawer_collapsed: bool,
    pub(crate) small_width: Option<u16>,
    pub(crate) chrome: bool,
    pub(crate) drawers_hidden: bool,
    pub(crate) bell: bool,
    pub(crate) first_run_hint_shown: bool,
    /// How often each tip has shown.
    pub(crate) tips: Showings,
}

impl Default for Choices {
    fn default() -> Self {
        Self {
            key_mode: None,
            sessions_drawer: SessionsDrawer::Hidden,
            sessions_drawer_collapsed: false,
            small_width: None,
            chrome: true,
            drawers_hidden: false,
            bell: true,
            first_run_hint_shown: false,
            tips: Showings::default(),
        }
    }
}

impl Choices {
    fn with(mut self, choice: Choice) -> Self {
        match choice {
            Choice::KeyMode(mode) => self.key_mode = Some(mode),
            Choice::SessionsDrawer(drawer) => self.sessions_drawer = drawer,
            Choice::Switch(switch, on) => self.set(switch, on),
            Choice::Number(of, number) => self.number(of, number),
        }
        self
    }

    fn number(&mut self, of: Number, number: u16) {
        match of {
            Number::SmallWidth => self.small_width = Some(number),
            Number::Tip(tip) => self.tips[tip as usize] = number,
        }
    }

    fn set(&mut self, switch: Switch, on: bool) {
        // In the order [`Switch`] declares them.
        let switches = [
            &mut self.sessions_drawer_collapsed,
            &mut self.chrome,
            &mut self.drawers_hidden,
            &mut self.bell,
            &mut self.first_run_hint_shown,
        ];
        *switches[switch as usize] = on;
    }

    /// Every choice this monitor knows, for a new file.
    fn all(self) -> Vec<Choice> {
        let mut all = vec![
            Choice::SessionsDrawer(self.sessions_drawer),
            Choice::Switch(Switch::DrawerCollapsed, self.sessions_drawer_collapsed),
            Choice::Switch(Switch::Chrome, self.chrome),
            Choice::Switch(Switch::DrawersHidden, self.drawers_hidden),
            Choice::Switch(Switch::Bell, self.bell),
            Choice::Switch(Switch::FirstRunHintShown, self.first_run_hint_shown),
        ];
        all.extend(self.key_mode.map(Choice::KeyMode));
        all.extend(
            self.small_width
                .map(|cells| Choice::Number(Number::SmallWidth, cells)),
        );
        all.extend(Tip::all().map(|tip| Choice::Number(Number::Tip(tip), self.tips[tip as usize])));
        all
    }
}

/// Each choice the file writes as a string: its field, the string and the
/// choice.
const TEXTS: [(&str, &str, Choice); 4] = [
    ("key_mode", "direct", Choice::KeyMode(KeyMode::Direct)),
    ("key_mode", "prefixed", Choice::KeyMode(KeyMode::Prefixed)),
    (
        "sessions_drawer",
        "hidden",
        Choice::SessionsDrawer(SessionsDrawer::Hidden),
    ),
    (
        "sessions_drawer",
        "small",
        Choice::SessionsDrawer(SessionsDrawer::Small),
    ),
];

impl Choice {
    fn field(self) -> &'static str {
        match self {
            Self::KeyMode(_) | Self::SessionsDrawer(_) => self.text().0,
            Self::Switch(switch, _) => switch.field(),
            Self::Number(of, _) => of.field(),
        }
    }

    fn value(self) -> Value {
        match self {
            Self::KeyMode(_) | Self::SessionsDrawer(_) => self.text().1.into(),
            Self::Number(_, number) => i64::from(number).into(),
            Self::Switch(_, on) => on.into(),
        }
    }

    /// The field and the string of a choice in [`TEXTS`].
    fn text(self) -> (&'static str, &'static str) {
        TEXTS
            .iter()
            .find_map(|(field, text, choice)| (*choice == self).then_some((*field, *text)))
            .unwrap_or_default()
    }
}

impl Switch {
    fn field(self) -> &'static str {
        SWITCHES
            .iter()
            .find_map(|(field, switch)| (*switch == self).then_some(*field))
            .unwrap_or_default()
    }
}

/// The preferences file and what it saves.
pub(crate) struct Preferences {
    file: SavedFile,
    choices: Choices,
    problem: Option<String>,
}

impl Preferences {
    /// Reads `home`'s preferences file, with the start's `patience`.
    pub(crate) fn read(home: &HomeLayout, patience: &mut Patience) -> Self {
        let opened = saved::open(home.monitor_preferences(), patience);
        let (choices, problem) = match opened.found {
            Ok(None) => (Choices::default(), None),
            Ok(Some(saved)) => read(&saved, preferences::fields()),
            Err(problem) => (Choices::default(), Some(problem.to_string())),
        };
        Self {
            file: opened.file,
            choices,
            problem: problem
                .map(|problem| format!("Monitor preferences: {problem}; using defaults")),
        }
    }

    pub(crate) fn choices(&self) -> Choices {
        self.choices
    }

    /// The notice to show for the file's first problem, or for the last
    /// failed save, if any.
    pub(crate) fn problem(&self) -> Option<&str> {
        self.problem.as_deref()
    }

    /// Whether the file was there at start-up and could not be read: then
    /// this run saves nothing.
    pub(crate) fn unread(&self) -> bool {
        self.file.unread()
    }

    /// Makes `choice` for this run alone, with nothing saved or said.
    pub(crate) fn hold(&mut self, choice: Choice) {
        self.choices = self.choices.with(choice);
    }

    /// Makes `choice`, which holds for the rest of the run whether or not
    /// it is saved; a failed save becomes the problem.
    pub(crate) fn choose(&mut self, choice: Choice) {
        self.hold(choice);
        match save(&self.file, choice, self.choices) {
            Ok(()) => {
                let value = choice.value();
                tracing::info!(field = %choice.field(), %value, "monitor preference saved");
                self.problem = None;
            }
            Err(error) => {
                tracing::warn!(%error, "monitor preference not saved");
                self.problem = Some(format!("Could not save preferences: {error}"));
            }
        }
    }
}

/// Each of `fields` that `saved` holds, its default where it is wrong, with
/// the first wrong field's problem. Any other field is ignored: one a later
/// release added, or one climon2 no longer uses.
fn read(saved: &Saved, fields: &[Field]) -> (Choices, Option<String>) {
    let mut choices = Choices::default();
    let mut problem = None;
    for field in fields {
        let Some(item) = saved.document.get(field.name) else {
            continue;
        };
        match item.as_value().and_then(|value| chosen(field, value)) {
            Some(read) => choices = choices.with(read),
            None => {
                problem.get_or_insert_with(|| format!("{} must be {}", field.name, field.kind));
            }
        }
    }
    (choices, problem)
}

/// The choice `value` is for `field`, if the registry allows it there.
fn chosen(field: &Field, value: &Value) -> Option<Choice> {
    match field.kind {
        Kind::Choice(_) => value.as_str().and_then(|text| named(field.name, text)),
        Kind::Integer { min, max } => value
            .as_integer()
            .and_then(|number| numbered(field.name, min..=max, number)),
        Kind::Boolean => value.as_bool().and_then(|on| switched(field.name, on)),
    }
}

/// The choice `number` is for the field `name`, if it is in `range`: a
/// tip's count, or the small drawer's width.
fn numbered(name: &str, range: RangeInclusive<i64>, number: i64) -> Option<Choice> {
    let number = range.contains(&number).then_some(number)?;
    let of = Tip::counted_by(name).map_or(Number::SmallWidth, Number::Tip);
    let number = u16::try_from(number).ok()?;
    Some(Choice::Number(of, number))
}

/// The choice `text` is for the field `name`.
fn named(name: &str, text: &str) -> Option<Choice> {
    TEXTS
        .iter()
        .find_map(|(field, named, choice)| ((*field, *named) == (name, text)).then_some(*choice))
}

/// The choice of `on` for the field `name`.
fn switched(name: &str, on: bool) -> Option<Choice> {
    SWITCHES
        .iter()
        .find_map(|(field, switch)| (*field == name).then_some(Choice::Switch(*switch, on)))
}

/// Writes the file with `choice` changed in it, or a new file with every
/// one of `choices` when it is missing or counts as missing.
fn save(file: &SavedFile, choice: Choice, choices: Choices) -> io::Result<()> {
    let change = |text: &str| changed(text, choice);
    file.save(preferences::VERSION, change, || fresh(choices))
}

/// A new file's lines after its version: every one of `choices`.
fn fresh(choices: Choices) -> String {
    let line = |choice: Choice| format!("{} = {}\n", choice.field(), choice.value());
    choices.all().into_iter().map(line).collect()
}

/// The file `text` with `choice` changed in it and every other byte as it
/// was. A field written as a table, as only a mistake by hand can, is first
/// taken out; that alone may change the layout around it.
fn changed(text: &str, choice: Choice) -> Option<String> {
    let put = |text: &str| edit::put(text, &[choice.field()], &choice.value().to_string());
    put(text).or_else(|| {
        let mut document: DocumentMut = text.parse().ok()?;
        document.remove(choice.field())?;
        put(&document.to_string())
    })
}

#[cfg(all(test, unix))]
#[path = "preferences.unix.tests.rs"]
mod unix_tests;
#[cfg(all(test, windows))]
#[path = "preferences.windows.tests.rs"]
mod windows_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use climon2_core::{layout::MONITOR_PREFERENCES, preferences::FieldDefault};
    use std::{ffi::OsString, fs, path::Path};

    include!("../../climon2-platform/tests/support/unreadable.rs");

    struct Home {
        _directory: tempfile::TempDir,
        layout: HomeLayout,
    }

    fn home() -> Home {
        let directory = tempfile::tempdir().unwrap();
        let layout = HomeLayout::at(directory.path()).unwrap();
        Home {
            _directory: directory,
            layout,
        }
    }

    impl Home {
        fn write(&self, text: &str) {
            fs::write(self.layout.monitor_preferences(), text).unwrap();
        }

        fn text(&self) -> String {
            fs::read_to_string(self.layout.monitor_preferences()).unwrap()
        }

        fn read(&self) -> Preferences {
            Preferences::read(&self.layout, &mut Patience::default())
        }
    }

    const EVERY_CHOICE: [Choice; 10] = [
        Choice::KeyMode(KeyMode::Prefixed),
        Choice::SessionsDrawer(SessionsDrawer::Small),
        Choice::Switch(Switch::DrawerCollapsed, true),
        Choice::Number(Number::SmallWidth, 40),
        Choice::Switch(Switch::Chrome, false),
        Choice::Switch(Switch::DrawersHidden, true),
        Choice::Switch(Switch::Bell, false),
        Choice::Switch(Switch::FirstRunHintShown, true),
        Choice::Number(Number::Tip(Tip::AttentionJump), 1),
        Choice::Number(Number::Tip(Tip::VsCodeTitle), 2),
    ];

    const CHANGED: Choices = Choices {
        key_mode: Some(KeyMode::Prefixed),
        sessions_drawer: SessionsDrawer::Small,
        sessions_drawer_collapsed: true,
        small_width: Some(40),
        chrome: false,
        drawers_hidden: true,
        bell: false,
        first_run_hint_shown: true,
        tips: [1, 0, 0, 0, 2],
    };

    /// SET-06: a missing file means nothing is saved: every default, no
    /// problem, and nothing written.
    #[test]
    fn set06_a_missing_file_saves_nothing() {
        let home = home();
        let preferences = home.read();
        assert_eq!(preferences.choices(), Choices::default());
        assert_eq!(preferences.problem(), None);
        assert!(!home.layout.monitor_preferences().exists());
    }

    /// SET-06: every choice survives a restart.
    #[test]
    fn set06_every_choice_survives_a_restart() {
        let home = home();
        let mut preferences = home.read();
        for choice in EVERY_CHOICE {
            preferences.choose(choice);
            assert_eq!(preferences.problem(), None);
        }
        assert_eq!(preferences.choices(), CHANGED);
        let again = home.read();
        assert_eq!((again.choices(), again.problem()), (CHANGED, None));
        let mut back = home.read();
        for choice in [
            Choice::KeyMode(KeyMode::Direct),
            Choice::SessionsDrawer(SessionsDrawer::Hidden),
            Choice::Switch(Switch::DrawerCollapsed, false),
            Choice::Number(Number::SmallWidth, 8),
            Choice::Switch(Switch::Chrome, true),
            Choice::Switch(Switch::DrawersHidden, false),
            Choice::Switch(Switch::Bell, true),
            Choice::Switch(Switch::FirstRunHintShown, false),
            Choice::Number(Number::Tip(Tip::AttentionJump), 0),
            Choice::Number(Number::Tip(Tip::VsCodeTitle), 0),
        ] {
            back.choose(choice);
        }
        let expected = Choices {
            key_mode: Some(KeyMode::Direct),
            small_width: Some(8),
            ..Choices::default()
        };
        assert_eq!(home.read().choices(), expected);
    }

    /// SET-06: a new file holds the version and every current value.
    #[test]
    fn set06_a_new_file_holds_every_current_value() {
        let home = home();
        let mut preferences = home.read();
        preferences.choose(Choice::Switch(Switch::Bell, false));
        assert_eq!(
            home.text(),
            "version = 1\nsessions_drawer = \"hidden\"\nsessions_drawer_collapsed = false\nchrome = true\ndrawers_hidden = false\nbell = false\nfirst_run_hint_shown = false\n\
             tip_attention_jump_shown = 0\ntip_name_and_colour_shown = 0\ntip_snapshot_mode_shown = 0\ntip_machine_links_shown = 0\ntip_vscode_title_shown = 0\n"
        );
    }

    /// SET-06: a file that is not TOML, or has no valid version, counts as
    /// missing, with one problem; the next save starts a new file.
    #[test]
    fn set06_a_broken_file_counts_as_missing() {
        for (text, problem) in [
            ("bell = ", "not TOML: "),
            (
                "bell = false",
                "version is missing or not a whole number of at least 1",
            ),
            ("version = 0\nbell = false", "version is missing"),
            ("version = -1\nbell = false", "version is missing"),
            ("version = \"1\"\nbell = false", "version is missing"),
            ("version = 1.0\nbell = false", "version is missing"),
        ] {
            let home = home();
            home.write(text);
            let mut preferences = home.read();
            assert_eq!(preferences.choices(), Choices::default(), "{text}");
            let shown = preferences.problem().unwrap().to_owned();
            assert!(
                shown.starts_with(&format!("Monitor preferences: {problem}")),
                "{text}: {shown}"
            );
            assert!(shown.ends_with("; using defaults"), "{shown}");
            preferences.choose(Choice::Switch(Switch::Chrome, false));
            assert!(home.text().starts_with("version = 1\n"), "{text}");
            assert_eq!(home.read().problem(), None, "{text}");
        }
        let home = home();
        fs::write(home.layout.monitor_preferences(), b"version = 1\n\xff").unwrap();
        let problem = home.read().problem().unwrap().to_owned();
        assert_eq!(
            problem,
            "Monitor preferences: not TOML: invalid UTF-8; using defaults"
        );
    }

    /// SET-06: a field of the wrong type or out of range takes its default
    /// and the others are kept; the first problem is the one shown.
    #[test]
    fn set06_a_bad_field_falls_back_alone() {
        for (field, bad, problem) in [
            (
                "key_mode",
                "\"Direct\"",
                "key_mode must be \"direct\" or \"prefixed\"",
            ),
            (
                "sessions_drawer",
                "\"large\"",
                "sessions_drawer must be \"hidden\" or \"small\"",
            ),
            (
                "sessions_drawer_collapsed",
                "\"yes\"",
                "sessions_drawer_collapsed must be true or false",
            ),
            (
                "small_width",
                "7",
                "small_width must be a whole number from 8 to 65535",
            ),
            (
                "small_width",
                "65536",
                "small_width must be a whole number from 8 to 65535",
            ),
            (
                "small_width",
                "\"20%\"",
                "small_width must be a whole number from 8 to 65535",
            ),
            ("chrome", "1", "chrome must be true or false"),
            (
                "drawers_hidden",
                "\"no\"",
                "drawers_hidden must be true or false",
            ),
            ("bell", "[]", "bell must be true or false"),
            (
                "first_run_hint_shown",
                "{}",
                "first_run_hint_shown must be true or false",
            ),
            (
                "tip_attention_jump_shown",
                "-1",
                "tip_attention_jump_shown must be a whole number from 0 to 65535",
            ),
            (
                "tip_attention_jump_shown",
                "true",
                "tip_attention_jump_shown must be a whole number from 0 to 65535",
            ),
        ] {
            let home = home();
            let others = "version = 1\nkey_mode = \"prefixed\"\nsessions_drawer = \"small\"\nsessions_drawer_collapsed = true\nsmall_width = 40\nchrome = false\ndrawers_hidden = true\nbell = false\nfirst_run_hint_shown = true\ntip_attention_jump_shown = 1\ntip_vscode_title_shown = 2\n";
            let text = others
                .lines()
                .map(|line| match line.split_once(" = ") {
                    Some((name, _)) if name == field => format!("{field} = {bad}"),
                    _ => line.to_owned(),
                })
                .collect::<Vec<_>>()
                .join("\n");
            home.write(&text);
            let preferences = home.read();
            let expected = match field {
                "key_mode" => Choices {
                    key_mode: None,
                    ..CHANGED
                },
                "sessions_drawer" => Choices {
                    sessions_drawer: SessionsDrawer::Hidden,
                    ..CHANGED
                },
                "sessions_drawer_collapsed" => Choices {
                    sessions_drawer_collapsed: false,
                    ..CHANGED
                },
                "small_width" => Choices {
                    small_width: None,
                    ..CHANGED
                },
                "chrome" => Choices {
                    chrome: true,
                    ..CHANGED
                },
                "drawers_hidden" => Choices {
                    drawers_hidden: false,
                    ..CHANGED
                },
                "bell" => Choices {
                    bell: true,
                    ..CHANGED
                },
                "first_run_hint_shown" => Choices {
                    first_run_hint_shown: false,
                    ..CHANGED
                },
                _ => Choices {
                    tips: [0, 0, 0, 0, 2],
                    ..CHANGED
                },
            };
            assert_eq!(preferences.choices(), expected, "{text}");
            assert_eq!(
                preferences.problem(),
                Some(format!("Monitor preferences: {problem}; using defaults").as_str()),
                "{text}"
            );
        }
        let home = home();
        home.write("version = 1\nchrome = 1\nbell = 2\n");
        assert_eq!(
            home.read().problem(),
            Some("Monitor preferences: chrome must be true or false; using defaults")
        );
    }

    /// SET-06: removing `small_width` brings back the setting.
    #[test]
    fn set06_without_small_width_the_setting_decides() {
        let home = home();
        home.write("version = 1\nsmall_width = 30\n");
        assert_eq!(home.read().choices().small_width, Some(30));
        home.write("version = 1\n");
        assert_eq!(home.read().choices().small_width, None);
    }

    /// SET-07: a write changes only its field, keeping comments, layout,
    /// unknown keys and a later release's version.
    #[test]
    fn set07_a_write_keeps_comments_layout_and_unknown_keys() {
        let home = home();
        let text = "# Mine.\nversion = 3   # three\n\n[later]\nx = 1\n";
        let edited = "# Mine.\nversion = 3   # three\nbell   =   true # ring\nfuture = \"kept\"\n\n[later]\nx = 1\n";
        home.write(edited);
        let mut preferences = home.read();
        preferences.choose(Choice::Switch(Switch::Bell, false));
        assert_eq!(
            home.text(),
            "# Mine.\nversion = 3   # three\nbell   =   false # ring\nfuture = \"kept\"\n\n[later]\nx = 1\n"
        );
        home.write(text);
        home.read().choose(Choice::Switch(Switch::Chrome, false));
        assert_eq!(
            home.text(),
            "# Mine.\nversion = 3   # three\nchrome = false\n\n[later]\nx = 1\n"
        );
    }

    /// A later release's file: a higher version, fields and a table this
    /// release does not know, and a value it does not know in a field it
    /// does; `<>` is where a write adds `bell`.
    const LATER: &str = "# Mine.\nversion = 9 # nine\nsessions_drawer = 'floating' # later\n\ttips.seen = [ 'x',\n  'y' ]\nchrome   =   false # off\ntips.next = 1\n<>\n[later]\nbell = 'another'\nz.b = 1\na = 2\nz.a = 1\n";

    /// `text` with LF or CRLF endings, with and without a byte order mark
    /// and a final newline.
    fn shapes(text: &str) -> Vec<String> {
        let mut shapes = Vec::new();
        for ending in ["\n", "\r\n"] {
            for mark in ["", "\u{feff}"] {
                let whole = format!("{mark}{}", text.replace('\n', ending));
                shapes.push(whole.trim_end().to_owned());
                shapes.push(whole);
            }
        }
        shapes
    }

    /// SET-07: a later release's file loads, and its version, unknown
    /// fields and unknown value survive a write of another field, byte for
    /// byte outside the line that changed.
    #[test]
    fn set07_a_later_releases_file_survives_a_write_byte_for_byte() {
        let before = shapes(&LATER.replace("<>", ""));
        let off = shapes(&LATER.replace("<>", "").replace("=   false", "=   true"));
        let added = shapes(&LATER.replace("<>", "bell = false\n"));
        for (at, text) in before.iter().enumerate() {
            let home = home();
            home.write(text);
            let mut preferences = home.read();
            let loaded = Choices {
                chrome: false,
                ..Choices::default()
            };
            assert_eq!(preferences.choices(), loaded, "{text:?}");
            assert_eq!(
                preferences.problem(),
                Some(
                    "Monitor preferences: sessions_drawer must be \"hidden\" or \"small\"; using defaults"
                )
            );
            preferences.choose(Choice::Switch(Switch::Chrome, true));
            assert_eq!(preferences.problem(), None);
            assert_eq!(home.text(), off[at]);
            home.write(text);
            home.read().choose(Choice::Switch(Switch::Bell, false));
            assert_eq!(home.text(), added[at]);
        }
    }

    /// The names in the climon2 home beside the preferences file, sorted.
    fn beside(home: &Home) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(home.layout.root())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .filter(|name| name != MONITOR_PREFERENCES)
            .collect();
        names.sort();
        names
    }

    /// SET-06: a file that counts as missing is kept as a backup before a
    /// save replaces it, and a later backup never overwrites an earlier
    /// one. Starting the monitor makes none.
    #[test]
    fn set06_a_file_that_counts_as_missing_is_kept_as_a_backup() {
        let home = home();
        let broken: [&[u8]; 3] = [b"bell = ", b"bell = false\n", b"version = 1\n\xff"];
        for bytes in broken {
            fs::write(home.layout.monitor_preferences(), bytes).unwrap();
            let backups = beside(&home);
            let mut preferences = home.read();
            assert_eq!(beside(&home), backups);
            preferences.choose(Choice::Switch(Switch::Chrome, false));
            assert_eq!(preferences.problem(), None);
            preferences.choose(Choice::Switch(Switch::Chrome, true));
            assert_eq!(home.read().problem(), None);
        }
        let names = [1, 2, 3].map(|number| format!("{MONITOR_PREFERENCES}.{number}.bak"));
        assert_eq!(beside(&home), names);
        for (name, bytes) in names.iter().zip(broken) {
            assert_eq!(fs::read(home.layout.root().join(name)).unwrap(), bytes);
        }
    }

    /// What every save says once the file could not be read at start-up.
    const NOT_SAVED: &str = "Could not save preferences: monitor-preferences.toml could not be read when the monitor started";

    /// SET-06 (#1259): a file that is there but cannot be read does not
    /// count as missing. The run uses the defaults and says so, and no save
    /// of it touches the file, even once it can be read again; each choice
    /// holds for the run. The next start reads the file as it was.
    #[test]
    fn set06_a_file_that_cannot_be_read_is_never_replaced() {
        let home = home();
        let theirs = "version = 9 # mine\nlater = 1\nbell = false\n";
        home.write(theirs);
        let Some(unreadable) = make_unreadable(&home.layout.monitor_preferences()) else {
            return;
        };
        let mut preferences = home.read();
        assert_eq!(preferences.choices(), Choices::default());
        let problem = preferences.problem().unwrap().to_owned();
        assert!(
            problem.starts_with("Monitor preferences: cannot read monitor-preferences.toml: ")
                && problem.ends_with("; using defaults"),
            "{problem}"
        );
        preferences.choose(Choice::Switch(Switch::Chrome, false));
        assert_eq!(preferences.problem(), Some(NOT_SAVED));
        drop(unreadable);
        preferences.choose(Choice::Number(Number::SmallWidth, 40));
        assert_eq!(preferences.problem(), Some(NOT_SAVED));
        let chosen = Choices {
            chrome: false,
            small_width: Some(40),
            ..Choices::default()
        };
        assert_eq!(preferences.choices(), chosen);
        assert_eq!(home.text(), theirs);
        assert_eq!(beside(&home), Vec::<String>::new());
        let again = home.read();
        assert_eq!((again.choices().bell, again.problem()), (false, None));
    }

    /// SET-06 (#1259): a file that was read at start-up but cannot be when a
    /// choice is saved is not replaced: that save fails, and the next one
    /// that can read it changes only its own field.
    #[test]
    fn set06_a_file_a_save_cannot_read_is_not_replaced() {
        let home = home();
        home.write("version = 9 # mine\nlater = 1\n");
        let mut preferences = home.read();
        let Some(unreadable) = make_unreadable(&home.layout.monitor_preferences()) else {
            return;
        };
        preferences.choose(Choice::Switch(Switch::Chrome, false));
        let problem = preferences.problem().unwrap().to_owned();
        let why = "Could not save preferences: cannot read monitor-preferences.toml: ";
        assert!(problem.starts_with(why), "{problem}");
        assert!(!preferences.choices().chrome);
        drop(unreadable);
        assert_eq!(home.text(), "version = 9 # mine\nlater = 1\n");
        assert_eq!(beside(&home), Vec::<String>::new());
        preferences.choose(Choice::Switch(Switch::Bell, false));
        assert_eq!(preferences.problem(), None);
        assert_eq!(home.text(), "version = 9 # mine\nlater = 1\nbell = false\n");
    }

    /// SET-06: a file from before a field existed loads with that field's
    /// default, and nothing to say.
    #[test]
    fn set06_an_older_file_takes_the_defaults_of_newer_fields() {
        for choice in EVERY_CHOICE {
            let home = home();
            home.write(&format!(
                "version = 1\n{} = {}\n",
                choice.field(),
                choice.value()
            ));
            let preferences = home.read();
            let expected = Choices::default().with(choice);
            assert_eq!(
                (preferences.choices(), preferences.problem()),
                (expected, None)
            );
        }
    }

    /// `choices` as each field's name and value; `None` where the file holds
    /// none. Naming every member, it does not compile until a new one is
    /// given its field here.
    fn flat(choices: Choices) -> Vec<(&'static str, Option<String>)> {
        let Choices {
            key_mode,
            sessions_drawer,
            sessions_drawer_collapsed,
            small_width,
            chrome,
            drawers_hidden,
            bell,
            first_run_hint_shown,
            tips,
        } = choices;
        let value = |choice: Choice| choice.value().to_string();
        let shown = |(tip, shown): (Tip, u16)| (tip.field(), Some(shown.to_string()));
        let tips = Tip::all().zip(tips).map(shown);
        let mut flat = vec![
            (
                "key_mode",
                key_mode.map(|mode| value(Choice::KeyMode(mode))),
            ),
            (
                "sessions_drawer",
                Some(value(Choice::SessionsDrawer(sessions_drawer))),
            ),
            (
                "sessions_drawer_collapsed",
                Some(sessions_drawer_collapsed.to_string()),
            ),
            (
                "small_width",
                small_width.map(|cells| value(Choice::Number(Number::SmallWidth, cells))),
            ),
            ("chrome", Some(chrome.to_string())),
            ("drawers_hidden", Some(drawers_hidden.to_string())),
            ("bell", Some(bell.to_string())),
            (
                "first_run_hint_shown",
                Some(first_run_hint_shown.to_string()),
            ),
        ];
        flat.extend(tips);
        flat
    }

    /// #974: the fields the reader fills and their defaults are the
    /// registry's, no more and no fewer.
    #[test]
    fn the_readers_fields_and_defaults_are_the_registrys() {
        let listed: Vec<_> = preferences::fields()
            .iter()
            .map(|field| {
                let default = match field.default {
                    FieldDefault::Text(text) => Some(format!("\"{text}\"")),
                    FieldDefault::Boolean(on) => Some(on.to_string()),
                    FieldDefault::Integer(number) => Some(number.to_string()),
                    FieldDefault::Setting(_) => None,
                };
                (field.name, default)
            })
            .collect();
        assert_eq!(flat(Choices::default()), listed);
    }

    /// Values of `kind`, as TOML: every one, or a range's ends.
    fn values(kind: Kind) -> Vec<String> {
        match kind {
            Kind::Choice(names) => names.iter().map(|name| format!("\"{name}\"")).collect(),
            Kind::Integer { min, max } => vec![min.to_string(), max.to_string()],
            Kind::Boolean => vec!["true".to_owned(), "false".to_owned()],
        }
    }

    /// #974: the reader takes every value the registry allows a field, for
    /// that field alone, and the writer writes it back the same.
    #[test]
    fn every_value_the_registry_allows_is_read_and_written() {
        for field in preferences::fields() {
            for value in values(field.kind) {
                let home = home();
                let line = format!("{} = {value}\n", field.name);
                home.write(&format!("version = 1\n{line}"));
                let preferences = home.read();
                assert_eq!(preferences.problem(), None, "{line}");
                let mut expected = flat(Choices::default());
                let at = expected.iter_mut().find(|(name, _)| *name == field.name);
                at.unwrap().1 = Some(value);
                assert_eq!(flat(preferences.choices()), expected, "{line}");
                assert!(fresh(preferences.choices()).contains(&line), "{line}");
            }
        }
    }

    /// #974: the strings the reader takes are the registry's, no more.
    #[test]
    fn the_readers_strings_are_the_registrys() {
        let listed = preferences::fields().iter().flat_map(|field| {
            let names = match field.kind {
                Kind::Choice(names) => names,
                Kind::Integer { .. } | Kind::Boolean => &[],
            };
            names.iter().map(|name| (field.name, *name))
        });
        let read = TEXTS.iter().map(|(field, text, _)| (*field, *text));
        assert_eq!(read.collect::<Vec<_>>(), listed.collect::<Vec<_>>());
    }

    /// One value of each TOML type.
    const EVERY_TOML_TYPE: [&str; 10] = [
        "\"loud\"",
        "9223372036854775807",
        "1.5",
        "false",
        "1979-05-27T07:32:00Z",
        "1979-05-27T07:32:00",
        "1979-05-27",
        "07:32:00",
        "[1, \"a\"]",
        "{ a = 1 }",
    ];

    /// SET-06: a field the registry does not list as live is ignored with
    /// no problem whatever it holds: a later release's, as the first here,
    /// and one climon2 retired, as each of today's would be then.
    #[test]
    fn set06_an_unknown_or_retired_field_is_ignored() {
        let retired = preferences::retired().iter().map(|field| field.name);
        let names = preferences::fields().iter().map(|field| field.name);
        for gone in ["later"].into_iter().chain(names).chain(retired) {
            let live: Vec<Field> = preferences::fields()
                .iter()
                .filter(|field| field.name != gone)
                .copied()
                .collect();
            for value in EVERY_TOML_TYPE {
                let home = home();
                home.write(&format!("version = 1\n{gone} = {value}\n"));
                let path = home.layout.monitor_preferences();
                let saved = saved::open(path, &mut Patience::default()).found;
                let read = read(&saved.unwrap().unwrap(), &live);
                assert_eq!(read, (Choices::default(), None), "{gone} = {value}");
            }
        }
    }

    /// TST-10 (Monitor supplement, #2082): counting a tip keeps the count of
    /// a tip this release does not know, and the others', byte for byte.
    #[test]
    fn tst_10_a_count_changes_alone_and_an_unknown_tips_is_kept() {
        let home = home();
        home.write("version = 1\ntip_later_shown = 1 # new\ntip_snapshot_mode_shown = 1\n");
        home.read()
            .choose(Choice::Number(Number::Tip(Tip::SnapshotMode), 2));
        assert_eq!(
            home.text(),
            "version = 1\ntip_later_shown = 1 # new\ntip_snapshot_mode_shown = 2\n"
        );
        assert_eq!(home.read().choices().tips, [0, 0, 2, 0, 0]);
    }

    /// SET-07: a choice written as a table, which no release does, is
    /// replaced by the choice; what else the file holds stays.
    #[test]
    fn set07_a_choice_written_as_a_table_is_replaced() {
        for table in ["[bell]\nx = 1\n", "[[bell]]\nx = 1\n", "[bell.x]\ny = 1\n"] {
            let home = home();
            home.write(&format!("version = 2 # two\n\n{table}\n[later]\nx = 1\n"));
            let mut preferences = home.read();
            preferences.choose(Choice::Switch(Switch::Bell, false));
            assert_eq!(preferences.problem(), None);
            assert_eq!(
                home.text(),
                "version = 2 # two\nbell = false\n\n[later]\nx = 1\n"
            );
        }
    }

    /// SET-07: two monitors on one home each change only their own field,
    /// and a running monitor does not pick up the other's choice.
    #[test]
    fn set07_two_monitors_keep_each_others_choices() {
        let home = home();
        let mut first = home.read();
        let mut second = home.read();
        first.choose(Choice::Switch(Switch::Bell, false));
        second.choose(Choice::Switch(Switch::Chrome, false));
        assert!(first.choices().chrome);
        let saved = home.read().choices();
        assert_eq!((saved.bell, saved.chrome), (false, false));
    }

    /// SET-07: the file is user-only, as `user_only` checks the saved file
    /// at its path, and replaced by rename, leaving no temporary file; a
    /// failed write keeps the choice for the run with its notice. Each
    /// platform's tests run it (`preferences.<os>.tests.rs`).
    pub(super) fn set07_files_are_private_and_a_failed_write_keeps_the_choice(
        user_only: impl FnOnce(&Path),
    ) {
        let home = home();
        let mut preferences = home.read();
        preferences.choose(Choice::Switch(Switch::Bell, false));
        user_only(&home.layout.monitor_preferences());
        let names: Vec<_> = fs::read_dir(home.layout.root())
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(names, [OsString::from(MONITOR_PREFERENCES)]);
        let missing = HomeLayout::at(&home.layout.root().join("gone")).unwrap();
        let mut unwritable = Preferences::read(&missing, &mut Patience::default());
        unwritable.choose(Choice::Switch(Switch::Bell, false));
        assert!(!unwritable.choices().bell);
        let problem = unwritable.problem().unwrap();
        assert!(
            problem.starts_with("Could not save preferences: "),
            "{problem}"
        );
        unwritable.choose(Choice::Switch(Switch::Chrome, false));
        assert_eq!(
            (unwritable.choices().bell, unwritable.choices().chrome),
            (false, false)
        );
    }

    /// SET-06 (#1259): a folder at the file's name cannot be read either:
    /// the defaults, the reason, and no save that touches it.
    #[test]
    fn set06_a_folder_in_place_of_the_file_is_left_alone() {
        let home = home();
        fs::create_dir(home.layout.monitor_preferences()).unwrap();
        let mut preferences = home.read();
        assert_eq!(preferences.choices(), Choices::default());
        let problem = preferences.problem().unwrap();
        assert!(
            problem.starts_with("Monitor preferences: cannot read monitor-preferences.toml: "),
            "{problem}"
        );
        preferences.choose(Choice::Switch(Switch::Chrome, false));
        assert_eq!(preferences.problem(), Some(NOT_SAVED));
        assert!(home.layout.monitor_preferences().is_dir());
        assert_eq!(beside(&home), Vec::<String>::new());
    }

    /// Leftovers of interrupted saves by ended processes, and this
    /// process's own, are removed; those of running processes, which may
    /// still be saving, and other files stay. `running` is a process that
    /// runs as long as the test does; each platform's tests name one
    /// (`preferences.<os>.tests.rs`).
    pub(super) fn interrupted_saves_are_cleaned_up(running: u32) {
        let home = home();
        let root = home.layout.root();
        let ended = root.join(format!("{MONITOR_PREFERENCES}.{}.tmp", i32::MAX));
        let own = root.join(format!("{MONITOR_PREFERENCES}.{}.tmp", std::process::id()));
        let other = root.join(format!("{MONITOR_PREFERENCES}.saved.tmp"));
        let saving = root.join(format!("{MONITOR_PREFERENCES}.{running}.tmp"));
        for path in [&ended, &own, &other, &saving] {
            fs::write(path, "x").unwrap();
        }
        home.read().choose(Choice::Switch(Switch::Bell, false));
        assert!(!ended.exists() && !own.exists());
        assert!(other.exists() && saving.exists());
    }
}
