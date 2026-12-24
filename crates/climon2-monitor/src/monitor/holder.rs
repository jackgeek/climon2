//! Who shows a session, and what goes with showing it (#1313, #1314): one
//! record for each holder, looked up by the holder's identity. A holder is one
//! view of the consumer's in which a session is shown, such as the terminal
//! interface's canvas. Its record keeps the session it selected and what is
//! under way for it: a paste, a deferred acknowledgement and the session to
//! be taken back after a reconnect. What the consumer reports of the view,
//! its presence, focus and size, is asked for through the record each time
//! it matters and never kept, so none is ever stale (`consumer`).
//!
//! A view that selected a session it does not hold, because another view
//! does, reads it (#1315): its record says so and keeps its position in the
//! session's history. Only the holder's selection asks anything of the
//! session.
//!
//! Pure: a record asks nothing of a session. The monitor does, by what the
//! record tells it.
use super::{Target, control};
use crate::consumer::view;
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

/// Which holder: one view of the consumer's that shows a session.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct HolderId(u64);

impl HolderId {
    /// The one holder of a consumer that shows one session at a time, as
    /// the terminal interface does. The monitor starts with it, and
    /// initial selection is made for it.
    pub const SOLE: Self = Self(0);
}

/// What a holder does about control of a session it comes to show without
/// its user choosing it: one its selection falls to, and the selected one
/// once its client opens.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Returning {
    /// Takes control, whoever has it: the terminal interface's rule (owner
    /// decision, 2026-12-22). As a client opens it does not where another
    /// client took the session from this monitor, or the monitor dropped
    /// the client itself, until its user asks for the session (#1963).
    TakeControl,
    /// Takes nothing from anyone: a session whose connection was lost is
    /// retaken by its control period, only if nobody has controlled it
    /// since, and one the selection falls to is only selected (#1137).
    Retake,
}

/// Every holder's record, by its identity, from when it joins until it
/// parts. A holder with no record shows nothing. A session is shown by one
/// holder at most, which [`Monitor::show`](super::Monitor::show) decides.
pub(crate) struct Holders {
    records: BTreeMap<HolderId, Holder>,
    /// The identity the next holder to join gets: none is used twice.
    next: u64,
    /// A holder that never selects anything and hears every ending: what it
    /// heard, one that joins later is to know (#737).
    joining: Holder,
}

impl Holders {
    /// The one holder every monitor starts with.
    pub(crate) fn new() -> Self {
        let sole = Holder::new(Returning::TakeControl, Reacquire::default());
        Self {
            records: BTreeMap::from([(HolderId::SOLE, sole)]),
            next: 1,
            joining: Holder::new(Returning::TakeControl, Reacquire::default()),
        }
    }

    /// Another holder, which selected nothing yet.
    pub(crate) fn join(&mut self, returning: Returning) -> HolderId {
        let id = HolderId(self.next);
        self.next += 1;
        let holder = Holder::new(returning, self.joining.reacquire.clone());
        self.records.insert(id, holder);
        id
    }

    /// `id` is a holder no more.
    pub(crate) fn part(&mut self, id: HolderId) {
        self.records.remove(&id);
    }

    pub(crate) fn ids(&self) -> Vec<HolderId> {
        self.records.keys().copied().collect()
    }

    pub(crate) fn get(&self, id: HolderId) -> Option<&Holder> {
        self.records.get(&id)
    }

    pub(crate) fn get_mut(&mut self, id: HolderId) -> Option<&mut Holder> {
        self.records.get_mut(&id)
    }

    pub(crate) fn returning(&self, id: HolderId) -> Option<Returning> {
        self.get(id).map(|holder| holder.returning)
    }

    /// Who holds `id`, if anyone does: a view that only reads it does not.
    pub(crate) fn showing(&self, id: &SessionAt) -> Option<HolderId> {
        let mut records = self.records.iter();
        let (holder, _) = records.find(|(_, holder)| holder.holds(id))?;
        Some(*holder)
    }

    /// Everyone who selected `id`: the one who holds it first, then those
    /// who read it, in the order they joined.
    pub(crate) fn selecting(&self, id: &SessionAt) -> Vec<HolderId> {
        let records = self.records.iter();
        let mut selecting: Vec<_> = records
            .filter(|(_, holder)| holder.selected() == Some(id))
            .collect();
        selecting.sort_by_key(|(_, holder)| !holder.holds(id));
        selecting.into_iter().map(|(holder, _)| *holder).collect()
    }

