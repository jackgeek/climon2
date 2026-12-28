//! The paste a host makes of a right-click that copied (#2048;
//! docs/for-humans/behaviour/monitor/text-selection.md, "A right-click that
//! the host also pastes on"). VS Code on Windows reports the right button's
//! press and, before its release, pastes the clipboard as well. After a
//! press that copied, the first bracketed paste to begin before the release
//! is dropped whole, however the host splits its reads. No time limit is
//! involved: a release the host never reports is made up for by whatever
//! else shows that the click is over. Pure.
use crate::router::{Pasted, Routed};

/// Where a right-click that copied stands.
#[derive(Debug, Default, Eq, PartialEq)]
pub(crate) enum ClickPaste {
    /// No such click is under way: every paste is the user's.
    #[default]
    Idle,
    /// The press copied, and nothing has shown the click to be over: a
    /// paste that begins now is the host's.
    Awaited,
    /// That paste began, and is dropped through its end marker, whatever
    /// comes between its parts.
    Dropping,
}

impl ClickPaste {
    /// Learns that a right button's press asked for a copy, or `copied`
    /// nothing.
    pub(crate) fn clicked(&mut self, copied: bool) {
        if copied {
            *self = Self::Awaited;
        }
    }

    /// Whether a paste that began now would be dropped. The Escape a read
    /// ends with may then begin that paste, so it waits for its next byte.
    pub(crate) fn awaited(&self) -> bool {
        *self == Self::Awaited
    }

    /// Learns of `routed`, any host input, before it goes anywhere, and
    /// says whether it is part of the paste to drop.
    pub(crate) fn drops(&mut self, routed: &Routed) -> bool {
        if let Routed::Paste(pasted) = routed {
            return self.pasted(pasted);
        }
        if self.awaited() && over(routed) {
            *self = Self::Idle;
        }
        false
    }

    /// Whether `pasted` is dropped. No click is awaited while a paste is
    /// open, since what comes between its markers is data, so the first
    /// part heard while one is begins its paste.
    fn pasted(&mut self, pasted: &Pasted) -> bool {
        if self.awaited() {
            *self = Self::Dropping;
        }
        let dropped = *self == Self::Dropping;
        if pasted.ends {
            *self = Self::Idle;
        }
        dropped
    }
}

