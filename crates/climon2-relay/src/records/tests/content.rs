//! Relay-side replay of every content fixture (#518; spec #488, Fixtures):
//! each client interface event a fixture holds is built as the native
//! record a client library delivers, on this platform's layout, and fed to
//! the relay's reader; the Event it becomes must cross on its stream as
//! the record the fixture holds, byte for byte. This runs in every
//! platform's test job, Windows included.

#[path = "../../../../climon2-link/tests/content/mod.rs"]
mod fixtures;

use super::{id, read};
use climon2_core::native::{self, Bytes};
use climon2_link::{RelayRecord, RelayStream};
use fixtures::{Entry, unhex};
use serde_json::Value;

/// Every fixture, recorded on every platform: each event becomes exactly
/// the record that follows it.
#[test]
fn every_recorded_event_becomes_its_recorded_record() {
    let recorded = fixtures::recorded();
    assert!(!recorded.is_empty(), "no content fixture to replay");
    let mut replayed = 0;
    for fixture in recorded {
        let name = fixture.name();
        let entries = &fixture.entries;
        for (at, entry) in entries.iter().enumerate() {
            let Entry::Event(stream, json) = entry else {
                continue;
            };
            let event: Value = serde_json::from_str(json).expect("an event's JSON");
            let mut arena = Arena::default();
            let record = arena.record(&event);
            let mut events = read(&id(), &record);
            assert_eq!(events.len(), 1, "{name}: event {at}");
            let became = RelayRecord::Stream {
                stream: *stream,
                record: RelayStream::Event(events.remove(0)),
            };
            let Some(Entry::Relay(on, bytes)) = entries.get(at + 1) else {
                panic!("{name}: event {at} has no record after it");
            };
            assert_eq!(
                became.plaintext(),
                (*on, bytes.clone()),
                "{name}: event {at}"
            );
            replayed += 1;
        }
    }
    assert!(replayed > 0);
}

/// The buffers a built record points into, which outlive it.
#[derive(Default)]
struct Arena {
    bytes: Vec<Box<[u8]>>,
    lists: Vec<Box<[Bytes]>>,
}

fn number<T: TryFrom<u64>>(value: &Value) -> T {
    let number = value
        .as_u64()
        .unwrap_or_else(|| panic!("not a number: {value}"));
    T::try_from(number).unwrap_or_else(|_| panic!("out of range: {number}"))
}

fn utc(value: &Value) -> native::Utc {
    let text = value.as_str().expect("a timestamp");
    native::Utc {
        bytes: text.as_bytes().try_into().expect("24 bytes"),
    }
}

fn geometry(value: &Value) -> native::Geometry {
    native::Geometry {
        cols: number(&value["cols"]),
        rows: number(&value["rows"]),
    }
}

fn barrier(value: &Value) -> native::Barrier {
    native::Barrier {
        period: number(&value["period"]),
        restoration_id: number(&value["restoration_id"]),
    }
}

fn status(value: &Value) -> native::Status {
    native::Status {
        state: number(&value["state"]),
        episode_present: number(&value["episode_present"]),
        episode_id: number(&value["episode_id"]),
        changed_at: utc(&value["changed_at"]),
    }
}

fn available_status(value: &Value) -> native::AvailableStatus {
    native::AvailableStatus {
        available: number(&value["available"]),
        reserved: 0,
        value: status(&value["value"]),
    }
}

fn progress(value: &Value) -> native::Progress {
    native::Progress {
        state: number(&value["state"]),
        percent_present: number(&value["percent_present"]),
        percent: number(&value["percent"]),
        reserved: 0,
    }
}

fn authority(value: &Value) -> native::AuthorityResult {
    native::AuthorityResult {
        changed: number(&value["changed"]),
        reserved: [0; 7],
        period: number(&value["period"]),
        restoration_id: number(&value["restoration_id"]),
    }
}

fn flag(value: &Value) -> native::FlagResult {
    native::FlagResult {
        changed: number(&value["changed"]),
        value: number(&value["value"]),
        reserved: [0; 2],
        accepted_bytes: number(&value["accepted_bytes"]),
    }
}

impl Arena {
    /// Counted bytes over a copy of `bytes`; empty as a null pointer.
    fn counted(&mut self, bytes: &[u8]) -> Bytes {
        if bytes.is_empty() {
            return Bytes {
                data: std::ptr::null(),
                length: 0,
            };
        }
        let kept: Box<[u8]> = bytes.into();
        let counted = Bytes {
            data: kept.as_ptr(),
            length: kept.len() as u64,
        };
        self.bytes.push(kept);
        counted
    }

