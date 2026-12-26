//! WIRE-11 (Host): a plugin that stops reading its standard input costs
//! its host a bounded amount of memory and no waiting. The host's writes
//! never block, and the write that would pass the bound ends the plugin.
use crate::support::{
    harness::{Harness, LOADED},
    stand_in::StandIn,
};
use climon2_plugin_host::{MOST_UNWRITTEN, State};

const REQUEST: &[u8] = b"{\"jsonrpc\":\"2.0\",\"id\":5,\"method\":\"later\"}\n";

/// A plugin stops reading and sends request after request, each of which
/// the host answers. What waits unread never passes the bound: the write
/// that would pass it kills the plugin and what it started, as one that
/// has gone, and the host writes and reads nothing more.
#[test]
fn a_plugin_that_stops_reading_is_killed_at_the_bound() {
    assert_eq!(MOST_UNWRITTEN, 1_048_576);
    let mut harness = Harness::loaded(StandIn::exact().with_child());
    harness.plugin.borrow_mut().stall();
    let burst = REQUEST.repeat(1_000);
    let mut answer = 0;
    for turn in 0.. {
        assert!(turn < 100, "the host went on writing");
        assert_eq!(harness.host.state(), &LOADED);
        assert!(harness.says(&burst).is_empty());
        let unread = harness.plugin.borrow().unread();
        assert!(unread <= MOST_UNWRITTEN, "{unread}");
        if harness.killed() {
            break;
        }
        answer = unread / ((turn + 1) * 1_000);
    }
    assert_eq!(harness.host.state(), &State::Exited);
    assert!(!harness.child());
    // It was killed at the bound and not before: no further answer fits.
    let unread = harness.plugin.borrow().unread();
    assert!(answer > 0 && unread + answer > MOST_UNWRITTEN, "{unread}");
    assert!(harness.host.finished());
    harness.plugin.borrow_mut().say(&burst);
    assert!(harness.turn().is_empty());
    assert_eq!(harness.plugin.borrow().unread(), unread);
}

/// A plugin that reads its input is never near the bound, however many
/// requests it sends.
#[test]
fn a_plugin_that_reads_is_never_at_the_bound() {
    let mut harness = Harness::loaded(StandIn::exact());
    for _ in 0..40 {
        harness.says(&REQUEST.repeat(1_000));
    }
    assert_eq!(harness.host.state(), &LOADED);
    assert_eq!(harness.plugin.borrow().unread(), 0);
    assert_eq!(harness.heard().len(), 2 + 40_000);
}
