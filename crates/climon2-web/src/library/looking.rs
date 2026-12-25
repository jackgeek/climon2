//! Who is looking, for the notifications (#1421; resolution #927, items 16
//! to 20): what the web views report of themselves, what they did with the
//! toasts, and which sessions are viewed there. What follows from it is
//! decided where notifications are held ([`crate::push`]).
//!
//! A web view whose connection was lost is nobody who looks, from the
//! moment that is found: it is away (`grace`), and reports nothing. One that
//! was closed is not there. What a terminal shows is not known here, only
//! that its session no longer needs attention.
use super::{
    library::toast::{self, Toast},
    reference,
    viewers::{Viewer, Viewers},
};
use crate::{
    pairing::Whose,
    push::{Answered, Kind, Looking, Viewed},
    showing::{How, Page, Presence, Viewing},
};

/// What a notification says that a toast of `kind` says too.
fn told(kind: toast::Kind) -> Option<Kind> {
    match kind {
        toast::Kind::Attention => Some(Kind::Attention),
        toast::Kind::Succeeded => Some(Kind::Succeeded),
        toast::Kind::Failed => Some(Kind::Failed),
        _ => None,
    }
}

/// The session that `toast` is about and what it did, when a notification
/// says it too.
fn news(toast: &Toast) -> Option<(String, Kind)> {
    toast.session.as_ref().map(reference).zip(told(toast.kind))
}

impl<H> Viewer<H> {
    /// The paired browser whose web view it is, once its page said so.
    fn whose(&self) -> Option<&Whose> {
        self.page.as_ref().map(Page::whose)
    }

    /// Whether the user is at it: it can be seen and has the focus. One that
    /// did not say yet which page it is counts too, for the one turn that
    /// may take: whose notifications it stands in for is not known.
    fn in_front(&self) -> bool {
        self.visible() && (self.focused() || self.page.is_none())
    }

    /// The session that is viewed in it, as the library judges it too:
    /// drawn whole, with the user's focus and nothing before it. A session
    /// that ended is viewed as well, by its history. Where there is nothing
    /// to draw, what the page says in its place is viewed.
    fn views(&self) -> Option<Viewed> {
        let drawn = !self.empty;
        let presence = if drawn {
            self.presence()
        } else {
            self.report.presence
        };
        let viewed = presence == Presence::Viewed && self.focused() && !self.toast.shown;
        let session = self.selected.clone().filter(|_| viewed)?;
        Some(Viewed { session, drawn })
    }
}

impl<H> Viewers<H> {
    /// The web view `view` did `how` with `toast`, the one it is to show.
    pub(super) fn answers(&mut self, view: Viewing, how: How, toast: Option<Toast>) {
        let browser = self.views.get(&view).and_then(Viewer::whose).cloned();
        let answered = toast
            .as_ref()
            .and_then(news)
            .map(|(session, kind)| Answered {
                session,
                kind,
                how,
                browser,
            });
        self.answered.extend(answered);
    }

