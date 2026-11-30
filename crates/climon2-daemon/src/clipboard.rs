//! Clipboard writes (`clipboard-v1`, #476): which OSC 52 sequences in the
//! command's output are copies the session offers, and with what text.
//! Reads, writes aimed only at the primary selection, empty writes and
//! invalid base64 are none. The live output policy strips every OSC 52 from
//! host output whatever this decides.
use crate::status::BASE64;
use base64::Engine;
use climon2_core::wire::{Clipboard, Copied};
use climon2_vt::Signal;

/// The Clipboard report `observed` makes, if any: an OSC 52 write,
/// `52;<selection>;<base64>`, offers its decoded bytes, raw and possibly not
/// UTF-8, up to [`Clipboard::MAX_BYTES`]; a larger one, or one too long for
/// the tokenizer to hold, is too large.
pub fn copy(observed: Signal<'_>) -> Option<Clipboard> {
    match observed {
        Signal::Osc { body, .. } => written(body),
        Signal::ClipboardOverflow { selection } => {
            offered(selection).then_some(Clipboard::TooLarge)
        }
        Signal::FullReset => None,
    }
}

fn written(body: &[u8]) -> Option<Clipboard> {
    let (_, data) =
        parts(body).filter(|(selection, data)| offered(selection) && !data.is_empty())?;
    let text = BASE64.decode(data).ok()?;
    Some(Copied::new(text).map_or(Clipboard::TooLarge, Clipboard::Copy))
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
    use super::copy;
    use climon2_core::wire::{Clipboard, Copied};
    use climon2_vt::Signal;

    fn osc(body: &[u8]) -> Option<Clipboard> {
        copy(Signal::Osc {
            body,
            length: body.len() + 3,
        })
    }

    fn text(text: &[u8]) -> Option<Clipboard> {
        Copied::new(text.to_vec()).map(Clipboard::Copy)
    }

    /// #476 items 3 and 4 (pure): a write's base64 is decoded, padded or
    /// not; every selection is offered, an empty one included, except one
    /// aimed only at the primary selection.
    #[test]
    fn a_write_to_any_selection_but_primary_alone_is_a_copy() {
        assert_eq!(osc(b"52;c;SGVsbG8="), text(b"Hello"));
        assert_eq!(osc(b"52;;SGk="), text(b"Hi"));
        assert_eq!(osc(b"52;s0;SGk"), text(b"Hi"));
        assert_eq!(osc(b"52;pc;AP8="), text(b"\x00\xff"));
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
        assert_eq!(copy(Signal::FullReset), None);
    }

    /// #476 item 3 (pure): a copy may be 65,536 decoded bytes; one byte more,
    /// or a write too long to hold, is too large, unless it is aimed only at
    /// the primary selection.
    #[test]
    fn a_copy_past_65536_bytes_is_too_large() {
        use base64::Engine;
        let encode =
            |bytes: usize| base64::engine::general_purpose::STANDARD.encode(vec![7; bytes]);
        let at = format!("52;c;{}", encode(65_536));
        assert_eq!(osc(at.as_bytes()), text(&[7; 65_536]));
        let past = format!("52;c;{}", encode(65_537));
        assert_eq!(osc(past.as_bytes()), Some(Clipboard::TooLarge));
        let primary = format!("52;p;{}", encode(65_537));
        assert_eq!(osc(primary.as_bytes()), None);
        let overflow = |selection| copy(Signal::ClipboardOverflow { selection });
        assert_eq!(overflow(b"c"), Some(Clipboard::TooLarge));
        assert_eq!(overflow(b""), Some(Clipboard::TooLarge));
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
