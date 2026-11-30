//! Clipboard copies (`clipboard-v1`, #476): pure. Under `client.clipboard`
//! `"offer"`, each session holds the last copy it reported, in memory only,
//! until a newer one replaces it, the session is removed or the monitor
//! exits; a too-large report keeps it. Every report raises a toast naming
//! the session and the size, never the text, and prefix+c hands the active
//! session's held copy to its consumer for the user's clipboard. Under
//! `"passthrough"` nothing is held and no toast shows: a copy from the
//! session on screen goes to its consumer at once, and one from any other
//! session is dropped. The copied text is never drawn, logged or kept in
//! history; how it reaches the user's clipboard is the consumer's (ADR
//! 0011): the terminal interface writes one OSC 52 sequence.

use crate::machine::{Machine, SessionAt};
use climon2_core::{config::ClipboardMode, native};
use std::collections::BTreeMap;

/// The confirmation prefix+c shows once it has written a copy: the monitor
/// cannot tell whether the host honours clipboard writes (#476 item 9).
pub(crate) const SENT: &str = "Sent to your terminal's clipboard";
/// The largest copy offered, in bytes: the release constant of the
/// protocol. A record that carries more, as a relay's can, is reported as
/// too large with none of its content (#517): each end applies its own
/// bound.
const LARGEST: u64 = 65_536;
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
    /// The copy a `CM1_CLIPBOARD` record carries, if its kind is known and
    /// it holds something: an empty copy is ignored, and one past
    /// [`LARGEST`] is too large, whoever sent it.
    pub(crate) fn of(record: &native::Clipboard) -> Option<Self> {
        match (record.kind, record.bytes.length) {
            (native::COPIED, 0) => None,
            (native::COPIED, length) if length <= LARGEST => {
                Some(Self::Text(bytes(record.bytes).into()))
            }
            (native::COPIED | native::COPY_TOO_LARGE, _) => Some(Self::TooLarge),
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
    /// The copied bytes for the user's clipboard at once: passthrough from
    /// the session on screen.
    Write(Box<[u8]>),
    Nothing,
}

/// The monitor's clipboard: its mode and each session's held copy.
pub(crate) struct Clipboard {
    mode: ClipboardMode,
    held: BTreeMap<SessionAt, Box<[u8]>>,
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
        id: &SessionAt,
        copy: Copy,
        label: &str,
        placement: Placement,
    ) -> Offered {
        // A remote session's setting is fixed on its own machine and never
        // reaches this one, and its relay is not trusted with the user's
        // clipboard: its copies are always offered (#517).
        match (self.mode, id.machine) {
            (ClipboardMode::Passthrough, Machine::Local) => passed(id, copy, placement),
            _ => self.hold(id, copy, label, placement),
        }
    }

    /// Holds a copy and says so, or says a too-large one cannot be offered.
    fn hold(&mut self, id: &SessionAt, copy: Copy, label: &str, placement: Placement) -> Offered {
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

    /// Prefix+c for `id`: its held copy, if any.
    pub(crate) fn send(&self, id: &SessionAt) -> Option<Box<[u8]>> {
        let text = self.held.get(id)?;
        tracing::info!(session = %id, bytes = text.len(), "copy sent");
        Some(text.clone())
    }

    /// `id` was removed: its copy goes.
    pub(crate) fn forget(&mut self, id: &SessionAt) {
        self.held.remove(id);
    }
}

/// `label` as a toast names a session on `machine`: a remote session's
/// is followed by the name of its machine (#476 item 5).
pub(crate) fn named(label: &str, machine: Option<&str>) -> String {
    match machine {
        Some(machine) => format!("{label} on {machine}"),
        None => label.to_owned(),
    }
}

/// Passthrough: only a copy from the session on screen reaches the host.
fn passed(id: &SessionAt, copy: Copy, placement: Placement) -> Offered {
    match (copy, placement) {
        (Copy::Text(text), Placement::OnScreen) => {
            tracing::info!(session = %id, bytes = text.len(), "copy sent");
            Offered::Write(text)
        }
        _ => Offered::Nothing,
    }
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

    fn id(suffix: u8) -> SessionAt {
        let id = format!("00000000-0000-4000-8000-0000000000{suffix:02x}");
        SessionAt::local(id.parse().unwrap())
    }

    fn sent(bytes: &[u8]) -> Option<Box<[u8]>> {
        Some(bytes.into())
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

    /// #476 items 4 and 8 (pure): a held copy is sent exactly as it was
    /// copied, every time; a session that holds none sends nothing.
    #[test]
    fn a_held_copy_is_sent_exactly_each_time() {
        let mut clipboard = offering(true);
        assert_eq!(clipboard.send(&id(1)), None);
        clipboard.offer(&id(1), text(b"Hello"), "a", Placement::OnScreen);
        assert_eq!(clipboard.send(&id(1)), sent(b"Hello"));
        assert_eq!(clipboard.send(&id(1)), sent(b"Hello"));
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
        assert_eq!(clipboard.send(&id(1)), sent(b"one"));
        assert_eq!(clipboard.send(&id(2)), sent(b"two"));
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
    /// `"passthrough"` a copy from the session on screen goes to the
    /// consumer at once, exactly, and nothing is held or toasted; a copy from any other
    /// session, the selector's highlighted one included, or a too-large
    /// report, does nothing at all.
    #[test]
    fn passthrough_writes_only_the_session_on_screen() {
        let mut clipboard = Clipboard::new(ClipboardMode::Passthrough, "Ctrl+]", true);
        assert_eq!(
            clipboard.offer(&id(1), text(b"\x00Hi\xff"), "a", Placement::OnScreen),
            Offered::Write(b"\x00Hi\xff"[..].into())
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

    fn record(kind: u32, bytes: &[u8]) -> native::Clipboard {
        native::Clipboard {
            kind,
            reserved: 0,
            bytes: native::Bytes {
                data: bytes.as_ptr(),
                length: bytes.len() as u64,
            },
        }
    }

    /// STR-07 and HOS-03 (C11, pure): the hub monitor applies its own
    /// 65,536-byte bound to a record whatever its sender says: the
    /// largest copy is held exactly, one byte more is too large with none
    /// of its content, an empty copy and an unknown kind are ignored, and
    /// a too-large report is one whatever it carries.
    #[test]
    fn a_record_is_bounded_by_the_hub_monitors_own_limit() {
        let largest = vec![b'x'; 65_536];
        assert_eq!(
            Copy::of(&record(native::COPIED, &largest)),
            Some(Copy::Text(largest.clone().into()))
        );
        let above = vec![b'x'; 65_537];
        assert_eq!(
            Copy::of(&record(native::COPIED, &above)),
            Some(Copy::TooLarge)
        );
        assert_eq!(
            Copy::of(&record(native::COPIED, b"\x00\xff")),
            Some(Copy::Text(b"\x00\xff"[..].into()))
        );
        assert_eq!(Copy::of(&record(native::COPIED, b"")), None);
        assert_eq!(
            Copy::of(&record(native::COPY_TOO_LARGE, b"")),
            Some(Copy::TooLarge)
        );
        assert_eq!(
            Copy::of(&record(native::COPY_TOO_LARGE, b"smuggled")),
            Some(Copy::TooLarge)
        );
        assert_eq!(Copy::of(&record(0, b"x")), None);
        assert_eq!(Copy::of(&record(3, b"x")), None);
    }

    /// STR-07 (#517, C11): a remote session's copy is always offered, never
    /// written at once, even where this monitor's setting is
    /// `"passthrough"`: it is held, toasted and sent only by prefix+c.
    #[test]
    fn a_remote_copy_is_offered_even_under_passthrough() {
        let relay = climon2_link::PublicKey::from_bytes([1; 32]);
        let remote = SessionAt::remote(relay, id(1).id);
        let mut clipboard = Clipboard::new(ClipboardMode::Passthrough, "Ctrl+]", true);
        assert_eq!(
            clipboard.offer(&remote, text(b"Hi"), "a on yak", Placement::OnScreen),
            toast(
                "a on yak: copied 2 B",
                Some("Ctrl+] then c sends it to your clipboard")
            )
        );
        assert_eq!(clipboard.send(&remote), sent(b"Hi"));
        assert_eq!(clipboard.send(&id(1)), None, "a local session is another");
    }

    /// #476 item 5: a local session's toast names it alone, a remote
    /// one's its machine too.
    #[test]
    fn a_remote_toast_names_its_machine() {
        assert_eq!(named("vim", None), "vim");
        assert_eq!(named("vim", Some("yak")), "vim on yak");
    }
}
