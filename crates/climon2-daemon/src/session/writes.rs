use super::{paste::PasteTracker, pending::PendingBytes};
use crate::connection::NO_PROGRESS;
use std::{collections::VecDeque, io, time::Duration};

/// How long the controller's input waits at most behind what a client that
/// left on purpose had typed: as long as a client may take none of its
/// output.
const HELD_UP: Duration = NO_PROGRESS;

/// The one ordered queue of everything owed to the PTY (plan section 3.3,
/// loop steps 3 and 9): terminal replies in the order the daemon produced
/// them, ahead of admitted input. A write in progress always completes
/// before anything else starts, so no two sequences interleave across
/// partial writes. Input is discarded when its owner loses admission, the
/// unwritten rest of a started one too. What a client typed before it left
/// on purpose stays, until it has held the controller's input up for
/// [`HELD_UP`] (#2251).
#[derive(Debug, Default)]
pub(super) struct PtyWrites {
    writing: Option<Unit>,
    daemon: Vec<u8>,
    input: VecDeque<Queued>,
    /// Follows the input as it is written.
    paste: PasteTracker,
    /// When a client's input was first seen to wait behind what one that
    /// left had typed, since a client left.
    held_up: Option<Duration>,
    /// The PTY took nothing of the last write.
    full: bool,
}

/// Whose bytes they are.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Owner {
    Daemon,
    Client(u64),
    /// A client that left on purpose.
    Left,
}

#[derive(Debug)]
enum Queued {
    Input(Owner, Vec<u8>),
    /// The admission of the input before it ended: an application paste
    /// still open here is closed.
    PasteEnd,
}

impl Queued {
    fn owner(&mut self) -> Option<&mut Owner> {
        match self {
            Self::Input(owner, _) => Some(owner),
            Self::PasteEnd => None,
        }
    }
}

/// One run of bytes written whole.
#[derive(Debug)]
struct Unit {
    owner: Owner,
    bytes: PendingBytes,
}

impl Unit {
    fn new(owner: Owner, bytes: &[u8]) -> Self {
        let mut pending = PendingBytes::default();
        pending.extend(bytes);
        Self {
            owner,
            bytes: pending,
        }
    }
}

impl PtyWrites {
    /// Terminal replies: never discarded.
    pub fn daemon(&mut self, bytes: &[u8]) {
        self.daemon.extend_from_slice(bytes);
    }

    /// One admitted input frame from `owner`.
    pub fn input(&mut self, owner: u64, bytes: &[u8]) {
        let input = Queued::Input(Owner::Client(owner), bytes.to_vec());
        self.input.push_back(input);
    }

    /// The admission of the input queued so far ended: an application paste
    /// it leaves open is closed behind it.
    pub fn close_paste(&mut self) {
        self.input.push_back(Queued::PasteEnd);
    }

    /// Drops every unwritten input byte of `owner`.
    pub fn discard(&mut self, owner: u64) {
        self.drop_input(Owner::Client(owner));
    }

    fn drop_input(&mut self, dropped: Owner) {
        self.input
            .retain_mut(|queued| queued.owner().is_none_or(|owner| *owner != dropped));
        self.writing.take_if(|unit| unit.owner == dropped);
    }

    /// `owner` leaves on purpose: its input stays, and is no longer its
    /// own. If it was held up itself, that is over.
    pub fn leave(&mut self, owner: u64) {
        for held in self.owners() {
            if *held == Owner::Client(owner) {
                *held = Owner::Left;
            }
        }
        self.held_up = None;
    }

    fn owners(&mut self) -> impl Iterator<Item = &mut Owner> {
        let writing = self.writing.iter_mut().map(|unit| &mut unit.owner);
        writing.chain(self.input.iter_mut().filter_map(Queued::owner))
    }

