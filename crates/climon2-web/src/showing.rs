//! What passes between the loop that serves the browsers
//! ([`crate::serve`]) and the thread that owns the monitor library
//! ([`crate::library`]) about the session each web view shows (ADR 0011,
//! ADR 0012). Neither waits for the other: each takes the lock for as
//! long as it takes to move what is there, once a turn.
//!
//! The loop holds a [`Line`] for each web view that said `hello`. Through
//! it the web view asks ([`Ask`]): for a session, with what it reports of
//! itself, with what it drew and with what its user typed or pasted. The
//! library's thread answers there: the web view's `selection`, the answer to
//! its `session_select`, `paste` or `annotations_set`, and the `show` it
//! draws with the bytes that follow.
//!
//! Nothing here grows without a bound. A web view is read no further
//! while [`ASKS_MOST`] of its asks wait. A new `show` takes the place of
//! everything that waited for the web view of the one before. Bytes that
//! follow a `show` wait behind its restoration, up to [`LIVE_MOST`]; past
//! that everything that waits is dropped, what is left of the restoration
//! too, and the web view is behind. The loop takes no more than the web
//! view's acknowledged window has room for (`views::window`), so a browser
//! that draws slowly falls behind here and slows neither thread. Once it
//! acknowledges again the loop asks for one new `show` for it.
use crate::{
    annotating::Save, asked::Answer, deleting::Delete, library::unselected, socket::MESSAGE_MOST,
};
use std::{
    collections::{BTreeMap, VecDeque},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

mod acted;
mod away;
mod coming;
mod copied;
mod linked;
mod pulled;
mod room;
mod stopping;
mod toasts;
mod waiting;

pub(crate) use acted::{Activity, What};
pub(crate) use coming::Page;
#[cfg(test)]
pub(crate) use coming::tests as coming_tests;
pub(crate) use pulled::Pulled;
pub(crate) use room::Room;
pub(crate) use toasts::{How, NO_TOAST, Toasted};

/// The `selection` of a web view that shows no session.
pub(crate) const NO_SELECTION: &str = "{\"type\":\"selection\",\"session\":null,\"view\":\"none\",\
                                       \"control\":null,\"message\":null,\"older_omitted\":false}";

/// The most asks of one web view that wait for the library's thread.
pub(crate) const ASKS_MOST: usize = 16;

/// The most bytes that wait for a web view behind its restoration.
pub(crate) const LIVE_MOST: usize = 1 << 20;

/// How a web view presents its session, from least to most.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum Presence {
    /// Something hides it.
    Covered,
    /// Nothing hides it, and its picture is not drawn yet. The web monitor
    /// finds this: no web view reports it.
    Undrawn,
    /// It is seen, and the user's focus is elsewhere.
    Glanced,
    /// It has the user's focus.
    Viewed,
}

/// What a web view reports of itself.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Report {
    pub(crate) presence: Presence,
    /// Whether the page has the keyboard focus.
    pub(crate) focused: bool,
    /// The columns and rows it has room for, if it has room for a
    /// terminal.
    pub(crate) size: Option<(u16, u16)>,
    /// Whether the page can be seen, whatever covers its session.
    pub(crate) visible: bool,
}

/// What the bytes of a binary message are.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Kind {
    /// What the user typed.
    Keys,
    /// A mouse report.
    Pointer,
}

/// What the user of a web view typed, or the mouse reported.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Typed {
    /// The number of the `show` that drew what the user saw.
    pub(crate) restoration: u32,
    pub(crate) kind: Kind,
    pub(crate) bytes: Vec<u8>,
}

/// What the acknowledgements of a web view came to.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Drew {
    /// It has drawn the whole restoration of the `show` with this number.
    Whole(u32),
    /// It fell behind and draws again, so it needs a new `show`.
    Again,
}

/// What the user of a web view pasted.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Pasted {
    /// The session reference of the session it is for.
    pub(crate) session: String,
    /// The number of the `show` that drew what the user saw.
    pub(crate) restoration: u32,
    /// The whole paste, as the bytes that the session is typed.
    pub(crate) bytes: Vec<u8>,
}

