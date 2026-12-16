//! The saved key bindings file, `<climon2 home>/keybindings.toml`, and the
//! changes the key bindings screen makes to it (#853;
//! docs/for-humans/behaviour/monitor/saved-files.md, "The saved key
//! bindings file"; docs/for-humans/behaviour/monitor/keys.md, "Key
//! bindings screen"). It is read once, at start-up: an entry that is not
//! a bindable key or a list of up to two (#959), that names
//! `session.take_control`, or that shares a key with another entry is
//! ignored, with one problem to show, and a saved key that is the prefix
//! is dropped. A change is written at once: the file is read again, only
//! the entries that changed change, keeping comments, layout and anything
//! this release does not know, and a private temporary file is renamed
//! over it.
use super::{Command, Key, Keymap, LibraryCommand, keymap::clash};
use crate::saved;
use climon2_core::{
    config::tui::KeySettings,
    keys::{Code, ControlKey, KeyError, TakeControlKey},
    layout::{HomeLayout, KEYBINDINGS},
};
use std::{
    fmt, fs, io,
    path::{Path, PathBuf},
};
use toml_edit::{Array, DocumentMut, Item, Table, Value};

/// The version this release writes.
const VERSION: i64 = 1;
const TAKE: Command = Command::Library(LibraryCommand::TakeControl);
const BINDINGS: &str = "bindings";

/// Each saved entry: a command and exactly its keys.
type Entries = Vec<(Command, Vec<Key>)>;

/// Every command's keys, from the defaults, the settings and the saved
/// key bindings file, and that file.
pub struct Bindings {
    path: PathBuf,
    prefix: ControlKey,
    take_control: TakeControlKey,
    settings: KeySettings,
    saved: Entries,
    keymap: Keymap,
}

impl Bindings {
    /// The keys with the escape `prefix`, the take-control key and the
    /// `tui.keys` setting, with `home`'s saved key bindings over them, and
    /// the notice for the file's first problem, if it has one.
    pub fn load(
        home: &HomeLayout,
        prefix: ControlKey,
        take_control: TakeControlKey,
        settings: &KeySettings,
    ) -> (Self, Option<String>) {
        let path = home.keybindings();
        let (saved, problem) = match document(&path) {
            Ok(None) => (Vec::new(), None),
            Ok(Some(document)) => entries(&document, Key::from(prefix)),
            Err(problem) => (Vec::new(), Some(format!("{problem}; using defaults"))),
        };
        let keymap = Keymap::with_saved(prefix, take_control, settings, &saved);
        let bindings = Self {
            path,
            prefix,
            take_control,
            settings: settings.clone(),
            saved,
            keymap,
        };
        let notice = problem.map(|problem| format!("Saved key bindings: {problem}"));
        (bindings, notice)
    }

    pub fn keymap(&self) -> &Keymap {
        &self.keymap
    }

    /// What capturing `key` for `command` would do on a host whose keys
    /// are `enhanced` (the kitty keyboard protocol) or legacy: the key to
    /// bind, with its notes and the command it would take it from, or why
    /// it cannot be bound. `None` is a key the host sent that the binding
    /// vocabulary cannot name, such as an F-key.
    pub fn check(
        &self,
        command: Command,
        key: Option<Key>,
        enhanced: bool,
    ) -> Result<Capture, Refusal> {
        let key = self.allowed(command, key)?;
        let taken = self.keymap.holder(command, key).map(|from| Taken {
            from,
            last: self.keymap.keys(from).len() == 1,
        });
        Ok(Capture {
            key,
            notes: notes(key, enhanced),
            taken,
        })
    }

    /// `key`, if `command` may have it.
    fn allowed(&self, command: Command, key: Option<Key>) -> Result<Key, Refusal> {
        if command == TAKE {
            return Err(Refusal::TakeControl);
        }
        let key = key.ok_or(Refusal::Outside)?;
        if key == self.keymap.prefix() {
            return Err(Refusal::Prefix);
        }
        key.checked().map_err(refusal)
    }