    fn text(&mut self, value: &Value) -> Bytes {
        self.counted(value.as_str().expect("a text").as_bytes())
    }

    fn hex(&mut self, value: &Value) -> Bytes {
        self.counted(&unhex(value.as_str().expect("hex")))
    }

    fn tokens(&mut self, value: &Value) -> native::Tokens {
        let tokens: Vec<Bytes> = value
            .as_array()
            .expect("a token list")
            .iter()
            .map(|token| self.text(token))
            .collect();
        if tokens.is_empty() {
            return native::Tokens {
                data: std::ptr::null(),
                count: 0,
            };
        }
        let kept: Box<[Bytes]> = tokens.into();
        let listed = native::Tokens {
            data: kept.as_ptr(),
            count: kept.len() as u64,
        };
        self.lists.push(kept);
        listed
    }

    fn error(&mut self, value: &Value) -> native::Error {
        native::Error {
            origin: number(&value["origin"]),
            reserved: 0,
            code: self.text(&value["code"]),
            message: self.text(&value["message"]),
        }
    }

    fn optional_text(&mut self, value: &Value) -> native::OptionalText {
        native::OptionalText {
            present: number(&value["present"]),
            reserved: 0,
            value: self.text(&value["value"]),
        }
    }

    fn annotation_text(&mut self, value: &Value) -> native::OptionalText {
        native::OptionalText {
            present: number(&value["present"]),
            reserved: 0,
            value: self.hex(&value["value"]),
        }
    }

    fn title(&mut self, value: &Value) -> native::Title {
        native::Title {
            state: number(&value["state"]),
            reserved: 0,
            value: self.hex(&value["value"]),
        }
    }

    fn command(&mut self, value: &Value) -> native::CommandResult {
        native::CommandResult {
            kind: number(&value["kind"]),
            value: number(&value["value"]),
            signal_name: self.optional_text(&value["signal_name"]),
        }
    }

    fn optional_command(&mut self, value: &Value) -> native::OptionalCommand {
        native::OptionalCommand {
            present: number(&value["present"]),
            reserved: 0,
            value: self.command(&value["value"]),
        }
    }

    /// The native record `event` describes, pointing into this arena.
    fn record(&mut self, event: &Value) -> native::Record {
        native::Record {
            tag: number(&event["tag"]),
            reserved: 0,
            generation: number(&event["generation"]),
            data: self.data(event),
        }
    }