/// What a web view asks of the session it selected.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Act {
    /// `session_take_control`.
    TakeControl,
    /// `session_acknowledge`: its user came back to the session.
    Acknowledge,
    /// `snapshot_take`. When that is done the snapshot is there
    /// ([`Line::snapshot`]).
    Copy,
}

/// A request of a web view that the library's thread answers.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Request {
    /// `session_select` for this session reference.
    Select(String),
    /// `attention_jump`: its user goes to the newest session that needs
    /// attention.
    Jump,
    /// What it asks of the session it selected, by this session reference.
    /// Of any other session it is not available.
    OfSelected(Act, String),
    /// `paste`: its user pasted this.
    Paste(Pasted),
    /// It is about any session that is listed, whether the web view shows it
    /// or not.
    Listed(Listed),
}

/// A request about what is listed: a session, or a relay that the home
/// remembers.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Listed {
    /// `annotations_set`: its user saves this. It is answered once its
    /// session's daemon has answered.
    Save(Save),
    /// `session_delete`: its user confirmed this.
    Delete(Delete),
    /// `clipboard_pull`: the clipboard copy of the session with this
    /// session reference. What it came to is there later
    /// ([`Line::pulled`]), under its number.
    Pull { id: u64, session: String },
    /// It is about the relays. A change has its answer at once, and a
    /// pairing has it once it ended.
    Relay(crate::linking::Asked),
}

/// What a web view asks of the library's thread.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Ask {
    /// It reports this of itself from now on.
    Report(Report),
    /// Its user opened the page, and its paired browser showed the session
    /// with this session reference last: it goes there, if it can. It has
    /// no answer.
    Opens(String),
    /// Its user tapped a notification of the session with this session
    /// reference: it is chosen as `session_select` chooses it, and so
    /// taken. A session that is not listed is no session to go to. It has
    /// no answer.
    Taps(String),
    /// It is this page. It has no answer.
    Page(Page),
    /// Its page connected again by itself, and showed the session with this
    /// session reference last: it comes back to it, if nobody took it. It
    /// has no answer.
    Returns(String),
    /// A request, which is answered.
    Request(Request),
    /// Its user typed, or the mouse reported, this.
    Typed(Typed),
    /// Its user pressed Ctrl+Break on the `show` with this number.
    Break(u32),
    /// It acknowledged what it drew, and by that this.
    Drew(Drew),
    /// It did this with the toast it was told of. It has no answer.
    Toast(Toasted),
    /// It alone is to say this in a toast. It has no answer.
    Notice(String),
}

/// What the loop says next to a web view of its session.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Said {
    /// The `show` message, its restoration number, and how many bytes of
    /// those that follow are its restoration.
    Show {
        message: String,
        number: u32,
        restoration: usize,
    },
    /// The next bytes after the `show`, as one binary message.
    Bytes(Vec<u8>),
}

/// Which web view: none is used twice.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) struct Viewing(u64);

/// Whether a web view takes its session's bytes as fast as they come.
#[derive(Debug, Default, Eq, PartialEq)]
enum Flow {
    #[default]
    Following,
    /// More waited than may: all of it was dropped.
    Behind,
    /// It asked for a new `show`, which has not come yet.
    Awaited,
}

/// Bytes that wait to be sent, as the binary messages they will be. Those
/// that come while others wait fill up the last message, so that what is
/// held is little more than the bytes themselves.
#[derive(Debug, Default)]
struct Queue {
    messages: VecDeque<Vec<u8>>,
    /// How many bytes [`Self::messages`] hold.
    bytes: usize,
}

impl Queue {
    fn push(&mut self, bytes: &[u8]) {
        self.bytes += bytes.len();
        let room = self.messages.back().map(|last| MESSAGE_MOST - last.len());
        let (fill, rest) = bytes.split_at(bytes.len().min(room.unwrap_or_default()));
        if let Some(last) = self.messages.back_mut() {
            last.extend_from_slice(fill);
        }
        let parts = rest.chunks(MESSAGE_MOST).map(<[u8]>::to_vec);
        self.messages.extend(parts);
    }

    /// The first message, when it has `room` bytes at most.
    fn pop(&mut self, room: usize) -> Option<Vec<u8>> {
        let message = self
            .messages
            .pop_front_if(|message| message.len() <= room)?;
        self.bytes -= message.len();
        Some(message)
    }
}

