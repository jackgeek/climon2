//! A session's annotations as the monitor holds them (#861; the library's
//! seam "Annotations", decided on #618): its name, colour and note, the
//! last values its client reported, kept after the connection ends.
//! Whether a change came from this monitor's own save or from another
//! monitor is told apart here, and why they cannot be set now.
use crate::machine::SessionAt;
pub use climon2_core::wire::{Annotations, Change, Color, NAME_SCALARS, NOTE_BYTES, Name, Note};
use std::{collections::BTreeMap, fmt};

/// What a session's client reported of its annotations.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Annotating {
    /// Monitor Open selected `annotations-v1`, or did not.
    Selected(bool),
    /// The whole current value.
    Values(Annotations),
}

/// What the library tells its consumer about a session's annotations.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Annotated {
    /// A save its consumer asked for came to this: stored, or why not.
    Saved {
        change: Change,
        result: Result<(), String>,
    },
    /// These fields changed on another monitor.
    Elsewhere(Fields),
}

/// Which of the three fields.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Fields {
    pub name: bool,
    pub color: bool,
    pub note: bool,
}

impl Fields {
    /// The fields whose values differ between `before` and `after`.
    fn changed(before: &Annotations, after: &Annotations) -> Self {
        Self {
            name: before.name != after.name,
            color: before.color != after.color,
            note: before.note != after.note,
        }
    }

    fn any(self) -> bool {
        self.name || self.color || self.note
    }
}

/// Why a session's annotations cannot be set now (annotations.md,
/// "Read-only").
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReadOnly {
    /// Its daemon lacks `annotations-v1`, so its connection did not select
    /// it, locally or across a link (#862).
    Unsupported,
    Ended,
    NotConnected,
}

/// Each reason's text, in [`ReadOnly`]'s order.
const REASONS: [&str; 3] = [
    "This session's daemon cannot store a name, colour or note.",
    "The session has ended",
    "Not connected",
];

/// Why a save failed whose answer its connection did not live to bring.
const LOST: &str = "the connection was lost";

impl fmt::Display for ReadOnly {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(REASONS[*self as usize])
    }
}

/// One session's annotations: the values last reported, whether its
/// connection selected the family, and the saves not yet answered.
#[derive(Clone, Debug, Default)]
struct Held {
    values: Annotations,
    /// Values were reported at least once.
    known: bool,
    selected: bool,
    saving: Vec<Saving>,
}

/// A save not yet answered.
#[derive(Clone, Debug)]
struct Saving {
    change: Change,
    /// The values it brought were reported: the daemon stored it.
    stored: bool,
}

/// Every session's annotations.
#[derive(Debug, Default)]
pub(crate) struct Store {
    sessions: BTreeMap<SessionAt, Held>,
}

impl Store {
    /// `id`'s values as last reported: unset when none were.
    pub(crate) fn values(&self, id: &SessionAt) -> Annotations {
        self.sessions
            .get(id)
            .map(|held| held.values.clone())
            .unwrap_or_default()
    }

    /// Whether `id`'s current connection selected `annotations-v1`.
    pub(crate) fn selected(&self, id: &SessionAt) -> bool {
        self.sessions.get(id).is_some_and(|held| held.selected)
    }

    /// `change` was sent for `id`: the values it brings back are this
    /// monitor's own.
    pub(crate) fn saving(&mut self, id: &SessionAt, change: Change) {
        let stored = false;
        self.held(id).saving.push(Saving { change, stored });
    }

    /// What `id`'s client reported: a change of values that no save of
    /// this monitor's brought is another monitor's, after the first values
    /// a connection reports.
    pub(crate) fn heard(&mut self, id: &SessionAt, annotating: Annotating) -> Option<Annotated> {
        let held = self.held(id);
        match annotating {
            Annotating::Selected(selected) => {
                held.selected = selected;
                None
            }
            Annotating::Values(values) => held.reported(values),
        }
    }

    /// The answer to `change`'s save for `id`: it is no longer awaited.
    pub(crate) fn saved(
        &mut self,
        id: &SessionAt,
        change: Change,
        result: Result<(), String>,
    ) -> Annotated {
        let held = self.held(id);
        if let Some(at) = held.saving.iter().position(|each| each.change == change) {
            held.saving.remove(at);
        }
        Annotated::Saved { change, result }
    }

    /// `id`'s connection ended, and no save unanswered on it will be: each
    /// failed, but for one whose values were reported before the end.
    pub(crate) fn lost(&mut self, id: &SessionAt) -> Vec<Annotated> {
        let saving = std::mem::take(&mut self.held(id).saving);
        saving.into_iter().map(Saving::lost).collect()
    }

    /// `id`'s row went for good: what it held goes too.
    pub(crate) fn forget(&mut self, id: &SessionAt) {
        self.sessions.remove(id);
    }

    fn held(&mut self, id: &SessionAt) -> &mut Held {
        self.sessions.entry(id.clone()).or_default()
    }
}

impl Saving {
    /// What it came to when its connection ended before its answer.
    fn lost(self) -> Annotated {
        let result = self.stored.then_some(()).ok_or_else(|| LOST.to_owned());
        Annotated::Saved {
            change: self.change,
            result,
        }
    }
}

