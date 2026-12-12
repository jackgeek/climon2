//! The counter rule as a conversation keeps it: an end that has sent its
//! last unit ends the connection, and sends no Close.

use super::*;
use crate::noise::test_transports;

const NOW: Time = Time::since_start(Duration::from_secs(1));

fn hello() -> Hello {
    Hello::new("1.0.0", "relay", 4096).expect("a valid Hello")
}

/// A hub monitor's conversation whose next unit has `counter`. Its own
/// Hello is queued.
fn hub_at(counter: u64) -> Conversation<HubClose, RelayClose> {
    let (hub, _) = test_transports();
    let key = PublicKey::from_bytes([7; KEY_SIZE]);
    Conversation::new(hub.at_counter(counter), Role::Hub, hello(), key)
}

fn established(conversation: &mut Conversation<HubClose, RelayClose>) {
    conversation.link = Link::Established(Peer {
        key: conversation.key,
        hello: hello(),
    });
}

#[test]
fn an_end_with_counters_left_stays_as_it_is() {
    let mut conversation = hub_at(u64::MAX - 2);
    assert!(!conversation.flush(NOW).is_empty());
    assert_eq!(conversation.link, Link::Pending);
}

#[test]
fn a_pending_end_that_sends_its_last_unit_fails() {
    let mut conversation = hub_at(u64::MAX - 1);
    assert!(!conversation.flush(NOW).is_empty());
    assert_eq!(conversation.link, Link::Ended(Ended::Failed));
    assert!(conversation.flush(NOW).is_empty());
}

#[test]
fn an_established_end_that_sends_its_last_unit_is_lost() {
    let mut conversation = hub_at(u64::MAX - 1);
    established(&mut conversation);
    assert!(!conversation.flush(NOW).is_empty());
    assert_eq!(conversation.link, Link::Ended(Ended::Lost));
}

#[test]
fn an_end_that_left_with_its_last_unit_keeps_its_reason() {
    let mut conversation = hub_at(u64::MAX - 2);
    established(&mut conversation);
    conversation.flush(NOW);
    conversation.leave(HubClose::Stopped);
    assert!(!conversation.flush(NOW).is_empty());
    assert!(conversation.units.spent());
    assert_eq!(
        conversation.link,
        Link::Ended(Ended::Left(HubClose::Stopped))
    );
}