    /// The view that held `id` let go of it: no view that lost it to that
    /// one is said to have had it taken any more ([`Holder::taken`]).
    pub(crate) fn left(&mut self, id: &SessionAt) {
        for holder in self.records.values_mut() {
            holder.left(id);
        }
    }

    /// Every session a holder selected.
    pub(crate) fn selections(&self) -> impl Iterator<Item = &SessionAt> {
        self.records.values().filter_map(Holder::selected)
    }
}

/// What every holder's view reports, each of its own session only.
impl Holders {
    /// What `answer` makes of each holder and its view.
    fn each<'a, T>(
        &'a self,
        consumer: &'a dyn Consumer,
        answer: impl Fn(&'a Holder, &'a dyn Consumer) -> T,
    ) -> impl Iterator<Item = T> {
        let records = self.records.iter();
        records.map(move |(id, holder)| answer(holder, view(consumer, *id)))
    }

    /// Whether the view of `id`'s holder shows its canvas
    /// ([`Holder::shown`]).
    pub(crate) fn shows(&self, id: &SessionAt, consumer: &dyn Consumer) -> bool {
        self.each(consumer, Holder::shown).any(|at| at == Some(id))
    }

    /// Whether `id` has the user's focus in its holder's view
    /// ([`Holder::focused`]).
    pub(crate) fn focuses(&self, id: &SessionAt, consumer: &dyn Consumer) -> bool {
        self.each(consumer, Holder::focused)
            .any(|at| at == Some(id))
    }

    /// Each session selected whose holder's view has room for it, and the
    /// size that is ([`Holder::sized`]).
    pub(crate) fn sizes(&self, consumer: &dyn Consumer) -> Vec<(SessionAt, TerminalSize)> {
        let sized = self.each(consumer, Holder::sized).flatten();
        sized.map(|(id, size)| (id.clone(), size)).collect()
    }

    /// Whether the user's focus is elsewhere than on `id`'s canvas in its
    /// holder's view (`Presence::attended`). For a session nobody shows,
    /// whether it is in any view elsewhere than on the canvas.
    pub(crate) fn overlooks(&self, id: &SessionAt, consumer: &dyn Consumer) -> bool {
        let holder = self.showing(id);
        self.ids()
            .into_iter()
            .filter(|each| holder.is_none_or(|holder| holder == *each))
            .any(|each| !view(consumer, each).presence().attended())
    }
}

/// One holder's paste ([`Holder::paste`], [`Holder::pasted`],
/// [`Holder::cut`]).
impl Holders {
    pub(crate) fn paste(&mut self, id: HolderId, target: Option<(Target, bool)>) {
        if let Some(holder) = self.get_mut(id) {
            holder.paste(target);
        }
    }

    pub(crate) fn pasted(&mut self, id: HolderId, part: Part) -> Option<(Target, Paste)> {
        self.get_mut(id)?.pasted(part)
    }

    pub(crate) fn cut(&mut self, id: HolderId, current: Option<&Target>) -> Option<Target> {
        self.get_mut(id)?.cut(current)
    }
}

/// The ends and returns of links and clients, which every holder hears.
impl Holders {
    /// Every holder, and the one that stands for those yet to join.
    fn hearing(&mut self) -> impl Iterator<Item = &mut Holder> {
        let joining = std::iter::once(&mut self.joining);
        self.records.values_mut().chain(joining)
    }

    /// A link ended, and the clients of `open` went with it.
    pub(crate) fn unlinked(&mut self, open: &[SessionAt]) {
        for holder in self.hearing() {
            holder.unlinked(open.to_vec());
        }
    }

    /// `relay` has linked again.
    pub(crate) fn relinked(&mut self, relay: PublicKey) {
        for holder in self.hearing() {
            holder.relinked(relay);
        }
    }

    /// The client of `id` ended, while the monitor `controlled` it or not.
    pub(crate) fn lost(&mut self, id: &SessionAt, controlled: bool) {
        for holder in self.hearing() {
            holder.lost(id, controlled);
        }
    }

