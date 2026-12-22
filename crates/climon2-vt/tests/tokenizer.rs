use alacritty_terminal::vte::{Params, Parser, Perform};
use climon2_vt::token::{Kind, MAX_BODY, Token, Tokenizer, clipboard_body};

/// The largest copy the clipboard tests' tokenizer holds whole, and the
/// longest OSC 52 body that carries one: its 87,384 base64 characters with
/// the usual body's room for `52;` and the selection.
const COPY: usize = 65_536;
const CLIPBOARD_BODY: usize = MAX_BODY + 87_384;

/// The session daemon's tokenizer, holding a copy of up to [`COPY`] bytes.
fn held() -> Tokenizer {
    Tokenizer::clipboard(COPY)
}

fn tokens(reads: &[&[u8]]) -> Vec<(Kind, Vec<u8>)> {
    tokens_of(Tokenizer::new(), reads)
}

fn tokens_of(mut tokenizer: Tokenizer, reads: &[&[u8]]) -> Vec<(Kind, Vec<u8>)> {
    reads
        .iter()
        .flat_map(|read| tokenizer.push(read))
        .map(|Token { kind, bytes }| (kind, bytes))
        .collect()
}

fn text(bytes: &[u8]) -> (Kind, Vec<u8>) {
    (Kind::Text, bytes.to_vec())
}

fn token(kind: Kind, bytes: &[u8]) -> (Kind, Vec<u8>) {
    (kind, bytes.to_vec())
}

#[test]
fn text_and_escape_sequences_become_separate_tokens() {
    assert_eq!(
        tokens(&[b"ab\r\n\x1b[31mc\x1b7\x1b(Bd"]),
        [
            text(b"ab\r\n"),
            token(Kind::Csi, b"\x1b[31m"),
            text(b"c"),
            token(Kind::Escape, b"\x1b7"),
            token(Kind::Escape, b"\x1b(B"),
            text(b"d"),
        ]
    );
}

#[test]
fn every_introducer_selects_its_kind() {
    assert_eq!(
        tokens(&[b"\x1b]0;t\x07\x1bPq\x1b\\\x1bXs\x1b\\\x1b^p\x1b\\\x1b_a\x1b\\"]),
        [
            token(Kind::Osc, b"\x1b]0;t\x07"),
            token(Kind::Dcs, b"\x1bPq\x1b\\"),
            token(Kind::Sos, b"\x1bXs\x1b\\"),
            token(Kind::Sos, b"\x1b^p\x1b\\"),
            token(Kind::Sos, b"\x1b_a\x1b\\"),
        ]
    );
}

#[test]
fn a_token_split_across_reads_completes_once() {
    assert_eq!(
        tokens(&[b"x\x1b[", b"3", b"1", b"mz\x1b]2;ti", b"tle\x1b", b"\\"]),
        [
            text(b"x"),
            token(Kind::Csi, b"\x1b[31m"),
            text(b"z"),
            token(Kind::Osc, b"\x1b]2;title\x1b\\"),
        ]
    );
}

#[test]
fn unfinished_utf8_waits_for_the_rest_of_its_sequence() {
    let euro = "€".as_bytes();
    assert_eq!(
        tokens(&[b"a\xe2", b"\x82", &euro[2..], b"\xf0\x9f\x98", b"\x80"]),
        [text(b"a"), text(euro), text("😀".as_bytes()),]
    );
}

#[test]
fn invalid_utf8_is_text_and_never_held() {
    assert_eq!(
        tokens(&[b"\xe2\xe2\x82", b"\x1b7", b"\xff", b"\x80"]),
        [
            text(b"\xe2"),
            text(b"\xe2\x82"),
            token(Kind::Escape, b"\x1b7"),
            text(b"\xff"),
            text(b"\x80"),
        ]
    );
}