    /// Drops what clients that left had typed once the controller's input
    /// has waited behind it for [`HELD_UP`]. Asked once a turn, with the
    /// turn clock's reading. The time runs for any client's input that waits,
    /// and begins again whenever a client leaves.
    pub fn expire(&mut self, now: Duration) {
        if !self.holds_up() {
            self.held_up = None;
            return;
        }
        let since = *self.held_up.get_or_insert(now);
        if now.saturating_sub(since) >= HELD_UP {
            self.drop_input(Owner::Left);
            self.held_up = None;
        }
    }

    /// Whether a client's input waits behind what one that left had typed.
    fn holds_up(&mut self) -> bool {
        let left = self.owners().any(|owner| *owner == Owner::Left);
        left && self.owners().any(|owner| matches!(owner, Owner::Client(_)))
    }

    /// When [`Self::expire`] next has something to drop, on the turn clock.
    pub fn due(&self) -> Option<Duration> {
        self.held_up.map(|since| since + HELD_UP)
    }

    /// Something is owed to the PTY.
    fn owed(&self) -> bool {
        self.writing.is_some() || !self.daemon.is_empty() || !self.input.is_empty()
    }

    /// Something is owed to a PTY that takes it: the next write follows a
    /// tick later.
    pub fn moving(&self) -> bool {
        self.owed() && !self.full
    }

    /// Something is owed to a PTY that took nothing of the last write: the
    /// next one waits for room.
    pub fn stalled(&self) -> bool {
        self.owed() && self.full
    }

    /// Offers bytes in order until `write` takes less than offered. A paste
    /// is closed only while the application has bracketed paste on.
    pub fn write_with(
        &mut self,
        bracketed_paste: bool,
        mut write: impl FnMut(&[u8]) -> io::Result<usize>,
    ) -> io::Result<()> {
        self.full = false;
        while let Some(unit) = self.next(bracketed_paste) {
            let written = unit.bytes.write_with(&mut write)?;
            let whole = unit.bytes.is_empty();
            if unit.owner != Owner::Daemon {
                self.paste.written(&written);
            }
            if !whole {
                self.full = written.is_empty();
                break;
            }
            self.writing = None;
        }
        Ok(())
    }

    fn next(&mut self, bracketed_paste: bool) -> Option<&mut Unit> {
        if self.writing.is_none() {
            self.writing = self.take(bracketed_paste);
        }
        self.writing.as_mut()
    }

    /// A paste's end that is due, then the daemon's bytes, then input.
    fn take(&mut self, bracketed_paste: bool) -> Option<Unit> {
        let paste_ends = matches!(self.input.front(), Some(Queued::PasteEnd));
        if !paste_ends && !self.daemon.is_empty() {
            let owed = std::mem::take(&mut self.daemon);
            return Some(Unit::new(Owner::Daemon, &owed));
        }
        let queued = self.input.pop_front()?;
        Some(self.unit(queued, bracketed_paste))
    }

