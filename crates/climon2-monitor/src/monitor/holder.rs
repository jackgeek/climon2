//! Who shows a session, and what goes with showing it (#1313): one record
//! for each holder, looked up by the holder's identity. A holder is one
//! view of the consumer's in which a session is shown, such as the terminal
//! interface's canvas. Its record keeps the session it selected and what is
//! under way for it: a paste, a deferred acknowledgement and the session to
//! be taken back after a reconnect. What the consumer reports of the view,
//! its presence, focus and size, is asked for through the record each time
//! it matters and never kept, so none is ever stale (`consumer`).
//!
//! Pure: a record asks nothing of a session. The monitor does, by what the
//! record tells it.
use super::{Target, control};
use crate::{
    action::Paste as Part,
    attention::{self, Deferred, Next},
    consumer::Consumer,
    machine::SessionAt,
    reacquire::Reacquire,
    terminal::{Paste, Terminal},
};
use climon2_core::protocol::TerminalSize;
use climon2_link::PublicKey;
use std::collections::BTreeMap;

/// Which holder.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) struct HolderId(u64);

impl HolderId {
    /// The one holder of a consumer that shows one session at a time, as
    /// the terminal interface does.
    pub(crate) const SOLE: Self = Self(0);
}

/// Every holder's record, by its identity.
#[derive(Default)]
pub(crate) struct Holders(BTreeMap<HolderId, Holder>);

impl Holders {
    /// `id`'s record, if it has one yet: a holder without one shows
    /// nothing.
    pub(crate) fn get(&self, id: HolderId) -> Option<&Holder> {
        self.0.get(&id)
    }

    /// `id`'s record to change, made the first time it is needed.
    pub(crate) fn at(&mut self, id: HolderId) -> &mut Holder {
        self.0.entry(id).or_default()
    }
}

/// One holder's record.
#[derive(Default)]
pub(crate) struct Holder {
    /// The session it selected: none until initial selection or its user
    /// selects one, and no arrival ever moves it.
    selected: Option<SessionAt>,
    /// The session taken back for it after a reconnect, if one is (#505).
    reacquire: Reacquire,
    /// The paste under way and the target it goes to, while that target
    /// takes input; none while none is, or once its target changed.
    pasting: Option<Pasting>,
    /// The acknowledgement an explicit action deferred until its target is
    /// viewed (#114).
    acknowledging: Option<Deferred>,
}

/// A paste going to its target.
struct Pasting {
    target: Target,
    /// The application had bracketed paste on when the paste began.
    bracketed: bool,
}

/// What it selected, and how the consumer shows that now.
impl Holder {
    pub(crate) fn selected(&self) -> Option<&SessionAt> {
        self.selected.as_ref()
    }

    /// Whether `id` is the session it selected.
    pub(crate) fn selects(&self, id: &SessionAt) -> bool {
        self.selected.as_ref() == Some(id)
    }

    /// Makes `id` its selection, and returns the session that is no longer
    /// shown, if this changed it: then no session is taken back by itself
    /// after a reconnect either (#505).
    pub(crate) fn select(&mut self, id: Option<SessionAt>) -> Option<SessionAt> {
        if self.selected == id {
            return None;
        }
        self.reacquire.moved();
        std::mem::replace(&mut self.selected, id)
    }

    /// The selected session while the consumer paints its canvas
    /// (`Presence::painted`), whether or not it has room for it.
    pub(crate) fn painted(&self, consumer: &dyn Consumer) -> Option<&SessionAt> {
        let painted = consumer.presence().painted();
        self.selected.as_ref().filter(|_| painted)
    }

    /// The selected session while the consumer shows its canvas: it paints
    /// it and has room for it.
    pub(crate) fn shown(&self, consumer: &dyn Consumer) -> Option<&SessionAt> {
        self.painted(consumer).filter(|_| consumer.size().is_some())
    }

    /// The selected session while it has the user's focus: in the consumer
    /// (`Presence::attended`), whose window has focus.
    pub(crate) fn focused(&self, consumer: &dyn Consumer) -> Option<&SessionAt> {
        let focused = consumer.focused() && consumer.presence().attended();
        self.selected.as_ref().filter(|_| focused)
    }

