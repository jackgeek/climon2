//! The room a link has for events, and the turns its streams take at it
//! (the owner's decision of 2026-11-29 on #488). The relay hands its socket
//! only what the socket takes, and holds every other event with its stream,
//! where a stream that ends can drop it. Stream opened, Stream ended and
//! the link's other records need no room, so they go ahead of the events
//! that wait.
use super::Outbox;
use climon2_link::{Refused, RelayRecord};

/// The bytes of events a link takes in one pass when nothing it was given
/// before still waits for its socket: as much as the socket holds unsent
/// (`UNSENT`), so a control record queued after them waits behind no more
/// than twice that on the relay's side.
pub(crate) const ROOM: usize = 16_384;

/// The most bytes written to a link's socket but not yet sent that the
/// relay lets the system keep (`TCP_NOTSENT_LOWAT`). It limits nothing in
/// flight, so a fast link is not slowed; on a slow link at 64 KiB a
/// second, a quarter of a second. One Event record of a full 16 KiB read
/// fits.
pub(crate) const UNSENT: u32 = 16_384;

/// A link's records go out through `outbox`, with `room` for events in
/// this pass: [`ROOM`] when nothing the link was given before still waits
/// for its socket (`clear`), and none otherwise.
pub(crate) struct Paced<'a> {
    outbox: &'a mut dyn Outbox,
    room: usize,
}

impl<'a> Paced<'a> {
    pub(crate) fn new(outbox: &'a mut dyn Outbox, clear: bool) -> Self {
        Self {
            outbox,
            room: [0, ROOM][usize::from(clear)],
        }
    }
}

impl Outbox for Paced<'_> {
    fn send(&mut self, record: &RelayRecord) -> Result<(), Refused> {
        self.outbox.send(record)
    }

    fn room(&self) -> usize {
        self.room
    }
}

/// The streams `streams`, in order, in the order they take their turns:
/// from `next` on, then from the first; with no `next`, from the first.
pub(super) fn order(streams: impl Iterator<Item = u32>, next: Option<u32>) -> Vec<u32> {
    let (later, earlier): (Vec<u32>, Vec<u32>) =
        streams.partition(|stream| next.is_some_and(|next| *stream >= next));
    later.into_iter().chain(earlier).collect()
}

/// The stream that goes first in the next pass: after `stream`, which ran
/// out of room in this one.
pub(super) fn after(stream: u32) -> u32 {
    stream.wrapping_add(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Takes every record.
    #[derive(Default)]
    struct Taking(Vec<RelayRecord>);

    impl Outbox for Taking {
        fn send(&mut self, record: &RelayRecord) -> Result<(), Refused> {
            self.0.push(record.clone());
            Ok(())
        }
    }

    #[test]
    fn a_clear_link_has_room_for_a_pass_of_events_and_a_busy_one_none() {
        let mut taking = Taking::default();
        assert_eq!(Paced::new(&mut taking, true).room(), ROOM);
        assert_eq!(Paced::new(&mut taking, false).room(), 0);
        let record = RelayRecord::Stream {
            stream: 1,
            record: climon2_link::RelayStream::Ended(climon2_link::StreamEnded {
                reason: climon2_link::EndReason::FellBehind,
                workers_cleanup: 1,
                generation: 1,
                client_outcome: 1,
                retry: 2,
                leave: 2,
                attachment_detached: 1,
                connection_closed: 1,
                error: climon2_link::client::Error {
                    origin: 0,
                    code: String::new(),
                    message: String::new(),
                },
            }),
        };
        assert_eq!(Paced::new(&mut taking, false).send(&record), Ok(()));
        assert_eq!(taking.0, [record]);
    }

    #[test]
    fn streams_take_turns_from_the_next_one_on() {
        assert_eq!(order([1, 2, 3].into_iter(), Some(2)), [2, 3, 1]);
        assert_eq!(order([1, 2, 3].into_iter(), Some(1)), [1, 2, 3]);
        assert_eq!(order([1, 2, 3].into_iter(), Some(4)), [1, 2, 3]);
        assert_eq!(order([1, 3].into_iter(), Some(2)), [3, 1]);
        assert_eq!(order([1, 2, 3].into_iter(), None), [1, 2, 3]);
    }

    #[test]
    fn the_next_turn_is_the_following_stream() {
        assert_eq!(after(1), 2);
        assert_eq!(after(u32::MAX), 0);
    }
}
