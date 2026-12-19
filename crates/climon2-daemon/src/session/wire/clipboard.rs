//! A session's clipboard copy (`clipboard-v1`, #476, ADR 0023): the daemon
//! holds the last copy the command made, in memory, for the session's
//! life. Every connection that selected the family, whatever its control,
//! is told that a copy was made, with its number and size, and pulls the
//! bytes when it wants them. Log lines name sizes, never bytes.
use super::{Session, error};
use crate::clipboard::{Copy, Written};
use climon2_core::wire::{
    Clipboard, CopyChunk, CopyNotice, Counter, Error, Family, Frame, HeldCopy, OperationalCode,
    Outcome, Success,
};
use std::{io, num::NonZeroU64, sync::Arc};

const NOT_SELECTED: &str = "clipboard-v1 was not selected";
const IN_FLIGHT: &str = "this connection's earlier pull has not ended";
/// A pull's bytes are queued only while its connection has fewer bytes
/// than this waiting to be written, so a slow reader holds little more.
const PULL_WINDOW: usize = 1024 * 1024;

/// Whether a connection with `queued` bytes waiting to be written takes
/// more of its pull now.
fn room(queued: usize) -> bool {
    queued < PULL_WINDOW
}

/// The last copy the command made, if any, and the number the next one
/// takes: copies are numbered from 1 for each session.
pub(in crate::session) struct Copies {
    held: Option<(NonZeroU64, Copy)>,
    next: NonZeroU64,
}

impl Default for Copies {
    fn default() -> Self {
        Self {
            held: None,
            next: NonZeroU64::MIN,
        }
    }
}

impl Copies {
    /// Holds `copy` in place of the last one, and returns its notice.
    fn hold(&mut self, copy: Copy) -> HeldCopy {
        let number = self.next;
        self.next = number.saturating_add(1);
        self.held = Some((number, copy));
        self.notice().expect("a copy was just held")
    }

    /// The number and size of the copy held, if any.
    fn notice(&self) -> Option<HeldCopy> {
        let (number, copy) = self.held.as_ref()?;
        Some(HeldCopy {
            number: Counter::from(*number),
            size: copy.size(),
        })
    }

    /// The copy held, to send to one connection.
    fn pull(&self) -> Option<Pull> {
        let (_, copy) = self.held.as_ref()?;
        Some(Pull {
            bytes: copy.bytes(),
            sent: 0,
        })
    }
}

/// One connection's pull in flight: the copy as it was at the request, and
/// how much of it was queued. A newer copy does not change it.
pub(super) struct Pull {
    bytes: Arc<[u8]>,
    sent: usize,
}

impl Pull {
    /// The next bytes, at most a Display's, or none when all were taken.
    fn next(&mut self) -> Option<CopyChunk> {
        let rest = &self.bytes[self.sent..];
        let chunk = &rest[..rest.len().min(Clipboard::CHUNK_BYTES)];
        self.sent += chunk.len();
        CopyChunk::new(chunk.to_vec())
    }
}

/// Logs a pull by connection `id` of `copy`, by its number and size, never
/// its bytes.
fn logged(id: u64, copy: Option<HeldCopy>) {
    match copy {
        Some(copy) => {
            tracing::debug!(connection_id = id, copy = %copy.number, bytes = copy.size, "copy pulled")
        }
        None => tracing::debug!(connection_id = id, "no copy to pull"),
    }
}

impl<C: FnMut() -> io::Result<()>> Session<'_, C> {
    /// A clipboard write the command made. A copy replaces the one held
    /// and its notice reaches every connection that selected
    /// `clipboard-v1`, in output order and whatever the control state. A
    /// write too large to hold replaces nothing, and its notice names the
    /// session's limit.
    pub(in crate::session) fn report_clipboard(&mut self, written: Written) {
        let notice = match written {
            Written::Copy(copy) => {
                let held = self.copies.hold(copy);
                tracing::debug!(copy = %held.number, bytes = held.size, "copy held");
                Clipboard::Notice(CopyNotice::Copied(held))
            }
            Written::TooLarge => {
                let limit = self.options.clipboard.bytes();
                tracing::debug!(limit, "copy too large to hold");
                Clipboard::Notice(CopyNotice::TooLarge(
                    NonZeroU64::new(limit).expect("a limit is at least 1024"),
                ))
            }
        };
        self.broadcast(Family::ClipboardV1, &notice.to_frame());
    }

    /// The notice of the copy held, right after a connection's Initial
    /// metadata and annotations, when its Open selected the family and a
    /// copy is held.
    pub(super) fn initial_copy(&mut self, id: u64) {
        let held = self.copies.notice();
        if let Some(held) = held.filter(|_| self.selects(id, Family::ClipboardV1)) {
            self.send_wire(id, &Clipboard::Notice(CopyNotice::Held(held)).to_frame());
        }
    }

    /// Pull clipboard from any connection that selected the family,
    /// whatever its role or control. The answer names the copy held, whose
    /// bytes then follow from that moment's copy; with no copy held it is
    /// a success that names none, and nothing follows.
    pub(super) fn pull_clipboard(&mut self, id: u64, request_id: Counter) {
        let pull = match self.admit_pull(id) {
            Ok(pull) => pull,
            Err(error) => return self.reject_with(id, request_id, error),
        };
        let copy = self.copies.notice().filter(|_| pull.is_some());
        logged(id, copy);
        if let Some(opened) = self.opened.get_mut(&id) {
            opened.pull = pull;
        }
        self.respond(id, request_id, Outcome::Ok(Success::Clipboard { copy }));
    }

    /// The pull a Pull clipboard starts, none when no copy is held, or why
    /// it is refused, in order: the family, then a pull still in flight.
    fn admit_pull(&self, id: u64) -> Result<Option<Pull>, Error> {
        let opened = self.opened.get(&id);
        let Some(opened) = opened.filter(|opened| opened.selected.contains(&Family::ClipboardV1))
        else {
            return Err(error(OperationalCode::UnsupportedCapability, NOT_SELECTED));
        };
        if opened.pull.is_some() {
            return Err(error(OperationalCode::InvalidState, IN_FLIGHT));
        }
        Ok(self.copies.pull())
    }

    /// Queues what each pull in flight has room for: its next bytes, then
    /// the end record that closes it.
    pub(in crate::session) fn deliver_copies(&mut self) {
        let pulling = self
            .opened
            .iter()
            .filter(|(_, opened)| opened.pull.is_some());
        let pulling: Vec<u64> = pulling.map(|(id, _)| *id).collect();
        for id in pulling {
            self.deliver_copy(id);
        }
    }

    fn deliver_copy(&mut self, id: u64) {
        while room(self.queued(id)) {
            let Some(frame) = self.pulled(id) else {
                return;
            };
            self.send_wire(id, &frame);
        }
    }

    /// The next record of the connection's pull: a chunk, or the end
    /// record, with which the pull is over. None once the connection has
    /// no pull, as when it was lost.
    fn pulled(&mut self, id: u64) -> Option<Frame> {
        let opened = self.opened.get_mut(&id)?;
        let next = opened.pull.as_mut()?.next();
        Some(match next {
            Some(chunk) => Clipboard::Chunk(chunk).to_frame(),
            None => {
                opened.pull = None;
                Clipboard::End.to_frame()
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A pull's bytes are queued while its connection has less than 1 MiB
    /// waiting, and no longer once it has 1 MiB.
    #[test]
    fn a_pull_is_fed_only_while_less_than_a_mebibyte_waits() {
        assert!(room(0));
        assert!(room(1024 * 1024 - 1));
        assert!(!room(1024 * 1024));
    }
}
