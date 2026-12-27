//! The command registry (#851; the library's seam "Command registry",
//! decided on #618; docs/for-humans/behaviour/monitor/keys.md): every
//! command the monitor offers, its stable ID, its name and its default
//! keys, in two closed sets. A library command's whole effect is one
//! [`Action`](crate::Action), which [`Monitor::command`](crate::Monitor::command)
//! gives; a consumer command opens, closes or changes something its
//! consumer draws or keeps, so each consumer handles every one of them in
//! an exhaustive match, showing one it cannot offer as unavailable.
//!
//! What a key does is [`Keymap::resolve`]'s answer, one key after another
//! [`Routing`]'s, and whether a command can run now, and on which session,
//! is [`availability`]'s, from the library's state and a [`Context`] its
//! consumer gives.
mod bindings;
mod keymap;
mod ranking;
mod routing;

pub use bindings::{Bindings, Capture, Mark, Refusal, Taken, marks};
pub use climon2_core::{
    config::tui::KeyMode,
    keys::{Code, Key},
};
pub use keymap::{Keymap, Resolved, Source};
pub use ranking::{Ranked, grouped, ranked};
pub use routing::Routing;

use crate::machine::SessionAt;
use std::fmt;

/// Any command.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum Command {
    Library(LibraryCommand),
    Consumer(ConsumerCommand),
}

/// A command whose whole effect is one library action.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum LibraryCommand {
    /// Selects the next session in the rows' order.
    NextSession,
    PreviousSession,
    /// The attention jump.
    Jump,
    /// Sends the target session's held copy to the user's clipboard.
    Copy,
    /// Takes control of the selected session while it shows the
    /// take control screen.
    TakeControl,
}

/// A command its consumer carries out: it opens, closes or changes what
/// the consumer draws or keeps.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum ConsumerCommand {
    Palette,
    DirectMode,
    PrefixedMode,
    /// Opens the sessions drawer small, focuses it, then closes it.
    SessionsDrawer,
    /// Opens the sessions drawer large.
    SessionsList,
    /// Collapses the sessions drawer, or restores it, from every state
    /// (sessions-drawer.md, "The collapsed drawer").
    CollapseDrawer,
    Delete,
    Annotations,
    Rename,
    Colour,
    Note,
    /// Reverts the annotations editor's focused field.
    RevertField,
    /// Sends one prefix to the target session.
    SendPrefix,
    /// Sends the next key to the target session unchanged.
    SendKey,
    /// Copies the text selection its consumer holds to the user's
    /// clipboard, as a right-click on it does (text-selection.md,
    /// "Copying").
    CopySelection,
    /// Turns Snapshot mode on or off: its consumer freezes its whole
    /// screen so that anything on it can be selected and copied
    /// (text-selection.md, "Snapshot mode").
    Snapshot,
    HideDrawers,
    /// Moves the keys to the next area: from the session, into the sessions
    /// drawer, small (#1499).
    FocusNext,
    /// Moves the keys to the area before, which from the session is the
    /// drawer too.
    FocusPrevious,
    Chrome,
    Bell,
    KeyBindings,
    Links,
    /// The links dialog's relay commands.
    Pair,
    Edit,
    Disconnect,
    Reconnect,
    /// Opens what the relay's transport plugin asks (#2406).
    Answer,
    Forget,
    Exit,
}

/// Where a command's keys act: everywhere, or only inside one element, as
/// the take-control key acts only on the take control screen.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Scope {
    Everywhere,
    TakeControlScreen,
    AnnotationsEditor,
    LinksDialog,
}

/// One row of the command table.
struct Entry {
    command: Command,
    id: &'static str,
    name: &'static str,
    group: Group,
    scope: Scope,
    /// The default keys, as the saved key bindings file spells them.
    defaults: &'static [&'static str],
}

const fn entry(
    command: Command,
    id: &'static str,
    name: &'static str,
    group: Group,
    scope: Scope,
    defaults: &'static [&'static str],
) -> Entry {
    Entry {
        command,
        id,
        name,
        group,
        scope,
        defaults,
    }
}

use Command::{Consumer as C, Library as L};
use ConsumerCommand as K;
use LibraryCommand as A;
use Scope::{AnnotationsEditor, Everywhere, LinksDialog, TakeControlScreen};

