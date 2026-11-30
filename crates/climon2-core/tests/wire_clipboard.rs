//! Daemon wire revision 1, `clipboard-v1` (#476): Clipboard `0x4e`, the
//! binary server message reporting one clipboard write by value. Its body is
//! a kind byte, then, for a copy, the copied bytes exactly. Expected bytes
//! come from the wire reference's Clipboard page.
use climon2_core::wire::{Clipboard, Copied, FatalCode, Frame, Request, ServerMessage, defines};

const CLIPBOARD: u8 = 0x4e;

fn decoded(body: &[u8]) -> Result<ServerMessage, FatalCode> {
    ServerMessage::from_frame(&Frame::new(CLIPBOARD, body.to_vec()))
}

/// #476 (codec case): a copy is kind `01` and the copied bytes, any bytes
/// at all and up to 65,536 of them; too large is kind `02` alone. Each
/// re-encodes to the frame it came from.
#[test]
fn a_copy_carries_its_bytes_and_too_large_carries_none() {
    let every_byte: Vec<u8> = (0..=255).collect();
    let largest = vec![b'x'; 65_536];
    for text in [&b"Hello"[..], b"\x00", b"\xc0\xaf", &every_byte, &largest] {
        let copied = Copied::new(text.to_vec()).unwrap();
        assert_eq!(copied.bytes(), text);
        let message = Clipboard::Copy(copied);
        let frame = Frame::new(CLIPBOARD, [&[1][..], text].concat());
        assert_eq!(message.to_frame(), frame);
        assert_eq!(
            ServerMessage::from_frame(&frame),
            Ok(ServerMessage::Clipboard(message))
        );
    }
    let frame = Frame::new(CLIPBOARD, vec![2]);
    assert_eq!(Clipboard::TooLarge.to_frame(), frame);
    assert_eq!(
        ServerMessage::from_frame(&frame),
        Ok(ServerMessage::Clipboard(Clipboard::TooLarge))
    );
    assert_eq!(Clipboard::MAX_BYTES, 65_536);
}

/// #476 (codec case): no copy is empty or past the bound, so neither can be
/// built, and a body that is neither form is an invalid record: empty, an
/// unknown kind, an empty or oversized copy, too large with bytes.
#[test]
fn every_other_body_is_an_invalid_record() {
    assert_eq!(Copied::new(Vec::new()), None);
    assert_eq!(Copied::new(vec![0; 65_537]), None);
    let oversized = [&[1][..], &[0; 65_537]].concat();
    for body in [&[][..], &[0], &[3], &[0xff, 1], &[1], &oversized, &[2, 0]] {
        assert_eq!(decoded(body), Err(FatalCode::InvalidRecord), "{body:?}");
    }
}

/// #476: revision 1 defines Clipboard as a server message, so a client
/// sending it is `wrong_direction`.
#[test]
fn clipboard_is_a_server_message() {
    assert!(defines(CLIPBOARD));
    assert_eq!(
        Request::from_frame(&Frame::new(CLIPBOARD, vec![2])),
        Err(FatalCode::WrongDirection)
    );
}
