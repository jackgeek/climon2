//! Daemon wire revision 1, `clipboard-v1` (ADR 0023): Clipboard `0x4e`, the
//! binary server message that says what copy the session daemon holds and
//! carries a pulled copy in chunks, and Pull clipboard `0x3c`, the request
//! that fetches it. Expected bytes come from the wire reference's pages.
use climon2_core::wire::{
    Clipboard, ControlRecord, CopyChunk, CopyNotice, Counter, FatalCode, Frame, HeldCopy, Outcome,
    PullClipboard, Request, Response, ServerMessage, Success, defines,
};
use std::num::NonZeroU64;

const CLIPBOARD: u8 = 0x4e;
const PULL: u8 = 0x3c;
const RESPONSE: u8 = 0x40;

fn decoded(body: &[u8]) -> Result<ServerMessage, FatalCode> {
    ServerMessage::from_frame(&Frame::new(CLIPBOARD, body.to_vec()))
}

fn held(number: u64, size: u64) -> HeldCopy {
    HeldCopy {
        number: Counter::new(number).unwrap(),
        size: NonZeroU64::new(size).unwrap(),
    }
}

fn round_trips(message: Clipboard, body: &[u8]) {
    let frame = Frame::new(CLIPBOARD, body.to_vec());
    assert_eq!(message.to_frame(), frame);
    assert_eq!(
        ServerMessage::from_frame(&frame),
        Ok(ServerMessage::Clipboard(message))
    );
}

/// ADR 0023 (codec case): the notice of a new copy is kind `01`, then the
/// copy number and the size, each a nonzero big-endian u64, at both
/// bounds; the notice of the copy held when the connection opened is kind
/// `05` with the same two; a too-large notice is kind `02` and the
/// session's limit the same way. None carries a copy's bytes.
#[test]
fn a_notice_names_a_copy_by_number_and_size_never_by_value() {
    round_trips(
        Clipboard::Notice(CopyNotice::Copied(held(1, 1))),
        &[1, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 1],
    );
    round_trips(
        Clipboard::Notice(CopyNotice::Copied(held(0x0102_0304_0506_0708, 67_108_864))),
        &[1, 1, 2, 3, 4, 5, 6, 7, 8, 0, 0, 0, 0, 4, 0, 0, 0],
    );
    round_trips(
        Clipboard::Notice(CopyNotice::Copied(held(u64::MAX, u64::MAX))),
        &[&[1][..], &[0xff; 16]].concat(),
    );
    round_trips(
        Clipboard::Notice(CopyNotice::Held(held(2, 3))),
        &[5, 0, 0, 0, 0, 0, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 3],
    );
    round_trips(
        Clipboard::Notice(CopyNotice::Held(held(u64::MAX, u64::MAX))),
        &[&[5][..], &[0xff; 16]].concat(),
    );
    round_trips(
        Clipboard::Notice(CopyNotice::TooLarge(NonZeroU64::new(1_048_576).unwrap())),
        &[2, 0, 0, 0, 0, 0, 0x10, 0, 0],
    );
    round_trips(
        Clipboard::Notice(CopyNotice::TooLarge(NonZeroU64::MAX)),
        &[&[2][..], &[0xff; 8]].concat(),
    );
}

/// ADR 0023 (codec case): a chunk is kind `03` and its bytes, any bytes at
/// all and up to 65,535 of them; the end is kind `04` alone.
#[test]
fn a_chunk_carries_its_bytes_and_the_end_carries_none() {
    let every_byte: Vec<u8> = (0..=255).collect();
    let largest = vec![b'x'; 65_535];
    for text in [&b"Hello"[..], b"\x00", b"\xc0\xaf", &every_byte, &largest] {
        let chunk = CopyChunk::new(text.to_vec()).unwrap();
        assert_eq!(chunk.bytes(), text);
        assert_eq!(chunk.clone().into_bytes(), text);
        round_trips(Clipboard::Chunk(chunk), &[&[3][..], text].concat());
    }
    round_trips(Clipboard::End, &[4]);
    assert_eq!(Clipboard::CHUNK_BYTES, 65_535);
}

/// ADR 0023 (codec case): no chunk is empty or past the bound, so neither
/// can be built, and every body that is not one of the five forms is an
/// invalid record: empty, an unknown kind, a notice with a zero, a short
/// or a long integer, an empty or oversized chunk, an end with bytes.
#[test]
fn every_other_body_is_an_invalid_record() {
    assert_eq!(CopyChunk::new(Vec::new()), None);
    assert_eq!(CopyChunk::new(vec![0; 65_536]), None);
    let oversized = [&[3][..], &[0; 65_536]].concat();
    let word = |value: u8| [0, 0, 0, 0, 0, 0, 0, value];
    let notice = |kind: u8, words: &[[u8; 8]]| [&[kind][..], &words.concat()].concat();
    let bodies = [
        vec![],
        vec![0],
        vec![6],
        vec![0xff, 1],
        vec![1],
        notice(1, &[word(1)]),
        notice(1, &[word(0), word(1)]),
        notice(1, &[word(1), word(0)]),
        notice(1, &[word(1), word(1), word(1)]),
        [notice(1, &[word(1), word(1)]), vec![0]].concat(),
        notice(1, &[word(1), word(1)])[..16].to_vec(),
        vec![2],
        notice(2, &[word(0)]),
        notice(2, &[word(1), word(1)]),
        notice(2, &[word(1)])[..8].to_vec(),
        vec![3],
        oversized,
        vec![4, 0],
        vec![5],
        notice(5, &[word(1)]),
        notice(5, &[word(0), word(1)]),
        notice(5, &[word(1), word(0)]),
        notice(5, &[word(1), word(1), word(1)]),
    ];
    for body in bodies {
        assert_eq!(decoded(&body), Err(FatalCode::InvalidRecord), "{body:?}");
    }
}

