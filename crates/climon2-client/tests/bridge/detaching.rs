//! #2213: the detach keys typed while a restoration is written take effect,
//! and every other key typed then is dropped. The peer holds each
//! restoration open for as long as a case needs, by not completing it.

use super::*;

/// What the client logs once it is the ready controller (#1854).
const CLIENT_READY: &str = "client ready";

/// The replacement of the restoration `FIRST` began, in its control period.
const REPLACEMENT: Authority = (1, 2);

const DETACH: &[u8] = b"\x1dd";

/// An attached client in raw mode, before any grant.
fn attached() -> (tempfile::TempDir, Pty, Peer) {
    let (home, metadata, listener) = setup();
    let pty = Pty::spawn(home.path(), &metadata, None);
    let mut peer = Peer::accept(&listener);
    peer.attach();
    pty.wait_raw();
    (home, pty, peer)
}

/// A Restoration begin that follows no grant.
fn restores_again(peer: &mut Peer, authority: Authority) {
    let mut begin = ids(authority);
    begin["geometry"] = json!({ "cols": 97, "rows": 31 });
    begin["last_screen"] = false.into();
    peer.send(0x48, &begin);
}

/// The client's next request is its Leave. The restoration `held`, if one
/// was begun, completes only then, and the daemon releases the terminal: the
/// client sends nothing more, writes the release last, and ends as any
/// detach does.
fn leaves(pty: &mut Pty, mut peer: Peer, held: Option<Authority>) {
    let leave = peer.json(0x37);
    if let Some(authority) = held {
        peer.complete(authority);
        peer.display(authority, b"release");
    }
    peer.answer(
        &leave,
        json!({ "kind": "left", "attachment_detached": true }),
    );
    let (bytes, error) = pty.finish(0);
    assert_eq!(bytes, held.map_or(&b""[..], |_| b"release"));
    assert_eq!(
        error,
        format!("climon2: detached from session {ID}; reattach with: c2 attach {ID}\n")
    );
    peer.assert_closed();
}

/// The grant's restoration, or its replacement before the first Ready, is
/// held open: the client leaves at once and never sends Ready, and the keys
/// before and after the detach reach nobody.
#[test]
fn a_detach_typed_while_restoring_leaves_at_once_and_other_keys_are_dropped() {
    for held in [None, Some(FIRST), Some(REPLACEMENT)] {
        let (home, mut pty, mut peer) = attached();
        if held.is_some() {
            peer.grant(FIRST, "attach");
        }
        if held == Some(REPLACEMENT) {
            restores_again(&mut peer, REPLACEMENT);
        }
        if let Some(authority) = held {
            peer.display(authority, b"half a screen");
            pty.read_until(b"half a screen");
        }
        pty.type_consumed(b"early");
        pty.type_consumed(&[b"before", DETACH, b"after"].concat());
        leaves(&mut pty, peer, held);
        assert!(!client_log(home.path()).contains(CLIENT_READY));
    }
}

/// A client that fell behind is restored again while it stays the ready
/// controller (#2114). It detaches at once then too, and does not confirm
/// the restoration it leaves in.
#[test]
fn a_detach_typed_while_a_client_that_fell_behind_is_restored_leaves_at_once() {
    let (_home, mut pty, mut peer) = attached();
    peer.begin();
    restores_again(&mut peer, REPLACEMENT);
    peer.display(REPLACEMENT, b"half a screen");
    pty.read_until(b"half a screen");
    pty.type_consumed(&[DETACH, b"after"].concat());
    leaves(&mut pty, peer, Some(REPLACEMENT));
}

/// The prefix typed before the grant, or on the take control screen, and
/// `d` while that grant's restoration is written.
#[test]
fn a_detach_whose_prefix_was_typed_before_the_restoration_leaves_at_once() {
    let (_home, mut pty, mut peer) = attached();
    pty.type_consumed(b"\x1d");
    peer.grant(FIRST, "attach");
    peer.display(FIRST, b"half a screen");
    pty.read_until(b"half a screen");
    pty.type_consumed(b"d");
    leaves(&mut pty, peer, Some(FIRST));

    let second = (2, 2);
    let (_home, mut pty, mut peer) = observing();
    pty.type_consumed(b"\x1d");
    peer.grant(second, "hand_back");
    peer.display(second, b"half a screen");
    pty.read_until(b"half a screen");
    pty.type_consumed(b"d");
    leaves(&mut pty, peer, Some(second));
}

/// The prefix typed while restoring and its second key once the client is
/// ready: `d` detaches. Any other key is that key alone, because the prefix
/// was dropped with the restoration's other keys; the prefix again waits
/// for its own second key.
#[test]
fn a_prefix_typed_while_restoring_completes_a_detach_after_it_and_nothing_else() {
    for (typed, input) in [(&b"d"[..], None), (b"\x1dd", None), (b"xd", Some(b"xd"))] {
        let (home, mut pty, mut peer) = attached();
        peer.grant(FIRST, "attach");
        pty.type_consumed(b"stale\x1d");
        peer.complete(FIRST);
        peer.ready(FIRST);
        assert_eq!(client_log(home.path()).matches(CLIENT_READY).count(), 1);
        pty.type_consumed(typed);
        match input {
            None => leaves(&mut pty, peer, None),
            Some(input) => {
                assert_eq!(peer.input(), input);
                peer.exit(0);
                pty.finish(0);
            }
        }
    }
}

/// The detach keys inside a bracketed paste are its text, restoring or not.
#[test]
fn a_paste_typed_while_restoring_never_detaches() {
    let (_home, mut pty, mut peer) = attached();
    peer.grant(FIRST, "attach");
    pty.type_consumed(b"\x1b[200~\x1dd\x1b[201~");
    peer.complete(FIRST);
    peer.ready(FIRST);
    pty.master.write_all(b"live").unwrap();
    assert_eq!(peer.input(), b"live");
    peer.exit(0);
    pty.finish(0);
}

/// #1854: the client logs `client ready` once, before its Ready leaves: a
/// test that types input waits for the line, not `client attached`.
#[test]
fn a_detach_typed_after_client_ready_leaves() {
    let (home, mut pty, mut peer) = attached();
    assert!(client_log(home.path()).contains("client attached"));
    assert!(!client_log(home.path()).contains(CLIENT_READY));
    peer.begin();
    let log = client_log(home.path());
    assert_eq!(log.matches(CLIENT_READY).count(), 1, "{log}");
    pty.type_consumed(DETACH);
    leaves(&mut pty, peer, None);
}
