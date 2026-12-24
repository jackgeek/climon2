//! Hub-side replay of a content fixture (#518): a link peer stand-in relay
//! that advertises the fixture's session and answers the session stream a
//! packaged hub monitor opens with the records the fixture's relay sent.
//!
//! The fixture holds the records its capture sent as a hub monitor, each
//! followed by what the relay sent until the next. When the hub monitor
//! sends the record the fixture holds next (a request of the same kind,
//! input with the same bytes), the stand-in sends what followed it, each
//! response under the hub monitor's own request ID. Anything else the hub
//! monitor asks is accepted with the plain answer its kind has, and changes
//! nothing on the screen.
//!
//! A turn's records go out at once, so what one shows may pass before a
//! slow test looks. [`Replay::held`] stops the replay in front of a chosen
//! output until the test has seen what comes before it and lets it go on.

use climon2_core::native;
use climon2_link::{
    Advertisement, HubRecord, HubStream, Link, Next, RelayEnd, RelayRecord, RelayStream,
    client::{
        Answer, Arguments, AuthorityResult, Data, Error, Event, FlagResult, OptionalCommand,
        Request, Response, Termination,
    },
};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};

/// One record the capture sent, and the relay's records until the next.
#[derive(Clone, Debug)]
struct Turn {
    sent: HubStream,
    answers: Vec<RelayStream>,
}

/// What a replaying stand-in serves: the session's advertisement and the
/// stream's turns, in order.
#[derive(Clone, Debug)]
pub struct Replay {
    advertised: Vec<RelayRecord>,
    turns: Vec<Turn>,
    hold: Option<Hold>,
}

/// Where a replay stops until its test lets it go on.
#[derive(Clone, Debug)]
struct Hold {
    /// What the first output held back prints.
    before: Vec<u8>,
    gone_on: GoOn,
}

/// Lets a held replay go on.
#[derive(Clone, Debug, Default)]
pub struct GoOn(Arc<AtomicBool>);