    /// Gives `command` the key `key`, which [`Bindings::check`] allowed,
    /// beside its key, or in place of its second; any command that may not
    /// share it loses it. The change holds for the run whether or not it
    /// is saved.
    pub fn bind(&mut self, command: Command, key: Key) -> io::Result<()> {
        let mut keys = self.held(command);
        if keys.contains(&key) {
            return Ok(());
        }
        keys.truncate(1);
        keys.push(key);
        let mut changed = vec![command];
        changed.extend(self.steal(command, key));
        self.set(command, Some(keys));
        self.write(&changed)
    }

    /// Takes `key` from every other saved entry that may not share it with
    /// `command`: the commands whose entries changed.
    fn steal(&mut self, command: Command, key: Key) -> Vec<Command> {
        let mut stolen = Vec::new();
        for (other, held) in &mut self.saved {
            if *other != command && held.contains(&key) && clash(command, *other, key) {
                held.retain(|each| *each != key);
                stolen.push(*other);
            }
        }
        stolen
    }

    /// Removes `command`'s last key; take control's key is the setting's.
    pub fn remove(&mut self, command: Command) -> io::Result<()> {
        let mut keys = self.held(command);
        if command == TAKE || keys.pop().is_none() {
            return Ok(());
        }
        self.set(command, Some(keys));
        self.write(&[command])
    }

    /// Gives `command` its keys from the settings or the defaults again,
    /// removing its saved entry.
    pub fn reset(&mut self, command: Command) -> io::Result<()> {
        if !self.saved.iter().any(|(each, _)| *each == command) {
            return Ok(());
        }
        self.set(command, None);
        self.write(&[command])
    }

    /// Resets every command.
    pub fn reset_all(&mut self) -> io::Result<()> {
        let changed: Vec<Command> = self.saved.iter().map(|(command, _)| *command).collect();
        if changed.is_empty() {
            return Ok(());
        }
        self.saved.clear();
        self.rebuild();
        self.write(&changed)
    }

    /// `command`'s keys now.
    fn held(&self, command: Command) -> Vec<Key> {
        self.keymap
            .keys(command)
            .iter()
            .map(|(key, _)| *key)
            .collect()
    }

    /// Saves `keys` as `command`'s entry, or none, for this run.
    fn set(&mut self, command: Command, keys: Option<Vec<Key>>) {
        self.saved.retain(|(each, _)| *each != command);
        self.saved.extend(keys.map(|keys| (command, keys)));
        self.rebuild();
    }

    fn rebuild(&mut self) {
        let (prefix, take) = (self.prefix, self.take_control);
        self.keymap = Keymap::with_saved(prefix, take, &self.settings, &self.saved);
    }

    /// Writes the entries of `changed` as they are now; a missing or broken
    /// file is started afresh with every entry.
    fn write(&self, changed: &[Command]) -> io::Result<()> {
        let document = match document(&self.path) {
            Ok(Some(mut document)) => {
                self.edit(&mut document, changed);
                document
            }
            _ => self.fresh(),
        };
        saved::replace(&self.path, document.to_string().as_bytes())?;
        let ids: Vec<&str> = changed.iter().map(|command| command.id()).collect();
        tracing::info!(commands = ?ids, "key bindings saved");
        Ok(())
    }

    /// A new file with every saved entry.
    fn fresh(&self) -> DocumentMut {
        let mut document = DocumentMut::new();
        document.insert("version", toml_edit::value(VERSION));
        document.insert(BINDINGS, Item::Table(self.table()));
        document
    }

    fn table(&self) -> Table {
        let mut table = Table::new();
        for (command, _) in &self.saved {
            self.put(&mut table, *command);
        }
        table
    }

    /// `document` with the entries of `changed` as they are now.
    fn edit(&self, document: &mut DocumentMut, changed: &[Command]) {
        replace(document.as_table_mut(), "version", VERSION.into());
        let Some(table) = document.get_mut(BINDINGS).and_then(Item::as_table_like_mut) else {
            document.insert(BINDINGS, Item::Table(self.table()));
            return;
        };
        for command in changed {
            table.remove(command.id());
        }
        for command in changed {
            let keys = self.saved.iter().find(|(each, _)| each == command);
            if let Some((_, keys)) = keys {
                table.insert(command.id(), Item::Value(list(keys)));
            }
        }
    }

