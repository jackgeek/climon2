//! Clipboard copies (`clipboard-v1`, #476): pure. Under `client.clipboard`
//! `"offer"`, each session holds the last copy it reported, in memory only,
//! until a newer one replaces it, the session is removed or the monitor
//! exits; a too-large report keeps it. Every report raises a toast naming
//! the session and the size, never the text, and prefix+c sends the active
//! session's held copy to the host as one OSC 52 write to its clipboard.
//! Under `"passthrough"` nothing is held and no toast shows: a copy from
//! the session on screen is written to the host at once, and one from any
//! other session is dropped. Nothing else ever writes a clipboard sequence,
//! and the copied text is never drawn, logged or kept in history.

use base64::{Engine, engine::general_purpose::STANDARD};
use climon2_core::{SessionId, config::ClipboardMode, native};
use std::collections::BTreeMap;

/// The confirmation prefix+c shows once it has written a copy: the monitor
/// cannot tell whether the host honours clipboard writes (#476 item 9).
pub(crate) const SENT: &str = "Sent to your terminal's clipboard";
/// The bound past which a copy is too large to offer, as the toast says.
const TOO_LARGE: &str = "copy too large to offer (over 64 KiB)";
const PREVIOUS: &str = "the previous copy is still available";

/// One clipboard report a session's client delivered.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Copy {
    /// The copied bytes, exactly: possibly not UTF-8.
    Text(Box<[u8]>),
    TooLarge,
}

impl Copy {
    /// The copy a `CM1_CLIPBOARD` record carries, if its kind is known.
    pub(crate) fn of(record: &native::Clipboard) -> Option<Self> {
        match record.kind {
            native::COPIED => Some(Self::Text(bytes(record.bytes).into())),
            native::COPY_TOO_LARGE => Some(Self::TooLarge),
            _ => None,
        }
    }
}

/// A delivered record's bytes, valid until its delivery is released.
fn bytes(bytes: native::Bytes) -> Vec<u8> {
    if bytes.data.is_null() {
        return Vec::new();
    }
    // SAFETY: a nonnull buffer covers its length until the delivery's release.
    unsafe { std::slice::from_raw_parts(bytes.data, bytes.length as usize) }.to_vec()
}

/// Where a copy's session is when its report arrives.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Placement {
    /// Selected and shown, with no session list over it.
    OnScreen,
    /// The session list's highlighted row.
    Highlighted,
    Elsewhere,
}

/// What a report does.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Offered {
    /// A toast: its first line, and the line under it, if any.
    Toast {
        label: String,
        hint: Option<String>,
    },
    /// Bytes for the host at once: passthrough from the session on screen.
    Write(Vec<u8>),
    Nothing,
}

/// The monitor's clipboard: its mode and each session's held copy.
pub(crate) struct Clipboard {
    mode: ClipboardMode,
    held: BTreeMap<SessionId, Box<[u8]>>,
    /// How the prefix reads in a hint (`Ctrl+]`).
    prefix: String,
    hints: bool,
}

impl Clipboard {
    pub(crate) fn new(mode: ClipboardMode, prefix: &str, hints: bool) -> Self {
        Self {
            mode,
            held: BTreeMap::new(),
            prefix: prefix.to_owned(),
            hints,
        }
    }

    /// `id`, labelled `label` and placed at `placement`, reported `copy`.
    pub(crate) fn offer(
        &mut self,
        id: &SessionId,
        copy: Copy,
        label: &str,
        placement: Placement,
    ) -> Offered {
        match self.mode {
            ClipboardMode::Offer => self.hold(id, copy, label, placement),
            ClipboardMode::Passthrough => passed(id, copy, placement),
        }
    }

    /// Holds a copy and says so, or says a too-large one cannot be offered.
    fn hold(&mut self, id: &SessionId, copy: Copy, label: &str, placement: Placement) -> Offered {
        match copy {
            Copy::Text(text) => {
                tracing::info!(session = %id, bytes = text.len(), "copy offered");
                let label = format!("{label}: copied {}", size(text.len()));
                self.held.insert(id.clone(), text);
                Offered::Toast {
                    label,
                    hint: self.hints.then(|| self.sending(placement)),
                }
            }
            Copy::TooLarge => {
                tracing::info!(session = %id, "copy too large to offer");
                Offered::Toast {
                    label: format!("{label}: {TOO_LARGE}"),
                    hint: self.held.contains_key(id).then(|| PREVIOUS.to_owned()),
                }
            }
        }
    }