impl GoOn {
    pub fn go_on(&self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

impl Hold {
    /// Whether `record` is the output it holds back.
    fn at(&self, record: &RelayStream) -> bool {
        let RelayStream::Event(Event {
            data: Data::Display(output),
            ..
        }) = record
        else {
            return false;
        };
        let mut windows = output.bytes.windows(self.before.len());
        windows.any(|window| window == self.before)
    }
}

impl Replay {
    /// The replay of a fixture's records: `(hub, stream, bytes)` for each
    /// record, `hub` when the capture sent it.
    pub fn of(records: impl IntoIterator<Item = (bool, u32, Vec<u8>)>) -> Self {
        let mut replay = Self {
            advertised: Vec::new(),
            turns: Vec::new(),
            hold: None,
        };
        for (hub, stream, bytes) in records {
            if hub {
                let sent = HubRecord::from_plaintext(stream, &bytes).expect("a hub record");
                replay.turns.push(Turn {
                    sent: sent.record,
                    answers: Vec::new(),
                });
                continue;
            }
            match RelayRecord::from_plaintext(stream, &bytes).expect("a relay record") {
                RelayRecord::Stream { record, .. } => {
                    replay
                        .turns
                        .last_mut()
                        .expect("a turn")
                        .answers
                        .push(record);
                }
                advertised => replay.advertised.push(advertised),
            }
        }
        replay
    }

    /// The replay, stopping in front of the first output that prints
    /// `before`: that output and the rest of its turn go out only once the
    /// test calls [`GoOn::go_on`]. Requests are still answered meanwhile, as
    /// a relay answers them while its session waits.
    pub fn held(mut self, before: &str) -> (Self, GoOn) {
        let gone_on = GoOn::default();
        let hold = Hold {
            before: before.as_bytes().to_vec(),
            gone_on: gone_on.clone(),
        };
        let mut answers = self.turns.iter().flat_map(|turn| &turn.answers);
        assert!(
            answers.any(|answer| hold.at(answer)),
            "no output prints {before:?}"
        );
        self.hold = Some(hold);
        (self, gone_on)
    }

    /// Whether the replay stops nowhere, or its test let it go on.
    fn gone_on(&self) -> bool {
        let hold = self.hold.as_ref();
        hold.is_none_or(|hold| hold.gone_on.0.load(Ordering::Relaxed))
    }

    /// Takes from `answers` the output the replay stops in front of and all
    /// after it, or nothing when it is not among them.
    fn hold_back(&self, answers: &mut Vec<RelayStream>) -> Vec<RelayStream> {
        let hold = self.hold.as_ref();
        let at = hold.and_then(|hold| answers.iter().position(|answer| hold.at(answer)));
        answers.split_off(at.unwrap_or(answers.len()))
    }
}

/// What a replaying stand-in heard from the hub monitor, as `Debug` text,
/// each marked with whether it matched the fixture's next turn.
pub type Heard = Arc<Mutex<Vec<String>>>;

/// The script of one link connection that replays `replay`.
pub fn script(replay: Replay, heard: Heard) -> super::stand_in::Script {
    let mut said = false;
    let mut next = 0;
    let mut generation = 0;
    // Once the stream has ended nothing more goes out on it, as a relay
    // sends nothing after Stream ended: a request the hub monitor sent as it
    // ended crossed it, and is left unanswered.
    let mut ended = false;
    // What the replay holds back, and the stream it goes out on.
    let mut held: Vec<(u32, RelayStream)> = Vec::new();
    Box::new(move |end: &mut RelayEnd| {
        if !matches!(end.link(), Link::Established(_)) {
            return Next::Wait;
        }
        let mut sent = false;
        if !said {
            said = true;
            for record in replay
                .advertised
                .iter()
                .cloned()
                .chain([RelayRecord::Advertisement(Advertisement::SnapshotComplete)])
            {
                end.send(&record).expect("the advertisement goes out");
            }
            sent = true;
        }
        let gone_on = replay.gone_on();
        let mut due = Vec::new();
        if gone_on && !ended {
            due.append(&mut held);
            ended = ends(&due);
        }
        for record in end.records() {
            if let HubStream::Open(open) = &record.record {
                generation = open.generation;
            }
            if ended {
                let crossed = format!("after the end {:?}", record.record);
                heard.lock().unwrap().push(crossed);
                continue;
            }
            let mut answers = answer(&replay.turns, &mut next, &record.record, &heard, generation);
            if !gone_on {
                let back = replay.hold_back(&mut answers);
                held.extend(back.into_iter().map(|answer| (record.stream, answer)));
            }
            due.extend(answers.into_iter().map(|answer| (record.stream, answer)));
            ended = ends(&due);
        }
        for (stream, record) in due {
            end.send(&RelayRecord::Stream { stream, record })
                .expect("the stream's records go out");
            sent = true;
        }
        [Next::Wait, Next::Step][usize::from(sent)]
    })
}

/// Whether `records` end their stream.
fn ends(records: &[(u32, RelayStream)]) -> bool {
    let mut records = records.iter();
    records.any(|(_, record)| matches!(record, RelayStream::Ended(_)))
}

/// What the stand-in sends for `heard`: the next turn's answers when it is
/// that turn, the plain answer otherwise.
fn answer(
    turns: &[Turn],
    next: &mut usize,
    heard: &HubStream,
    log: &Heard,
    generation: u64,
) -> Vec<RelayStream> {
    if matches!(heard, HubStream::Close) {
        return closed(turns, next, log);
    }
    let turn = turns.get(*next).filter(|turn| same(&turn.sent, heard));
    log.lock().unwrap().push(format!(
        "{}{heard:?}",
        ["unrecorded ", ""][usize::from(turn.is_some())]
    ));
    let Some(turn) = turn else {
        return plain(heard, generation).into_iter().collect();
    };
    *next += 1;
    let ids = match (&turn.sent, heard) {
        (HubStream::Request(recorded), HubStream::Request(sent)) => Some((recorded.id, sent.id)),
        _ => None,
    };
    turn.answers
        .iter()
        .map(|answer| match ids {
            Some((from, to)) => renumbered(answer.clone(), from, to),
            None => answer.clone(),
        })
        .collect()
}

/// Close stream, which ends the replay: the recorded Close's answers, or
/// none when the recorded stream ended by itself.
fn closed(turns: &[Turn], next: &mut usize, log: &Heard) -> Vec<RelayStream> {
    log.lock().unwrap().push("Close".to_owned());
    let close = turns[*next..]
        .iter()
        .position(|turn| matches!(turn.sent, HubStream::Close));
    let Some(at) = close else {
        return Vec::new();
    };
    *next += at + 1;
    turns[*next - 1].answers.clone()
}

/// Whether the hub monitor sent what the capture sent: the same record
/// kind, the same request kind, and for input the same bytes.
fn same(recorded: &HubStream, heard: &HubStream) -> bool {
    match (recorded, heard) {
        (HubStream::Request(recorded), HubStream::Request(heard)) => {
            match (&recorded.arguments, &heard.arguments) {
                (Arguments::Input(recorded), Arguments::Input(heard)) => {
                    recorded.bytes == heard.bytes
                }
                (recorded, heard) => {
                    std::mem::discriminant(recorded) == std::mem::discriminant(heard)
                }
            }
        }
        (recorded, heard) => std::mem::discriminant(recorded) == std::mem::discriminant(heard),
    }
}

/// `answer`, answering request `to` where it answered request `from`.
fn renumbered(answer: RelayStream, from: u64, to: u64) -> RelayStream {
    match answer {
        RelayStream::Event(Event {
            generation,
            data: Data::Response(mut response),
        }) if response.request_id == from => {
            response.request_id = to;
            RelayStream::Event(Event {
                generation,
                data: Data::Response(response),
            })
        }
        RelayStream::RequestRefused(mut refused) if refused.request_id == from => {
            refused.request_id = to;
            RelayStream::RequestRefused(refused)
        }
        answer => answer,
    }
}

/// The plain answer to a request the fixture does not hold next: accepted,
/// changing nothing. Other records need none.
fn plain(heard: &HubStream, generation: u64) -> Option<RelayStream> {
    let HubStream::Request(request) = heard else {
        return None;
    };
    let unchanged = AuthorityResult {
        changed: 0,
        period: 0,
        restoration_id: 0,
    };
    let answer = match &request.arguments {
        Arguments::Input(input) => Answer::InputAccepted(input.bytes.len() as u32),
        Arguments::Resize(_) => Answer::ResizeAccepted,
        Arguments::Viewing(flag) | Arguments::Focus(flag) => {
            let result = FlagResult {
                changed: 0,
                value: flag.value,
                accepted_bytes: 0,
            };
            [Answer::Viewing(result.clone()), Answer::Focus(result)]
                [usize::from(matches!(request.arguments, Arguments::Focus(_)))]
            .clone()
        }
        Arguments::Ready(_) => Answer::Ready(unchanged),
        Arguments::TakeControl(_) => Answer::Acquired(unchanged),
        Arguments::Acknowledge(_) => Answer::Acknowledgement(0),
        Arguments::Leave(_) => Answer::Left(0),
        Arguments::Break(_) => Answer::BreakSent,
        Arguments::SetAnnotations(_) => Answer::Annotations(0),
        Arguments::Yield(_) => Answer::Yielded(0),
        Arguments::Retake(_) => Answer::RetakeDeclined,
        Arguments::PullClipboard => Answer::Clipboard(climon2_link::client::CopyResult {
            held: 0,
            number: 0,
            size: 0,
        }),
        Arguments::Kill(_) => Answer::Termination(Termination {
            command: OptionalCommand {
                present: 0,
                command: climon2_link::client::CommandResult {
                    kind: 0,
                    value: 0,
                    signal_name: climon2_link::client::OptionalText {
                        present: 0,
                        value: String::new(),
                    },
                },
            },
            cleanup: native::CLEANUP_COMPLETE,
        }),
        Arguments::Open(_) => Answer::None,
    };
    Some(accepted(request, answer, generation))
}

fn accepted(request: &Request, answer: Answer, generation: u64) -> RelayStream {
    RelayStream::Event(Event {
        generation,
        data: Data::Response(Response {
            request_id: request.id,
            outcome: native::OK,
            error: Error {
                origin: 0,
                code: String::new(),
                message: String::new(),
            },
            answer,
        }),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::content::{self, Entry};

    /// The replay of the paths-and-titles recording made on Windows, whose
    /// session sets its second title in the output that prints `second`.
    fn titles() -> Replay {
        let mut recorded = content::recorded().into_iter();
        let fixture = recorded
            .find(|fixture| fixture.name() == "windows/paths-and-titles")
            .unwrap();
        let entries = fixture.entries.into_iter();
        Replay::of(entries.filter_map(|entry| match entry {
            Entry::Hub(stream, bytes) => Some((true, stream, bytes)),
            Entry::Relay(stream, bytes) => Some((false, stream, bytes)),
            Entry::Event(..) => None,
        }))
    }

    /// The answers of the turn in which the second title comes.
    fn retitled(replay: &Replay) -> Vec<RelayStream> {
        let second = |answer: &RelayStream| format!("{answer:?}").contains("data: Title(");
        let mut turns = replay.turns.iter();
        let turn = turns.find(|turn| turn.answers.iter().any(second));
        turn.unwrap().answers.clone()
    }

    #[test]
    fn a_held_replay_keeps_back_its_output_and_all_after_it_until_it_goes_on() {
        let (replay, go_on) = titles().held("second");
        assert!(!replay.gone_on());
        let mut answers = retitled(&replay);
        let whole = format!("{answers:?}");
        let back = replay.hold_back(&mut answers);
        // The answer to the request goes out; the output, the title and the
        // status after it do not.
        assert_eq!((answers.len(), back.len()), (1, 3), "{whole}");
        assert!(matches!(
            answers[0],
            RelayStream::Event(Event {
                data: Data::Response(_),
                ..
            })
        ));
        assert_eq!(format!("{:?}", [answers, back].concat()), whole);
        go_on.go_on();
        assert!(replay.gone_on());
    }

    #[test]
    fn a_replay_not_held_keeps_nothing_back() {
        let replay = titles();
        let mut answers = retitled(&replay);
        assert_eq!(replay.hold_back(&mut answers).len(), 0);
        assert_eq!(answers.len(), 4);
        assert!(replay.gone_on());
    }

    #[test]
    #[should_panic(expected = "no output prints \"third\"")]
    fn a_replay_is_not_held_before_an_output_it_lacks() {
        titles().held("third");
    }
}
