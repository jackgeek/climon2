//! Yield and Retake (`yield-v1`, ADR 0019): a monitor gives up a session it
//! stops showing, staying connected as a passive monitor connection, and
//! takes it back by the control period it held only if nobody has
//! controlled the session since.
use super::{Role, Session, ids};
use crate::control::{ConnectionId, Period, Retaken};
use climon2_core::wire::{Counter, Family, OperationalCode, Retake, Success};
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