    /// Puts `command`'s saved entry in `table`.
    fn put(&self, table: &mut Table, command: Command) {
        if let Some((_, keys)) = self.saved.iter().find(|(each, _)| *each == command) {
            table.insert(command.id(), Item::Value(list(keys)));
        }
    }
}

/// `keys` as the file writes them.
fn list(keys: &[Key]) -> Value {
    let mut array = Array::new();
    for key in keys {
        array.push(key.to_string());
    }
    Value::Array(array)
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

/// The file as a TOML document with a valid version; `None` when there is
/// no file.
fn document(path: &Path) -> Result<Option<DocumentMut>, String> {
    match fs::read(path) {
        Ok(bytes) => parsed(&bytes).map(Some),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("cannot read {KEYBINDINGS}: {error}")),
    }
}

/// `bytes` as a document, if they are TOML with a whole-number `version`
/// of at least 1.
fn parsed(bytes: &[u8]) -> Result<DocumentMut, String> {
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

/// The entries `document` saves that hold, in its order, with the first
/// problem: an unknown command is skipped, a bad entry or two that share
/// a key ignored, and `prefix` dropped from an entry.
fn entries(document: &DocumentMut, prefix: Key) -> (Entries, Option<String>) {
    let Some(item) = document.get(BINDINGS) else {
        return (Vec::new(), None);
    };
    let Some(table) = item.as_table_like() else {
        return (
            Vec::new(),
            Some("bindings must be a table; using defaults".to_owned()),
        );
    };
    let mut kept: Entries = Vec::new();
    let mut problems = Vec::new();
    for (id, item) in table.iter() {
        let Some(command) = Command::by_id(id) else {
            continue;
        };
        match entry(command, item, prefix) {
            Ok(keys) => problems.extend(shared(&mut kept, command, keys)),
            Err(problem) => problems.push(format!("{problem}; using defaults for {id}")),
        }
    }
    (kept, problems.into_iter().next())
}

/// Adds `command`'s entry to `kept`, unless it shares a key with one
/// there: then both are ignored, with why.
fn shared(kept: &mut Entries, command: Command, keys: Vec<Key>) -> Option<String> {
    let clashing = kept.iter().position(|(other, held)| {
        keys.iter()
            .any(|key| held.contains(key) && clash(command, *other, *key))
    });
    let Some(at) = clashing else {
        kept.push((command, keys));
        return None;
    };
    let (other, held) = kept.remove(at);
    let key = keys.iter().find(|key| held.contains(key)).copied()?;
    let (first, second) = (other.id(), command.id());
    Some(format!(
        "{first} and {second} both use {key}; using defaults for {first} and {second}"
    ))
}

/// The keys one saved entry gives `command`: a key or a list of up to two
/// keys, without repeats or the prefix.
fn entry(command: Command, item: &Item, prefix: Key) -> Result<Vec<Key>, String> {
    let id = command.id();
    if command == TAKE {
        return Err(format!("{id}: set client.take_control_key instead"));
    }
    let keys: Result<Vec<Key>, String> = texts(id, item)?
        .into_iter()
        .map(|text| saved_key(id, text))
        .collect();
    Ok(distinct(keys?, prefix))
}

/// `keys` without repeats or `prefix`, in order.
fn distinct(keys: Vec<Key>, prefix: Key) -> Vec<Key> {
    let mut kept = Vec::new();
    for key in keys {
        if key != prefix && !kept.contains(&key) {
            kept.push(key);
        }
    }
    kept
}

/// The key strings an entry holds: one, or a list of up to two.
fn texts<'a>(id: &str, item: &'a Item) -> Result<Vec<&'a str>, String> {
    if let Some(text) = item.as_str() {
        return Ok(vec![text]);
    }
    let shape = || format!("{id} must be a key or a list of up to two keys");
    let list = item
        .as_array()
        .filter(|list| list.len() <= 2)
        .ok_or_else(shape)?;
    list.iter()
        .map(|value| value.as_str().ok_or_else(shape))
        .collect()
}

/// The key `text` names in `id`'s entry, if a command may have it.
fn saved_key(id: &str, text: &str) -> Result<Key, String> {
    Key::parse(text).map_err(|error| match error {
        KeyError::Invalid => format!("{id}: invalid key string \"{text}\""),
        KeyError::Unbindable(key, why) => format!("{id}: {key} cannot be bound: {why}"),
    })
}