/// What waits for one web view, and what it asked.
#[derive(Debug)]
struct Slot {
    asks: VecDeque<Ask>,
    /// Its connection is over.
    gone: bool,
    /// Whether it has room in the monitor's memory (`room`).
    room: Room,
    /// Its connection was lost, and it is kept for a while (`away`).
    away: bool,
    /// Its page is back, and how its session stands is not known yet
    /// (`coming`).
    coming: bool,
    /// The paired browser it is a web view of (`acted`).
    by: Option<crate::linking::Who>,
    /// The newest `selection` message.
    selection: String,
    /// The newest `availability` message.
    availability: String,
    /// The newest `toast` message. Empty while it had none to show: a web
    /// view begins with none.
    toast: String,
    /// The `bell` message that it was not told yet (`toasts`).
    bell: Option<String>,
    /// The answer to its `session_select`, `session_take_control`,
    /// `paste`, `annotations_set`, `session_delete` or `snapshot_take`,
    /// until the loop takes it.
    answer: Option<Answer>,
    /// The session that its `attention_jump` went to, until the loop takes
    /// it.
    jumped: Option<String>,
    /// The snapshot that the loop sends it (`copied`).
    snapshot: Option<copied::Copied>,
    /// What its `clipboard_pull` came to, until the loop has said it
    /// (`pulled`).
    pulled: Option<pulled::Came>,
    /// What its `relay_pair` came to, until the loop has said it
    /// (`linked`).
    paired: Option<linked::Came>,
    /// Its session could not take some of its input, which the web view was
    /// not told yet.
    discarded: Option<()>,
    /// The `show` that it was not told yet.
    show: Option<Said>,
    /// What it was not sent yet of its restoration.
    restoration: Queue,
    /// The bytes that follow the restoration, [`LIVE_MOST`] at most.
    live: Queue,
    flow: Flow,
}

impl Slot {
    fn new(report: Report) -> Self {
        Self {
            asks: VecDeque::from([Ask::Report(report)]),
            gone: false,
            room: Room::Wanted,
            away: false,
            coming: false,
            by: None,
            selection: NO_SELECTION.to_owned(),
            availability: unselected(),
            toast: String::new(),
            bell: None,
            answer: None,
            jumped: None,
            snapshot: None,
            pulled: None,
            paired: None,
            discarded: None,
            show: None,
            restoration: Queue::default(),
            live: Queue::default(),
            flow: Flow::Following,
        }
    }

    /// Drops everything that waits of the session's bytes.
    fn drop_waiting(&mut self) {
        self.show = None;
        self.restoration = Queue::default();
        self.live = Queue::default();
    }

    /// The next of its session to say, when `room` more bytes may be sent
    /// to it: the `show`, which is no bytes of the session, then the
    /// restoration, then what follows it.
    fn next(&mut self, room: usize) -> Option<Said> {
        self.show.take().or_else(|| {
            let waiting = if self.restoration.messages.is_empty() {
                &mut self.live
            } else {
                &mut self.restoration
            };
            waiting.pop(room).map(Said::Bytes)
        })
    }

    /// It acknowledges again: one that fell behind asks for a new `show`,
    /// once.
    fn resumes(&mut self) {
        if self.flow == Flow::Behind {
            self.flow = Flow::Awaited;
            self.asks.push_back(Ask::Drew(Drew::Again));
        }
    }

    /// Whether [`Self::next`] has something to say with that `room`.
    fn waits(&self, room: usize) -> bool {
        let queues = [&self.restoration, &self.live];
        let first = queues.iter().find_map(|queue| queue.messages.front());
        self.show.is_some() || first.is_some_and(|message| message.len() <= room)
    }
}

#[derive(Debug, Default)]
struct Slots {
    /// The number of the next web view.
    next: u64,
    slots: BTreeMap<Viewing, Slot>,
    /// The web monitor stops (`stopping`).
    stopping: bool,
    /// It stops to restart in place (`stopping`).
    restarting: bool,
    /// What the web monitor's clock read last (`toasts`).
    now: Duration,
    /// The announcements that the library's thread has not taken yet
    /// (`toasts`).
    announced: Vec<toasts::Announced>,
    /// What web views did to the relays that the loop has not recorded
    /// yet (`linked`).
    linked: Vec<crate::linking::Done>,
    /// What they did with the sessions, likewise (`acted`).
    acted: Vec<Activity>,
}

