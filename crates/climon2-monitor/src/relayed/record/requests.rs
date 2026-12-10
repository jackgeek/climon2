//! Each request a session's client submits, as the Request that carries
//! it across the link.
use climon2_link::client::{Arguments, Authority, Flag, Geometry, Input, Request, Resize};

/// The request a session's client submits, as the Request that carries it
/// across the link: input and a paste's part as input, and taking control
/// in `generation`, the stream's.
pub(crate) fn request(
    id: u64,
    request: &climon2_embed::request::Request,
    generation: u64,
) -> Request {
    use climon2_embed::request::{Paste, Request as Asked};
    let arguments = match request {
        Asked::Acquire => Arguments::TakeControl(generation),
        Asked::Input(held, bytes) | Asked::Paste(held, Paste { bytes, .. }) => {
            Arguments::Input(Input {
                authority: authority(held),
                bytes: bytes.clone(),
            })
        }
        held => authorized(held),
    };
    Request { id, arguments }
}

/// A request that carries its authority, alone, with a flag or with a
/// size.
fn authorized(request: &climon2_embed::request::Request) -> Arguments {
    use climon2_embed::request::Request as Asked;
    match request {
        Asked::Ready(held) => Arguments::Ready(authority(held)),
        Asked::Acknowledge(held) => Arguments::Acknowledge(authority(held)),
        Asked::Focus(..) | Asked::Viewing(..) => flagged(request),
        resized => self::resized(resized),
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
            (Asked::Ready(held()), Arguments::Ready(link_held())),
            (
                Asked::Acknowledge(held()),
                Arguments::Acknowledge(link_held()),
            ),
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
            assert_eq!(request(9, &asked, 3), Request { id: 9, arguments });
        }
    }
}
