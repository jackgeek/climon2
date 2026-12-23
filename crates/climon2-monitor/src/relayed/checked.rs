//! What the hub monitor checks itself of a remote session's records
//! before it reads them (#862): an Annotations record comes only on a
//! stream whose Open selected `annotations-v1`, only after Initial
//! metadata, and holds only values within the annotations limits. One
//! that breaks any of these is a stream violation, as a local client's
//! `invalid_record` fails its connection; the value is never truncated.
//!
//! The beginning of a last screen (#1913, #1312) comes only on a stream
//! whose Open selected `yield-v1`, and once: the two rules the client
//! library checks for a local session that the hub monitor can check of a
//! relay's records. One that breaks either is a stream violation too, and
//! so is an answer to monitor Open that selects `yield-v1` where the Open
//! did not ask for it, as on a link that carries no Yield: the client
//! library selects nothing an Open did not request.
use climon2_core::{
    native,
    wire::{Name, Note},
};
use climon2_embed::instance::OPEN_ID;
use climon2_link::client::{AnnotationText, Annotations, Answer, Data, Response};

/// The families whose records are checked here.
const ANNOTATIONS: &str = "annotations-v1";
const YIELD: &str = climon2_link::client::YIELD;
/// The highest colour a record may state: `CM1_COLOR_BRIGHT_WHITE`.
const COLOR_MOST: u32 = native::COLOR_BRIGHT_WHITE;

/// What one stream has carried so far that its Annotations records
/// depend on.
#[derive(Debug, Default)]
pub(super) struct Checked {
    /// Monitor Open's answer selected `annotations-v1`.
    selected: bool,
    /// Initial metadata has arrived.
    described: bool,
    /// Monitor Open's answer selected `yield-v1`.
    yielding: bool,
    /// A last screen has begun.
    last: bool,
    /// Monitor Open asked for `yield-v1`.
    asked: bool,
}

impl Checked {
    /// Whether `data`, the next event on the stream, keeps the rules the
    /// hub monitor checks; it is noted for the records after it.
    pub(super) fn admits(&mut self, data: &Data) -> bool {
        match data {
            Data::Response(response) => self.answered(response),
            Data::Annotations(values) => self.annotated(values),
            Data::LastScreenStart(_) => self.last_begins(),
            other => self.noted(other),
        }
    }

    /// Notes whether `data`, which may always come, is Initial metadata.
    fn noted(&mut self, data: &Data) -> bool {
        if matches!(data, Data::InitialMetadata(_)) {
            self.described = true;
        }
        true
    }

    /// Monitor Open asks for `yield-v1`, or does not.
    pub(super) fn asking(&mut self, yields: bool) {
        self.asked = yields;
    }

    /// Notes whether monitor Open's `response` selected `annotations-v1`
    /// and `yield-v1`: whether it may come, which one that selects a
    /// `yield-v1` the Open did not ask for may not.
    fn answered(&mut self, response: &Response) -> bool {
        if response.request_id == OPEN_ID {
            self.selected = selects(&response.answer, ANNOTATIONS);
            self.yielding = selects(&response.answer, YIELD);
        }
        self.asked || !self.yielding
    }

    /// Whether a last screen may begin now: `yield-v1` was selected and
    /// none has begun on the stream.
    fn last_begins(&mut self) -> bool {
        self.yielding && !std::mem::replace(&mut self.last, true)
    }

    /// Whether an Annotations record of `values` may come now: the family
    /// was selected, Initial metadata has arrived, and its values are
    /// within the limits.
    fn annotated(&self, values: &Annotations) -> bool {
        self.selected && self.described && within_limits(values)
    }
}

impl super::State {
    /// Whether `item`, which arrived on `key`'s stream, may be drained. An
    /// Event that breaks a rule the hub monitor checks itself ends the
    /// stream as a stream violation instead: it is not drained, the stream
    /// carries nothing more from the hub monitor, whose link code sends
    /// Close stream, and the link thread is told to end it, once, while
    /// its connection is the established one. A stream the hub monitor
    /// has closed already needs no ending.
    pub(super) fn admitted(&mut self, key: (u64, u32), item: &super::Item) -> bool {
        let super::Item::Event(event, _) = item else {
            return true;
        };
        let live = self.streams.get_mut(&key).expect("a live stream");
        if live.checked.admits(&event.data) {
            return true;
        }
        let open = !std::mem::replace(&mut live.closed, true);
        if open && self.connection == Some(key.0) {
            self.violations.push(key.1);
        }
        false
    }
}

