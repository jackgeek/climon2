//! A session's annotations (`annotations-v1`, #607, ADR 0015): the name,
//! colour and note the daemon holds for the session's life and reports by
//! value to every connection that selected the family, whatever its
//! control. They are never logged.
use super::{Session, error};
use climon2_core::wire::{
    AnnotationsChanged, ControlRecord, Family, OperationalCode, Outcome, SetAnnotations, Success,
};
use std::io;

const NOT_SELECTED: &str = "annotations-v1 was not selected";
const TERMINATING: &str = "the session is terminating";

impl<C: FnMut() -> io::Result<()>> Session<'_, C> {
    /// The current annotations right after a connection's Initial
    /// metadata, when its Open selected the family: the two are its
    /// initial barrier.
    pub(super) fn initial_annotations(&mut self, id: u64) {
        if self.selects(id, Family::AnnotationsV1) {
            let frame = AnnotationsChanged(self.annotations.clone()).to_frame();
            self.send_wire(id, &frame);
        }
    }

    /// Set annotations from any connection that selected the family,
    /// whatever its role or control; committed termination refuses it,
    /// and so does any invalid field, with nothing changed. A change
    /// reaches every subscriber, the sender included, before the sender's
    /// Response.
    pub(super) fn set_annotations(&mut self, id: u64, request: &SetAnnotations) {
        let request_id = request.request_id;
        if !self.selects(id, Family::AnnotationsV1) {
            let code = OperationalCode::UnsupportedCapability;
            return self.reject(id, request_id, code, NOT_SELECTED);
        }
        if self.control.terminating() {
            let code = OperationalCode::SessionTerminating;
            return self.reject(id, request_id, code, TERMINATING);
        }
        let change = match request.change() {
            Ok(change) => change,
            Err(invalid) => {
                let error = error(OperationalCode::InvalidArgument, invalid.message());
                return self.reject_with(id, request_id, error);
            }
        };
        let changed = self.annotations.apply(&change);
        if changed {
            let frame = AnnotationsChanged(self.annotations.clone()).to_frame();
            self.broadcast(Family::AnnotationsV1, &frame);
        }
        let stored = Success::Annotations { changed };
        self.respond(id, request_id, Outcome::Ok(stored));
    }
}
