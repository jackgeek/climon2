//! What the web views did with the sessions, for the record (resolution
//! #1132, item 3; resolution #1263, item 29), from when the library's
//! thread knows it until the loop has recorded it.
//!
//! The loop knows whose web view each one is, and the library's thread
//! knows what becomes of the sessions. So the loop leaves the paired
//! browser of a web view with its line, and the library's thread leaves
//! here what that browser's web view did. It names a session by its
//! session reference and holds nothing of what the session shows.
use super::{Exchange, Line, Viewing};
use crate::{asked::Code, linking::Who};

/// What a web view did with a session.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum What {
    /// It shows the session, or what was kept of it.
    Shown,
    /// This web monitor controls the session for it from now on.
    Gained,
    /// As [`Self::Gained`], from the web view of this paired browser,
    /// which controlled the session until then.
    Taken(Who),
    /// It controls the session no longer.
    Lost,
    /// Its user confirmed a Kill, or a Delete when `kill` is false, which
    /// was refused with this code if it was.
    Asked { kill: bool, refused: Option<Code> },
    /// It was handed the session's clipboard copy of this many bytes.
    Pulled(usize),
}

/// What the web view of one paired browser did with one session.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Activity {
    pub(crate) by: Who,
    /// The session reference. None for a request that names no session of
    /// the list: what it names instead is the browser's own text.
    pub(crate) session: Option<String>,
    pub(crate) what: What,
}

impl Line {
    /// Its web view is one of the paired browser `by`, under the name it
    /// has now.
    pub(crate) fn is_of(&self, by: Who) {
        self.exchange.with(self.view, |slot| slot.by = Some(by));
    }
}

/// The library's side.
impl Exchange {
    /// The paired browser whose web view `view` is, once the loop said so
    /// and while anything is kept for it.
    pub(crate) fn by(&self, view: Viewing) -> Option<Who> {
        self.with(view, |slot| slot.by.clone())?
    }

    /// A web view did `activity`, which is to be recorded.
    pub(crate) fn acted(&self, activity: Activity) {
        self.slots().acted.push(activity);
    }
}

/// The loop's side.
impl Exchange {
    /// What the web views did with the sessions since the last call, in
    /// order.
    pub(crate) fn acts(&self) -> Vec<Activity> {
        std::mem::take(&mut self.slots().acted)
    }
}

#[cfg(test)]
mod tests {
    // Each expectation is written from resolution #1132, item 3.
    use super::super::tests::VIEWED;
    use super::*;
    use crate::linking::tests::who;

    /// What a web view did waits for the loop once, in order, whether its
    /// web view is still there or not. Whose web view it is, is known from
    /// when the loop said so until nothing is kept for it.
    #[test]
    fn wlog_02_what_web_views_did_waits_for_the_loop_once() {
        let exchange = Exchange::default();
        let line = exchange.line(VIEWED);
        assert_eq!(exchange.by(line.view), None);
        line.is_of(who());
        assert_eq!(exchange.by(line.view), Some(who()));
        let did = |what| Activity {
            by: who(),
            session: Some("0b7c".to_owned()),
            what,
        };
        exchange.acted(did(What::Shown));
        exchange.acted(did(What::Gained));
        exchange.forget(line.view);
        assert_eq!(exchange.by(line.view), None);
        assert_eq!(exchange.acts(), [did(What::Shown), did(What::Gained)]);
        assert_eq!(exchange.acts(), []);
    }
}
