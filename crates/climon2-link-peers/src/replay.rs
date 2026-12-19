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

use climon2_core::native;
use climon2_link::{
    Advertisement, HubRecord, HubStream, Link, Next, RelayEnd, RelayRecord, RelayStream,
    client::{
        Answer, Arguments, AuthorityResult, Data, Error, Event, FlagResult, OptionalCommand,
        Request, Response, Termination,
    },
};
use std::sync::{Arc, Mutex};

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
}

impl Replay {
    /// The replay of a fixture's records: `(hub, stream, bytes)` for each
    /// record, `hub` when the capture sent it.
    pub fn of(records: impl IntoIterator<Item = (bool, u32, Vec<u8>)>) -> Self {
        let mut replay = Self {
            advertised: Vec::new(),
            turns: Vec::new(),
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
        for record in end.records() {
            if let HubStream::Open(open) = &record.record {
                generation = open.generation;
            }
            if ended {
                let crossed = format!("after the end {:?}", record.record);
                heard.lock().unwrap().push(crossed);
                continue;
            }
            let answers = answer(&replay.turns, &mut next, &record.record, &heard, generation);
            for answer in answers {
                ended |= matches!(answer, RelayStream::Ended(_));
                let record = RelayRecord::Stream {
                    stream: record.stream,
                    record: answer,
                };
                end.send(&record).expect("the stream's records go out");
                sent = true;
            }
        }
        [Next::Wait, Next::Step][usize::from(sent)]
    })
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