/// Where the loop and the library's thread leave each other what the web
/// views show.
#[derive(Clone, Debug, Default)]
pub(crate) struct Exchange(Arc<Mutex<Slots>>);

/// What one web view asked since the library's thread last looked.
#[derive(Debug, Eq, PartialEq)]
pub(crate) struct Asked {
    pub(crate) view: Viewing,
    pub(crate) asks: Vec<Ask>,
    /// Its connection is over: it asks nothing more, and nothing more is
    /// kept for it.
    pub(crate) gone: bool,
    /// Its connection was lost, and it is kept for a while (`away`): it
    /// asks nothing more until it is gone.
    pub(crate) away: bool,
}

/// A `show`, as the library's thread makes it.
#[derive(Debug)]
pub(crate) struct Show {
    /// The `show` message.
    pub(crate) message: String,
    pub(crate) number: u32,
    /// The restoration, as it passed the browser filter.
    pub(crate) restoration: Vec<u8>,
}

impl Exchange {
    fn slots(&self) -> MutexGuard<'_, Slots> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The line of a web view that said `hello` and reports `report`. It
    /// wants room.
    pub(crate) fn opens(&self, report: Report) -> Line {
        let mut slots = self.slots();
        let view = Viewing(slots.next);
        slots.next += 1;
        slots.slots.insert(view, Slot::new(report));
        Line {
            view,
            exchange: self.clone(),
        }
    }

    /// Does `change` to the slot of `view`, while its connection lasts.
    fn with<T>(&self, view: Viewing, change: impl FnOnce(&mut Slot) -> T) -> Option<T> {
        self.slots().slots.get_mut(&view).map(change)
    }
}

/// The library's side.
impl Exchange {
    /// What each web view asked since the last call, in the order they
    /// said `hello`. One whose connection is over is named for the last
    /// time. One that has no room yet is not named.
    pub(crate) fn asked(&self) -> Vec<Asked> {
        let mut slots = self.slots();
        let lasts = !slots.stopping;
        let asked = |(view, slot): (&Viewing, &mut Slot)| Asked {
            view: *view,
            asks: slot.asks.drain(..).collect(),
            gone: slot.gone && lasts,
            away: slot.away && lasts,
        };
        let served = slots.slots.iter_mut();
        let served = served.filter(|(_, slot)| slot.room == Room::Held);
        let asked = served.map(asked).collect();
        slots.slots.retain(|_, slot| !slot.gone);
        asked
    }

    /// `view` is told this `selection` message from now on.
    pub(crate) fn select(&self, view: Viewing, selection: String) {
        self.with(view, |slot| slot.selection = selection);
    }

    /// `view` is told this `availability` message from now on.
    pub(crate) fn avails(&self, view: Viewing, availability: String) {
        self.with(view, |slot| slot.availability = availability);
    }

    /// The `session_select`, `session_take_control`, `paste`,
    /// `annotations_set` or `session_delete` of `view` came to `answer`.
    pub(crate) fn answer(&self, view: Viewing, answer: Answer) {
        self.with(view, |slot| slot.answer = Some(answer));
    }

    /// The `attention_jump` of `view` went to `session`. Its answer comes
    /// after this ([`Self::answer`]).
    pub(crate) fn jumped(&self, view: Viewing, session: String) {
        self.with(view, |slot| slot.jumped = Some(session));
    }

    /// The session of `view` could not take some of its input: it is lost.
    pub(crate) fn discards(&self, view: Viewing) {
        self.with(view, |slot| slot.discarded = Some(()));
    }

    /// `view` draws `show` from now on: it takes the place of everything
    /// of its session that still waited.
    pub(crate) fn show(&self, view: Viewing, show: Show) {
        self.with(view, |slot| {
            slot.drop_waiting();
            slot.flow = Flow::Following;
            slot.restoration.push(&show.restoration);
            slot.show = Some(Said::Show {
                message: show.message,
                number: show.number,
                restoration: show.restoration.len(),
            });
        });
    }

