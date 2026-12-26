//! HST-07 (Host): the host's line decoder against arbitrary bytes, and its
//! bounds one byte either side.
use climon2_plugin_host::{LONGEST_LINE, Lines, Violation};

type Line = Result<String, Violation>;

/// What the framing rules say of `input`, written apart from the decoder:
/// the lines it holds, up to and with the first that breaks a rule.
fn expected(input: &[u8]) -> Vec<Line> {
    let mut lines = Vec::new();
    let mut rest = input;
    loop {
        let end = rest.iter().position(|&byte| byte == b'\n');
        let line = &rest[..end.unwrap_or(rest.len())];
        let control = line.iter().position(|&byte| byte < 0x20);
        let broken = match control {
            Some(at) if at < LONGEST_LINE => Some(Violation::ControlByte),
            _ if line.len() >= LONGEST_LINE => Some(Violation::TooLong),
            _ => None,
        };
        match (broken, end) {
            (Some(violation), _) => lines.push(Err(violation)),
            (None, None) => {}
            (None, Some(_)) => match std::str::from_utf8(line) {
                Ok(text) => {
                    lines.push(Ok(text.to_owned()));
                    rest = &rest[line.len() + 1..];
                    continue;
                }
                Err(_) => lines.push(Err(Violation::NotUtf8)),
            },
        }
        return lines;
    }
}

/// A small generator with a fixed seed (SplitMix64), so every run feeds
/// the decoder the same bytes.
struct Seeded(u64);

impl Seeded {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mixed = (self.0 ^ (self.0 >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        let mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        mixed ^ (mixed >> 31)
    }

    fn below(&mut self, bound: usize) -> usize {
        (self.next() % bound as u64) as usize
    }

    /// One byte: mostly printable, with enough line feeds, control bytes
    /// and bytes that are not ASCII to meet every rule often.
    fn byte(&mut self, feeds: usize) -> u8 {
        match self.below(feeds) {
            0 => b'\n',
            1 => self.below(0x20) as u8,
            2 | 3 => 0x80 + self.below(0x80) as u8,
            4 => "é€😀".as_bytes()[self.below(9)],
            _ => 0x20 + self.below(0x5f) as u8,
        }
    }

    /// An input of up to `longest` bytes with a line feed about every
    /// `feeds` bytes.
    fn input(&mut self, longest: usize, feeds: usize) -> Vec<u8> {
        let length = self.below(longest + 1);
        (0..length).map(|_| self.byte(feeds)).collect()
    }
}

/// The decoder's lines for `input`, handed over in pieces of the sizes
/// `seeded` picks.
fn decoded(input: &[u8], seeded: &mut Seeded) -> Vec<Line> {
    let mut decoder = Lines::default();
    let mut lines = Vec::new();
    let mut rest = input;
    while !rest.is_empty() {
        let (piece, later) = rest.split_at(1 + seeded.below(rest.len().min(4096)));
        lines.extend(decoder.push(piece));
        rest = later;
    }
    lines
}

/// HST-07: one seeded, bounded property test. For arbitrary bytes, cut
/// into arbitrary pieces, the decoder never panics, accepts or rejects
/// every line as the framing rules say, and never reads past a line: what
/// it accepted is the input's own start, and nothing follows a rejection.
#[test]
fn hst_07_the_line_decoder_keeps_the_framing_rules_for_arbitrary_bytes() {
    let mut seeded = Seeded(2391);
    let shapes = [
        (300, 64, 12),
        (30, 4096, 400),
        (12, 200_000, 70_000),
        (6, 200_000, 1_000_000),
    ];
    for (runs, longest, feeds) in shapes {
        for _ in 0..runs {
            let input = seeded.input(longest, feeds);
            let lines = decoded(&input, &mut seeded);
            assert_eq!(lines, expected(&input), "{longest} {feeds}");

            let accepted: Vec<u8> = lines
                .iter()
                .flatten()
                .flat_map(|line| {
                    assert!(line.len() < LONGEST_LINE && !line.contains('\n'));
                    [line.as_bytes(), b"\n"].concat()
                })
                .collect();
            assert!(input.starts_with(&accepted));
            let rejected = lines.iter().position(Result::is_err);
            assert!(rejected.is_none_or(|at| at + 1 == lines.len()));
        }
    }
}

/// The decoder's lines for `pieces`, pushed one after another.
fn pushed(pieces: &[&[u8]]) -> Vec<Line> {
    let mut decoder = Lines::default();
    pieces
        .iter()
        .flat_map(|piece| decoder.push(piece))
        .collect()
}

/// A line may be 65,536 bytes with its line feed, and is rejected at the
/// first byte past that, before its line feed has come.
#[test]
fn the_longest_line_is_65_536_bytes_with_its_line_feed() {
    let longest = "x".repeat(65_535);
    assert_eq!(
        pushed(&[longest.as_bytes(), b"\n", longest.as_bytes(), b"\nab\n"]),
        [Ok(longest.clone()), Ok(longest.clone()), Ok("ab".into())]
    );
    assert_eq!(pushed(&[longest.as_bytes()]), []);
    assert_eq!(
        pushed(&[longest.as_bytes(), b"x"]),
        [Err(Violation::TooLong)]
    );
    assert_eq!(
        pushed(&[b"ab\n", longest.as_bytes(), b"x\n"]),
        [Ok("ab".into()), Err(Violation::TooLong)]
    );
}

/// Every raw byte below 0x20 but the line feed is rejected where it
/// stands, and 0x20 and above are not.
#[test]
fn every_control_byte_but_the_line_feed_is_rejected() {
    for byte in 0..=0xff_u8 {
        let lines = pushed(&[b"a", &[byte], b"b\n"]);
        match byte {
            b'\n' => assert_eq!(lines, [Ok("a".into()), Ok("b".into())]),
            0..0x20 => assert_eq!(lines, [Err(Violation::ControlByte)], "{byte:#x}"),
            0x20..0x80 => assert_eq!(lines, [Ok(format!("a{}b", byte as char))]),
            _ => assert_eq!(lines, [Err(Violation::NotUtf8)], "{byte:#x}"),
        }
    }
}

/// Nothing after a rejected line is read: not the rest of the bytes it
/// came in, and not what comes later.
#[test]
fn nothing_is_read_after_a_rejected_line() {
    let mut decoder = Lines::default();
    assert_eq!(
        decoder.push(b"ok\nbad\rline\nnext\n"),
        [Ok("ok".into()), Err(Violation::ControlByte)]
    );
    assert_eq!(decoder.push(b"more\n"), []);
    assert_eq!(decoder.push(b"\n"), []);

    let mut decoder = Lines::default();
    assert_eq!(decoder.push(b"caf\xc3\nnext\n"), [Err(Violation::NotUtf8)]);
    assert_eq!(decoder.push(b"more\n"), []);
}
