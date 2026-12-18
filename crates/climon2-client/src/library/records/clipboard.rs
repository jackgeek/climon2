//! A Clipboard record as the library holds and delivers it (#476, ADR
//! 0023): the notice of a copy, or of a write too large to hold, and the
//! bytes of a pulled copy with the record that ends them. Also a pull's
//! result.
use climon2_core::{native, wire};

/// What a Clipboard record says. Only a chunk owns bytes.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(in super::super) enum Copied {
    /// News of the copy the session holds: a new copy, the copy already
    /// held when the role opened, or a write too large to hold.
    Notice(wire::CopyNotice),
    /// The next bytes of the copy a pull named, in order.
    Chunk(Box<[u8]>),
    /// Every byte of the pulled copy was sent.
    End,
}

impl From<wire::Clipboard> for Copied {
    fn from(clipboard: wire::Clipboard) -> Self {
        match clipboard {
            wire::Clipboard::Notice(notice) => Self::Notice(notice),
            wire::Clipboard::Chunk(chunk) => Self::Chunk(chunk.into_bytes().into_boxed_slice()),
            wire::Clipboard::End => Self::End,
        }
    }
}

impl Copied {
    /// The bytes it owns: a chunk's.
    pub(super) fn bytes(&self) -> u64 {
        match self {
            Self::Chunk(bytes) => bytes.len() as u64,
            Self::Notice(_) | Self::End => 0,
        }
    }

    /// The record as records of at most `chunk` bytes each: a chunk's
    /// bytes in order, any other record whole.
    pub(super) fn split(self, chunk: usize) -> Vec<Self> {
        match self {
            Self::Chunk(bytes) => bytes
                .chunks(chunk)
                .map(|part| Self::Chunk(Box::from(part)))
                .collect(),
            other => vec![other],
        }
    }

    /// Its native record, pointing into its own bytes: a notice carries
    /// its number and size, a write too large the session's limit as its
    /// size, a chunk its bytes, and an end nothing.
    pub(super) fn native(&self) -> native::Clipboard {
        let none = &[][..];
        let (kind, [number, size], bytes) = match self {
            Self::Notice(notice) => noticed(notice),
            Self::Chunk(bytes) => (native::COPY_CHUNK, [0, 0], &bytes[..]),
            Self::End => (native::COPY_END, [0, 0], none),
        };
        native::Clipboard {
            kind,
            reserved: 0,
            number,
            size,
            bytes: copied(bytes),
        }
    }
}

/// A notice's native kind, its number and size, and its bytes, which are
/// none.
fn noticed(notice: &wire::CopyNotice) -> (u32, [u64; 2], &'static [u8]) {
    let named = |copy: &wire::HeldCopy| [copy.number.get(), copy.size.get()];
    let (kind, values) = match notice {
        wire::CopyNotice::Copied(copy) => (native::COPIED, named(copy)),
        wire::CopyNotice::Held(copy) => (native::COPY_HELD, named(copy)),
        wire::CopyNotice::TooLarge(limit) => (native::COPY_TOO_LARGE, [0, limit.get()]),
    };
    (kind, values, &[])
}

/// A pull's result (`CM1_CLIPBOARD_RESULT`): the copy whose bytes follow,
/// or all zero when the session holds none.
pub(super) fn pulled(copy: Option<wire::HeldCopy>) -> native::CopyResult {
    native::CopyResult {
        held: u8::from(copy.is_some()),
        reserved: [0; 7],
        number: copy.map_or(0, |copy| copy.number.get()),
        size: copy.map_or(0, |copy| copy.size.get()),
    }
}

