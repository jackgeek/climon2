//! Each command's keys, and the pure resolver that says what a key does
//! (docs/for-humans/behaviour/monitor/keys.md, "Routing a key"). The keys
//! are the defaults, but a default that is the prefix, with the saved key
//! bindings file's entries (#853) over them: a command the file names has
//! exactly its keys, taking each from any command whose keys act in the
//! same place. Take control's key is `client.take_control_key`. No other
//! setting gives a command a key.
use super::{Command, ConsumerCommand, Key, KeyMode, LibraryCommand, Modal, Scope};
use climon2_core::keys::{ControlKey, TakeControlKey};

/// Where a key a command has comes from.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Source {
    Default,
    /// `client.take_control_key` set to another key than its default.
    Settings,
    /// The saved key bindings file, `keybindings.toml` (#853).
    Saved,
    /// Routing itself: the focus commands' keys, which nothing changes
    /// (#1499).
    Fixed,
}

impl Source {
    /// How the key bindings screen names it.
    pub fn name(self) -> &'static str {
        ["default", "settings", "saved", "fixed"][self as usize]
    }
}

/// What a key does.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Resolved {
    Run(Command),
    /// The key goes to the session: after a pending prefix, the key alone.
    Send,
    /// The prefix and the key go to the session.
    SendPrefixed,
    /// A prefix: it waits for the next key, with no timer.
    Await,
}

/// Every command's keys, and the prefix.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Keymap {
    prefix: Key,
    /// Each command's keys, in the table's order.
    keys: Vec<(Command, Vec<(Key, Source)>)>,
    /// Where each command's keys come from as a whole: the last layer
    /// that named it.
    sources: Vec<(Command, Source)>,
}

/// The take-control key's default (#851).
const TAKE_CONTROL: u8 = b't';

impl Keymap {
    /// The keys with `prefix` the escape prefix and `take_control` the
    /// take-control key.
    pub fn new(prefix: ControlKey, take_control: TakeControlKey) -> Self {
        Self::with_saved(prefix, take_control, &[])
    }

    /// [`Keymap::new`]'s keys with the saved entries `saved` over them,
    /// which the saved key bindings file's reader checked: each gives its
    /// command exactly its keys and takes them from any other command.
    pub fn with_saved(
        prefix: ControlKey,
        take_control: TakeControlKey,
        saved: &[(Command, Vec<Key>)],
    ) -> Self {
        let prefix = Key::from(prefix);
        let mut keymap = Self {
            prefix,
            keys: Command::all()
                .map(|command| (command, defaults(command, prefix)))
                .collect(),
            sources: Vec::new(),
        };
        let source =
            [Source::Settings, Source::Default][usize::from(take_control.byte() == TAKE_CONTROL)];
        keymap.bind(TAKE, &[take_control.key()], source);
        for (command, set) in saved {
            keymap.bind(*command, set, Source::Saved);
        }
        keymap
    }

    /// Gives `command` exactly the keys `set`, from `source`.
    fn bind(&mut self, command: Command, set: &[Key], source: Source) {
        bind_as(&mut self.keys, command, set, source);
        self.sources.retain(|(each, _)| *each != command);
        self.sources.push((command, source));
    }

    /// Where `command`'s keys come from: the saved file, the take-control
    /// setting, or the table, even when that leaves it none.
    pub fn source(&self, command: Command) -> Source {
        self.sources
            .iter()
            .find(|(each, _)| *each == command)
            .map_or(from_table(command), |(_, source)| *source)
    }

    /// The command other than `command` whose key `key` is, where the two
    /// may not share it: the command that would lose it to `command`.
    pub fn holder(&self, command: Command, key: Key) -> Option<Command> {
        self.keys
            .iter()
            .filter(|(other, _)| *other != command && clash(command, *other, key))
            .find(|(_, keys)| keys.iter().any(|(each, _)| *each == key))
            .map(|(other, _)| *other)
    }

    /// The escape prefix, as a key.
    pub fn prefix(&self) -> Key {
        self.prefix
    }

    /// `command`'s keys and where each comes from, at most two.
    pub fn keys(&self, command: Command) -> &[(Key, Source)] {
        self.keys
            .iter()
            .find(|(each, _)| *each == command)
            .map_or(&[], |(_, keys)| keys.as_slice())
    }

    /// What `key` does in `mode`, with a prefix `pending` before it or not.
    /// Only commands whose keys act everywhere answer here; an element's
    /// own keys are [`Keymap::local`]'s.
    pub fn resolve(&self, mode: KeyMode, pending: bool, key: Key) -> Resolved {
        if key == self.prefix {
            return [Resolved::Await, Resolved::Send][usize::from(pending)];
        }
        // A command runs from its key alone or from it after the prefix,
        // never both.
        match self.bound(Scope::Everywhere, key) {
            Some(command) if alone(mode, key) != pending => Resolved::Run(command),
            Some(_) => Resolved::Send,
            None => [Resolved::Send, Resolved::SendPrefixed][usize::from(pending)],
        }
    }

    /// The command whose key `key` is inside the element `scope` names,
    /// without the prefix: the take-control key on the take control screen, an
    /// annotations editor's or a links dialog's own command.
    pub fn local(&self, scope: Scope, key: Key) -> Option<Command> {
        self.bound(scope, key)
    }

