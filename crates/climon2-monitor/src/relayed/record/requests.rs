//! Each request a session's client submits, as the Request that carries
//! it across the link.
use climon2_core::{
    native,
    wire::{Change, Color, Name, Note},
};
use climon2_link::client::{
    Arguments, Authority, Flag, Geometry, Input, Request, Resize, Retake, SetAnnotations,
};

/// The request a session's client submits, as the Request that carries it
/// across the link: input and a paste's part as input, and taking control
/// in `generation`, the stream's, as Yield and Retake do (ADR 0019,
/// #1312).
pub(crate) fn request(
    id: u64,
    request: &climon2_embed::request::Request,
    generation: u64,
) -> Request {
    use climon2_embed::request::{Paste, Request as Asked};
    let arguments = match request {
        Asked::Retake(period) => Arguments::Retake(Retake {
            generation,
            period: *period,
        }),
        Asked::Input(held, bytes)
        | Asked::Pointer(held, bytes)
        | Asked::Paste(held, Paste { bytes, .. }) => Arguments::Input(Input {
            authority: authority(held),
            bytes: bytes.clone(),
        }),
        Asked::Annotate(change) => Arguments::SetAnnotations(set_annotations(change)),
        other => valueless(other, generation),
    };
    Request { id, arguments }
}

/// A request that carries nothing of its own but the stream's
/// `generation`, or nothing at all; any other carries its authority.
fn valueless(request: &climon2_embed::request::Request, generation: u64) -> Arguments {
    use climon2_embed::request::Request as Asked;
    match request {
        Asked::Acquire => Arguments::TakeControl(generation),
        Asked::Yield => Arguments::Yield(generation),
        Asked::PullClipboard => Arguments::PullClipboard,
        held => authorized(held),
    }
}

/// Set annotations (#862): the fields `change` names, its colour's native
/// number, and its name and note as bytes; a field cleared or not named
/// travels as zero or empty.
fn set_annotations(change: &Change) -> SetAnnotations {
    let named = |bit: u32, named: bool| if named { bit } else { 0 };
    let fields = named(native::ANNOTATION_NAME, change.name().is_some())
        | named(native::ANNOTATION_COLOR, change.color().is_some())
        | named(native::ANNOTATION_NOTE, change.note().is_some());
    let bytes = |text: Option<&str>| text.unwrap_or_default().as_bytes().to_vec();
    SetAnnotations {
        fields,
        color: change
            .color()
            .flatten()
            .map_or(native::COLOR_NONE, Color::number),
        name: bytes(change.name().flatten().map(Name::as_str)),
        note: bytes(change.note().flatten().map(Note::as_str)),
    }
}

/// A request that carries its authority, alone, with a flag or with a
/// size.
fn authorized(request: &climon2_embed::request::Request) -> Arguments {
    use climon2_embed::request::Request as Asked;
    match request {
        Asked::Focus(..) | Asked::Viewing(..) => flagged(request),
        Asked::Resize(..) => resized(request),
        Asked::Ready(held) => Arguments::Ready(authority(held)),
        key => pressed(key),
    }
}

/// What a key of the user's asks of the session with no byte of its own,
/// Acknowledge or Break: its authority alone.
fn pressed(request: &climon2_embed::request::Request) -> Arguments {
    use climon2_embed::request::Request as Asked;
    match request {
        Asked::Acknowledge(held) => Arguments::Acknowledge(authority(held)),
        Asked::Break(held) => Arguments::Break(authority(held)),
        other => unreachable!("{other:?} carries more than its authority"),
    }
}

/// Focus or Set viewing, under its authority, with its value as 1 or 0.
fn flagged(request: &climon2_embed::request::Request) -> Arguments {
    use climon2_embed::request::Request as Asked;
    match request {
        Asked::Focus(held, focused) => Arguments::Focus(flag(held, *focused)),
        Asked::Viewing(held, viewing) => Arguments::Viewing(flag(held, *viewing)),
        other => unreachable!("{other:?} carries no flag"),
    }
}

/// A Resize, under its authority.
fn resized(request: &climon2_embed::request::Request) -> Arguments {
    let climon2_embed::request::Request::Resize(held, size) = request else {
        unreachable!("{request:?} carries no size");
    };
    Arguments::Resize(Resize {
        authority: authority(held),
        geometry: Geometry {
            columns: size.cols.into(),
            rows: size.rows.into(),
        },
    })
}

fn authority(held: &climon2_embed::request::Authority) -> Authority {
    Authority {
        generation: held.generation,
        period: held.period,
        restoration_id: held.restoration,
    }
}