#[test]
fn c0_controls_inside_escape_sequences_keep_their_order() {
    assert_eq!(
        tokens(&[b"\x1b[3\n1\x08m\x1b(\rB\x1b\x07c"]),
        [
            token(Kind::Csi, b"\x1b[3\n1\x08m"),
            token(Kind::Escape, b"\x1b(\rB"),
            token(Kind::Escape, b"\x1b\x07c"),
        ]
    );
}

#[test]
fn c0_controls_inside_an_escape_sequence_remain_bounded() {
    let mut bytes = vec![0x1b, b'['];
    bytes.resize(MAX_BODY + 3, 0x1c);
    bytes.push(b'm');
    assert_eq!(tokens(&[&bytes]), [token(Kind::Oversized, b"")]);
}

#[test]
fn can_and_sub_abort_escape_sequences() {
    assert_eq!(
        tokens(&[b"\x1b[31\x18m\x1b(\x1aB\x1b\x18c"]),
        [
            text(b"\x18"),
            text(b"m"),
            text(b"\x1a"),
            text(b"B"),
            text(b"\x18"),
            text(b"c"),
        ]
    );
}

/// LIM-03: the controls an abandoned sequence held are released as one text
/// token, so a monitor model holds one buffer for thousands of them.
#[test]
fn controls_held_by_an_abandoned_sequence_are_one_text_token() {
    assert_eq!(
        tokens(&[b"\x1b[3\n\r1\x18\x1b(\x07\x08\x1b7"]),
        [
            text(b"\n\r"),
            text(b"\x18"),
            text(b"\x07\x08"),
            token(Kind::Escape, b"\x1b7"),
        ]
    );
}

#[test]
fn can_and_sub_end_control_strings_and_then_execute() {
    assert_eq!(
        tokens(&[b"\x1b]0;a\x18\x1bPqb\x1a\x1b_c\x18d"]),
        [
            token(Kind::Osc, b"\x1b]0;a\x1b\\"),
            text(b"\x18"),
            token(Kind::Dcs, b"\x1bPqb\x1b\\"),
            text(b"\x1a"),
            token(Kind::Sos, b"\x1b_c\x1b\\"),
            text(b"\x18"),
            text(b"d"),
        ]
    );
}

#[test]
fn an_escape_inside_a_control_string_ends_it_and_starts_a_sequence() {
    assert_eq!(
        tokens(&[b"\x1b]0;a\x1b[1m\x1bPq\x1b", b"7\x1b_x\x1b\x1b[2m"]),
        [
            token(Kind::Osc, b"\x1b]0;a\x1b\\"),
            token(Kind::Csi, b"\x1b[1m"),
            token(Kind::Dcs, b"\x1bPq\x1b\\"),
            token(Kind::Escape, b"\x1b7"),
            token(Kind::Sos, b"\x1b_x\x1b\\"),
            token(Kind::Csi, b"\x1b[2m"),
        ]
    );
}

#[test]
fn bel_ends_only_osc_and_st_byte_ends_only_dcs_passthrough() {
    assert_eq!(
        tokens(&[b"\x1bPq\x07\x9c\x1b_\x07\x9c\x1b\\\x1bP\x9cq\x9c"]),
        [
            token(Kind::Dcs, b"\x1bPq\x07\x9c"),
            token(Kind::Sos, b"\x1b_\x07\x9c\x1b\\"),
            token(Kind::Dcs, b"\x1bP\x9cq\x9c"),
        ]
    );
}

#[test]
fn bytes_the_parser_ignores_are_dropped_from_escape_sequences() {
    assert_eq!(
        tokens(&[b"\x1b[3\x7f1\xc3m\x1b\x1b(\x7f\xffB\x1b\x80c"]),
        [
            token(Kind::Csi, b"\x1b[31m"),
            token(Kind::Escape, b"\x1b(B"),
            token(Kind::Escape, b"\x1bc"),
        ]
    );
}

