//! The binary message of a web view (web view protocol, Terminal bytes):
//! what its user typed, or what the mouse reported, on the session it
//! shows.
//!
//! It begins with the restoration number of the `show` that drew what
//! the user saw, as four bytes with the most significant first. One byte
//! follows that says what the rest is: 0 for keys, 1 for a mouse report.
//! The web monitor keeps keys that were typed while a change of size
//! restores the session again, and never a mouse report, so the page says
//! which they are and the web monitor does not guess it from the bytes.
//! Then come the bytes themselves, at least one. Anything else is a
//! protocol violation.
use crate::showing::{Kind, Typed};

/// The bytes before the input itself.
const HEAD: usize = 5;

/// What the binary message `message` says was typed. None for a protocol
/// violation.
pub(crate) fn read(message: &[u8]) -> Option<Typed> {
    let (head, bytes) = message.split_at_checked(HEAD)?;
    let (number, kind) = head.split_at(4);
    let typed = Typed {
        restoration: u32::from_be_bytes(number.try_into().ok()?),
        kind: kind_of(kind[0])?,
        bytes: bytes.to_vec(),
    };
    (!bytes.is_empty()).then_some(typed)
}

/// What the byte `kind` says the input is. None for a byte that names no
/// kind.
fn kind_of(kind: u8) -> Option<Kind> {
    [Kind::Keys, Kind::Pointer].get(usize::from(kind)).copied()
}

#[cfg(test)]
mod tests {
    // Each expectation is written from the web view protocol's "Terminal
    // bytes".
    use super::*;

    /// The protocol's example: restoration 1, keys, `ls` and Enter.
    #[test]
    fn keys_and_mouse_reports_are_read_with_their_restoration_number() {
        let typed = |restoration, kind, bytes: &[u8]| {
            Some(Typed {
                restoration,
                kind,
                bytes: bytes.to_vec(),
            })
        };
        assert_eq!(
            read(&[0, 0, 0, 1, 0, 0x6c, 0x73, 0x0d]),
            typed(1, Kind::Keys, b"ls\r")
        );
        let report = b"\x01\x02\x03\x04\x01\x1b[<0;1;1M";
        assert_eq!(
            read(report),
            typed(0x0102_0304, Kind::Pointer, b"\x1b[<0;1;1M")
        );
        let last = [0xff, 0xff, 0xff, 0xff, 0, 0];
        assert_eq!(read(&last), typed(u32::MAX, Kind::Keys, &[0]));
    }

    /// A message that is too short for its head, that carries nothing, or
    /// that names a kind there is none of is a violation.
    #[test]
    fn a_message_without_its_head_its_bytes_or_its_kind_is_a_violation() {
        assert_eq!(read(&[]), None);
        assert_eq!(read(&[0, 0, 0, 1]), None);
        assert_eq!(read(&[0, 0, 0, 1, 0]), None, "no input");
        assert_eq!(read(&[0, 0, 0, 1, 1]), None, "no report");
        for kind in 2..=u8::MAX {
            assert_eq!(read(&[0, 0, 0, 1, kind, b'a']), None, "{kind}");
        }
    }
}
