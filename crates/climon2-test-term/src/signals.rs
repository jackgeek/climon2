//! Host-bound signals the emulated host acts on: OSC 7501 program-status
//! reports, OSC 2 titles, the title stack's push and pop, and the bell, found
//! by the host's own parser (vte) in the order it acts on them.

use alacritty_terminal::vte::{Params, Parser, Perform};
use std::{fmt, iter, mem};

const BEL: u8 = 0x07;
const CAN: u8 = 0x18;
const SUB: u8 = 0x1a;
const ESC: u8 = 0x1b;
const PROGRAM_STATUS: &[u8] = b"7501";
const TITLE: &[u8] = b"2";
const PUSH_TITLE: u16 = 22;
const POP_TITLE: u16 = 23;

/// Makes a signal of its exact bytes: one of [`HostSignal`]'s byte variants.
type Signal = fn(Vec<u8>) -> HostSignal;

/// One host-bound signal, recorded in the order the host's parser acted on it.
#[derive(Clone, PartialEq, Eq)]
pub enum HostSignal {
    /// An OSC 7501 program-status report, recorded where the parser ended its
    /// OSC string. Its exact bytes run from the ESC that began it through the
    /// terminator the host parsed: BEL, CAN, SUB, or an ESC whose escape
    /// sequence ends in `\` (ST). Bytes the host executed or ignored inside
    /// those escape sequences are kept; when another escape sequence
    /// interrupted the report, it has no terminator.
    Osc7501(Vec<u8>),
    /// An OSC 2 title (`OSC 2 ; title`), with exact bytes as for
    /// [`HostSignal::Osc7501`]. OSC 0, which also sets the icon name, is not
    /// recorded.
    Title(Vec<u8>),
    /// A push onto the host's title stack: a CSI sequence with final byte `t`,
    /// no intermediate or private-marker byte, and first parameter 22, such as
    /// `CSI 22 ; 0 t`. Its exact bytes run from the ESC that began it through
    /// the final byte, with any bytes the host executed or ignored inside it;
    /// a BEL rung inside it is recorded before it.
    TitlePush(Vec<u8>),
    /// A pop from the host's title stack: as [`HostSignal::TitlePush`] with
    /// first parameter 23, such as `CSI 23 ; 0 t`.
    TitlePop(Vec<u8>),
    /// A BEL the host executed, ringing its bell. A BEL that ends an OSC
    /// string, or sits inside a DCS, SOS, PM or APC string, is not one.
    Bell,
}

impl fmt::Debug for HostSignal {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (name, bytes) = match self {
            Self::Osc7501(bytes) => ("Osc7501", bytes),
            Self::Title(bytes) => ("Title", bytes),
            Self::TitlePush(bytes) => ("TitlePush", bytes),
            Self::TitlePop(bytes) => ("TitlePop", bytes),
            Self::Bell => return formatter.write_str("Bell"),
        };
        write!(formatter, "{name}(b\"{}\")", bytes.escape_ascii())
    }
}

/// Feeds the host's parser so each signal keeps its exact bytes and its place
/// in the stream however the host's reads split it. The parser rings the bell,
/// ends an OSC string or changes a signal's bytes only at BEL, CAN, SUB or ESC,
/// or at a byte in its Escape state or a CSI sequence, so those bytes go one
/// at a time and the runs between them go in one call.
#[derive(Default)]
pub(crate) struct Signals {
    parser: Parser,
    place: Place,
    recorded: Vec<HostSignal>,
}

impl Signals {
    pub(crate) fn push(&mut self, bytes: &[u8]) {
        let mut rest = bytes;
        while !rest.is_empty() {
            let (run, later) = rest.split_at(self.place.run(rest));
            let mut acts = Acts::default();
            self.parser.advance(&mut acts, run);
            self.place = mem::take(&mut self.place).after(run, acts, &mut self.recorded);
            rest = later;
        }
    }

    pub(crate) fn recorded(&self) -> &[HostSignal] {
        &self.recorded
    }

    /// The text of the last OSC 2 title, whatever the title stack did since.
    pub(crate) fn last_title(&self) -> Option<String> {
        self.recorded.iter().rev().find_map(|signal| match signal {
            HostSignal::Title(bytes) => {
                let text = bytes.strip_prefix(b"\x1b]2;")?;
                let text = text
                    .strip_suffix(b"\x07")
                    .or_else(|| text.strip_suffix(b"\x1b\\"))?;
                Some(String::from_utf8_lossy(text).into_owned())
            }
            _ => None,
        })
    }
}

