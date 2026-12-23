//! The router's scan: host bytes into tokens, however the host splits its
//! reads.
use super::{
    BEL, BYPASS, Begin, CURSOR, Data, ESC, KEYPAD, Key, PASTE_END, PASTE_START, Pasted,
    REPLY_BYTES, Routed, Router, SEQUENCE_BYTES, Scan, Token,
};
use crate::{mouse, palette, queries::Answer};

impl Router {
    pub(super) fn scan(&mut self, byte: u8, tokens: &mut Vec<Token>) {
        match std::mem::take(&mut self.scan) {
            Scan::Ground => self.ground(byte, tokens),
            Scan::Escape => self.escaped(byte, tokens),
            Scan::Sequence(introducer, body) => self.sequence(introducer, body, byte, tokens),
            Scan::Data(data) => self.data(data, byte, tokens),
        }
    }

    /// A byte of a host reply's string or of a paste.
    fn data(&mut self, data: Data, byte: u8, tokens: &mut Vec<Token>) {
        match data {
            Data::Text(escaped, body) => self.text(escaped, body, byte, tokens),
            Data::Paste(held) => self.pasted(held, byte, tokens),
        }
    }

    fn ground(&mut self, byte: u8, tokens: &mut Vec<Token>) {
        if byte == ESC {
            self.scan = Scan::Escape;
        } else {
            tokens.push(Token::Key(Key::Bytes(vec![byte])));
        }
    }

    /// The byte after a lone Escape: a sequence's introducer, or the next
    /// key after a bare Escape (unless it was released already).
    fn escaped(&mut self, byte: u8, tokens: &mut Vec<Token>) {
        match byte {
            b'[' | b'O' => self.scan = Scan::Sequence(byte, Some(Vec::new())),
            b']' | b'P' | b'_' | b'^' => {
                self.released = false;
                let osc = (byte == b']').then(Vec::new);
                self.scan = Scan::Data(Data::Text(false, osc));
            }
            _ => {
                if !std::mem::take(&mut self.released) {
                    tokens.push(Token::Key(Key::Escape));
                }
                self.ground(byte, tokens);
            }
        }
    }

    /// A control or non-ASCII byte breaks a sequence: its bytes so far are a
    /// key, and the byte is read afresh.
    fn sequence(
        &mut self,
        introducer: u8,
        body: Option<Vec<u8>>,
        byte: u8,
        tokens: &mut Vec<Token>,
    ) {
        if !(0x20..=0x7e).contains(&byte) {
            let released = std::mem::take(&mut self.released);
            tokens.extend(body.map(|body| literal(introducer, &body, released)));
            return self.ground(byte, tokens);
        }
        let ends = introducer == b'O' || (0x40..=0x7e).contains(&byte);
        match body {
            Some(mut body) => {
                body.push(byte);
                self.grown(introducer, body, ends, tokens);
            }
            None => self.skipped(introducer, ends),
        }
    }

    /// An overlong sequence is skipped through its final byte.
    fn skipped(&mut self, introducer: u8, ends: bool) {
        if ends {
            self.released = false;
        } else {
            self.scan = Scan::Sequence(introducer, None);
        }
    }

    /// A sequence one byte longer: complete at its final byte, otherwise
    /// waiting for more unless it is now too long for any key.
    fn grown(&mut self, introducer: u8, body: Vec<u8>, ends: bool, tokens: &mut Vec<Token>) {
        if ends {
            return self.complete(introducer, &body, tokens);
        }
        let kept = (body.len() < SEQUENCE_BYTES).then_some(body);
        self.scan = Scan::Sequence(introducer, kept);
    }

    /// A complete sequence; a key whose Escape was released is only its rest.
    fn complete(&mut self, introducer: u8, body: &[u8], tokens: &mut Vec<Token>) {
        let token = if introducer == b'O' {
            Some(Token::Key(ss3(body[0])))
        } else {
            csi(body, self.kitty)
        };
        if matches!(token, Some(Token::Pasted(_))) {
            self.scan = Scan::Data(Data::Paste(Vec::new()));
        }
        let released = std::mem::take(&mut self.released);
        tokens.extend(token.map(|token| rest(token, released)));
    }