    /// `view` has no picture of a session any more, because another web
    /// view took its session or its user chose another: nothing of the
    /// session that still waited for it is sent.
    pub(crate) fn withdraw(&self, view: Viewing) {
        self.with(view, Slot::drop_waiting);
    }

    /// `bytes` follow what `view` was shown. When more would wait behind
    /// its restoration than may, everything that waits is dropped and the
    /// web view is behind: it gets nothing more until its next `show`.
    /// Gives whether it is behind.
    pub(crate) fn live(&self, view: Viewing, bytes: &[u8]) -> bool {
        let behind = self.with(view, |slot| {
            if slot.flow == Flow::Following {
                if slot.live.bytes + bytes.len() > LIVE_MOST {
                    slot.drop_waiting();
                    slot.bell = None;
                    slot.flow = Flow::Behind;
                } else {
                    slot.live.push(bytes);
                }
            }
            slot.flow != Flow::Following
        });
        behind == Some(true)
    }
}

/// One web view's end of the exchange, which the loop holds for as long
/// as the web view's connection is open. Dropping it says that the web
/// view is gone.
#[derive(Debug)]
pub(crate) struct Line {
    view: Viewing,
    exchange: Exchange,
}

impl Line {
    /// Asks `ask` of the library's thread.
    pub(crate) fn ask(&self, ask: Ask) {
        self.exchange
            .with(self.view, |slot| waiting::push(&mut slot.asks, ask));
    }

    /// Whether as many asks wait as may: the web view is read no further
    /// until the library's thread has taken them.
    pub(crate) fn full(&self) -> bool {
        let waiting = self.exchange.with(self.view, |slot| slot.asks.len());
        waiting.is_some_and(|waiting| waiting >= ASKS_MOST)
    }

    /// The newest `selection` message.
    pub(crate) fn selection(&self) -> String {
        let selection = self.exchange.with(self.view, |slot| slot.selection.clone());
        selection.unwrap_or_else(|| NO_SELECTION.to_owned())
    }

    /// The newest `availability` message.
    pub(crate) fn availability(&self) -> String {
        let availability = self
            .exchange
            .with(self.view, |slot| slot.availability.clone());
        availability.unwrap_or_else(unselected)
    }

    /// The answer to the web view's `session_select`,
    /// `session_take_control`, `paste` or `session_delete`, once it is
    /// there.
    pub(crate) fn answer(&self) -> Option<Answer> {
        self.exchange.with(self.view, |slot| slot.answer.take())?
    }

    /// The session that the web view's `attention_jump` went to, once.
    pub(crate) fn jumped(&self) -> Option<String> {
        self.exchange.with(self.view, |slot| slot.jumped.take())?
    }

    /// That the session could not take some of the web view's input since
    /// the last call, if so.
    pub(crate) fn discarded(&self) -> Option<()> {
        self.exchange
            .with(self.view, |slot| slot.discarded.take())?
    }

    /// The next of its session to say to the web view, when its
    /// connection has taken everything said before and its window has room
    /// for `room` more bytes.
    pub(crate) fn next(&self, room: usize) -> Option<Said> {
        self.exchange.with(self.view, |slot| slot.next(room))?
    }

    /// Whether [`Self::next`] has something to say with that `room`.
    pub(crate) fn waits(&self, room: usize) -> bool {
        self.exchange.with(self.view, |slot| slot.waits(room)) == Some(true)
    }

    /// The web view acknowledges again, or has nothing left to
    /// acknowledge: one that fell behind is due a new `show`.
    pub(crate) fn resumes(&self) {
        self.exchange.with(self.view, Slot::resumes);
    }
}

impl Drop for Line {
    fn drop(&mut self) {
        self.exchange.with(self.view, |slot| {
            slot.gone = true;
            // At once, and not when the library's thread next looks: a
            // copy is held for no connection that is over.
            slot.pulled = None;
        });
    }
}

#[cfg(test)]
pub(crate) mod tests {
    // Each expectation is written from ADR 0011 ("a browser never slows
    // that thread"), ADR 0012 and the web view protocol's Framing.
    use super::*;
    use crate::asked::{Code, Refusal};