/// ADR 0023: revision 1 defines Clipboard as a server message and Pull
/// clipboard as a request, so each sent the other way is `wrong_direction`.
#[test]
fn clipboard_is_a_server_message_and_pull_clipboard_a_request() {
    assert!(defines(CLIPBOARD));
    assert!(defines(PULL));
    assert_eq!(
        Request::from_frame(&Frame::new(CLIPBOARD, vec![4])),
        Err(FatalCode::WrongDirection)
    );
    assert_eq!(
        ServerMessage::from_frame(&Frame::new(PULL, br#"{"request_id":"1"}"#.to_vec())),
        Err(FatalCode::WrongDirection)
    );
}

/// ADR 0023 (codec case): Pull clipboard is its request ID alone, which
/// its Response echoes; any other member, a missing or a malformed ID is
/// refused.
#[test]
fn pull_clipboard_is_its_request_id_alone() {
    let request = PullClipboard {
        request_id: Counter::new(12).unwrap(),
    };
    let frame = Frame::new(PULL, br#"{"request_id":"12"}"#.to_vec());
    assert_eq!(request.to_frame(), frame);
    let decoded = Request::from_frame(&frame).unwrap();
    assert_eq!(decoded, Request::PullClipboard(request));
    assert_eq!(decoded.request_id(), request.request_id);
    for (body, code) in [
        (&br#"{}"#[..], FatalCode::InvalidRecord),
        (
            br#"{"request_id":"1","copy":null}"#,
            FatalCode::InvalidRecord,
        ),
        (br#"{"request_id":"0"}"#, FatalCode::InvalidRequestId),
        (br#"{"request_id":1}"#, FatalCode::InvalidRequestId),
        (br#"["1"]"#, FatalCode::InvalidRecord),
    ] {
        let frame = Frame::new(PULL, body.to_vec());
        assert_eq!(Request::from_frame(&frame), Err(code), "{body:?}");
    }
}

fn answer(result: &str) -> Result<ServerMessage, FatalCode> {
    let body = format!(r#"{{"request_id":"12","outcome":"ok","result":{result},"error":null}}"#);
    ServerMessage::from_frame(&Frame::new(RESPONSE, body.into_bytes()))
}

/// ADR 0023 (codec case): a pull's success names the held copy by number
/// and size, or says there is none with a null; the member is required,
/// the copy is an object with exactly its two members, and its size is a
/// positive integer.
#[test]
fn a_pulls_success_names_the_held_copy_or_none() {
    for (result, copy) in [
        (
            r#"{"kind":"clipboard","copy":{"number":"3","size":5}}"#,
            Some(held(3, 5)),
        ),
        (
            r#"{"kind":"clipboard","copy":{"number":"18446744073709551615","size":18446744073709551615}}"#,
            Some(held(u64::MAX, u64::MAX)),
        ),
        (r#"{"kind":"clipboard","copy":null}"#, None),
    ] {
        let response = Response {
            request_id: Counter::new(12).unwrap(),
            outcome: Outcome::Ok(Success::Clipboard { copy }),
        };
        assert_eq!(
            answer(result),
            Ok(ServerMessage::Response(response.clone()))
        );
        let body = String::from_utf8(response.to_frame().body().to_vec()).unwrap();
        assert!(body.contains(result), "{body}");
    }
    for result in [
        r#"{"kind":"clipboard"}"#,
        r#"{"kind":"clipboard","copy":{"number":"3"}}"#,
        r#"{"kind":"clipboard","copy":{"size":5}}"#,
        r#"{"kind":"clipboard","copy":{"number":"3","size":0}}"#,
        r#"{"kind":"clipboard","copy":{"number":"0","size":5}}"#,
        r#"{"kind":"clipboard","copy":{"number":3,"size":5}}"#,
        r#"{"kind":"clipboard","copy":{"number":"3","size":"5"}}"#,
        r#"{"kind":"clipboard","copy":{"number":"3","size":5,"bytes":"x"}}"#,
        r#"{"kind":"clipboard","copy":["3",5]}"#,
        r#"{"kind":"clipboard","copy":null,"size":5}"#,
    ] {
        assert_eq!(answer(result), Err(FatalCode::InvalidRecord), "{result}");
    }
}