    /// The selected session and the size the consumer can show it at,
    /// while it has room for one.
    pub(crate) fn sized(&self, consumer: &dyn Consumer) -> Option<(&SessionAt, TerminalSize)> {
        self.selected.as_ref().zip(consumer.size())
    }
}

/// The paste under way (spec #73, "Paste rules", "Target changes").
impl Holder {
    /// A paste begins for `target`, whose application has bracketed paste
    /// on or not; with none taking input, all of it is discarded.
    pub(crate) fn paste(&mut self, target: Option<(Target, bool)>) {
        self.pasting = target.map(|(target, bracketed)| Pasting { target, bracketed });
    }

    /// The next `part` of the paste under way as its target is sent it,
    /// its last part ending it; none once the paste was cut.
    pub(crate) fn pasted(&mut self, part: Part) -> Option<(Target, Paste)> {
        let ends = part.ends;
        let pasting = self.pasting.as_ref()?;
        let paste = Paste {
            bracketed: pasting.bracketed,
            starts: part.starts,
            bytes: part.bytes,
            ends,
        };
        let sent = (pasting.target.clone(), paste);
        self.pasting.take_if(|_| ends);
        Some(sent)
    }

    /// Cuts the paste under way unless its target still takes input as
    /// `current`: the rest of it is discarded. Returns the target when its
    /// application is owed the end marker of a bracketed paste.
    pub(crate) fn cut(&mut self, current: Option<&Target>) -> Option<Target> {
        self.pasting
            .take_if(|pasting| Some(&pasting.target) != current)
            .filter(|pasting| pasting.bracketed)
            .map(|pasting| pasting.target)
    }
}

/// The acknowledgement deferred until its target is viewed (#114).
impl Holder {
    /// An explicit action on the selected session acknowledges its pending
    /// attention once it is viewed.
    pub(crate) fn defer(&mut self) {
        self.acknowledging = self.selected.clone().map(Deferred::new);
    }

    /// Advances the deferred acknowledgement against the selected session's
    /// `terminal` as the frame just painted left it: returned to be
    /// submitted once `viewing`, kept while not, dropped once the target
    /// context changed.
    pub(crate) fn acknowledge(
        &mut self,
        terminal: Option<&Terminal>,
        viewing: bool,
        consumer: &dyn Consumer,
    ) -> Option<Target> {
        let deferred = self.acknowledging.take()?;
        let target = attention::Target {
            id: self.selected.as_ref(),
            covered: !consumer.presence().painted(),
            control: control(terminal),
            authority: terminal.and_then(Terminal::authority),
            viewing,
        };
        match deferred.next(&target) {
            Next::Submit(id, authority) => return Some((id, authority)),
            Next::Wait(deferred) => self.acknowledging = Some(deferred),
            Next::Cancel => {}
        }
        None
    }
}

/// The session waiting to be taken back after a reconnect ([`Reacquire`]).
impl Holder {
    /// A link ended, and the clients of `open` went with it.
    pub(crate) fn unlinked(&mut self, open: Vec<SessionAt>) {
        self.reacquire.unlinked(open, self.selected.as_ref());
    }

    /// `relay` has linked again.
    pub(crate) fn relinked(&mut self, relay: PublicKey) {
        self.reacquire.relinked(relay);
    }

    /// The client of `id` ended, while the monitor `controlled` it or not.
    pub(crate) fn lost(&mut self, id: &SessionAt, controlled: bool) {
        self.reacquire.lost(id, self.selects(id), controlled);
    }

    /// The relay of `id` started its new client.
    pub(crate) fn found(&mut self, id: &SessionAt) {
        self.reacquire.found(id);
    }

    /// `id`'s new client is open: whether to take control of it now, once.
    pub(crate) fn opened(&mut self, id: &SessionAt) -> bool {
        self.reacquire.opened(id)
    }
}

