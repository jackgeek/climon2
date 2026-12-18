//! A session's annotations (#861): saving them, what its client reports
//! of them, and why they cannot be set now.
use super::*;
use crate::annotations::{Annotating, Change, ReadOnly};

impl Monitor {
    /// Whether `id`'s annotations can be set now, and if not, why: the
    /// session has ended, it is not connected, or its connection did not
    /// select `annotations-v1` (annotations.md, "Read-only").
    pub fn annotatable(&self, id: &SessionAt) -> Result<(), ReadOnly> {
        if self.registry.finished(id) {
            Err(ReadOnly::Ended)
        } else if !self.registry.connected(id) {
            Err(ReadOnly::NotConnected)
        } else if !self.annotations.selected(id) {
            Err(ReadOnly::Unsupported)
        } else {
            Ok(())
        }
    }

    /// Saves `change` of `id`'s annotations; one that cannot be set now is
    /// answered at once with why.
    pub(super) fn annotate(&mut self, id: SessionAt, change: Change) {
        if let Err(why) = self.annotatable(&id) {
            let saved = self.annotations.saved(&id, change, Err(why.to_string()));
            self.events.push(Event::Annotations(id, saved));
            return;
        }
        self.annotations.saving(&id, change.clone());
        self.supervisor.request(&id, Request::Annotate(change));
    }

    /// What `id`'s client reported of its annotations: another monitor's
    /// change is told to the consumer.
    pub(super) fn annotated(&mut self, id: &SessionAt, annotating: Annotating) {
        if let Some(annotated) = self.annotations.heard(id, annotating) {
            self.events.push(Event::Annotations(id.clone(), annotated));
        }
    }

    /// The answer to a save of `id`'s annotations, told to the consumer;
    /// any other presentation is none.
    pub(super) fn saved(&mut self, id: &SessionAt, presentation: &Presentation) {
        if let Presentation::Answered(Request::Annotate(change), answer) = presentation {
            let result = answer.clone().map_err(|declined| declined.why);
            let saved = self.annotations.saved(id, change.clone(), result);
            self.events.push(Event::Annotations(id.clone(), saved));
        }
    }
}