    /// The bytes of `queued`: none at the end of a paste that is not open.
    fn unit(&mut self, queued: Queued, bracketed_paste: bool) -> Unit {
        match queued {
            Queued::Input(owner, bytes) => Unit::new(owner, &bytes),
            Queued::PasteEnd => Unit::new(Owner::Daemon, &self.paste.cleanup(bracketed_paste)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{HELD_UP, PtyWrites};
    use std::{io, time::Duration};

    /// Writes to a PTY that takes `bytes` in all, `limit` at most per write,
    /// and returns what it took. Bracketed paste is on.
    fn takes(writes: &mut PtyWrites, limit: usize, bytes: usize) -> Vec<u8> {
        let mut taken = Vec::new();
        let write = |offered: &[u8]| {
            let count = offered.len().min(limit).min(bytes - taken.len());
            taken.extend_from_slice(&offered[..count]);
            Ok(count)
        };
        writes.write_with(true, write).unwrap();
        taken
    }

    /// Everything still owed.
    fn rest(writes: &mut PtyWrites) -> Vec<u8> {
        let taken = takes(writes, usize::MAX, usize::MAX);
        assert!(!writes.owed());
        taken
    }

    /// #1461, #2251: the session loop looks every tick while the PTY takes
    /// what it is owed: queued input, a reply, or the rest of a started
    /// write. Once it took nothing, the loop waits for room.
    #[test]
    fn the_writes_move_until_the_pty_takes_nothing_and_again_once_it_does() {
        let states = |writes: &PtyWrites| (writes.moving(), writes.stalled());
        let (idle, moving, stalled) = ((false, false), (true, false), (false, true));
        let mut writes = PtyWrites::default();
        assert_eq!(states(&writes), idle);
        writes.input(1, b"abc");
        assert_eq!(states(&writes), moving);
        assert_eq!(takes(&mut writes, 1, 1), b"a");
        assert_eq!(states(&writes), moving);
        assert_eq!(takes(&mut writes, 1, 0), b"");
        assert_eq!(states(&writes), stalled);
        assert_eq!(takes(&mut writes, 1, 1), b"b");
        assert_eq!(states(&writes), moving);
        assert_eq!(takes(&mut writes, 1, 1), b"c");
        assert_eq!(states(&writes), idle);
        writes.daemon(b"R");
        assert_eq!(states(&writes), moving);
        assert_eq!(takes(&mut writes, 1, 0), b"");
        assert_eq!(states(&writes), stalled);
        assert_eq!(takes(&mut writes, 1, 1), b"R");
        assert_eq!(states(&writes), idle);
    }

    /// Input dropped from a full PTY leaves nothing to wait for, and what
    /// comes later is not taken for stalled.
    #[test]
    fn dropped_input_waits_for_no_room() {
        let mut writes = PtyWrites::default();
        writes.input(1, b"a");
        assert_eq!(takes(&mut writes, 1, 0), b"");
        writes.discard(1);
        assert!(!writes.stalled());
        assert_eq!(takes(&mut writes, 1, 0), b"");
        writes.input(2, b"b");
        assert!(writes.moving());
    }

    #[test]
    fn a_started_input_completes_before_a_later_reply() {
        let mut writes = PtyWrites::default();
        writes.input(1, b"abc");
        assert_eq!(takes(&mut writes, 1, 1), b"a");
        writes.daemon(b"R");
        writes.input(1, b"d");
        assert_eq!(rest(&mut writes), b"bcRd");
    }

    #[test]
    fn a_started_reply_completes_before_later_ones_and_queued_input() {
        let mut writes = PtyWrites::default();
        writes.input(1, b"in");
        writes.daemon(b"reply");
        assert_eq!(takes(&mut writes, 2, 2), b"re");
        writes.daemon(b"~");
        assert_eq!(rest(&mut writes), b"ply~in");
    }

    #[test]
    fn discarding_drops_only_that_owners_unwritten_input() {
        let mut writes = PtyWrites::default();
        writes.input(1, b"abc");
        assert_eq!(takes(&mut writes, 1, 1), b"a");
        writes.input(2, b"x");
        writes.input(1, b"def");
        writes.daemon(b"R");
        writes.discard(1);
        assert_eq!(rest(&mut writes), b"Rx");
    }

    #[test]
    fn discarding_another_owner_keeps_the_input_in_progress() {
        let mut writes = PtyWrites::default();
        writes.input(1, b"ab");
        assert_eq!(takes(&mut writes, 1, 1), b"a");
        writes.discard(2);
        assert_eq!(rest(&mut writes), b"b");
    }

    #[test]
    fn a_blocked_or_failed_pty_keeps_every_byte_in_order() {
        let mut writes = PtyWrites::default();
        writes.daemon(b"R");
        writes.input(1, b"in");
        let blocked = writes.write_with(true, |_| Err(io::ErrorKind::WouldBlock.into()));
        assert!(blocked.is_ok());
        let failed = writes.write_with(true, |_| Err(io::Error::other("gone")));
        assert!(failed.is_err());
        assert_eq!(rest(&mut writes), b"Rin");
        let nothing = writes.write_with(true, |_| panic!("nothing owed"));
        assert!(nothing.is_ok());
    }

    /// A paste cut short by its owner's loss is closed at once, before the
    /// replies and the next input, and only while the application has
    /// bracketed paste on.
    #[test]
    fn an_open_paste_is_closed_where_its_admission_ended() {
        for (bracketed_paste, expected) in [(true, "\x1b[201~Rnext"), (false, "Rnext")] {
            let mut writes = PtyWrites::default();
            writes.input(1, b"\x1b[200~paste");
            assert_eq!(takes(&mut writes, 7, 7), b"\x1b[200~p");
            writes.discard(1);
            writes.close_paste();
            writes.daemon(b"R");
            writes.input(2, b"next");
            let mut taken = Vec::new();
            let write = |bytes: &[u8]| {
                taken.extend_from_slice(bytes);
                Ok(bytes.len())
            };
            writes.write_with(bracketed_paste, write).unwrap();
            assert_eq!(taken, expected.as_bytes());
            assert!(!writes.owed());
        }
    }

    /// #2251: what a client that left had typed is no longer its own, so
    /// its connection's end drops none of it. Its open paste is closed
    /// behind it, before what comes next, also when the next controller is
    /// lost before its turn came.
    #[test]
    fn input_that_was_left_stays_ahead_of_the_next_controllers() {
        let mut writes = PtyWrites::default();
        writes.input(1, b"\x1b[200~ab");
        writes.input(1, b"cd");
        assert_eq!(takes(&mut writes, 7, 7), b"\x1b[200~a");
        writes.leave(1);
        writes.close_paste();
        writes.discard(1);
        writes.input(2, b"lost");
        writes.discard(2);
        writes.close_paste();
        writes.input(1, b"again");
        assert_eq!(rest(&mut writes), b"bcd\x1b[201~again");
    }

    /// #2251: input that was left waits without a limit while nothing waits
    /// behind it, and is dropped, started or not, once a client's input has
    /// waited [`HELD_UP`]; that client's own stays.
    #[test]
    fn input_that_was_left_holds_the_next_up_for_a_bounded_time() {
        let second = Duration::from_secs(1);
        let mut writes = PtyWrites::default();
        writes.input(1, b"ab");
        writes.input(1, b"cd");
        assert_eq!(takes(&mut writes, 1, 1), b"a");
        writes.expire(Duration::ZERO);
        writes.expire(HELD_UP);
        writes.leave(1);
        writes.expire(second);
        writes.expire(second + HELD_UP);
        writes.input(2, b"next");
        let from = 100 * second;
        assert_eq!(writes.due(), None);
        writes.expire(from);
        assert_eq!(writes.due(), Some(from + HELD_UP));
        writes.expire(from + HELD_UP - Duration::from_nanos(1));
        assert_eq!(takes(&mut writes, 1, 1), b"b");
        writes.leave(3);
        writes.expire(from + HELD_UP);
        assert_eq!(takes(&mut writes, 1, 1), b"c", "one more left meanwhile");
        writes.expire(from + 2 * HELD_UP);
        assert_eq!(writes.due(), None, "nothing is left to drop");
        writes.expire(from + 3 * HELD_UP);
        assert_eq!(writes.due(), None, "the client waits for the PTY alone");
        assert_eq!(rest(&mut writes), b"next");
    }

    /// #2251: only a wait that goes on is timed: a client that waited and
    /// was lost does not shorten the next one's.
    #[test]
    fn a_wait_that_ended_does_not_shorten_the_next() {
        let mut writes = PtyWrites::default();
        writes.input(1, b"left ");
        writes.leave(1);
        writes.input(2, b"lost");
        writes.expire(Duration::ZERO);
        writes.discard(2);
        writes.expire(HELD_UP / 2);
        writes.input(3, b"next");
        writes.expire(HELD_UP);
        assert_eq!(rest(&mut writes), b"left next");
    }
}
