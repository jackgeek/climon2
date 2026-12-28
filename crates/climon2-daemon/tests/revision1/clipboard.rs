//! Clipboard copies (`clipboard-v1`, #476, ADR 0023): the session daemon
//! recognises OSC 52 clipboard writes in the command's output, before
//! filtering, and holds the last one for the session's life. Every
//! connection that selected the family, whatever its control, is told only
//! that a copy was made, with its number and size, and pulls the bytes when
//! it wants them. The fixture prints each sequence with `print`, `\e`
//! standing for ESC and `\e\` for ST. Expected records are written out by
//! hand from the wire reference.
use super::{
    assert_closed, assert_rejected, clocked, command_final, counter, exited, hold,
    interactive::ready_attachment, message, monitor, release_at, request,
};
use crate::Session;
use base64::Engine;
use climon2_core::wire::{
    Clipboard, CopyChunk, CopyNotice, HeldCopy, Outcome, PullClipboard, Response, ServerMessage,
    Success,
};
use climon2_test_term::give_up;
use std::{io::Read, num::NonZeroU64, os::unix::net::UnixStream};

/// A session whose daemon holds a copy of up to `kib` units of 1,024 bytes.
fn limited(kib: &str) -> Session {
    Session::configured("script", |command, _| {
        command.args(["--clipboard-kib", kib]);
    })
}

pub(super) fn held(number: u64, size: u64) -> HeldCopy {
    HeldCopy {
        number: counter(number),
        size: NonZeroU64::new(size).unwrap(),
    }
}

/// The notice of the new copy `number`, of `size` bytes.
pub(super) fn copied(number: u64, size: u64) -> ServerMessage {
    ServerMessage::Clipboard(Clipboard::Notice(CopyNotice::Copied(held(number, size))))
}

/// The notice of copy `number`, of `size` bytes, held when a connection
/// opened.
fn already(number: u64, size: u64) -> ServerMessage {
    ServerMessage::Clipboard(Clipboard::Notice(CopyNotice::Held(held(number, size))))
}

/// The notice of a write past a limit of `limit` bytes.
fn too_large(limit: u64) -> ServerMessage {
    ServerMessage::Clipboard(Clipboard::Notice(CopyNotice::TooLarge(
        NonZeroU64::new(limit).unwrap(),
    )))
}

/// Ends the scripted `session`, which no attachment controls yet, through
/// a new one that sees its command exit.
fn end(mut session: Session) {
    let mut last = ready_attachment(&session, &[]);
    crate::issue(&session, "exit");
    assert_eq!(last.next_after_display(), command_final(&exited(0)));
    last.session_ended();
    session.finish();
}

fn chunk(bytes: &[u8]) -> ServerMessage {
    ServerMessage::Clipboard(Clipboard::Chunk(CopyChunk::new(bytes.to_vec()).unwrap()))
}

const END: ServerMessage = ServerMessage::Clipboard(Clipboard::End);

fn encoded(text: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(text)
}

