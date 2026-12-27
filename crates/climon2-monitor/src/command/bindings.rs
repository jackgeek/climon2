//! The saved key bindings file, `<climon2 home>/keybindings.toml`, and the
//! changes the key bindings screen makes to it (#853;
//! docs/for-humans/behaviour/monitor/saved-files.md, "The saved key
//! bindings file"; docs/for-humans/behaviour/monitor/keys.md, "Key
//! bindings screen"). It is read once, at start-up: an entry that is not
//! a bindable key or a list of up to two (#959), that names
//! `session.take_control` or a command whose key is fixed, or that shares a key with another entry is
//! ignored, with one problem to show, and a saved key that is the prefix
//! is dropped. An entry for a command this release does not know, or has
//! retired ([`climon2_core::commands`]), is ignored with nothing to show.
//! A change is written at once: the file is read again, only the entries
//! that changed change, and every other byte stays, so no release damages
//! what another wrote (#975). How the file is replaced, what is kept of
//! one that cannot be used and the rule for `version` are
//! [`crate::saved`]'s.
use super::{Command, Key, Keymap, LibraryCommand, keymap::clash};
use crate::saved::{self, SavedFile};
use climon2_core::{
    config::edit,
    keys::{Code, ControlKey, KeyError, TakeControlKey},
};
use std::{fmt, io};
use toml_edit::{Array, DocumentMut, Item, Table, TableLike, Value};

/// The version of the file this release writes: a new file's, and that of
/// an older file it changes. A file with a higher version keeps it.
const VERSION: i64 = 1;
const TAKE: Command = Command::Library(LibraryCommand::TakeControl);
const BINDINGS: &str = "bindings";

/// Each saved entry: a command and exactly its keys.
type Entries = Vec<(Command, Vec<Key>)>;

/// Every command's keys, from the defaults, the take-control setting and
/// the saved key bindings file, and that file.
#[derive(Debug)]
pub struct Bindings {
    file: SavedFile,
    prefix: ControlKey,
    take_control: TakeControlKey,
    saved: Entries,
    /// The commands whose entries in the file are ignored.
    ignored: Vec<Command>,
    keymap: Keymap,
}

impl Bindings {
    /// The keys with the escape `prefix` and the take-control key, with the
    /// `opened` file's entries over them, and the notice for the file's
    /// first problem, if it has one.
    pub fn load(
        opened: saved::Opened,
        prefix: ControlKey,
        take_control: TakeControlKey,
    ) -> (Self, Option<String>) {
        let Found {
            saved,
            ignored,
            problem,
        } = match opened.found {
            Ok(None) => Found::default(),
            Ok(Some(file)) => entries(&file.document, Key::from(prefix)),
            Err(problem) => Found::unusable(&problem.to_string()),
        };
        let keymap = Keymap::with_saved(prefix, take_control, &saved);
        let bindings = Self {
            file: opened.file,
            prefix,
            take_control,
            saved,
            ignored,
            keymap,
        };
        let notice = problem.map(|problem| format!("Saved key bindings: {problem}"));
        (bindings, notice)
    }

    pub fn keymap(&self) -> &Keymap {
        &self.keymap
    }

    /// The commands whose saved entries are ignored, and that no change has
    /// replaced since.
    pub fn ignored(&self) -> &[Command] {
        &self.ignored
    }