/// Why a captured key that is not bindable is refused.
fn refusal(error: KeyError) -> Refusal {
    match error {
        KeyError::Invalid => Refusal::Outside,
        KeyError::Unbindable(_, why) => Refusal::Kept(why),
    }
}

/// What to say of a captured `key`: its marks, and on a legacy host what
/// the terminal sent.
fn notes(key: Key, enhanced: bool) -> Vec<String> {
    let mut notes: Vec<String> = marks(key).iter().map(Mark::to_string).collect();
    if !enhanced && told_apart(key) {
        notes.push(format!("Your terminal sends this as {key}"));
    }
    notes
}

/// What capturing a key would do.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Capture {
    pub key: Key,
    /// What the user should know of it: its marks, and on a legacy host
    /// what the terminal sent.
    pub notes: Vec<String>,
    /// The command that would lose it, if one has it.
    pub taken: Option<Taken>,
}

/// The command a captured key would be taken from.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Taken {
    pub from: Command,
    /// It is that command's only key.
    pub last: bool,
}

impl Capture {
    /// The confirmation's question when another command has the key
    /// (docs/tui/keyboard.md, "Key bindings screen").
    pub fn question(&self) -> Option<String> {
        let taken = self.taken?;
        let name = taken.from.name();
        let mut question = format!(
            "{} is bound to {name}. Replace it? {name} will lose this key.",
            self.key
        );
        if taken.last {
            question.push_str(" It will then be reachable only from the command palette.");
        }
        Some(question)
    }
}

/// Why a captured key cannot be bound.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Refusal {
    Prefix,
    /// The terminal or the shell keeps it, or it is AltGr or looks like
    /// the start of another key: why.
    Kept(&'static str),
    /// Take control's key is `client.take_control_key`.
    TakeControl,
    /// It is outside the binding vocabulary.
    Outside,
}

impl fmt::Display for Refusal {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Prefix => "This is the prefix",
            Self::Kept(why) => why,
            Self::TakeControl => "Set client.take_control_key instead",
            Self::Outside => "The monitor cannot bind this key",
        })
    }
}

/// Why a key may not work everywhere: the key bindings screen marks it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Mark {
    /// Only the kitty keyboard protocol tells it apart.
    Kitty,
    /// Browsers keep it for themselves.
    Browser,
    /// An Alt key with a letter.
    Alt,
}

impl fmt::Display for Mark {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Kitty => "Needs the kitty keyboard protocol",
            Self::Browser => "This key may not reach the web monitor",
            Self::Alt => "May not work on macOS unless Option sends Alt",
        })
    }
}

/// Letters whose Ctrl key, with or without Shift, browsers keep (new
/// window, quit, new tab, close), and those they keep only with Shift.
const BROWSER_LETTERS: [char; 4] = ['n', 'q', 't', 'w'];
const BROWSER_SHIFTED: [char; 1] = ['p'];

/// What `key` is marked with on the key bindings screen.
pub fn marks(key: Key) -> Vec<Mark> {
    let flags = [
        (told_apart(key) && key.shift(), Mark::Kitty),
        (key.ctrl() && kept_by_browsers(key), Mark::Browser),
        (
            key.alt() && matches!(key.code(), Code::Char('a'..='z')),
            Mark::Alt,
        ),
    ];
    flags
        .into_iter()
        .filter_map(|(marked, mark)| marked.then_some(mark))
        .collect()
}

/// Whether browsers keep `key` with Ctrl held.
fn kept_by_browsers(key: Key) -> bool {
    match key.code() {
        Code::PageUp | Code::PageDown => true,
        Code::Char(character) => browser_letter(character, key.shift()),
        _ => false,
    }
}

/// Whether browsers keep Ctrl and `letter`, with Shift if `shift`.
fn browser_letter(letter: char, shift: bool) -> bool {
    BROWSER_LETTERS.contains(&letter) || shift && BROWSER_SHIFTED.contains(&letter)
}

/// Whether `key` is Ctrl and a letter, which a legacy host sends the same
/// with and without Shift.
fn told_apart(key: Key) -> bool {
    key.ctrl() && !key.alt() && matches!(key.code(), Code::Char('a'..='z'))
}