/// The command table, in the palette's order (docs/tui/keyboard.md,
/// "Commands and default keys"). A command has one default key, the same in
/// both key modes; Next and Previous session alone have a second, because a
/// macOS terminal may not send Alt with an arrow. A plain key is a prefix
/// command; the take-control key is `client.take_control_key`'s, not a
/// default. The focus commands' keys are [fixed](Command::fixed).
const TABLE: [Entry; 35] = [
    entry(
        C(K::Palette),
        "palette",
        "Command palette",
        Group::Monitor,
        Everywhere,
        &["Ctrl+P"],
    ),
    entry(
        C(K::DirectMode),
        "mode.direct",
        "Direct keys mode",
        Group::Monitor,
        Everywhere,
        &["1"],
    ),
    entry(
        C(K::PrefixedMode),
        "mode.prefixed",
        "Prefixed keys mode",
        Group::Monitor,
        Everywhere,
        &["2"],
    ),
    entry(
        C(K::SessionsDrawer),
        "sessions.focus",
        "Open sessions drawer",
        Group::Sessions,
        Everywhere,
        &["Ctrl+S"],
    ),
    entry(
        C(K::SessionsList),
        "sessions.large",
        "Open sessions list",
        Group::Sessions,
        Everywhere,
        &["Ctrl+G"],
    ),
    entry(
        C(K::CollapseDrawer),
        "sessions.collapse",
        "Toggle collapsed sessions drawer",
        Group::Sessions,
        Everywhere,
        &[],
    ),
    entry(
        L(A::NextSession),
        "sessions.next",
        "Next session",
        Group::Sessions,
        Everywhere,
        &["Alt+Down", "Down"],
    ),
    entry(
        L(A::PreviousSession),
        "sessions.previous",
        "Previous session",
        Group::Sessions,
        Everywhere,
        &["Alt+Up", "Up"],
    ),
    entry(
        L(A::Jump),
        "attention.jump",
        "Jump to session needing attention",
        Group::Sessions,
        Everywhere,
        &["Ctrl+F"],
    ),
    entry(
        L(A::Copy),
        "clipboard.copy",
        "Copy session clipboard",
        Group::Session,
        Everywhere,
        &["Ctrl+Y"],
    ),
    entry(
        C(K::CopySelection),
        "selection.copy",
        "Copy selection",
        Group::Session,
        Everywhere,
        &[],
    ),
    entry(
        C(K::Snapshot),
        "session.snapshot",
        "Toggle snapshot mode",
        Group::Session,
        Everywhere,
        &[],
    ),
    entry(
        L(A::TakeControl),
        "session.take_control",
        "Take control",
        Group::Session,
        TakeControlScreen,
        &[],
    ),
    entry(
        C(K::Delete),
        "session.delete",
        "Delete session",
        Group::Session,
        Everywhere,
        &["Ctrl+K"],
    ),
    entry(
        C(K::Annotations),
        "session.annotations",
        "Edit annotations",
        Group::Session,
        Everywhere,
        &["Ctrl+E"],
    ),
    entry(
        C(K::Rename),
        "session.rename",
        "Rename session",
        Group::Session,
        Everywhere,
        &["Ctrl+R"],
    ),
    entry(
        C(K::Colour),
        "session.colour",
        "Colour session",
        Group::Session,
        Everywhere,
        &["Ctrl+U"],
    ),
    entry(
        C(K::Note),
        "session.note",
        "Edit session note",
        Group::Session,
        Everywhere,
        &["N"],
    ),
    entry(
        C(K::RevertField),
        "session.revert_field",
        "Revert field",
        Group::Session,
        AnnotationsEditor,
        &["Ctrl+R"],
    ),
    entry(
        C(K::SendPrefix),
        "session.send_prefix",
        "Send prefix to session",
        Group::Session,
        Everywhere,
        &[],
    ),
    entry(
        C(K::SendKey),
        "session.send_key",
        "Send next key to session",
        Group::Session,
        Everywhere,
        &[],
    ),
    entry(
        C(K::HideDrawers),
        "drawers.toggle",
        "Hide all drawers",
        Group::Screen,
        Everywhere,
        &["Ctrl+O"],
    ),
    entry(
        C(K::FocusNext),
        "focus.next",
        "Focus next area",
        Group::Screen,
        Everywhere,
        &["Tab"],
    ),
    entry(
        C(K::FocusPrevious),
        "focus.previous",
        "Focus previous area",
        Group::Screen,
        Everywhere,
        &["Shift+Tab"],
    ),
    entry(
        C(K::Chrome),
        "chrome.toggle",
        "Toggle chrome",
        Group::Screen,
        Everywhere,
        &[],
    ),
    entry(
        C(K::Bell),
        "bell.toggle",
        "Toggle bell",
        Group::Screen,
        Everywhere,
        &[],
    ),
    entry(
        C(K::KeyBindings),
        "keys.list",
        "Key bindings",
        Group::Monitor,
        Everywhere,
        &["Ctrl+B"],
    ),
    entry(
        C(K::Links),
        "links.open",
        "Monitor links",
        Group::Links,
        Everywhere,
        &["Ctrl+L"],
    ),
    entry(
        C(K::Pair),
        "links.pair",
        "Pair relay",
        Group::LinksDialog,
        LinksDialog,
        &["P"],
    ),
    entry(
        C(K::Edit),
        "links.edit",
        "Edit relay",
        Group::LinksDialog,
        LinksDialog,
        &["E"],
    ),
    entry(
        C(K::Disconnect),
        "links.disconnect",
        "Disconnect relay",
        Group::LinksDialog,
        LinksDialog,
        &["D"],
    ),
    entry(
        C(K::Reconnect),
        "links.reconnect",
        "Reconnect relay",
        Group::LinksDialog,
        LinksDialog,
        &["R"],
    ),
    entry(
        C(K::Answer),
        "links.answer",
        "Answer transport prompt",
        Group::LinksDialog,
        LinksDialog,
        &["S"],
    ),
    entry(
        C(K::Forget),
        "links.forget",
        "Forget relay",
        Group::LinksDialog,
        LinksDialog,
        &["Delete"],
    ),
    entry(
        C(K::Exit),
        "exit",
        "Exit the monitor",
        Group::Monitor,
        Everywhere,
        &["X"],
    ),
];