#[cfg(test)]
mod tests {
    //! Contract tests of the record: two holders in most of them, since
    //! what one shows is never to reach the other's.
    use super::*;
    use crate::{
        Presence,
        registry::View,
        terminal::{Authority, Presentation, Request},
        toast::Toast,
    };
    use climon2_vt::{Geometry, Limits, Parser};

    const OTHER: HolderId = HolderId(1);
    const ROOM: Option<TerminalSize> = Some(TerminalSize { cols: 80, rows: 24 });
    const RELAY: PublicKey = PublicKey::from_bytes([1; 32]);

    /// What a consumer reports of a view.
    struct Showing {
        presence: Presence,
        focused: bool,
        size: Option<TerminalSize>,
    }

    /// The view has everything a session can be given: it is viewed.
    const VIEWED: Showing = Showing {
        presence: Presence::Viewed,
        focused: true,
        size: ROOM,
    };

    impl Consumer for Showing {
        fn presence(&self) -> Presence {
            self.presence
        }

        fn highlighted(&self, _: &[View]) -> Option<Option<SessionAt>> {
            None
        }

        fn focused(&self) -> bool {
            self.focused
        }

        fn size(&self) -> Option<TerminalSize> {
            self.size
        }

        fn fits(&self, _: &Toast) -> bool {
            true
        }

        fn obscures(&self, _: &Toast, _: Option<(u16, u16)>) -> bool {
            false
        }
    }

    fn id(last: u8) -> climon2_core::SessionId {
        format!("0d5c0000-0000-4000-8000-0000000000{last:02x}")
            .parse()
            .unwrap()
    }

    fn at(last: u8) -> SessionAt {
        SessionAt::local(id(last))
    }

    fn authority(period: u64) -> Authority {
        Authority {
            generation: 1,
            period,
            restoration: 1,
        }
    }

    /// Two holders, the sole one showing session 1 and the other 2.
    fn two() -> Holders {
        let mut holders = Holders::default();
        holders.at(HolderId::SOLE).select(Some(at(1)));
        holders.at(OTHER).select(Some(at(2)));
        holders
    }

    fn part(starts: bool, bytes: &[u8], ends: bool) -> Part {
        Part {
            starts,
            bytes: bytes.to_vec(),
            ends,
        }
    }

    /// A record is found by its holder's identity and stays that holder's:
    /// a holder with none shows nothing, and one's selection leaves the
    /// other's as it was.
    #[test]
    fn a_record_is_its_holders_own() {
        assert!(Holders::default().get(HolderId::SOLE).is_none());
        let mut holders = two();
        assert!(holders.get(HolderId(2)).is_none());
        let selected = |holders: &Holders, id| holders.get(id).unwrap().selected().cloned();
        assert_eq!(selected(&holders, HolderId::SOLE), Some(at(1)));
        assert_eq!(selected(&holders, OTHER), Some(at(2)));
        holders.at(OTHER).select(None);
        assert_eq!(selected(&holders, OTHER), None);
        assert_eq!(selected(&holders, HolderId::SOLE), Some(at(1)));
        let sole = holders.at(HolderId::SOLE);
        assert!(sole.selects(&at(1)));
        assert!(!sole.selects(&at(2)));
    }

    /// A change of the selection names the session no longer shown, once;
    /// choosing the same one again leaves none.
    #[test]
    fn selecting_names_the_session_left() {
        let mut holder = Holder::default();
        assert_eq!(holder.select(Some(at(1))), None);
        assert_eq!(holder.select(Some(at(1))), None);
        assert_eq!(holder.select(Some(at(2))), Some(at(1)));
        assert_eq!(holder.selected(), Some(&at(2)));
        assert_eq!(holder.select(None), Some(at(2)));
        assert_eq!(holder.select(None), None);
        assert_eq!(holder.selected(), None);
    }

