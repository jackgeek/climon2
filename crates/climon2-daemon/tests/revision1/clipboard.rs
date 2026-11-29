//! Clipboard copies (`clipboard-v1`, #476): the session daemon recognises
//! OSC 52 clipboard writes in the command's output, before filtering, and
//! reports each one by value, in output order, to every connection that
//! selected the family, whatever its control. The fixture prints each
//! sequence with `print`, `\e` standing for ESC and `\e\` for ST. Expected
//! records are written out by hand from the wire reference.
use super::{
    assert_closed, command_final, exited, interactive::ready_attachment, message, monitor,
};
use crate::Session;
use base64::Engine;
use climon2_core::wire::{Clipboard, Copied, ServerMessage};

fn copy(text: &[u8]) -> ServerMessage {
    ServerMessage::Clipboard(Clipboard::Copy(Copied::new(text.to_vec()).unwrap()))
}

fn encoded(text: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(text)
}

/// #476 items 1 to 4 (Contract): copies reach a passive monitor connection
/// that selected `clipboard-v1` alone and an interactive attachment, in
/// output order: a write, one to the default (empty) selection with bytes
/// that are not UTF-8, and one of 65,536 bytes; a write of 65,537 bytes and
/// one too long for the daemon to hold are too large. A read, a write aimed
/// only at the primary selection, an empty write and invalid base64, held
/// or too long to hold, report nothing. A connection that did not select
/// the family receives none of it, and no clipboard write reaches the
/// controller's host output.
#[test]
fn clipboard_writes_reach_every_subscribed_connection_in_order() {
    let session = Session::start("script");
    let (mut passive, _) = monitor(&session, &["clipboard-v1"]);
    let (mut unsubscribed, _) = monitor(&session, &["title-v1"]);
    let mut attached = ready_attachment(&session, &["clipboard-v1"]);

    let largest = vec![b'x'; 65_536];
    let held_past = encoded(&[b'x'; 65_537]);
    let unheld = "A".repeat(100_000);
    let mut unheld_invalid = unheld.clone();
    unheld_invalid.push('!');
    let writes = [
        r"\e]52;c;?\e\".to_owned(),
        r"\e]52;p;SGk=\e\".to_owned(),
        r"\e]52;c;\e\".to_owned(),
        r"\e]52;c;SG!k\e\".to_owned(),
        r"\e]52;c;SGVsbG8=\e\".to_owned(),
        r"\e]52;;AP8=\e\".to_owned(),
        format!(r"\e]52;c;{}\e\", encoded(&largest)),
        format!(r"\e]52;c;{held_past}\e\"),
        format!(r"\e]52;s0;{unheld}\e\"),
        format!(r"\e]52;c;{unheld_invalid}\e\"),
        format!(r"\e]52;p;{unheld}\e\"),
    ];
    crate::script(&session, &format!("print {}copied", writes.concat()));
    let expected = [
        copy(b"Hello"),
        copy(b"\x00\xff"),
        copy(&largest),
        ServerMessage::Clipboard(Clipboard::TooLarge),
        ServerMessage::Clipboard(Clipboard::TooLarge),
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

/// #476 (owner decision, 2026-11-29: `client.clipboard` "passthrough",
/// which `exec` passes to the daemon for the session's lifetime): a session
/// started with `--clipboard passthrough` forwards each clipboard write to
/// the controller exactly as the command wrote it, and still reports it to
/// connections that selected `clipboard-v1`; a read stays stripped.
#[test]
fn a_passthrough_session_forwards_clipboard_writes_to_the_controller() {
    let session = Session::configured("script", |command, _| {
        command.args(["--clipboard", "passthrough"]);
    });
    let (mut passive, _) = monitor(&session, &["clipboard-v1"]);
    let mut attached = ready_attachment(&session, &[]);
    crate::script(&session, r"print \e]52;c;?\e\\e]52;c;SGk=\e\passed");
    assert_eq!(message(&mut passive), copy(b"Hi"));
    attached.until_displayed(b"passed", 1);
    let write = b"\x1b]52;c;SGk=\x1b\\";
    assert_eq!(crate::count(&attached.display, write), 1);
    assert_eq!(crate::count(&attached.display, b"\x1b]52"), 1);

    let mut session = session;
    crate::issue(&session, "exit");
    assert_eq!(message(&mut passive), command_final(&exited(0)));
    assert_closed(&mut passive);
    attached.ended(&exited(0));
    session.finish();
}