impl Held {
    /// New values: one of this monitor's saves brought them, when every
    /// field it named now has its value, otherwise another monitor did.
    fn reported(&mut self, values: Annotations) -> Option<Annotated> {
        let changed = Fields::changed(&self.values, &values);
        let known = std::mem::replace(&mut self.known, true);
        let own = self.saving.iter_mut().find(|saving| {
            let mut applied = values.clone();
            !saving.stored && !applied.apply(&saving.change)
        });
        self.values = values;
        if let Some(own) = own {
            own.stored = true;
            return None;
        }
        (known && changed.any()).then_some(Annotated::Elsewhere(changed))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id() -> SessionAt {
        SessionAt::local("00000000-0000-4000-8000-0000000000a1".parse().unwrap())
    }

    fn named(name: &str) -> Annotations {
        Annotations {
            name: Name::new(name.to_owned()),
            ..Annotations::default()
        }
    }

    fn rename(name: &str) -> Change {
        Change::new(Some(Name::new(name.to_owned())), None, None).unwrap()
    }

    /// ANN-08 (pure supplement): each read-only reason's text.
    #[test]
    fn ann_08_each_read_only_reason_says_why() {
        assert_eq!(
            ReadOnly::Unsupported.to_string(),
            "This session's daemon cannot store a name, colour or note."
        );
        assert_eq!(ReadOnly::Ended.to_string(), "The session has ended");
        assert_eq!(ReadOnly::NotConnected.to_string(), "Not connected");
    }

    /// ANN-07 (Library supplement): the first values a session reports are
    /// no change; later ones no save brought are another monitor's, naming
    /// the fields that changed; values reported again unchanged are none.
    #[test]
    fn ann_07_a_change_no_save_brought_is_another_monitors() {
        let mut store = Store::default();
        assert_eq!(store.values(&id()), Annotations::default());
        assert!(!store.selected(&id()));
        assert_eq!(store.heard(&id(), Annotating::Selected(true)), None);
        assert!(store.selected(&id()));
        assert_eq!(store.heard(&id(), Annotating::Values(named("api"))), None);
        assert_eq!(store.values(&id()), named("api"));
        let coloured = Annotations {
            color: Some(Color::Cyan),
            note: Note::new("n".to_owned()),
            ..named("api")
        };
        let elsewhere = Fields {
            name: false,
            color: true,
            note: true,
        };
        assert_eq!(
            store.heard(&id(), Annotating::Values(coloured.clone())),
            Some(Annotated::Elsewhere(elsewhere))
        );
        assert_eq!(store.heard(&id(), Annotating::Values(coloured)), None);
        let renamed = Fields {
            name: true,
            ..Fields::default()
        };
        let web = Annotations {
            name: Name::new("web".to_owned()),
            ..store.values(&id())
        };
        assert_eq!(
            store.heard(&id(), Annotating::Values(web)),
            Some(Annotated::Elsewhere(renamed))
        );
        store.forget(&id());
        assert_eq!(store.values(&id()), Annotations::default());
    }

    /// ANN-06 and ANN-07 (Library supplement): the values a save brings
    /// back are this monitor's own, never flagged, and its answer says what
    /// it came to; another monitor's change while a save is awaited is
    /// still flagged.
    #[test]
    fn ann_07_a_saves_own_values_are_not_another_monitors() {
        let mut store = Store::default();
        store.heard(&id(), Annotating::Values(named("api")));
        store.saving(&id(), rename("web"));
        let other = Annotations {
            color: Some(Color::Red),
            ..named("api")
        };
        let recoloured = Fields {
            color: true,
            ..Fields::default()
        };
        assert_eq!(
            store.heard(&id(), Annotating::Values(other)),
            Some(Annotated::Elsewhere(recoloured))
        );
        let own = Annotations {
            color: Some(Color::Red),
            ..named("web")
        };
        assert_eq!(store.heard(&id(), Annotating::Values(own.clone())), None);
        let saved = store.saved(&id(), rename("web"), Ok(()));
        assert_eq!(
            saved,
            Annotated::Saved {
                change: rename("web"),
                result: Ok(())
            }
        );
        let failed = store.saved(&id(), rename("x"), Err("refused".to_owned()));
        assert_eq!(
            failed,
            Annotated::Saved {
                change: rename("x"),
                result: Err("refused".to_owned())
            }
        );
        // A save answered before its values came is awaited no longer.
        store.saving(&id(), rename("db"));
        store.saved(&id(), rename("db"), Ok(()));
        let db = Annotations {
            name: Name::new("db".to_owned()),
            ..own
        };
        let renamed = Fields {
            name: true,
            ..Fields::default()
        };
        assert_eq!(
            store.heard(&id(), Annotating::Values(db)),
            Some(Annotated::Elsewhere(renamed))
        );
    }

    /// ANN-06 (Library supplement, #1203): a lost connection answers every
    /// save it leaves unanswered, once: one whose values were reported was
    /// stored, and any other failed; another monitor's change after the
    /// reported values is still that monitor's.
    #[test]
    fn ann_06_a_lost_connection_answers_its_saves() {
        let mut store = Store::default();
        store.heard(&id(), Annotating::Values(named("api")));
        assert_eq!(store.lost(&id()), []);
        for name in ["web", "db"] {
            store.saving(&id(), rename(name));
        }
        assert_eq!(store.heard(&id(), Annotating::Values(named("web"))), None);
        let renamed = Fields {
            name: true,
            ..Fields::default()
        };
        for other in ["api", "web"] {
            assert_eq!(
                store.heard(&id(), Annotating::Values(named(other))),
                Some(Annotated::Elsewhere(renamed)),
                "{other}"
            );
        }
        let answered = |name, result| Annotated::Saved {
            change: rename(name),
            result,
        };
        let lost = Err("the connection was lost".to_owned());
        assert_eq!(
            store.lost(&id()),
            [answered("web", Ok(())), answered("db", lost)]
        );
        assert_eq!(store.lost(&id()), []);
    }
}