impl Command {
    /// Every command, in the palette's order.
    pub fn all() -> impl Iterator<Item = Self> {
        TABLE.iter().map(|entry| entry.command)
    }

    /// The command with the stable ID `id`, if any.
    pub fn by_id(id: &str) -> Option<Self> {
        TABLE
            .iter()
            .find(|entry| entry.id == id)
            .map(|entry| entry.command)
    }

    fn entry(self) -> &'static Entry {
        TABLE
            .iter()
            .find(|entry| entry.command == self)
            .expect("every command is in the table")
    }

    /// The stable ID the saved key bindings file uses.
    pub fn id(self) -> &'static str {
        self.entry().id
    }

    /// The name the palette shows.
    pub fn name(self) -> &'static str {
        self.entry().name
    }

    /// The group the key bindings screen lists it under.
    pub fn group(self) -> Group {
        self.entry().group
    }

    pub fn scope(self) -> Scope {
        self.entry().scope
    }

    fn defaults(self) -> &'static [&'static str] {
        self.entry().defaults
    }

    /// Whether it acts on a session: the target [`Context`] gives.
    fn on_session(self) -> bool {
        matches!(
            self,
            L(A::Copy | A::TakeControl)
                | C(K::Delete
                    | K::Annotations
                    | K::Rename
                    | K::Colour
                    | K::Note
                    | K::RevertField
                    | K::SendPrefix
                    | K::SendKey)
        )
    }

    /// Whether it sends a key to the selected session, whatever row the
    /// sessions drawer highlights (keys.md, "What session commands act on").
    fn sends(self) -> bool {
        matches!(self, C(K::SendPrefix | K::SendKey))
    }

    /// Whether its keys are built into routing, as the prefix twice is: no
    /// change removes them or gives it another (keys.md, "Areas and Tab").
    pub fn fixed(self) -> bool {
        matches!(self, C(K::FocusNext | K::FocusPrevious))
    }

    /// Whether it opens the annotations editor.
    fn opens_editor(self) -> bool {
        matches!(self, C(K::Annotations | K::Rename | K::Colour | K::Note))
    }

    /// Whether it acts while `modal` is open: exit and the jump always, and
    /// the element's own commands (keys.md, "Commands while a modal
    /// element is open"); while a pairing runs, only exit.
    fn acts_over(self, modal: Modal) -> bool {
        self == C(K::Exit)
            || modal != Modal::Pairing && (self == L(A::Jump) || self.owned_by(modal))
    }

    /// Whether this is one of `modal`'s own commands: Revert field in the
    /// annotations editor, which the focus commands also leave, as it is an
    /// area; the relay commands in the links dialog; Toggle collapsed
    /// sessions drawer in the sessions list, which is that drawer, large;
    /// and the palette over what it opens over.
    fn owned_by(self, modal: Modal) -> bool {
        self.belongs_to(modal) || self.opens_over(modal)
    }

    /// Whether this is one of `modal`'s own commands.
    fn belongs_to(self, modal: Modal) -> bool {
        match modal {
            Modal::AnnotationsEditor => {
                [C(K::RevertField), C(K::FocusNext), C(K::FocusPrevious)].contains(&self)
            }
            Modal::LinksDialog => self.scope() == LinksDialog,
            Modal::SessionsList => self == C(K::CollapseDrawer),
            _ => false,
        }
    }

    /// Whether this is the palette and it opens over `modal`: the links
    /// dialog and the key bindings screen.
    fn opens_over(self, modal: Modal) -> bool {
        self == C(K::Palette) && [Modal::LinksDialog, Modal::KeyBindings].contains(&modal)
    }
}

