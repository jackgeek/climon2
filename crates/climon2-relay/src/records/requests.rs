//! Each Request the hub monitor sends, as the native request the relay
//! submits.
use climon2_core::native::{self, Bytes};
use climon2_link::client::{Arguments, Authority, Flag, Geometry, Request};
use std::{marker::PhantomData, ptr};

/// A request the hub monitor sent, as the native request the relay
/// submits: it points into the hub monitor's request and into the token
/// lists it holds itself, so it lives no longer than either.
pub(crate) struct Submitted<'a> {
    request: native::Request,
    /// The token lists of an Open (required, then optional) or a Kill.
    _tokens: [Vec<Bytes>; 2],
    _borrowed: PhantomData<&'a Request>,
}

impl Submitted<'_> {
    /// The native request, which points into what this holds.
    pub(crate) fn request(&self) -> &native::Request {
        &self.request
    }
}

/// The native request `request` asks for, borrowing its bytes.
pub(crate) fn submitted(request: &Request) -> Submitted<'_> {
    let mut tokens = [Vec::new(), Vec::new()];
    let (tag, args) = arguments(&request.arguments, &mut tokens);
    Submitted {
        request: native::Request {
            tag,
            reserved: 0,
            request_id: request.id,
            args,
        },
        _tokens: tokens,
        _borrowed: PhantomData,
    }
}

/// Builds one request kind's tag and arguments, if `arguments` is of its
/// kind; token lists go into the second argument, which keeps them where
/// the arguments point.
type Builder = fn(&Arguments, &mut [Vec<Bytes>; 2]) -> Option<(u32, native::RequestArgs)>;

/// How each request kind becomes its native request.
const BUILDERS: [Builder; 15] = [
    |arguments, tokens| {
        let Arguments::Open(open) = arguments else {
            return None;
        };
        tokens[0] = open
            .required
            .iter()
            .map(|token| counted(token.as_bytes()))
            .collect();
        tokens[1] = open
            .optional
            .iter()
            .map(|token| counted(token.as_bytes()))
            .collect();
        let open = native::Open {
            mode: open.mode,
            reserved: 0,
            geometry: native_geometry(&open.geometry),
            required: listed(&tokens[0]),
            optional: listed(&tokens[1]),
        };
        Some((native::OPEN, native::RequestArgs { open }))
    },
    |arguments, _| {
        let Arguments::Input(input) = arguments else {
            return None;
        };
        let input = native::Input {
            authority: native_authority(&input.authority),
            bytes: counted(&input.bytes),
        };
        Some((native::INPUT, native::RequestArgs { input }))
    },
    |arguments, _| {
        let Arguments::Resize(resize) = arguments else {
            return None;
        };
        let resize = native::Resize {
            authority: native_authority(&resize.authority),
            geometry: native_geometry(&resize.geometry),
        };
        Some((native::RESIZE, native::RequestArgs { resize }))
    },
    |arguments, _| {
        let Arguments::TakeControl(generation) = arguments else {
            return None;
        };
        let generation = *generation;
        Some((native::ACQUIRE, native::RequestArgs { generation }))
    },
    |arguments, _| {
        let Arguments::Ready(authority) = arguments else {
            return None;
        };
        Some(authorized(native::READY, authority))
    },
    |arguments, _| {
        let Arguments::Viewing(flag) = arguments else {
            return None;
        };
        Some(flagged(native::VIEWING, flag))
    },
    |arguments, _| {
        let Arguments::Acknowledge(authority) = arguments else {
            return None;
        };
        Some(authorized(native::ACKNOWLEDGE, authority))
    },
    |arguments, _| {
        let Arguments::Leave(generation) = arguments else {
            return None;
        };
        let generation = *generation;
        Some((native::LEAVE, native::RequestArgs { generation }))
    },
    |arguments, tokens| {
        let Arguments::Kill(required) = arguments else {
            return None;
        };
        tokens[0] = required
            .iter()
            .map(|token| counted(token.as_bytes()))
            .collect();
        let required = listed(&tokens[0]);
        Some((native::KILL, native::RequestArgs { required }))
    },
    |arguments, _| {
        let Arguments::Focus(flag) = arguments else {
            return None;
        };
        Some(flagged(native::FOCUS, flag))
    },
    |arguments, _| {
        let Arguments::Break(authority) = arguments else {
            return None;
        };
        Some(authorized(native::BREAK, authority))
    },
    |arguments, _| {
        let Arguments::SetAnnotations(set) = arguments else {
            return None;
        };
        let set_annotations = native::SetAnnotations {
            fields: set.fields,
            color: set.color,
            name: counted(&set.name),
            note: counted(&set.note),
        };
        let args = native::RequestArgs { set_annotations };
        Some((native::SET_ANNOTATIONS, args))
    },
    // Pull clipboard (ADR 0023) has no arguments: the member is all zero.
    |arguments, _| {
        let args = native::RequestArgs { generation: 0 };
        matches!(arguments, Arguments::PullClipboard).then_some((native::PULL_CLIPBOARD, args))
    },
    // Yield (ADR 0019) names its generation, as Take control does.
    |arguments, _| {
        let Arguments::Yield(generation) = arguments else {
            return None;
        };
        let generation = *generation;
        Some((native::YIELD, native::RequestArgs { generation }))
    },
    // Retake (ADR 0019): the generation and the control period last held,
    // passed on as the hub monitor gave them. The library and the session
    // daemon judge them.
    |arguments, _| {
        let Arguments::Retake(retake) = arguments else {
            return None;
        };
        let retake = native::Retake {
            generation: retake.generation,
            period: retake.period,
        };
        Some((native::RETAKE, native::RequestArgs { retake }))
    },
];

