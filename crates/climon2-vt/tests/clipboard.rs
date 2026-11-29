//! #476: the session daemon observes OSC 52 clipboard writes, up to their
//! own bound, before the live output policy strips them.
mod support;

use climon2_vt::{
    Signal,
    token::{CLIPBOARD_BODY, MAX_BODY},
};
use std::time::Instant;
use support::*;

/// One observed signal, owned.
#[derive(Debug, PartialEq, Eq)]
enum Observed {
    Osc(Vec<u8>),
    ClipboardOverflow(Vec<u8>),
    FullReset,
}

/// What feeding `reads` in order showed: the signals observed, the live
/// output and how many tokens were dropped.
fn observed(reads: &[&[u8]]) -> (Vec<Observed>, Vec<u8>, u32) {
    let mut vt = vt(5, 1, 10);
    let mut seen = Vec::new();
    let mut live = Vec::new();
    let mut dropped = 0;
    for read in reads {
        let fed = vt.feed_observed(read, Instant::now(), |_, signal, _| {
            seen.push(match signal {
                Signal::Osc { body, .. } => Observed::Osc(body.to_vec()),
                Signal::ClipboardOverflow { selection } => {
                    Observed::ClipboardOverflow(selection.to_vec())
                }
                Signal::FullReset => Observed::FullReset,
            });
        });
        live.extend(fed.live);
        dropped += fed.dropped;
    }
    (seen, live, dropped)
}

/// An OSC 52 write with `data` base64 characters, `A` each.
fn write(selection: &[u8], data: usize) -> Vec<u8> {
    let mut bytes = b"\x1b]52;".to_vec();
    bytes.extend_from_slice(selection);
    bytes.push(b';');
    bytes.resize(bytes.len() + data, b'A');
    bytes.push(0x07);
    bytes
}

/// STA-03 and #476 (crate case): a clipboard write longer than every other
/// control string may be, split across reads, is observed once by its whole
/// body when its last read completes it, and never reaches live output.
#[test]
fn a_long_clipboard_write_split_across_reads_is_observed_once_and_stripped() {
    let long = write(b"c", CLIPBOARD_BODY - 5);
    assert_eq!(long.len(), 2 + CLIPBOARD_BODY + 1);
    let (first, rest) = long.split_at(MAX_BODY);
    let (seen, live, dropped) = observed(&[b"a", first, rest, b"b"]);
    assert_eq!(seen, [Observed::Osc(long[2..long.len() - 1].to_vec())]);
    assert_eq!(live, b"ab");
    assert_eq!(dropped, 0);
}

/// #476 (crate case): past the clipboard bound, a write of valid base64 is
/// observed as an overflow carrying only its selection, dropped from the
/// engine and the live output; the text after it still arrives.
#[test]
fn a_clipboard_write_past_its_bound_is_observed_as_an_overflow() {
    let past = write(b"s0", CLIPBOARD_BODY / 4 * 4 + 4);
    let (seen, live, dropped) = observed(&[&past, b"b"]);
    assert_eq!(seen, [Observed::ClipboardOverflow(b"s0".to_vec())]);
    assert_eq!(live, b"b");
    assert_eq!(dropped, 1);
}

/// A session's virtual terminal with clipboard writes passed through.
fn passing() -> climon2_vt::Vt {
    climon2_vt::Vt::new(
        climon2_vt::Geometry::for_host(5, 1).unwrap(),
        climon2_vt::VtConfig {
            max_history_rows: 10,
            default_title: TITLE.into(),
            clipboard: climon2_vt::ClipboardWrites::Passed,
        },
    )
}

/// #476 (owner decision, 2026-11-29: `client.clipboard` "passthrough"):
/// under passthrough a clipboard write reaches live output exactly as the
/// command wrote it, a long one and one to the primary selection included;
/// a read, an overflow and every other OSC stay stripped. By default every
/// clipboard write is stripped.
#[test]
fn passthrough_forwards_clipboard_writes_and_strips_reads() {
    let long = write(b"c", CLIPBOARD_BODY - 5);
    let writes: [&[u8]; 3] = [b"\x1b]52;c;SGk=\x07", b"\x1b]52;p;SGk=\x1b\\", &long];
    let others: [&[u8]; 4] = [
        b"\x1b]52;c;?\x07",
        b"\x1b]52;c\x07",
        b"\x1b]7501;state=idle\x07",
        &write(b"c", CLIPBOARD_BODY / 4 * 4 + 4),
    ];
    let mut passed = passing();
    for bytes in writes {
        assert_eq!(passed.feed(bytes, Instant::now()).live, bytes);
    }
    for bytes in others {
        assert_eq!(passed.feed(bytes, Instant::now()).live, b"");
    }
    let mut stripping = vt(5, 1, 10);
    for bytes in writes {
        assert_eq!(stripping.feed(bytes, Instant::now()).live, b"");
    }
}