    /// What the consumer reports decides, each time it is asked, whether
    /// the selected session is painted, shown (with room), focused and
    /// sized; with nothing selected none is.
    #[test]
    fn what_is_shown_follows_the_consumers_reports() {
        use Presence::{Covered, Glanced, Viewed};
        let mut holder = Holder::default();
        assert_eq!(holder.painted(&VIEWED), None);
        assert_eq!(holder.shown(&VIEWED), None);
        assert_eq!(holder.focused(&VIEWED), None);
        assert_eq!(holder.sized(&VIEWED), None);
        holder.select(Some(at(1)));
        // Presence, window focus, room: painted, shown, focused, sized.
        for (presence, focused, size, expected) in [
            (Viewed, true, ROOM, [true, true, true, true]),
            (Viewed, false, ROOM, [true, true, false, true]),
            (Viewed, true, None, [true, false, true, false]),
            (Glanced, true, ROOM, [true, true, false, true]),
            (Covered, true, ROOM, [false, false, false, true]),
        ] {
            let consumer = Showing {
                presence,
                focused,
                size,
            };
            let id = at(1);
            let shows = |yes: bool| yes.then_some(&id);
            assert_eq!(holder.painted(&consumer), shows(expected[0]));
            assert_eq!(holder.shown(&consumer), shows(expected[1]));
            assert_eq!(holder.focused(&consumer), shows(expected[2]));
            assert_eq!(holder.sized(&consumer), shows(expected[3]).zip(size));
        }
    }

    /// A paste goes part by part to the target it began for, through its
    /// last part, and only its own holder has it under way.
    #[test]
    fn a_paste_goes_to_the_target_it_began_for_until_it_ends() {
        let mut holders = two();
        let target = (at(1), authority(4));
        holders
            .at(HolderId::SOLE)
            .paste(Some((target.clone(), true)));
        assert_eq!(holders.at(OTHER).pasted(part(true, b"a", false)), None);
        assert_eq!(holders.at(OTHER).cut(None), None);
        let holder = holders.at(HolderId::SOLE);
        for (starts, bytes, ends) in [(true, b"a", false), (false, b"b", true)] {
            let paste = Paste {
                bracketed: true,
                starts,
                bytes: bytes.to_vec(),
                ends,
            };
            let sent = holder.pasted(part(starts, bytes, ends));
            assert_eq!(sent, Some((target.clone(), paste)));
        }
        assert_eq!(holder.pasted(part(false, b"c", false)), None, "it ended");
        assert_eq!(holder.cut(None), None, "nothing is owed");
        holder.paste(None);
        assert_eq!(holder.pasted(part(true, b"d", true)), None, "no target");
    }

    /// A paste whose target no longer takes input under the same authority
    /// is cut: its rest is discarded, and only a bracketed one is owed its
    /// end marker, once.
    #[test]
    fn a_paste_is_cut_once_its_target_changes() {
        let target = (at(1), authority(4));
        let changed = [
            None,
            Some((at(2), authority(4))),
            Some((at(1), authority(5))),
        ];
        for current in changed {
            for bracketed in [true, false] {
                let mut holder = Holder::default();
                holder.paste(Some((target.clone(), bracketed)));
                assert_eq!(holder.cut(Some(&target)), None, "unchanged");
                let sent = holder.pasted(part(true, b"a", false)).unwrap();
                assert_eq!(sent.1.bracketed, bracketed);
                let owed = bracketed.then(|| target.clone());
                assert_eq!(holder.cut(current.as_ref()), owed);
                assert_eq!(holder.pasted(part(false, b"b", true)), None);
                assert_eq!(holder.cut(current.as_ref()), None, "once");
            }
        }
    }

    /// A terminal whose client was granted control in `period`.
    fn controlled(period: u64) -> Terminal {
        let mut terminal = Terminal::new(Limits {
            bytes: 1 << 20,
            history_rows: 100,
        });
        let geometry = Geometry::for_host(80, 24).unwrap();
        let granted = Presentation::Granted(authority(period), geometry);
        let ready: Option<Request> = terminal.present(&mut Parser::new(), granted);
        assert_eq!(ready, None);
        terminal
    }