    /// A web view that is seen at 80 columns and 24 rows.
    pub(crate) const VIEWED: Report = Report {
        presence: Presence::Viewed,
        focused: true,
        size: Some((80, 24)),
        visible: true,
    };

    /// Room for whatever waits.
    const ANY: usize = usize::MAX;

    /// A `show` with the number `number` whose restoration is
    /// `restoration`.
    pub(crate) fn show(number: u32, restoration: &[u8]) -> Show {
        Show {
            message: format!("show {number}"),
            number,
            restoration: restoration.to_vec(),
        }
    }

    /// Everything that waits for `line` of its session.
    fn said(line: &Line) -> Vec<Said> {
        std::iter::from_fn(|| line.next(ANY)).collect()
    }

    /// A web view's first ask is what it reported in its `hello`, and the
    /// library's thread hears each ask once, in order, by web view.
    #[test]
    fn the_librarys_thread_hears_each_ask_once_and_in_order() {
        let exchange = Exchange::default();
        assert_eq!(exchange.asked(), []);
        let first = exchange.line(VIEWED);
        let second = exchange.line(VIEWED);
        assert_ne!(first.view, second.view);
        second.ask(Ask::Drew(Drew::Whole(1)));
        first.ask(Ask::Request(Request::Select("a".to_owned())));
        first.ask(Ask::Drew(Drew::Whole(2)));
        let asked = exchange.asked();
        let report = Ask::Report(VIEWED);
        let asks = vec![
            report.clone(),
            Ask::Request(Request::Select("a".to_owned())),
            Ask::Drew(Drew::Whole(2)),
        ];
        assert_eq!(
            asked,
            [
                Asked {
                    view: first.view,
                    asks,
                    gone: false,
                    away: false,
                },
                Asked {
                    view: second.view,
                    asks: vec![report, Ask::Drew(Drew::Whole(1))],
                    gone: false,
                    away: false,
                },
            ]
        );
        let nothing = exchange.asked();
        assert_eq!(nothing.len(), 2);
        assert!(nothing.iter().all(|asked| asked.asks.is_empty()));
    }

    /// A web view whose connection is over is named once more, as gone,
    /// with what it still asked, and nothing is kept for it after that. A
    /// later web view gets another number.
    #[test]
    fn a_web_view_that_left_is_named_once_as_gone() {
        let exchange = Exchange::default();
        let line = exchange.line(VIEWED);
        let view = line.view;
        exchange.asked();
        line.ask(Ask::Drew(Drew::Whole(1)));
        drop(line);
        let gone = Asked {
            view,
            asks: vec![Ask::Drew(Drew::Whole(1))],
            gone: true,
            away: false,
        };
        assert_eq!(exchange.asked(), [gone]);
        assert_eq!(exchange.asked(), []);
        // What is said to it now goes nowhere.
        exchange.select(view, "later".to_owned());
        exchange.answer(view, Ok(()));
        exchange.show(view, show(1, b"abc"));
        assert!(!exchange.live(view, b"abc"));
        assert_eq!(exchange.asked(), []);
        assert_ne!(exchange.line(VIEWED).view, view);
    }

    /// A web view is read no further while 16 of its asks wait, and again
    /// once the library's thread took them. Another web view's asks do
    /// not count.
    #[test]
    fn a_web_view_is_full_at_16_asks() {
        let exchange = Exchange::default();
        let (line, other) = (exchange.line(VIEWED), exchange.line(VIEWED));
        // Its report is the first.
        for _ in 1..ASKS_MOST - 1 {
            line.ask(Ask::Drew(Drew::Whole(1)));
        }
        assert!(!line.full(), "15 wait");
        line.ask(Ask::Drew(Drew::Whole(1)));
        assert!(line.full(), "16 wait");
        assert!(!other.full());
        exchange.asked();
        assert!(!line.full());
    }