/// The groups the key bindings screen lists commands under, in its order
/// (#853, #1501; docs/tui/keyboard.md, "Commands and default keys").
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Group {
    /// The monitor itself: the palette, the key modes and its exit.
    Monitor,
    /// The list of sessions, and moving among them.
    Sessions,
    /// One session.
    Session,
    /// What is drawn, and the bell.
    Screen,
    Links,
    /// The relay commands, whose keys act in the links dialog.
    LinksDialog,
}

impl Group {
    pub const ALL: [Self; 6] = [
        Self::Monitor,
        Self::Sessions,
        Self::Session,
        Self::Screen,
        Self::Links,
        Self::LinksDialog,
    ];

    /// Its heading.
    pub fn name(self) -> &'static str {
        let names = [
            "Monitor",
            "Sessions",
            "Session",
            "Screen",
            "Links",
            "Links dialog",
        ];
        names[self as usize]
    }
}

/// A modal element a consumer has open: it takes every key and click.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Modal {
    Palette,
    /// The sessions drawer, large.
    SessionsList,
    AnnotationsEditor,
    KeyBindings,
    Confirmation,
    LinksDialog,
    /// The links dialog while a pairing runs.
    Pairing,
}

/// What a consumer tells the library of itself when it asks about a
/// command: the modal element open, if any, whether the sessions drawer has
/// focus, the row it highlights, the links dialog's highlighted relay,
/// whether it holds a text selection, and whether it is in Snapshot mode.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Context {
    pub modal: Option<Modal>,
    pub drawer_focused: bool,
    pub highlighted: Option<SessionAt>,
    /// The relay the links dialog highlights while it is open, which a
    /// relay command acts on (links-dialog.md, "Relay commands").
    pub relay: Option<HighlightedRelay>,
    /// The host is too small for the annotations editor, under 5 rows
    /// (annotations.md, "Opening").
    pub too_small: bool,
    /// The consumer holds a text selection, which Copy selection copies
    /// (text-selection.md, "Copying"). Only the consumer knows: the
    /// library holds no text selection.
    pub text_selected: bool,
    /// The consumer is in Snapshot mode, where Copy selection copies its
    /// whole screen while nothing is selected (text-selection.md, "Copying
    /// in Snapshot mode"). Only the consumer knows: the library holds no
    /// picture.
    pub snapshot: bool,
}

/// The links dialog's highlighted relay: its key, and which link actions
/// apply to it now.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct HighlightedRelay {
    pub relay: crate::PublicKey,
    pub offers: crate::Offers,
}