/// `bytes` as native bytes, with no pointer when there are none.
fn copied(bytes: &[u8]) -> native::Bytes {
    let data = if bytes.is_empty() {
        std::ptr::null()
    } else {
        bytes.as_ptr()
    };
    native::Bytes {
        data,
        length: bytes.len() as u64,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use climon2_core::wire::{CopyNotice, Counter};
    use std::num::NonZeroU64;

    fn made(number: u64, size: u64) -> Copied {
        Copied::Notice(CopyNotice::Copied(held(number, size)))
    }

    fn already(number: u64, size: u64) -> Copied {
        Copied::Notice(CopyNotice::Held(held(number, size)))
    }

    fn too_large(limit: NonZeroU64) -> Copied {
        Copied::Notice(CopyNotice::TooLarge(limit))
    }

    fn held(number: u64, size: u64) -> wire::HeldCopy {
        wire::HeldCopy {
            number: Counter::new(number).unwrap(),
            size: NonZeroU64::new(size).unwrap(),
        }
    }

    /// The kind, number, size and byte count of a native record, whose
    /// reserved field is zero.
    fn fields(record: &native::Clipboard) -> (u32, u64, u64, u64) {
        assert_eq!(record.reserved, 0);
        (record.kind, record.number, record.size, record.bytes.length)
    }

    /// ADR 0023: a notice is `CM1_COPIED` with the copy's number and size
    /// and no bytes, and `CM1_COPY_HELD` the same way for the copy held
    /// when the role opened; a write too large is `CM1_COPY_TOO_LARGE` with the
    /// session's limit as its size; a chunk is `CM1_COPY_CHUNK` pointing
    /// at its exact bytes; an end is `CM1_COPY_END` with nothing. Whatever
    /// carries no bytes has no pointer.
    #[test]
    fn each_clipboard_record_is_its_native_record() {
        let made = made(7, 300).native();
        assert_eq!(fields(&made), (native::COPIED, 7, 300, 0));
        let too_large = too_large(NonZeroU64::new(1_048_576).unwrap()).native();
        assert_eq!(
            fields(&too_large),
            (native::COPY_TOO_LARGE, 0, 1_048_576, 0)
        );
        let already = already(8, 2).native();
        assert_eq!(fields(&already), (native::COPY_HELD, 8, 2, 0));
        let end = Copied::End.native();
        assert_eq!(fields(&end), (native::COPY_END, 0, 0, 0));
        for record in [made, already, too_large, end] {
            assert!(record.bytes.data.is_null());
        }
        let bytes: Box<[u8]> = Box::from(&b"\x00\xffcopied"[..]);
        let pointer = bytes.as_ptr();
        let chunk = Copied::Chunk(bytes);
        let native = chunk.native();
        assert_eq!(fields(&native), (native::COPY_CHUNK, 0, 0, 8));
        assert_eq!(native.bytes.data, pointer);
    }

    /// ADR 0023: only a chunk owns bytes, and only a chunk is split, in
    /// order, into records of at most the size asked.
    #[test]
    fn only_a_chunk_owns_bytes_and_is_split() {
        let chunk = |bytes: &[u8]| Copied::Chunk(Box::from(bytes));
        assert_eq!(chunk(b"abcde").bytes(), 5);
        assert_eq!(chunk(b"abcde").split(5), [chunk(b"abcde")]);
        let parts = [chunk(b"ab"), chunk(b"cd"), chunk(b"e")];
        assert_eq!(chunk(b"abcde").split(2), parts);
        let limit = NonZeroU64::new(9).unwrap();
        for other in [made(1, 9), already(1, 9), too_large(limit), Copied::End] {
            assert_eq!(other.bytes(), 0);
            assert_eq!(other.clone().split(1), [other]);
        }
    }

    /// ADR 0023: a pull's result names the copy held, and is all zero when
    /// the session holds none.
    #[test]
    fn a_pull_result_names_the_copy_or_none() {
        let some = pulled(Some(held(3, 5)));
        assert_eq!((some.held, some.number, some.size), (1, 3, 5));
        let none = pulled(None);
        assert_eq!((none.held, none.number, none.size), (0, 0, 0));
        assert_eq!((some.reserved, none.reserved), ([0; 7], [0; 7]));
    }

    /// Every wire Clipboard record is held as what it says.
    #[test]
    fn a_wire_record_is_held_as_what_it_says() {
        let limit = NonZeroU64::new(2048).unwrap();
        let chunk = wire::CopyChunk::new(b"Hi".to_vec()).unwrap();
        let from = |clipboard: wire::Clipboard| Copied::from(clipboard);
        for notice in [
            CopyNotice::Copied(held(2, 4)),
            CopyNotice::Held(held(2, 4)),
            CopyNotice::TooLarge(limit),
        ] {
            assert_eq!(
                from(wire::Clipboard::Notice(notice)),
                Copied::Notice(notice)
            );
        }
        let bytes = Copied::Chunk(Box::from(&b"Hi"[..]));
        assert_eq!(from(wire::Clipboard::Chunk(chunk)), bytes);
        assert_eq!(from(wire::Clipboard::End), Copied::End);
    }
}