/// The tag and arguments of `arguments`; token lists go into `tokens`,
/// which keeps them where the arguments point.
fn arguments(arguments: &Arguments, tokens: &mut [Vec<Bytes>; 2]) -> (u32, native::RequestArgs) {
    BUILDERS
        .iter()
        .find_map(|build| build(arguments, tokens))
        .expect("every request kind has its builder")
}

fn authorized(tag: u32, authority: &Authority) -> (u32, native::RequestArgs) {
    let authority = native_authority(authority);
    (tag, native::RequestArgs { authority })
}

fn flagged(tag: u32, flag: &Flag) -> (u32, native::RequestArgs) {
    let flag = native::Flag {
        authority: native_authority(&flag.authority),
        value: flag.value,
        reserved: [0; 7],
    };
    (tag, native::RequestArgs { flag })
}

fn native_authority(authority: &Authority) -> native::Authority {
    native::Authority {
        generation: authority.generation,
        period: authority.period,
        restoration_id: authority.restoration_id,
    }
}

fn native_geometry(geometry: &Geometry) -> native::Geometry {
    native::Geometry {
        cols: geometry.columns,
        rows: geometry.rows,
    }
}

/// Counted bytes as the header requires: empty as a null pointer and zero
/// length.
fn counted(bytes: &[u8]) -> Bytes {
    let data = if bytes.is_empty() {
        ptr::null()
    } else {
        bytes.as_ptr()
    };
    Bytes {
        data,
        length: bytes.len() as u64,
    }
}