/// Whether monitor Open's `answer` selected `family`.
fn selects(answer: &Answer, family: &str) -> bool {
    let Answer::Opened(opened) = answer else {
        return false;
    };
    opened.selected.iter().any(|token| token == family)
}

/// Whether `values` are within the annotations limits: a colour from 0 to
/// 16, and a name and a note each absent with an empty value, or present
/// and valid.
fn within_limits(values: &Annotations) -> bool {
    values.color <= COLOR_MOST
        && text(&values.name, |name| Name::new(name).is_some())
        && text(&values.note, |note| Note::new(note).is_some())
}

/// Whether `text` is absent with an empty value, or present with a value
/// in UTF-8 that `valid` accepts.
fn text(text: &AnnotationText, valid: impl Fn(String) -> bool) -> bool {
    match text.present {
        0 => text.value.is_empty(),
        1 => String::from_utf8(text.value.clone()).is_ok_and(valid),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Opening, Relayed, Remote, Said};
    use super::*;
    use crate::registry::ClientEvent;
    use climon2_core::{SessionId, native};
    use climon2_embed::instance::{Drain, Instance, Stop};
    use climon2_link::client::{
        AvailableProgress, AvailableStatus, CommandResult, Error, Metadata, Opened,
        OptionalCommand, OptionalText, Progress, Response, Status, Title,
    };
    use climon2_link::{HubRecord, RelayStream, StreamOpened, client::Event};
    use std::{
        num::NonZeroU32,
        sync::{Arc, Mutex},
    };

    fn opened(selected: &[&str]) -> Data {
        response(
            OPEN_ID,
            Answer::Opened(Opened {
                connection_id: [0; 16],
                selected: selected.iter().map(|token| (*token).to_owned()).collect(),
            }),
        )
    }

    fn response(request_id: u64, answer: Answer) -> Data {
        Data::Response(Response {
            request_id,
            outcome: 0,
            error: Error {
                origin: 0,
                code: String::new(),
                message: String::new(),
            },
            answer,
        })
    }

    fn metadata() -> Data {
        let status = Status {
            state: 0,
            episode_present: 0,
            episode_id: 0,
            changed_at: [0; 24],
        };
        Data::InitialMetadata(Metadata {
            title: Title {
                state: 0,
                value: Vec::new(),
            },
            status: AvailableStatus {
                available: 0,
                status,
            },
            progress: AvailableProgress {
                available: 0,
                progress: Progress {
                    state: 0,
                    percent_present: 0,
                    percent: 0,
                },
            },
            command: OptionalCommand {
                present: 0,
                command: CommandResult {
                    kind: 0,
                    value: 0,
                    signal_name: OptionalText {
                        present: 0,
                        value: String::new(),
                    },
                },
            },
        })
    }

    fn value(present: u32, value: &[u8]) -> AnnotationText {
        AnnotationText {
            present,
            value: value.to_vec(),
        }
    }

    fn absent() -> AnnotationText {
        value(0, b"")
    }

    fn annotations(color: u32, name: AnnotationText, note: AnnotationText) -> Data {
        Data::Annotations(Annotations { color, name, note })
    }

    /// A stream whose Open selected the family and whose Initial metadata
    /// has arrived.
    fn described() -> Checked {
        let mut checked = Checked::default();
        assert!(checked.admits(&opened(&["status-v1", ANNOTATIONS])));
        assert!(checked.admits(&metadata()));
        checked
    }

    /// HOS-06 (pure supplement; #862): values at their limits are taken,
    /// unchanged: a name of 64 scalar values, a note of 4,096 bytes with
    /// line feeds and tabs, every colour from none to 16, and each field
    /// absent.
    #[test]
    fn hos_06_values_at_their_limits_are_admitted() {
        let name = "é".repeat(64);
        let note = format!("{}\n\t\"", "\"".repeat(4_093));
        assert_eq!(note.len(), 4_096);
        let mut checked = described();
        for color in 0..=16 {
            let record = annotations(color, value(1, name.as_bytes()), value(1, note.as_bytes()));
            assert!(checked.admits(&record), "colour {color}");
        }
        assert!(checked.admits(&annotations(0, absent(), absent())));
    }

    /// HOS-06 (pure supplement; #862): each value outside the limits is
    /// refused, never truncated: a name of 65 scalar values, an empty
    /// name or note, a note of 4,097 bytes, a control character or escape
    /// sequence in the name, one in the note other than line feed and tab,
    /// a colour of 17, a present of 2, an absent value that is not empty,
    /// and bytes that are not UTF-8.
    #[test]
    fn hos_06_values_outside_the_limits_are_refused() {
        let note = "n".repeat(4_097);
        let refused = [
            (
                "a long name",
                annotations(0, value(1, "n".repeat(65).as_bytes()), absent()),
            ),
            ("an empty name", annotations(0, value(1, b""), absent())),
            ("an empty note", annotations(0, absent(), value(1, b""))),
            (
                "a long note",
                annotations(0, absent(), value(1, note.as_bytes())),
            ),
            (
                "an escape in the name",
                annotations(0, value(1, b"a\x1b[2J"), absent()),
            ),
            (
                "a tab in the name",
                annotations(0, value(1, b"a\tb"), absent()),
            ),
            (
                "a C1 in the name",
                annotations(0, value(1, "a\u{9b}".as_bytes()), absent()),
            ),
            (
                "an escape in the note",
                annotations(0, absent(), value(1, b"a\x1b]0;x\x07")),
            ),
            (
                "a return in the note",
                annotations(0, absent(), value(1, b"a\rb")),
            ),
            ("colour 17", annotations(17, absent(), absent())),
            ("present 2", annotations(0, value(2, b"api"), absent())),
            (
                "an absent name with a value",
                annotations(0, value(0, b"api"), absent()),
            ),
            (
                "an absent note with a value",
                annotations(0, absent(), value(0, b"x")),
            ),
            (
                "a name not UTF-8",
                annotations(0, value(1, b"a\xff"), absent()),
            ),
            (
                "a note not UTF-8",
                annotations(0, absent(), value(1, b"\xc3")),
            ),
        ];
        for (what, record) in refused {
            assert!(!described().admits(&record), "{what}");
        }
    }

    /// #1312: the beginning of a last screen is taken once, on a stream
    /// whose Open selected `yield-v1`. A second one, and one on a stream
    /// whose Open did not select the family or was not answered Opened, is
    /// refused, whatever else was selected.
    #[test]
    fn a_last_screen_begins_once_and_only_where_yield_was_selected() {
        let last = || {
            Data::LastScreenStart(climon2_link::client::Restoration {
                period: 2,
                restoration_id: 5,
                geometry: climon2_link::client::Geometry {
                    columns: 80,
                    rows: 24,
                },
            })
        };
        let asking = || {
            let mut checked = Checked::default();
            checked.asking(true);
            checked
        };
        // An answer that selects a `yield-v1` the Open did not ask for is
        // refused, and nothing after it begins a last screen.
        let mut unasked = Checked::default();
        assert!(!unasked.admits(&opened(&["status-v1", YIELD])));
        assert!(unasked.admits(&opened(&["status-v1"])), "nothing unasked");
        let mut later = asking();
        later.asking(false);
        assert!(!later.admits(&opened(&[YIELD])));

        let mut yielding = asking();
        assert!(yielding.admits(&opened(&["status-v1", YIELD])));
        assert!(yielding.admits(&last()), "before Initial metadata too");
        assert!(!yielding.admits(&last()), "a second one");

        let mut unselected = asking();
        assert!(unselected.admits(&opened(&[ANNOTATIONS])));
        assert!(!unselected.admits(&last()), "not selected");
        assert!(!asking().admits(&last()), "never opened");
        let mut other = asking();
        let opened = Answer::Opened(Opened {
            connection_id: [0; 16],
            selected: vec![YIELD.to_owned()],
        });
        assert!(other.admits(&response(OPEN_ID + 1, opened)));
        assert!(!other.admits(&last()), "another request's answer");
        // Selecting `yield-v1` admits no Annotations record.
        let mut described = asking();
        assert!(described.admits(&super::tests::opened(&[YIELD])));
        assert!(described.admits(&metadata()));
        assert!(!described.admits(&annotations(6, absent(), absent())));
    }

    /// HOS-06 (pure supplement; #862): an Annotations record before Initial
    /// metadata, or on a stream whose Open did not select the family or
    /// was not answered Opened, is refused; every other record is taken.
    #[test]
    fn hos_06_annotations_out_of_turn_are_refused() {
        let valid = annotations(6, value(1, b"api"), absent());
        let mut early = Checked::default();
        assert!(early.admits(&opened(&[ANNOTATIONS])));
        assert!(!early.admits(&valid), "before Initial metadata");

        let mut unselected = Checked::default();
        assert!(unselected.admits(&opened(&["status-v1"])));
        assert!(unselected.admits(&metadata()));
        assert!(!unselected.admits(&valid), "not selected");

        let mut unopened = Checked::default();
        assert!(unopened.admits(&metadata()));
        assert!(!unopened.admits(&valid), "never opened");

        let mut refused = Checked::default();
        assert!(refused.admits(&response(OPEN_ID, Answer::None)));
        assert!(refused.admits(&metadata()));
        assert!(!refused.admits(&valid), "Open not answered Opened");

        let mut other = described();
        assert!(other.admits(&response(7, Answer::Annotations(1))));
        assert!(
            other.admits(&valid),
            "another request's answer changes nothing"
        );
    }

    /// What the reader makes of a record here: its tag.
    fn tags(_: &SessionId, record: &native::Record) -> Vec<ClientEvent> {
        vec![ClientEvent::Unavailable(record.tag.to_string())]
    }

    /// A relay linked on its first connection with stream 1 open and
    /// answered, its client published and Stream opened's word drained.
    fn streaming() -> (Arc<Relayed>, Remote, u64) {
        streaming_over(&[])
    }

    /// [`streaming`], on a link with the link capabilities `shared` in use.
    fn streaming_over(shared: &[&str]) -> (Arc<Relayed>, Remote, u64) {
        let relayed = Arc::new(Relayed::new().unwrap());
        let shared = shared.iter().map(|token| (*token).to_owned()).collect();
        let connection = relayed.established(&shared);
        let published = Arc::new(Mutex::new(None));
        let kept = Arc::clone(&published);
        let opening = Opening {
            session: [9; 16],
            generation: 3,
            credit: 16_384,
            kill_only: false,
            read: tags,
            tell: Arc::new(move |said| {
                if let Said::Published(remote) = said {
                    *kept.lock().unwrap() = Some(remote);
                }
            }),
        };
        relayed.open(opening).unwrap();
        let opened = StreamOpened {
            capabilities: vec![ANNOTATIONS.into()],
            controlled: false,
            largest_input: NonZeroU32::MAX,
        };
        relayed.heard(connection, 1, RelayStream::Opened(opened));
        let remote = published.lock().unwrap().take().expect("published");
        assert!(matches!(remote.drain(&id()), Drain::Events(_)));
        relayed.outgoing();
        (relayed, remote, connection)
    }

    fn id() -> SessionId {
        SessionId::from_bytes([9; 16])
    }

    fn heard(relayed: &Arc<Relayed>, connection: u64, data: Data) {
        let event = Event {
            generation: 3,
            data,
        };
        relayed.heard(connection, 1, RelayStream::Event(event));
    }

    /// The tags of everything drained until nothing is left.
    fn drained(remote: &Remote) -> Vec<String> {
        let mut tags = Vec::new();
        while let Drain::Events(events) = remote.drain(&id()) {
            for event in events {
                let ClientEvent::Unavailable(tag) = event else {
                    panic!("a tag");
                };
                tags.push(tag);
            }
        }
        tags
    }

    /// HOS-06 and STR-08 (Monitor; #862): a valid Annotations record after
    /// Open selected the family and Initial metadata is read and credited
    /// back as any event is; a bad one ends only its stream as a stream
    /// violation, once, on the established connection: it is not read, its
    /// credit is not granted back, and no Close stream or request follows
    /// from the hub monitor's side of the stream.
    #[test]
    fn hos_06_a_bad_annotations_record_ends_only_its_stream() {
        let (relayed, remote, connection) = streaming();
        heard(&relayed, connection, opened(&["status-v1", ANNOTATIONS]));
        heard(&relayed, connection, metadata());
        let valid = annotations(6, value(1, b"api"), absent());
        heard(&relayed, connection, valid);
        let read = [
            native::RESPONSE,
            native::INITIAL_METADATA,
            native::ANNOTATIONS,
        ];
        assert_eq!(drained(&remote), read.map(|tag| tag.to_string()));
        assert_eq!(relayed.outgoing().len(), 3, "three credits");
        assert!(relayed.violations().is_empty());

        heard(&relayed, connection, annotations(17, absent(), absent()));
        heard(&relayed, connection, annotations(18, absent(), absent()));
        assert_eq!(relayed.violations(), [1]);
        assert!(relayed.violations().is_empty(), "told once");
        assert!(matches!(remote.drain(&id()), Drain::Stop(Stop::Empty)));
        remote.shutdown();
        let change = climon2_core::wire::Change::new(None, Some(None), None).unwrap();
        let annotate = climon2_embed::request::Request::Annotate(change);
        assert!(remote.submit(9, &annotate).is_err());
        assert_eq!(relayed.outgoing(), Vec::<HubRecord>::new());
    }

    /// HOS-06 (Monitor; #862): an Annotations record on a stream whose Open
    /// did not select the family is a violation too, and one on a
    /// connection that is no longer the established one is dropped without
    /// telling the link thread, whose connection has gone.
    #[test]
    fn hos_06_annotations_unselected_or_on_an_old_connection() {
        let (relayed, remote, connection) = streaming();
        heard(&relayed, connection, opened(&["status-v1"]));
        heard(&relayed, connection, metadata());
        heard(&relayed, connection, annotations(1, absent(), absent()));
        assert_eq!(relayed.violations(), [1]);
        drop(remote);

        let (relayed, _, connection) = streaming();
        heard(&relayed, connection, opened(&[ANNOTATIONS]));
        relayed.linked();
        heard(&relayed, connection, annotations(1, absent(), absent()));
        assert!(relayed.violations().is_empty());
    }
    /// #1312 (Monitor): on a link that carries no Yield, monitor Open did
    /// not ask for `yield-v1`, so an answer that selects it ends its stream
    /// as a stream violation and is not read. On a link that carries it
    /// the answer is read, a last screen begins once, and a second one is
    /// the violation.
    #[test]
    fn a_yield_family_not_asked_for_and_a_second_last_screen_end_their_stream() {
        let (relayed, remote, connection) = streaming();
        heard(&relayed, connection, opened(&["status-v1", YIELD]));
        assert_eq!(relayed.violations(), [1]);
        assert!(matches!(remote.drain(&id()), Drain::Stop(Stop::Empty)));

        let (relayed, remote, connection) = streaming_over(&[YIELD]);
        let last = || {
            Data::LastScreenStart(climon2_link::client::Restoration {
                period: 2,
                restoration_id: 5,
                geometry: climon2_link::client::Geometry {
                    columns: 80,
                    rows: 24,
                },
            })
        };
        heard(&relayed, connection, opened(&["status-v1", YIELD]));
        heard(&relayed, connection, last());
        let read = [native::RESPONSE, native::LAST_SCREEN_BEGIN];
        assert_eq!(drained(&remote), read.map(|tag| tag.to_string()));
        assert!(relayed.violations().is_empty());
        heard(&relayed, connection, last());
        assert_eq!(relayed.violations(), [1]);
        assert!(matches!(remote.drain(&id()), Drain::Stop(Stop::Empty)));
    }
}
