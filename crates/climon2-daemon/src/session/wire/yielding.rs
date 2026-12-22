//! Yield and Retake (`yield-v1`, ADR 0019): a monitor gives up a session it
//! stops showing, staying connected as a passive monitor connection, and
//! takes it back by the control period it held only if nobody has
//! controlled the session since.
use super::{Role, Session, ids, wire_geometry};
use crate::control::{Authority, ConnectionId, Period, Retaken};
use crate::session::delivery::{DISPLAY_CHUNK, last_screen_fits};
use climon2_core::wire::{
    ControlRecord, Counter, Display, Family, OperationalCode, RestorationBegin,
    RestorationComplete, Retake, Success,
};
use climon2_vt::Presentation;
use std::io;

const NOT_SELECTED: &str = "yield-v1 was not selected";

impl<C: FnMut() -> io::Result<()>> Session<'_, C> {
    /// Yield needs `yield-v1`, which only a monitor-mode Open selects. An
    /// attachment becomes a passive monitor connection again: a
    /// controller's presentation is released and control passes to the
    /// most recently controlling remaining attachment, and nobody is
    /// promoted. All of it precedes the success, which says whether
    /// anything changed: a passive monitor connection's own Yield is an
    /// explicit no-op.
    pub(super) fn wire_yield(&mut self, id: u64, request_id: Counter) -> io::Result<()> {
        if !self.yield_selected(id, request_id) {
            return Ok(());
        }
        let (yielded, effects) = self.control.yield_control(ConnectionId(id));
        self.effects(effects)?;
        if yielded == Ok(true) {
            self.passive(id);
        }
        let yielded = yielded.map(|changed| Success::Yielded { changed });
        self.answer(id, request_id, yielded);
        Ok(())
    }

    /// Retake needs `yield-v1`. Granted, the grant and its restoration's
    /// beginning precede the success, as for Acquire; declined, the
    /// success says so and nothing else is sent.
    pub(super) fn wire_retake(&mut self, id: u64, request: Retake) -> io::Result<()> {
        if !self.yield_selected(id, request.request_id) {
            return Ok(());
        }
        let period = Period(request.period.get());
        let (retaken, effects) = self.control.retake(ConnectionId(id), period);
        self.effects(effects)?;
        self.answer(id, request.request_id, retaken.map(result));
        Ok(())
    }

    /// The session's last screen (#1913), as its command's result becomes
    /// final and before any connection hears of it: the connection that
    /// yielded control last, if nobody has controlled the session since and
    /// it is still a passive monitor connection, receives the session as a
    /// canonical restoration would show it, marked as the last screen. It
    /// is queued whole and at once, so it waits for no reader and delays
    /// nothing; one that would take the connection's queue past its limit
    /// is not sent at all, nor is any while a synchronized update is
    /// pending. It grants nothing: the connection stays passive.
    pub(super) fn send_last_screen(&mut self) {
        let Some((ConnectionId(id), authority)) = self.control.last_screen() else {
            return;
        };
        let passive =
            (self.opened.get(&id)).is_some_and(|opened| opened.role.attachment().is_none());
        if !passive || self.vt.sync_pending(crate::timers::now()) {
            return;
        }
        if let Some(chunks) = self.last_screen(self.queued(id)) {
            self.queue_last_screen(id, authority, chunks);
        }
    }

    /// The session's screen and history as a canonical restoration's
    /// Display payloads, unless with `queued` bytes they pass the queue's
    /// limit: then production stops, and nothing of it is kept.
    fn last_screen(&mut self, queued: usize) -> Option<Vec<Vec<u8>>> {
        let size = self.control.session_size();
        let mut presentation = Presentation::new(size.cols, size.rows);
        let (lead, mut restoration) = self.vt.canonical(&mut presentation);
        let mut total = queued + lead.len();
        let mut chunks = vec![lead];
        loop {
            let chunk = self
                .vt
                .produce(&mut restoration, &mut presentation, DISPLAY_CHUNK);
            total += chunk.bytes.len();
            if !last_screen_fits(total) {
                return None;
            }
            chunks.push(chunk.bytes);
            if chunk.done {
                return Some(chunks);
            }
        }
    }

    fn queue_last_screen(&mut self, id: u64, authority: Authority, chunks: Vec<Vec<u8>>) {
        let authority = ids(authority);
        let begin = RestorationBegin {
            authority,
            geometry: wire_geometry(self.control.session_size()),
            last_screen: true,
        };
        self.send_wire(id, &begin.to_frame());
        let payloads = chunks.iter().flat_map(|bytes| bytes.chunks(DISPLAY_CHUNK));
        for payload in payloads {
            let payload = payload.to_vec();
            self.send_wire(id, &Display { authority, payload }.to_frame());
        }
        self.send_wire(id, &RestorationComplete { authority }.to_frame());
    }

    /// Whether the connection's Open selected `yield-v1`; otherwise the
    /// request is rejected with `unsupported_capability`. A connection
    /// that opened nothing selected nothing.
    fn yield_selected(&mut self, id: u64, request_id: Counter) -> bool {
        let selected = self.selects(id, Family::YieldV1);
        if !selected {
            let code = OperationalCode::UnsupportedCapability;
            self.reject(id, request_id, code, NOT_SELECTED);
        }
        selected
    }

    /// The attachment `id` yielded: it is a passive monitor connection
    /// again, which holds no authority and receives none of the session's
    /// output.
    fn passive(&mut self, id: u64) {
        if let Some(opened) = self.opened.get_mut(&id) {
            opened.role = Role::Monitor;
        }
        self.deliveries.remove(&id);
        self.forget_controller(id);
    }
}

fn result(retaken: Retaken) -> Success {
    match retaken {
        Retaken::Granted(authority) => {
            let ids = ids(authority);
            Success::Retaken {
                period: ids.period,
                restoration_id: ids.restoration_id,
            }
        }
        Retaken::Declined => Success::RetakeDeclined {},
    }
}
