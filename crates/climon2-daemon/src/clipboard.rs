//! Clipboard writes (`clipboard-v1`, #476, ADR 0023): which OSC 52
//! sequences in the command's output are copies the session holds, and with
//! what text. Reads, writes aimed only at the primary selection, empty
//! writes and invalid base64 are none. The live output policy strips every
//! OSC 52 from host output whatever this decides.
use crate::status::BASE64;
use base64::Engine;
use climon2_vt::Signal;
use std::{num::NonZeroU64, sync::Arc};

/// A copy's bytes, raw and possibly not UTF-8: at least one, and no more
/// than the session's limit. Shared, so a pull in flight keeps the bytes it
/// began with when a newer copy replaces them.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Copy {
    bytes: Arc<[u8]>,
    size: NonZeroU64,
}

impl Copy {
    /// `text` as a copy, unless it is empty.
    fn new(text: Vec<u8>) -> Option<Self> {
        let size = NonZeroU64::new(text.len() as u64)?;
        Some(Self {
            bytes: text.into(),
            size,
        })
    }

    pub fn size(&self) -> NonZeroU64 {
        self.size
    }

    pub fn bytes(&self) -> Arc<[u8]> {
        Arc::clone(&self.bytes)
    }
}

/// What a clipboard write made.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Written {
    /// A copy to hold in place of the last one.
    Copy(Copy),
    /// A write larger than the session's limit: nothing is held of it.
    TooLarge,
}

/// What `observed` wrote to the clipboard, if anything: an OSC 52 write,
/// `52;<selection>;<base64>`, is a copy of its decoded bytes when they are
/// at most `limit`; a larger one, or one too long for the tokenizer to
/// hold, is too large.
pub fn copy(observed: Signal<'_>, limit: usize) -> Option<Written> {
    match observed {
        Signal::Osc { body, .. } => written(body, limit),
        Signal::ClipboardOverflow { selection } => offered(selection).then_some(Written::TooLarge),
        Signal::FullReset => None,
    }
}

fn written(body: &[u8], limit: usize) -> Option<Written> {
    let (_, data) = parts(body).filter(|(selection, _)| offered(selection))?;
    let copy = Copy::new(BASE64.decode(data).ok()?)?;
    Some(if copy.bytes.len() > limit {
        Written::TooLarge
    } else {
        Written::Copy(copy)
    })
}

/// An OSC 52 body's selection and data, if it is one.
fn parts(body: &[u8]) -> Option<(&[u8], &[u8])> {
    let rest = body.strip_prefix(b"52;")?;
    let end = rest.iter().position(|&byte| byte == b';')?;
    Some((&rest[..end], &rest[end + 1..]))
}

/// Every selection is offered, an empty one (the default) included, except
/// one aimed only at the primary selection.
fn offered(selection: &[u8]) -> bool {
    selection.iter().any(|&byte| byte != b'p') || selection.is_empty()
}

#[cfg(test)]
mod tests {
    use super::{Written, copy};
    use climon2_vt::Signal;

    /// The session's limit in these tests, in bytes.
    const LIMIT: usize = 2048;

    fn osc(body: &[u8]) -> Option<Written> {
        copy(
            Signal::Osc {
                body,
                length: body.len() + 3,
            },
            LIMIT,
        )
    }

    /// A copy of `text`, as its bytes and its size.
    fn text(text: &[u8]) -> Option<(Vec<u8>, u64)> {
        Some((text.to_vec(), text.len() as u64))
    }

    /// The bytes and size of the copy `body` makes.
    fn copied(body: &[u8]) -> Option<(Vec<u8>, u64)> {
        match osc(body)? {
            Written::Copy(copy) => Some((copy.bytes().to_vec(), copy.size().get())),
            Written::TooLarge => panic!("too large: {body:?}"),
        }
    }

    /// #476 items 3 and 4 (pure): a write's base64 is decoded, padded or
    /// not; every selection is offered, an empty one included, except one
    /// aimed only at the primary selection.
    #[test]
    fn a_write_to_any_selection_but_primary_alone_is_a_copy() {
        assert_eq!(copied(b"52;c;SGVsbG8="), text(b"Hello"));
        assert_eq!(copied(b"52;;SGk="), text(b"Hi"));
        assert_eq!(copied(b"52;s0;SGk"), text(b"Hi"));
        assert_eq!(copied(b"52;pc;AP8="), text(b"\x00\xff"));
        assert_eq!(osc(b"52;p;SGk="), None);
        assert_eq!(osc(b"52;pp;SGk="), None);
    }

    /// #476 items 2 and 3 (pure; owner decision, 2026-11-29: an empty write
    /// is ignored): a read request, invalid base64, an empty write, a write
    /// without data and any other OSC are no copy.
    #[test]
    fn reads_invalid_base64_and_other_sequences_are_no_copy() {
        for body in [
            &b"52;c;?"[..],
            b"52;c;",
            b"52;;",
            b"52;c;SGk=SGk=",
            b"52;c;SG k=",
            b"52;c;S",
            b"52;c",
            b"520;c;SGk=",
            b"7501;state=idle",
        ] {
            assert_eq!(osc(body), None, "{body:?}");
        }
        assert_eq!(copy(Signal::FullReset, LIMIT), None);
    }

    /// #476 item 3 and ADR 0023 (pure): a copy may have as many decoded
    /// bytes as the session's limit; one byte more, or a write too long to
    /// hold, is too large, unless it is aimed only at the primary
    /// selection.
    #[test]
    fn a_copy_past_the_sessions_limit_is_too_large() {
        use base64::Engine;
        let encode =
            |bytes: usize| base64::engine::general_purpose::STANDARD.encode(vec![7; bytes]);
        let at = format!("52;c;{}", encode(LIMIT));
        assert_eq!(copied(at.as_bytes()), text(&[7; LIMIT]));
        let past = format!("52;c;{}", encode(LIMIT + 1));
        assert_eq!(osc(past.as_bytes()), Some(Written::TooLarge));
        let primary = format!("52;p;{}", encode(LIMIT + 1));
        assert_eq!(osc(primary.as_bytes()), None);
        let overflow = |selection| copy(Signal::ClipboardOverflow { selection }, LIMIT);
        assert_eq!(overflow(b"c"), Some(Written::TooLarge));
        assert_eq!(overflow(b""), Some(Written::TooLarge));
        assert_eq!(overflow(b"p"), None);
    }

    /// #476 (owner decision, 2026-11-29: one base64 rule): the check the
    /// session daemon's tokenizer streams over a write too long to hold
    /// accepts exactly what the daemon decodes, for every short string of
    /// characters that matter: data, padding and an invalid one.
    #[test]
    fn the_streamed_check_agrees_with_the_decoder() {
        use base64::Engine;
        let characters = b"AQBg=!";
        let mut strings = vec![Vec::new()];
        let mut last = vec![Vec::new()];
        for _ in 0..6 {
            last = last
                .iter()
                .flat_map(|string: &Vec<u8>| {
                    characters
                        .iter()
                        .map(move |&character| [&string[..], &[character]].concat())
                })
                .collect();
            strings.extend(last.iter().cloned());
        }
        for string in strings {
            let mut scan = climon2_vt::token::Base64::default();
            string.iter().for_each(|&byte| scan.push(byte));
            let decoded = crate::status::BASE64.decode(&string).is_ok();
            assert_eq!(
                scan.valid(),
                decoded,
                "{:?}",
                string.escape_ascii().to_string()
            );
        }
    }
}