    /// STA-08: an acknowledgement waits until its session is viewed, then
    /// goes once under the authority held, and the other holder has none.
    #[test]
    fn a_deferred_acknowledgement_goes_once_its_session_is_viewed() {
        let mut holders = two();
        let terminal = controlled(4);
        holders.at(HolderId::SOLE).defer();
        let other = holders.at(OTHER);
        assert_eq!(other.acknowledge(Some(&terminal), true, &VIEWED), None);
        let holder = holders.at(HolderId::SOLE);
        let acknowledge =
            |holder: &mut Holder, viewing| holder.acknowledge(Some(&terminal), viewing, &VIEWED);
        assert_eq!(acknowledge(holder, false), None);
        let target = Some((at(1), authority(4)));
        assert_eq!(acknowledge(holder, true), target);
        assert_eq!(acknowledge(holder, true), None, "once");
    }

    /// STA-08: a deferred acknowledgement is dropped for good once the
    /// selection changes, a modal covers the session or control is not
    /// held; and one deferred with nothing selected is none.
    #[test]
    fn a_deferred_acknowledgement_is_dropped_once_its_context_changes() {
        let terminal = controlled(4);
        let covered = Showing {
            presence: Presence::Covered,
            ..VIEWED
        };
        let deferred = || {
            let mut holder = Holder::default();
            holder.select(Some(at(1)));
            holder.defer();
            holder
        };
        let mut moved = deferred();
        moved.select(Some(at(2)));
        assert_eq!(moved.acknowledge(Some(&terminal), true, &VIEWED), None);
        moved.select(Some(at(1)));
        let mut hidden = deferred();
        assert_eq!(hidden.acknowledge(Some(&terminal), true, &covered), None);
        let mut uncontrolled = deferred();
        assert_eq!(uncontrolled.acknowledge(None, true, &VIEWED), None);
        let mut none = Holder::default();
        none.defer();
        none.select(Some(at(1)));
        for mut holder in [moved, hidden, uncontrolled, none] {
            assert_eq!(holder.acknowledge(Some(&terminal), true, &VIEWED), None);
        }
    }

    /// LOSS-06: a session its holder selected and the monitor controlled as
    /// its client ended is taken back for that holder, once; not for a
    /// holder that shows another session, nor one never controlled, nor
    /// after a change of the selection.
    #[test]
    fn a_session_lost_while_selected_is_taken_back_for_its_holder() {
        let mut holders = two();
        holders.at(HolderId::SOLE).lost(&at(1), true);
        holders.at(OTHER).lost(&at(1), true);
        assert!(!holders.at(OTHER).opened(&at(1)));
        let holder = holders.at(HolderId::SOLE);
        assert!(holder.opened(&at(1)));
        assert!(!holder.opened(&at(1)), "once");
        holder.lost(&at(1), false);
        assert!(!holder.opened(&at(1)), "not controlled");
        holder.lost(&at(1), true);
        holder.select(Some(at(1)));
        assert!(holder.opened(&at(1)), "the selection did not change");
        holder.lost(&at(1), true);
        holder.select(Some(at(3)));
        holder.select(Some(at(1)));
        assert!(!holder.opened(&at(1)), "it changed");
    }

    /// LOSS-06 (#737, #1163): the end of a link settles which session was
    /// selected; it is taken back once its relay links again and starts its
    /// new client.
    #[test]
    fn a_remote_session_is_taken_back_once_its_relay_links_again() {
        let remote = SessionAt::remote(RELAY, id(1));
        let returns = |unlinked: bool, relinked: bool, found: bool| {
            let mut holder = Holder::default();
            holder.select(Some(remote.clone()));
            if unlinked {
                holder.unlinked(vec![remote.clone()]);
            }
            // The relay links again before the old client's end is heard.
            if relinked {
                holder.relinked(RELAY);
            }
            holder.lost(&remote, true);
            if found {
                holder.found(&remote);
            }
            holder.opened(&remote)
        };
        assert!(returns(true, true, true));
        assert!(!returns(false, true, true), "its link's end unheard");
        assert!(!returns(true, false, true), "no relink");
        assert!(!returns(true, true, false), "no new client yet");
    }
}