    /// The relay of `id` started its new client.
    pub(crate) fn found(&mut self, id: &SessionAt) {
        for holder in self.hearing() {
            holder.found(id);
        }
    }

    /// `id`'s new client is open: how its holder takes it now, if it does.
    /// What it kept of its history gives way to a restoration, so whoever
    /// reads it is back at its newest row.
    pub(crate) fn opened(&mut self, id: &SessionAt) -> Option<Returning> {
        for holder in self.records.values_mut() {
            holder.read_at(id, 0);
        }
        let mut records = self.records.values_mut();
        let holder = records.find_map(|holder| holder.opened(id).then_some(&*holder))?;
        Some(holder.returning)
    }
}

/// One holder's record.
pub(crate) struct Holder {
    returning: Returning,
    /// The session it selected: none until initial selection or its user
    /// selects one, and no arrival ever moves it.
    selected: Option<Selected>,
    /// The session retaken for it after a reconnect, if one is (#505).
    reacquire: Reacquire,
    /// The paste under way and the target it goes to, while that target
    /// takes input; none while none is, or once its target changed.
    pasting: Option<Pasting>,
    /// The acknowledgement an explicit action deferred until its target is
    /// viewed (#114).
    acknowledging: Option<Deferred>,
}

/// A session its user selected.
#[derive(Debug, Eq, PartialEq)]
struct Selected {
    id: SessionAt,
    /// How many rows back into its history this view reads it; none while
    /// it holds the session, whose model then keeps the position.
    reads: Option<usize>,
    /// Another view took the session from this one (#1368), and holds it
    /// still as far as is known.
    lost: Option<Lost>,
}

/// That another view took a session from this one.
#[derive(Debug, Eq, PartialEq)]
struct Lost;

/// A paste going to its target.
struct Pasting {
    target: Target,
    /// The application had bracketed paste on when the paste began.
    bracketed: bool,
}

/// What it selected, and how the consumer shows that now.
impl Holder {
    fn new(returning: Returning, reacquire: Reacquire) -> Self {
        Self {
            returning,
            selected: None,
            reacquire,
            pasting: None,
            acknowledging: None,
        }
    }

    /// The session it selected, held or only read.
    pub(crate) fn selected(&self) -> Option<&SessionAt> {
        self.selected.as_ref().map(|selected| &selected.id)
    }

    /// The session it selected and holds: the only one whose control, size,
    /// focus and input are this view's.
    pub(crate) fn held(&self) -> Option<&SessionAt> {
        self.selected().filter(|_| self.reads().is_none())
    }

    /// Whether `id` is the session it holds.
    pub(crate) fn holds(&self, id: &SessionAt) -> bool {
        self.held() == Some(id)
    }

    /// How many rows back it reads the session it selected, if it does not
    /// hold it.
    pub(crate) fn reads(&self) -> Option<usize> {
        self.selected.as_ref()?.reads
    }

    /// Makes `id` its selection, which it holds, and returns the session
    /// it holds no longer, if this changed it: then no session is taken
    /// back by itself after a reconnect either (#505).
    pub(crate) fn select(&mut self, id: Option<SessionAt>) -> Option<SessionAt> {
        self.turn(id.map(|id| Selected {
            id,
            reads: None,
            lost: None,
        }))
    }

    /// Makes `id` its selection, which it only reads, from its newest row,
    /// and returns the session it holds no longer.
    pub(crate) fn read(&mut self, id: SessionAt) -> Option<SessionAt> {
        self.turn(Some(Selected {
            id,
            reads: Some(0),
            lost: None,
        }))
    }

    /// Another view took the session it held (#1368): it keeps it selected
    /// and only reads it from now on, from its newest row, and no session
    /// is taken back for it by itself after a reconnect. Nothing changes
    /// for a view that holds none.
    pub(crate) fn lose(&mut self) {
        let held = self.selected.as_mut();
        if let Some(held) = held.filter(|held| held.reads.is_none()) {
            held.reads = Some(0);
            held.lost = Some(Lost);
            self.reacquire.moved();
        }
    }

    /// Whether another view took the session it selected from it, and
    /// holds it still as far as is known.
    pub(crate) fn taken(&self) -> bool {
        self.selected
            .as_ref()
            .is_some_and(|selected| selected.lost.is_some())
    }