    /// A web view has no selection until the library's thread gives it
    /// one, and then the newest. The answer to its request is taken
    /// once.
    #[test]
    fn the_selection_is_the_newest_and_the_answer_is_taken_once() {
        let exchange = Exchange::default();
        let line = exchange.line(VIEWED);
        assert_eq!(line.selection(), NO_SELECTION);
        assert!(NO_SELECTION.contains("\"view\":\"none\""));
        exchange.select(line.view, "one".to_owned());
        exchange.select(line.view, "two".to_owned());
        assert_eq!(line.selection(), "two");
        assert_eq!(line.selection(), "two");
        assert_eq!(line.availability(), unselected());
        exchange.avails(line.view, "newest".to_owned());
        assert_eq!(line.availability(), "newest");
        assert_eq!(line.answer(), None);
        let refusal = || Refusal {
            code: Code::Gone,
            text: None,
        };
        exchange.answer(line.view, Err(refusal()));
        assert_eq!(line.answer(), Some(Err(refusal())));
        assert_eq!(line.answer(), None);
        exchange.answer(line.view, Ok(()));
        assert_eq!(line.answer(), Some(Ok(())));
    }

    /// A `show` is said first, then its restoration and the bytes that
    /// follow it, in order and in messages of 65,536 bytes at most. Bytes
    /// that follow while others wait go in one message with them.
    #[test]
    fn a_show_is_said_before_its_bytes_in_messages_of_the_protocols_size() {
        let exchange = Exchange::default();
        let line = exchange.line(VIEWED);
        assert!(!line.waits(ANY));
        assert_eq!(line.next(ANY), None);
        let restoration: Vec<u8> = (0..MESSAGE_MOST + 5).map(|byte| byte as u8).collect();
        exchange.show(line.view, show(1, &restoration));
        exchange.live(line.view, b"live");
        exchange.live(line.view, b"");
        exchange.live(line.view, b"more");
        assert!(line.waits(ANY));
        let shown = Said::Show {
            message: "show 1".to_owned(),
            number: 1,
            restoration: MESSAGE_MOST + 5,
        };
        assert_eq!(line.next(ANY), Some(shown));
        assert!(line.waits(ANY), "its bytes wait");
        let bytes = |bytes: &[u8]| Said::Bytes(bytes.to_vec());
        let rest = [
            bytes(&restoration[..MESSAGE_MOST]),
            bytes(&restoration[MESSAGE_MOST..]),
            bytes(b"livemore"),
        ];
        assert_eq!(said(&line), rest);
        assert!(!line.waits(ANY));
        assert_eq!(exchange.asked()[0].asks, [Ask::Report(VIEWED)]);
    }

    /// A new `show` takes the place of everything that waited of the one
    /// before: its message, its restoration and what followed.
    #[test]
    fn a_new_show_takes_the_place_of_what_waited() {
        let exchange = Exchange::default();
        let line = exchange.line(VIEWED);
        exchange.show(line.view, show(1, b"old"));
        exchange.live(line.view, b"older");
        exchange.show(line.view, show(2, b"new"));
        let shown = Said::Show {
            message: "show 2".to_owned(),
            number: 2,
            restoration: 3,
        };
        assert_eq!(said(&line), [shown, Said::Bytes(b"new".to_vec())]);
        // Half said, the first is dropped as well.
        exchange.show(line.view, show(3, b"third"));
        assert!(line.next(ANY).is_some());
        exchange.show(line.view, show(4, b""));
        let shown = Said::Show {
            message: "show 4".to_owned(),
            number: 4,
            restoration: 0,
        };
        assert_eq!(said(&line), [shown]);
    }

    /// WSEL-01: a web view that has no picture of a session any more is
    /// sent nothing of what still waited for it, the `show`, what is left
    /// of the restoration and what followed. It is not behind by it, and
    /// its next `show` is said as any other.
    #[test]
    fn wsel_01_nothing_that_waited_is_said_to_a_web_view_without_a_picture() {
        let exchange = Exchange::default();
        let line = exchange.line(VIEWED);
        let other = exchange.line(VIEWED);
        exchange.asked();
        for said_first in [0, 1, 2] {
            exchange.show(line.view, show(1, b"restored"));
            exchange.show(other.view, show(1, b"its own"));
            assert!(!exchange.live(line.view, b"followed"));
            for _ in 0..said_first {
                assert!(line.next(ANY).is_some());
            }
            exchange.withdraw(line.view);
            assert!(!line.waits(ANY), "after {said_first}");
            assert_eq!(said(&line), [], "after {said_first}");
            line.resumes();
            assert_eq!(exchange.asked()[0].asks, [], "it is not behind");
            assert_eq!(said(&other).len(), 2, "another web view's waits on");
        }
        exchange.show(line.view, show(2, b"again"));
        assert!(!exchange.live(line.view, b"live"));
        assert_eq!(said(&line).len(), 3);
    }