    /// Why `command`'s keys cannot be changed here, whatever the key, if
    /// they cannot.
    pub fn unchangeable(command: Command) -> Option<Refusal> {
        if command == TAKE {
            return Some(Refusal::TakeControl);
        }
        command.fixed().then_some(Refusal::FIXED)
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

    /// [`Bindings::check`] for a key a consumer names in the text
    /// `keybindings.toml` uses, as a web view names the key it captured:
    /// text that names no key in the shared vocabulary is outside it, and
    /// a key the terminal or the shell keeps is refused with the same
    /// reasons, after the prefix, as a key the host sent. No terminal sent
    /// it, so none can have made two keys one.
    pub fn check_named(&self, command: Command, name: &str) -> Result<Capture, Refusal> {
        self.check(command, Key::named(name), true)
    }

    /// `key`, if `command` may have it.
    fn allowed(&self, command: Command, key: Option<Key>) -> Result<Key, Refusal> {
        if let Some(refusal) = Self::unchangeable(command) {
            return Err(refusal);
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

    /// Removes `command`'s last key, but no key of a command whose keys
    /// cannot be changed.
    pub fn remove(&mut self, command: Command) -> io::Result<()> {
        let last = self.held(command).pop();
        last.map_or(Ok(()), |key| self.unbind(command, key))
    }

    /// Removes `key` from `command`, if it has it and its keys can be
    /// changed.
    pub fn unbind(&mut self, command: Command, key: Key) -> io::Result<()> {
        let mut keys = self.held(command);
        if Self::unchangeable(command).is_some() || !keys.contains(&key) {
            return Ok(());
        }
        keys.retain(|each| *each != key);
        self.set(command, Some(keys));
        self.write(&[command])
    }

    /// Gives `command` its default keys again, removing its entry from the
    /// file, one that was ignored included.
    pub fn reset(&mut self, command: Command) -> io::Result<()> {
        if !self.entered().contains(&command) {
            return Ok(());
        }
        self.set(command, None);
        self.write(&[command])
    }

    /// Resets every command. Entries for commands this release does not
    /// have stay in the file.
    pub fn reset_all(&mut self) -> io::Result<()> {
        let changed = self.entered();
        if changed.is_empty() {
            return Ok(());
        }
        self.saved.clear();
        self.ignored.clear();
        self.rebuild();
        self.write(&changed)
    }

    /// The commands that have an entry in the file, used or ignored.
    fn entered(&self) -> Vec<Command> {
        let used = self.saved.iter().map(|(command, _)| *command);
        used.chain(self.ignored.iter().copied()).collect()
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
        self.ignored.retain(|each| *each != command);
        self.saved.retain(|(each, _)| *each != command);
        self.saved.extend(keys.map(|keys| (command, keys)));
        self.rebuild();
    }

    fn rebuild(&mut self) {
        let (prefix, take) = (self.prefix, self.take_control);
        self.keymap = Keymap::with_saved(prefix, take, &self.saved);
    }

    /// Writes the entries of `changed` as they are now; a file that is
    /// missing, or counts as missing, is started afresh with every entry.
    fn write(&self, changed: &[Command]) -> io::Result<()> {
        let change = |text: &str| self.changed(text, changed);
        self.file.save(VERSION, change, || self.fresh())?;
        let ids: Vec<&str> = changed.iter().map(|command| command.id()).collect();
        tracing::info!(commands = ?ids, "key bindings saved");
        Ok(())
    }

    /// A new file's lines after its version: every saved entry.
    fn fresh(&self) -> String {
        let lines = self.saved.iter().map(|(command, keys)| {
            let id = toml_edit::Key::new(command.id());
            format!("{id} = {}\n", list(keys))
        });
        format!("\n[{BINDINGS}]\n{}", lines.collect::<String>())
    }

    /// The file `text` with the entries of `changed` as they are now.
    fn changed(&self, text: &str, changed: &[Command]) -> Option<String> {
        changed.iter().try_fold(text.to_owned(), |text, command| {
            let saved = self.saved.iter().find(|(each, _)| each == command);
            let keys = saved.map(|(_, keys)| list(keys));
            in_place(&text, command.id(), keys.as_ref())
                .or_else(|| rewritten(&text, command.id(), keys))
        })
    }
}

/// The file `text` with `id`'s entry now `keys`, or gone, and every other
/// byte as it was; `None` where the file writes `bindings` inline or with
/// dotted keys, or the entry as a table.
fn in_place(text: &str, id: &str, keys: Option<&Value>) -> Option<String> {
    let entry = [BINDINGS, id];
    match keys {
        Some(keys) => edit::put(text, &entry, &keys.to_string()),
        None => edit::remove(text, &entry),
    }
}

/// [`in_place`] for a file written another way than the monitor writes it,
/// as only a hand can. Every value is kept, but the layout elsewhere may
/// change.
fn rewritten(text: &str, id: &str, keys: Option<Value>) -> Option<String> {
    let mut document: DocumentMut = text.parse().ok()?;
    let bindings = table(&mut document)?;
    bindings.remove(id);
    if let Some(keys) = keys {
        bindings.insert(id, Item::Value(keys));
    }
    Some(document.to_string())
}

/// `document`'s table of entries, a new one in place of anything that is
/// not a table.
fn table(document: &mut DocumentMut) -> Option<&mut dyn TableLike> {
    if !document.get(BINDINGS).is_some_and(Item::is_table_like) {
        document.insert(BINDINGS, Item::Table(Table::new()));
    }
    document.get_mut(BINDINGS)?.as_table_like_mut()
}

/// `keys` as the file writes them.
fn list(keys: &[Key]) -> Value {
    let mut array = Array::new();
    for key in keys {
        array.push(key.to_string());
    }
    Value::Array(array)
}

/// What the file holds for the commands this release has.
#[derive(Default)]
struct Found {
    /// The entries that hold, in the file's order.
    saved: Entries,
    /// The commands whose entries are ignored.
    ignored: Vec<Command>,
    /// The first problem, with what it makes the monitor do.
    problem: Option<String>,
}

impl Found {
    /// Nothing, for `problem` with the file as a whole.
    fn unusable(problem: &str) -> Self {
        Self {
            problem: Some(format!("{problem}; using defaults")),
            ..Self::default()
        }
    }

    /// Ignores the entries of `commands`, for `problem`.
    fn ignore(&mut self, commands: &[Command], problem: &str) {
        self.ignored.extend(commands);
        let ids: Vec<&str> = commands.iter().map(|command| command.id()).collect();
        let ids = ids.join(" and ");
        self.problem
            .get_or_insert_with(|| format!("{problem}; using defaults for {ids}"));
    }

    /// Adds `command`'s entry, unless it shares a key with one here: then
    /// both are ignored.
    fn add(&mut self, command: Command, keys: Vec<Key>) {
        let clashing = self
            .saved
            .iter()
            .enumerate()
            .find_map(|(at, (other, held))| {
                let shared = |key: &&Key| held.contains(key) && clash(command, *other, **key);
                keys.iter().find(shared).map(|key| (at, *key))
            });
        let Some((at, key)) = clashing else {
            self.saved.push((command, keys));
            return;
        };
        let (other, _) = self.saved.remove(at);
        let problem = format!("{} and {} both use {key}", other.id(), command.id());
        self.ignore(&[other, command], &problem);
    }
}

/// What `document` holds: an entry for a command this release does not
/// know, or has retired, is skipped, a bad entry or two that share a key
/// ignored, and `prefix` dropped from an entry.
fn entries(document: &DocumentMut, prefix: Key) -> Found {
    let Some(item) = document.get(BINDINGS) else {
        return Found::default();
    };
    let Some(table) = item.as_table_like() else {
        return Found::unusable("bindings must be a table");
    };
    let mut found = Found::default();
    let known = table
        .iter()
        .filter_map(|(id, item)| Some((Command::by_id(id)?, item)));
    for (command, item) in known {
        match entry(command, item, prefix) {
            Ok(keys) => found.add(command, keys),
            Err(problem) => found.ignore(&[command], &problem),
        }
    }
    found
}

/// The keys one saved entry gives `command`: a key or a list of up to two
/// keys, without repeats or the prefix.
fn entry(command: Command, item: &Item, prefix: Key) -> Result<Vec<Key>, String> {
    let id = command.id();
    if command == TAKE {
        return Err(format!("{id}: set client.take_control_key instead"));
    }
    if command.fixed() {
        return Err(format!("{id}: its key is fixed"));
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
    /// The terminal or the shell keeps it, it is AltGr, looks like the
    /// start of another key, or moves between areas, or the command's key is
    /// fixed ([`Refusal::FIXED`]): why.
    Kept(&'static str),
    /// Take control's key is `client.take_control_key`.
    TakeControl,
    /// It is outside the binding vocabulary.
    Outside,
}

impl Refusal {
    /// The command's key is built into routing, so no key can replace it.
    pub const FIXED: Self = Self::Kept("Its key is fixed");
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