    /// Whether `key` is a command's inside some element: there that command
    /// has it, before one whose keys act everywhere.
    pub fn is_local(&self, key: Key) -> bool {
        let local = |command: &Command| command.scope() != Scope::Everywhere;
        let mut keys = self.keys.iter().filter(|(command, _)| local(command));
        keys.any(|(_, keys)| keys.iter().any(|(each, _)| *each == key))
    }

    fn bound(&self, scope: Scope, key: Key) -> Option<Command> {
        self.keys
            .iter()
            .filter(|(command, _)| command.scope() == scope)
            .find(|(_, keys)| keys.iter().any(|(each, _)| *each == key))
            .map(|(command, _)| *command)
    }

    /// `command`'s keys spelled for `mode`, as the palette shows them: a
    /// key that needs the prefix after it, `Ctrl+5 then Ctrl+G`; one that
    /// acts only inside an element, alone. They come in the same order in
    /// both modes, so a hint that names one key names the same one.
    pub fn spelled(&self, command: Command, mode: KeyMode) -> Vec<String> {
        let spelled = self.spelled_keys(command, mode).into_iter();
        spelled.map(|(_, text)| text).collect()
    }

    /// [`Keymap::spelled`] as a palette opened over `modal` shows them: while
    /// the links dialog is closed a relay command's key says where it acts,
    /// `P in the dialog` (links-dialog.md, "From the palette").
    pub fn spelled_over(
        &self,
        command: Command,
        mode: KeyMode,
        modal: Option<Modal>,
    ) -> Vec<String> {
        let closed = command.scope() == Scope::LinksDialog && modal != Some(Modal::LinksDialog);
        let spelled = self.spelled(command, mode).into_iter();
        let shown = |key: String| match closed {
            true => format!("{key} in the dialog"),
            false => key,
        };
        spelled.map(shown).collect()
    }

    /// [`Keymap::spelled`], each with the key it spells; Send prefix's
    /// doubled prefix is no key a command has.
    pub fn spelled_keys(&self, command: Command, mode: KeyMode) -> Vec<(Option<Key>, String)> {
        let prefix = self.prefix;
        let doubled = (command == SEND_PREFIX).then(|| (None, format!("{prefix} then {prefix}")));
        let local = command.scope() != Scope::Everywhere;
        let keys = self.keys(command).iter().map(|(key, _)| *key);
        let keys = keys.map(|key| match local || alone(mode, key) {
            true => (Some(key), key.to_string()),
            false => (Some(key), format!("{prefix} then {key}")),
        });
        doubled.into_iter().chain(keys).collect()
    }
}

/// Whether `key` has Ctrl or Alt.
fn modified(key: Key) -> bool {
    key.ctrl() || key.alt()
}

/// Whether `key` runs its command alone, without the prefix: a Ctrl or
/// Alt key in Direct mode.
fn alone(mode: KeyMode, key: Key) -> bool {
    mode == KeyMode::Direct && modified(key)
}

const TAKE: Command = Command::Library(LibraryCommand::TakeControl);
const SEND_PREFIX: Command = Command::Consumer(ConsumerCommand::SendPrefix);

/// `command`'s default keys, but the prefix.
fn defaults(command: Command, prefix: Key) -> Vec<(Key, Source)> {
    command
        .defaults()
        .iter()
        .map(|text| Key::named(text).expect("every default is a key"))
        .filter(|key| *key != prefix)
        .map(|key| (key, from_table(command)))
        .collect()
}

/// Where a key the command table gives `command` comes from.
fn from_table(command: Command) -> Source {
    [Source::Default, Source::Fixed][usize::from(command.fixed())]
}

/// Gives `command` exactly the keys `set`, from `source`, taking each from
/// any command whose keys act where `command`'s do.
fn bind_as(
    keys: &mut [(Command, Vec<(Key, Source)>)],
    command: Command,
    set: &[Key],
    source: Source,
) {
    for (other, held) in keys.iter_mut() {
        if *other == command {
            *held = set.iter().map(|key| (*key, source)).collect();
        } else {
            held.retain(|(key, _)| !(set.contains(key) && clash(command, *other, *key)));
        }
    }
}

/// Whether `one` and `other` may not both have `key`: their keys act in
/// one place, or one's act in an element and the other acts over it with
/// `key` alone, a Ctrl or Alt key. A plain key in an element is no prefix
/// command, so the links dialog's `P` and a prefix command's `P` agree.
pub(super) fn clash(one: Command, other: Command, key: Key) -> bool {
    one.scope() == other.scope() || modified(key) && (over(one, other) || over(other, one))
}

/// Whether `global`'s keys act everywhere and it acts over the element
/// `local`'s keys act in.
fn over(local: Command, global: Command) -> bool {
    global.scope() == Scope::Everywhere
        && modal(local.scope()).is_some_and(|modal| global.acts_over(modal))
}

/// The modal element a scope's keys act in, if it is one.
fn modal(scope: Scope) -> Option<Modal> {
    match scope {
        Scope::AnnotationsEditor => Some(Modal::AnnotationsEditor),
        Scope::LinksDialog => Some(Modal::LinksDialog),
        Scope::Everywhere | Scope::TakeControlScreen => None,
    }
}