fn flag(held: &climon2_embed::request::Authority, value: bool) -> Flag {
    Flag {
        authority: authority(held),
        value: u8::from(value),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use climon2_core::protocol::TerminalSize;
    use climon2_embed::request::{Authority as Held, Paste, Request as Asked};

    fn held() -> Held {
        Held {
            generation: 4,
            period: 5,
            restoration: 6,
        }
    }

    fn link_held() -> Authority {
        Authority {
            generation: 4,
            period: 5,
            restoration_id: 6,
        }
    }

    /// Each request a session's client submits crosses as the Request that
    /// carries it: input and a paste's part as input of its bytes, a flag as
    /// 1 or 0, and taking control in the stream's own generation.
    #[test]
    fn each_request_crosses_as_its_record() {
        let paste = Paste {
            bracketed: true,
            starts: true,
            bytes: b"pasted".to_vec(),
            ends: false,
        };
        let size = TerminalSize { cols: 81, rows: 25 };
        let cases = [
            (Asked::Acquire, Arguments::TakeControl(3)),
            (Asked::PullClipboard, Arguments::PullClipboard),
            (Asked::Ready(held()), Arguments::Ready(link_held())),
            (
                Asked::Acknowledge(held()),
                Arguments::Acknowledge(link_held()),
            ),
            (Asked::Break(held()), Arguments::Break(link_held())),
            (
                Asked::Resize(held(), size),
                Arguments::Resize(Resize {
                    authority: link_held(),
                    geometry: Geometry {
                        columns: 81,
                        rows: 25,
                    },
                }),
            ),
            (
                Asked::Input(held(), b"ls\r".to_vec()),
                Arguments::Input(Input {
                    authority: link_held(),
                    bytes: b"ls\r".to_vec(),
                }),
            ),
            (
                Asked::Pointer(held(), b"report".to_vec()),
                Arguments::Input(Input {
                    authority: link_held(),
                    bytes: b"report".to_vec(),
                }),
            ),
            (
                Asked::Paste(held(), paste),
                Arguments::Input(Input {
                    authority: link_held(),
                    bytes: b"pasted".to_vec(),
                }),
            ),
            (
                Asked::Focus(held(), true),
                Arguments::Focus(Flag {
                    authority: link_held(),
                    value: 1,
                }),
            ),
            (
                Asked::Viewing(held(), false),
                Arguments::Viewing(Flag {
                    authority: link_held(),
                    value: 0,
                }),
            ),
        ];
        for (asked, arguments) in cases {
            let crossed = Request { id: 9, arguments };
            assert_eq!(request(9, &asked, 3), crossed);
        }
    }

    /// ADR 0019 (#1312): Yield crosses naming the stream's generation, and
    /// Retake that generation and the control period last held.
    #[test]
    fn yield_and_retake_cross_in_the_streams_generation() {
        let crossed = |arguments| Request { id: 9, arguments };
        assert_eq!(request(9, &Asked::Yield, 3), crossed(Arguments::Yield(3)));
        let retake = Arguments::Retake(Retake {
            generation: 3,
            period: 4,
        });
        assert_eq!(request(9, &Asked::Retake(4), 3), crossed(retake));
    }

    /// STR-08 (pure supplement; #862): Set annotations crosses as its record
    /// with the fields its change names, the colour's native number, a set
    /// text as its bytes, and a field cleared or not named as zero or
    /// empty, as the Request page's example lays out.
    #[test]
    fn set_annotations_crosses_as_its_record() {
        let name = Name::new("api".to_owned());
        let note = Note::new("a\nb".to_owned());
        let set = Change::new(Some(name), Some(Some(Color::Cyan)), Some(note)).unwrap();
        let cleared = Change::new(Some(None), Some(None), None).unwrap();
        let cases = [
            (
                set,
                SetAnnotations {
                    fields: 7,
                    color: native::COLOR_CYAN,
                    name: b"api".to_vec(),
                    note: b"a\nb".to_vec(),
                },
            ),
            (
                cleared,
                SetAnnotations {
                    fields: 3,
                    color: 0,
                    name: Vec::new(),
                    note: Vec::new(),
                },
            ),
        ];
        for (change, set) in cases {
            let arguments = Arguments::SetAnnotations(set);
            let asked = Asked::Annotate(change);
            let crossed = Request { id: 12, arguments };
            assert_eq!(request(12, &asked, 3), crossed);
        }
    }
}