    fn data(&mut self, event: &Value) -> native::RecordData {
        match number::<u32>(&event["tag"]) {
            native::RESPONSE => native::RecordData {
                response: self.response(&event["response"]),
            },
            native::INITIAL_METADATA => {
                let value = &event["metadata"];
                native::RecordData {
                    metadata: native::Metadata {
                        title: self.title(&value["title"]),
                        status: available_status(&value["status"]),
                        progress: native::AvailableProgress {
                            available: number(&value["progress"]["available"]),
                            reserved: 0,
                            value: progress(&value["progress"]["value"]),
                        },
                        command_result: self.optional_command(&value["command_result"]),
                    },
                }
            }
            native::TITLE => native::RecordData {
                title: self.title(&event["title"]),
            },
            native::STATUS => native::RecordData {
                status: status(&event["status"]),
            },
            native::NOTIFICATION => {
                let value = &event["notification"];
                native::RecordData {
                    notification: native::Notification {
                        source: number(&value["source"]),
                        episode_present: number(&value["episode_present"]),
                        episode_id: number(&value["episode_id"]),
                        source_id: self.optional_text(&value["source_id"]),
                        title: self.optional_text(&value["title"]),
                        body: self.optional_text(&value["body"]),
                    },
                }
            }
            native::PROGRESS => native::RecordData {
                progress: progress(&event["progress"]),
            },
            native::GRANTED => {
                let value = &event["granted"];
                native::RecordData {
                    granted: native::Granted {
                        period: number(&value["period"]),
                        restoration_id: number(&value["restoration_id"]),
                        geometry: geometry(&value["geometry"]),
                        reason: number(&value["reason"]),
                        reserved: 0,
                    },
                }
            }
            native::REVOKED => {
                let value = &event["revoked"];
                native::RecordData {
                    revoked: native::Revoked {
                        period: number(&value["period"]),
                        restoration_id: number(&value["restoration_id"]),
                        reason: number(&value["reason"]),
                        reserved: 0,
                    },
                }
            }
            native::RESTORATION_BEGIN => {
                let value = &event["restoration"];
                native::RecordData {
                    restoration: native::Restoration {
                        period: number(&value["period"]),
                        restoration_id: number(&value["restoration_id"]),
                        geometry: geometry(&value["geometry"]),
                    },
                }
            }
            native::DISPLAY => {
                let value = &event["display"];
                native::RecordData {
                    display: native::Display {
                        authority: barrier(&value["authority"]),
                        bytes: self.hex(&value["bytes"]),
                    },
                }
            }
            native::RESTORATION_COMPLETE => native::RecordData {
                barrier: barrier(&event["barrier"]),
            },
            native::FINAL => {
                let value = &event["final"];
                native::RecordData {
                    r#final: native::Final {
                        command_result: self.command(&value["command_result"]),
                        status: available_status(&value["status"]),
                    },
                }
            }
            native::GEOMETRY => {
                let value = &event["geometry"];
                native::RecordData {
                    geometry: native::GeometryEvent {
                        period: number(&value["period"]),
                        geometry: geometry(&value["geometry"]),
                    },
                }
            }
            native::DIAGNOSTIC => native::RecordData {
                diagnostic: self.error(&event["diagnostic"]),
            },
            native::CLIPBOARD => {
                let value = &event["clipboard"];
                native::RecordData {
                    clipboard: native::Clipboard {
                        kind: number(&value["kind"]),
                        reserved: 0,
                        number: number(&value["number"]),
                        size: number(&value["size"]),
                        bytes: self.hex(&value["bytes"]),
                    },
                }
            }
            native::ANNOTATIONS => {
                let value = &event["annotations"];
                native::RecordData {
                    annotations: native::Annotations {
                        color: number(&value["color"]),
                        reserved: 0,
                        name: self.annotation_text(&value["name"]),
                        note: self.annotation_text(&value["note"]),
                    },
                }
            }
            tag => panic!("no record kind has tag {tag}"),
        }
    }

    fn response(&mut self, value: &Value) -> native::Response {
        let tag = number(&value["result_tag"]);
        native::Response {
            request_id: number(&value["request_id"]),
            outcome: number(&value["outcome"]),
            result_tag: tag,
            error: self.error(&value["error"]),
            result: self.result(tag, &value["result"]),
        }
    }

    fn result(&mut self, tag: u32, value: &Value) -> native::ResponseResult {
        match tag {
            native::OPENED => native::ResponseResult {
                opened: native::Opened {
                    connection_id: native::Guid {
                        bytes: unhex(value["connection_id"].as_str().expect("hex"))
                            .try_into()
                            .expect("16 bytes"),
                    },
                    selected: self.tokens(&value["selected"]),
                },
            },
            native::INPUT_ACCEPTED => native::ResponseResult {
                accepted_bytes: number(&value["accepted_bytes"]),
            },
            native::ACQUIRED | native::READY_RESULT => native::ResponseResult {
                authority: authority(value),
            },
            native::VIEWING_RESULT | native::FOCUS_RESULT => {
                native::ResponseResult { flag: flag(value) }
            }
            native::ACKNOWLEDGEMENT | native::ANNOTATIONS_RESULT => native::ResponseResult {
                changed: number(&value["changed"]),
            },
            native::CLIPBOARD_RESULT => native::ResponseResult {
                copy: native::CopyResult {
                    held: number(&value["held"]),
                    reserved: [0; 7],
                    number: number(&value["number"]),
                    size: number(&value["size"]),
                },
            },
            native::LEFT => native::ResponseResult {
                attachment_detached: number(&value["attachment_detached"]),
            },
            native::TERMINATION => native::ResponseResult {
                termination: native::Termination {
                    command_result: self.optional_command(&value["command_result"]),
                    cleanup: number(&value["cleanup"]),
                    reserved: 0,
                },
            },
            native::KNOWN_FINAL => native::ResponseResult {
                known_final: self.command(value),
            },
            // None, Resize accepted and Break sent carry no result.
            _ => native::ResponseResult { changed: 0 },
        }
    }
}