    /// Bytes that follow a few at a time fill up messages of the
    /// protocol's size, whatever they came in, and none is lost or moved.
    #[test]
    fn wlim_07_bytes_that_wait_are_held_in_whole_messages() {
        let exchange = Exchange::default();
        let line = exchange.line(VIEWED);
        exchange.show(line.view, show(1, b""));
        let all: Vec<u8> = (0..2 * MESSAGE_MOST + 9).map(|byte| byte as u8).collect();
        for few in all.chunks(1000) {
            assert!(!exchange.live(line.view, few));
        }
        let messages = said(&line).split_off(1);
        let parts = all.chunks(MESSAGE_MOST);
        let parts: Vec<Said> = parts.map(|part| Said::Bytes(part.to_vec())).collect();
        assert_eq!(messages.len(), 3);
        assert!(messages == parts);
    }

    /// WLIM-07 (M17): the next message is said when the window has room
    /// for all of it, and not with a byte less: a restoration's as well as
    /// what follows it. A `show` is no bytes of the session, and needs no
    /// room.
    #[test]
    fn wlim_07_a_message_is_said_when_the_window_has_room_for_all_of_it() {
        let exchange = Exchange::default();
        let line = exchange.line(VIEWED);
        assert!(!line.waits(ANY));
        exchange.show(line.view, show(1, b"restored"));
        exchange.live(line.view, b"live");
        assert!(line.waits(0));
        assert!(matches!(line.next(0), Some(Said::Show { .. })));
        for message in [&b"restored"[..], b"live"] {
            let room = message.len();
            assert!(!line.waits(room - 1));
            assert_eq!(line.next(room - 1), None);
            assert!(line.waits(room));
            assert_eq!(line.next(room), Some(Said::Bytes(message.to_vec())));
        }
        assert!(!line.waits(ANY));
    }

    /// WLIM-07 (M18): behind its restoration, however large that is, 1 MiB
    /// waits and no byte more. Then all that waits is dropped, the `show`
    /// and the restoration included, and nothing is queued until the next
    /// `show`. The web view asks for that one once, when it acknowledges
    /// again; one that is not behind asks for nothing.
    #[test]
    fn wlim_07_over_1_mib_everything_that_waits_is_dropped_until_one_new_show() {
        let exchange = Exchange::default();
        let line = exchange.line(VIEWED);
        let resumes = || {
            line.resumes();
            exchange.asked().remove(0).asks
        };
        exchange.asked();
        let restoration = vec![1; 3 * 1_048_576];
        for number in [1, 2] {
            exchange.show(line.view, show(number, &restoration));
            assert!(!exchange.live(line.view, &vec![7; 1_048_575]));
            assert!(!exchange.live(line.view, b"!"));
            assert_eq!(resumes(), [], "it follows");
            assert_eq!(said(&line).len(), 1 + 48 + 16);
            // What was said waits no longer: as much fits again.
            assert!(!exchange.live(line.view, &vec![7; 1_048_576]));
            // What is left of a restoration makes no room for more.
            exchange.show(line.view, show(number, &restoration));
            assert!(!exchange.live(line.view, &vec![7; 1_048_576]));
            assert!(line.next(ANY).is_some() && line.next(ANY).is_some());

            assert!(exchange.live(line.view, b"!"), "a byte over");
            assert!(!line.waits(ANY), "everything was dropped");
            assert_eq!(line.next(ANY), None);
            assert!(exchange.live(line.view, b"after"));
            assert!(!line.waits(ANY), "nothing is queued while it is behind");
            assert_eq!(resumes(), [Ask::Drew(Drew::Again)]);
            assert_eq!(resumes(), [], "it asks once");
            assert!(exchange.live(line.view, b"still nothing"));
            assert_eq!(line.next(ANY), None);
        }
        exchange.show(line.view, show(3, b"again"));
        assert!(!exchange.live(line.view, b"live"));
        assert_eq!(said(&line).len(), 3);
        assert_eq!(resumes(), []);
    }
}