/// What the parser did with one run.
#[derive(Default)]
struct Acts {
    /// It executed BEL.
    bell: bool,
    /// Whether it ended an OSC string, and which.
    osc: OscEnd,
    /// The title-stack signal of the CSI sequence it dispatched, if any.
    csi: Option<Signal>,
}

/// Whether the parser ended an OSC string in a run, and which.
#[derive(Default)]
enum OscEnd {
    #[default]
    NotEnded,
    /// An OSC string that is not recorded.
    Other,
    /// An OSC string recorded as this signal.
    Recorded(Signal),
}

impl Perform for Acts {
    fn execute(&mut self, byte: u8) {
        self.bell |= byte == BEL;
    }

    fn osc_dispatch(&mut self, params: &[&[u8]], _bell_terminated: bool) {
        self.osc = match params.first() {
            Some(&PROGRAM_STATUS) => OscEnd::Recorded(HostSignal::Osc7501),
            Some(&TITLE) => OscEnd::Recorded(HostSignal::Title),
            _ => OscEnd::Other,
        };
    }

    fn csi_dispatch(&mut self, params: &Params, intermediates: &[u8], ignore: bool, action: char) {
        if action == 't' && intermediates.is_empty() && !ignore {
            self.csi = title_stack(params);
        }
    }
}

/// The title-stack signal of a `CSI … t` sequence with `params`, as the host
/// acts on it: by its first parameter alone.
fn title_stack(params: &Params) -> Option<Signal> {
    match params.iter().next()? {
        [PUSH_TITLE, ..] => Some(HostSignal::TitlePush),
        [POP_TITLE, ..] => Some(HostSignal::TitlePop),
        _ => None,
    }
}

/// Where the parser is, as far as a signal's bytes depend on it. vte 0.15
/// enters its Escape state at every ESC, from any state, and stays there
/// through C0 controls other than CAN and SUB, ESC, DEL and bytes 0x80-0xFF.
/// Only `]` in that state begins an OSC string, and only BEL, CAN, SUB or ESC
/// ends one. Only `[` there begins a CSI sequence, which a final byte
/// (0x40-0x7E), CAN, SUB or ESC ends.
#[derive(Default)]
enum Place {
    /// Neither in the Escape state nor in an OSC string.
    #[default]
    Other,
    /// In the Escape state, with its bytes from the ESC that entered it.
    Escape {
        bytes: Vec<u8>,
        ended: Option<Ended>,
    },
    /// In an OSC string, with its bytes from the ESC that began it.
    Osc(Vec<u8>),
    /// In a CSI sequence, with its bytes from the ESC that began it.
    Csi(Vec<u8>),
}

/// An OSC string the parser ended at the ESC that entered its Escape state,
/// to be recorded: that escape sequence decides whether the ESC begins its ST.
struct Ended {
    signal: Signal,
    report: Vec<u8>,
    /// Bells rung since, which the parser acted on after the report.
    bells: usize,
}

impl Place {
    /// The length of the next run to parse from `bytes`, which is not empty.
    fn run(&self, bytes: &[u8]) -> usize {
        if matches!(self, Self::Escape { .. } | Self::Csi(_)) {
            return 1;
        }
        bytes
            .iter()
            .position(|&byte| matches!(byte, BEL | CAN | SUB | ESC))
            .map_or(bytes.len(), |special| special.max(1))
    }

    /// Where the parser is after `run`, which did `acts`; records the signals
    /// it completed.
    fn after(self, run: &[u8], acts: Acts, recorded: &mut Vec<HostSignal>) -> Self {
        match self {
            Self::Other => {
                if acts.bell {
                    recorded.push(HostSignal::Bell);
                }
                Self::at(run[0])
            }
            Self::Osc(bytes) => Self::osc(bytes, run, acts.osc, recorded),
            Self::Escape { bytes, ended } => {
                Self::escape(bytes, ended, run[0], acts.bell, recorded)
            }
            Self::Csi(bytes) => Self::csi(bytes, run[0], acts, recorded),
        }
    }

    /// In an OSC string with `bytes` so far, after `run`, in which the parser
    /// ended it or not (`end`).
    fn osc(mut bytes: Vec<u8>, run: &[u8], end: OscEnd, recorded: &mut Vec<HostSignal>) -> Self {
        bytes.extend_from_slice(run);
        match end {
            OscEnd::NotEnded => Self::Osc(bytes),
            OscEnd::Other => Self::at(run[0]),
            OscEnd::Recorded(signal) if run[0] == ESC => {
                bytes.pop();
                Self::Escape {
                    bytes: vec![ESC],
                    ended: Some(Ended {
                        signal,
                        report: bytes,
                        bells: 0,
                    }),
                }
            }
            OscEnd::Recorded(signal) => {
                recorded.push(signal(bytes));
                Self::Other
            }
        }
    }

