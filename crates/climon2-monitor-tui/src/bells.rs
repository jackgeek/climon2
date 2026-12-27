//! The bell of a toast Snapshot mode holds (#1508; toasts.md, "Behind
//! dialogs and in Snapshot mode"): it rings when the toast is held, and
//! not again when the toast shows after the mode ends. The library rings a
//! toast's bell once the frame showing its title is written, which for a
//! held toast is only after the mode. So the interface rings it early, and
//! this remembers each toast it rang for, to keep the library's bell for
//! the same toast from the host. A toast the library already rang for, as
//! one its consumer's layout handed back to the queue, never rings again
//! here either. Pure.
use climon2_monitor::toast::Toast;

/// Which toasts, among those shown or waiting, have rung.
#[derive(Debug, Default)]
pub(crate) struct Bells {
    /// Rung here while held: the library's bell for each is still to come,
    /// and is not rung.
    early: Vec<Toast>,
    /// Rung, with nothing more to come from the library.
    done: Vec<Toast>,
}

/// Takes one toast equal to `toast` out of `toasts`, and says whether
/// there was one.
fn take(toasts: &mut Vec<Toast>, toast: &Toast) -> bool {
    let found = toasts.iter().position(|each| each == toast);
    found.map(|at| toasts.remove(at)).is_some()
}

impl Bells {
    /// Snapshot mode holds `held`, in turn: how many bells ring for them
    /// now. Each toast that rings a bell does so once, the first time it
    /// is seen held, unless it has rung already.
    pub(crate) fn hold<'a>(&mut self, held: impl Iterator<Item = &'a Toast>) -> usize {
        let mut rung = [self.early.clone(), self.done.clone()].concat();
        let ringing = held.filter(|toast| toast.kind.rings());
        let new: Vec<_> = ringing.filter(|toast| !take(&mut rung, toast)).collect();
        self.early.extend(new.iter().copied().cloned());
        new.len()
    }

    /// The library rings for `shown`, the toast whose title was written:
    /// whether the host hears it. Not when it rang here while held.
    pub(crate) fn rings(&mut self, shown: Option<&Toast>) -> bool {
        let early = shown.is_some_and(|shown| take(&mut self.early, shown));
        self.done.extend(shown.cloned());
        !early
    }

    /// Forgets every toast but those `queued`: the shown one and those
    /// waiting.
    pub(crate) fn keep<'a>(&mut self, queued: impl Iterator<Item = &'a Toast>) {
        let queued: Vec<_> = queued.collect();
        for rung in [&mut self.early, &mut self.done] {
            rung.retain(|toast| queued.contains(&toast));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use climon2_monitor::toast::Kind;

    fn toast(kind: Kind, label: &str) -> Toast {
        Toast {
            kind,
            session: None,
            machine: None,
            label: label.to_owned(),
            detail: None,
        }
    }

    /// TST-07 (pure supplement): each attention or final-outcome toast held
    /// rings once, the first time it is held; no other kind rings; and the
    /// library's bell for a toast that rang while held is not heard, once.
    #[test]
    fn tst_07_a_held_toast_rings_once_and_not_again_when_it_shows() {
        let mut bells = Bells::default();
        let (vim, make) = (toast(Kind::Attention, "vim"), toast(Kind::Failed, "make"));
        let quiet = [
            Kind::Notice,
            Kind::Copy,
            Kind::Overflow,
            Kind::Hint,
            Kind::Unconfirmed,
            Kind::Transport,
        ]
        .map(|kind| toast(kind, "x"));
        assert_eq!(bells.hold(quiet.iter()), 0);
        assert_eq!(bells.hold([&vim].into_iter()), 1);
        assert_eq!(bells.hold([&vim, &make].into_iter()), 1, "only the new one");
        assert_eq!(bells.hold([&vim, &make].into_iter()), 0);
        let done = toast(Kind::Succeeded, "cargo");
        assert_eq!(bells.hold([&vim, &make, &done].into_iter()), 1);

        assert!(!bells.rings(Some(&vim)), "it rang when held");
        assert!(bells.rings(Some(&vim)), "only once is its bell kept back");
        assert!(bells.rings(None));
        assert!(!bells.rings(Some(&make)));
        assert!(bells.rings(Some(&quiet[0])));
    }

    /// TST-07 (pure supplement): two toasts that say the same each ring;
    /// a toast the library rang for never rings when it is held later; and
    /// a toast no longer shown or waiting is forgotten, so one that says
    /// the same later rings.
    #[test]
    fn tst_07_a_toast_rung_for_never_rings_again_while_it_is_queued() {
        let mut bells = Bells::default();
        let vim = toast(Kind::Attention, "vim");
        assert_eq!(bells.hold([&vim, &vim].into_iter()), 2);
        assert_eq!(bells.hold([&vim, &vim].into_iter()), 0);
        assert_eq!(bells.hold([&vim, &vim, &vim].into_iter()), 1);
        bells.keep(std::iter::empty());
        assert!(bells.rings(Some(&vim)), "forgotten, so the library's rings");
        // The library rang for it, and the layout handed it back.
        assert_eq!(bells.hold([&vim].into_iter()), 0);
        bells.keep([&vim].into_iter());
        assert_eq!(bells.hold([&vim].into_iter()), 0, "kept while queued");
        let make = toast(Kind::Failed, "make");
        bells.keep([&make].into_iter());
        assert_eq!(bells.hold([&vim].into_iter()), 1);
        bells.keep([&make].into_iter());
        assert!(bells.rings(Some(&vim)), "its early bell was forgotten too");
    }
}
