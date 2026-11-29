//! The links dialog (#512; the links dialog resolution of #474): prefix+l
//! opens it over a session or over the selector. A table lists every
//! remembered relay, with a detail strip for the highlighted one and a key
//! bar: `p` pairs, `d` disconnects or `r` reconnects (whichever applies),
//! `e` edits, Del forgets, and Escape closes. Pairing asks for the address
//! and the PIN, or only the PIN for a relay that forgot this hub monitor,
//! then lets the user name a new relay. Editing changes the name and the
//! address in one form. Forgetting asks first, Cancel focused. The monitor
//! library makes each change and says what it came to; a form it refused
//! stays open with why, to try again. Nothing it receives reaches a
//! session.
mod draw;
mod field;
mod forms;

use crate::router::{Key, Routed};
use climon2_core::keys::ControlKey;
use climon2_monitor::{Change, LinkNews, Linking, RelayView};
use field::Field;
use forms::{Editing, Forgetting, Form, Naming, Pairing};

/// The links dialog: open or closed, the highlighted relay, the open form
/// and what the last change it asked for without a form came to.
pub(crate) struct LinksDialog {
    prefix: ControlKey,
    open: bool,
    /// The highlighted relay, by key, however the rows change.
    highlighted: Option<climon2_monitor::PublicKey>,
    form: Option<Form>,
    /// Why the last change asked for from the table was refused, or what
    /// the last pairing again came to.
    said: Option<String>,
}

/// What a key means in the dialog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Press<'a> {
    Cancel,
    Enter,
    Tab,
    Up,
    Down,
    Left,
    Right,
    Back,
    Forget,
    /// Typed or pasted text.
    Text(&'a [u8]),
}

/// The keys with a meaning of their own, as the host sends them: a bare
/// Escape, or with Escape as the prefix the prefix twice, cancels.
const KEYS: [(&[u8], Press<'static>); 6] = [
    (b"\x1b", Press::Cancel),
    (b"\r", Press::Enter),
    (b"\t", Press::Tab),
    (b"\x7f", Press::Back),
    (b"\x08", Press::Back),
    (b"\x1b[3~", Press::Forget),
];

/// The cursor keys, by their final byte.
const CURSOR_KEYS: [(u8, Press<'static>); 4] = [
    (b'A', Press::Up),
    (b'B', Press::Down),
    (b'C', Press::Right),
    (b'D', Press::Left),
];

/// What `input` means in the dialog: keys and pasted text, nothing else.
fn press(input: &Routed) -> Option<Press<'_>> {
    match input {
        Routed::Key(key) => pressed(key),
        Routed::Paste(pasted) => Some(Press::Text(&pasted.bytes)),
        _ => None,
    }
}

/// What `key` means in the dialog: any key without a meaning of its own
/// is text, but a keypad key.
fn pressed(key: &Key) -> Option<Press<'_>> {
    match key {
        Key::Escape => Some(Press::Cancel),
        Key::Cursor(last) => found(&CURSOR_KEYS, last),
        Key::Bytes(bytes) => found(&KEYS, &bytes.as_slice()).or(Some(Press::Text(bytes))),
        Key::Keypad(_) => None,
    }
}