    /// A host reply's string ends at BEL or ST, giving the colour an OSC
    /// colour reply reports; an Escape followed by anything else begins a
    /// new sequence.
    fn text(&mut self, escaped: bool, body: Option<Vec<u8>>, byte: u8, tokens: &mut Vec<Token>) {
        match (escaped, byte) {
            (_, BEL) | (true, b'\\') => {
                let reply = body.as_deref().and_then(palette::reply);
                tokens.extend(reply.map(|reply| Token::Through(Routed::Colour(reply))));
            }
            (true, _) => self.escaped(byte, tokens),
            (false, ESC) => self.scan = Scan::Data(Data::Text(true, body)),
            (false, _) => {
                let body = body.filter(|body| body.len() < REPLY_BYTES);
                let body = body.map(|body| [body, vec![byte]].concat());
                self.scan = Scan::Data(Data::Text(false, body));
            }
        }
    }

    /// Pasted bytes are data until the end marker. Those that may begin it
    /// are held until the bytes after them decide; the rest join this
    /// read's part of the paste.
    fn pasted(&mut self, mut held: Vec<u8>, byte: u8, tokens: &mut Vec<Token>) {
        held.push(byte);
        if held == PASTE_END {
            return joined(tokens, &[], true);
        }
        let at = (0..held.len())
            .find(|&at| PASTE_END.starts_with(&held[at..]))
            .unwrap_or(held.len());
        joined(tokens, &held[..at], false);
        held.drain(..at);
        self.scan = Scan::Data(Data::Paste(held));
    }
}

/// Adds pasted `bytes`, and whether the paste `ends`, to this read's part
/// of the paste under way: the last token, or a new part of a paste that
/// began in an earlier read. Nothing to add adds no part.
fn joined(tokens: &mut Vec<Token>, bytes: &[u8], ends: bool) {
    if bytes.is_empty() && !ends {
        return;
    }
    match tokens.last_mut() {
        Some(Token::Pasted(part)) => {
            part.bytes.extend_from_slice(bytes);
            part.ends = ends;
        }
        _ => tokens.push(Token::Pasted(Pasted {
            begin: Begin::Continued,
            bytes: bytes.to_vec(),
            ends,
        })),
    }
}

/// A complete `ESC [` sequence: a paste's start, a mouse or focus report,
/// an answer, nothing for a sequence that bypasses keys, or a key.
fn csi(body: &[u8], kitty: bool) -> Option<Token> {
    if let Some(report) = report(body) {
        return Some(report);
    }
    if BYPASS.iter().any(|bypasses| bypasses(body)) {
        return None;
    }
    keyed(body, kitty)
}

/// The key `body` is: as a `kitty` host sends it, if it does, or a
/// cursor key, or any other key as its bytes.
fn keyed(body: &[u8], kitty: bool) -> Option<Token> {
    let enhanced = kitty.then(|| super::kitty::key(body)).flatten();
    enhanced.unwrap_or_else(|| Some(Token::Key(legacy(body))))
}

/// A legacy host's key: a cursor key, or any other key as its bytes.
fn legacy(body: &[u8]) -> Key {
    match body {
        [last] if CURSOR.contains(last) => Key::Cursor(*last),
        _ => Key::Bytes([&[ESC, b'['], body].concat()),
    }
}

/// A paste's start, an SGR mouse report, a focus report or an answer to
/// one of the monitor's own queries.
fn report(body: &[u8]) -> Option<Token> {
    match body {
        PASTE_START => Some(Token::Pasted(Pasted {
            begin: Begin::Started,
            bytes: Vec::new(),
            ends: false,
        })),
        b"I" => Some(Token::Through(Routed::Focus(true))),
        b"O" => Some(Token::Through(Routed::Focus(false))),
        _ => mouse::sgr(body)
            .map(Routed::Mouse)
            .or_else(|| answer(body).map(Routed::Answer))
            .map(Token::Through),
    }
}

/// Reads an answer from what lies between `?` and its final byte.
type Reading = fn(&[u8]) -> Option<Answer>;

/// How each answer to the monitor's own queries is read, by its final
/// byte, from what lies between `?` and it.
const ANSWERS: [(u8, Reading); 3] = [
    (b'u', |flags| {
        let digits = flags.iter().all(u8::is_ascii_digit);
        digits.then_some(Answer::Keyboard)
    }),
    (b'c', |_| Some(Answer::Attributes)),
    (b'y', |report| {
        let state = report.strip_prefix(b"1036;")?.strip_suffix(b"$")?;
        Some(Answer::AltSendsEscape(state == b"2"))
    }),
];