/// Whether `routed` shows that the click before it is over: a mouse report
/// that says so, the host losing the focus, or any key. The host gaining
/// the focus, which the click itself may bring, and its answers do not.
fn over(routed: &Routed) -> bool {
    match routed {
        Routed::Mouse(mouse) => mouse.ends_right_click(),
        Routed::Focus(focused) => !focused,
        Routed::Colour(_) | Routed::Answer(_) => false,
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::ClickPaste;
    use crate::router::{Begin, Key, Pasted, Routed, Router};
    use climon2_core::keys::{ControlKey, TakeControlKey};
    use climon2_monitor::command::{KeyMode, Keymap};

    fn router() -> Router {
        let prefix = ControlKey::from_byte(0x1d).unwrap();
        let keymap = Keymap::new(prefix, TakeControlKey::from_name("Ctrl+C").unwrap());
        Router::new(prefix, keymap, KeyMode::Direct)
    }

    /// What is left of `reads` after a right button's press that `copied`:
    /// the pasted bytes and end markers let through.
    fn left(copied: bool, reads: &[&[u8]]) -> Vec<(Vec<u8>, bool)> {
        let (mut router, mut click) = (router(), ClickPaste::default());
        click.clicked(copied);
        let mut left = Vec::new();
        for routed in reads.iter().flat_map(|read| router.read(read)) {
            let dropped = click.drops(&routed);
            if let (Routed::Paste(pasted), false) = (routed, dropped) {
                left.push((pasted.bytes, pasted.ends));
            }
        }
        left
    }

    fn whole(text: &str) -> Vec<(Vec<u8>, bool)> {
        vec![(text.as_bytes().to_vec(), true)]
    }

    const HOSTS: &[u8] = b"\x1b[200~host's\x1b[201~";
    const USERS: &[u8] = b"\x1b[200~user's\x1b[201~";
    const RELEASE: &[u8] = b"\x1b[<2;5;5m";

    /// CLP-04 (pure supplement, #2048): the paste between a right button's
    /// press that copied and its release is dropped whole wherever the
    /// reads split it, and the paste after the release is not.
    #[test]
    fn clp_04_a_paste_before_the_release_is_dropped_however_it_is_split() {
        let bytes = [HOSTS, RELEASE].concat();
        for first in 0..bytes.len() {
            for second in first..bytes.len() {
                let reads = [&bytes[..first], &bytes[first..second], &bytes[second..]];
                let reads = [&reads[..], &[USERS]].concat();
                assert_eq!(left(true, &reads), whole("user's"), "{first} {second}");
            }
        }
        // The same bytes one at a time.
        let mut single: Vec<&[u8]> = bytes.chunks(1).collect();
        single.push(USERS);
        assert_eq!(left(true, &single), whole("user's"));
    }

    /// CLP-04 (pure supplement, #2048): a right-click that copied nothing
    /// leaves the paste before its release as it is, and one that copied
    /// drops one paste, not a second.
    #[test]
    fn clp_04_only_a_click_that_copied_drops_a_paste_and_only_one() {
        assert_eq!(left(false, &[HOSTS, RELEASE]), whole("host's"));
        assert_eq!(left(true, &[HOSTS, USERS]), whole("user's"));
    }

    /// CLP-04 (pure supplement, #2048): a paste that began before the
    /// release is dropped through its end marker, though the release, a
    /// key or the loss of the focus comes between its parts.
    #[test]
    fn clp_04_a_paste_begun_before_the_release_is_dropped_whole_after_it() {
        let part = |begin, ends| {
            Routed::Paste(Pasted {
                begin,
                bytes: b"part".to_vec(),
                ends,
            })
        };
        for begin in [Begin::Started, Begin::Prefixed(0x1d)] {
            let mut click = ClickPaste::default();
            click.clicked(true);
            assert!(click.awaited());
            assert!(click.drops(&part(begin, false)));
            assert!(!click.awaited());
            let release = router().read(RELEASE).remove(0);
            for between in [release, Routed::Key(Key::Escape), Routed::Focus(false)] {
                assert!(!click.drops(&between), "only the paste is dropped");
                assert!(click.drops(&part(Begin::Continued, false)));
            }
            assert!(click.drops(&part(Begin::Continued, true)));
            assert!(!click.drops(&part(Begin::Started, true)));
        }
    }

    /// CLP-04 (pure supplement, #2048): where the host never reports the
    /// release, whatever shows that the click is over ends the wait, so a
    /// later paste arrives whole: another press, motion with no button
    /// held, the loss of the focus, or a key. What may come within the
    /// click does not: the pointer moving with a button held, another
    /// button's release, the wheel, and the host gaining the focus or
    /// answering a query.
    #[test]
    fn clp_04_without_a_release_whatever_ends_the_click_ends_the_wait() {
        let over: [&[u8]; 8] = [
            b"\x1b[<0;5;5M",
            b"\x1b[<2;5;5M",
            b"\x1b[<35;5;5M",
            b"\x1b[<6;5;5m",
            b"\x1b[O",
            b"k",
            b"\x1b[A",
            b"\x10",
        ];
        for ends in over {
            assert_eq!(left(true, &[ends, USERS]), whole("user's"), "{ends:?}");
        }
        let within: [&[u8]; 7] = [
            b"\x1b[<34;5;6M",
            b"\x1b[<32;5;6M",
            b"\x1b[<0;5;5m",
            b"\x1b[<64;5;5M",
            b"\x1b[I",
            b"\x1b]11;rgb:0000/0000/0000\x07",
            b"\x1b[?62c",
        ];
        for keeps in within {
            assert_eq!(left(true, &[keeps, HOSTS]), [], "{keeps:?}");
        }
    }
}