fn found<T: PartialEq>(keys: &[(T, Press<'static>)], key: &T) -> Option<Press<'static>> {
    keys.iter()
        .find(|(each, _)| each == key)
        .map(|(_, press)| *press)
}

/// A key bar letter and what it does to the highlighted relay.
type Letter = fn(&mut LinksDialog, Option<&RelayView>) -> Option<Linking>;

/// The key bar's letters (#474, item 4).
const LETTERS: [(&[u8], Letter); 4] = [
    (b"p", LinksDialog::pair),
    (b"e", LinksDialog::edit),
    (b"d", LinksDialog::disconnect),
    (b"r", LinksDialog::reconnect),
];

impl LinksDialog {
    /// A closed dialog, under the configured `prefix`.
    pub(crate) fn new(prefix: ControlKey) -> Self {
        Self {
            prefix,
            open: false,
            highlighted: None,
            form: None,
            said: None,
        }
    }

    /// Prefix+l opens it on its table; while it is open it changes nothing.
    pub(crate) fn open(&mut self) {
        if !self.open {
            self.open = true;
            self.said = None;
        }
    }

    /// A selection closes it, as it closes every overlay.
    pub(crate) fn close(&mut self) {
        self.open = false;
        self.form = None;
    }

    pub(crate) fn is_open(&self) -> bool {
        self.open
    }

    /// Input while the dialog is open, with `relays` listed: the open
    /// form takes it, or the table. Returns what to ask the monitor for.
    pub(crate) fn input(&mut self, input: &Routed, relays: &[RelayView]) -> Option<Linking> {
        let press = press(input)?;
        let Some(form) = self.form.take() else {
            return self.table(press, relays);
        };
        let (form, asked) = form.press(press);
        self.form = form;
        asked
    }

    /// What a link action the dialog asked for came to: a pairing names
    /// its new relay, a change closes its form, and a refusal says why.
    pub(crate) fn heard(&mut self, news: &LinkNews) {
        let form = self.form.take();
        self.form = match (form, news) {
            (Some(Form::Pair(_)), LinkNews::Paired(paired)) => self.paired(paired),
            (Some(form), LinkNews::Changed) => form.changed(),
            (Some(form), LinkNews::Unpaired(why) | LinkNews::Refused(why)) => {
                Some(form.refused(why))
            }
            (form, news) => {
                self.said = said(news);
                form
            }
        };
    }

    /// A pairing succeeded: a new relay is named next and highlighted,
    /// and one paired with again says so.
    fn paired(&mut self, paired: &climon2_monitor::Paired) -> Option<Form> {
        self.highlighted = Some(paired.relay);
        if paired.known {
            self.said = Some(paired.to_string());
            return None;
        }
        Some(Form::Naming(Naming::new(paired)))
    }

    /// A key on the table: the highlight moves, a letter acts on the
    /// highlighted relay, Del asks to forget it, and Escape closes.
    fn table(&mut self, press: Press<'_>, relays: &[RelayView]) -> Option<Linking> {
        let highlighted = self.highlighted(relays);
        match press {
            Press::Cancel => self.open = false,
            Press::Text(text) => return self.letter(text, highlighted),
            Press::Forget => self.forget(highlighted),
            press => self.step(relays, press),
        }
        None
    }

    /// Del: asks to forget the highlighted relay.
    fn forget(&mut self, highlighted: Option<&RelayView>) {
        self.form = highlighted.map(|relay| Form::Forget(Forgetting::new(relay)));
    }

    /// A letter typed on the table.
    fn letter(&mut self, text: &[u8], highlighted: Option<&RelayView>) -> Option<Linking> {
        let (_, letter) = LETTERS.iter().find(|(each, _)| *each == text)?;
        letter(self, highlighted)
    }

    /// `p`: pairs again with a relay that forgot this hub monitor, asking
    /// only for the PIN, or else with a new relay.
    fn pair(&mut self, highlighted: Option<&RelayView>) -> Option<Linking> {
        let again = highlighted.filter(|relay| relay.offers.pair_again);
        self.form = Some(Form::Pair(again.map_or_else(Pairing::new, Pairing::again)));
        None
    }

    /// `e`: edits the highlighted relay's name and address.
    fn edit(&mut self, highlighted: Option<&RelayView>) -> Option<Linking> {
        self.form = highlighted.map(|relay| Form::Edit(Editing::new(relay)));
        None
    }

    /// `d`: disconnects the highlighted relay, at once, if that applies.
    fn disconnect(&mut self, highlighted: Option<&RelayView>) -> Option<Linking> {
        let relay = highlighted.filter(|relay| relay.offers.disconnect)?;
        Some(Linking::Relay(relay.relay, Change::Disconnect))
    }

    /// `r`: reconnects the highlighted relay, at once, if that applies.
    fn reconnect(&mut self, highlighted: Option<&RelayView>) -> Option<Linking> {
        let relay = highlighted.filter(|relay| relay.offers.reconnect)?;
        Some(Linking::Relay(relay.relay, Change::Reconnect))
    }

    /// The highlighted relay among `relays`: the first while none is, or
    /// once it has gone.
    fn highlighted<'a>(&self, relays: &'a [RelayView]) -> Option<&'a RelayView> {
        let kept = relays
            .iter()
            .find(|relay| Some(relay.relay) == self.highlighted);
        kept.or(relays.first())
    }

    /// Up and Down move the highlight one row, stopping at the ends; no
    /// other key does.
    fn step(&mut self, relays: &[RelayView], press: Press<'_>) {
        let forth = match press {
            Press::Up => false,
            Press::Down => true,
            _ => return,
        };
        let at = self.highlighted(relays);
        let index = at.map_or(0, |at| {
            relays
                .iter()
                .position(|relay| relay == at)
                .unwrap_or_default()
        });
        let index = if forth {
            index + 1
        } else {
            index.saturating_sub(1)
        };
        let moved = relays.get(index).or(at);
        self.highlighted = moved.map(|relay| relay.relay);
    }
}

/// What the table says of `news` heard with no form open.
fn said(news: &LinkNews) -> Option<String> {
    match news {
        LinkNews::Paired(paired) => Some(paired.to_string()),
        LinkNews::Unpaired(why) | LinkNews::Refused(why) => Some(why.clone()),
        LinkNews::Changed => None,
    }
}

#[cfg(test)]
mod tests;