/// The answer `body`, after `ESC [`, is: `? <flags> u`, `? 1036 ; <state>
/// $ y` or `? … c`.
fn answer(body: &[u8]) -> Option<Answer> {
    let (last, inner) = body.strip_prefix(b"?")?.split_last()?;
    let (_, read) = ANSWERS.iter().find(|(answered, _)| answered == last)?;
    read(inner)
}

/// A complete `ESC O` key.
fn ss3(last: u8) -> Key {
    if CURSOR.contains(&last) {
        Key::Cursor(last)
    } else if KEYPAD.iter().any(|(key, _)| *key == last) {
        Key::Keypad(last)
    } else {
        Key::Bytes(vec![ESC, b'O', last])
    }
}

/// A broken sequence's bytes, as one key.
fn literal(introducer: u8, body: &[u8], released: bool) -> Token {
    rest(
        Token::Key(Key::Bytes([&[ESC, introducer], body].concat())),
        released,
    )
}

/// `token`, as only its rest when its Escape was released.
fn rest(token: Token, released: bool) -> Token {
    match token {
        Token::Key(key) | Token::Enhanced(key, _) if released => Token::Through(Routed::Rest(key)),
        token => token,
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::*;
    use super::super::{Begin, Key, Routed, Router};

    impl Router {
        /// Everything `reads` mean, read one after another.
        fn reads(&mut self, reads: &[&[u8]]) -> Vec<Routed> {
            reads.iter().flat_map(|read| self.read(read)).collect()
        }
    }

    /// INP-02 (pure input-router supplement): prefixes, actions, keys,
    /// sequences, reports and pastes mean the same however the host splits
    /// its reads, down to one byte per read.
    #[test]
    fn every_split_of_the_reads_routes_identically() {
        let input: &[u8] = b"a\x1d\x1d\x1dx\x07\x1b[A\x1bOB\x1b[1;5C\x1b[3~\x1bOP\x1bOp\x03\
            \x1b[<0;5;5M\x1b[I\x1b[?1;2c\x1b]11;rgb:0/0/0\x07\x1bP1$r0m\x1b\\\
            \x1b[200~\x1dx\x1b[201~\x1b\x1bx\x1dJ\xff\x00";
        let whole = router("Ctrl+]").read(input);
        assert_eq!(
            whole,
            [
                bytes(b"a"),
                sent_on(b"\x1d"),
                EXIT,
                LIST,
                Routed::Key(Key::Cursor(b'A')),
                Routed::Key(Key::Cursor(b'B')),
                bytes(b"\x1b[1;5C"),
                bytes(b"\x1b[3~"),
                bytes(b"\x1bOP"),
                Routed::Key(Key::Keypad(b'p')),
                bytes(b"\x03"),
                mouse(0, 5, 5, false),
                Routed::Focus(true),
                Routed::Answer(crate::queries::Answer::Attributes),
                Routed::Colour(crate::palette::Reply {
                    slot: crate::palette::Slot::Background,
                    rgb: [0, 0, 0],
                }),
                pasted(Begin::Started, b"\x1dx", true),
                ESCAPE,
                ESCAPE,
                bytes(b"x"),
                unbound(0x1d, Key::Bytes(b"J".to_vec())),
                bytes(b"\xff"),
                bytes(b"\x00"),
            ]
        );
        for reads in splits(input) {
            let routed = joined(router("Ctrl+]").reads(&reads));
            assert_eq!(routed, whole, "{reads:?}");
        }
    }

    /// INP-02 (pure input-router supplement): a cursor key split across two
    /// reads, after its Escape or after its introducer, is still one cursor
    /// key, never an Escape.
    #[test]
    fn a_split_cursor_key_is_never_an_escape() {
        let mut router = router("Ctrl+]");
        assert_eq!(router.read(b"\x1b"), []);
        assert_eq!(router.read(b"[B"), [Routed::Key(Key::Cursor(b'B'))]);
        assert_eq!(router.read(b"\x1b["), []);
        assert_eq!(router.read(b"A"), [Routed::Key(Key::Cursor(b'A'))]);
    }

    /// INP-02 (pure input-router supplement): Escape and a key in one read are
    /// Escape, then that key: identical to Alt and that key.
    #[test]
    fn escape_and_a_key_in_one_read_are_escape_then_that_key() {
        assert_eq!(router("Ctrl+]").read(b"\x1bx"), [ESCAPE, bytes(b"x")]);
        assert_eq!(router("Ctrl+]").read(b"\x1b\x1dx"), [ESCAPE, EXIT]);
    }

    /// INP-02 (pure input-router supplement): with no timer, a lone Escape
    /// waits for the byte after it: `[`, `O`, `]`, `P`, `_` or `^` begins a
    /// sequence, and any other byte makes it a bare Escape and then that
    /// key.
    #[test]
    fn a_lone_escape_waits_for_the_next_byte() {
        let mut router = router("Ctrl+]");
        assert_eq!(router.read(b"\x1b"), []);
        assert_eq!(router.read(b"q"), [ESCAPE, bytes(b"q")]);
        for introducer in [&b"]0;t\x07"[..], b"P1$r\x1b\\", b"_G\x07", b"^x\x07"] {
            assert_eq!(router.read(b"\x1b"), []);
            assert_eq!(router.read(introducer), [], "{introducer:?}");
        }
        assert_eq!(router.read(b"\x1b"), []);
        assert_eq!(router.read(b"\x1b"), [ESCAPE]);
        assert_eq!(router.read(b"OA"), [Routed::Key(Key::Cursor(b'A'))]);
    }

    /// TRM-02 (pure input-router supplement): host replies (device
    /// attributes, status, mode and window reports, OSC, DCS and APC
    /// strings), a malformed SGR mouse report and a stray paste end never
    /// reach shortcuts or applications, and never complete or clear a
    /// pending prefix.
    #[test]
    fn replies_reports_and_pastes_are_never_keys() {
        let mut router = router("Ctrl+]");
        let bypassing: &[&[u8]] = &[
            b"\x1b[>1;10;0c",
            b"\x1b[0n",
            b"\x1b[?1;2$y",
            b"\x1b[8;24;80t",
            b"\x1b]10;?\x07",
            b"\x1bP1$r0m\x1b\\",
            b"\x1b_Gi=1;OK\x1b\\",
            b"\x1b[<0;6M",
            b"\x1b[201~",
        ];
        for reply in bypassing {
            assert_eq!(router.read(reply), [], "{reply:?}");
            assert_eq!(router.read(b"\x1d"), []);
            assert_eq!(router.read(reply), [], "{reply:?}");
            assert_eq!(router.read(b"x"), [EXIT], "{reply:?}");
        }
    }

    /// TRM-02 and TRM-07 (pure input-router supplement, #854): the answers
    /// to the monitor's own queries, however the host splits them and
    /// whenever they arrive, are answers, never keys, and leave a pending
    /// prefix pending; a mode report for any other mode is nothing.
    #[test]
    fn the_answers_to_the_monitors_queries_are_answers() {
        use crate::queries::Answer;
        let input: &[u8] = b"\x1b[?1u\x1b[?0u\x1b[?1036;2$y\x1b[?1036;1$y\x1b[?1036;0$y\
            \x1b[?1;2$y\x1b[?62;22c\x1b[?6c";
        let wanted = [
            Routed::Answer(Answer::Keyboard),
            Routed::Answer(Answer::Keyboard),
            Routed::Answer(Answer::AltSendsEscape(true)),
            Routed::Answer(Answer::AltSendsEscape(false)),
            Routed::Answer(Answer::AltSendsEscape(false)),
            Routed::Answer(Answer::Attributes),
            Routed::Answer(Answer::Attributes),
        ];
        for reads in splits(input) {
            let mut router = router("Ctrl+]");
            assert_eq!(router.read(b"\x1d"), []);
            assert_eq!(router.reads(&reads), wanted, "{reads:?}");
            assert_eq!(router.read(b"x"), [EXIT], "{reads:?}");
        }
    }

    /// CHR-09 (pure input-router supplement, #848): an OSC 4, 10 or 11
    /// colour reply, ended by BEL or ST and however the host splits it,
    /// gives its colour, never a key, and leaves a pending prefix pending;
    /// any other string, or one too long, gives nothing.
    #[test]
    fn colour_replies_give_their_colour() {
        use crate::palette::{Reply, Slot};
        let mut router = router("Ctrl+]");
        let bright_black = Routed::Colour(Reply {
            slot: Slot::Index(8),
            rgb: [0x80, 0x80, 0x80],
        });
        assert_eq!(
            router.read(b"\x1b]4;8;rgb:8080/8080/8080\x1b\\"),
            std::slice::from_ref(&bright_black)
        );
        assert_eq!(router.read(b"\x1d\x1b]4;8;rgb:80"), []);
        assert_eq!(router.read(b"80/8080/8080\x07"), [bright_black]);
        assert_eq!(router.read(b"x"), [EXIT]);
        let background = Routed::Colour(Reply {
            slot: Slot::Background,
            rgb: [0, 0, 0],
        });
        assert_eq!(
            router.read(b"\x1b]11;rgb:0/0/0\x07a"),
            [background, bytes(b"a")]
        );
        // A reply of the most bytes the router collects, 64 after `ESC ]`,
        // is read; one byte more is not.
        let zeros = |count| "0".repeat(count);
        let most = format!("\x1b]4;{}8;rgb:ffff/ffff/ffff\x07", zeros(42));
        let white = Routed::Colour(Reply {
            slot: Slot::Index(8),
            rgb: [0xff; 3],
        });
        assert_eq!(router.read(most.as_bytes()), [white]);
        let long = format!("\x1b]4;{}8;rgb:ffff/ffff/ffff\x07", zeros(43));
        for unread in [
            &b"\x1b]10;?\x07"[..],
            b"\x1b]0;4;8;rgb:0/0/0\x07",
            b"\x1bP4;8;rgb:0/0/0\x1b\\",
            b"\x1b_11;rgb:0/0/0\x1b\\",
            b"\x1b]11;rgb:0/0/0\x1b[A",
            long.as_bytes(),
        ] {
            let routed = router.read(unread);
            let coloured = routed
                .iter()
                .any(|routed| matches!(routed, Routed::Colour(_)));
            assert!(!coloured, "{unread:?}");
        }
    }

    /// INP-05 and FOC-01 (pure input-router supplement): SGR mouse reports
    /// and the host's focus reports are reports, never keys: they never
    /// complete or clear a pending prefix.
    #[test]
    fn mouse_and_focus_reports_never_complete_or_clear_a_pending_prefix() {
        let mut router = router("Ctrl+]");
        for (report, routed) in [
            (&b"\x1b[<0;6;7M"[..], mouse(0, 6, 7, false)),
            (b"\x1b[<35;6;7m", mouse(35, 6, 7, true)),
            (b"\x1b[I", Routed::Focus(true)),
            (b"\x1b[O", Routed::Focus(false)),
        ] {
            assert_eq!(router.read(report), std::slice::from_ref(&routed));
            assert_eq!(router.read(b"\x1d"), []);
            assert_eq!(router.read(report), [routed]);
            assert_eq!(router.read(b"x"), [EXIT], "{report:?}");
        }
    }

    /// INP-03 (pure input-router supplement): a paste is data, never keys,
    /// exactly as pasted, nested markers, prefixes, cursor keys and broken
    /// end markers included; only its end marker ends it. It discards a
    /// pending prefix, as [`Begin::Prefixed`], and leaves none pending.
    #[test]
    fn a_paste_discards_a_pending_prefix_and_leaves_none() {
        let mut router = router("Ctrl+]");
        assert_eq!(
            router.read(b"\x1d\x1b[200~x\x1b[201~x"),
            [pasted(Begin::Prefixed(0x1d), b"x", true), bytes(b"x")]
        );
        assert_eq!(
            router.read(b"\x1b[200~\x1d\x1b[201~x"),
            [pasted(Begin::Started, b"\x1d", true), bytes(b"x")]
        );
        assert_eq!(
            router.read(b"\x1b[200~\x1b[200~\x1b[20\x1b]x\x1dx\x1b[A\r\x1b[201~y"),
            [
                pasted(Begin::Started, b"\x1b[200~\x1b[20\x1b]x\x1dx\x1b[A\r", true),
                bytes(b"y")
            ]
        );
        let mut escape = self::router("Ctrl+[");
        assert_eq!(
            escape.read(b"\x1b\x1b[200~\x1b\x1b[201~\x1bx"),
            [pasted(Begin::Prefixed(0x1b), b"\x1b", true), EXIT]
        );
    }

    /// INP-03 (pure input-router supplement): each read brings its own part
    /// of a paste, and bytes that may begin the end marker wait for the
    /// bytes after them, so a part is exact whichever read the marker's
    /// pieces arrive in; a read holding only such bytes brings no part.
    #[test]
    fn each_read_brings_its_part_of_a_paste() {
        let mut router = router("Ctrl+]");
        assert_eq!(
            router.read(b"\x1b[200~ab\x1b[2"),
            [pasted(Begin::Started, b"ab", false)]
        );
        assert_eq!(router.read(b"01"), []);
        assert_eq!(
            router.read(b"~c"),
            [pasted(Begin::Continued, b"", true), bytes(b"c")]
        );
        assert_eq!(
            router.read(b"\x1b[200~"),
            [pasted(Begin::Started, b"", false)]
        );
        assert_eq!(
            router.read(b"\x1b[20x\x1b"),
            [pasted(Begin::Continued, b"\x1b[20x", false)]
        );
        assert_eq!(
            router.read(b"\x1b[201~"),
            [pasted(Begin::Continued, b"\x1b", true)]
        );
    }

    /// INP-03 (pure input-router supplement): pasted bytes, binary and
    /// broken end markers included, are exactly the same whichever way the
    /// host splits its reads, down to one byte per read.
    #[test]
    fn pasted_bytes_are_exact_however_reads_split() {
        let input: &[u8] = b"a\x1d\x1b[200~\x00\xff\x1b[201\x1b[20x\x1dx\x1b\x1b[201~b";
        let whole = router("Ctrl+]").read(input);
        assert_eq!(
            whole,
            [
                bytes(b"a"),
                pasted(
                    Begin::Prefixed(0x1d),
                    b"\x00\xff\x1b[201\x1b[20x\x1dx\x1b",
                    true
                ),
                bytes(b"b")
            ]
        );
        for reads in splits(input) {
            let routed = joined(router("Ctrl+]").reads(&reads));
            assert_eq!(routed, whole, "{reads:?}");
        }
    }

    /// INP-03 (pure input-router supplement): only the whole end marker
    /// ends a paste, the first paste or a later one: pasted text that
    /// begins like the marker without its Escape, or a pasted Escape
    /// straight before the marker, stays pasted.
    #[test]
    fn only_the_whole_end_marker_ends_a_paste() {
        let mut router = router("Ctrl+]");
        let paste = b"\x1b[200~[201~x\x1b\x1b[201~y";
        let routed = [pasted(Begin::Started, b"[201~x\x1b", true), bytes(b"y")];
        assert_eq!(router.read(paste), routed);
        assert_eq!(router.read(paste), routed);
    }

    /// INP-02 (pure input-router supplement): a sequence that a control
    /// byte breaks is its bytes so far, then that control; an Escape
    /// breaking a string starts a new sequence.
    #[test]
    fn a_broken_sequence_is_its_bytes() {
        assert_eq!(
            router("Ctrl+]").read(b"\x1b[1\x03\x1bO\x1dx"),
            [bytes(b"\x1b[1"), bytes(b"\x03"), bytes(b"\x1bO"), EXIT]
        );
        assert_eq!(
            router("Ctrl+]").read(b"\x1b]0;t\x1b[Bq"),
            [Routed::Key(Key::Cursor(b'B')), bytes(b"q")]
        );
    }

    /// INP-02 (pure input-router supplement): a control sequence longer than
    /// any key's is discarded at its final byte, at the limit and one past.
    #[test]
    fn an_overlong_sequence_is_discarded() {
        let at_limit = [&b"\x1b["[..], &[b'1'; 63], b"~"].concat();
        assert_eq!(router("Ctrl+]").read(&at_limit), [bytes(&at_limit)]);
        let past = [&b"\x1b["[..], &[b'1'; 64], b"~x"].concat();
        assert_eq!(router("Ctrl+]").read(&past), typed(b"x"));
    }
}