    /// In a CSI sequence with `bytes` so far, after `byte`, on which the
    /// parser did `acts`.
    fn csi(mut bytes: Vec<u8>, byte: u8, acts: Acts, recorded: &mut Vec<HostSignal>) -> Self {
        bytes.push(byte);
        if acts.bell {
            recorded.push(HostSignal::Bell);
        }
        match byte {
            ESC => Self::at(ESC),
            CAN | SUB | 0x40..=0x7e => {
                recorded.extend(acts.csi.map(|signal| signal(bytes)));
                Self::Other
            }
            _ => Self::Csi(bytes),
        }
    }

    /// In the Escape state with `bytes` so far, after `byte`, which rang the
    /// bell if `bell`.
    fn escape(
        mut bytes: Vec<u8>,
        mut ended: Option<Ended>,
        byte: u8,
        bell: bool,
        recorded: &mut Vec<HostSignal>,
    ) -> Self {
        bytes.push(byte);
        if bell {
            match &mut ended {
                Some(ended) => ended.bells += 1,
                None => recorded.push(HostSignal::Bell),
            }
        }
        if !matches!(byte, CAN | SUB | 0x20..=0x7e) {
            return Self::Escape { bytes, ended };
        }
        if let Some(Ended {
            signal,
            mut report,
            bells,
        }) = ended
        {
            if byte == b'\\' {
                report.extend_from_slice(&bytes);
            }
            recorded.push(signal(report));
            recorded.extend(iter::repeat_n(HostSignal::Bell, bells));
        }
        match byte {
            b']' => Self::Osc(bytes),
            b'[' => Self::Csi(bytes),
            _ => Self::Other,
        }
    }