    /// Who is looking at the end of this turn.
    pub(super) fn looking(&self) -> Looking {
        let viewers = || self.views.values();
        let seen = viewers().filter(|viewer| viewer.visible());
        let front = viewers().filter(|viewer| viewer.in_front());
        Looking {
            in_front: viewers().any(Viewer::in_front),
            front: front.filter_map(Viewer::whose).cloned().collect(),
            visible: seen.filter_map(Viewer::whose).cloned().collect(),
            viewed: viewers().filter_map(Viewer::views).collect(),
            answered: self.answered.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    // WPUSH-04 of the web monitor acceptance documents, in the crate: who
    // looks, as the web views say it, against a monitor library that the
    // test plays. Each expectation is written from that row, from
    // resolution #927 (items 17 to 19) and from the web view protocol's
    // pages of `report` and the toasts.
    use super::super::viewers::{
        Standing,
        tests::{SESSION, Shown, controlled},
    };
    use super::*;
    use crate::showing::{
        Ask, Report, Toasted,
        coming_tests::{elsewhere, page},
        tests::VIEWED,
    };
    use climon2_monitor::SessionAt;

    const REFERENCE: &str = "0d5c0000-0000-4000-8000-000000000001";

    fn toast(kind: toast::Kind) -> Toast {
        Toast {
            kind,
            session: Some(SessionAt::local(REFERENCE.parse().unwrap())),
            machine: None,
            label: "label".to_owned(),
            detail: None,
        }
    }

    fn without_focus() -> Report {
        Report {
            focused: false,
            ..VIEWED
        }
    }

    fn hidden() -> Report {
        Report {
            focused: false,
            visible: false,
            presence: Presence::Covered,
            ..VIEWED
        }
    }

    /// Whether a web view is in front, and the browsers whose can be seen.
    fn looks(shown: &Shown) -> (bool, Vec<Whose>) {
        let looking = shown.views.looking();
        (looking.in_front, looking.visible)
    }

    fn whose(page: Page) -> Whose {
        page.whose().clone()
    }

    /// N17, N19: a web view that can be seen stands for its paired browser,
    /// and is in front with the focus alone. A hidden one, one whose
    /// connection was lost and one that is closed are neither. Until it is
    /// known which browser's it is, one that can be seen is in front.
    #[test]
    fn wpush_04_who_looks_is_what_each_web_view_reports_while_it_is_connected() {
        let mut shown = Shown::selected();
        assert_eq!(looks(&shown), (true, vec![]));
        shown.asks([Ask::Report(without_focus())]);
        assert_eq!(looks(&shown), (true, vec![]), "whose it is is not known");
        shown.asks([Ask::Report(hidden())]);
        assert_eq!(looks(&shown), (false, vec![]));

        shown.asks([Ask::Page(page("a")), Ask::Report(without_focus())]);
        let phone = whose(page("a"));
        assert_eq!(looks(&shown), (false, vec![phone.clone()]));
        shown.asks([Ask::Report(VIEWED)]);
        assert_eq!(looks(&shown), (true, vec![phone.clone()]));

        // Another browser's is in front, and this one's is seen beside it.
        let other = shown.exchange.line(VIEWED);
        other.ask(Ask::Page(elsewhere("b")));
        shown.asks([Ask::Report(without_focus())]);
        let laptop = whose(elsewhere("b"));
        assert_ne!(laptop, phone);
        assert_eq!(looks(&shown), (true, vec![phone, laptop.clone()]));

        shown.line.lingers();
        shown.turn();
        assert_eq!(shown.views.views.len(), 2, "kept for its grace");
        assert_eq!(looks(&shown), (true, vec![laptop]));
        drop(other);
        shown.turn();
        assert_eq!(looks(&shown), (false, vec![]));
    }

    /// N18: a session is viewed in a web view that drew it whole, has the
    /// focus and has nothing before it, a toast neither.
    #[test]
    fn wpush_04_a_session_is_viewed_where_its_user_sees_it_with_nothing_before_it() {
        let viewed = |shown: &Shown| {
            let viewed = shown.views.looking().viewed.into_iter();
            viewed
                .map(|viewed| (viewed.session, viewed.drawn))
                .collect::<Vec<_>>()
        };
        let drawn = |drawn| [(SESSION.to_owned(), drawn)];
        assert_eq!(viewed(&Shown::selected()), [], "not drawn yet");
        let mut shown = Shown::painted();
        assert_eq!(viewed(&shown), drawn(true));
        let glanced = Report {
            presence: Presence::Glanced,
            ..VIEWED
        };
        for report in [glanced, without_focus(), hidden()] {
            shown.asks([Ask::Report(report)]);
            assert_eq!(viewed(&shown), [], "{report:?}");
        }
        shown.asks([Ask::Report(VIEWED)]);
        shown.played.toasts.insert(1, 7);
        shown.turn();
        assert_eq!(viewed(&shown), drawn(true));
        shown.asks([Ask::Toast(Toasted {
            toast: 7,
            how: How::Shown,
        })]);
        assert_eq!(viewed(&shown), [], "the toast is in the way");
    }

    /// N18: of a session with nothing kept there is only how it stands to
    /// see, which is viewed as a session is.
    #[test]
    fn wpush_04_how_a_session_with_nothing_kept_stands_is_viewed_in_its_place() {
        let mut shown = Shown::selected();
        let nothing = Standing {
            view: "empty",
            period: None,
            ..controlled(SESSION, (1, 1))
        };
        shown.played.stands.insert(1, nothing);
        shown.turn();
        let viewed = |shown: &Shown| shown.views.looking().viewed;
        let empty = Viewed {
            session: SESSION.to_owned(),
            drawn: false,
        };
        assert_eq!(viewed(&shown), [empty]);
        for report in [without_focus(), hidden()] {
            shown.asks([Ask::Report(report)]);
            assert_eq!(viewed(&shown), [], "{report:?}");
        }
    }

    /// N17, N18: what a web view did with a toast that is news of a session
    /// is known for the turn it was said in, with the browser it is of. What
    /// it says of a toast that it is not to show is nothing.
    #[test]
    fn wpush_04_what_a_web_view_did_with_a_sessions_toast_is_known_for_one_turn() {
        let mut shown = Shown::new();
        shown.played.toasts.insert(1, 7);
        shown.played.said = Some(toast(toast::Kind::Attention));
        shown.asks([Ask::Page(page("a"))]);
        let did = |toast, how| Ask::Toast(Toasted { toast, how });
        shown.asks([did(6, How::Dismissed), did(7, How::Shown)]);
        let answered = |how| Answered {
            session: REFERENCE.to_owned(),
            kind: Kind::Attention,
            how,
            browser: Some(whose(page("a"))),
        };
        assert_eq!(shown.views.looking().answered, [answered(How::Shown)]);
        shown.turn();
        assert_eq!(shown.views.looking().answered, []);
        shown.asks([did(7, How::Dismissed)]);
        assert_eq!(shown.views.looking().answered, [answered(How::Dismissed)]);
        shown.played.said = Some(toast(toast::Kind::Copy));
        shown.asks([did(7, How::Dismissed)]);
        assert_eq!(shown.views.looking().answered, []);
    }

    /// N11, N15: the toasts of attention and of an outcome are what a
    /// notification tells of too, by the session's reference. No other is.
    #[test]
    fn wpush_04_only_a_toast_of_attention_or_an_outcome_is_news() {
        let kinds = [
            (toast::Kind::Attention, Some(Kind::Attention)),
            (toast::Kind::Succeeded, Some(Kind::Succeeded)),
            (toast::Kind::Failed, Some(Kind::Failed)),
            (toast::Kind::Copy, None),
            (toast::Kind::Notice, None),
        ];
        for (kind, told) in kinds {
            let expected = told.map(|told| (REFERENCE.to_owned(), told));
            assert_eq!(news(&toast(kind)), expected, "{kind:?}");
        }
        let of_none = Toast {
            session: None,
            ..toast(toast::Kind::Attention)
        };
        assert_eq!(news(&of_none), None);
    }
}