fn oversized(introducer: &[u8], body: usize, terminator: &[u8]) -> Vec<u8> {
    let mut bytes = introducer.to_vec();
    bytes.resize(introducer.len() + body, b'1');
    bytes.extend_from_slice(terminator);
    bytes
}

#[test]
fn bodies_up_to_the_cap_are_kept_and_longer_ones_are_dropped() {
    for (introducer, terminator, kind) in [
        (&b"\x1b["[..], &b"m"[..], Kind::Csi),
        (b"\x1b]", b"\x07", Kind::Osc),
        (b"\x1bP", b"\x1b\\", Kind::Dcs),
        (b"\x1b_", b"\x1b\\", Kind::Sos),
    ] {
        let kept = oversized(introducer, MAX_BODY, terminator);
        assert_eq!(tokens(&[&kept]), [(kind, kept.clone())]);
        let dropped = oversized(introducer, MAX_BODY + 1, terminator);
        assert_eq!(
            tokens(&[&dropped, b"a"]),
            [token(Kind::Oversized, b""), text(b"a")]
        );
    }
}

/// LIM-01 (derived release-constant title bound, at the limit and one
/// past): an OSC 0 or 2 title may carry 4,096 bytes after its `0;` or `2;`,
/// and one more drops it. Any other OSC's parameter counts against its body.
#[test]
fn a_title_may_carry_the_whole_body_after_its_selector() {
    for selector in [&b"\x1b]0;"[..], b"\x1b]2;"] {
        let kept = oversized(selector, 4096, b"\x07");
        assert_eq!(kept.len(), 2 + 2 + 4096 + 1);
        assert_eq!(tokens(&[&kept]), [(Kind::Osc, kept.clone())]);
        let dropped = oversized(selector, 4097, b"\x07");
        assert_eq!(
            tokens(&[&dropped, b"a"]),
            [token(Kind::Oversized, b""), text(b"a")]
        );
    }
    let other = oversized(b"\x1b]1;", 4095, b"\x07");
    assert_eq!(
        tokens(&[&other, b"a"]),
        [token(Kind::Oversized, b""), text(b"a")]
    );
}

#[test]
fn an_oversized_string_ended_by_cancel_or_escape_is_still_dropped() {
    let cancelled = oversized(b"\x1b]", MAX_BODY + 1, b"\x18");
    assert_eq!(
        tokens(&[&cancelled]),
        [token(Kind::Oversized, b""), text(b"\x18")]
    );
    let interrupted = oversized(b"\x1bP", MAX_BODY + 5, b"\x1b7");
    assert_eq!(
        tokens(&[&interrupted]),
        [token(Kind::Oversized, b""), token(Kind::Escape, b"\x1b7")]
    );
}

#[test]
fn dcs_parameters_and_intermediates_do_not_end_the_string() {
    assert_eq!(
        tokens(&[b"\x1bP1;2$q\x9c\x1bP$1\x9cq\x1b\\\x1bP1<q\x9c\x1b\\\x1bP=q\x9c"]),
        [
            token(Kind::Dcs, b"\x1bP1;2$q\x9c"),
            token(Kind::Dcs, b"\x1bP$1\x9cq\x1b\\"),
            token(Kind::Dcs, b"\x1bP1<q\x9c\x1b\\"),
            token(Kind::Dcs, b"\x1bP=q\x9c"),
        ]
    );
}

/// Records parser actions so token streams can be compared with vte itself.
#[derive(Default)]
struct Log(Vec<String>);

