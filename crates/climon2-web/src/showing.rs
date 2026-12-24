//! What passes between the loop that serves the browsers
//! ([`crate::serve`]) and the thread that owns the monitor library
//! ([`crate::library`]) about the session each web view shows (ADR 0011,
//! ADR 0012). Neither waits for the other: each takes the lock for as
//! long as it takes to move what is there, once a turn.
//!
//! The loop holds a [`Line`] for each web view that said `hello`. Through
//! it the web view asks ([`Ask`]): for a session, with what it reports of
//! itself, with what it drew and with what its user typed. The library's
//! thread answers there: the web view's `selection`, the answer to its
//! `session_select`, and the `show` it draws with the bytes that follow.
//!
//! Nothing here grows without a bound. A web view is read no further
//! while [`ASKS_MOST`] of its asks wait. A new `show` takes the place of
//! everything that waited for the web view of the one before. Bytes that
//! follow a `show` wait up to [`LIVE_MOST`]; past that everything that
//! waits is dropped, and once the connection has taken what it was given
//! the web view asks for a new `show`. The acknowledged window, by which
//! a slow browser is judged before that, comes with
//! [#1382](https://github.com/jackgeek/climon2/issues/1382).
use crate::{asked::Answer, socket::MESSAGE_MOST};
use std::{
    collections::{BTreeMap, VecDeque},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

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
    /// Nothing of it is seen.
    Covered,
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
}

/// What the bytes of a binary message are.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Kind {
    /// What the user typed.
    Keys,
    /// A mouse report.
    Pointer,
}

/// What a web view asks of the library's thread.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Ask {
    /// It reports this of itself from now on.
    Report(Report),
    /// `session_select` for this session reference, which is answered.
    Select(String),
    /// It has drawn the whole restoration of the `show` with this number.
    Painted(u32),
    /// Its user typed, or the mouse reported, `bytes` on what the `show`
    /// with the number `restoration` drew.
    Typed {
        restoration: u32,
        kind: Kind,
        bytes: Vec<u8>,
    },
    /// It fell behind, has taken everything it was given since, and needs
    /// a new `show`.
    CaughtUp,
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

/// What waits for one web view, and what it asked.
#[derive(Debug)]
struct Slot {
    asks: VecDeque<Ask>,
    /// Its connection is over.
    gone: bool,
    /// The newest `selection` message.
    selection: String,
    /// The answer to its `session_select`, until the loop takes it.
    answer: Option<Answer>,
    /// The `show` that it was not told yet.
    show: Option<Said>,
    /// The bytes after its `show` that it was not sent yet.
    bytes: VecDeque<Vec<u8>>,
    /// How many bytes [`Self::bytes`] holds, and how many it may.
    waiting: usize,
    most: usize,
    flow: Flow,
}

impl Slot {
    fn new(report: Report) -> Self {
        Self {
            asks: VecDeque::from([Ask::Report(report)]),
            gone: false,
            selection: NO_SELECTION.to_owned(),
            answer: None,
            show: None,
            bytes: VecDeque::new(),
            waiting: 0,
            most: 0,
            flow: Flow::Following,
        }
    }

    /// Queues `bytes`, in binary messages of the protocol's size.
    fn queue(&mut self, bytes: &[u8]) {
        self.waiting += bytes.len();
        let parts = bytes.chunks(MESSAGE_MOST).map(<[u8]>::to_vec);
        self.bytes.extend(parts);
    }

    /// Drops everything that waits of the session's bytes.
    fn drop_waiting(&mut self) {
        self.show = None;
        self.bytes.clear();
        self.waiting = 0;
    }

    /// The next of its session to say: the `show`, then its bytes. One
    /// that fell behind and has nothing left to take asks for a new
    /// `show`, once.
    fn next(&mut self) -> Option<Said> {
        if self.flow == Flow::Behind {
            self.flow = Flow::Awaited;
            self.asks.push_back(Ask::CaughtUp);
        }
        self.show.take().or_else(|| {
            let bytes = self.bytes.pop_front()?;
            self.waiting -= bytes.len();
            Some(Said::Bytes(bytes))
        })
    }
}