/// Why a command cannot run now.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Unavailable {
    /// It acts on a session and there is none.
    NoSession,
    /// A modal element is open and the command does not act over it.
    Covered,
    InAnnotationsEditorOnly,
    /// The selected session does not show the take control screen.
    NoTakeControlScreen,
    /// A relay command that acts on a relay, with none highlighted.
    NoRelay,
    /// Disconnect relay, on a relay that is not dialled.
    NotDialled,
    /// Reconnect relay, on a relay that is neither disconnected by its
    /// user nor waiting to be dialled again.
    NothingToReconnect,
    /// Answer transport prompt, on a relay whose transport plugin asks
    /// nothing.
    NoPrompt,
    /// A command that opens the annotations editor, on a host under 5
    /// rows.
    HostTooSmall,
    /// Copy selection, while its consumer holds no text selection.
    NoTextSelected,
}

/// Each reason's text, in [`Unavailable`]'s order.
const REASONS: [&str; 10] = [
    "No session selected",
    "Not while this is open",
    "Only in the annotations editor",
    "Only on the take control screen",
    "No relay highlighted",
    "The relay is not dialled",
    "The relay is already dialled",
    "No transport prompt is waiting",
    "Host too small",
    "No text selected",
];

impl fmt::Display for Unavailable {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(REASONS[*self as usize])
    }
}

/// The session a session command acts on (KEY-05): the highlighted row
/// while the sessions drawer has focus, otherwise the selected session.
/// The two commands that [send](Command::sends) a key act on the selected
/// session always.
pub(crate) fn target<'a>(
    context: &'a Context,
    selected: Option<&'a SessionAt>,
) -> Option<&'a SessionAt> {
    if context.drawer_focused {
        context.highlighted.as_ref()
    } else {
        selected
    }
}

/// What the library knows of the session a command would act on.
pub(crate) struct Situation<'a> {
    pub(crate) selected: Option<&'a SessionAt>,
    /// Whether `target` shows the take control screen.
    pub(crate) take_control_screen: &'a dyn Fn(&SessionAt) -> bool,
}

/// Whether `command` can run now, and if not, why.
pub(crate) fn availability(
    command: Command,
    context: &Context,
    situation: &Situation<'_>,
) -> Result<(), Unavailable> {
    if context.modal.is_some_and(|modal| !command.acts_over(modal)) {
        return Err(Unavailable::Covered);
    }
    within(command, context.modal)?;
    relayed(command, context)?;
    let target = if command.sends() {
        situation.selected
    } else {
        target(context, situation.selected)
    };
    targeted(command, target, situation)
        .and(sized(command, context))
        .and(copyable(command, context))
}

/// Whether there is anything for Copy selection to copy: a text selection
/// its consumer holds, or, in Snapshot mode (#1508), its whole screen.
fn copyable(command: Command, context: &Context) -> Result<(), Unavailable> {
    let nothing = !context.text_selected && !context.snapshot;
    failed(
        command == C(K::CopySelection) && nothing,
        Unavailable::NoTextSelected,
    )
}

/// Whether the host has room for what `command` opens: the annotations
/// editor needs 5 rows.
fn sized(command: Command, context: &Context) -> Result<(), Unavailable> {
    failed(
        context.too_small && command.opens_editor(),
        Unavailable::HostTooSmall,
    )
}

/// Whether a relay command applies to the relay `context`'s open links
/// dialog highlights: pair always, edit and forget to any relay, disconnect
/// to one that is dialled, reconnect to one disconnected or waiting to
/// be dialled again, and answer to one whose transport plugin asks
/// something. While the dialog is closed each can run, because it opens the
/// dialog, where its user chooses the relay (links-dialog.md, "From the
/// palette").
fn relayed(command: Command, context: &Context) -> Result<(), Unavailable> {
    let C(relayed @ (K::Edit | K::Forget | K::Disconnect | K::Reconnect | K::Answer)) = command
    else {
        return Ok(());
    };
    let Some(Modal::LinksDialog) = context.modal else {
        return Ok(());
    };
    let relay = context.relay.ok_or(Unavailable::NoRelay)?;
    offers(relay.offers, relayed)
}

/// Whether a relay that has these `offers` offers what `command` does.
fn offers(offers: crate::Offers, command: ConsumerCommand) -> Result<(), Unavailable> {
    match command {
        K::Disconnect => failed(!offers.disconnect, Unavailable::NotDialled),
        K::Reconnect => failed(!offers.reconnect, Unavailable::NothingToReconnect),
        K::Answer => failed(!offers.answer, Unavailable::NoPrompt),
        _ => Ok(()),
    }
}