/// One OSC 52 write of `text` to the clipboard, as the fixture's `print`
/// spells it.
fn write(text: &[u8]) -> String {
    format!(r"\e]52;c;{}\e\", encoded(text))
}

pub(super) fn pull(stream: &mut UnixStream, request_id: u64) {
    let request_id = counter(request_id);
    request(stream, &PullClipboard { request_id });
}

/// The success of pull `request_id`: the copy the daemon holds, if any.
fn pulled(request_id: u64, copy: Option<HeldCopy>) -> ServerMessage {
    ServerMessage::Response(Response {
        request_id: counter(request_id),
        outcome: Outcome::Ok(Success::Clipboard { copy }),
    })
}

/// Pulls with `request_id` and returns the bytes that arrive
/// ([`pulled_bytes`]).
fn pull_bytes(stream: &mut UnixStream, request_id: u64, copy: HeldCopy) -> Vec<u8> {
    pull(stream, request_id);
    pulled_bytes(stream, request_id, copy)
}

/// The bytes of pull `request_id`, read from `stream`: the answer names
/// `copy`, each chunk holds at most 65,535 bytes, and an end record closes
/// them.
pub(super) fn pulled_bytes(stream: &mut impl Read, request_id: u64, copy: HeldCopy) -> Vec<u8> {
    assert_eq!(message(stream), pulled(request_id, Some(copy)));
    let mut bytes = Vec::new();
    loop {
        match message(stream) {
            ServerMessage::Clipboard(Clipboard::Chunk(chunk)) => {
                assert!(chunk.bytes().len() <= 65_535);
                bytes.extend_from_slice(chunk.bytes());
            }
            other => {
                assert_eq!(other, END);
                return bytes;
            }
        }
    }
}

/// #476 items 1 to 4 and ADR 0023 (Contract): the notice of each copy
/// reaches a passive monitor connection that selected `clipboard-v1` alone
/// and an interactive attachment, in output order, with a copy number that
/// counts from 1 and the copy's size, never its bytes: a write, one to the
/// default (empty) selection with bytes that are not UTF-8, and one of the
/// session's limit, here 1,024 bytes. A write one byte larger and one too
/// long for the daemon to hold are too large, and that notice names the
/// session's limit. A read, a write aimed only at the primary selection, an
/// empty write and invalid base64, held or too long to hold, report
/// nothing. A connection that did not select the family receives none of
/// it, and no clipboard write reaches the controller's host output.
#[test]
fn each_copy_is_announced_to_every_subscribed_connection_in_order() {
    let session = limited("1");
    let (mut passive, _) = monitor(&session, &["clipboard-v1"]);
    let (mut unsubscribed, _) = monitor(&session, &["title-v1"]);
    let mut attached = ready_attachment(&session, &["clipboard-v1"]);

    let largest = vec![b'x'; 1024];
    let held_past = encoded(&[b'x'; 1025]);
    let unheld = "A".repeat(8_000);
    let mut unheld_invalid = unheld.clone();
    unheld_invalid.push('!');
    let writes = [
        r"\e]52;c;?\e\".to_owned(),
        r"\e]52;p;SGk=\e\".to_owned(),
        r"\e]52;c;\e\".to_owned(),
        r"\e]52;c;SG!k\e\".to_owned(),
        r"\e]52;c;SGVsbG8=\e\".to_owned(),
        r"\e]52;;AP8=\e\".to_owned(),
        write(&largest),
        format!(r"\e]52;c;{held_past}\e\"),
        format!(r"\e]52;s0;{unheld}\e\"),
        format!(r"\e]52;c;{unheld_invalid}\e\"),
        format!(r"\e]52;p;{unheld}\e\"),
    ];
    crate::script(&session, &format!("print {}copied", writes.concat()));
    let expected = [
        copied(1, 5),
        copied(2, 2),
        copied(3, 1024),
        too_large(1024),
        too_large(1024),
    ];
    for record in &expected {
        assert_eq!(&message(&mut passive), record);
        assert_eq!(&attached.next_after_display(), record);
    }
    attached.until_displayed(b"copied", 1);
    assert_eq!(
        crate::count(&attached.display, b"\x1b]52"),
        0,
        "{:?}",
        String::from_utf8_lossy(&attached.display)
    );
    // A write too large to hold replaced nothing: the last copy is still
    // the third.
    assert_eq!(pull_bytes(&mut passive, 2, held(3, 1024)), largest);

    let mut session = session;
    crate::issue(&session, "exit");
    let ended = command_final(&exited(0));
    for stream in [&mut passive, &mut unsubscribed] {
        assert_eq!(message(stream), ended);
        assert_closed(stream);
    }
    assert_eq!(attached.next_after_display(), ended);
    attached.session_ended();
    session.finish();
}

/// ADR 0023 (Contract, the pull): any connection that selected
/// `clipboard-v1` pulls the held copy, a passive monitor connection and the
/// controller alike. Before any copy the answer is a success that names no
/// copy, and no record follows it. With a copy held, the answer names its
/// number and size, the bytes follow, raw and not UTF-8 here, and an end
/// record closes them; a second pull gets the same copy again. A connection
/// that did not select the family is refused with `unsupported_capability`
/// and its stream goes on.
#[test]
fn any_subscribed_connection_pulls_the_held_copy() {
    let mut session = Session::start("script");
    let (mut passive, _) = monitor(&session, &["clipboard-v1"]);
    let (mut unsubscribed, _) = monitor(&session, &["title-v1"]);
    let mut attached = ready_attachment(&session, &["clipboard-v1"]);

    pull(&mut passive, 2);
    assert_eq!(message(&mut passive), pulled(2, None));

    crate::script(&session, r"print \e]52;c;AP9IaQ==\e\");
    assert_eq!(message(&mut passive), copied(1, 4));
    assert_eq!(attached.next_after_display(), copied(1, 4));
    for request_id in [3, 4] {
        let bytes = pull_bytes(&mut passive, request_id, held(1, 4));
        assert_eq!(bytes, b"\x00\xffHi");
    }
    let request_id = attached.next();
    request(&mut attached.stream, &PullClipboard { request_id });
    let answer = ServerMessage::Response(Response {
        request_id,
        outcome: Outcome::Ok(Success::Clipboard {
            copy: Some(held(1, 4)),
        }),
    });
    assert_eq!(attached.next_after_display(), answer);
    assert_eq!(attached.next_after_display(), chunk(b"\x00\xffHi"));
    assert_eq!(attached.next_after_display(), END);

    pull(&mut unsubscribed, 2);
    assert_rejected(&mut unsubscribed, 2, "unsupported_capability");
    super::leave(&mut unsubscribed, 3);
    super::leave(&mut passive, 5);
    crate::issue(&session, "exit");
    assert_eq!(attached.next_after_display(), command_final(&exited(0)));
    attached.session_ended();
    session.finish();
}

/// ADR 0023 (Contract): a connection that opens while a copy is held is
/// told so right after its Initial metadata, after the annotations when it
/// selected those too, with the number and size of the last copy only, as a
/// copy already held and not as a new one, and pulls it. A copy larger than one chunk arrives in chunks of at most
/// 65,535 bytes that join to exactly the copy. A connection that opens
/// before any copy is told nothing.
#[test]
fn a_connection_that_opens_later_learns_of_the_held_copy_and_pulls_it() {
    let session = Session::start("script");
    let (mut early, _) = monitor(&session, &["clipboard-v1"]);
    let copy = crate::patterned(150_000);
    crate::script(&session, &format!("print {}", write(b"first")));
    crate::script(&session, "copy 150000");
    assert_eq!(message(&mut early), copied(1, 5));
    assert_eq!(message(&mut early), copied(2, 150_000));

    let (mut late, _) = monitor(&session, &["clipboard-v1"]);
    assert_eq!(message(&mut late), already(2, 150_000));
    let (mut annotated, _) = monitor(&session, &["annotations-v1", "clipboard-v1"]);
    assert!(matches!(
        message(&mut annotated),
        ServerMessage::AnnotationsChanged(_)
    ));
    assert_eq!(message(&mut annotated), already(2, 150_000));

    pull(&mut late, 2);
    assert_eq!(message(&mut late), pulled(2, Some(held(2, 150_000))));
    let sizes = [65_535, 65_535, 18_930];
    let mut at = 0;
    for size in sizes {
        assert_eq!(message(&mut late), chunk(&copy[at..at + size]));
        at += size;
    }
    assert_eq!(message(&mut late), END);
    assert_eq!(pull_bytes(&mut annotated, 2, held(2, 150_000)), copy);

    for stream in [&mut early, &mut late, &mut annotated] {
        super::leave(stream, 9);
    }
    end(session);
}

/// ADR 0023 (Contract, one snapshot and one pull in flight): the bytes of a
/// pull are those of the copy its answer names, even when the command
/// copies again before they are sent: the notice of the newer copy comes
/// between the answer and the bytes, and the next pull gets the newer one.
/// A second pull on a connection whose first has not ended is refused with
/// `invalid_state`, and takes nothing from the first. The daemon is held
/// while it receives both pulls and the newer copy, so one turn serves them
/// in that order.
#[test]
fn a_pull_carries_one_snapshot_and_a_connection_has_one_pull_in_flight() {
    let session = clocked("script");
    let (mut passive, _) = monitor(&session, &["clipboard-v1"]);
    crate::script(&session, &format!("print {}", write(b"older copy")));
    assert_eq!(message(&mut passive), copied(1, 10));

    hold(&session);
    pull(&mut passive, 2);
    pull(&mut passive, 3);
    crate::script(&session, &format!("print {}", write(b"newer")));
    release_at(&session, 1);
    assert_eq!(message(&mut passive), pulled(2, Some(held(1, 10))));
    assert_rejected(&mut passive, 3, "invalid_state");
    assert_eq!(message(&mut passive), copied(2, 5));
    assert_eq!(message(&mut passive), chunk(b"older copy"));
    assert_eq!(message(&mut passive), END);
    assert_eq!(pull_bytes(&mut passive, 4, held(2, 5)), b"newer");

    super::leave(&mut passive, 5);
    end(session);
}

/// Has the fixture of `session` follow `command`, and waits until it has,
/// for as long as a hung test is given.
pub(super) fn followed(session: &Session, command: &str) {
    let issued = crate::issue(session, command);
    let acks = session.directory.path().join("acks");
    give_up::wait_for("the fixture to follow its script", || {
        let followed = std::fs::read_to_string(&acks).unwrap_or_default();
        (followed.lines().count() == issued).then_some(())
    });
}

/// ADR 0023 (Contract, the limit): a session started with a larger limit
/// holds a copy larger than the daemon queues at once, here 1,200,000 bytes
/// under a limit of 2,048 units of 1,024 bytes, and a pull delivers all of
/// it in order, in chunks of at most 65,535 bytes, while the reader takes
/// it. The fixture makes the copy itself, and the test waits for it as it
/// waits for a hung test, so the megabytes that cross the PTY are held to
/// no period a slow machine could miss.
#[test]
fn a_copy_larger_than_the_daemon_queues_at_once_is_pulled_whole() {
    let session = limited("2048");
    let (mut passive, _) = monitor(&session, &["clipboard-v1"]);
    followed(&session, "copy 1200000");
    assert_eq!(message(&mut passive), copied(1, 1_200_000));
    let bytes = pull_bytes(&mut passive, 2, held(1, 1_200_000));
    let whole = bytes == crate::patterned(1_200_000);
    assert!(whole, "the pulled bytes differ from the copy");
    super::leave(&mut passive, 3);
    end(session);
}
