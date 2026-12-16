//! A session's annotations (`annotations-v1`, #607, ADR 0015): the name,
//! colour and note the daemon holds for the session's life and reports by
//! value to every connection that selected the family, whatever its
//! control. They are never logged.
use super::{Session, error};
use climon2_core::wire::{
    AnnotationsChanged, Change, ControlRecord, Error, Family, OperationalCode, Outcome,
    SetAnnotations, Success,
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
        let change = match self.admit_annotations(id, request) {
            Ok(change) => change,
            Err(error) => return self.reject_with(id, request_id, error),
        };
        let changed = self.annotations.apply(&change);
        if changed {
            let frame = AnnotationsChanged(self.annotations.clone()).to_frame();
            self.broadcast(Family::AnnotationsV1, &frame);
        }
        let stored = Success::Annotations { changed };
        self.respond(id, request_id, Outcome::Ok(stored));
    }

    /// The change a Set annotations asks for, or why it is refused, in
    /// order: the family, committed termination, then its fields.
    fn admit_annotations(&self, id: u64, request: &SetAnnotations) -> Result<Change, Error> {
        if !self.selects(id, Family::AnnotationsV1) {
            return Err(error(OperationalCode::UnsupportedCapability, NOT_SELECTED));
        }
        if self.control.terminating() {
            return Err(error(OperationalCode::SessionTerminating, TERMINATING));
        }
        request
            .change()
            .map_err(|invalid| error(OperationalCode::InvalidArgument, invalid.message()))
    }
}
