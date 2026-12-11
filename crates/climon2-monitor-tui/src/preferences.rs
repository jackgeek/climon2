//! The preferences file, `<climon2 home>/monitor-preferences.toml`
//! (docs/for-humans/behaviour/monitor/saved-files.md, #849): the choices
//! the monitor remembers between runs. It is read once, at start-up; a
//! missing file means nothing is saved, and a broken file or field falls
//! back to its default with one problem to show. A choice is written only
//! when it changes: the file is read again, only that field changes, keeping
//! comments, layout and anything this release does not know, and a private
//! temporary file is renamed over it, so two monitors on one home keep each
//! other's other choices.
use climon2_core::{
    config::tui::KeyMode,
    layout::{HomeLayout, MONITOR_PREFERENCES},
};
use climon2_platform::{private, process};
use std::{
    ffi::{OsStr, OsString},
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};
use toml_edit::{DocumentMut, Item, Table, Value};

/// The version this release writes.
const VERSION: i64 = 1;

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
    Chrome,
    DrawersHidden,
    Bell,
    FirstRunHintShown,
}

const SWITCHES: [(&str, Switch); 4] = [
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
    /// The small sessions drawer's width in cells, 8 to 65535.
    SmallWidth(u16),
    Switch(Switch, bool),
}

/// Every choice as this monitor knows it; `None` where the file holds none
/// and a setting decides.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Choices {
    pub(crate) key_mode: Option<KeyMode>,
    pub(crate) sessions_drawer: SessionsDrawer,
    pub(crate) small_width: Option<u16>,
    pub(crate) chrome: bool,
    pub(crate) drawers_hidden: bool,
    pub(crate) bell: bool,
    pub(crate) first_run_hint_shown: bool,
}

impl Default for Choices {
    fn default() -> Self {
        Self {
            key_mode: None,
            sessions_drawer: SessionsDrawer::Hidden,
            small_width: None,
            chrome: true,
            drawers_hidden: false,
            bell: true,
            first_run_hint_shown: false,
        }
    }
}

impl Choices {
    fn with(mut self, choice: Choice) -> Self {
        match choice {
            Choice::KeyMode(mode) => self.key_mode = Some(mode),
            Choice::SessionsDrawer(drawer) => self.sessions_drawer = drawer,
            Choice::SmallWidth(cells) => self.small_width = Some(cells),
            Choice::Switch(switch, on) => *self.switch(switch) = on,
        }
        self
    }

    fn switch(&mut self, switch: Switch) -> &mut bool {
        match switch {
            Switch::Chrome => &mut self.chrome,
            Switch::DrawersHidden => &mut self.drawers_hidden,
            Switch::Bell => &mut self.bell,
            Switch::FirstRunHintShown => &mut self.first_run_hint_shown,
        }
    }

    /// Every choice this monitor knows, for a new file.
    fn all(self) -> Vec<Choice> {
        let mut all = vec![
            Choice::SessionsDrawer(self.sessions_drawer),
            Choice::Switch(Switch::Chrome, self.chrome),
            Choice::Switch(Switch::DrawersHidden, self.drawers_hidden),
            Choice::Switch(Switch::Bell, self.bell),
            Choice::Switch(Switch::FirstRunHintShown, self.first_run_hint_shown),
        ];
        all.extend(self.key_mode.map(Choice::KeyMode));
        all.extend(self.small_width.map(Choice::SmallWidth));
        all
    }
}

const KEY_MODES: [(&str, KeyMode); 2] =
    [("direct", KeyMode::Direct), ("prefixed", KeyMode::Prefixed)];
const DRAWERS: [(&str, SessionsDrawer); 2] = [
    ("hidden", SessionsDrawer::Hidden),
    ("small", SessionsDrawer::Small),
];

/// The least width of the small sessions drawer, in cells.
const LEAST_WIDTH: i64 = 8;