    /// Where `byte` leaves the parser when it is outside the Escape state and
    /// ends no report: in the Escape state after ESC, elsewhere otherwise.
    fn at(byte: u8) -> Self {
        if byte == ESC {
            Self::Escape {
                bytes: vec![ESC],
                ended: None,
            }
        } else {
            Self::Other
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{HostSignal, Signals};

    fn report(bytes: &[u8]) -> HostSignal {
        HostSignal::Osc7501(bytes.to_vec())
    }

    fn title(bytes: &[u8]) -> HostSignal {
        HostSignal::Title(bytes.to_vec())
    }

    fn push(bytes: &[u8]) -> HostSignal {
        HostSignal::TitlePush(bytes.to_vec())
    }

    fn pop(bytes: &[u8]) -> HostSignal {
        HostSignal::TitlePop(bytes.to_vec())
    }

    /// Streams and the signals vte 0.15's transition table gives for them,
    /// written out by hand: every ESC enters its Escape state, which executes C0
    /// controls other than CAN and SUB, ignores ESC, DEL and 0x80-0xFF, and is
    /// left by any other byte; only `]` there begins an OSC string, which only
    /// BEL, CAN, SUB or ESC ends.
    fn cases() -> Vec<(&'static [u8], Vec<HostSignal>)> {
        vec![
            // A bell rung inside the escape sequence that begins a report.
            (
                b"\x1b\x07]7501;state=working\x07",
                vec![HostSignal::Bell, report(b"\x1b\x07]7501;state=working\x07")],
            ),
            // Bytes the Escape state executes or ignores, before `]` and inside ST.
            (
                b"\x1b\x00\x7f\x80\xff\x1b]7501;state=clear\x1b\x00\x7f\x9c\x1b\\",
                vec![report(
                    b"\x1b\x00\x7f\x80\xff\x1b]7501;state=clear\x1b\x00\x7f\x9c\x1b\\",
                )],
            ),
            // The parser ends a report at ESC, before ringing a bell inside its ST
            // or inside the escape sequence that interrupts it.
            (
                b"\x1b]7501;state=idle\x1b\x07\\",
                vec![report(b"\x1b]7501;state=idle\x1b\x07\\"), HostSignal::Bell],
            ),
            (
                b"\x1b]7501;state=idle\x1b\x07[0m",
                vec![report(b"\x1b]7501;state=idle"), HostSignal::Bell],
            ),
            // CAN cancels the escape sequence, so `]` is printed and BEL rings.
            (
                b"\x1b]7501;state=idle\x1b\x18]7501;state=clear\x07",
                vec![report(b"\x1b]7501;state=idle"), HostSignal::Bell],
            ),
            // An intermediate byte turns `]` into the final byte of another escape.
            (b"\x1b ]7501;state=clear\x07", vec![HostSignal::Bell]),
            // A C1 OSC byte is executed, not an OSC string.
            (b"\x9d7501;state=clear\x07", vec![HostSignal::Bell]),
            // CAN and SUB end a report; a C0 control inside it keeps its bytes.
            (
                b"\x1b]7501;state=working\x18\x1b]75\x0001;state=clear\x1a",
                vec![
                    report(b"\x1b]7501;state=working\x18"),
                    report(b"\x1b]75\x0001;state=clear\x1a"),
                ],
            ),
            // A report interrupted by another keeps no terminator.
            (
                b"\x1b]7501;state=working\x1b]7501;state=clear\x1b\\",
                vec![
                    report(b"\x1b]7501;state=working"),
                    report(b"\x1b]7501;state=clear\x1b\\"),
                ],
            ),
            // BEL ends other OSC strings and sits inside DCS, SOS, PM and APC
            // strings without ringing.
            (
                b"\x1b]75010;x\x07\x1b]750;x\x1b\\\x1b]0;t\x07\x1bP1$r\x07\x1b\\\
                  \x1bXs\x07\x1b\\\x1b^p\x07\x1b\\\x1b_a\x07\x1b\\",
                vec![],
            ),
            // OSC 2 titles keep their exact bytes, as reports do; OSC 0 and
            // other numbers are not titles.
            (
                b"\x1b]2;climon2\x07\x1b]2;a;b\x1b\\\x1b]2\x18\x1b]0;t\x07\x1b]20;t\x07",
                vec![
                    title(b"\x1b]2;climon2\x07"),
                    title(b"\x1b]2;a;b\x1b\\"),
                    title(b"\x1b]2\x18"),
                ],
            ),
            // A title interrupted by an escape sequence that rings a bell.
            (
                b"\x1b]2;t\x1b\x07[0m",
                vec![title(b"\x1b]2;t"), HostSignal::Bell],
            ),
            // The title stack's push and pop, by their first parameter alone.
            (
                b"\x1b[22;0t\x1b[23;0t\x1b[22t\x1b[23;2t\x1b[22:1;0t",
                vec![
                    push(b"\x1b[22;0t"),
                    pop(b"\x1b[23;0t"),
                    push(b"\x1b[22t"),
                    pop(b"\x1b[23;2t"),
                    push(b"\x1b[22:1;0t"),
                ],
            ),
            // Bytes executed or ignored inside the sequence are kept; a bell
            // rung inside it is acted on first.
            (
                b"\x1b[2\x07\x7f2;\x800\x00t",
                vec![HostSignal::Bell, push(b"\x1b[2\x07\x7f2;\x800\x00t")],
            ),
            // A title interrupted by a push; a push interrupted by a pop.
            (
                b"\x1b]2;t\x1b[22;0t\x1b[22\x1b[23;0t",
                vec![title(b"\x1b]2;t"), push(b"\x1b[22;0t"), pop(b"\x1b[23;0t")],
            ),
            // CAN and SUB cancel the sequence, so what follows is printed; a
            // later title still counts.
            (
                b"\x1b[22\x18;0t\x1b[23\x1a;0t\x1b[22\x1b]2;t\x07",
                vec![title(b"\x1b]2;t\x07")],
            ),
            // Not the title stack: a private marker, an intermediate, another
            // final byte or first parameter, or more parameters than the
            // parser keeps.
            (
                b"\x1b[?22;0t\x1b[22 t\x1b[22;0m\x1b[t\x1b[0;22t\x1b[24;0t\
                  \x1b[22;0;0;0;0;0;0;0;0;0;0;0;0;0;0;0;0;0;0;0;0;0;0;0;0;0;0;0;0;0;0;0;0t",
                vec![],
            ),
        ]
    }

    fn signals(reads: &[&[u8]]) -> Vec<HostSignal> {
        let mut signals = Signals::default();
        for read in reads {
            signals.push(read);
        }
        signals.recorded().to_vec()
    }

    /// #79 (Terminal oracle): each stream gives the signals the host's parser
    /// acts on, in that order and with exact bytes, however reads split it:
    /// at any one point, or between every byte.
    #[test]
    fn signals_follow_the_host_parser_at_every_read_split() {
        for (stream, expected) in cases() {
            let name = stream.escape_ascii();
            let bytes: Vec<&[u8]> = stream.chunks(1).collect();
            assert_eq!(signals(&bytes), expected, "{name} byte by byte");
            for split in 0..=stream.len() {
                let (first, second) = stream.split_at(split);
                assert_eq!(
                    signals(&[first, second]),
                    expected,
                    "{name} split at {split}"
                );
            }
        }
    }
}