impl Perform for Log {
    fn print(&mut self, c: char) {
        self.0.push(format!("print {c:?}"));
    }
    fn execute(&mut self, byte: u8) {
        self.0.push(format!("execute {byte}"));
    }
    fn hook(&mut self, params: &Params, intermediates: &[u8], ignore: bool, action: char) {
        self.0.push(format!(
            "hook {params:?} {intermediates:?} {ignore} {action}"
        ));
    }
    fn put(&mut self, byte: u8) {
        self.0.push(format!("put {byte}"));
    }
    fn unhook(&mut self) {
        self.0.push("unhook".into());
    }
    fn osc_dispatch(&mut self, params: &[&[u8]], _: bool) {
        self.0.push(format!("osc {params:?}"));
    }
    fn csi_dispatch(&mut self, params: &Params, intermediates: &[u8], ignore: bool, c: char) {
        self.0
            .push(format!("csi {params:?} {intermediates:?} {ignore} {c}"));
    }
    fn esc_dispatch(&mut self, intermediates: &[u8], ignore: bool, byte: u8) {
        if (intermediates, byte) != (&[][..], b'\\') {
            self.0
                .push(format!("esc {intermediates:?} {ignore} {byte}"));
        }
    }
}

fn vte_actions(reads: &[Vec<u8>]) -> Vec<String> {
    let mut parser = Parser::new();
    let mut log = Log::default();
    reads.iter().for_each(|read| parser.advance(&mut log, read));
    log.0
}

/// Deterministic inputs over the bytes that change parser state, each ending
/// with CAN so that no partial token is left pending.
fn tricky_inputs() -> Vec<Vec<u8>> {
    const ALPHABET: &[u8] =
        b"\x1b\x1b\x1b[]PX^_\\\x07\x18\x1a\x9c\x7f\n\r01;:?>$ mhqa\xc3\xa9\xe2\x82\xac\xf0\x80";
    let mut seed = 0x2545_f491_4f6c_dd1du64;
    (0..3000)
        .map(|_| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            let length = (seed % 24) as usize + 1;
            (0..length)
                .map(|index| {
                    let mixed = seed.rotate_left(index as u32 * 5) as usize;
                    ALPHABET[mixed % ALPHABET.len()]
                })
                .chain(*b"\x18Z")
                .collect()
        })
        .collect()
}

#[test]
fn feeding_tokens_drives_vte_exactly_as_the_raw_stream_does() {
    for input in tricky_inputs() {
        let expected = vte_actions(std::slice::from_ref(&input));
        for split in 0..=input.len() {
            let mut tokenizer = Tokenizer::new();
            let mut fed: Vec<Vec<u8>> = Vec::new();
            for read in [&input[..split], &input[split..]] {
                fed.extend(tokenizer.push(read).into_iter().map(|token| token.bytes));
            }
            assert_eq!(
                vte_actions(&fed),
                expected,
                "input {input:?} split {split} tokens {fed:?}"
            );
        }
    }
}

#[test]
fn c0_controls_in_aborted_escape_sequences_still_reach_the_engine() {
    let input = b"\x1b \n\x18Z".to_vec();
    let mut tokenizer = Tokenizer::new();
    let tokens = tokenizer.push(&input);
    assert_eq!(
        vte_actions(
            &tokens
                .into_iter()
                .map(|token| token.bytes)
                .collect::<Vec<_>>()
        ),
        vte_actions(std::slice::from_ref(&input))
    );
}

/// The parser actions each kind of token may cause: text is printed or
/// executed, and a sequence is dispatched as its kind, after executing the
/// C0 controls inside it. SOS, PM and APC strings, and the forms the parser
/// ignores, dispatch nothing.
fn dispatches(kind: Kind) -> &'static [&'static str] {
    match kind {
        Kind::Text => &["print", "execute"],
        Kind::Escape => &["execute", "esc"],
        Kind::Csi => &["execute", "csi"],
        Kind::Osc => &["execute", "osc"],
        Kind::Dcs => &["execute", "hook", "put", "unhook"],
        Kind::Sos => &["execute"],
        Kind::Oversized | Kind::ClipboardOverflow => &[],
    }
}

