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
