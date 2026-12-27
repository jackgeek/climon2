//! What a consumer asks of the monitor library (ADR 0011): one closed set.
//! A consumer decodes its own device's input and sends these; the library
//! keeps the rules that belong to no device. The set has no wildcard
//! member and is not `non_exhaustive`, so a consumer that matches on it
//! fails its build when a member is added.
use crate::{SessionState, annotations::Change as Annotation, machine::SessionAt, toast::Kind};
use climon2_link::{Pin, PublicKey};

/// One action, by what it acts on: which row is chosen, what drives the
/// selected session, what the user looks at, a relay's link, the toasts,
/// or a session's annotations.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Action {
    Choose(Choice),
    Drive(Drive),
    Look(Look),
    Link(Linking),
    /// Saves the fields the change names of this session's annotations
    /// (#861): any monitor may, controlling it or not. An
    /// [`Event::Annotations`](crate::Event::Annotations) says what it came
    /// to, at once when they cannot be set now.
    Annotate(SessionAt, Annotation),
}

/// What its consumer asks of the toast queue (#859).
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Toasting {
    /// Dismisses the shown toast, in every view it is for. It acknowledges
    /// nothing. An announcement other views have yet to show goes from
    /// this one, and is shown again in those.
    Dismiss,
    /// A toast of this kind about no session, saying the text: a notice,
    /// the first-run toast or `Bell on`. One the same as a toast queued or
    /// shown is dropped. It is for the view that asks alone.
    Notice(Kind, String),
    /// A notice about the relay named first, saying the label of the state
    /// its link is now in: a link toast (#1474). Its consumer shows the
    /// relay apart from the label, and the border in the label's colour
    /// (#1492).
    Link(String, SessionState),
    /// Keys typed into this session, or text pasted, may not have arrived
    /// (#2114): what a consumer asks for when it hears
    /// [`Event::Unconfirmed`](crate::Event::Unconfirmed). One the same as a
    /// toast queued or shown is dropped, and so is one about a session
    /// without a row. It is for the view that asks alone.
    Unconfirmed(SessionAt),
    /// A layout change left the shown toast no room or no clear spot: it
    /// is erased, and shows again in full later without a second bell. With
    /// several views it goes once none of them has room.
    Requeue,
    /// An announcement saying the text, as who was paired or revoked, for
    /// these views (#1137): it interrupts any other toast, which shows
    /// again in full later without a second bell, and it is over only once
    /// each of the views still there has shown it.
    Announce(Vec<crate::HolderId>, String),
}

/// Which row is chosen, or removed.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Choice {
    /// Enter on a row (spec #73, "Enter"): selects it, and takes control
    /// of a connected one.
    Select(SessionAt),
    /// The session is shown again without its user choosing it, as after a
    /// view's connection came back (ADR 0019): it is selected, and taken
    /// back only if this view was the last of this monitor's to hold it and
    /// nobody has controlled it since. Otherwise it shows the take control screen. The
    /// terminal interface never asks for this: it takes control of every
    /// session it comes to show.
    Return(SessionAt),
    /// The user opened a view, which goes to this session because the user
    /// left off there (#1370): between [`Self::Select`] and
    /// [`Self::Return`]. It is taken from another view of this consumer's,
    /// as by a choice, and never from another client: this monitor takes
    /// control only as an automatic return does. Otherwise it shows the
    /// placeholder. The terminal interface never asks for this.
    Reopen(SessionAt),
    /// The attention jump (spec #73, "Attention jump target").
    Jump,
    /// A confirmed Delete (#117): kills the session first while its row
    /// offers that, then removes it.
    Delete(SessionAt),
    /// Ctrl+Y (#476): the active session's held clipboard copy goes to
    /// the user's clipboard, as an [`Event::Clipboard`](crate::Event::Clipboard).
    /// The active session is the row its consumer's session list highlights
    /// while the list is open, else the selected one. With none held,
    /// nothing happens.
    Copy,
}

/// What drives the selected session: its control, its application's
/// input, and its size.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Drive {
    /// Takes control of the selected session while it shows the
    /// take control screen.
    TakeControl,
    /// Application input for the current target, as opaque bytes. It is
    /// refused without control.
    ///
    /// Keys typed while a resize restores the session again are kept until
    /// it takes them, while [`crate::Monitor::typing`] says so.
    Input(Vec<u8>),
    /// A mouse report for the target taking input now. It is dropped if
    /// the target takes none, and never sent again.
    Pointer(Vec<u8>),
    /// Ctrl+Break for the target taking input now, which has no byte
    /// (#2295). It is dropped if the target takes none, refused while a
    /// [whole paste](Self::PasteWhole) still goes, does nothing where
    /// the session's console has no Ctrl+Break, and is never sent again.
    Break,
    /// One part of a paste, for the target that took input when it began.
    Paste(Paste),
    /// A whole paste, however large, for the target taking input now. It
    /// is dropped if the target takes none. It goes as the session takes
    /// it, and what is typed before all of it went is refused
    /// ([`crate::Event::Unsent`]).
    PasteWhole(Vec<u8>),
    /// The size its consumer can show changed: the selected controller is
    /// resized to it.
    Resize,
}

/// What the user looks at.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Look {
    /// Scrolls the selected session's history by rows, back when
    /// positive.
    Scroll(isize),
    /// Asks the toast queue: a dismissal, a notice or a requeue.
    Toast(Toasting),
    /// Acknowledges the selected session's attention once it is viewed.
    Acknowledge,
}

/// One part of a paste, as its consumer's device delivered it. The library
/// brackets it as the target's application asked when it began.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Paste {
    /// This part begins a paste.
    pub starts: bool,
    pub bytes: Vec<u8>,
    /// This part ends its paste.
    pub ends: bool,
}

/// What the user does to a relay's link (spec #488; the links dialog,
/// #474): pairs with a relay, or changes one already remembered. Each
/// change is made at once, and an [`Event::Link`](crate::Event::Link) says
/// what it came to.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Linking {
    /// Pairs with the relay at `address` by the PIN of its link invitation
    /// (#474, items 6 and 10): a new relay, or again with one remembered
    /// there. The pairing runs off the consumer's thread, and its outcome
    /// arrives as an event of a later step. One pairing runs at a time.
    Pair { address: String, pin: Pin },
    /// Changes the remembered relay with this key.
    Relay(PublicKey, Change),
}

/// A change to a remembered relay.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Change {
    /// Its name, address or both, with no PIN (#474, items 9 and 11): a
    /// name another relay has is refused.
    Edit {
        name: Option<String>,
        address: Option<String>,
    },
    /// Disconnect: its link closes, and it is not dialled again until it
    /// is reconnected, across restarts (#474, item 12).
    Disconnect,
    /// Reconnect: a disconnected relay, or one that waits to be dialled
    /// again, is dialled at once, skipping the rest of the wait (#477,
    /// item 11).
    Reconnect,
    /// Forgets it (#474, item 13): its link closes now, its sessions leave
    /// the list, and linking again needs a new PIN.
    Forget,
}