    /// How to send a copy from a session at `placement`.
    fn sending(&self, placement: Placement) -> String {
        let prefix = &self.prefix;
        match placement {
            Placement::Elsewhere => format!("select it and press {prefix} then c"),
            _ => format!("{prefix} then c sends it to your clipboard"),
        }
    }

    /// Prefix+c for `id`: its held copy as one clipboard write, if any.
    pub(crate) fn send(&self, id: &SessionId) -> Option<Vec<u8>> {
        let text = self.held.get(id)?;
        tracing::info!(session = %id, bytes = text.len(), "copy sent");
        Some(write(text))
    }

    /// `id` was removed: its copy goes.
    pub(crate) fn forget(&mut self, id: &SessionId) {
        self.held.remove(id);
    }
}

/// Passthrough: only a copy from the session on screen reaches the host.
fn passed(id: &SessionId, copy: Copy, placement: Placement) -> Offered {
    match (copy, placement) {
        (Copy::Text(text), Placement::OnScreen) => {
            tracing::info!(session = %id, bytes = text.len(), "copy sent");
            Offered::Write(write(&text))
        }
        _ => Offered::Nothing,
    }
}

/// One OSC 52 write of `text` to the host's clipboard, ended by BEL.
fn write(text: &[u8]) -> Vec<u8> {
    format!("\x1b]52;c;{}\x07", STANDARD.encode(text)).into_bytes()
}

