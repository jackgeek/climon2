//! STO-09, the relay's half (#787; resolution #778, item 8): what a store
//! that refuses a write costs. The link-up write of the last-linked time
//! and the hub monitor's name never costs the link; the write that
//! remembers a hub monitor that pairs still fails the pairing.
//!
//! The test makes the refusal: a folder that is not empty stands where
//! `hub-monitors.json` belongs, which no platform replaces with a file. On
//! Windows the relay first retries for the key store's one second.

use super::*;

/// From now on the store of `relay` refuses every write of what it
/// remembers. The relay read that file once, at its start.
fn refuse_writes(relay: &Running) {
    let file = relay._folder.path().join("links").join("hub-monitors.json");
    let _ = std::fs::remove_file(&file);
    std::fs::create_dir(&file).unwrap();
    std::fs::write(file.join("held"), b"x").unwrap();
}

/// STO-09: a relay whose link-up write is refused keeps the link. The link
/// is shown and is the hub monitor's to end; the refusal is one event line
/// and one warning in the log, naming the hub monitor and the file; and
/// the relay goes on with the name and the last-linked time it had.
#[test]
fn sto_09_a_refused_link_up_write_keeps_the_link_and_is_logged() {
    crate::tests::everywhere();
    let relay = running();
    let (own, _) = relay.pair(relay.mint(), "write-refused-laptop");
    refuse_writes(&relay);

    let linked = || matches!(relay.links.shown().state, State::Linked(..));
    let link = relay.link_until(own, "write-refused-laptop-2", linked);

    assert_eq!(link, Link::Ended(Ended::Left(HubClose::Disconnected)));
    let events = relay.links.shown().events;
    let refusal = " cannot record the link with write-refused-laptop-2: cannot replace key file ";
    let refusals = events.iter().filter(|line| line.contains(refusal));
    assert_eq!(refusals.count(), 1, "{events:?}");
    let up = " linked to write-refused-laptop-2 ";
    assert!(events.iter().any(|line| line.contains(up)), "{events:?}");
    let [hub] = relay.links.remembered().try_into().unwrap();
    assert_eq!(hub.name, "write-refused-laptop");
    assert_eq!(hub.last_linked_at, None);
    let warned: Vec<String> = crate::tests::everywhere()
        .lines()
        .filter(|line| line.contains("relay cannot record a link; the link is kept"))
        .filter(|line| line.contains("write-refused-laptop-2"))
        .map(str::to_owned)
        .collect();
    assert_eq!(warned.len(), 1, "{warned:?}");
    assert!(warned[0].contains("WARN"), "{warned:?}");
    assert!(warned[0].contains("hub-monitors.json"), "{warned:?}");
}

/// STO-09: a refused write while pairing still fails the pairing. The hub
/// monitor never learns it paired, the relay remembers nobody, and a dial
/// with the key that tried is not paired.
#[test]
fn sto_09_a_refused_write_while_pairing_fails_the_pairing() {
    let relay = running();
    refuse_writes(&relay);

    let own = key();
    let introduction = Introduction::new(*own.public().as_bytes(), "laptop").unwrap();
    let mut hub = HubEnd::pair(Revisions::published(), relay.mint(), introduction);
    let driven = drive(&mut hub, &mut relay.dial(), &mut System, |_| Ok(Next::Wait));

    assert!(
        !matches!(hub.pairing(), PairingRun::Paired(_)),
        "{driven:?}: {:?}",
        hub.pairing()
    );
    assert!(relay.links.remembered().is_empty());
    assert!(!matches!(relay.links.shown().state, State::Linked(..)));
    let link = relay.link(own, "laptop");
    assert_eq!(link, Link::Ended(Ended::Closed(RelayClose::NotPaired)));
}