/// Plan section 1.9: the live output policy and the presentation classify
/// tokens by kind, so a token's kind must be what vte does with it. C0
/// controls vte executes between `ESC` and the introducer do not change
/// which sequence it then dispatches (TRM-02).
#[test]
fn vte_dispatches_each_token_as_its_kind() {
    for input in tricky_inputs() {
        for token in Tokenizer::new().push(&input) {
            let actions = vte_actions(std::slice::from_ref(&token.bytes));
            let allowed = dispatches(token.kind);
            assert!(
                actions
                    .iter()
                    .all(|action| allowed.contains(&action.split(' ').next().unwrap())),
                "input {input:?} token {token:?} actions {actions:?}"
            );
        }
    }
}

#[test]
fn completed_tokens_never_leave_vte_inside_a_sequence() {
    for input in tricky_inputs() {
        let mut tokenizer = Tokenizer::new();
        let mut parser = Parser::new();
        for token in tokenizer.push(&input) {
            let mut log = Log::default();
            parser.advance(&mut log, &token.bytes);
            parser.advance(&mut log, b"Z");
            assert_eq!(
                log.0.last().map(String::as_str),
                Some("print 'Z'"),
                "input {input:?} token {token:?}"
            );
        }
    }
}

/// An OSC 52 write: `introducer`, then `data` base64 characters `A` (or
/// `fill`), then `tail`, then BEL.
fn clipboard(introducer: &[u8], fill: u8, data: usize, tail: &[u8]) -> Vec<u8> {
    let mut bytes = introducer.to_vec();
    bytes.resize(introducer.len() + data, fill);
    bytes.extend_from_slice(tail);
    bytes.push(0x07);
    bytes
}

/// The body length of `write`, an OSC 52 write ended by BEL.
fn body(write: &[u8]) -> usize {
    write.len() - 3
}

/// LIM-01 and #476 (clipboard writes need their own bounded assembly): the
/// session daemon's tokenizer holds an OSC 52 body of up to
/// [`CLIPBOARD_BODY`] bytes, the base64 of the largest copy with room for its
/// selection, split across reads like any token. Every other OSC keeps the
/// usual bound there.
#[test]
fn the_daemon_tokenizer_holds_a_clipboard_write_up_to_its_own_bound() {
    let kept = clipboard(b"\x1b]52;c;", b'A', CLIPBOARD_BODY - 5, b"");
    assert_eq!(body(&kept), CLIPBOARD_BODY);
    let (first, rest) = kept.split_at(3_000);
    let (middle, last) = rest.split_at(60_000);
    assert_eq!(
        tokens_of(held(), &[first, middle, last]),
        [(Kind::Osc, kept.clone())]
    );
    let other = oversized(b"\x1b]7501;", MAX_BODY - 4, b"\x07");
    assert_eq!(
        tokens_of(held(), &[&other, b"a"]),
        [token(Kind::Oversized, b""), text(b"a")]
    );
}

/// ADR 0023 (the session's limit is given when it starts): the bound is the
/// base64 of the largest copy the tokenizer is made for, four characters for
/// every three bytes or part of three, beside the usual body. A write at the
/// bound is held whole and one group past it is an overflow, at the smallest
/// limit and at one of 1,048,576 bytes.
#[test]
fn the_clipboard_bound_follows_the_largest_copy_the_tokenizer_is_made_for() {
    assert_eq!(clipboard_body(COPY), CLIPBOARD_BODY);
    for (copy, characters) in [
        (1, 4),
        (2, 4),
        (3, 4),
        (4, 8),
        (1024, 1368),
        (1_048_576, 1_398_104),
    ] {
        assert_eq!(clipboard_body(copy), MAX_BODY + characters, "{copy}");
        let kept = clipboard(b"\x1b]52;c;", b'A', MAX_BODY + characters - 5, b"");
        assert_eq!(
            tokens_of(Tokenizer::clipboard(copy), &[&kept]),
            [(Kind::Osc, kept.clone())],
            "{copy}"
        );
        let past = clipboard(b"\x1b]52;c;", b'A', MAX_BODY + characters - 4, b"AAA");
        assert_eq!(
            tokens_of(Tokenizer::clipboard(copy), &[&past]),
            [token(Kind::ClipboardOverflow, b"c")],
            "{copy}"
        );
    }
}