    /// The view that holds `id` let go of it: nothing is known from here
    /// on of who views it.
    fn left(&mut self, id: &SessionAt) {
        let selected = self.selected.as_mut();
        if let Some(selected) = selected.filter(|selected| selected.id == *id) {
            selected.lost = None;
        }
    }

    fn turn(&mut self, to: Option<Selected>) -> Option<SessionAt> {
        if self.selected == to {
            return None;
        }
        self.reacquire.moved();
        let left = std::mem::replace(&mut self.selected, to)?;
        left.reads.is_none().then_some(left.id)
    }

    /// Reads `id` `rows` back from now on, if it reads it.
    pub(crate) fn read_at(&mut self, id: &SessionAt, rows: usize) {
        let selected = self.selected.as_mut().filter(|selected| selected.id == *id);
        if let Some(reads) = selected.and_then(|selected| selected.reads.as_mut()) {
            *reads = rows;
        }
    }

    /// The selected session, held or read, while the consumer paints its
    /// canvas (`Presence::painted`), whether or not it has room for it.
    pub(crate) fn painted(&self, consumer: &dyn Consumer) -> Option<&SessionAt> {
        let painted = consumer.presence().painted();
        self.selected().filter(|_| painted)
    }

    /// The session it holds while the consumer shows its canvas: it paints
    /// it and has room for it.
    pub(crate) fn shown(&self, consumer: &dyn Consumer) -> Option<&SessionAt> {
        let shown = consumer.presence().painted() && consumer.size().is_some();
        self.held().filter(|_| shown)
    }

    /// The session it holds while it has the user's focus: in the consumer
    /// (`Presence::attended`), whose window has focus.
    pub(crate) fn focused(&self, consumer: &dyn Consumer) -> Option<&SessionAt> {
        let focused = consumer.focused() && consumer.presence().attended();
        self.held().filter(|_| focused)
    }