/// A token list over `tokens`: none as a null pointer and zero count.
fn listed(tokens: &[Bytes]) -> native::Tokens {
    let data = if tokens.is_empty() {
        ptr::null()
    } else {
        tokens.as_ptr()
    };
    native::Tokens {
        data,
        count: tokens.len() as u64,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use climon2_embed::instance::slice;
    use climon2_link::client::{Open, SetAnnotations};

    fn copied(bytes: Bytes) -> Vec<u8> {
        // SAFETY: the request's bytes outlive the read.
        unsafe { slice(bytes.data, bytes.length) }.to_vec()
    }

    fn tokens(tokens: native::Tokens) -> Vec<Vec<u8>> {
        // SAFETY: as above.
        let tokens = unsafe { slice(tokens.data, tokens.count) };
        tokens.iter().map(|token| copied(*token)).collect()
    }

    fn authority() -> Authority {
        Authority {
            generation: 4,
            period: 5,
            restoration_id: 6,
        }
    }

    fn words(authority: native::Authority) -> [u64; 3] {
        [
            authority.generation,
            authority.period,
            authority.restoration_id,
        ]
    }

    fn request(arguments: Arguments) -> Request {
        Request { id: 9, arguments }
    }

    /// Each request the hub monitor sends becomes the native request with
    /// its tag, its ID and its arguments; empty bytes and token lists are
    /// null.
    #[test]
    fn each_request_becomes_its_native_request() {
        let open = request(Arguments::Open(Open {
            mode: native::MONITOR,
            geometry: Geometry {
                columns: 81,
                rows: 25,
            },
            required: vec!["monitor-v1".into()],
            optional: vec!["status-v1".into(), "focus-v1".into()],
        }));
        let opened = submitted(&open);
        let native = *opened.request();
        assert_eq!(
            (native.tag, native.reserved, native.request_id),
            (native::OPEN, 0, 9)
        );
        // SAFETY (each read below): the tag names the active member.
        let open = unsafe { native.args.open };
        assert_eq!((open.mode, open.reserved), (native::MONITOR, 0));
        assert_eq!((open.geometry.cols, open.geometry.rows), (81, 25));
        assert_eq!(tokens(open.required), [b"monitor-v1".to_vec()]);
        assert_eq!(
            tokens(open.optional),
            [b"status-v1".to_vec(), b"focus-v1".to_vec()]
        );

        let input = request(Arguments::Input(climon2_link::client::Input {
            authority: authority(),
            bytes: b"ls\r".to_vec(),
        }));
        let held = submitted(&input);
        let native = *held.request();
        assert_eq!(native.tag, native::INPUT);
        let input = unsafe { native.args.input };
        assert_eq!(words(input.authority), [4, 5, 6]);
        assert_eq!(copied(input.bytes), b"ls\r");
        let empty = request(Arguments::Input(climon2_link::client::Input {
            authority: authority(),
            bytes: Vec::new(),
        }));
        let held = submitted(&empty);
        let empty = unsafe { held.request().args.input }.bytes;
        assert!(empty.data.is_null() && empty.length == 0);

        let resize = request(Arguments::Resize(climon2_link::client::Resize {
            authority: authority(),
            geometry: Geometry {
                columns: 100,
                rows: 30,
            },
        }));
        let held = submitted(&resize);
        let native = *held.request();
        assert_eq!(native.tag, native::RESIZE);
        let resize = unsafe { native.args.resize };
        assert_eq!(words(resize.authority), [4, 5, 6]);
        assert_eq!((resize.geometry.cols, resize.geometry.rows), (100, 30));

        for (arguments, tag) in [
            (Arguments::TakeControl(12), native::ACQUIRE),
            (Arguments::Leave(13), native::LEAVE),
        ] {
            let asked = request(arguments);
            let held = submitted(&asked);
            let native = *held.request();
            assert_eq!(native.tag, tag);
            let generation = unsafe { native.args.generation };
            assert_eq!(generation, [12, 13][usize::from(tag == native::LEAVE)]);
        }
        for (arguments, tag) in [
            (Arguments::Ready(authority()), native::READY),
            (Arguments::Acknowledge(authority()), native::ACKNOWLEDGE),
            (Arguments::Break(authority()), native::BREAK),
        ] {
            let asked = request(arguments);
            let held = submitted(&asked);
            let native = *held.request();
            assert_eq!(native.tag, tag);
            assert_eq!(words(unsafe { native.args.authority }), [4, 5, 6]);
        }
        for (arguments, tag) in [
            (
                Arguments::Viewing(Flag {
                    authority: authority(),
                    value: 1,
                }),
                native::VIEWING,
            ),
            (
                Arguments::Focus(Flag {
                    authority: authority(),
                    value: 1,
                }),
                native::FOCUS,
            ),
        ] {
            let asked = request(arguments);
            let held = submitted(&asked);
            let native = *held.request();
            assert_eq!(native.tag, tag);
            let flag = unsafe { native.args.flag };
            assert_eq!(words(flag.authority), [4, 5, 6]);
            assert_eq!((flag.value, flag.reserved), (1, [0; 7]));
        }

        let kill = request(Arguments::Kill(vec!["kill-v1".into()]));
        let held = submitted(&kill);
        let native = *held.request();
        assert_eq!(native.tag, native::KILL);
        assert_eq!(
            tokens(unsafe { native.args.required }),
            [b"kill-v1".to_vec()]
        );
        let annotate = request(Arguments::SetAnnotations(SetAnnotations {
            fields: native::ANNOTATION_NAME | native::ANNOTATION_NOTE,
            color: 3,
            name: b"api".to_vec(),
            note: vec![0xff, b'\n'],
        }));
        let held = submitted(&annotate);
        let native = *held.request();
        assert_eq!(
            (native.tag, native.request_id),
            (native::SET_ANNOTATIONS, 9)
        );
        let set = unsafe { native.args.set_annotations };
        assert_eq!((set.fields, set.color), (5, 3));
        assert_eq!(copied(set.name), b"api");
        assert_eq!(copied(set.note), [0xff, b'\n']);
        let clear = request(Arguments::SetAnnotations(SetAnnotations {
            fields: native::ANNOTATION_NAME,
            color: 0,
            name: Vec::new(),
            note: Vec::new(),
        }));
        let held = submitted(&clear);
        let set = unsafe { held.request().args.set_annotations };
        assert!(set.name.data.is_null() && set.name.length == 0);
        assert!(set.note.data.is_null() && set.note.length == 0);

        // ADR 0023: Pull clipboard has no arguments, and names no
        // generation: the library sends it to whatever role is open.
        let pull = request(Arguments::PullClipboard);
        let held = submitted(&pull);
        let native = *held.request();
        assert_eq!((native.tag, native.request_id), (native::PULL_CLIPBOARD, 9));
        assert_eq!(unsafe { native.args.generation }, 0);

        // ADR 0019: Yield names its generation; Retake its generation and
        // the control period last held.
        let yielding = request(Arguments::Yield(14));
        let held = submitted(&yielding);
        let native = *held.request();
        assert_eq!((native.tag, native.request_id), (native::YIELD, 9));
        assert_eq!(unsafe { native.args.generation }, 14);
        let retake = request(Arguments::Retake(climon2_link::client::Retake {
            generation: 15,
            period: 16,
        }));
        let held = submitted(&retake);
        let native = *held.request();
        assert_eq!((native.tag, native.request_id), (native::RETAKE, 9));
        let retake = unsafe { native.args.retake };
        assert_eq!((retake.generation, retake.period), (15, 16));

        let bare = request(Arguments::Kill(Vec::new()));
        let held = submitted(&bare);
        let required = unsafe { held.request().args.required };
        assert!(required.data.is_null() && required.count == 0);
    }
}