/// A copy's size as a toast shows it: bytes below 1 KiB, then KiB to one
/// decimal place, without it for a whole number.
fn size(bytes: usize) -> String {
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let tenths = (bytes * 10 + 512) / 1024;
    match tenths % 10 {
        0 => format!("{} KiB", tenths / 10),
        tenth => format!("{}.{tenth} KiB", tenths / 10),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(suffix: u8) -> SessionId {
        format!("00000000-0000-4000-8000-0000000000{suffix:02x}")
            .parse()
            .unwrap()
    }

    fn text(bytes: &[u8]) -> Copy {
        Copy::Text(bytes.into())
    }

    fn offering(hints: bool) -> Clipboard {
        Clipboard::new(ClipboardMode::Offer, "Ctrl+]", hints)
    }

    fn toast(label: &str, hint: Option<&str>) -> Offered {
        Offered::Toast {
            label: label.into(),
            hint: hint.map(str::to_owned),
        }
    }

    /// #476 items 4 and 8 (pure; owner decision, 2026-11-29: the write ends
    /// with BEL): a held copy is one OSC 52 write to the clipboard, its text
    /// base64 encoded, every time it is sent; a session that holds none
    /// sends nothing.
    #[test]
    fn a_held_copy_is_sent_as_one_clipboard_write_each_time() {
        let mut clipboard = offering(true);
        assert_eq!(clipboard.send(&id(1)), None);
        clipboard.offer(&id(1), text(b"Hello"), "a", Placement::OnScreen);
        let sent = Some(b"\x1b]52;c;SGVsbG8=\x07".to_vec());
        assert_eq!(clipboard.send(&id(1)), sent);
        assert_eq!(clipboard.send(&id(1)), sent);
        assert_eq!(clipboard.send(&id(2)), None);
    }

    /// #476 item 6 (pure; owner decisions, 2026-11-29: each session holds
    /// its last copy, and a too-large report keeps it): a newer copy
    /// replaces the session's own, never another session's; a too-large
    /// report replaces nothing; a removed session's copy is gone.
    #[test]
    fn each_session_holds_its_last_copy_until_it_is_removed() {
        let mut clipboard = offering(true);
        let other = Placement::Elsewhere;
        clipboard.offer(&id(1), text(b"\x00\xff"), "a", other);
        clipboard.offer(&id(2), text(b"two"), "b", other);
        clipboard.offer(&id(1), text(b"one"), "a", other);
        clipboard.offer(&id(1), Copy::TooLarge, "a", other);
        assert_eq!(clipboard.send(&id(1)), Some(b"\x1b]52;c;b25l\x07".to_vec()));
        assert_eq!(clipboard.send(&id(2)), Some(b"\x1b]52;c;dHdv\x07".to_vec()));
        clipboard.forget(&id(1));
        assert_eq!(clipboard.send(&id(1)), None);
        assert!(clipboard.send(&id(2)).is_some());
        clipboard.offer(&id(3), Copy::TooLarge, "c", other);
        assert_eq!(clipboard.send(&id(3)), None);
    }

    /// #476 items 5 and 7 (pure; owner decision, 2026-11-29, the toast
    /// wording): a copy's toast names the session and the size, never the
    /// text, and says how to send it: with prefix+c from the active
    /// session, on screen or highlighted, or by selecting another one
    /// first. A too-large report says so, and that the previous copy is
    /// still available only when one is. With key hints off the key hints
    /// go; the previous copy's note stays.
    #[test]
    fn toasts_name_the_session_and_size_never_the_text() {
        let mut clipboard = offering(true);
        let sending = "Ctrl+] then c sends it to your clipboard";
        assert_eq!(
            clipboard.offer(&id(1), text(b"secret"), "Copilot", Placement::OnScreen),
            toast("Copilot: copied 6 B", Some(sending))
        );
        assert_eq!(
            clipboard.offer(&id(4), text(b"secret"), "Copilot", Placement::Highlighted),
            toast("Copilot: copied 6 B", Some(sending))
        );
        let selecting = "select it and press Ctrl+] then c";
        let large = vec![b'x'; 1_229];
        assert_eq!(
            clipboard.offer(&id(2), text(&large), "Claude", Placement::Elsewhere),
            toast("Claude: copied 1.2 KiB", Some(selecting))
        );
        let too_large = "Claude: copy too large to offer (over 64 KiB)";
        let previous = "the previous copy is still available";
        assert_eq!(
            clipboard.offer(&id(2), Copy::TooLarge, "Claude", Placement::Elsewhere),
            toast(too_large, Some(previous))
        );
        assert_eq!(
            clipboard.offer(&id(3), Copy::TooLarge, "Claude", Placement::OnScreen),
            toast(too_large, None)
        );
        let mut quiet = offering(false);
        let largest = vec![b'x'; 65_536];
        assert_eq!(
            quiet.offer(&id(1), text(&largest), "a", Placement::OnScreen),
            toast("a: copied 64 KiB", None)
        );
        assert_eq!(
            quiet.offer(&id(1), Copy::TooLarge, "a", Placement::OnScreen),
            toast("a: copy too large to offer (over 64 KiB)", Some(previous))
        );
    }

    /// #476 sizes: bytes below 1 KiB, then KiB to one decimal place, a
    /// whole number without one.
    #[test]
    fn sizes_are_bytes_then_kib() {
        let sizes = [
            (1, "1 B"),
            (1_023, "1023 B"),
            (1_024, "1 KiB"),
            (1_536, "1.5 KiB"),
            (65_536, "64 KiB"),
        ];
        for (bytes, shown) in sizes {
            assert_eq!(size(bytes), shown);
        }
    }

    /// #476 (owner decision, 2026-11-29: passthrough): under
    /// `"passthrough"` a copy from the session on screen is written to the
    /// host at once, and nothing is held or toasted; a copy from any other
    /// session, the selector's highlighted one included, or a too-large
    /// report, does nothing at all.
    #[test]
    fn passthrough_writes_only_the_session_on_screen() {
        let mut clipboard = Clipboard::new(ClipboardMode::Passthrough, "Ctrl+]", true);
        assert_eq!(
            clipboard.offer(&id(1), text(b"Hi"), "a", Placement::OnScreen),
            Offered::Write(b"\x1b]52;c;SGk=\x07".to_vec())
        );
        for placement in [Placement::Elsewhere, Placement::Highlighted] {
            assert_eq!(
                clipboard.offer(&id(2), text(b"Hi"), "b", placement),
                Offered::Nothing
            );
        }
        assert_eq!(
            clipboard.offer(&id(1), Copy::TooLarge, "a", Placement::OnScreen),
            Offered::Nothing
        );
        assert_eq!(clipboard.send(&id(1)), None);
    }
}