impl Choice {
    fn field(self) -> &'static str {
        match self {
            Self::KeyMode(_) => "key_mode",
            Self::SessionsDrawer(_) => "sessions_drawer",
            Self::SmallWidth(_) => "small_width",
            Self::Switch(switch, _) => named(&SWITCHES, switch),
        }
    }

    fn value(self) -> Value {
        match self {
            Self::KeyMode(mode) => named(&KEY_MODES, mode).into(),
            Self::SessionsDrawer(drawer) => named(&DRAWERS, drawer).into(),
            Self::SmallWidth(cells) => i64::from(cells).into(),
            Self::Switch(_, on) => on.into(),
        }
    }
}

fn named<T: PartialEq>(names: &[(&'static str, T)], value: T) -> &'static str {
    names
        .iter()
        .find_map(|(name, named)| (*named == value).then_some(*name))
        .unwrap_or_default()
}

fn choice<T: Copy>(names: &[(&str, T)], value: &Value) -> Option<T> {
    let text = value.as_str()?;
    names
        .iter()
        .find_map(|(name, chosen)| (*name == text).then_some(*chosen))
}

/// The preferences file and what it saves.
pub(crate) struct Preferences {
    path: PathBuf,
    choices: Choices,
    problem: Option<String>,
}

impl Preferences {
    pub(crate) fn read(home: &HomeLayout) -> Self {
        let path = home.monitor_preferences();
        let (choices, problem) = match saved(&path) {
            Ok(None) => (Choices::default(), None),
            Ok(Some(document)) => read(&document),
            Err(problem) => (Choices::default(), Some(problem)),
        };
        Self {
            path,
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

    /// Makes `choice`, which holds for the rest of the run whether or not
    /// it is saved; a failed save becomes the problem.
    pub(crate) fn choose(&mut self, choice: Choice) {
        self.choices = self.choices.with(choice);
        match save(&self.path, choice, self.choices) {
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

/// The file as a TOML document with a valid version; `None` when there is
/// no file.
fn saved(path: &Path) -> Result<Option<DocumentMut>, String> {
    match fs::read(path) {
        Ok(bytes) => document(&bytes).map(Some),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("cannot read {MONITOR_PREFERENCES}: {error}")),
    }
}

/// `bytes` as a preferences document, if they are TOML with a whole-number
/// `version` of at least 1.
fn document(bytes: &[u8]) -> Result<DocumentMut, String> {
    let text = std::str::from_utf8(bytes).map_err(|_| "not TOML: invalid UTF-8".to_owned())?;
    let document = text
        .parse::<DocumentMut>()
        .map_err(|error| format!("not TOML: {}", error.message().trim_end()))?;
    let version = document.get("version").and_then(Item::as_integer);
    match version {
        Some(version) if version >= 1 => Ok(document),
        _ => Err("version is missing or not a whole number of at least 1".to_owned()),
    }
}

/// A preference's name, what it must be, and how its value reads.
type Field = (
    &'static str,
    &'static str,
    Box<dyn Fn(&Value) -> Option<Choice>>,
);

/// Every preference this release knows, in the order a new file lists them.
fn fields() -> Vec<Field> {
    let mut fields: Vec<Field> = vec![
        (
            "key_mode",
            "\"direct\" or \"prefixed\"",
            Box::new(|value| choice(&KEY_MODES, value).map(Choice::KeyMode)),
        ),
        (
            "sessions_drawer",
            "\"hidden\" or \"small\"",
            Box::new(|value| choice(&DRAWERS, value).map(Choice::SessionsDrawer)),
        ),
        (
            "small_width",
            "a whole number from 8 to 65535",
            Box::new(small_width),
        ),
    ];
    fields.extend(SWITCHES.map(|(field, switch)| -> Field {
        let parse = move |value: &Value| value.as_bool().map(|on| Choice::Switch(switch, on));
        (field, "true or false", Box::new(parse))
    }));
    fields
}

fn small_width(value: &Value) -> Option<Choice> {
    let cells = value.as_integer().filter(|cells| *cells >= LEAST_WIDTH)?;
    u16::try_from(cells).ok().map(Choice::SmallWidth)
}

/// Each field `document` holds, its default where it is wrong, with the
/// first wrong field's problem.
fn read(document: &DocumentMut) -> (Choices, Option<String>) {
    let mut choices = Choices::default();
    let mut problem = None;
    for (field, expected, parse) in fields() {
        let Some(item) = document.get(field) else {
            continue;
        };
        match item.as_value().and_then(&*parse) {
            Some(read) => choices = choices.with(read),
            None => {
                problem.get_or_insert_with(|| format!("{field} must be {expected}"));
            }
        }
    }
    (choices, problem)
}

/// The file with `choice` changed in it, or a new file with every one of
/// `choices` when it is missing or broken.
fn changed(path: &Path, choice: Choice, choices: Choices) -> DocumentMut {
    let Ok(Some(mut document)) = saved(path) else {
        let mut document = DocumentMut::new();
        document.insert("version", toml_edit::value(VERSION));
        for choice in choices.all() {
            set(document.as_table_mut(), choice);
        }
        return document;
    };
    replace(document.as_table_mut(), "version", VERSION.into());
    set(document.as_table_mut(), choice);
    document
}

fn set(table: &mut Table, choice: Choice) {
    replace(table, choice.field(), choice.value());
}

/// Puts `value` at `field`, keeping the comments around the old value.
fn replace(table: &mut Table, field: &str, mut value: Value) {
    match table.get_mut(field).and_then(Item::as_value_mut) {
        Some(old) => {
            *value.decor_mut() = old.decor().clone();
            *old = value;
        }
        None => {
            table.insert(field, Item::Value(value));
        }
    }
}

/// Writes the file with `choice` changed to a private temporary file beside
/// `path`, then renames it over `path`, so the file is never seen half
/// written. What interrupted saves left there is removed first, and a
/// failed save removes what it wrote.
fn save(path: &Path, choice: Choice, choices: Choices) -> io::Result<()> {
    remove_leftovers(path);
    let document = changed(path, choice, choices);
    let temporary = temporary(path);
    let saved = write_private(&temporary, document.to_string().as_bytes())
        .and_then(|()| fs::rename(&temporary, path));
    if saved.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    saved
}

/// This process's temporary file for `path`, so two monitors saving in one
/// home never write the same one.
fn temporary(path: &Path) -> PathBuf {
    let mut name = OsString::from(path);
    name.push(format!(".{}.tmp", std::process::id()));
    PathBuf::from(name)
}

/// Removes the temporary files that saves interrupted before their rename
/// left beside `path`: those of processes no longer running, and this
/// process's own, which only an earlier process with its pid can have left.
/// Those of running processes may still be saving, so they stay.
fn remove_leftovers(path: &Path) {
    let Some(entries) = path.parent().and_then(|home| fs::read_dir(home).ok()) else {
        return;
    };
    for entry in entries.flatten() {
        let leftover = temporary_pid(&entry.file_name())
            .is_some_and(|pid| pid == std::process::id() || ended(pid));
        if leftover {
            let _ = fs::remove_file(entry.path());
        }
    }
}

/// The pid in `name`, if it names a temporary file of the preferences file.
fn temporary_pid(name: &OsStr) -> Option<u32> {
    name.to_str()?
        .strip_prefix(MONITOR_PREFERENCES)?
        .strip_prefix('.')?
        .strip_suffix(".tmp")?
        .parse()
        .ok()
}

/// Whether no process runs as `pid` any more. A failed check, as for another
/// user's process, is no evidence that it ended.
fn ended(pid: u32) -> bool {
    matches!(process::start_time(pid), Ok(None))
}

/// A new private file: on Unix readable and writable by its owner alone
/// whatever the umask, on Windows with the private descriptor; an existing
/// file or link at `path` is refused.
fn write_private(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = private::create_private_file(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

#[cfg(test)]
mod tests {
    use super::*;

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
            Preferences::read(&self.layout)
        }
    }

    const EVERY_CHOICE: [Choice; 7] = [
        Choice::KeyMode(KeyMode::Prefixed),
        Choice::SessionsDrawer(SessionsDrawer::Small),
        Choice::SmallWidth(40),
        Choice::Switch(Switch::Chrome, false),
        Choice::Switch(Switch::DrawersHidden, true),
        Choice::Switch(Switch::Bell, false),
        Choice::Switch(Switch::FirstRunHintShown, true),
    ];

    const CHANGED: Choices = Choices {
        key_mode: Some(KeyMode::Prefixed),
        sessions_drawer: SessionsDrawer::Small,
        small_width: Some(40),
        chrome: false,
        drawers_hidden: true,
        bell: false,
        first_run_hint_shown: true,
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
            Choice::SmallWidth(8),
            Choice::Switch(Switch::Chrome, true),
            Choice::Switch(Switch::DrawersHidden, false),
            Choice::Switch(Switch::Bell, true),
            Choice::Switch(Switch::FirstRunHintShown, false),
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
            "version = 1\nsessions_drawer = \"hidden\"\nchrome = true\ndrawers_hidden = false\nbell = false\nfirst_run_hint_shown = false\n"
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
        ] {
            let home = home();
            let others = "version = 1\nkey_mode = \"prefixed\"\nsessions_drawer = \"small\"\nsmall_width = 40\nchrome = false\ndrawers_hidden = true\nbell = false\nfirst_run_hint_shown = true\n";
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
                _ => Choices {
                    first_run_hint_shown: false,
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

    /// Later versions only add fields: any version is read and unknown
    /// fields ignored.
    #[test]
    fn a_later_version_is_read() {
        let home = home();
        home.write("version = 7\nbell = false\nfuture = { x = 1 }\n");
        let preferences = home.read();
        assert_eq!(
            (preferences.choices().bell, preferences.problem()),
            (false, None)
        );
    }

    /// SET-07: a write changes only its field, keeping comments, layout and
    /// unknown keys, and makes the version this release's.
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
            "# Mine.\nversion = 1   # three\nbell   =   false # ring\nfuture = \"kept\"\n\n[later]\nx = 1\n"
        );
        home.write(text);
        home.read().choose(Choice::Switch(Switch::Chrome, false));
        assert_eq!(
            home.text(),
            "# Mine.\nversion = 1   # three\nchrome = false\n\n[later]\nx = 1\n"
        );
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

    /// SET-07: the file is user-only and replaced by rename, leaving no
    /// temporary file; a failed write keeps the choice for the run with its
    /// notice.
    #[test]
    fn set07_files_are_private_and_a_failed_write_keeps_the_choice() {
        let home = home();
        let mut preferences = home.read();
        preferences.choose(Choice::Switch(Switch::Bell, false));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(home.layout.monitor_preferences())
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        let names: Vec<_> = fs::read_dir(home.layout.root())
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(names, [OsString::from(MONITOR_PREFERENCES)]);
        let missing = HomeLayout::at(&home.layout.root().join("gone")).unwrap();
        let mut unwritable = Preferences::read(&missing);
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

    /// An unreadable file counts as missing, with its reason.
    #[test]
    fn an_unreadable_file_counts_as_missing() {
        let home = home();
        fs::create_dir(home.layout.monitor_preferences()).unwrap();
        let preferences = home.read();
        assert_eq!(preferences.choices(), Choices::default());
        let problem = preferences.problem().unwrap();
        assert!(
            problem.starts_with("Monitor preferences: cannot read monitor-preferences.toml: "),
            "{problem}"
        );
    }

    /// Leftovers of interrupted saves by ended processes, and this
    /// process's own, are removed; those of running processes, which may
    /// still be saving, and other files stay.
    #[test]
    fn interrupted_saves_are_cleaned_up() {
        let home = home();
        let root = home.layout.root();
        let ended = root.join(format!("{MONITOR_PREFERENCES}.{}.tmp", i32::MAX));
        let own = root.join(format!("{MONITOR_PREFERENCES}.{}.tmp", std::process::id()));
        let other = root.join(format!("{MONITOR_PREFERENCES}.saved.tmp"));
        // The test runner's parent, which runs as long as this test does;
        // on Windows the System process, which always runs.
        #[cfg(unix)]
        let running = std::os::unix::process::parent_id();
        #[cfg(not(unix))]
        let running = 4;
        let saving = root.join(format!("{MONITOR_PREFERENCES}.{running}.tmp"));
        for path in [&ended, &own, &other, &saving] {
            fs::write(path, "x").unwrap();
        }
        home.read().choose(Choice::Switch(Switch::Bell, false));
        assert!(!ended.exists() && !own.exists());
        assert!(other.exists() && saving.exists());
    }
}