    /// The session it holds and the size the consumer can show it at,
    /// while it has room for one.
    pub(crate) fn sized(&self, consumer: &dyn Consumer) -> Option<(&SessionAt, TerminalSize)> {
        self.held().zip(consumer.size())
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
    /// An explicit action on the session it holds acknowledges its pending
    /// attention once it is viewed.
    pub(crate) fn defer(&mut self) {
        self.acknowledging = self.held().cloned().map(Deferred::new);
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
            id: self.held(),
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

/// The session waiting to be retaken after a reconnect ([`Reacquire`]):
/// only a holder that retakes ([`Returning::Retake`]) asks for it.
impl Holder {
    /// A link ended, and the clients of `open` went with it.
    pub(crate) fn unlinked(&mut self, open: Vec<SessionAt>) {
        let held = self.selected.as_ref().filter(|at| at.reads.is_none());
        self.reacquire.unlinked(open, held.map(|held| &held.id));
    }

    /// `relay` has linked again.
    pub(crate) fn relinked(&mut self, relay: PublicKey) {
        self.reacquire.relinked(relay);
    }

    /// The client of `id` ended, while the monitor `controlled` it or not.
    pub(crate) fn lost(&mut self, id: &SessionAt, controlled: bool) {
        self.reacquire.lost(id, self.holds(id), controlled);
    }

    /// The relay of `id` started its new client.
    pub(crate) fn found(&mut self, id: &SessionAt) {
        self.reacquire.found(id);
    }

    /// `id`'s new client is open: whether this holder takes it by itself.
    /// One that takes control of what it shows does while it holds the
    /// session; one that retakes does so once, after a reconnect.
    pub(crate) fn opened(&mut self, id: &SessionAt) -> bool {
        match self.returning {
            Returning::TakeControl => self.holds(id),
            Returning::Retake => self.reacquire.opened(id),
        }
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

    impl Holders {
        fn at(&mut self, id: HolderId) -> &mut Holder {
            self.get_mut(id).unwrap()
        }
    }

    fn blank() -> Holder {
        Holder::new(Returning::Retake, Reacquire::default())
    }

    /// Two holders, the sole one showing session 1 and the other 2.
    fn two() -> Holders {
        let mut holders = Holders::new();
        assert_eq!(holders.join(Returning::Retake), OTHER);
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
    /// one's selection leaves the other's as it was, one that parted has
    /// none, and no identity is used twice.
    #[test]
    fn a_record_is_its_holders_own() {
        let mut holders = two();
        assert_eq!(holders.ids(), [HolderId::SOLE, OTHER]);
        let returning = |holders: &Holders, id| holders.returning(id);
        assert_eq!(
            returning(&holders, HolderId::SOLE),
            Some(Returning::TakeControl)
        );
        assert_eq!(returning(&holders, OTHER), Some(Returning::Retake));
        assert_eq!(holders.showing(&at(1)), Some(HolderId::SOLE));
        assert_eq!(holders.showing(&at(2)), Some(OTHER));
        assert_eq!(holders.showing(&at(3)), None);
        let selections: Vec<_> = holders.selections().cloned().collect();
        assert_eq!(selections, [at(1), at(2)]);
        let selected = |holders: &Holders, id| holders.get(id).unwrap().selected().cloned();
        assert_eq!(selected(&holders, HolderId::SOLE), Some(at(1)));
        assert_eq!(selected(&holders, OTHER), Some(at(2)));
        holders.at(OTHER).select(None);
        assert_eq!(selected(&holders, OTHER), None);
        assert_eq!(selected(&holders, HolderId::SOLE), Some(at(1)));
        let sole = holders.at(HolderId::SOLE);
        assert!(sole.holds(&at(1)));
        assert!(!sole.holds(&at(2)));

        holders.part(OTHER);
        assert_eq!(holders.ids(), [HolderId::SOLE]);
        assert!(holders.get(OTHER).is_none());
        assert_eq!(holders.returning(OTHER), None);
        assert_ne!(holders.join(Returning::Retake), OTHER);
    }

    /// A consumer with a view for each holder: the sole one's is viewed,
    /// the other's as given.
    struct Views(Showing);

    impl Consumer for Views {
        fn view(&self, holder: HolderId) -> Option<&dyn Consumer> {
            (holder == OTHER).then_some(&self.0)
        }

        fn presence(&self) -> Presence {
            Presence::Viewed
        }

        fn highlighted(&self, _: &[View]) -> Option<Option<SessionAt>> {
            None
        }

        fn focused(&self) -> bool {
            true
        }

        fn size(&self) -> Option<TerminalSize> {
            ROOM
        }

        fn fits(&self, _: &Toast) -> bool {
            true
        }

        fn obscures(&self, _: &Toast, _: Option<(u16, u16)>) -> bool {
            false
        }
    }

    /// Each session hears of its own holder's view only: whether it shows,
    /// has the focus and at what size, and whether the user looks away. A
    /// session nobody shows follows every view.
    #[test]
    fn a_session_follows_its_own_holders_view() {
        let holders = two();
        let small = TerminalSize { cols: 40, rows: 10 };
        let glanced = Views(Showing {
            presence: Presence::Glanced,
            focused: true,
            size: Some(small),
        });
        for (id, focused) in [(at(1), true), (at(2), false), (at(3), false)] {
            assert_eq!(holders.shows(&id, &glanced), id != at(3), "{id:?}");
            assert_eq!(holders.focuses(&id, &glanced), focused, "{id:?}");
            assert_eq!(holders.overlooks(&id, &glanced), !focused, "{id:?}");
        }
        let sizes = vec![(at(1), ROOM.unwrap()), (at(2), small)];
        assert_eq!(holders.sizes(&glanced), sizes);

        let covered = Views(Showing {
            presence: Presence::Covered,
            focused: true,
            size: None,
        });
        assert!(holders.shows(&at(1), &covered));
        assert!(!holders.shows(&at(2), &covered));
        assert_eq!(holders.sizes(&covered), [(at(1), ROOM.unwrap())]);

        for id in [at(1), at(2), at(3)] {
            assert!(!holders.overlooks(&id, &Views(VIEWED)), "{id:?}");
        }
    }

    /// LOSS-06: the end and return of a link reach every holder, and the
    /// one whose session came back says how it takes it.
    #[test]
    fn every_holder_hears_a_link_end_and_return() {
        let (first, second) = (
            SessionAt::remote(RELAY, id(1)),
            SessionAt::remote(RELAY, id(2)),
        );
        let mut holders = two();
        holders.at(HolderId::SOLE).select(Some(first.clone()));
        holders.at(OTHER).select(Some(second.clone()));
        holders.unlinked(&[first.clone(), second.clone()]);
        holders.relinked(RELAY);
        for id in [&first, &second] {
            holders.lost(id, true);
            holders.found(id);
        }
        assert_eq!(holders.opened(&second), Some(Returning::Retake));
        assert_eq!(holders.opened(&second), None, "once");
        assert_eq!(holders.opened(&first), Some(Returning::TakeControl));
        assert_eq!(holders.opened(&at(3)), None, "nobody holds it");
    }

    /// LOSS-06 (#737): a holder that joins after a link ended, and selects
    /// a session that went with it, takes it back no more than one that
    /// was there and selected it only since.
    #[test]
    fn a_holder_that_joins_after_a_link_ended_knows_it() {
        let remote = SessionAt::remote(RELAY, id(1));
        // What was heard of the old client before the holder joined.
        for (heard, taken) in [("nothing", None), ("its end", Some(Returning::Retake))] {
            let mut holders = Holders::new();
            holders.unlinked(std::slice::from_ref(&remote));
            if heard == "its end" {
                holders.lost(&remote, true);
            }
            let joined = holders.join(Returning::Retake);
            holders.at(joined).select(Some(remote.clone()));
            // The old client's end, or that of the one after it.
            holders.lost(&remote, true);
            holders.relinked(RELAY);
            holders.found(&remote);
            assert_eq!(holders.opened(&remote), taken, "{heard}");
        }
        let mut holders = Holders::new();
        holders.unlinked(std::slice::from_ref(&remote));
        holders.found(&remote);
        let joined = holders.join(Returning::Retake);
        holders.at(joined).select(Some(remote.clone()));
        holders.lost(&remote, true);
        holders.relinked(RELAY);
        holders.found(&remote);
        assert_eq!(holders.opened(&remote), Some(Returning::Retake));
    }

    /// A change of the selection names the session no longer shown, once;
    /// choosing the same one again leaves none.
    #[test]
    fn selecting_names_the_session_left() {
        let mut holder = blank();
        assert_eq!(holder.select(Some(at(1))), None);
        assert_eq!(holder.select(Some(at(1))), None);
        assert_eq!(holder.select(Some(at(2))), Some(at(1)));
        assert_eq!(holder.selected(), Some(&at(2)));
        assert_eq!(holder.select(None), Some(at(2)));
        assert_eq!(holder.select(None), None);
        assert_eq!(holder.selected(), None);
    }

    /// #1315: a session is read by any number of views beside the one that
    /// holds it, which is named first. A reader has a position of its own,
    /// back at the newest row once the session's next client opens; its
    /// view reports nothing to the session, takes nothing back after a
    /// reconnect and leaves no session to be yielded.
    #[test]
    fn a_session_is_read_beside_its_holder() {
        let mut holders = Holders::new();
        let joined = [(); 2].map(|()| holders.join(Returning::Retake));
        let [first, second] = joined;
        assert_eq!(holders.at(HolderId::SOLE).read(at(1)), None);
        holders.at(first).select(Some(at(1)));
        assert_eq!(holders.at(second).select(Some(at(2))), None);
        assert_eq!(holders.at(second).read(at(1)), Some(at(2)), "held");
        assert_eq!(holders.showing(&at(1)), Some(first));
        assert_eq!(
            holders.selecting(&at(1)),
            [first, HolderId::SOLE, second],
            "the holder first"
        );
        assert_eq!(holders.selecting(&at(2)), []);

        holders.at(first).read_at(&at(1), 9);
        holders.at(second).read_at(&at(2), 9);
        holders.at(second).read_at(&at(1), 7);
        let reads = |holders: &Holders, id| holders.get(id).unwrap().reads();
        assert_eq!(reads(&holders, HolderId::SOLE), Some(0));
        assert_eq!(reads(&holders, first), None);
        assert_eq!(reads(&holders, second), Some(7));

        let reader = holders.at(second);
        assert_eq!((reader.selected(), reader.held()), (Some(&at(1)), None));
        assert_eq!(reader.painted(&VIEWED), Some(&at(1)));
        assert_eq!(reader.shown(&VIEWED), None);
        assert_eq!(reader.focused(&VIEWED), None);
        assert_eq!(reader.sized(&VIEWED), None);
        holders.lost(&at(1), true);
        assert!(!holders.at(second).opened(&at(1)));
        assert_eq!(holders.opened(&at(2)), None);
        assert_eq!(reads(&holders, second), Some(7), "another session");
        assert_eq!(holders.opened(&at(1)), Some(Returning::Retake));
        assert_eq!(reads(&holders, second), Some(0));
        assert_eq!(holders.at(second).select(None), None, "never held");

        let remote = SessionAt::remote(RELAY, id(1));
        holders.at(second).read(remote.clone());
        holders.unlinked(std::slice::from_ref(&remote));
        holders.lost(&remote, true);
        holders.relinked(RELAY);
        holders.found(&remote);
        assert_eq!(holders.opened(&remote), None);
    }

    /// What the consumer reports decides, each time it is asked, whether
    /// the selected session is painted, shown (with room), focused and
    /// sized; with nothing selected none is.
    #[test]
    fn what_is_shown_follows_the_consumers_reports() {
        use Presence::{Covered, Glanced, Viewed};
        let mut holder = blank();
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
        holders.paste(HolderId::SOLE, Some((target.clone(), true)));
        assert_eq!(holders.pasted(OTHER, part(true, b"a", false)), None);
        assert_eq!(holders.cut(OTHER, None), None);
        holders.paste(OTHER, Some(((at(2), authority(7)), false)));
        let other = holders.pasted(OTHER, part(true, b"z", true)).unwrap();
        assert_eq!(other.0, (at(2), authority(7)));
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
                let mut holder = blank();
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
            let mut holder = blank();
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
        let mut none = blank();
        none.defer();
        none.select(Some(at(1)));
        for mut holder in [moved, hidden, uncontrolled, none] {
            assert_eq!(holder.acknowledge(Some(&terminal), true, &VIEWED), None);
        }
    }

    /// LOSS-06: a session a holder that retakes selected, and the monitor
    /// controlled as its client ended, is retaken for that holder, once;
    /// not for a holder that shows another session, nor one never
    /// controlled, nor after a change of the selection.
    #[test]
    fn a_session_lost_while_selected_is_retaken_for_its_holder() {
        let mut other = blank();
        other.select(Some(at(2)));
        other.lost(&at(1), true);
        assert!(!other.opened(&at(1)));
        let mut holder = blank();
        holder.select(Some(at(1)));
        holder.lost(&at(1), true);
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

    /// #1368: a view that lost the session it held reads it from its newest
    /// row, and is said to have had it taken until the view that took it
    /// lets go of that session. A view that reads keeps its place, and one
    /// that selected nothing is not changed.
    #[test]
    fn a_view_that_lost_its_session_reads_it_from_the_newest_row() {
        let mut holders = two();
        let holder = holders.at(HolderId::SOLE);
        holder.select(None);
        holder.lose();
        assert_eq!((holder.selected(), holder.taken()), (None, false));
        holder.select(Some(at(1)));
        assert_eq!((holder.reads(), holder.taken()), (None, false));
        holder.lose();
        assert_eq!((holder.reads(), holder.taken()), (Some(0), true));
        assert!(!holder.holds(&at(1)));
        // Where it reads is its own from now on.
        holder.read_at(&at(1), 7);
        holder.lose();
        assert_eq!((holder.reads(), holder.taken()), (Some(7), true));
        holders.left(&at(2));
        assert!(holders.at(HolderId::SOLE).taken(), "another session");
        holders.left(&at(1));
        let holder = holders.at(HolderId::SOLE);
        assert_eq!((holder.reads(), holder.taken()), (Some(7), false));
        // One that only read it had nothing taken.
        holder.read(at(3));
        holder.lose();
        assert_eq!((holder.reads(), holder.taken()), (Some(0), false));
    }

    /// LOSS-06 (#737, #1163): the end of a link settles which session was
    /// selected; it is taken back once its relay links again and starts its
    /// new client.
    #[test]
    fn a_remote_session_is_taken_back_once_its_relay_links_again() {
        let remote = SessionAt::remote(RELAY, id(1));
        let returns = |unlinked: bool, relinked: bool, found: bool| {
            let mut holder = blank();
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