/// #476 (owner decision, 2026-11-29: a write too long to hold is checked as
/// it streams): one byte past the bound, a write whose data is valid base64
/// (padding optional, but correct when present, as for OSC 99) is a
/// clipboard overflow that keeps only its selection, never fed to the
/// engine. Data that is not, or a selection too long to hold, makes it an
/// ordinary oversized token, dropped silently.
#[test]
fn a_write_past_the_bound_is_an_overflow_only_when_its_data_is_base64() {
    let overflow = |write: &[u8]| tokens_of(held(), &[write, b"a"]);
    // At least one byte past the bound, with 3 base64 characters past the
    // last whole group, so each tail decides validity on its own.
    let characters = (CLIPBOARD_BODY - 5) / 4 * 4 + 3;
    let past = |tail: &[u8]| clipboard(b"\x1b]52;pc;", b'A', characters - tail.len(), tail);
    for tail in [
        &b""[..],
        b"AA=",
        b"A=",
        b"AQ=",
        b"AAA=",
        b"=",
        b"Bg",
        b"BBQ",
        b"AAE",
    ] {
        let write = past(tail);
        assert!(body(&write) > CLIPBOARD_BODY);
        assert_eq!(
            overflow(&write),
            [token(Kind::ClipboardOverflow, b"pc"), text(b"a")],
            "{tail:?}"
        );
    }
    let dropped = [token(Kind::Oversized, b""), text(b"a")];
    let invalid = [
        &b"!"[..],
        b" ",
        b"A=A",
        b"AA==",
        b"A===",
        b"===",
        b"AB",
        b"AAB",
        b"BB",
        b"Bh",
        b"BBR",
    ];
    for tail in invalid {
        assert_eq!(overflow(&past(tail)), dropped, "{tail:?}");
    }
    let mut early = past(b"");
    early[100] = b'-';
    assert_eq!(overflow(&early), dropped);
    let selection = clipboard(b"\x1b]52;", b'c', CLIPBOARD_BODY - 2, b";AAAA");
    assert_eq!(overflow(&selection), dropped);
}

/// #476: an overflow cancelled or interrupted still ends as one, before the
/// control or escape that ended it; an empty selection is kept as empty.
#[test]
fn a_cancelled_or_interrupted_overflow_still_ends_as_one() {
    let groups = CLIPBOARD_BODY / 4 * 4 + 4;
    let mut cancelled = clipboard(b"\x1b]52;;", b'A', groups, b"");
    cancelled.pop();
    cancelled.push(0x18);
    assert_eq!(
        tokens_of(held(), &[&cancelled]),
        [token(Kind::ClipboardOverflow, b""), text(b"\x18")]
    );
    let mut interrupted = clipboard(b"\x1b]52;c;", b'A', groups, b"");
    interrupted.pop();
    interrupted.extend_from_slice(b"\x1b7");
    assert_eq!(
        tokens_of(held(), &[&interrupted]),
        [
            token(Kind::ClipboardOverflow, b"c"),
            token(Kind::Escape, b"\x1b7")
        ]
    );
}

/// ADR 0007 (a monitor model's reserve): only the session daemon's
/// tokenizer holds a long clipboard write; a monitor model's drops one past
/// the usual bound like any other control string.
#[test]
fn an_ordinary_tokenizer_keeps_the_usual_bound_for_clipboard_writes() {
    let long = clipboard(b"\x1b]52;c;", b'A', MAX_BODY - 4, b"");
    assert_eq!(
        tokens(&[&long, b"a"]),
        [token(Kind::Oversized, b""), text(b"a")]
    );
}