#[derive(Debug, Default)]
struct Slots {
    /// The number of the next web view.
    next: u64,
    slots: BTreeMap<Viewing, Slot>,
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

    /// The line of a web view that said `hello` and reports `report`.
    pub(crate) fn line(&self, report: Report) -> Line {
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
    /// time.
    pub(crate) fn asked(&self) -> Vec<Asked> {
        let mut slots = self.slots();
        let asked = |(view, slot): (&Viewing, &mut Slot)| Asked {
            view: *view,
            asks: slot.asks.drain(..).collect(),
            gone: slot.gone,
        };
        let asked = slots.slots.iter_mut().map(asked).collect();
        slots.slots.retain(|_, slot| !slot.gone);
        asked
    }

    /// `view` is told this `selection` message from now on.
    pub(crate) fn select(&self, view: Viewing, selection: String) {
        self.with(view, |slot| slot.selection = selection);
    }

    /// The `session_select` of `view` came to `answer`.
    pub(crate) fn answer(&self, view: Viewing, answer: Answer) {
        self.with(view, |slot| slot.answer = Some(answer));
    }

    /// `view` draws `show` from now on: it takes the place of everything
    /// of its session that still waited.
    pub(crate) fn show(&self, view: Viewing, show: Show) {
        self.with(view, |slot| {
            slot.drop_waiting();
            slot.flow = Flow::Following;
            slot.most = show.restoration.len() + LIVE_MOST;
            slot.queue(&show.restoration);
            slot.show = Some(Said::Show {
                message: show.message,
                number: show.number,
                restoration: show.restoration.len(),
            });
        });
    }

    /// `bytes` follow what `view` was shown. When more would wait than
    /// may, everything that waits is dropped and the web view is behind:
    /// it gets nothing more until its next `show`.
    pub(crate) fn live(&self, view: Viewing, bytes: &[u8]) {
        self.with(view, |slot| {
            if slot.flow != Flow::Following {
                return;
            }
            if slot.waiting + bytes.len() > slot.most {
                slot.drop_waiting();
                slot.flow = Flow::Behind;
            } else {
                slot.queue(bytes);
            }
        });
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
            .with(self.view, |slot| slot.asks.push_back(ask));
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

    /// The answer to the web view's `session_select`, once it is there.
    pub(crate) fn answer(&self) -> Option<Answer> {
        self.exchange.with(self.view, |slot| slot.answer.take())?
    }

    /// The next of its session to say to the web view, when its
    /// connection has taken everything said before.
    pub(crate) fn next(&self) -> Option<Said> {
        self.exchange.with(self.view, Slot::next)?
    }

    /// Whether something of its session waits to be said.
    pub(crate) fn waits(&self) -> bool {
        let waits = |slot: &mut Slot| slot.show.is_some() || !slot.bytes.is_empty();
        self.exchange.with(self.view, waits) == Some(true)
    }
}

impl Drop for Line {
    fn drop(&mut self) {
        self.exchange.with(self.view, |slot| slot.gone = true);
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
    };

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
        std::iter::from_fn(|| line.next()).collect()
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
        second.ask(Ask::Painted(1));
        first.ask(Ask::Select("a".to_owned()));
        first.ask(Ask::Painted(2));
        let asked = exchange.asked();
        let report = Ask::Report(VIEWED);
        let asks = vec![report.clone(), Ask::Select("a".to_owned()), Ask::Painted(2)];
        assert_eq!(
            asked,
            [
                Asked {
                    view: first.view,
                    asks,
                    gone: false
                },
                Asked {
                    view: second.view,
                    asks: vec![report, Ask::Painted(1)],
                    gone: false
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
        line.ask(Ask::Painted(1));
        drop(line);
        let gone = Asked {
            view,
            asks: vec![Ask::Painted(1)],
            gone: true,
        };
        assert_eq!(exchange.asked(), [gone]);
        assert_eq!(exchange.asked(), []);
        // What is said to it now goes nowhere.
        exchange.select(view, "later".to_owned());
        exchange.answer(view, Ok(()));
        exchange.show(view, show(1, b"abc"));
        exchange.live(view, b"abc");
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
            line.ask(Ask::Painted(1));
        }
        assert!(!line.full(), "15 wait");
        line.ask(Ask::Painted(1));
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
    /// follow it, in order and in messages of 65,536 bytes at most.
    #[test]
    fn a_show_is_said_before_its_bytes_in_messages_of_the_protocols_size() {
        let exchange = Exchange::default();
        let line = exchange.line(VIEWED);
        assert!(!line.waits());
        assert_eq!(line.next(), None);
        let restoration: Vec<u8> = (0..MESSAGE_MOST + 5).map(|byte| byte as u8).collect();
        exchange.show(line.view, show(1, &restoration));
        exchange.live(line.view, b"live");
        exchange.live(line.view, b"");
        exchange.live(line.view, b"more");
        assert!(line.waits());
        let shown = Said::Show {
            message: "show 1".to_owned(),
            number: 1,
            restoration: MESSAGE_MOST + 5,
        };
        assert_eq!(line.next(), Some(shown));
        assert!(line.waits(), "its bytes wait");
        let bytes = |bytes: &[u8]| Said::Bytes(bytes.to_vec());
        let rest = [
            bytes(&restoration[..MESSAGE_MOST]),
            bytes(&restoration[MESSAGE_MOST..]),
            bytes(b"live"),
            bytes(b"more"),
        ];
        assert_eq!(said(&line), rest);
        assert!(!line.waits());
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
        assert!(line.next().is_some());
        exchange.show(line.view, show(4, b""));
        let shown = Said::Show {
            message: "show 4".to_owned(),
            number: 4,
            restoration: 0,
        };
        assert_eq!(said(&line), [shown]);
    }

    /// Bytes follow a `show`: before the first, not one byte is sent.
    #[test]
    fn nothing_is_sent_before_the_first_show() {
        let exchange = Exchange::default();
        let line = exchange.line(VIEWED);
        exchange.live(line.view, b"x");
        assert!(!line.waits());
        assert_eq!(said(&line), []);
    }

    /// Behind its restoration 1 MiB waits and no byte more. Then all that
    /// waits is dropped, the `show` included, and nothing is queued until
    /// the next `show`. The web view asks for that one once, when its
    /// connection next has room.
    #[test]
    fn a_web_view_that_takes_too_little_drops_what_waits_and_asks_for_a_new_show() {
        let exchange = Exchange::default();
        let line = exchange.line(VIEWED);
        exchange.asked();
        exchange.show(line.view, show(1, b"restored"));
        let half = vec![7; LIVE_MOST / 2];
        exchange.live(line.view, &half);
        exchange.live(line.view, &half);
        assert_eq!(
            said(&line).len(),
            2 + 2 * (LIVE_MOST / 2).div_ceil(MESSAGE_MOST)
        );
        assert_eq!(exchange.asked()[0].asks, [], "it follows");

        // What was said waits no longer: as much fits again, and one
        // byte more does not.
        exchange.show(line.view, show(2, b"restored"));
        exchange.live(line.view, &half);
        exchange.live(line.view, &half);
        exchange.live(line.view, b"!");
        assert!(!line.waits(), "everything was dropped");
        exchange.live(line.view, b"after");
        assert!(!line.waits(), "nothing is queued while it is behind");
        assert_eq!(exchange.asked()[0].asks, [], "it has not been asked yet");
        assert_eq!(line.next(), None);
        assert_eq!(exchange.asked()[0].asks, [Ask::CaughtUp]);
        assert_eq!(line.next(), None);
        exchange.live(line.view, b"still nothing");
        assert_eq!(line.next(), None);
        assert_eq!(exchange.asked()[0].asks, [], "it asks once");

        exchange.show(line.view, show(3, b"again"));
        exchange.live(line.view, b"live");
        assert_eq!(said(&line).len(), 3);
        // A restoration counts for nothing against what may follow it.
        exchange.show(line.view, show(4, &vec![1; 3 * LIVE_MOST]));
        exchange.live(line.view, &vec![2; LIVE_MOST]);
        let all = said(&line);
        assert_eq!(all.len(), 1 + (4 * LIVE_MOST).div_ceil(MESSAGE_MOST));
        assert_eq!(all.last(), Some(&Said::Bytes(vec![2; MESSAGE_MOST])));
    }
}