/// Whether `command` can act on `target`: a session command needs one,
/// and take control needs it to show the take control screen.
fn targeted(
    command: Command,
    target: Option<&SessionAt>,
    situation: &Situation<'_>,
) -> Result<(), Unavailable> {
    let Some(id) = target else {
        return failed(command.on_session(), Unavailable::NoSession);
    };
    failed(
        command == L(A::TakeControl) && !(situation.take_control_screen)(id),
        Unavailable::NoTakeControlScreen,
    )
}

/// `reason` when `fails`.
fn failed(fails: bool, reason: Unavailable) -> Result<(), Unavailable> {
    if fails { Err(reason) } else { Ok(()) }
}

/// Revert field, whose key acts only inside the annotations editor, runs
/// only while it is open. A relay command runs while the links dialog is
/// closed too: it opens it.
fn within(command: Command, modal: Option<Modal>) -> Result<(), Unavailable> {
    let outside = modal != Some(Modal::AnnotationsEditor);
    failed(
        command.scope() == AnnotationsEditor && outside,
        Unavailable::InAnnotationsEditorOnly,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(last: u8) -> SessionAt {
        SessionAt::local(
            format!("00000000-0000-4000-8000-0000000000{last:02x}")
                .parse()
                .unwrap(),
        )
    }

    fn check(
        command: Command,
        context: &Context,
        selected: Option<&SessionAt>,
    ) -> Result<(), Unavailable> {
        let shows = |id: &SessionAt| *id == at(9);
        let situation = Situation {
            selected,
            take_control_screen: &shows,
        };
        availability(command, context, &situation)
    }

    fn open(modal: Modal) -> Context {
        Context {
            modal: Some(modal),
            ..Context::default()
        }
    }

    /// CLP-04 and KEY-11 (#1507): Copy selection is `selection.copy`, among
    /// the session commands after Copy session clipboard, which keeps its
    /// ID and name; it has no default key and can be given one. It runs
    /// only while its consumer holds a text selection, with a session
    /// selected or not, and otherwise says `No text selected`; under a
    /// modal element it is covered as any other command. A text selection
    /// makes no other command available or unavailable.
    #[test]
    fn clp_04_copy_selection_needs_a_text_selection() {
        let copy = C(K::CopySelection);
        assert_eq!(Command::by_id("selection.copy"), Some(copy));
        assert_eq!(
            (copy.id(), copy.name(), copy.scope()),
            ("selection.copy", "Copy selection", Everywhere)
        );
        assert_eq!(copy.group(), Group::Session);
        assert_eq!(copy.defaults(), &[] as &[&str]);
        let order: Vec<_> = Command::all().collect();
        let place = order.iter().position(|each| *each == copy).unwrap();
        assert_eq!(order[place - 1], L(A::Copy));
        assert_eq!(L(A::Copy).id(), "clipboard.copy");
        assert_eq!(L(A::Copy).name(), "Copy session clipboard");

        let selected = at(1);
        let none = Context::default();
        let some = Context {
            text_selected: true,
            ..Context::default()
        };
        for session in [None, Some(&selected)] {
            let refused = check(copy, &none, session);
            assert_eq!(refused, Err(Unavailable::NoTextSelected));
            assert_eq!(check(copy, &some, session), Ok(()));
        }
        assert_eq!(Unavailable::NoTextSelected.to_string(), "No text selected");
        let covered = Context {
            text_selected: true,
            ..open(Modal::Palette)
        };
        let refused = check(copy, &covered, Some(&selected));
        assert_eq!(refused, Err(Unavailable::Covered));
        for command in Command::all().filter(|each| *each != copy) {
            for session in [None, Some(&selected)] {
                let without = check(command, &none, session);
                assert_eq!(check(command, &some, session), without, "{}", command.id());
                assert_ne!(without, Err(Unavailable::NoTextSelected));
            }
        }
    }

    /// KEY-04: under each modal element only exit, the jump and the
    /// element's own commands act, and the palette over the links dialog and
    /// the key bindings screen; the focus commands act from the annotations
    /// editor alone; while a pairing runs, only exit.
    #[test]
    fn key_04_only_exit_the_jump_and_an_elements_own_commands_act_under_it() {
        let selected = at(1);
        for modal in [
            Modal::Palette,
            Modal::SessionsList,
            Modal::AnnotationsEditor,
            Modal::KeyBindings,
            Modal::Confirmation,
            Modal::LinksDialog,
            Modal::Pairing,
        ] {
            for command in Command::all() {
                let own = match modal {
                    Modal::AnnotationsEditor => {
                        [C(K::RevertField), C(K::FocusNext), C(K::FocusPrevious)].contains(&command)
                    }
                    Modal::KeyBindings => command == C(K::Palette),
                    Modal::LinksDialog => {
                        command == C(K::Palette) || command.scope() == LinksDialog
                    }
                    Modal::SessionsList => command.id() == "sessions.collapse",
                    _ => false,
                };
                let acts = command == C(K::Exit)
                    || modal != Modal::Pairing && (command == L(A::Jump) || own);
                let expected = if acts {
                    Ok(())
                } else {
                    Err(Unavailable::Covered)
                };
                let every = crate::Offers {
                    disconnect: true,
                    reconnect: true,
                    pair_again: false,
                    answer: true,
                };
                let context = Context {
                    relay: Some(HighlightedRelay {
                        relay: crate::PublicKey::from_bytes([1; 32]),
                        offers: every,
                    }),
                    ..open(modal)
                };
                let result = check(command, &context, Some(&selected));
                assert_eq!(result, expected, "{modal:?} {}", command.id());
            }
        }
    }

    /// KEY-05: a session command acts on the highlighted row while the
    /// sessions drawer has focus, otherwise on the selected session, and
    /// with neither is unavailable with `No session selected`. Send prefix
    /// and Send next key to session act on the selected session whatever has
    /// the focus.
    #[test]
    fn key_05_a_session_command_acts_on_the_highlighted_row_or_the_selected_session() {
        let (selected, highlighted) = (at(1), at(2));
        let focused = Context {
            drawer_focused: true,
            highlighted: Some(highlighted.clone()),
            ..Context::default()
        };
        assert_eq!(target(&focused, Some(&selected)), Some(&highlighted));
        assert_eq!(
            target(&Context::default(), Some(&selected)),
            Some(&selected)
        );
        let empty = Context {
            drawer_focused: true,
            ..Context::default()
        };
        assert_eq!(target(&empty, Some(&selected)), None);
        for command in Command::all() {
            let none = check(command, &Context::default(), None);
            if command.on_session() && command.scope() != AnnotationsEditor {
                assert_eq!(none, Err(Unavailable::NoSession), "{}", command.id());
                assert_eq!(none.unwrap_err().to_string(), "No session selected");
                let sends = [C(K::SendPrefix), C(K::SendKey)].contains(&command);
                let unhighlighted = if sends { Ok(()) } else { none };
                assert_eq!(check(command, &empty, Some(&selected)), unhighlighted);
                let elsewhere = if sends { none } else { Ok(()) };
                let focused = check(command, &focused, None);
                if command != L(A::TakeControl) {
                    assert_eq!(focused, elsewhere, "{}", command.id());
                }
            } else if command == C(K::CopySelection) {
                assert_eq!(none, Err(Unavailable::NoTextSelected));
            } else if command.scope() == Everywhere {
                assert_eq!(none, Ok(()), "{}", command.id());
            }
        }
        let copy = L(A::Copy);
        assert_eq!(check(copy, &focused, None), Ok(()));
    }

    /// LNK-03 and KEY-07 (Library, #1502): while the links dialog is closed
    /// every relay command is available, whatever relay it would act on,
    /// because it opens the dialog. Revert field is unavailable outside
    /// its element, with why; CTL-02 and SET-05 (Library, #1468): take control
    /// is available only on the take control screen, and elsewhere is
    /// unavailable with `Only on the take control screen`.
    #[test]
    fn an_elements_commands_need_it_open_and_take_control_its_screen() {
        let selected = at(1);
        let outside = Context::default();
        for command in [
            C(K::Pair),
            C(K::Edit),
            C(K::Disconnect),
            C(K::Reconnect),
            C(K::Answer),
            C(K::Forget),
        ] {
            assert_eq!(check(command, &outside, Some(&selected)), Ok(()));
            assert_eq!(check(command, &outside, None), Ok(()), "{}", command.id());
        }
        let revert = check(C(K::RevertField), &outside, Some(&selected));
        assert_eq!(revert, Err(Unavailable::InAnnotationsEditorOnly));
        assert_eq!(
            revert.unwrap_err().to_string(),
            "Only in the annotations editor"
        );
        let drawer = open(Modal::AnnotationsEditor);
        assert_eq!(check(C(K::RevertField), &drawer, Some(&selected)), Ok(()));
        let take = L(A::TakeControl);
        let held = check(take, &outside, Some(&selected));
        assert_eq!(held, Err(Unavailable::NoTakeControlScreen));
        assert_eq!(
            held.unwrap_err().to_string(),
            "Only on the take control screen"
        );
        assert_eq!(check(take, &outside, Some(&at(9))), Ok(()));
        assert_eq!(Unavailable::Covered.to_string(), "Not while this is open");
    }

    /// ANN-01 (pure supplement): on a host under 5 rows the commands that
    /// open the annotations editor are unavailable with `Host too small`,
    /// after `No session selected`; every other command is as before.
    #[test]
    fn ann_01_the_editors_commands_need_five_rows() {
        let small = Context {
            too_small: true,
            ..Context::default()
        };
        for command in Command::all() {
            let large = check(command, &Context::default(), Some(&at(1)));
            let refused = check(command, &small, Some(&at(1)));
            if command.opens_editor() {
                assert_eq!(large, Ok(()), "{}", command.id());
                assert_eq!(refused, Err(Unavailable::HostTooSmall), "{}", command.id());
                assert_eq!(check(command, &small, None), Err(Unavailable::NoSession));
            } else {
                assert_eq!(refused, large, "{}", command.id());
            }
        }
        assert_eq!(Unavailable::HostTooSmall.to_string(), "Host too small");
    }

    /// LNK-03 (pure supplement): in the links dialog Pair relay applies
    /// with or without a relay; Edit and Forget need one highlighted;
    /// Disconnect needs it dialled and Reconnect needs it disconnected or
    /// waiting, and Answer needs its plugin to ask something (#2406), each
    /// otherwise unavailable with why.
    #[test]
    fn lnk_03_a_relay_command_that_does_not_apply_says_why() {
        use crate::Offers;
        let dialog = |offers: Option<Offers>| Context {
            relay: offers.map(|offers| HighlightedRelay {
                relay: crate::PublicKey::from_bytes([1; 32]),
                offers,
            }),
            ..open(Modal::LinksDialog)
        };
        let dialled = Offers {
            disconnect: true,
            ..Offers::default()
        };
        let waiting = Offers {
            reconnect: true,
            ..Offers::default()
        };
        let asking = Offers {
            answer: true,
            ..Offers::default()
        };
        let reasons = |context: &Context| {
            [
                K::Pair,
                K::Edit,
                K::Forget,
                K::Disconnect,
                K::Reconnect,
                K::Answer,
            ]
            .map(|command| check(C(command), context, None).err())
        };
        let none = Some(Unavailable::NoRelay);
        assert_eq!(reasons(&dialog(None)), [None, none, none, none, none, none]);
        let not_dialled = Some(Unavailable::NotDialled);
        let dialled_already = Some(Unavailable::NothingToReconnect);
        let unasked = Some(Unavailable::NoPrompt);
        assert_eq!(
            reasons(&dialog(Some(dialled))),
            [None, None, None, None, dialled_already, unasked]
        );
        assert_eq!(
            reasons(&dialog(Some(waiting))),
            [None, None, None, not_dialled, None, unasked]
        );
        assert_eq!(
            reasons(&dialog(Some(asking))),
            [None, None, None, not_dialled, dialled_already, None]
        );
        let texts = [
            Unavailable::NoRelay,
            Unavailable::NotDialled,
            Unavailable::NothingToReconnect,
            Unavailable::NoPrompt,
        ]
        .map(|reason| reason.to_string());
        assert_eq!(
            texts,
            [
                "No relay highlighted",
                "The relay is not dialled",
                "The relay is already dialled",
                "No transport prompt is waiting"
            ]
        );
    }
}
